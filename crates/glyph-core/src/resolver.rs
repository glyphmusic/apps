//! Unified search + resolver.
//!
//! * Search: all enabled providers in parallel (4 s timeout each), results
//!   stream in as they arrive and duplicates are merged (normalised
//!   title + artist, duration ±3 s) into one track with a source map in
//!   `external_ids`.
//! * Resolve: best legal full source by priority. Metadata-only songs
//!   (Spotify, Last.fm, files) are searched as "Artist - Title" at the full
//!   sources, scored (ISRC > title/artist/duration, "Official Audio", Topic
//!   channels) and the mapping is cached persistently. Without a full source a
//!   30 s preview is used.
//! * Failing / quota-exhausted providers are skipped for 10 minutes.

use crate::dedupe::{artist_similarity, title_similarity, MergeOutcome, Merger};
use crate::paths;
use crate::provider::*;
use crate::providers::Providers;
use crate::Resolved;
use anyhow::Result;
use futures::stream::{FuturesUnordered, StreamExt};
use glyph_protocol::{PlaybackSource, ProviderId, SearchEvent, Track};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock, Weak};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio::time::timeout;

/// Below this confidence a match is not used.
pub const MIN_CONFIDENCE: f32 = 0.5;
/// At/above this a match counts as "sure" (import) and YouTube is not needed.
pub const SURE_CONFIDENCE: f32 = 0.85;
/// Timeout for calls that only build a playback source.
const SOURCE_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_MAPPINGS: usize = 5000;

// ------------------------------------------------------------ mapping cache

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Mapping {
    provider: ProviderId,
    track: Track,
    confidence: f32,
    ts: u64,
    /// Explicitly chosen by the user ("Not the right one"); survives automatic
    /// re-resolution and is never overwritten by `remember`.
    #[serde(default)]
    pinned: bool,
    /// Monotonic in-memory revision so a stale failed lookup never removes a
    /// newer replacement or user pin written while the lookup was awaiting.
    #[serde(skip)]
    rev: u64,
}

static NEXT_MAPPING_REV: AtomicU64 = AtomicU64::new(1);
const WRITE_FAIL_BACKOFF: Duration = Duration::from_secs(30);

struct RegistryEntry {
    weak: Weak<MappingInner>,
    /// Number of live or currently-dropping `MappingInner` instances for this
    /// path. Incremented on creation and decremented only AFTER `MappingInner::drop`
    /// finishes its final `persist_once()`, so a concurrent `load()` waits for
    /// final persistence before reading from disk.
    active: usize,
}

static MAPPING_REGISTRY: OnceLock<(Mutex<HashMap<PathBuf, RegistryEntry>>, Condvar)> = OnceLock::new();

fn mapping_registry() -> &'static (Mutex<HashMap<PathBuf, RegistryEntry>>, Condvar) {
    MAPPING_REGISTRY.get_or_init(|| (Mutex::new(HashMap::new()), Condvar::new()))
}

/// Stable registry key regardless of whether `p` exists on disk yet (avoids
/// Windows verbatim `\\?\` or relative-path key drift after first creation).
fn registry_key(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().map(|cwd| cwd.join(p)).unwrap_or_else(|_| p.to_path_buf())
    };
    if let (Some(parent), Some(name)) = (abs.parent(), abs.file_name()) {
        let canon_parent = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        return canon_parent.join(name);
    }
    std::fs::canonicalize(&abs).unwrap_or(abs)
}

struct MappingInner {
    path: Option<PathBuf>,
    registry_key: Option<PathBuf>,
    map: Mutex<HashMap<String, Mapping>>,
    /// Serializes all disk writes, explicit flushes and clears for this cache.
    /// Lock order is strictly `write_lock` -> `map` (`mapping_registry` is never
    /// acquired while holding `write_lock` or `map`).
    write_lock: Mutex<()>,
    unsaved: AtomicUsize,
    flush_running: std::sync::atomic::AtomicBool,
    last_fail: Mutex<Option<Instant>>,
}

impl MappingInner {
    fn persist_once(&self) -> bool {
        let Some(p) = &self.path else {
            self.unsaved.store(0, Ordering::Release);
            return true;
        };
        let _io = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let (pending, snapshot) = {
            let m = self.map.lock().unwrap_or_else(|e| e.into_inner());
            let pending = self.unsaved.load(Ordering::Acquire);
            if pending == 0 {
                return true;
            }
            (pending, m.clone())
        };
        match paths::write_json(p, &snapshot) {
            Ok(()) => {
                // Only subtract the changes covered by this snapshot; concurrent
                // updates made while writing stay counted as unsaved.
                let _ = self.unsaved.fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                    Some(cur.saturating_sub(pending))
                });
                if let Ok(mut f) = self.last_fail.lock() {
                    *f = None;
                }
                true
            }
            Err(e) => {
                if let Ok(mut f) = self.last_fail.lock() {
                    *f = Some(Instant::now());
                }
                tracing::warn!("could not save resolver cache: {e}");
                false
            }
        }
    }
}

impl Drop for MappingInner {
    fn drop(&mut self) {
        if self.path.is_some() && self.unsaved.load(Ordering::Acquire) > 0 {
            self.persist_once();
        }
        if let Some(key) = self.registry_key.as_ref() {
            let (lock, cvar) = mapping_registry();
            let mut reg = lock.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = reg.get_mut(key) {
                entry.active = entry.active.saturating_sub(1);
                if entry.active == 0 {
                    reg.remove(key);
                }
            }
            cvar.notify_all();
        }
    }
}

/// Persistent mapping "song -> track at a full source" (JSON in the data dir).
#[derive(Clone)]
pub struct MappingCache {
    inner: Arc<MappingInner>,
}

impl MappingCache {
    pub fn load(path: Option<PathBuf>) -> Self {
        if let Some(ref p) = path {
            let key = registry_key(p);
            let (lock, cvar) = mapping_registry();
            let mut reg = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(entry) = reg.get(&key) {
                    if let Some(existing) = entry.weak.upgrade() {
                        return Self { inner: existing };
                    }
                    if entry.active > 0 {
                        // Previous owner's Arc just reached 0 and its Drop is
                        // finishing final persistence; wait so we never read stale disk.
                        reg = cvar.wait(reg).unwrap_or_else(|e| e.into_inner());
                        continue;
                    }
                }
                break;
            }
            let map = paths::read_json::<HashMap<String, Mapping>>(p).unwrap_or_default();
            let inner = Arc::new(MappingInner {
                path: Some(p.clone()),
                registry_key: Some(key.clone()),
                map: Mutex::new(map),
                write_lock: Mutex::new(()),
                unsaved: AtomicUsize::new(0),
                flush_running: std::sync::atomic::AtomicBool::new(false),
                last_fail: Mutex::new(None),
            });
            reg.insert(
                key,
                RegistryEntry {
                    weak: Arc::downgrade(&inner),
                    active: 1,
                },
            );
            return Self { inner };
        }
        Self {
            inner: Arc::new(MappingInner {
                path: None,
                registry_key: None,
                map: Mutex::new(HashMap::new()),
                write_lock: Mutex::new(()),
                unsaved: AtomicUsize::new(0),
                flush_running: std::sync::atomic::AtomicBool::new(false),
                last_fail: Mutex::new(None),
            }),
        }
    }

    fn get(&self, keys: &[String]) -> Option<(String, Mapping)> {
        let m = self.inner.map.lock().unwrap_or_else(|e| e.into_inner());
        keys.iter().find_map(|k| m.get(k).map(|v| (k.clone(), v.clone())))
    }

    /// Removes `key` only if the stored mapping is still the exact same unpinned
    /// entry that failed resolution, preserving newer replacements and explicit
    /// user pins (pins survive transient source failures until replaced by the
    /// user or cleared via catalog cache cleanup).
    fn remove_if_unchanged(&self, key: &str, expected: &Mapping) {
        let mut m = self.inner.map.lock().unwrap_or_else(|e| e.into_inner());
        let matches = m.get(key).is_some_and(|cur| {
            !cur.pinned
                && cur.rev == expected.rev
                && cur.provider == expected.provider
                && cur.track.id == expected.track.id
                && cur.ts == expected.ts
        });
        if matches {
            m.remove(key);
            self.inner.unsaved.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn insert(&self, keys: &[String], mut mapping: Mapping) {
        let force_flush = mapping.pinned;
        mapping.rev = NEXT_MAPPING_REV.fetch_add(1, Ordering::Relaxed);
        let count = {
            let mut m = self.inner.map.lock().unwrap_or_else(|e| e.into_inner());
            for k in keys {
                if !mapping.pinned && m.get(k).is_some_and(|cur| cur.pinned) {
                    continue;
                }
                m.insert(k.clone(), mapping.clone());
            }
            if m.len() > MAX_MAPPINGS {
                let mut by_age: Vec<(String, u64)> =
                    m.iter().filter(|(_, v)| !v.pinned).map(|(k, v)| (k.clone(), v.ts)).collect();
                by_age.sort_by_key(|(_, ts)| *ts);
                for (k, _) in by_age.into_iter().take(m.len().saturating_sub(MAX_MAPPINGS) + 200) {
                    m.remove(&k);
                }
            }
            self.inner.unsaved.fetch_add(1, Ordering::SeqCst) + 1
        };
        if force_flush || count >= 10 {
            self.flush_async();
        }
    }

    pub fn len(&self) -> usize {
        self.inner.map.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Clears all in-memory mappings atomically with `write_lock` and `map`
    /// held so neither an in-flight writer nor a concurrent insertion can race.
    pub fn clear(&self) {
        let _io = self.inner.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = self.inner.map.lock().unwrap_or_else(|e| e.into_inner());
        m.clear();
        self.inner.unsaved.store(0, Ordering::Release);
    }

    /// Runs disk removal while holding `write_lock` and `map`, then clears the
    /// in-memory mappings and dirty counter atomically so deleted files can
    /// never be resurrected by a racing writer and later inserts are never lost.
    pub fn clear_with<F>(&self, on_disk: F) -> Result<()>
    where
        F: FnOnce() -> Result<()>,
    {
        let _io = self.inner.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = self.inner.map.lock().unwrap_or_else(|e| e.into_inner());
        on_disk()?;
        m.clear();
        self.inner.unsaved.store(0, Ordering::Release);
        Ok(())
    }

    /// Coalesces and serializes background cache writes off the Tokio worker
    /// thread; falls back to synchronous flush outside a Tokio runtime.
    fn flush_async(&self) {
        if self.inner.path.is_none() || self.inner.unsaved.load(Ordering::SeqCst) == 0 {
            return;
        }
        if self.inner.last_fail.lock().ok().is_some_and(|f| f.is_some_and(|t| t.elapsed() < WRITE_FAIL_BACKOFF)) {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            if self.inner.flush_running.swap(true, Ordering::SeqCst) {
                // An active writer is already running and will pick up the new dirty count.
                return;
            }
            let inner = Arc::clone(&self.inner);
            handle.spawn_blocking(move || {
                loop {
                    if !inner.persist_once() {
                        inner.flush_running.swap(false, Ordering::SeqCst);
                        break;
                    }
                    if inner.unsaved.load(Ordering::SeqCst) == 0 {
                        // SeqCst swap-then-load paired with insert's fetch_add +
                        // flush_running.swap(true, SeqCst) guarantees no missed flush.
                        inner.flush_running.swap(false, Ordering::SeqCst);
                        if inner.unsaved.load(Ordering::SeqCst) == 0
                            || inner.flush_running.swap(true, Ordering::SeqCst)
                        {
                            break;
                        }
                    }
                }
            });
            return;
        }
        self.flush();
    }

    /// Synchronously writes all pending changes to disk, serialized with any
    /// active background writer.
    pub fn flush(&self) {
        self.inner.persist_once();
    }
}

fn mapping_keys(t: &Track) -> Vec<String> {
    let mut v = Vec::new();
    if let Some(i) = t.isrc.as_ref().filter(|s| !s.is_empty()) {
        v.push(format!("isrc:{}", i.to_uppercase()));
    }
    v.push(format!("tk:{}", crate::dedupe::track_key(t)));
    v
}

// ------------------------------------------------------------------ scoring

fn duration_score(want: Option<u64>, have: Option<u64>) -> f32 {
    match (want, have) {
        (Some(w), Some(h)) => match w.abs_diff(h) {
            0..=3_000 => 1.0,
            3_001..=8_000 => 0.6,
            8_001..=15_000 => 0.25,
            _ => 0.0,
        },
        _ => 0.5,
    }
}

fn cached_fits(want: &Track, m: &Mapping) -> bool {
    if m.pinned {
        return true;
    }
    match (want.duration_ms, m.track.duration_ms) {
        (Some(w), Some(h)) if w > 0 && h > 0 => w.abs_diff(h) <= 15_000,
        _ => true,
    }
}

/// Speed/pitch variant family of a title (`Some("slowed")`, `Some("sped_up")`, or `None`).
fn speed_variant(title: &str) -> Option<&'static str> {
    let low = title.to_lowercase();
    if low.contains("slowed") {
        Some("slowed")
    } else if low.contains("sped up") || low.contains("speed up") || low.contains("nightcore") {
        Some("sped_up")
    } else {
        None
    }
}

/// Confidence (0.0..=1.0) that `cand` is the wanted song.
pub fn score_candidate(want: &Track, cand: &Candidate) -> f32 {
    if let (Some(a), Some(b)) = (&want.isrc, &cand.track.isrc) {
        if !a.is_empty() && a.eq_ignore_ascii_case(b) {
            return 1.0;
        }
    }
    let ts = title_similarity(&want.title, &cand.track.title);
    let asim = artist_similarity(&want.artist, &cand.track.artist);
    let ds = duration_score(want.duration_ms, cand.track.duration_ms);
    let want_v = speed_variant(&want.title);
    let cand_v = speed_variant(&cand.track.title);
    // Do not penalize YouTube candidates for "slowed"/"sped up"/"live"/etc. when
    // the wanted track itself explicitly asks for that variant.
    let bonus = if cand.bonus < 0.0
        && crate::dedupe::has_variant_word(&want.title)
        && crate::dedupe::has_variant_word(&cand.track.title)
        && want_v == cand_v
    {
        0.0
    } else {
        cand.bonus
    };
    let mut score = ts * 0.45 + asim * 0.30 + ds * 0.25 + bonus;
    // "Official Audio" in the title (providers without custom bonus).
    if cand.bonus == 0.0 && cand.track.title.to_lowercase().contains("official audio") {
        score += 0.05;
    }
    if want_v != cand_v {
        score = score.min(0.45);
    }
    if ts < 0.5 {
        score = score.min(0.4);
    }
    if ds == 0.0 {
        score = score.min(0.6); // clearly another cut / a live version
    }
    score.clamp(0.0, 1.0)
}

/// Picks the best candidate: highest confidence, but a higher-priority
/// provider wins if it is within 0.05.
fn rank(want: &Track, cands: Vec<(ProviderId, Candidate)>, priority: &[ProviderId]) -> Vec<(ProviderId, Candidate, f32)> {
    let prio = |p: ProviderId| priority.iter().position(|x| *x == p).unwrap_or(usize::MAX);
    let mut scored: Vec<_> = cands
        .into_iter()
        .map(|(p, c)| {
            let s = score_candidate(want, &c);
            (p, c, s)
        })
        .filter(|(_, _, s)| *s >= MIN_CONFIDENCE)
        .collect();
    scored.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    if let Some(top) = scored.first().map(|t| t.2) {
        // Stable partition: near-best candidates ordered by priority first.
        let (mut near, rest): (Vec<_>, Vec<_>) = scored.into_iter().partition(|t| t.2 >= top - 0.05);
        near.sort_by_key(|t| prio(t.0));
        near.extend(rest);
        return near;
    }
    scored
}

// ----------------------------------------------------------------- resolver

pub struct Resolver {
    providers: Arc<Providers>,
    cooldowns: Arc<Cooldowns>,
    priority: RwLock<Vec<ProviderId>>,
    cache: MappingCache,
    search_timeout: Duration,
}

impl Resolver {
    pub fn new(
        providers: Arc<Providers>,
        cooldowns: Arc<Cooldowns>,
        priority: Vec<ProviderId>,
        cache_path: Option<PathBuf>,
    ) -> Self {
        Self::with_cache(providers, cooldowns, priority, MappingCache::load(cache_path))
    }

    pub fn with_cache(
        providers: Arc<Providers>,
        cooldowns: Arc<Cooldowns>,
        priority: Vec<ProviderId>,
        cache: MappingCache,
    ) -> Self {
        Self {
            providers,
            cooldowns,
            priority: RwLock::new(priority),
            cache,
            search_timeout: SEARCH_TIMEOUT,
        }
    }

    pub fn with_search_timeout(mut self, d: Duration) -> Self {
        self.search_timeout = d;
        self
    }

    pub fn providers(&self) -> &Arc<Providers> {
        &self.providers
    }

    pub fn cooldowns(&self) -> &Arc<Cooldowns> {
        &self.cooldowns
    }

    pub fn cache(&self) -> &MappingCache {
        &self.cache
    }

    pub fn set_priority(&self, p: Vec<ProviderId>) {
        *self.priority.write().unwrap() = p;
    }

    pub fn priority(&self) -> Vec<ProviderId> {
        self.priority.read().unwrap().clone()
    }

    /// Full-playback providers: configured priority first, then any other
    /// enabled full source (e.g. Internet Archive).
    fn full_order(&self) -> Vec<ProviderId> {
        let mut order: Vec<ProviderId> = self.priority().into_iter().filter(|p| self.providers.is_full(*p)).collect();
        for id in self.providers.ids() {
            if self.providers.is_full(id) && !order.contains(&id) {
                order.push(id);
            }
        }
        order
    }

    fn note_error(&self, p: ProviderId, e: &anyhow::Error) {
        if crate::connectivity::platform_online() == Some(false) {
            return;
        }
        if should_cool_down(e) {
            self.cooldowns.trip(p);
        }
    }

    // --------------------------------------------------------------- search

    /// Starts a unified search; events arrive on the returned channel and end
    /// with [`SearchEvent::Done`].
    ///
    /// A batch contains new tracks and, for songs that were already sent by an
    /// earlier provider, the *updated* merged track (same `source`+`id` as before,
    /// now with more `external_ids`), the UI replaces by `(source, id)`.
    pub fn search_stream(self: &Arc<Self>, query: &str, page: usize) -> mpsc::UnboundedReceiver<SearchEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let this = self.clone();
        let q = query.trim().to_string();
        tokio::spawn(async move {
            if q.is_empty() {
                let _ = tx.send(SearchEvent::Done);
                return;
            }
            let mut pending = FuturesUnordered::new();
            for p in this.providers.searchable() {
                let id = p.id();
                if this.cooldowns.is_cooling(id) {
                    continue;
                }
                let q = q.clone();
                let to = p.search_timeout().unwrap_or(this.search_timeout);
                pending.push(async move { (id, timeout(to, p.search_page(&q, page)).await) });
            }
            let mut merger = Merger::new();
            while let Some((id, res)) = pending.next().await {
                let event = match res {
                    Ok(Ok(tracks)) => {
                        let mut touched: Vec<usize> = Vec::new();
                        for t in tracks {
                            let (MergeOutcome::New(i) | MergeOutcome::Merged(i)) = merger.add(t);
                            if !touched.contains(&i) {
                                touched.push(i);
                            }
                        }
                        let tracks = touched.into_iter().map(|i| merger.tracks()[i].clone()).collect();
                        SearchEvent::Results { provider: id, tracks }
                    }
                    Ok(Err(e)) => {
                        this.note_error(id, &e);
                        SearchEvent::ProviderError { provider: id, message: e.to_string() }
                    }
                    Err(_) => {
                        this.cooldowns.trip(id);
                        SearchEvent::ProviderError { provider: id, message: "timed out".into() }
                    }
                };
                if tx.send(event).is_err() {
                    return; // receiver gone: drop the remaining searches
                }
            }
            let _ = tx.send(SearchEvent::Done);
        });
        rx
    }

    // -------------------------------------------------------------- resolve

    /// Full pipeline: pinned user override -> known ids -> cached mapping -> search at full sources -> preview.
    pub async fn resolve(&self, track: &Track) -> Result<Option<Resolved>> {
        if let Some(pinned) = self.pinned_override(track) {
            if let Some(r) = self.resolve_exact(&pinned).await {
                return Ok(Some(r));
            }
        }
        if let Some(r) = self.resolve_known(track).await {
            return Ok(Some(r));
        }
        if let Some(r) = self.resolve_cached(track).await {
            return Ok(Some(r));
        }
        if let Some(r) = self.resolve_by_search(track).await {
            return Ok(Some(r));
        }
        Ok(self.resolve_preview(track).await)
    }

    /// Resolves one exact `(source, id)` candidate without hitting the generic
    /// song cache or falling back to other providers.
    pub async fn resolve_exact(&self, candidate: &Track) -> Option<Resolved> {
        let source = self.source_of(candidate.source, candidate).await?;
        Some(Resolved { track: candidate.clone(), source, confidence: 1.0 })
    }

    async fn source_of(&self, provider: ProviderId, view: &Track) -> Option<PlaybackSource> {
        let p = self.providers.get(provider)?;
        match timeout(p.source_timeout().unwrap_or(SOURCE_TIMEOUT), p.playback_source(view)).await {
            Ok(Ok(s)) => Some(s),
            Ok(Err(e)) => {
                tracing::debug!(?provider, "playback_source failed: {e}");
                self.note_error(provider, &e);
                None
            }
            Err(_) => {
                self.cooldowns.trip(provider);
                None
            }
        }
    }

    /// The track already knows an id at a full source.
    pub async fn resolve_known(&self, track: &Track) -> Option<Resolved> {
        self.known_source(track, self.full_order()).await
    }

    pub(super) async fn known_source(&self, track: &Track, order: Vec<ProviderId>) -> Option<Resolved> {
        for p in order {
            if self.cooldowns.is_cooling(p) {
                continue;
            }
            let Some(id) = id_at(p, track) else { continue };
            let mut view = track.clone();
            view.source = p;
            view.id = id.to_string();
            if let Some(source) = self.source_of(p, &view).await {
                return Some(Resolved { track: track.clone(), source, confidence: 1.0 });
            }
        }
        None
    }

    /// Persistent mapping from an earlier resolve.
    pub async fn resolve_cached(&self, track: &Track) -> Option<Resolved> {
        let keys = mapping_keys(track);
        let (key, m) = self.cache.get(&keys)?;
        if !cached_fits(track, &m) || self.cooldowns.is_cooling(m.provider) {
            return None;
        }
        match self.source_of(m.provider, &m.track).await {
            Some(source) => Some(Resolved { track: m.track, source, confidence: m.confidence }),
            None => {
                self.cache.remove_if_unchanged(&key, &m);
                None
            }
        }
    }

    /// The cached match of `track` at `provider`, if the mapping points there.
    pub fn cached_at(&self, track: &Track, provider: ProviderId) -> Option<(Track, f32)> {
        let (_, m) = self.cache.get(&mapping_keys(track))?;
        (m.provider == provider && cached_fits(track, &m)).then_some((m.track, m.confidence))
    }

    /// [`Self::cached_at`], but an automatic match older than `max_age_s` does
    /// not count (a pick by the user always does).
    pub fn cached_fresh_at(&self, track: &Track, provider: ProviderId, max_age_s: u64) -> Option<(Track, f32)> {
        let (_, m) = self.cache.get(&mapping_keys(track))?;
        let fresh = m.pinned || paths::now_unix().saturating_sub(m.ts) <= max_age_s;
        (m.provider == provider && fresh && cached_fits(track, &m)).then_some((m.track, m.confidence))
    }

    /// True if `p` can play full songs on its own (not metadata- or preview-only).
    pub(super) fn is_full_source_id(p: ProviderId) -> bool {
        matches!(
            p,
            ProviderId::YouTube
                | ProviderId::SoundCloud
                | ProviderId::Audius
                | ProviderId::Jamendo
                | ProviderId::Archive
        )
    }

    /// Pure metadata check: the track already carries an id for an enabled full source.
    pub fn known_match(&self, track: &Track, enabled: &[ProviderId], youtube_only: bool) -> Option<(Track, f32)> {
        let mut order: Vec<ProviderId> = self
            .priority()
            .into_iter()
            .filter(|p| Self::is_full_source_id(*p) && enabled.contains(p) && (!youtube_only || *p == ProviderId::YouTube))
            .collect();
        for &p in enabled {
            if Self::is_full_source_id(p) && (!youtube_only || p == ProviderId::YouTube) && !order.contains(&p) {
                order.push(p);
            }
        }
        for p in order {
            if self.cooldowns.is_cooling(p) {
                continue;
            }
            if id_at(p, track).is_some() {
                return Some((track.clone(), 1.0));
            }
        }
        None
    }

    /// Pure cache check: returns a previously remembered full-source mapping without
    /// fetching an audio stream URL.
    pub fn cached_match(&self, track: &Track, enabled: &[ProviderId], youtube_only: bool) -> Option<(Track, f32)> {
        let (_, m) = self.cache.get(&mapping_keys(track))?;
        if !cached_fits(track, &m)
            || !Self::is_full_source_id(m.provider)
            || !enabled.contains(&m.provider)
            || (youtube_only && m.provider != ProviderId::YouTube)
            || self.cooldowns.is_cooling(m.provider)
        {
            return None;
        }
        Some((m.track, m.confidence))
    }

    /// Metadata-only search across enabled full sources (used during playlist import /
    /// transfer): finds and caches the best matching source ID without extracting
    /// expiring audio stream URLs or wasting calls on 30 s previews.
    pub async fn match_by_search(&self, track: &Track, enabled: &[ProviderId], youtube_only: bool) -> Option<(Track, f32)> {
        let order: Vec<ProviderId> = self
            .full_order()
            .into_iter()
            .filter(|p| enabled.contains(p) && (!youtube_only || *p == ProviderId::YouTube))
            .collect();
        if order.is_empty() {
            return None;
        }
        let query = format!("{} - {}", track.artist, track.title);
        let (cheap, expensive): (Vec<_>, Vec<_>) = order.iter().copied().partition(|p| *p != ProviderId::YouTube);
        let mut cands = if cheap.is_empty() { Vec::new() } else { self.search_many(cheap, &query).await };
        let mut ranked = rank(track, cands.clone(), &order);
        if ranked.first().map(|r| r.2).unwrap_or(0.0) < SURE_CONFIDENCE && !expensive.is_empty() {
            cands.extend(self.search_many(expensive, &query).await);
            ranked = rank(track, cands, &order);
        }
        let (_, cand, confidence) = ranked.into_iter().next()?;
        self.remember(track, &cand.track, confidence);
        Some((cand.track, confidence))
    }

    /// Records a mapping obtained elsewhere (e.g. from the server).
    pub fn remember(&self, wanted: &Track, matched: &Track, confidence: f32) {
        self.cache.insert(
            &mapping_keys(wanted),
            Mapping {
                provider: matched.source,
                track: matched.clone(),
                confidence,
                ts: paths::now_unix(),
                pinned: false,
                rev: 0,
            },
        );
    }

    /// Pins a user-selected replacement for `wanted` locally on this device.
    pub fn set_pinned(&self, wanted: &Track, chosen: &Track) {
        self.cache.insert(
            &mapping_keys(wanted),
            Mapping {
                provider: chosen.source,
                track: chosen.clone(),
                confidence: 1.0,
                ts: paths::now_unix(),
                pinned: true,
                rev: 0,
            },
        );
    }

    /// The user-pinned replacement for `wanted`, if they picked one via "Not the right one".
    pub fn pinned_override(&self, wanted: &Track) -> Option<Track> {
        let (_, m) = self.cache.get(&mapping_keys(wanted))?;
        m.pinned.then_some(m.track)
    }

    /// Whatever mapping is currently remembered for `wanted` (pinned or automatic).
    pub fn current_mapping(&self, wanted: &Track) -> Option<Track> {
        self.cache.get(&mapping_keys(wanted)).map(|(_, m)| m.track)
    }

    /// Searches enabled full sources locally for alternative candidates for `track`.
    pub async fn search_alternatives(
        &self,
        track: &Track,
        query: Option<&str>,
    ) -> Vec<glyph_protocol::MatchAlternative> {
        let order = self.full_order();
        if order.is_empty() {
            return Vec::new();
        }
        let custom = query.map(str::trim).filter(|s| !s.is_empty());
        let q = custom
            .map(str::to_string)
            .unwrap_or_else(|| format!("{} - {}", track.artist, track.title));
        let cands = self.search_many(order.clone(), &q).await;
        let current = self.current_mapping(track);
        let mut seen = HashSet::new();
        let mut scored: Vec<(f32, usize, glyph_protocol::MatchAlternative)> = Vec::new();
        for (provider, cand) in cands {
            if !seen.insert((provider, cand.track.id.clone())) {
                continue;
            }
            let conf = score_candidate(track, &cand);
            let is_cur = current
                .as_ref()
                .is_some_and(|c| c.source == provider && c.id == cand.track.id)
                || (track.source == provider && track.id == cand.track.id);
            if custom.is_none() && conf < 0.25 && !is_cur {
                continue;
            }
            let tag = if is_cur {
                Some("current".into())
            } else if provider == ProviderId::YouTube && cand.bonus >= 0.14 {
                Some("topic".into())
            } else if cand.bonus > 0.0 || cand.track.title.to_lowercase().contains("official audio") {
                Some("official_audio".into())
            } else {
                None
            };
            let prio = order.iter().position(|p| *p == provider).unwrap_or(order.len());
            scored.push((
                conf,
                prio,
                glyph_protocol::MatchAlternative {
                    track: cand.track,
                    confidence: conf,
                    preview_url: None,
                    tag,
                },
            ));
        }
        scored.sort_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.1.cmp(&b.1))
        });
        scored.into_iter().take(15).map(|(_, _, a)| a).collect()
    }

    async fn search_many(&self, providers: Vec<ProviderId>, query: &str) -> Vec<(ProviderId, Candidate)> {
        let mut pending = FuturesUnordered::new();
        for id in providers {
            if self.cooldowns.is_cooling(id) {
                continue;
            }
            let Some(p) = self.providers.get(id) else { continue };
            let q = query.to_string();
            let to = p.search_timeout().unwrap_or(self.search_timeout);
            pending.push(async move { (id, timeout(to, p.search_candidates(&q)).await) });
        }
        let mut out = Vec::new();
        while let Some((id, res)) = pending.next().await {
            match res {
                Ok(Ok(cands)) => out.extend(cands.into_iter().map(|c| (id, c))),
                Ok(Err(e)) => self.note_error(id, &e),
                Err(_) => self.cooldowns.trip(id),
            }
        }
        out
    }

    /// Searches "Artist - Title" at the full sources and takes the best match.
    pub async fn resolve_by_search(&self, track: &Track) -> Option<Resolved> {
        self.search_sources(track, self.full_order()).await
    }

    pub(super) async fn search_sources(&self, track: &Track, order: Vec<ProviderId>) -> Option<Resolved> {
        if order.is_empty() {
            return None;
        }
        let query = format!("{} - {}", track.artist, track.title);
        // YouTube costs 100 quota units per search: only ask it when the others
        // did not produce a sure match.
        let (cheap, expensive): (Vec<_>, Vec<_>) = order.iter().copied().partition(|p| *p != ProviderId::YouTube);
        let mut cands = self.search_many(cheap, &query).await;
        let mut ranked = rank(track, cands.clone(), &order);
        if ranked.first().map(|r| r.2).unwrap_or(0.0) < SURE_CONFIDENCE && !expensive.is_empty() {
            cands.extend(self.search_many(expensive, &query).await);
            ranked = rank(track, cands, &order);
        }
        for (provider, cand, confidence) in ranked.into_iter().take(3) {
            if let Some(source) = self.source_of(provider, &cand.track).await {
                self.remember(track, &cand.track, confidence);
                return Some(Resolved { track: cand.track, source, confidence });
            }
        }
        None
    }

    /// 30 s Deezer preview as the last resort (known id -> ISRC -> text match).
    pub async fn resolve_preview(&self, track: &Track) -> Option<Resolved> {
        let dz = ProviderId::Deezer;
        let p = self.providers.get(dz)?;
        if self.cooldowns.is_cooling(dz) {
            return None;
        }
        // 1. known Deezer id
        if let Some(id) = id_at(dz, track) {
            let mut view = track.clone();
            view.source = dz;
            view.id = id.to_string();
            if let Some(source) = self.source_of(dz, &view).await {
                return Some(Resolved { track: track.clone(), source, confidence: 1.0 });
            }
        }
        // 2. ISRC
        if let Some(isrc) = track.isrc.as_ref().filter(|s| !s.is_empty()) {
            match p.find_by_isrc(isrc).await {
                Ok(Some(t)) => {
                    if let Some(source) = self.source_of(dz, &t).await {
                        return Some(Resolved { track: t, source, confidence: 1.0 });
                    }
                }
                Ok(None) => {}
                Err(e) => self.note_error(dz, &e),
            }
        }
        // 3. text match
        let query = format!("{} - {}", track.artist, track.title);
        let cands = self.search_many(vec![dz], &query).await;
        for (provider, cand, confidence) in rank(track, cands, &[dz]).into_iter().take(2) {
            if confidence < 0.7 {
                continue;
            }
            if let Some(source) = self.source_of(provider, &cand.track).await {
                return Some(Resolved { track: cand.track, source, confidence });
            }
        }
        None
    }
}

/// Best candidate of one provider for `want` (at least [`MIN_CONFIDENCE`]).
pub fn best_candidate(want: &Track, cands: Vec<Candidate>) -> Option<(Candidate, f32)> {
    ranked_candidates(want, cands).into_iter().next()
}

/// Every candidate of at least [`MIN_CONFIDENCE`] for `want`, best first.
pub fn ranked_candidates(want: &Track, cands: Vec<Candidate>) -> Vec<(Candidate, f32)> {
    let mut out: Vec<(Candidate, f32)> = cands
        .into_iter()
        .map(|c| {
            let s = score_candidate(want, &c);
            (c, s)
        })
        .filter(|(_, s)| *s >= MIN_CONFIDENCE)
        .collect();
    // Stable: equal scores keep YouTube's own order.
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// De-duplicates ids while keeping order.
pub fn unique<T: std::hash::Hash + Eq + Clone>(v: &[T]) -> Vec<T> {
    let mut seen = HashSet::new();
    v.iter().filter(|x| seen.insert((*x).clone())).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe::test_track;
    use async_trait::async_trait;
    use glyph_protocol::Capabilities;

    struct Mock {
        id: ProviderId,
        caps: Capabilities,
        results: Vec<Track>,
        fail: bool,
        delay: Duration,
        calls: Arc<AtomicUsize>,
    }

    impl Mock {
        fn new(id: ProviderId, caps: Capabilities, results: Vec<Track>) -> Self {
            Self { id, caps, results, fail: false, delay: Duration::ZERO, calls: Arc::new(AtomicUsize::new(0)) }
        }
    }

    #[async_trait]
    impl MusicProvider for Mock {
        fn id(&self) -> ProviderId {
            self.id
        }
        fn capabilities(&self) -> Capabilities {
            self.caps
        }
        async fn search(&self, _q: &str) -> Result<Vec<Track>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            if self.fail {
                return Err(ProviderError::Http(500).into());
            }
            Ok(self.results.clone())
        }
        async fn track(&self, _id: &str) -> Result<Track> {
            Err(ProviderError::NotFound.into())
        }
        async fn playback_source(&self, track: &Track) -> Result<PlaybackSource> {
            let id = id_at(self.id, track).ok_or(ProviderError::Unsupported)?.to_string();
            Ok(match self.caps {
                Capabilities::Preview => PlaybackSource::Preview { provider: self.id, url: format!("https://p/{id}") },
                Capabilities::FullPlayback if self.id == ProviderId::YouTube || self.id == ProviderId::SoundCloud => {
                    PlaybackSource::Embed { provider: self.id, embed_id: id }
                }
                Capabilities::FullPlayback => {
                    PlaybackSource::Stream { provider: self.id, url: format!("https://s/{id}"), mime: None }
                }
                Capabilities::MetadataOnly => return Err(ProviderError::Unsupported.into()),
            })
        }
        async fn find_by_isrc(&self, isrc: &str) -> Result<Option<Track>> {
            Ok(self.results.iter().find(|t| t.isrc.as_deref() == Some(isrc)).cloned())
        }
    }

    fn resolver(mocks: Vec<Mock>) -> Arc<Resolver> {
        let mut p = Providers::default();
        for m in mocks {
            p.insert(Arc::new(m));
        }
        Arc::new(
            Resolver::new(
                Arc::new(p),
                Arc::new(Cooldowns::new()),
                vec![ProviderId::Audius, ProviderId::Jamendo, ProviderId::SoundCloud, ProviderId::YouTube],
                None,
            )
            .with_search_timeout(Duration::from_millis(200)),
        )
    }

    fn t(p: ProviderId, id: &str, title: &str, artist: &str, dur: Option<u64>) -> Track {
        test_track(p, id, title, artist, dur)
    }

    #[test]
    fn scoring_and_priority_ranking() {
        let want = t(ProviderId::Spotify, "s", "Believer", "Imagine Dragons", Some(204_000));
        let good = Candidate { track: t(ProviderId::YouTube, "y", "Believer", "Imagine Dragons", Some(204_500)), bonus: 0.0 };
        let wrong_song = Candidate { track: t(ProviderId::YouTube, "y", "Thunder", "Imagine Dragons", Some(204_500)), bonus: 0.0 };
        let live = Candidate { track: t(ProviderId::YouTube, "y", "Believer", "Imagine Dragons", Some(290_000)), bonus: 0.0 };
        assert!(score_candidate(&want, &good) > 0.95);
        assert!(score_candidate(&want, &wrong_song) < 0.5);
        assert!(score_candidate(&want, &live) <= 0.6);
        let mut with_isrc = want.clone();
        with_isrc.isrc = Some("ABC".into());
        let mut c = wrong_song;
        c.track.isrc = Some("abc".into());
        assert_eq!(score_candidate(&with_isrc, &c), 1.0);
        let plain = Candidate { track: t(ProviderId::YouTube, "a", "Believer", "Imagine Dragons", None), bonus: 0.0 };
        let topic = Candidate { bonus: 0.12, ..plain.clone() };
        assert!(score_candidate(&want, &topic) > score_candidate(&want, &plain));

        let want_rank = t(ProviderId::Spotify, "s", "Song", "Band", Some(200_000));
        let cands = vec![
            (ProviderId::YouTube, Candidate { track: t(ProviderId::YouTube, "y", "Song", "Band", Some(200_000)), bonus: 0.0 }),
            (ProviderId::Audius, Candidate { track: t(ProviderId::Audius, "a", "Song", "Band", Some(201_000)), bonus: 0.0 }),
        ];
        let r = rank(&want_rank, cands, &[ProviderId::Audius, ProviderId::YouTube]);
        assert_eq!((r[0].0, r.len()), (ProviderId::Audius, 2));
    }

    #[tokio::test]
    async fn search_streams_merges_and_skips_cooled_providers() {
        let r = resolver(vec![
            Mock::new(ProviderId::Spotify, Capabilities::MetadataOnly, vec![t(ProviderId::Spotify, "s1", "Song", "Band", Some(200_000))]),
            {
                let mut m = Mock::new(
                    ProviderId::Audius,
                    Capabilities::FullPlayback,
                    vec![
                        t(ProviderId::Audius, "a1", "Song", "Band", Some(201_000)),
                        t(ProviderId::Audius, "a2", "Other", "Band", Some(100_000)),
                    ],
                );
                m.delay = Duration::from_millis(40);
                m
            },
            {
                let mut m = Mock::new(ProviderId::Jamendo, Capabilities::FullPlayback, vec![]);
                m.fail = true;
                m
            },
            {
                let mut m = Mock::new(ProviderId::Deezer, Capabilities::Preview, vec![]);
                m.delay = Duration::from_millis(900);
                m
            },
        ]);
        let mut rx = r.search_stream("song", 0);
        let mut events = vec![];
        while let Some(e) = rx.recv().await {
            let done = e == SearchEvent::Done;
            events.push(e);
            if done {
                break;
            }
        }
        assert_eq!(events.last(), Some(&SearchEvent::Done));
        let merged = events
            .iter()
            .find_map(|e| match e {
                SearchEvent::Results { provider: ProviderId::Audius, tracks } => Some(tracks.clone()),
                _ => None,
            })
            .expect("audius results");
        assert_eq!(merged.len(), 2);
        let song = merged.iter().find(|t| t.title == "Song").unwrap();
        assert_eq!(song.source, ProviderId::Spotify);
        assert_eq!(song.external_ids.get(&ProviderId::Audius).map(String::as_str), Some("a1"));
        assert!(events.iter().any(|e| matches!(e, SearchEvent::ProviderError { provider: ProviderId::Jamendo, .. })));
        assert!(events.iter().any(|e| matches!(e, SearchEvent::ProviderError { provider: ProviderId::Deezer, message } if message == "timed out")));
        assert!(r.cooldowns().is_cooling(ProviderId::Jamendo));
        assert!(r.cooldowns().is_cooling(ProviderId::Deezer));
        assert!(!r.cooldowns().is_cooling(ProviderId::Audius));

        let m = Mock::new(ProviderId::Audius, Capabilities::FullPlayback, vec![]);
        let calls = m.calls.clone();
        let r2 = resolver(vec![m]);
        r2.cooldowns().trip(ProviderId::Audius);
        let mut rx2 = r2.search_stream("x", 0);
        assert_eq!(rx2.recv().await, Some(SearchEvent::Done));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn resolves_known_priority_searches_cache_and_fallbacks() {
        let r_known = resolver(vec![
            Mock::new(ProviderId::Audius, Capabilities::FullPlayback, vec![]),
            Mock::new(ProviderId::YouTube, Capabilities::FullPlayback, vec![]),
        ]);
        let mut track = t(ProviderId::Spotify, "s", "Song", "Band", Some(1000));
        track.external_ids.insert(ProviderId::YouTube, "yt1".into());
        track.external_ids.insert(ProviderId::Audius, "au1".into());
        let res = r_known.resolve(&track).await.unwrap().unwrap();
        assert_eq!(res.source, PlaybackSource::Stream { provider: ProviderId::Audius, url: "https://s/au1".into(), mime: None });
        assert_eq!(res.confidence, 1.0);

        let audius = Mock::new(
            ProviderId::Audius,
            Capabilities::FullPlayback,
            vec![
                t(ProviderId::Audius, "wrong", "Different Song", "Band", Some(200_000)),
                t(ProviderId::Audius, "right", "Song", "Band", Some(200_500)),
            ],
        );
        let calls = audius.calls.clone();
        let yt = Mock::new(ProviderId::YouTube, Capabilities::FullPlayback, vec![t(ProviderId::YouTube, "yt", "Song", "Band", Some(200_000))]);
        let yt_calls = yt.calls.clone();
        let r_search = resolver(vec![audius, yt]);
        let want = t(ProviderId::Spotify, "sp", "Song", "Band", Some(200_000));
        let res = r_search.resolve(&want).await.unwrap().unwrap();
        assert_eq!(res.track.id, "right");
        assert!(res.confidence >= SURE_CONFIDENCE);
        assert_eq!(yt_calls.load(Ordering::SeqCst), 0);
        let again = r_search.resolve(&want).await.unwrap().unwrap();
        assert_eq!((again.track.id.as_str(), calls.load(Ordering::SeqCst)), ("right", 1));

        let r_yt = resolver(vec![
            Mock::new(ProviderId::Audius, Capabilities::FullPlayback, vec![]),
            Mock::new(ProviderId::YouTube, Capabilities::FullPlayback, vec![t(ProviderId::YouTube, "yt", "Song", "Band", Some(200_000))]),
        ]);
        let res = r_yt.resolve(&want).await.unwrap().unwrap();
        assert!(matches!(res.source, PlaybackSource::Embed { provider: ProviderId::YouTube, .. }));

        let mut dz = t(ProviderId::Deezer, "dz1", "Song", "Band", Some(200_000));
        dz.isrc = Some("ISRC1".into());
        let r_prev = resolver(vec![Mock::new(ProviderId::Deezer, Capabilities::Preview, vec![dz])]);
        let mut want_isrc = want;
        want_isrc.isrc = Some("ISRC1".into());
        let res = r_prev.resolve(&want_isrc).await.unwrap().unwrap();
        assert!(matches!(res.source, PlaybackSource::Preview { provider: ProviderId::Deezer, .. }));
        assert!(resolver(vec![]).resolve(&want_isrc).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn import_matching_and_mapping_cache_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("resolver_cache.json");
        let c = MappingCache::load(Some(path.clone()));
        let tr = t(ProviderId::Audius, "a", "Song", "Band", None);
        c.insert(&["k1".into()], Mapping { provider: ProviderId::Audius, track: tr, confidence: 0.9, ts: 1, pinned: false, rev: 0 });
        c.flush();
        // Drop the in-memory cache first so the second load exercises a real disk round-trip.
        drop(c);
        let c2 = MappingCache::load(Some(path));
        assert_eq!(c2.get(&["k1".into()]).unwrap().1.track.id, "a");
        assert!(!c2.is_empty());

        let audius = Mock::new(
            ProviderId::Audius,
            Capabilities::FullPlayback,
            vec![t(ProviderId::Audius, "au1", "Song", "Band", Some(200_000))],
        );
        let calls = audius.calls.clone();
        let r = resolver(vec![audius]);
        let enabled = vec![ProviderId::YouTube, ProviderId::Audius];

        let yt_track = t(ProviderId::YouTube, "yt1", "Song", "Band", Some(200_000));
        assert_eq!(r.known_match(&yt_track, &enabled, false).unwrap().1, 1.0);
        assert_eq!(r.known_match(&yt_track, &enabled, true).unwrap().1, 1.0);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let want = t(ProviderId::Spotify, "sp1", "Song", "Band", Some(200_000));
        assert!(r.known_match(&want, &enabled, false).is_none());
        let (matched, conf) = r.match_by_search(&want, &enabled, false).await.unwrap();
        assert_eq!(matched.id, "au1");
        assert!(conf >= SURE_CONFIDENCE);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let (cached, _) = r.cached_match(&want, &enabled, false).unwrap();
        assert_eq!(cached.id, "au1");
        assert!(r.cached_match(&want, &enabled, true).is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn slowed_version_does_not_hit_original_cache_or_match_original() {
        let orig_yt = t(ProviderId::YouTube, "yt_orig", "Shabab(e)s im VIP", "Pashanim", Some(115_000));
        let slowed_yt = t(ProviderId::YouTube, "yt_slow", "Shabab(e)s im VIP (slowed + reverb)", "Pashanim", Some(144_000));
        let yt = Mock::new(
            ProviderId::YouTube,
            Capabilities::FullPlayback,
            vec![orig_yt.clone(), slowed_yt.clone()],
        );
        let r = resolver(vec![yt]);

        let want_orig = t(ProviderId::Deezer, "dz_orig", "Shabab(e)s im VIP", "Pashanim", Some(115_000));
        let want_slowed = t(ProviderId::Deezer, "dz_slow", "Shabab(e)s im VIP (slowed + reverb)", "Pashanim", Some(144_000));

        let res_orig = r.resolve(&want_orig).await.unwrap().unwrap();
        assert_eq!(res_orig.track.id, "yt_orig");

        // Switching to the official slowed version must resolve to the slowed video, not the cached original.
        let res_slowed = r.resolve(&want_slowed).await.unwrap().unwrap();
        assert_eq!(res_slowed.track.id, "yt_slow");

        // Scoring must prefer the slowed candidate even with YouTube's negative bad_word bonus.
        let orig_score = score_candidate(&want_slowed, &Candidate { track: orig_yt, bonus: 0.12 });
        let slowed_score = score_candidate(&want_slowed, &Candidate { track: slowed_yt, bonus: -0.12 });
        assert!(slowed_score > orig_score, "slowed={slowed_score} orig={orig_score}");
        assert!(slowed_score >= SURE_CONFIDENCE, "slowed={slowed_score}");
    }
}

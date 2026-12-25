//! GPUI-free core of Glyph.
//!
//! CONTRACT (the UI depends on exactly these public items, extend, but do not
//! rename or change signatures without updating `docs/INTERFACES.md`):
//!
//! * [`Backend`] is the single entry point the UI talks to.
//! * Every `async fn` on `Backend` must be awaitable from a NON-tokio executor
//!   (GPUI's). `Backend` owns a tokio runtime and internally spawns work on it,
//!   handing results back through channels.
//! * `Backend::config()` returns an `Arc<Config>` snapshot; `Backend::set_config`
//!   swaps the config (and re-evaluates providers / server) without a restart.
//! * [`Queue`] and [`Library`] are plain synchronous data structures.

/// Resolve errors the app shows in its own words (matched with `contains`,
/// the error may carry context around them).
pub const ERR_NOT_ON_YOUTUBE: &str = "Song not found on YouTube.";
pub const ERR_YOUTUBE_FAILED: &str = "YouTube audio could not be loaded on this device.";

pub mod account;
pub mod album_names;
pub mod app_outdated;
pub mod config;
pub mod connectivity;
pub mod artist;
pub mod backgrounds;
pub mod catalog;
pub mod collab;
pub mod cover;
pub mod dedupe;
pub mod discord;
pub mod drift;
pub mod sound;
pub mod e2e;
pub mod e2e_sync;
pub mod downloads;
pub mod eq;
pub mod errors;
pub mod hardware;
pub mod import;
pub mod jam;
pub mod library;
pub mod local_library;
pub mod lyrics;
pub mod lyricsearch;
pub mod outage;
pub mod paths;
pub mod playback_session;
pub mod plugins;
pub mod plugin_host;
pub mod plugin_script;
pub mod plugin_credentials;
pub mod plugin_policy;
pub mod privacy;
pub mod profile_images;
pub mod provider;
pub mod providers;
pub mod queue;
pub mod rating;
pub mod resolver;
pub mod search_ops;
pub mod server_client;
pub mod server_access;
pub mod settings_share;
pub mod settings_sync;
pub mod share;
pub mod spatial;
pub mod sync;
pub mod stats;
pub mod storage;
pub mod taste;
pub mod updater;
pub mod video;
pub mod ytdlp;
pub mod ytnative;

pub use config::Config;
pub use library::{FollowedArtist, Library, LibraryFolder, ListKey, Playlist, RecentItem, SearchItem};
pub use lyrics::Lyrics;
pub use playback_session::{PlaybackPosition, PlaybackSession};
pub use queue::{Queue, QueueSnapshot, RepeatMode};
pub use updater::{UpdateInfo, UpdateStatus};

use anyhow::{anyhow, Result};
use futures::stream::BoxStream;
use futures::StreamExt;
use glyph_protocol::{PlaybackSource, ProviderId, SearchEvent, Track};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use cover::CoverCache;
use lyrics::LyricsCache;
use provider::Cooldowns;
use providers::Providers;
use resolver::Resolver;
use server_client::{Compat, ServerClient};

mod backend;
mod inner;

/// 256 random bits as hex (tokens the user pastes into other apps).
pub fn random_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Where metadata requests go.
#[derive(Debug, Clone, PartialEq)]
pub enum BackendMode {
    /// Talking to a glyph-server instance.
    Server { url: String, server_version: String },
    /// No server configured: providers queried directly with local keys.
    Direct,
    /// Server answered with another protocol version; fell back to Direct.
    /// UI shows `[ SERVER v? · INKOMPATIBEL ]`.
    Incompatible { url: String, protocol_version: u32 },
}

#[derive(Default)]
struct WarmCacheInner {
    entries: std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Option<Resolved>)>>,
    changed: tokio::sync::Notify,
}

type WarmCache = Arc<WarmCacheInner>;

/// One exact track: two uploads of a song share their title and artist, but
/// must never play for each other.
fn warm_key(t: &Track) -> String {
    format!("{}\0{:?}:{}", dedupe::track_key(t), t.source, t.id)
}

/// Guests never read what was prepared for an account.
fn guest_key(t: &Track) -> String {
    format!("{}\0guest", warm_key(t))
}

/// Keeps a guest's source, unless somebody signed in during the lookup.
fn keep_guest(inner: &Inner, warm: &WarmCache, t: &Track, r: Option<&Resolved>) {
    if let Some(r) = r.filter(|_| !inner.signed_in()) {
        keep_warm(warm, guest_key(t), r);
    }
}

impl WarmCacheInner {
    /// Drops every version of the song.
    fn forget(&self, t: &Track) {
        let song = format!("{}\0", dedupe::track_key(t));
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| !k.starts_with(&song));
        self.changed.notify_waiters();
    }
}

type StreamWarmer = Arc<dyn Fn(String) + Send + Sync>;
static STREAM_WARMER: std::sync::RwLock<Option<StreamWarmer>> = std::sync::RwLock::new(None);
pub fn set_stream_warmer(warmer: StreamWarmer) { *STREAM_WARMER.write().unwrap() = Some(warmer); }

/// Songs played lately, kept on disk (oldest dropped above the limit).
fn stream_cache_dir() -> PathBuf {
    paths::cache_dir().join("streams")
}
const STREAM_CACHE_MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// Bigger files are not kept (long mixes).
const STREAM_CACHE_MAX_FILE: u64 = 80 * 1024 * 1024;

fn stream_cache_name(t: &Track) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    dedupe::track_key(t).hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Which local file of a song was dropped as broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokenFile {
    Download,
    CachedStream,
}

/// Complete cache files only; scanned off the UI thread. Partial downloads
/// and cached metadata never make a song available offline.
#[derive(Default)]
pub struct OfflineAudio {
    streams: std::collections::HashSet<String>,
    youtube: std::collections::HashSet<String>,
}

impl OfflineAudio {
    pub fn scan() -> Self {
        Self::scan_dirs(stream_cache_dir(), ytdlp::audio_cache_dir())
    }

    fn scan_dirs(streams: PathBuf, youtube: PathBuf) -> Self {
        fn names(dir: PathBuf, extensions: &[&str]) -> std::collections::HashSet<String> {
            std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
                let p = e.path();
                let meta = e.metadata().ok()?;
                if !meta.is_file() || meta.len() == 0 || !extensions.contains(&p.extension()?.to_str()?) { return None; }
                Some(p.file_stem()?.to_str()?.to_owned())
            }).collect()
        }
        Self {
            streams: names(streams, &["mp3", "m4a", "ogg", "flac", "opus", "wav", "aac"]),
            youtube: names(youtube, &["m4a", "mp3", "webm"]),
        }
    }

    pub fn contains(&self, track: &Track) -> bool {
        self.streams.contains(&stream_cache_name(track))
            || (track.source == ProviderId::YouTube && self.youtube.contains(&track.id))
    }
}

/// The cached file of a song played lately (touched so it stays).
fn stream_cached(t: &Track) -> Option<PathBuf> {
    let dir = stream_cache_dir();
    let name = stream_cache_name(t);
    let p = ["mp3", "m4a", "ogg", "flac", "opus", "wav", "aac"].iter().map(|e| dir.join(format!("{name}.{e}"))).find(|p| p.is_file())?;
    if let Ok(f) = std::fs::File::options().write(true).open(&p) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
    Some(p)
}

/// Maximum number of search queries kept in the in-memory session cache.
const MAX_SEARCH_CACHE: usize = 32;
const SEARCH_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(600);

fn prune_search_cache_locked(
    c: &mut std::collections::HashMap<String, (std::time::Instant, Vec<Track>)>,
    max_keep: usize,
) {
    c.retain(|_, (at, _)| at.elapsed() < SEARCH_CACHE_TTL);
    while c.len() > max_keep {
        let Some(oldest) = c.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else {
            break;
        };
        c.remove(&oldest);
    }
}

fn store_search_cache(
    cache: &std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<Track>)>>,
    key: String,
    tracks: Vec<Track>,
) {
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    prune_search_cache_locked(&mut c, MAX_SEARCH_CACHE.saturating_sub(1));
    c.insert(key, (std::time::Instant::now(), tracks));
}

struct PartGuard(Option<std::path::PathBuf>);
impl Drop for PartGuard {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

async fn write_stream_to_disk(
    mut resp: reqwest::Response,
    tmp: &std::path::Path,
    dest: &std::path::Path,
    max_bytes: u64,
) -> anyhow::Result<()> {
    use std::io::Write;
    if resp.content_length().is_some_and(|n| n > max_bytes) {
        anyhow::bail!("too big");
    }
    if let Some(parent) = tmp.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut guard = PartGuard(Some(tmp.to_path_buf()));
    let mut writer = std::io::BufWriter::with_capacity(64 * 1024, std::fs::File::create(tmp)?);
    let mut written: u64 = 0;
    while let Some(chunk) = resp.chunk().await? {
        written = written.saturating_add(chunk.len() as u64);
        if written > max_bytes {
            anyhow::bail!("too big");
        }
        writer.write_all(&chunk)?;
    }
    writer.flush()?;
    drop(writer);
    std::fs::rename(tmp, dest)?;
    guard.0 = None;
    Ok(())
}

/// Saves a playing stream directly to disk in bounded 64 KiB buffered chunks
/// (never buffering the full audio file in RAM; `.part` is cleaned up on failure).
async fn cache_stream(http: reqwest::Client, t: Track, url: String, mime: Option<String>) {
    // Long songs (over 10 minutes) keep only their link.
    if stream_cached(&t).is_some() || t.duration_ms.is_some_and(|ms| ms > ytdlp::long::LONG_MS) {
        return;
    }
    let ext_of = |m: &str| match m {
        "audio/mp4" | "audio/x-m4a" | "audio/aac" => "m4a",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" => "wav",
        _ => "mp3",
    };
    let r = async {
        let resp = http.get(&url).timeout(std::time::Duration::from_secs(180)).send().await?.error_for_status()?;
        let ctype = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(|s| s.split(';').next().unwrap_or("").trim().to_string());
        let ext = ext_of(mime.as_deref().or(ctype.as_deref()).unwrap_or(""));
        let dir = stream_cache_dir();
        let name = stream_cache_name(&t);
        let tmp = dir.join(format!("{name}.part"));
        let dest = dir.join(format!("{name}.{ext}"));
        write_stream_to_disk(resp, &tmp, &dest, STREAM_CACHE_MAX_FILE).await
    }
    .await;
    match r {
        Ok(()) => {
            let _ = tokio::task::spawn_blocking(|| ytdlp::prune_audio_cache(&stream_cache_dir(), STREAM_CACHE_MAX_BYTES)).await;
        }
        Err(e) => tracing::debug!("stream cache skipped: {e:#}"),
    }
}

/// How many of the next songs in the queue are prepared ahead of time.
pub const UPCOMING_WARM: usize = 5;
/// Of those, how many also load the start of their audio.
const WARM_AUDIO: usize = 2;

/// How long a source found ahead of time is trusted (stream URLs expire).
const WARM_TTL: std::time::Duration = std::time::Duration::from_secs(8 * 60);

/// A source found ahead of time for `key`. While its
/// lookup still runs, waits up to 10 s for completion instead of polling or
/// firing a duplicate resolve.
async fn take_warm(warm: &WarmCache, key: &str) -> Option<Resolved> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let notified = warm.changed.notified();
        {
            let mut w = warm.entries.lock().unwrap_or_else(|e| e.into_inner());
            match w.get(key) {
                None => return None,
                Some((at, _)) if at.elapsed() > WARM_TTL => {
                    w.remove(key);
                    return None;
                }
                // Kept until it expires: next, previous and a replay use it again.
                // A refused link and another picked version remove it.
                Some((_, Some(r))) => return Some(r.clone()),
                Some((_, None)) => {}
            }
        }
        if tokio::time::timeout_at(deadline, notified).await.is_err() {
            return None;
        }
    }
}

/// Remembers where `key` plays from. Previews carry signed URLs that die
/// fast: not kept.
fn keep_warm(warm: &WarmCache, key: String, r: &Resolved) {
    if matches!(r.source, PlaybackSource::Preview { .. }) {
        return;
    }
    {
        let mut w = warm.entries.lock().unwrap_or_else(|e| e.into_inner());
        w.retain(|_, (at, _)| at.elapsed() < WARM_TTL);
        w.insert(key, (std::time::Instant::now(), Some(r.clone())));
    }
    warm.changed.notify_waiters();
}

/// Loads the start of a resolved stream ahead of time. Not under Data Saver;
/// long tracks (over 10 min) keep only their link, no audio.
fn warm_audio(inner: &Inner, t: &Track, r: &Resolved) {
    if inner.config.storage.data_saver || t.duration_ms.is_some_and(|ms| ms > ytdlp::long::LONG_MS) {
        return;
    }
    let PlaybackSource::Stream { url, .. } = &r.source else { return };
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    let url = inner.live_server().map(|s| s.audio_quality_url(url, inner.config.audio.quality)).unwrap_or_else(|| url.clone());
    let warmer = STREAM_WARMER.read().unwrap().clone();
    if let Some(warmer) = warmer {
        warmer(url);
    }
}

/// Result of the resolver for one track.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub track: Track,
    pub source: PlaybackSource,
    pub confidence: f32,
}

impl Resolved {
    /// Not an older answer from before the user picked another version.
    fn fits(&self, pinned: Option<&Track>) -> bool {
        pinned.is_none_or(|p| self.track.source == p.source && self.track.id == p.id)
    }
}

/// One line of import progress, e.g. `IMPORT spotify/playlist ██████░░ 98/142`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportProgress {
    pub label: String,
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportInput {
    /// Playlist URL pasted into the search bar.
    Url(String),
    /// CSV / Spotify JSON export / M3U / M3U8 / XSPF dropped on the window.
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportMatch {
    pub original: Track,
    pub resolved: Option<Resolved>,
}

impl ImportMatch {
    /// The song to store in a playlist: the original metadata plus the id of
    /// the matched source in `external_ids` (so playback needs no new search).
    pub fn to_track(&self) -> Track {
        let mut t = self.original.clone();
        if let Some(r) = &self.resolved {
            if matches!(r.source, PlaybackSource::Preview { .. }) {
                return t;
            }
            let m = &r.track;
            if m.source != t.source {
                t.external_ids.insert(m.source, m.id.clone());
            }
            for (p, id) in &m.external_ids {
                if *p != t.source {
                    t.external_ids.entry(*p).or_insert_with(|| id.clone());
                }
            }
            dedupe::prefer_cover(&mut t.cover_url, &m.cover_url);
            if t.album.is_none() {
                t.album = m.album.clone();
            }
            if t.duration_ms.is_none() {
                t.duration_ms = m.duration_ms;
            }
        }
        t
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportResult {
    pub name: String,
    /// Link the list came from (None for files); pass to `Library::save_import`
    /// so a re-import only adds new songs.
    pub origin: Option<String>,
    /// confidence >= 0.85
    pub sure: Vec<ImportMatch>,
    /// 0.5 ..< 0.85
    pub unsure: Vec<ImportMatch>,
    pub not_found: Vec<ImportMatch>,
    /// Every song in the list's own order: found ones carry the id of their
    /// source, the rest stay as metadata (found later, when played).
    pub ordered: Vec<Track>,
}

impl ImportResult {
    /// Tracks to store for the given matches, in order.
    pub fn tracks_of<'a>(matches: impl IntoIterator<Item = &'a ImportMatch>) -> Vec<Track> {
        matches.into_iter().map(ImportMatch::to_track).collect()
    }
}

#[derive(Clone)]
struct Inner {
    config: Arc<Config>,
    mode: BackendMode,
    http: reqwest::Client,
    providers: Arc<Providers>,
    cooldowns: Arc<Cooldowns>,
    resolver: Arc<Resolver>,
    /// Only set in `BackendMode::Server`.
    server: Option<ServerClient>,
    server_providers: Option<Vec<ProviderId>>,
    /// The server rates YouTube uploads in its search (`capability::RATINGS`).
    server_rates: bool,
    /// The server supports wrong-song alternatives & reporting (`capability::WRONG_SONG`).
    server_wrong_song: bool,
    /// The server supports taste tag enrichment & collaborative filtering (`capability::TASTE`).
    server_taste: bool,
    /// The server supports the full server-side Taste Engine (`capability::TASTE_ENGINE`).
    server_taste_engine: bool,
    /// The server has shared songs for searched themes (`capability::TASTE_THEME`).
    server_taste_theme: bool,
    covers: Arc<CoverCache>,
    lyrics_cache: Arc<LyricsCache>,
}

pub struct Backend {
    /// Current setup; replaced as a whole by `set_config`.
    inner: std::sync::RwLock<Arc<Inner>>,
    downloads: Arc<downloads::Downloads>,
    /// Audio files dropped onto playlists (same index format as downloads).
    imports: Arc<downloads::Downloads>,
    /// Music folders on this computer, read in place.
    local: Arc<local_library::LocalLibrary>,
    /// Recent search results (query -> when, songs): repeated searches do
    /// not hit the sources again for 10 minutes.
    search_cache: Arc<std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<Track>)>>>,
    /// Deezer ratings of YouTube uploads (see [`rating`]).
    ratings: rating::RatingCache,
    /// Sources found ahead of time (mouse resting on a song, top search
    /// hits): song key -> when, result. A click then starts without waiting
    /// for the resolve round trip. `None` while it is still being looked up.
    warm: WarmCache,
    /// Running downloads by song key, for the progress ring.
    dl_progress: Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<downloads::Progress>>>>,
    download_queue: Arc<downloads::DownloadQueue>,
    rt: Option<tokio::runtime::Runtime>,
}

fn user_agent(config: &Config) -> String {
    format!("Glyph/{} (+https://github.com/{})", updater::current_version(), config.updates.repo)
}

fn config_needs_rebuild(old: &Config, new: &Config) -> bool {
    old.effective_server_url() != new.effective_server_url()
        || old.providers != new.providers
        || old.keys != new.keys
        || old.storage.cache_limit_mb != new.storage.cache_limit_mb
        || old.updates.repo != new.updates.repo
}

impl Backend {
    /// A song really started playing: its cached YouTube file stays (files
    /// only loaded ahead leave the cache after two days).
    pub fn note_played(&self, track: &Track) {
        let id = if track.source == ProviderId::YouTube {
            Some(track.id.clone())
        } else {
            let resolver = &self.cur().resolver;
            resolver.pinned_override(track).filter(|p| p.source == ProviderId::YouTube).map(|p| p.id)
                .or_else(|| resolver.cached_at(track, ProviderId::YouTube).map(|(m, _)| m.id))
        };
        if let Some(id) = id {
            std::thread::spawn(move || ytdlp::mark_played(&id));
        }
    }

    /// Loads config side effects (cache dirs), checks `/v1/health` if a server
    /// is configured and decides the [`BackendMode`].
    pub async fn new(config: Config) -> anyhow::Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("glyph-core")
            .enable_all()
            .build()?;
        storage::set_downloads_dir(config.storage.download_dir.as_deref().map(PathBuf::from));
        cover::set_data_saver(config.storage.data_saver);
        let inner = rt.spawn(Inner::build(config, None, None)).await.map_err(|e| anyhow!("backend start failed: {e}"))??;
        let downloads = Arc::new(downloads::Downloads::load(storage::downloads_dir()));
        let imports = Arc::new(downloads::Downloads::load(storage::imports_dir()));
        let local = Arc::new(rt.spawn_blocking(local_library::LocalLibrary::load).await.unwrap_or_default());
        let download_queue = Arc::new(downloads::DownloadQueue::default());
        download_queue.configure(if inner.config.storage.data_saver { 1 } else { inner.config.audio.download_parallelism }, inner.config.audio.download_adaptive);
        Ok(Self {
            download_queue,
            inner: std::sync::RwLock::new(Arc::new(inner)),
            downloads,
            imports,
            local,
            search_cache: Default::default(),
            ratings: rating::load_cache(),
            warm: Default::default(),
            dl_progress: Default::default(),
            rt: Some(rt),
        })
    }

    /// Runs `fut` on the backend runtime; the returned future can be awaited
    /// from any executor (tokio's `JoinHandle` is executor-agnostic).
    fn spawn<T, F>(&self, fut: F) -> impl Future<Output = Result<T>> + 'static
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let handle = self.rt.as_ref().expect("runtime alive").spawn(fut);
        async move { handle.await.map_err(|e| anyhow!("backend task failed: {e}")) }
    }

    pub fn server_auth_required(&self) -> bool { self.cur().server.as_ref().is_some_and(|s| s.auth_required()) }
    pub fn server_media_credentials(&self) -> Option<(String,String)> { self.cur().server.as_ref().and_then(|s| s.media_credentials()) }

    pub fn mode(&self) -> BackendMode {
        self.cur().mode.clone()
    }

    /// Current config (after the latest [`Backend::set_config`]).
    pub fn config(&self) -> Arc<Config> {
        self.cur().config.clone()
    }

    fn cur(&self) -> Arc<Inner> {
        self.inner.read().unwrap().clone()
    }

    /// Applies a changed config without restarting: provider set, priority and
    /// server URL are re-evaluated (health check included) only when relevant
    /// backend settings changed; otherwise the active config swaps in place so
    /// UI/audio toggles (e.g. EQ, theme, playback) never block on `/v1/health`
    /// or wipe caches.
    pub async fn set_config(&self, config: Config) -> anyhow::Result<()> {
        cover::set_data_saver(config.storage.data_saver);
        glyph_protocol::service::set_domain(&config.service_domain);
        let old = self.cur();
        if !config_needs_rebuild(&old.config, &config) {
            let quality_changed = old.config.audio.quality != config.audio.quality
                || old.config.storage.data_saver != config.storage.data_saver;
            self.download_queue.configure(
                if config.storage.data_saver { 1 } else { config.audio.download_parallelism },
                config.audio.download_adaptive,
            );
            let mut next = (*old).clone();
            next.config = Arc::new(config);
            *self.inner.write().unwrap() = Arc::new(next);
            if quality_changed {
                self.warm.entries.lock().unwrap_or_else(|e| e.into_inner()).clear();
                self.warm.changed.notify_waiters();
            }
            return Ok(());
        }
        self.rebuild_config(config).await
    }

    async fn rebuild_config(&self, config: Config) -> anyhow::Result<()> {
        let old = self.cur();
        let cooldowns = old.cooldowns.clone();
        let cache = old.resolver.cache().clone();
        let inner = self.spawn(Inner::build(config, Some(cooldowns), Some(cache))).await??;
        self.download_queue.configure(if inner.config.storage.data_saver { 1 } else { inner.config.audio.download_parallelism }, inner.config.audio.download_adaptive);
        *self.inner.write().unwrap() = Arc::new(inner);
        self.warm.entries.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.warm.changed.notify_waiters();
        self.search_cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        Ok(())
    }

    /// Re-probes the configured server (`/v1/health`) and refreshes the active
    /// backend state when an offline/outage server comes back after an update.
    pub async fn refresh_server(&self) -> anyhow::Result<bool> {
        let old = self.cur();
        let Some(client) = old.server.as_ref() else {
            return Ok(false);
        };
        let url = client.base_url().to_string();
        let probe = client.clone();
        match self.spawn(async move { probe.check_compat().await }).await? {
            Ok(Compat::Compatible(h)) => {
                // Reuse the live connection pool, caches and rate-limit state.
                // A concurrent server switch must win over a late probe.
                let mut current = self.inner.write().unwrap();
                if !current.server.as_ref().is_some_and(|s| s.same_session(client)) {
                    return Ok(false);
                }
                let mut next = (**current).clone();
                next.apply_health(url, h);
                let changed = next.mode != current.mode || next.server_providers != current.server_providers
                    || next.server_rates != current.server_rates;
                *current = Arc::new(next);
                drop(current);
                if changed {
                    self.warm.entries.lock().unwrap_or_else(|e| e.into_inner()).clear();
                    self.warm.changed.notify_waiters();
                    self.search_cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
                }
                Ok(true)
            }
            Ok(Compat::Incompatible(h)) => Err(anyhow!(
                "incompatible server protocol {} (expected {})",
                h.protocol_version,
                glyph_protocol::PROTOCOL_VERSION
            )),
            Err(_) => Ok(false),
        }
    }

    /// Unified search over all enabled providers, results arrive as they come
    /// in (already de-duplicated across providers). Ends with `SearchEvent::Done`.
    ///
    /// A song that was already sent by an earlier provider is sent again with
    /// the merged `external_ids` (same `source` + `id`): replace by that key.
    pub fn search(&self, query: &str) -> BoxStream<'static, SearchEvent> {
        self.search_page(query, 0)
    }

    /// [`Self::search`] for result page `page` (0 = first): further results
    /// while the user scrolls. Only sources that can page answer later pages.
    pub fn search_page(&self, query: &str, page: usize) -> BoxStream<'static, SearchEvent> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let inner = self.cur();
        let q = query.trim().to_string();
        let route = if inner.config.providers.local_search || inner.live_server().is_none() { "local" } else { "server" };
        let key = format!("{route}:{} #p{page}", q.to_lowercase());
        let cache = self.search_cache.clone();
        let hit = cache
            .lock()
            .unwrap()
            .get(&key)
            .filter(|(at, v)| at.elapsed() < std::time::Duration::from_secs(600) && !v.is_empty())
            .map(|(_, v)| v.clone());
        if let Some(tracks) = hit {
            let provider = tracks.first().map(|t| t.source).unwrap_or(ProviderId::Deezer);
            let _ = tx.send(SearchEvent::Results { provider, tracks });
            let _ = tx.send(SearchEvent::Done);
            return futures::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|v| (v, rx)) }).boxed();
        }
        // Cleared when the search falls back to the local sources.
        let server_rated = Arc::new(std::sync::atomic::AtomicBool::new(route == "server" && inner.server_rates));
        let enabled = inner.config.providers.enabled.clone();
        let tx = {
            let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<SearchEvent>();
            let fwd = tx.clone();
            let (http, ratings) = (inner.http.clone(), self.ratings.clone());
            let server_rated = server_rated.clone();
            let enabled = enabled.clone();
            self.rt.as_ref().expect("runtime alive").spawn(async move {
                // Keep one ordered copy for rating and caching. Updated provider
                // results replace their original entry without scanning the list.
                let mut seen: Vec<Track> = Vec::new();
                let mut positions = std::collections::HashMap::new();
                loop {
                    let ev = tokio::select! {
                        biased;
                        _ = fwd.closed() => break,
                        ev = out_rx.recv() => match ev { Some(ev) => ev, None => break },
                    };
                    let Some(mut ev) = filter_search_event(ev, &enabled) else { continue };
                    match &mut ev {
                        SearchEvent::Results { tracks, .. } => {
                            rating::apply_cached(&ratings, tracks);
                            rating::remember_tracks(&ratings, tracks);
                            for t in tracks.iter() {
                                let index = *positions.entry((t.source, t.id.clone())).or_insert(seen.len());
                                if index == seen.len() {
                                    seen.push(t.clone());
                                } else {
                                    seen[index] = t.clone();
                                }
                            }
                        }
                        // Before the end: ask Deezer about the YouTube songs
                        // nothing rated yet; each answer replaces its song.
                        // A server that rates has done this already.
                        SearchEvent::Done if !server_rated.load(std::sync::atomic::Ordering::Relaxed) && enabled.contains(&ProviderId::Deezer) => {
                            let mut upgrades = Vec::new();
                            let send = |t: Track| {
                                upgrades.push(t.clone());
                                let _ = fwd.send(SearchEvent::Results { provider: ProviderId::Deezer, tracks: vec![t] });
                            };
                            tokio::select! {
                                biased;
                                _ = fwd.closed() => break,
                                _ = rating::rate_unknown(&http, &ratings, &seen, send) => {}
                            }
                            for t in upgrades {
                                if let Some(&index) = positions.get(&(t.source, t.id.clone())) {
                                    seen[index] = t;
                                }
                            }
                        }
                        _ => {}
                    }
                    if matches!(ev, SearchEvent::Done) {
                        store_search_cache(&cache, key, seen);
                        let _ = fwd.send(ev);
                        break;
                    }
                    if fwd.send(ev).is_err() {
                        break;
                    }
                }
            });
            out_tx
        };
        self.rt.as_ref().expect("runtime alive").spawn(async move {
            let work = async {
                let alt = (page == 0)
                    .then(|| glyph_protocol::taste::split_artist_query(&q).map(|s| s.alt_query))
                    .flatten()
                    .filter(|a| !a.eq_ignore_ascii_case(&q));
                if let Some(server) = inner.live_server().filter(|_| !inner.config.providers.local_search) {
                    // The server already expands `split_artist_query` internally; send one request.
                    match server.search_into(&q, page, &tx).await {
                        Ok(true) => return,
                        Ok(false) => {
                            let _ = tx.send(SearchEvent::Done);
                            return;
                        }
                        Err(e) => {
                            // The official server is out: search from here instead.
                            if outage::note(server.base_url(), &e).await.is_some() {
                                tracing::warn!("server search failed, searching locally: {e}");
                                server_rated.store(false, std::sync::atomic::Ordering::Relaxed);
                            } else {
                                tracing::warn!("server search failed: {e}");
                                let err_provider = enabled.first().copied().unwrap_or(ProviderId::Deezer);
                                let _ = tx.send(SearchEvent::ProviderError { provider: err_provider, message: format!("server search failed: {e}") });
                                let _ = tx.send(SearchEvent::Done);
                                return;
                            }
                        },
                    }
                }
                if let Some(alt_q) = alt {
                    let mut ev1 = inner.resolver.search_stream(&q, 0);
                    let mut ev2 = inner.resolver.search_stream(&alt_q, 0);
                    let (mut d1, mut d2) = (false, false);
                    while !d1 || !d2 {
                        let ev = tokio::select! {
                            r = ev1.recv(), if !d1 => match r {
                                Some(SearchEvent::Done) | None => { d1 = true; continue; }
                                Some(e) => e,
                            },
                            r = ev2.recv(), if !d2 => match r {
                                Some(SearchEvent::Done) | None => { d2 = true; continue; }
                                Some(e) => e,
                            },
                        };
                        if tx.send(ev).is_err() {
                            return;
                        }
                    }
                    let _ = tx.send(SearchEvent::Done);
                    return;
                }
                let mut events = inner.resolver.search_stream(&q, page);
                while let Some(ev) = events.recv().await {
                    let done = ev == SearchEvent::Done;
                    if tx.send(ev).is_err() || done {
                        break;
                    }
                }
            };
            // Dropping the UI search stream aborts pending server requests too.
            tokio::select! { biased; _ = tx.closed() => {}, _ = work => {} }
        });
        futures::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|v| (v, rx)) }).boxed()
    }

    /// Best legal full source (or a preview) for a track. Downloaded and
    /// imported songs play from their local file.
    pub async fn resolve(&self, track: &Track) -> anyhow::Result<Option<Resolved>> {
        self.resolve_playback(track, false).await
    }

    async fn resolve_playback(&self, track: &Track, refresh: bool) -> anyhow::Result<Option<Resolved>> {
        if let Some((path, provider)) = self.local_file(track) {
            let mime = Some(downloads::mime_of(&path).to_string());
            let source = PlaybackSource::Stream { provider, url: path.to_string_lossy().into_owned(), mime };
            return Ok(Some(Resolved { track: track.clone(), source, confidence: 1.0 }));
        }
        // Disk and prefetch entries may contain authenticated YouTube audio
        // from before sign-out. Explicitly saved files above remain available.
        if self.account().is_none() {
            if connectivity::platform_online() == Some(false) { return Ok(None); }
            let pinned = self.cur().resolver.pinned_override(track);
            let (inner, track, warm) = (self.cur(), track.clone(), self.warm.clone());
            return self.spawn(async move {
                let ready = if refresh { None } else { take_warm(&warm, &guest_key(&track)).await }.filter(|r| r.fits(pinned.as_ref()));
                if ready.is_some() { return Ok(ready); }
                let r = inner.resolve(&track).await?;
                keep_guest(&inner, &warm, &track, r.as_ref());
                Ok::<_, anyhow::Error>(r)
            }).await?;
        }
        // Spatial audio on and the song has a real multichannel version.
        if let Some(r) = self.spatial_source(track).await {
            return Ok(Some(r));
        }
        // Played lately: straight from the disk cache (unless the user pinned
        // a different source for this song).
        let pinned = self.cur().resolver.pinned_override(track);
        let yt_cache = match &pinned {
            Some(p) if p.source == ProviderId::YouTube => ytdlp::cached_audio(&p.id),
            Some(_) => None,
            None => (track.source == ProviderId::YouTube).then(|| ytdlp::cached_audio(&track.id)).flatten(),
        };
        if let Some(path) = stream_cached(track).or(yt_cache) {
            let mime = Some(downloads::mime_of(&path).to_string());
            let provider = pinned.as_ref().map(|p| p.source).unwrap_or(track.source);
            let source = PlaybackSource::Stream { provider, url: path.to_string_lossy().into_owned(), mime };
            return Ok(Some(Resolved { track: track.clone(), source, confidence: 1.0 }));
        }
        if connectivity::platform_online() == Some(false) { return Ok(None); }
        let (inner, track, warm) = (self.cur(), track.clone(), self.warm.clone());
        self.spawn(async move {
            // An in-flight prefetch from before a mode switch must not send
            // a locally selected YouTube track back through the server.
            let mut r = if inner.youtube_local() {
                inner.resolve(&track).await?
            } else {
                let key = warm_key(&track);
                // A version picked by the user wins over an older answer.
                let ready = if refresh { None } else { take_warm(&warm, &key).await }
                    .filter(|r| r.fits(pinned.as_ref()));
                match ready {
                    Some(r) => {
                        // The stream needs a valid session, like a fresh lookup.
                        inner.media_session().await;
                        Some(r)
                    }
                    None => {
                        let r = inner.resolve(&track).await?;
                        if let Some(r) = &r { keep_warm(&warm, key, r); }
                        r
                    }
                }
            };
            if let (Some(server), Some(resolved)) = (inner.live_server(), r.as_mut()) {
                if let PlaybackSource::Stream { url, .. } | PlaybackSource::Preview { url, .. } = &mut resolved.source {
                    let effective_q = if inner.config.storage.data_saver {
                        config::AudioQuality::Low
                    } else {
                        inner.config.audio.quality
                    };
                    *url = server.audio_quality_url(url, effective_q);
                }
            }
            // Keep a copy of what plays now for replays (YouTube has its own cache).
            if let Some(Resolved { source: PlaybackSource::Stream { url, mime, .. }, .. }) = &r {
                if url.starts_with("http") && !url.contains("/v1/audio/")
                    && inner.config.audio.quality != config::AudioQuality::Auto
                    && !inner.config.storage.data_saver
                    && glyph_protocol::network::class() == glyph_protocol::network::Class::Fast {
                    tokio::spawn(cache_stream(inner.http.clone(), track.clone(), url.clone(), mime.clone()));
                }
            }
            Ok::<_, anyhow::Error>(r)
        })
        .await?
    }

    /// Pre-checks a queued track: asks the server with `queue_check: true`
    /// (so the server retries up to 5 times on failure and records unavailable
    /// songs globally) and warms the local resolve cache when found.
    pub async fn check_queue_track(&self, track: &Track) -> anyhow::Result<Option<Resolved>> {
        if let Some((path, provider)) = self.local_file(track) {
            let mime = Some(downloads::mime_of(&path).to_string());
            let source = PlaybackSource::Stream { provider, url: path.to_string_lossy().into_owned(), mime };
            return Ok(Some(Resolved { track: track.clone(), source, confidence: 1.0 }));
        }
        if self.account().is_none() {
            if connectivity::platform_online() == Some(false) { return Err(anyhow::anyhow!("offline")); }
            let (inner, track, warm) = (self.cur(), track.clone(), self.warm.clone());
            return self.spawn(async move {
                let r = inner.resolve_with_opts(&track, true).await?;
                keep_guest(&inner, &warm, &track, r.as_ref());
                Ok::<_, anyhow::Error>(r)
            }).await?;
        }
        let pinned = self.cur().resolver.pinned_override(track);
        let yt_cache = match &pinned {
            Some(p) if p.source == ProviderId::YouTube => ytdlp::cached_audio(&p.id),
            Some(_) => None,
            None => (track.source == ProviderId::YouTube).then(|| ytdlp::cached_audio(&track.id)).flatten(),
        };
        if let Some(path) = stream_cached(track).or(yt_cache) {
            let mime = Some(downloads::mime_of(&path).to_string());
            let provider = pinned.as_ref().map(|p| p.source).unwrap_or(track.source);
            let source = PlaybackSource::Stream { provider, url: path.to_string_lossy().into_owned(), mime };
            return Ok(Some(Resolved { track: track.clone(), source, confidence: 1.0 }));
        }
        if connectivity::platform_online() == Some(false) {
            return Err(anyhow::anyhow!("offline"));
        }
        let (inner, track, warm) = (self.cur(), track.clone(), self.warm.clone());
        self.spawn(async move {
            let r = inner.resolve_with_opts(&track, true).await?;
            // A link found by this device's own extractor is only checked here;
            // playing it needs the registration a real lookup does.
            if let Some(res) = r.as_ref().filter(|_| !inner.local_youtube_on()) {
                keep_warm(&warm, warm_key(&track), res);
            }
            Ok::<_, anyhow::Error>(r)
        })
        .await?
    }

    /// Search and album listings often omit the contributors of a Deezer track.
    pub async fn track_artists(&self, ids: Vec<u64>) -> std::collections::BTreeMap<u64, String> {
        use futures::{stream, StreamExt};
        if ids.is_empty() || ids.len() > 8 || ids.contains(&0) || connectivity::platform_online() == Some(false) {
            return Default::default();
        }
        let inner = self.cur();
        self.spawn(async move {
            if let Some(server) = inner.live_server().filter(|_| !inner.config.providers.local_search) {
                return server.track_artists(&ids).await.unwrap_or_default();
            }
            let Some(deezer) = inner.providers.deezer.as_ref() else { return Default::default() };
            stream::iter(ids)
                .map(|id| async move {
                    let track = deezer.track_by_id(&id.to_string()).await.ok()?;
                    (track.id == id.to_string() && track.artist != "Unknown").then_some((id, track.artist))
                })
                .buffer_unordered(3)
                .filter_map(futures::future::ready)
                .collect::<std::collections::BTreeMap<_, _>>()
                .await
        }).await.unwrap_or_default()
    }

    /// Queries the server for which tracks in `tracks` are currently marked
    /// unavailable globally. Returns `Some(keys)` on server reply, `None` when
    /// offline or unreachable.
    pub async fn tracks_availability(&self, tracks: Vec<Track>) -> Option<Vec<String>> {
        if tracks.is_empty() {
            return Some(Vec::new());
        }
        if connectivity::platform_online() == Some(false) {
            return None;
        }
        let inner = self.cur();
        let server = inner.live_server()?.clone();
        let queries: Vec<glyph_protocol::TrackAvailabilityQuery> = tracks
            .into_iter()
            .filter(|t| self.local_file(t).is_none() && !t.title.trim().is_empty() && !t.artist.trim().is_empty())
            .take(200)
            .map(|t| glyph_protocol::TrackAvailabilityQuery {
                key: dedupe::track_key(&t),
                title: t.title,
                artist: t.artist,
            })
            .collect();
        if queries.is_empty() {
            return Some(Vec::new());
        }
        self.spawn(async move {
            server.tracks_availability(&queries).await.ok()
        })
        .await
        .ok()
        .flatten()
    }

    /// Reports or clears a track's global unavailable status on the server
    /// (best-effort, fire-and-forget).
    pub fn report_track_unavailable(&self, track: Track, unavailable: bool, reason: Option<&'static str>) {
        if self.local_file(&track).is_some()
            || track.title.trim().is_empty()
            || track.artist.trim().is_empty()
            || connectivity::platform_online() == Some(false)
        {
            return;
        }
        let Some(rt) = self.rt.as_ref() else { return };
        let inner = self.cur();
        let Some(server) = inner.live_server() else { return };
        let server = server.clone();
        rt.spawn(async move {
            let _ = server.report_track_unavailable(&track, unavailable, reason).await;
        });
    }

    /// Looks up the source of `tracks` in the background so that playing
    /// them starts right away (fire and forget; at most 3 at once).
    pub fn warm(&self, tracks: Vec<Track>) {
        self.warm_n(tracks, 3);
    }

    /// [`Self::warm`] for up to `n` songs.
    fn warm_n(&self, tracks: Vec<Track>, n: usize) {
        if self.account().is_none() { return; }
        let Some(rt) = self.rt.as_ref() else { return };
        for (i, t) in tracks.into_iter().filter(|t| self.local_file(t).is_none()).take(n).enumerate() {
            // The audio itself only for the songs most likely to play next.
            let audio = i < WARM_AUDIO;
            let key = warm_key(&t);
            let inner = self.cur();
            {
                let mut w = self.warm.entries.lock().unwrap_or_else(|e| e.into_inner());
                match w.get(&key) {
                    Some((at, found)) if at.elapsed() < WARM_TTL => {
                        // The queue check found the source but loads no audio.
                        if let Some(r) = found.as_ref().filter(|_| audio) { warm_audio(&inner, &t, r); }
                        continue;
                    }
                    _ => {}
                }
                w.retain(|_, (at, _)| at.elapsed() < WARM_TTL);
                w.insert(key.clone(), (std::time::Instant::now(), None));
            }
            let cache = self.warm.clone();
            rt.spawn(async move {
                let r = inner.resolve(&t).await.ok().flatten();
                if let Some(r) = r.as_ref().filter(|_| audio) { warm_audio(&inner, &t, r); }
                {
                    let mut w = cache.entries.lock().unwrap_or_else(|e| e.into_inner());
                    match r {
                        // Previews carry signed URLs that die fast: not kept.
                        Some(r) if !matches!(r.source, PlaybackSource::Preview { .. }) => {
                            w.insert(key, (std::time::Instant::now(), Some(r)));
                        }
                        _ => {
                            w.remove(&key);
                        }
                    }
                }
                cache.changed.notify_waiters();
            });
        }
    }

    /// Resolves and prewarms one track's audio start, returning `true` when a
    /// playable source is ready (or already cached on disk/memory).
    pub async fn warm_one(&self, track: &Track) -> bool {
        if self.account().is_none() { return self.local_file(track).is_some(); }
        if self.local_file(track).is_some() || stream_cached(track).is_some() {
            return true;
        }
        if connectivity::platform_online() == Some(false) {
            return false;
        }
        let key = warm_key(track);
        let in_flight = {
            let mut w = self.warm.entries.lock().unwrap_or_else(|e| e.into_inner());
            w.retain(|_, (at, _)| at.elapsed() < WARM_TTL);
            match w.get(&key) {
                Some((_, Some(_))) => return true,
                Some((_, None)) => true,
                None => {
                    w.insert(key.clone(), (std::time::Instant::now(), None));
                    false
                }
            }
        };
        if in_flight {
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                let notified = self.warm.changed.notified();
                {
                    let w = self.warm.entries.lock().unwrap_or_else(|e| e.into_inner());
                    match w.get(&key) {
                        None => return false,
                        Some((at, _)) if at.elapsed() > WARM_TTL => return false,
                        Some((_, Some(_))) => return true,
                        Some((_, None)) => {}
                    }
                }
                if tokio::time::timeout_at(deadline, notified).await.is_err() {
                    return false;
                }
            }
        }
        let (inner, cache, t) = (self.cur(), self.warm.clone(), track.clone());
        let ok = self
            .spawn(async move {
                let r = inner.resolve(&t).await.ok().flatten();
                if let Some(r) = &r { warm_audio(&inner, &t, r); }
                let ready = r.is_some();
                {
                    let mut w = cache.entries.lock().unwrap_or_else(|e| e.into_inner());
                    match r {
                        Some(r) if !matches!(r.source, PlaybackSource::Preview { .. }) => {
                            w.insert(key, (std::time::Instant::now(), Some(r)));
                        }
                        _ => {
                            w.remove(&key);
                        }
                    }
                }
                cache.changed.notify_waiters();
                ready
            })
            .await
            .unwrap_or(false);
        ok
    }

    /// A fresh 30 s preview straight from Deezer (signed URLs expire after
    /// minutes; a cached one from a server can already be dead).
    pub async fn refresh_preview(&self, track: &Track) -> anyhow::Result<Option<Resolved>> {
        let (inner, track) = (self.cur(), track.clone());
        self.spawn(async move { Ok(inner.resolver.resolve_preview(&track).await) }).await?
    }

    /// Bypass prefetched links after a refused stream, including queue checks
    /// that were still resolving when the refusal arrived.
    pub async fn refresh_source(&self, track: &Track, access_refused: bool) -> anyhow::Result<Option<Resolved>> {
        ytdlp::forget_urls();
        self.warm.forget(track);
        if let Some(server) = self.cur().live_server().cloned() {
            self.spawn(async move { account::renew_media_access(&server, access_refused).await }).await?;
        }
        self.resolve_playback(track, true).await
    }

    /// The server could not stream `track` (its Companion is off or refused
    /// it): YouTube moves to this device for a while and the song is looked
    /// up again, so it plays from here: with r-dlp or yt-dlp, else in the
    /// YouTube player. `false` when it cannot (not the official server, or
    /// YouTube switched off) or already did.
    pub fn youtube_here_instead(&self) -> bool {
        if self.account().is_none() { return false; }
        let inner = self.cur();
        let Some(server) = inner.live_server() else { return false };
        if !inner.config.providers.enabled.contains(&glyph_protocol::ProviderId::YouTube) || crate::outage::companion_out() {
            return false;
        }
        if inner.youtube_ready() {
            !inner.local_youtube_on() && crate::outage::move_youtube_here(server.base_url())
        } else {
            crate::outage::move_youtube_to_player(server.base_url())
        }
    }

    /// Resolves one exact candidate `(source, id)` directly (for 30-second
    /// previews in "Not the right one" without hitting generic caches).
    pub async fn resolve_exact(&self, candidate: &Track) -> anyhow::Result<Option<Resolved>> {
        let (inner, candidate) = (self.cur(), candidate.clone());
        self.spawn(async move {
            let mut r = inner.resolve_exact(&candidate).await?;
            if let (Some(server), Some(resolved)) = (inner.live_server(), r.as_mut()) {
                if let PlaybackSource::Stream { url, .. } | PlaybackSource::Preview { url, .. } = &mut resolved.source {
                    let effective_q = if inner.config.storage.data_saver {
                        config::AudioQuality::Low
                    } else {
                        inner.config.audio.quality
                    };
                    *url = server.audio_quality_url(url, effective_q);
                }
            }
            Ok::<_, anyhow::Error>(r)
        })
        .await?
    }

    /// Resolves official slowed / sped up versions for a song via the server cache.
    pub async fn resolve_versions(&self, track: &Track) -> anyhow::Result<serde_json::Value> {
        let (inner, track) = (self.cur(), track.clone());
        self.spawn(async move {
            let Some(server) = inner.server.as_ref() else {
                return Ok(serde_json::json!({ "versions": [], "cached": false }));
            };
            server.resolve_versions(&track).await
        })
        .await?
    }

    /// Records a listener's chosen official version in the server cache.
    pub async fn pick_version(
        &self,
        base: &Track,
        version: &Track,
        label: String,
        kind: String,
    ) -> anyhow::Result<serde_json::Value> {
        let (inner, base, version) = (self.cur(), base.clone(), version.clone());
        self.spawn(async move {
            let Some(server) = inner.server.as_ref() else {
                return Ok(serde_json::json!({ "ok": false, "versions": [] }));
            };
            server.pick_version(&base, &version, &label, &kind).await
        })
        .await?
    }

    /// Fetches candidate replacement matches for a song the listener marked as wrong.
    pub async fn match_alternatives(
        &self,
        track: &Track,
        query: Option<String>,
    ) -> anyhow::Result<glyph_protocol::MatchAlternativesResponse> {
        let (inner, track) = (self.cur(), track.clone());
        let dl_provider = self.downloads.local(&track).map(|(_, p)| p);
        self.spawn(async move {
            let mut resp = inner.match_alternatives(&track, query).await?;
            if resp.current_source.is_none() {
                if let Some(p) = dl_provider {
                    resp.current_source = Some(p);
                }
            }
            Ok::<_, anyhow::Error>(resp)
        })
        .await?
    }

    /// Saves a personal local override so `original` resolves & downloads from `chosen`
    /// immediately on this device (even before global consensus changes the server).
    pub fn set_pinned_match(&self, original: &Track, chosen: &Track) {
        self.cur().resolver.set_pinned(original, chosen);
        self.clear_stream_cache_for(original);
    }

    /// The version the user picked for `original` on this device, if any.
    pub fn pinned_match(&self, original: &Track) -> Option<Track> {
        self.cur().resolver.pinned_override(original)
    }

    /// Drops any warm-resolved entry or cached audio stream file for `track`.
    pub fn clear_stream_cache_for(&self, track: &Track) {
        self.warm.forget(track);
        let dir = stream_cache_dir();
        let name = stream_cache_name(track);
        for ext in ["mp3", "m4a", "ogg", "flac", "opus", "wav", "aac"] {
            let p = dir.join(format!("{name}.{ext}"));
            if p.is_file() {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    /// Reports a wrong-song selection to the server's consensus store (no-op if
    /// offline or if the connected server does not support `wrong_song`).
    pub async fn report_wrong_match(
        &self,
        req: glyph_protocol::WrongMatchReportRequest,
    ) -> anyhow::Result<Option<glyph_protocol::WrongMatchReportResponse>> {
        let inner = self.cur();
        self.spawn(async move { inner.report_wrong_match(&req).await }).await?
    }

    /// YouTube plays through a local yt-dlp (prefetching is worth it).
    pub fn local_youtube(&self) -> bool {
        self.cur().local_youtube_on()
    }

    /// Keeps the account's media access from running out (called every minute).
    pub fn keep_media_access(&self) {
        let (Some(rt), inner) = (self.rt.as_ref(), self.cur()) else { return };
        rt.spawn(async move {
            if let Some(server) = inner.live_server() {
                account::renew_media_access_early(server).await;
            }
        });
    }

    /// The Glyph server songs stream through now, `None` when they play from
    /// this device or nobody is signed in.
    pub fn media_server(&self) -> Option<String> {
        let inner = self.cur();
        if !inner.signed_in() || inner.local_youtube_on() { return None; }
        inner.live_server().map(|s| s.base_url().to_string())
    }

    /// Resolves the next songs in the background so they start without
    /// waiting for yt-dlp (fire and forget; at most [`ytdlp::MAX_BATCH`]).
    /// Songs already downloaded are skipped.
    pub fn prefetch(&self, tracks: Vec<Track>) {
        let inner = self.cur();
        if !inner.local_youtube_on() {
            // Playing through the server: find the next songs' sources now and
            // load the start of each, so pressing next or a click plays at once.
            // Downloaded songs are skipped (they are on the disk already).
            if !inner.config.storage.data_saver {
                self.warm_n(tracks, UPCOMING_WARM);
            }
            return;
        }
        let tracks: Vec<Track> =
            tracks.into_iter().filter(|t| self.local_file(t).is_none()).take(ytdlp::MAX_BATCH).collect();
        if tracks.is_empty() {
            return;
        }
        if let Some(rt) = self.rt.as_ref() {
            rt.spawn(async move { inner.prefetch(tracks).await });
        }
    }

    /// yt-dlp found / version / JS runtime, for the settings page.
    pub async fn ytdlp_status(&self) -> anyhow::Result<ytdlp::YtDlpStatus> {
        let configured = self.cur().config.providers.ytdlp_path.clone();
        let http = self.cur().http.clone();
        self.spawn(async move {
            tokio::time::timeout(std::time::Duration::from_secs(15), ytdlp::status_with_updates(configured.as_deref(), &http))
                .await.map_err(|_| anyhow!("yt-dlp did not respond within 15 seconds. Try again or reinstall yt-dlp."))
        }).await?
    }

    /// Downloads the official yt-dlp release for this OS into the data dir
    /// (SHA-256 checked) and re-evaluates the providers so YouTube picks it up.
    pub async fn install_ytdlp(&self) -> anyhow::Result<ytdlp::YtDlpStatus> {
        let inner = self.cur();
        self.spawn(async move { ytdlp::install(&inner.http).await }).await??;
        self.rebuild_config(Config::clone(&self.config())).await?;
        self.ytdlp_status().await
    }

    /// r-dlp found / version / release availability, for the Sources page.
    pub async fn rdlp_status(&self) -> anyhow::Result<ytnative::RdlpStatus> {
        let configured = self.cur().config.providers.rdlp_path.clone();
        let http = self.cur().http.clone();
        self.spawn(async move {
            tokio::time::timeout(std::time::Duration::from_secs(15), ytnative::status_with_updates(configured.as_deref(), &http))
                .await.map_err(|_| anyhow!("r-dlp did not respond within 15 seconds. Try again or reinstall r-dlp."))
        }).await?
    }

    /// Downloads and verifies the official r-dlp release for this OS into the
    /// data dir, then re-evaluates the providers so the default extractor can
    /// use it immediately.
    pub async fn install_rdlp(&self) -> anyhow::Result<ytnative::RdlpStatus> {
        let inner = self.cur();
        self.spawn(async move { ytnative::install(&inner.http).await }).await??;
        self.rebuild_config(Config::clone(&self.config())).await?;
        self.rdlp_status().await
    }

    /// Run network probes on the backend's runtime, never GPUI's executor.
    pub async fn internet_available(&self) -> bool {
        // Android can say "no network" and then miss telling us it is back
        // (e.g. the app was blocked in the background): when it says offline,
        // look for ourselves.
        if connectivity::platform_online() == Some(true) { return true; }
        self.spawn(async { outage::internet_up().await }).await.unwrap_or(true)
    }

    /// Actively checks whether the device can reach the internet right now,
    /// even when the OS still reports a network interface as online.
    pub async fn probe_internet(&self) -> bool {
        self.spawn(async { outage::internet_up().await }).await.unwrap_or(true)
    }

    /// The kept spatial check of a song (no network).
    pub fn spatial_cached(&self, track: &Track) -> Option<spatial::SpatialInfo> {
        spatial::cached(track)
    }

    /// Checks whether a song has a real spatial (multichannel) version: its
    /// own file or video, else another upload of it in 5.1. Paced and kept
    /// on disk (see [`spatial`]). `None` when it could not be checked now.
    pub async fn spatial_check(&self, track: &Track) -> Option<spatial::SpatialInfo> {
        if let Some(hit) = spatial::cached(track) {
            return Some(hit);
        }
        let local = self.local_file(track).map(|(p, _)| p);
        let (inner, t) = (self.cur(), track.clone());
        self.spawn(async move {
            let online = connectivity::platform_online() != Some(false) && !inner.config.storage.data_saver;
            let yt = inner
                .providers
                .youtube
                .as_ref()
                .and_then(|y| y.local())
                .filter(|_| online && inner.signed_in() && inner.config.providers.enabled.contains(&ProviderId::YouTube))
                .cloned();
            let video = provider::id_at(ProviderId::YouTube, &t)
                .map(str::to_string)
                .or_else(|| inner.resolver.cached_at(&t, ProviderId::YouTube).map(|(m, _)| m.id));
            spatial::check(&inner.http, yt.as_ref(), &t, video, local).await
        })
        .await
        .ok()
        .flatten()
    }

    /// Which of these songs have a real surround version, as the Glyph server
    /// found it. The server searches and keeps the answer, so every listener
    /// shares the work; this device only searches in the "This device" mode
    /// (see [`Self::spatial_check`]). Empty when offline, in data saver, or
    /// on an older server.
    pub async fn spatial_server(&self, tracks: &[Track]) -> Vec<spatial::ServerFact> {
        if tracks.is_empty() {
            return Vec::new();
        }
        let (inner, tracks) = (self.cur(), tracks.to_vec());
        if connectivity::platform_online() == Some(false) || inner.config.storage.data_saver {
            return Vec::new();
        }
        let Some(server) = inner.live_server().cloned() else { return Vec::new() };
        let items: Vec<glyph_protocol::SpatialCheckItem> = tracks
            .iter()
            .map(|t| glyph_protocol::SpatialCheckItem {
                track: t.clone(),
                video: provider::id_at(ProviderId::YouTube, t)
                    .and_then(glyph_protocol::VideoId::parse)
                    .or_else(|| {
                        inner
                            .resolver
                            .cached_at(t, ProviderId::YouTube)
                            .and_then(|(m, _)| glyph_protocol::VideoId::parse(&m.id))
                    }),
            })
            .collect();
        let facts = self
            .spawn(async move { server.spatial_check(&items).await.ok() })
            .await
            .ok()
            .flatten();
        let Some(resp) = facts else { return Vec::new() };
        let pending: std::collections::HashSet<usize> = resp.pending.iter().map(|&i| i as usize).collect();
        tracks
            .iter()
            .zip(resp.facts)
            .enumerate()
            .map(|(i, (t, f))| match f {
                Some(h) => spatial::ServerFact::Found(spatial::remember_hint(t, &h)),
                None if pending.contains(&i) => spatial::ServerFact::Pending,
                None => spatial::ServerFact::None,
            })
            .collect()
    }

    /// The multichannel stream of a song while spatial audio is on: from the
    /// disk cache, else resolved now (and downloaded in the background).
    /// `None` keeps the normal (stereo) source.
    async fn spatial_source(&self, track: &Track) -> Option<Resolved> {
        let inner = self.cur();
        if inner.config.audio.channels != config::ChannelMode::Spatial {
            return None;
        }
        let info = spatial::cached(track).filter(|i| i.is_spatial())?;
        let id = info.video_id?;
        let resolved = |url: String, mime: Option<String>| Resolved {
            track: track.clone(),
            source: PlaybackSource::Stream { provider: ProviderId::YouTube, url, mime },
            confidence: 1.0,
        };
        if let Some(path) = ytdlp::cached_surround(&id) {
            return Some(resolved(path.to_string_lossy().into_owned(), Some("audio/mp4".into())));
        }
        if connectivity::platform_online() == Some(false) {
            return None;
        }
        let yt = inner.providers.youtube.as_ref().and_then(|y| y.local())?.clone();
        let http = inner.http.clone();
        self.spawn(async move {
            let audio = match yt.resolve_surround(&id).await {
                Ok(a) => a,
                Err(e) => {
                    tracing::info!(video_id = %id, "spatial stream unavailable, playing stereo: {e:#}");
                    return None;
                }
            };
            ytdlp::register_playing_stream(&audio);
            tokio::spawn(async move {
                if let Err(e) = yt.surround_file(&http, &id).await {
                    tracing::debug!(video_id = %id, "spatial audio cache failed: {e:#}");
                }
            });
            Some((audio.url, audio.mime))
        })
        .await
        .ok()
        .flatten()
        .map(|(url, mime)| resolved(url, mime))
    }

    /// Calls a tool of the docs' MCP server (`search_docs`, `read_doc`,
    /// `list_docs` at [`glyph_protocol::mcp::DOCS_MCP_URL`]) and returns its
    /// `CallToolResult`. The docs are public: nothing of the user's is sent
    /// besides the arguments.
    pub async fn docs_tool(&self, tool: &str, arguments: serde_json::Value) -> anyhow::Result<serde_json::Value> {
        let (inner, tool) = (self.cur(), tool.to_string());
        self.spawn(async move {
            let body = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": arguments } });
            let resp = inner
                .http
                .post(glyph_protocol::mcp::DOCS_MCP_URL)
                .header("accept", "application/json, text/event-stream")
                .header("mcp-protocol-version", glyph_protocol::mcp::PROTOCOL_VERSION)
                .json(&body)
                .timeout(std::time::Duration::from_secs(20))
                .send()
                .await?
                .error_for_status()?;
            let v: serde_json::Value = resp.json().await?;
            match (v.get("result"), v.get("error")) {
                (Some(r), _) => Ok(r.clone()),
                (None, Some(e)) => Err(anyhow!("{}", e["message"].as_str().unwrap_or("docs error"))),
                _ => Err(anyhow!("the docs answered nothing")),
            }
        })
        .await?
    }

    pub fn apply_cached_ratings(&self, tracks: &mut [Track]) {
        rating::apply_cached(&self.ratings, tracks);
    }

    pub fn remember_ratings(&self, tracks: &[Track]) {
        rating::remember_tracks(&self.ratings, tracks);
    }

    /// Provider is currently skipped (error / exhausted quota, 10 min).
    pub fn provider_cooling_down(&self, provider: ProviderId) -> bool {
        self.cur().cooldowns.is_cooling(provider)
    }

    /// Clears provider cooldowns (e.g. when device connectivity returns).
    pub fn clear_cooldowns(&self) {
        self.cur().cooldowns.clear_all();
    }

    /// Providers that are active (enabled, keys present).
    pub fn active_providers(&self) -> Vec<ProviderId> {
        let inner = self.cur();
        inner.server_providers.clone().unwrap_or_else(|| inner.providers.ids())
    }

    /// Changes the full-source priority for the running session.
    pub fn set_priority(&self, priority: Vec<ProviderId>) {
        self.cur().resolver.set_priority(priority);
    }

    /// Connection test for the settings page (`GET /v1/health` of any URL).
    pub async fn test_server(&self, url: &str) -> anyhow::Result<Compat> {
        let client = ServerClient::new(url, self.cur().http.clone(), server_client::install_id());
        self.spawn(async move { client.check_compat().await }).await?
    }

    /// Checks GitHub releases (see [`updater`]) right now: the manual "Check
    /// for updates" action, never returns `Skipped`.
    pub async fn check_for_update(&self) -> anyhow::Result<UpdateStatus> {
        let inner = self.cur();
        self.spawn(async move {
            let pins = update_pins(inner.server.as_ref()).await;
            updater::check(&inner.http, &inner.config.updates, false, &pins).await
        })
        .await?
    }

    /// Start-up check: honours `check_on_start` and the 24 h throttle (`Skipped`).
    pub async fn check_for_update_auto(&self) -> anyhow::Result<UpdateStatus> {
        let inner = self.cur();
        self.spawn(async move {
            let pins = update_pins(inner.server.as_ref()).await;
            updater::check(&inner.http, &inner.config.updates, true, &pins).await
        })
        .await?
    }

    /// Plugin catalog straight from GitHub (see [`plugins`]): cached for an
    /// hour unless `force`.
    pub async fn plugin_catalog(&self, force: bool) -> anyhow::Result<plugins::Catalog> {
        let inner = self.cur();
        self.spawn(async move { plugins::catalog(&inner.http, force).await }).await?
    }

    /// Everything a plugin can use or change (`reference.json` of the
    /// plugins repo on GitHub, built by its scripts/build-reference.mjs),
    /// for the assistants' `plugin_api_search`.
    pub async fn plugin_reference(&self) -> anyhow::Result<serde_json::Value> {
        let inner = self.cur();
        self.spawn(async move {
            let r = inner.http.get(plugins::REFERENCE_URL).timeout(std::time::Duration::from_secs(20)).send().await?.error_for_status()?;
            let bytes = r.bytes().await?;
            anyhow::ensure!(bytes.len() <= 8 << 20, "reference.json too large");
            Ok::<serde_json::Value, anyhow::Error>(serde_json::from_slice(&bytes)?)
        })
        .await?
    }

    /// An earlier version of a checked plugin (its manifest read at that commit).
    pub async fn plugin_listing_at(&self, listing: plugins::Listing, version: plugins::VersionRef) -> anyhow::Result<plugins::Listing> {
        let inner = self.cur();
        self.spawn(async move { plugins::listing_at(&inner.http, &listing, &version).await }).await?
    }

    /// Code of a plugin (its WebAssembly module from GitHub); `None` when it
    /// has none.
    pub async fn plugin_code(&self, listing: plugins::Listing) -> anyhow::Result<Option<Vec<u8>>> {
        let inner = self.cur();
        self.spawn(async move { plugins::fetch_code(&inner.http, &listing).await }).await?
    }

    /// Files of a plugin's look (style sheet and pictures from GitHub);
    /// empty when it has none.
    pub async fn plugin_look(&self, listing: plugins::Listing) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
        let inner = self.cur();
        self.spawn(async move { plugins::fetch_look(&inner.http, &listing).await }).await?
    }

    /// Downloads, verifies (SHA-256) and installs the update. Restart is up to the UI.
    pub async fn install_update(
        &self,
        info: UpdateInfo,
        progress: flume_like::Sender<(u64, u64)>,
    ) -> anyhow::Result<()> {
        let inner = self.cur();
        self.spawn(async move { updater::install(&inner.http, &info, progress).await }).await?
    }

    /// Persists caches (also done on drop).
    pub fn flush(&self) {
        self.cur().resolver.cache().flush();
    }

    /// Clears in-memory catalog caches after `StorageKind::Catalog` was cleared on disk.
    pub fn clear_catalog_caches(&self) {
        self.cur().resolver.cache().clear();
        self.search_cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.warm.entries.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.warm.changed.notify_waiters();
    }

    /// Runs `on_disk` while holding the resolver cache's write and map locks,
    /// then clears all catalog caches so in-flight writers cannot recreate files.
    pub fn clear_catalog_caches_with<F>(&self, on_disk: F) -> anyhow::Result<()>
    where
        F: FnOnce() -> anyhow::Result<()>,
    {
        self.cur().resolver.cache().clear_with(on_disk)?;
        self.search_cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.warm.entries.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.warm.changed.notify_waiters();
        Ok(())
    }

    /// Shrinks in-memory search and warm-resolve caches under memory pressure
    /// without removing persisted library or catalog data on disk.
    pub fn trim_caches(&self, aggressive: bool) {
        {
            let mut c = self.search_cache.lock().unwrap_or_else(|e| e.into_inner());
            prune_search_cache_locked(&mut c, if aggressive { 0 } else { 4 });
        }
        {
            let mut w = self.warm.entries.lock().unwrap_or_else(|e| e.into_inner());
            if aggressive {
                w.clear();
            } else {
                w.retain(|_, (at, _)| at.elapsed() < WARM_TTL);
            }
        }
        if aggressive {
            self.warm.changed.notify_waiters();
            self.cur().resolver.cache().flush();
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.cur().resolver.cache().flush();
        if let Some(rt) = self.rt.take() {
            // Safe even if dropped inside an async context.
            rt.shutdown_background();
        }
    }
}

/// Progress channel type used across the API (re-export so the UI does not
/// need to pick a channel crate). Implemented with `tokio::sync::mpsc::UnboundedSender`.
pub mod flume_like {
    pub type Sender<T> = tokio::sync::mpsc::UnboundedSender<T>;
    pub type Receiver<T> = tokio::sync::mpsc::UnboundedReceiver<T>;
    pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
        tokio::sync::mpsc::unbounded_channel()
    }
}

#[cfg(test)]
mod tests;

const SEARCH_SOURCES: [ProviderId; 6] = [
    ProviderId::YouTube,
    ProviderId::Deezer,
    ProviderId::Audius,
    ProviderId::Jamendo,
    ProviderId::Archive,
    ProviderId::SoundCloud,
];

/// Filters a server or cached track against enabled providers, promoting an
/// enabled searchable match from `external_ids` if the primary source is disabled.
pub(crate) fn filter_track_by_enabled(mut track: Track, enabled: &[ProviderId]) -> Option<Track> {
    // Preserve the track's rating before stripping disabled/unsearchable ids
    // (such as Spotify or a disabled Deezer source) so clean ratings don't flip to "?".
    let rating = track.rating();
    track.external_ids.retain(|p, id| !id.is_empty() && enabled.contains(p) && SEARCH_SOURCES.contains(p));
    if enabled.contains(&track.source) {
        if track.rating() != rating {
            track.set_rating(rating);
        }
        return Some(track);
    }
    let next = SEARCH_SOURCES
        .iter()
        .copied()
        .find_map(|p| track.external_ids.get(&p).map(|id| (p, id.clone())))?;
    track.source = next.0;
    track.id = next.1.clone();
    track.permalink = (next.0 == ProviderId::YouTube)
        .then(|| format!("https://www.youtube.com/watch?v={}", next.1));
    if track.rating() != rating {
        track.set_rating(rating);
    }
    Some(track)
}

pub(crate) fn filter_search_event(ev: SearchEvent, enabled: &[ProviderId]) -> Option<SearchEvent> {
    match ev {
        SearchEvent::Results { provider, tracks } => {
            let tracks: Vec<Track> = tracks
                .into_iter()
                .filter_map(|t| filter_track_by_enabled(t, enabled))
                .collect();
            if tracks.is_empty() {
                return None;
            }
            let provider = if enabled.contains(&provider) { provider } else { tracks[0].source };
            Some(SearchEvent::Results { provider, tracks })
        }
        SearchEvent::ProviderError { provider, .. } if !enabled.contains(&provider) => None,
        other => Some(other),
    }
}

#[cfg(test)]
mod perf_tests {
    use super::*;

    #[test]
    fn search_cache_eviction_and_pruning() {
        let cache = std::sync::Mutex::new(std::collections::HashMap::new());
        for i in 0..(MAX_SEARCH_CACHE + 5) {
            store_search_cache(&cache, format!("q{i}"), Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        {
            let mut guard = cache.lock().unwrap();
            assert_eq!(guard.len(), MAX_SEARCH_CACHE);
            assert!(!guard.contains_key("q0"));
            assert!(guard.contains_key(&format!("q{}", MAX_SEARCH_CACHE + 4)));
            prune_search_cache_locked(&mut guard, 4);
            assert_eq!(guard.len(), 4);
            assert!(guard.contains_key(&format!("q{}", MAX_SEARCH_CACHE + 4)));
            prune_search_cache_locked(&mut guard, 0);
            assert!(guard.is_empty());
        }
    }
}

/// The connected server's release picks for the update channels (see
/// [`updater::Pins`]); none when there is no server or it does not answer.
async fn update_pins(server: Option<&ServerClient>) -> updater::Pins {
    let Some(server) = server else { return updater::Pins::default() };
    match tokio::time::timeout(std::time::Duration::from_secs(5), server.health()).await {
        Ok(Ok(h)) => updater::Pins { stable: h.stable_app_version, latest: h.latest_app_version },
        _ => updater::Pins::default(),
    }
}

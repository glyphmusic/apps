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
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cover::CoverCache;
use lyrics::LyricsCache;
use provider::Cooldowns;
use providers::Providers;
use resolver::Resolver;
use server_client::{Compat, ServerClient};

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
    if stream_cached(&t).is_some() {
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

/// How long a source found ahead of time is trusted (stream URLs expire).
const WARM_TTL: std::time::Duration = std::time::Duration::from_secs(8 * 60);

/// A source found ahead of time for `key` (taken out: used once). While its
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
                Some((_, Some(_))) => return w.remove(key).and_then(|(_, r)| r),
                Some((_, None)) => {}
            }
        }
        if tokio::time::timeout_at(deadline, notified).await.is_err() {
            return None;
        }
    }
}

/// Result of the resolver for one track.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub track: Track,
    pub source: PlaybackSource,
    pub confidence: f32,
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
        let inner = rt.spawn(Inner::build(config, None)).await.map_err(|e| anyhow!("backend start failed: {e}"))??;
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
        old.resolver.cache().flush();
        let cooldowns = old.cooldowns.clone();
        let inner = self.spawn(Inner::build(config, Some(cooldowns))).await??;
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
        let Some(client) = old.server.as_ref().cloned() else {
            return Ok(false);
        };
        let url = client.base_url().to_string();
        match self.spawn(async move { client.check_compat().await }).await? {
            Ok(Compat::Compatible(h)) => {
                if crate::outage::is_official(&url) {
                    crate::outage::clear();
                }
                let was_offline = matches!(&old.mode, BackendMode::Server { server_version, .. } if server_version == "offline");
                let version_changed = matches!(&old.mode, BackendMode::Server { server_version, .. } if server_version != &h.server_version);
                let rates = h.supports(glyph_protocol::capability::RATINGS);
                let providers_changed = old.server_providers.as_ref() != Some(&h.providers);
                if was_offline || version_changed || providers_changed || old.server_rates != rates {
                    self.rebuild_config((*old.config).clone()).await?;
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
        // Collect what streams by, for the cache.
        let (tap_tx, mut tap_rx) = tokio::sync::mpsc::unbounded_channel::<SearchEvent>();
        self.rt.as_ref().expect("runtime alive").spawn(async move {
            let mut all: Vec<Track> = Vec::new();
            while let Some(ev) = tap_rx.recv().await {
                match ev {
                    SearchEvent::Results { tracks, .. } => {
                        for t in tracks {
                            match all.iter_mut().find(|x| x.source == t.source && x.id == t.id) {
                                Some(x) => *x = t,
                                None => all.push(t),
                            }
                        }
                    }
                    SearchEvent::Done => {
                        store_search_cache(&cache, key, all);
                        break;
                    }
                    _ => {}
                }
            }
        });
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
                let mut seen: Vec<Track> = Vec::new();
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
                                match seen.iter_mut().find(|x| x.source == t.source && x.id == t.id) {
                                    Some(x) => *x = t.clone(),
                                    None => seen.push(t.clone()),
                                }
                            }
                        }
                        // Before the end: ask Deezer about the YouTube songs
                        // nothing rated yet; each answer replaces its song.
                        // A server that rates has done this already.
                        SearchEvent::Done if !server_rated.load(std::sync::atomic::Ordering::Relaxed) && enabled.contains(&ProviderId::Deezer) => {
                            let send = |t: Track| {
                                let ev = SearchEvent::Results { provider: ProviderId::Deezer, tracks: vec![t] };
                                let _ = tap_tx.send(ev.clone());
                                let _ = fwd.send(ev);
                            };
                            tokio::select! {
                                biased;
                                _ = fwd.closed() => break,
                                _ = rating::rate_unknown(&http, &ratings, &seen, send) => {}
                            }
                        }
                        _ => {}
                    }
                    let _ = tap_tx.send(ev.clone());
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
        if let Some((path, provider)) = self.local_file(track) {
            let mime = Some(downloads::mime_of(&path).to_string());
            let source = PlaybackSource::Stream { provider, url: path.to_string_lossy().into_owned(), mime };
            return Ok(Some(Resolved { track: track.clone(), source, confidence: 1.0 }));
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
            } else { match take_warm(&warm, &dedupe::track_key(&track)).await {
                Some(r) => Some(r),
                None => inner.resolve(&track).await?,
            }};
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
            if let Some(res) = &r {
                if !matches!(res.source, PlaybackSource::Preview { .. }) {
                    let key = dedupe::track_key(&track);
                    {
                        let mut w = warm.entries.lock().unwrap_or_else(|e| e.into_inner());
                        w.retain(|_, (at, _)| at.elapsed() < WARM_TTL);
                        w.insert(key, (std::time::Instant::now(), Some(res.clone())));
                    }
                    warm.changed.notify_waiters();
                }
            }
            Ok::<_, anyhow::Error>(r)
        })
        .await?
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
        let Some(rt) = self.rt.as_ref() else { return };
        for t in tracks.into_iter().filter(|t| self.local_file(t).is_none()).take(n) {
            let key = dedupe::track_key(&t);
            {
                let mut w = self.warm.entries.lock().unwrap_or_else(|e| e.into_inner());
                if w.get(&key).is_some_and(|(at, _)| at.elapsed() < WARM_TTL) {
                    continue;
                }
                w.retain(|_, (at, _)| at.elapsed() < WARM_TTL);
                w.insert(key.clone(), (std::time::Instant::now(), None));
            }
            let (inner, cache) = (self.cur(), self.warm.clone());
            rt.spawn(async move {
                let r = inner.resolve(&t).await.ok().flatten();
                if !inner.config.storage.data_saver {
                    if let Some(Resolved { source: PlaybackSource::Stream { url, .. }, .. }) = &r {
                        if url.starts_with("https://") || url.starts_with("http://") {
                            let url = inner.live_server().map(|s| s.audio_quality_url(url, inner.config.audio.quality)).unwrap_or_else(|| url.clone());
                            let warmer = STREAM_WARMER.read().unwrap().clone();
                            if let Some(warmer) = warmer { warmer(url); }
                        }
                    }
                }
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
        if self.local_file(track).is_some() || stream_cached(track).is_some() {
            return true;
        }
        if connectivity::platform_online() == Some(false) {
            return false;
        }
        let key = dedupe::track_key(track);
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
                if !inner.config.storage.data_saver {
                    if let Some(Resolved { source: PlaybackSource::Stream { url, .. }, .. }) = &r {
                        if url.starts_with("https://") || url.starts_with("http://") {
                            let url = inner
                                .live_server()
                                .map(|s| s.audio_quality_url(url, inner.config.audio.quality))
                                .unwrap_or_else(|| url.clone());
                            let warmer = STREAM_WARMER.read().unwrap().clone();
                            if let Some(warmer) = warmer {
                                warmer(url);
                            }
                        }
                    }
                }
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

    /// Resolves again with fresh stream URLs (after an HTTP 403 from an
    /// expired YouTube URL).
    pub async fn refresh_source(&self, track: &Track) -> anyhow::Result<Option<Resolved>> {
        ytdlp::forget_urls();
        self.resolve(track).await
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

    pub async fn deezer_playlists(&self, query: String, id: Option<String>) -> anyhow::Result<serde_json::Value> {
        let inner = self.cur();
        self.spawn(async move {
            let server = inner.server.as_ref().ok_or_else(|| anyhow::anyhow!("offline"))?;
            if let Some(id) = id {
                anyhow::ensure!(!id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()), "invalid playlist id");
                let list = server.import(&format!("https://www.deezer.com/playlist/{id}")).await?;
                return Ok(serde_json::to_value(list.tracks)?);
            }
            server.deezer_playlists(&query).await
        }).await?
    }

    pub async fn video_search(
        &self,
        track: &Track,
        query: Option<String>,
    ) -> anyhow::Result<glyph_protocol::VideoSearchResponse> {
        let (inner, track) = (self.cur(), track.clone());
        self.spawn(async move { inner.video_search(&track, query).await })
            .await?
    }

    pub async fn video_resolve(
        &self,
        id: &str,
    ) -> anyhow::Result<glyph_protocol::VideoResolveResponse> {
        let (inner, id) = (self.cur(), id.to_string());
        self.spawn(async move { inner.video_resolve(&id).await })
            .await?
    }

    /// Whether the connected server advertises `capability::TASTE`.
    pub fn server_taste_available(&self) -> bool {
        let inner = self.cur();
        (inner.server_taste || inner.server_taste_engine) && inner.live_server().is_some()
    }

    /// Whether the connected server advertises `capability::TASTE_ENGINE` (`POST /v1/taste/recommend`).
    pub fn server_taste_engine_available(&self) -> bool {
        let inner = self.cur();
        inner.server_taste_engine && inner.live_server().is_some()
    }

    /// Whether the connected server advertises `capability::TASTE_THEME` (`POST /v1/taste/theme`).
    pub fn server_taste_theme_available(&self) -> bool {
        let inner = self.cur();
        inner.server_taste_theme && inner.live_server().is_some()
    }

    /// Shared songs for a searched theme and, with `req.taste`, a personal
    /// theme mix (`POST /v1/taste/theme`). `None` on an older server.
    pub async fn taste_theme(
        &self,
        req: glyph_protocol::TasteThemeRequest,
    ) -> anyhow::Result<Option<glyph_protocol::TasteThemeResponse>> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_theme(&req).await })
            .await?
    }

    /// Fetches fresh theme songs directly from Deezer (editorial playlists,
    /// mood radio, and top tracks of `taste_artists`) without the Glyph server.
    pub async fn local_theme_tracks(
        &self,
        theme: glyph_protocol::MixTheme,
        taste_artists: Vec<String>,
    ) -> Vec<Track> {
        let inner = self.cur();
        self.spawn(async move {
            let dz = inner
                .providers
                .deezer
                .clone()
                .unwrap_or_else(|| Arc::new(providers::deezer::Deezer::new(inner.http.clone())));
            dz.theme_tracks(&theme, &taste_artists).await
        })
        .await
        .unwrap_or_default()
    }

    /// Fetches canonical genres, moods, tags and similar artists for `artists`.
    pub async fn taste_tags(
        &self,
        artists: Vec<String>,
        use_server: bool,
    ) -> anyhow::Result<Vec<glyph_protocol::ArtistTags>> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_tags(artists, use_server).await })
            .await?
    }

    /// Queries server collaborative filtering (when enabled & supported).
    pub async fn taste_collab(
        &self,
        req: glyph_protocol::TasteCollabRequest,
    ) -> anyhow::Result<Option<glyph_protocol::TasteCollabResponse>> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_collab(&req).await })
            .await?
    }

    /// Runs the server-side intent-aware music taste engine (`POST /v1/taste/recommend`).
    pub async fn taste_recommend(
        &self,
        req: glyph_protocol::TasteRecommendRequest,
    ) -> anyhow::Result<Option<glyph_protocol::TasteRecommendResponse>> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_recommend(&req).await })
            .await?
    }

    /// Fetches starter artists and tracks for onboarding taste calibration.
    pub async fn taste_onboarding(
        &self,
    ) -> anyhow::Result<glyph_protocol::OnboardingCatalogResponse> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_onboarding().await })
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
        let key = dedupe::track_key(track);
        self.warm.entries.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
        self.warm.changed.notify_waiters();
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

    /// Fans + verified profile of an artist (direct fallback when no server is configured).
    pub async fn artist_stats(&self, name: &str) -> anyhow::Result<Option<catalog::ArtistStats>> {
        let (inner, name) = (self.cur(), name.to_string());
        self.spawn(async move { catalog::artist_stats(&inner.http, &name).await }).await?
    }

    /// Reports a follow/unfollow to the configured Glyph server so Glyph followers count toward fans.
    pub async fn set_artist_follow(&self, name: &str, on: bool) -> Option<u64> {
        let (inner, name) = (self.cur(), name.to_string());
        self.spawn(async move {
            let srv = inner.live_server()?;
            srv.set_artist_follow(&name, on).await.ok()
        })
        .await
        .ok()
        .flatten()
    }

    /// Syncs the user's current followed artist names to the configured Glyph server for fan counting.
    pub async fn sync_artist_follows(&self, names: Vec<String>) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.sync_artist_follows(&names).await;
                }
            })
            .await;
    }

    /// Most liked and most listened-to songs across Glyph listeners.
    pub async fn community_charts(&self, limit: usize) -> server_client::CommunityCharts {
        let inner = self.cur();
        self.spawn(async move {
            let Some(srv) = inner.live_server() else {
                return server_client::CommunityCharts::default();
            };
            srv.community_charts(limit).await.unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    }

    /// Reports a like/unlike to the configured Glyph server for community charts.
    pub async fn set_community_like(&self, track: Track, on: bool) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.set_community_like(&track, on).await;
                }
            })
            .await;
    }

    /// Syncs the listener's liked songs to the configured Glyph server for community charts.
    pub async fn sync_community_likes(&self, tracks: Vec<Track>) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.sync_community_likes(&tracks).await;
                }
            })
            .await;
    }

    /// Reports a play to the configured Glyph server for community charts.
    pub async fn record_community_play(&self, track: Track) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.record_community_play(&track).await;
                }
            })
            .await;
    }

    /// Removes the caller's counted likes and plays from the configured Glyph server.
    pub async fn clear_community_data(&self) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.clear_community_data().await;
                }
            })
            .await;
    }

    /// Reports anonymous satisfied search-click listen feedback to the server.
    pub async fn record_search_pick(&self, req: glyph_protocol::SearchPickRequest) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.record_search_pick(&req).await;
                }
            })
            .await;
    }

    /// Batch service-based artist verification + portraits. Uses the server's
    /// `/v1/artists/meta` as the single source of truth when connected, falling
    /// back to direct multi-service checks only in local/no-server mode.
    pub async fn artists_meta(&self, names: Vec<String>) -> anyhow::Result<Vec<glyph_protocol::ArtistMetaItem>> {
        let inner = self.cur();
        self.spawn(async move {
            if names.is_empty() {
                return Ok(Vec::new());
            }
            if let Some(srv) = inner.live_server() {
                if let Ok(resp) = srv.artists_meta(&names).await {
                    return Ok(resp.items);
                }
            }
            let http = inner.http.clone();
            let futs = names.into_iter().map(move |name| {
                let http = http.clone();
                async move { catalog::verify_artist_direct(&http, &name).await }
            });
            Ok(futures::stream::iter(futs).buffer_unordered(4).collect().await)
        })
        .await?
    }

    /// An artist's whole discography (Deezer catalog), newest first.
    pub async fn artist_releases(&self, name: &str) -> anyhow::Result<Vec<providers::deezer::Release>> {
        let (inner, name) = (self.cur(), name.to_string());
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.artist_releases(&name).await
        })
        .await?
    }

    /// Releases of `artists` that came out in the last `days` days, newest
    /// first (Deezer catalog). Artists are asked one after another with a
    /// short pause, so a long follow list stays under the catalog's rate limit.
    pub async fn new_releases(&self, artists: Vec<String>, days: u32) -> anyhow::Result<Vec<providers::deezer::Release>> {
        let inner = self.cur();
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            let (since, today) = (catalog::date_days_ago(days), catalog::date_days_ago(0));
            // A few artists side by side: the per-host throttle in
            // `send_json` keeps Deezer's rate limit, so no pause per artist
            // (40 artists one after another took about 20 s).
            let (since, today) = (&since, &today);
            let mut out: Vec<providers::deezer::Release> = futures::stream::iter(artists)
                .map(|name| {
                    let d = d.clone();
                    async move { d.artist_new_releases(&name, since, today).await.unwrap_or_default() }
                })
                .buffer_unordered(4)
                .concat()
                .await;
            out.sort_by(|a, b| b.released.cmp(&a.released));
            out.dedup_by(|a, b| a.id == b.id);
            Ok(out)
        })
        .await?
    }

    /// The songs of one release.
    pub async fn release_tracks(&self, release: &providers::deezer::Release) -> anyhow::Result<Vec<Track>> {
        let (inner, release) = (self.cur(), release.clone());
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.album_tracks(&release).await
        })
        .await?
    }

    /// Release year + type (album, EP, single) of an album.
    pub async fn album_meta(&self, title: &str, artist: &str) -> anyhow::Result<Option<catalog::AlbumMeta>> {
        let (inner, title, artist) = (self.cur(), title.to_string(), artist.to_string());
        self.spawn(async move { catalog::album_meta(&inner.http, &title, &artist).await }).await?
    }

    /// Songs popular right now (public Deezer chart, cached by the caller).
    pub async fn trending(&self, limit: usize) -> anyhow::Result<Vec<Track>> {
        let inner = self.cur();
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.chart(limit).await
        })
        .await?
    }

    /// Saves `track` for offline use if a source allows it. `Ok(None)`: no
    /// source offers a download for this song.
    ///
    /// Uses `audio.download_quality`; [`Backend::download_progress`] follows it.
    pub async fn download(&self, track: &Track) -> anyhow::Result<Option<PathBuf>> {
        if let Some((p, _)) = self.local_file(track) {
            return Ok(Some(p));
        }
        let saved_track = track.clone();
        let (inner, dl, track) = (self.cur(), self.downloads.clone(), track.clone());
        let job = downloads::Job { progress: Arc::default(), quality: inner.config.audio.download_quality.effective() };
        let key = dedupe::track_key(&track);
        let progress = job.progress.clone();
        self.dl_progress.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone(), progress.clone());
        let queue = self.download_queue.clone();
        struct DownloadGuard {
            handle: tokio::task::JoinHandle<anyhow::Result<Option<PathBuf>>>,
            dl_progress: Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<downloads::Progress>>>>,
            key: String,
            progress: Arc<downloads::Progress>,
        }
        impl Drop for DownloadGuard {
            fn drop(&mut self) {
                self.handle.abort();
                let mut map = self.dl_progress.lock().unwrap_or_else(|e| e.into_inner());
                if map.get(&self.key).is_some_and(|p| Arc::ptr_eq(p, &self.progress)) {
                    map.remove(&self.key);
                }
            }
        }
        let handle = self.rt.as_ref().expect("runtime alive").spawn(downloads::run_job(job, async move {
                let _location = dl.relocation.read().await;
                let _permit = queue.acquire().await;
                let Some((provider, url)) = inner.download_url(&track).await? else { return Ok(None) };
                // YouTube songs already sit in the audio cache: copy the file.
                let local = std::path::Path::new(&url);
                if provider == ProviderId::YouTube && local.is_absolute() && local.is_file() {
                    let stored = dl.store_copy(&track, provider, local);
                    // Data-saver files are only fetched for this download.
                    if local.starts_with(ytdlp::small_audio_dir()) {
                        let _ = std::fs::remove_file(local);
                    }
                    return stored.map(Some);
                }
                // Already played completely at the same quality: copy straight
                // from the playback range cache with zero network traffic.
                let mut cache_urls = Vec::with_capacity(3);
                if url.contains("/v1/download/") {
                    let play_url = url.replacen("/v1/download/", "/v1/audio/", 1);
                    if play_url.contains('?') {
                        cache_urls.push(format!("{play_url}&adaptive=1"));
                    }
                    cache_urls.push(play_url);
                }
                cache_urls.push(url.clone());
                if let Some((cached, ext)) = downloads::cached_audio_range(&storage::audio_ranges_dir(), &cache_urls) {
                    downloads::report(|p| p.finish());
                    return dl.store_file(&track, provider, &cached, ext).map(Some);
                }
                if provider == ProviderId::Jamendo {
                    if let Some(alt) = downloads::jamendo_format_url(&url, downloads::job_quality()) {
                        match dl.fetch(&inner.http, &track, provider, &alt, inner.server.as_ref()).await {
                            Ok(p) => return Ok(Some(p)),
                            Err(e) => tracing::info!("Jamendo {alt} failed, taking the MP3: {e:#}"),
                        }
                        downloads::report(|p| p.reset());
                    }
                }
                match downloads::fetch_with_retry(&dl, &inner.http, &track, provider, &url, inner.server.as_ref()).await {
                    Ok(p) => Ok(Some(p)),
                    Err(e) => {
                        // If a direct server download failed because the official
                        // server went down, trip outage detection and retry locally.
                        if let Some(server) = inner.live_server() {
                            if outage::note_companion(server.base_url(), &e) || outage::note(server.base_url(), &e).await.is_some() {
                                tracing::info!("official server out or refused during download, retrying locally");
                                downloads::report(|p| p.reset());
                                let Some((p2, u2)) = inner.download_url(&track).await? else { return Ok(None) };
                                let local2 = std::path::Path::new(&u2);
                                if p2 == ProviderId::YouTube && local2.is_absolute() && local2.is_file() {
                                    let stored = dl.store_copy(&track, p2, local2);
                                    if local2.starts_with(ytdlp::small_audio_dir()) {
                                        let _ = std::fs::remove_file(local2);
                                    }
                                    return stored.map(Some);
                                }
                                return downloads::fetch_with_retry(&dl, &inner.http, &track, p2, &u2, None).await.map(Some);
                            }
                        }
                        Err(e)
                    }
                }
            }));
        let mut guard = DownloadGuard { handle, dl_progress: self.dl_progress.clone(), key, progress };
        let res = (&mut guard.handle).await.map_err(|e| anyhow!("backend task failed: {e}"));
        drop(guard);
        let res = res?;
        if matches!(res, Ok(Some(_))) {
            // Album, cover and lyrics are saved too, so the song is complete offline.
            if let Some(rt) = &self.rt {
                rt.spawn(save_download_extras(self.cur(), self.downloads.clone(), saved_track));
            }
        }
        res
    }

    /// `None` when no download of `track` runs; else 0..=1, or `Some(None)`
    /// while its size is unknown (yt-dlp still resolving).
    pub fn download_progress(&self, track: &Track) -> Option<Option<f32>> {
        let map = self.dl_progress.lock().unwrap();
        if map.is_empty() {
            return None;
        }
        map.get(&dedupe::track_key(track)).map(|p| p.fraction())
    }

    /// Index lookup only (cheap enough for every rendered row). Imported
    /// files count as downloaded.
    pub fn is_downloaded(&self, track: &Track) -> bool {
        self.downloads.contains(track) || self.imports.contains(track) || self.local.contains(track)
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

    /// Slow maintenance stays entirely separate from the local playback path.
    pub fn refresh_downloads(&self) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static RUNNING: AtomicBool = AtomicBool::new(false);
        let Some(rt) = &self.rt else { return };
        let inner = self.cur();
        if inner.config.storage.data_saver || RUNNING.swap(true, Ordering::SeqCst) { return; }
        let downloads = self.downloads.clone();
        rt.spawn(async move {
            struct Running;
            impl Drop for Running { fn drop(&mut self) { RUNNING.store(false, Ordering::SeqCst); } }
            let _running = Running;
            let _location = downloads.relocation.read().await;
            // Songs saved before extras were kept (or while offline) get them now.
            static TRIED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::LazyLock::new(Default::default);
            let todo: Vec<Track> = downloads.missing_extras(64).into_iter()
                .filter(|t| TRIED.lock().unwrap_or_else(|e| e.into_inner()).insert(dedupe::track_key(t)))
                .take(4)
                .collect();
            for t in todo {
                save_download_extras(inner.clone(), downloads.clone(), t).await;
            }
            for entry in downloads.claim_refresh(2) {
                let job = downloads::Job { progress: Arc::default(), quality: entry.revision.quality };
                downloads::run_job(job, async {
                    if let Ok(Some((provider, url))) = inner.download_url(&entry.track).await {
                        if provider == entry.provider && url.starts_with("https://") {
                            if let Err(e) = downloads.refresh(&inner.http, entry, &url, inner.server.as_ref()).await {
                                tracing::debug!("download freshness check deferred: {e}");
                            }
                        }
                    }
                }).await;
            }
        });
    }

    /// The downloaded or imported file of `track`, or its file in a music
    /// folder.
    pub fn has_local_file(&self, track: &Track) -> bool {
        self.local_file(track).is_some()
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
                .filter(|_| online && inner.config.providers.enabled.contains(&ProviderId::YouTube))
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

    pub fn local_file_path(&self, track: &Track) -> Option<PathBuf> {
        self.local_file(track).map(|(p, _)| p)
    }

    /// Fills a missing `duration_ms` in the downloads/imports index for `track`.
    pub fn backfill_download_duration(&self, track: &Track, duration_ms: u64) -> bool {
        self.downloads.update_duration(track, duration_ms) || self.imports.update_duration(track, duration_ms)
    }

    fn local_file(&self, track: &Track) -> Option<(PathBuf, ProviderId)> {
        self.downloads
            .local(track)
            .or_else(|| self.imports.local(track))
            .or_else(|| self.local.local(track).map(|p| (p, ProviderId::MusicBrainz)))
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

    /// The music folders on this computer ("Local files").
    pub fn local_library(&self) -> Arc<local_library::LocalLibrary> {
        self.local.clone()
    }

    /// Reads the music folders again (new, changed and removed files).
    pub async fn scan_local(&self, folders: Vec<PathBuf>) -> anyhow::Result<local_library::ScanReport> {
        let local = self.local.clone();
        self.spawn(async move {
            tokio::task::spawn_blocking(move || {
                if folders.is_empty() {
                    local.clear();
                    return local_library::ScanReport::default();
                }
                local.scan(&folders)
            })
            .await
        })
        .await?
        .map_err(|e| anyhow!("scan failed: {e}"))
    }

    /// Moves the downloads into `dir` (`None`: Glyph's own folder) and keeps
    /// saving there.
    pub async fn set_download_dir(&self, dir: Option<PathBuf>) -> anyhow::Result<downloads::MoveReport> {
        let downloads = self.downloads.clone();
        let target = dir.clone().unwrap_or_else(storage::default_downloads_dir);
        let report = self
            .spawn(async move {
                let location = downloads.relocation.write().await;
                let files = downloads.clone();
                let result = tokio::task::spawn_blocking(move || files.move_to(target)).await;
                drop(location);
                result
            })
            .await?
            .map_err(|e| anyhow!("move failed: {e}"))??;
        storage::set_downloads_dir(dir);
        Ok(report)
    }

    /// The folder downloads go to now.
    pub fn download_dir(&self) -> PathBuf {
        self.downloads.dir()
    }

    /// Imports dropped audio files / folders (tags, embedded cover, copy
    /// into the imports folder). The songs come back in drop order.
    pub async fn import_local(&self, paths: Vec<PathBuf>) -> anyhow::Result<import::local::LocalImport> {
        let imports = self.imports.clone();
        self.spawn(async move {
            tokio::task::spawn_blocking(move || import::local::import_files(&imports, &paths)).await
        })
        .await?
        .map_err(|e| anyhow!("import failed: {e}"))
    }

    /// Downloaded songs, newest first.
    pub fn downloaded_tracks(&self) -> Vec<Track> {
        self.downloads.tracks()
    }

    pub fn downloaded_snapshot(&self) -> Arc<Vec<Track>> {
        self.downloads.tracks_snapshot()
    }

    pub fn downloaded_bytes(&self, tracks: &[Track]) -> u64 { self.downloads.saved_bytes(tracks) }

    pub fn remove_download(&self, track: &Track) -> bool {
        let gone = self.downloads.remove(track);
        if gone {
            downloads::forget_cover(track);
        }
        gone
    }

    /// Drops the local file a song plays from after it failed to decode
    /// (truncated or damaged): its download, else its copy in the cache of
    /// songs played lately. Imported files are the user's own and stay.
    /// `None`: the song has no such file.
    pub fn forget_broken_file(&self, track: &Track) -> Option<BrokenFile> {
        if self.downloads.local(track).is_some() {
            let gone = self.downloads.remove(track);
            if gone {
                downloads::forget_cover(track);
            }
            return gone.then_some(BrokenFile::Download);
        }
        if self.imports.local(track).is_some() || self.local.local(track).is_some() {
            return None;
        }
        let p = stream_cached(track)?;
        std::fs::remove_file(&p).ok().map(|_| BrokenFile::CachedStream)
    }

    /// Re-reads the download index (after the folder was cleared).
    pub fn reload_downloads(&self) {
        self.downloads.reload();
    }

    pub fn apply_cached_ratings(&self, tracks: &mut [Track]) {
        rating::apply_cached(&self.ratings, tracks);
    }

    pub fn remember_ratings(&self, tracks: &[Track]) {
        rating::remember_tracks(&self.ratings, tracks);
    }

    pub async fn lyrics(&self, track: &Track) -> anyhow::Result<Option<Lyrics>> {
        let (inner, track_owned, ratings) = (self.cur(), track.clone(), self.ratings.clone());
        let res = self.spawn(async move { inner.lyrics(&track_owned).await }).await??;
        if let Some(ly) = &res {
            let mut text = ly.plain.clone().unwrap_or_default();
            for line in &ly.synced {
                text.push('\n');
                text.push_str(&line.text);
            }
            rating::remember_lyrics(&ratings, track, &text, ly.instrumental);
        }
        Ok(res)
    }

    /// Songs whose lyrics contain `query` (a remembered line), with the line.
    pub async fn search_lyrics(&self, query: &str) -> anyhow::Result<Vec<lyricsearch::LyricHit>> {
        let (inner, q) = (self.cur(), query.trim().to_string());
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            lyricsearch::search(&inner.http, &d, &q, 5).await
        })
        .await?
    }

    /// Other versions of a song's lyrics (LyricsPlus, lrc.red, LRCLIB),
    /// Apple Music first, then word-synced, for when the shown ones are wrong.
    /// Saved versions show at once; they are looked up again in the
    /// background once a day.
    pub async fn lyrics_candidates(&self, track: &Track) -> anyhow::Result<Vec<Lyrics>> {
        let (inner, track) = (self.cur(), track.clone());
        let key = lyrics::cache_key(&track);
        let saved = inner.lyrics_cache.get_alts(&key);
        if let Some((mut items, true, age)) = saved.clone() {
            if age >= lyrics::ALTS_RECHECK_SECS {
                self.refresh_lyrics_versions(&track);
            }
            items.sort_by(Lyrics::better_first);
            return Ok(items);
        }
        let res = self.spawn(async move { inner.fetch_all_lyrics(&track).await }).await?;
        match (res, saved) {
            (Ok(v), _) => Ok(v),
            (Err(e), Some((mut items, _, _))) => {
                tracing::debug!("lyrics versions lookup failed, showing saved ones: {e:#}");
                items.sort_by(Lyrics::better_first);
                Ok(items)
            }
            (Err(e), None) => Err(e),
        }
    }

    /// Looks up every version of the song's lyrics in the background and
    /// saves them, so "Other versions" needs no waiting.
    fn refresh_lyrics_versions(&self, track: &Track) {
        if let Some(rt) = self.rt.as_ref() {
            let (inner, track) = (self.cur(), track.clone());
            rt.spawn(async move { inner.fetch_all_lyrics(&track).await });
        }
    }

    /// The user picked these lyrics for `track`: they stay its lyrics.
    pub fn pin_lyrics(&self, track: &Track, lyrics: &Lyrics) {
        self.cur().lyrics_cache.put_pinned(&lyrics::cache_key(track), lyrics);
    }

    /// The server's cached artist page data (profile, popular songs,
    /// discography, related artists); `None` without a server or when it
    /// does not know the artist. One lookup serves every app for 14 days.
    /// Asks for the same artist at the same time (a hover preload, then the
    /// click) share one request; a found answer is reused for two minutes.
    pub async fn artist_server(&self, name: &str, lang: &str) -> Option<server_client::ServerArtist> {
        type Cell = Arc<tokio::sync::OnceCell<Option<server_client::ServerArtist>>>;
        type Asks = std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Cell)>>;
        static ASKS: std::sync::LazyLock<Asks> = std::sync::LazyLock::new(Default::default);
        const KEEP: std::time::Duration = std::time::Duration::from_secs(120);
        let key = format!("{}|{lang}", name.to_lowercase());
        let cell = {
            let mut asks = ASKS.lock().unwrap_or_else(|e| e.into_inner());
            asks.retain(|_, (at, c)| at.elapsed() < KEEP && !matches!(c.get(), Some(None)));
            asks.entry(key).or_insert_with(|| (std::time::Instant::now(), Arc::default())).1.clone()
        };
        let (inner, name, lang) = (self.cur(), name.to_string(), lang.to_string());
        cell.get_or_init(|| {
            // Only the first ask sends the request; the others wait for it.
            let asked = self.spawn(async move {
                let srv = inner.server.as_ref()?;
                srv.artist(&name, &lang).await.ok().flatten()
            });
            async move { asked.await.ok().flatten() }
        })
        .await
        .clone()
    }

    /// Bio + photo for the artist page (Wikipedia in `lang`, then English).
    pub async fn artist_info(&self, name: &str, lang: &str) -> anyhow::Result<Option<artist::ArtistInfo>> {
        self.artist_info_with_server(name, lang, None).await
    }

    /// Bio + photo + banner for the artist page, reusing an already-fetched
    /// `/v1/artist` payload when available.
    pub async fn artist_info_with_server(
        &self,
        name: &str,
        lang: &str,
        server_info: Option<artist::ServerArtistInfo>,
    ) -> anyhow::Result<Option<artist::ArtistInfo>> {
        let (inner, name, lang) = (self.cur(), name.to_string(), lang.to_string());
        self.spawn(async move {
            artist::lookup_with_server(&inner.http, &name, &lang, server_info, inner.server.as_ref()).await
        })
        .await?
    }

    pub async fn artist_info_low_with_server(
        &self,
        server_info: artist::ServerArtistInfo,
    ) -> anyhow::Result<artist::ArtistInfo> {
        let inner = self.cur();
        self.spawn(async move {
            artist::resolve_server_info_low(&inner.http, &server_info, inner.server.as_ref()).await
        })
        .await
    }

    pub async fn artist_info_medium_with_server(
        &self,
        server_info: artist::ServerArtistInfo,
    ) -> anyhow::Result<artist::ArtistInfo> {
        let inner = self.cur();
        self.spawn(async move {
            artist::resolve_server_info_medium(&inner.http, &server_info, inner.server.as_ref()).await
        })
        .await
    }

    pub async fn artist_photo(&self, name: &str, lang: &str) -> anyhow::Result<Option<PathBuf>> {
        let pair = self.artist_photo_pair(name, lang).await?;
        Ok(if cover::data_saver() { pair.low } else { pair.high.or(pair.medium).or(pair.low) })
    }

    pub async fn artist_photo_pair(&self, name: &str, lang: &str) -> anyhow::Result<artist::ArtistPhotoPair> {
        let (inner, name, lang) = (self.cur(), name.to_string(), lang.to_string());
        self.spawn(async move {
            static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
            let _permit = SLOTS.acquire().await?;
            // 1. Prefer the server's curated artist portrait (Spotify -> real Deezer ->
            // YouTube Music -> YouTube -> SoundCloud -> Audius -> Wikipedia).
            if let Some(srv) = inner.server.as_ref() {
                if let Ok(resp) = srv.artists_meta(std::slice::from_ref(&name)).await {
                    if let Some(item) = resp.items.into_iter().next() {
                        if let Some(u) = item.photo {
                            let pair = artist::fetch_photo_pair(
                                &inner.http,
                                &u,
                                item.photo_low.as_deref(),
                                item.photo_medium.as_deref(),
                                Some(srv),
                            ).await;
                            if pair.low.is_some() || pair.medium.is_some() || pair.high.is_some() {
                                return Ok(pair);
                            }
                        }
                    }
                }
            }
            // 2. Direct real portrait fallback (Deezer, then Wikipedia).
            if let Ok(pair) = artist::portrait_pair(&inner.http, &name).await {
                if pair.low.is_some() || pair.medium.is_some() || pair.high.is_some() {
                    return Ok(pair);
                }
            }
            if let Ok(Some(info)) = artist::lookup(&inner.http, &name, &lang).await {
                let pair = artist::ArtistPhotoPair { low: info.image_low, medium: info.image_medium, high: info.image };
                if pair.low.is_some() || pair.medium.is_some() || pair.high.is_some() {
                    return Ok(pair);
                }
            }
            // 3. Last-resort release/song artwork fallback so the artist tile is never blank.
            Ok(artist::fallback_cover_pair(&inner.http, &name).await)
        }).await?
    }

    /// Whether radio can actually deliver something. With a server the single
    /// source of truth is its `/v1/similar` (a wrong or missing Last.fm key
    /// leaves it empty, and the UI greys the switch out); without one the app's
    /// own providers answer.
    pub async fn radio_available(&self) -> anyhow::Result<bool> {
        let inner = self.cur();
        if inner.server.is_none() {
            // Own Last.fm key or the Deezer related-artist fallback.
            return Ok(true);
        }
        self.spawn(async move {
            let Some(server) = &inner.server else { return true };
            // Canonical, always-known track: an empty answer means the server
            // side of radio is not configured.
            matches!(server.similar("Daft Punk", "Get Lucky").await, Ok(r) if !r.tracks.is_empty())
        })
        .await
    }

    /// Radio: similar tracks (Last.fm track.getSimilar), not yet resolved.
    pub async fn similar(&self, track: &Track) -> anyhow::Result<Vec<Track>> {
        let (inner, track) = (self.cur(), track.clone());
        self.spawn(async move {
            // Server (Last.fm there) -> own Last.fm key -> Deezer related
            // artists (needs no key), so radio always has something.
            if let Some(server) = &inner.server {
                match server.similar(&track.artist, &track.title).await {
                    Ok(r) if !r.tracks.is_empty() => return Ok(r.tracks),
                    Ok(_) => {}
                    Err(e) => tracing::info!("server similar unavailable, falling back: {e:#}"),
                }
            }
            if let Some(lf) = &inner.providers.lastfm {
                match lf.similar(&track.artist, &track.title).await {
                    Ok(v) if !v.is_empty() => return Ok(v),
                    Ok(_) => {}
                    Err(e) => tracing::info!("Last.fm similar failed, falling back: {e:#}"),
                }
            }
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.related_tracks(&track).await
        })
        .await?
    }

    /// Artists similar to `artist`: the app's own Last.fm key first, then
    /// Deezer's related artists (needs no key). Empty when nothing is known.
    pub async fn similar_artists(&self, artist: &str) -> anyhow::Result<Vec<String>> {
        let (inner, artist) = (self.cur(), artist.to_string());
        self.spawn(async move {
            if let Some(lf) = &inner.providers.lastfm {
                match lf.similar_artists(&artist).await {
                    Ok(v) if !v.is_empty() => return Ok(v),
                    Ok(_) => {}
                    Err(e) => tracing::info!("Last.fm similar artists failed, falling back: {e:#}"),
                }
            }
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.related_artists(&artist).await
        })
        .await?
    }

    /// Local path of the (cached, size-normalised) cover, following the
    /// fallback chain provider → Spotify/Deezer → Cover Art Archive.
    /// `None` = UI draws a generated ASCII pattern.
    pub async fn cover(&self, track: &Track) -> anyhow::Result<Option<PathBuf>> {
        Ok(self.cover_with_meta(track).await?.map(|r| r.path))
    }

    pub async fn cover_with_meta(&self, track: &Track) -> anyhow::Result<Option<cover::CoverResult>> {
        if let Some(p) = self.own_cover(track) {
            return Ok(Some(cover::CoverResult { path: p, album: None, cover_url: None }));
        }
        let (inner, t) = (self.cur(), track.clone());
        let found = self.spawn(async move { inner.covers.get_with_meta(&t).await }).await??;
        // A downloaded song whose cover was missing when it was saved keeps
        // the one found now, so it shows offline from then on.
        if let Some(f) = &found {
            self.keep_download_cover(track, &f.path);
        }
        Ok(found)
    }

    pub async fn cover_low_with_meta(&self, track: &Track) -> anyhow::Result<Option<cover::CoverResult>> {
        if let Some(p) = self.own_cover(track) {
            return Ok(Some(cover::CoverResult { path: p, album: None, cover_url: None }));
        }
        let (inner, t) = (self.cur(), track.clone());
        let found = self.spawn(async move { inner.covers.get_low_with_meta(&t).await }).await??;
        if let Some(f) = &found {
            self.keep_download_cover(track, &f.path);
        }
        Ok(found)
    }

    pub async fn cover_medium_with_meta(&self, track: &Track) -> anyhow::Result<Option<cover::CoverResult>> {
        if cover::data_saver() {
            return Ok(None);
        }
        if let Some(p) = self.own_cover(track) {
            return Ok(Some(cover::CoverResult { path: p, album: None, cover_url: None }));
        }
        let (inner, t) = (self.cur(), track.clone());
        let found = self.spawn(async move { inner.covers.get_medium_with_meta(&t).await }).await??;
        if let Some(f) = &found {
            self.keep_download_cover(track, &f.path);
        }
        Ok(found)
    }

    pub async fn cover_high_with_meta(&self, track: &Track) -> anyhow::Result<Option<cover::CoverResult>> {
        if cover::data_saver() {
            return Ok(None);
        }
        if let Some(p) = self.own_cover(track) {
            return Ok(Some(cover::CoverResult { path: p, album: None, cover_url: None }));
        }
        let (inner, t) = (self.cur(), track.clone());
        let found = self.spawn(async move { inner.covers.get_high_with_meta(&t).await }).await??;
        if let Some(f) = &found {
            self.keep_download_cover(track, &f.path);
        }
        Ok(found)
    }

    pub fn cover_pair_on_disk(&self, track: &Track) -> cover::CoverPair {
        if let Some(p) = self.own_cover(track) {
            return cover::CoverPair { low: Some(p.clone()), medium: Some(p.clone()), high: Some(p) };
        }
        self.cur().covers.cached_pair(track)
    }

    /// Copies `src` as the kept cover of `track` when it is a downloaded song
    /// that has none yet. Returns the kept file.
    fn keep_download_cover(&self, track: &Track, src: &Path) -> Option<PathBuf> {
        if !self.downloads.contains(track) {
            return None;
        }
        let kept = downloads::kept_cover_path(track);
        if kept.is_file() {
            return Some(kept);
        }
        match downloads::keep_cover(track, src) {
            Ok(()) => Some(kept),
            Err(e) => {
                tracing::debug!("could not keep cover of download: {e:#}");
                None
            }
        }
    }

    /// A cover the app keeps itself: local files, imports and downloaded songs.
    fn own_cover(&self, track: &Track) -> Option<PathBuf> {
        if let Some(p) = self.local.cover(track) {
            return Some(p);
        }
        if self.imports.contains(track) {
            let p = import::local::cover_path(&self.imports, track);
            if p.is_file() {
                return Some(p);
            }
        }
        if self.downloads.contains(track) {
            let p = downloads::kept_cover_path(track);
            if p.is_file() {
                return Some(p);
            }
            // Saved before its cover was found (or while offline): any cover
            // in the cache becomes the kept one, without the network.
            if let Some(src) = self.cur().covers.cached_any(track) {
                return self.keep_download_cover(track, &src).or(Some(src));
            }
        }
        None
    }

    /// A cover that is already on this device (own covers or the cover cache).
    /// Never asks the network, so it answers right away.
    pub fn cover_on_disk(&self, track: &Track) -> Option<PathBuf> {
        self.own_cover(track).or_else(|| self.cur().covers.cached_now(track))
    }

    /// How long the server still asks us to wait before the next cover lookup.
    pub fn covers_busy_for(&self) -> Option<std::time::Duration> {
        self.cur().covers.busy_for()
    }

    /// Progressively resolves missing album / upgraded cover metadata via the cover chain.
    pub async fn resolve_track_meta(&self, track: &Track) -> anyhow::Result<Option<(Option<String>, Option<String>)>> {
        let (inner, track) = (self.cur(), track.clone());
        self.spawn(async move { inner.covers.resolve_meta(&track).await }).await?
    }

    pub async fn import(
        &self,
        input: ImportInput,
        progress: flume_like::Sender<ImportProgress>,
    ) -> anyhow::Result<ImportResult> {
        let inner = self.cur();
        self.spawn(async move {
            if inner.server_providers.as_ref().is_none_or(|p| p.is_empty()) {
                if let Some(server) = &inner.server {
                    if let Ok(health) = server.health().await {
                        library::set_playlist_track_limit(health.playlist_max_tracks);
                    }
                }
            }
            let (list, origin) = import::fetch_list_with_progress(&input, &inner.providers, inner.server.as_ref(), &inner.http, &inner.config.keys, Some(&progress)).await?;
            if list.tracks.len() > library::playlist_track_limit() {
                anyhow::bail!("Playlists may contain at most {} songs", library::playlist_track_limit());
            }
            let worker = inner.clone();
            let guard = Arc::new(inner::ImportMatchGuard::new());
            let result = import::match_all(list, origin, progress, move |t| {
                let inner = worker.clone();
                let guard = guard.clone();
                async move { inner.match_for_import_guarded(&t, &guard).await }
            })
            .await;
            inner.resolver.cache().flush();
            Ok(result)
        })
        .await?
    }

    /// The library of a connected service (`keys`: the app's current keys,
    /// which may be newer than the backend's).
    pub fn library_source(
        &self,
        service: import::accounts::Service,
        login: import::accounts::Login,
        keys: config::ApiKeys,
    ) -> anyhow::Result<Arc<dyn import::accounts::LibrarySource>> {
        let inner = self.cur();
        let ctx = import::accounts::SourceCtx {
            http: inner.http.clone(),
            keys,
            lastfm: inner.providers.lastfm.clone(),
            deezer: inner.providers.deezer.clone(),
            reader: Arc::new(InnerReader(inner.clone())),
        };
        import::accounts::source(service, login, ctx)
    }

    /// Song lists in pasted text (many links copied in Spotify & co.):
    /// (single songs, lists). Used to tell a pasted link list from a search.
    pub fn pasted_links(text: &str) -> (usize, usize) {
        let p = import::keyless::parse_pasted(text);
        (p.songs.len(), p.lists.len())
    }

    /// `text` is exactly one song link (Spotify, YouTube, Deezer), nothing else.
    pub fn is_song_link(text: &str) -> bool {
        let p = import::keyless::parse_pasted(text);
        p.songs.len() == 1 && p.lists.is_empty() && text.split_whitespace().count() == 1
    }

    /// The songs behind pasted song links, in order (unreadable ones left out).
    pub async fn songs_from_links(&self, text: &str) -> anyhow::Result<Vec<Track>> {
        self.songs_from_links_with_progress(text, None).await
    }

    /// Same as [`Self::songs_from_links`], emitting reading progress as songs arrive.
    pub async fn songs_from_links_with_progress(
        &self,
        text: &str,
        progress: Option<flume_like::Sender<ImportProgress>>,
    ) -> anyhow::Result<Vec<Track>> {
        use import::accounts::LinkReader;
        let songs = import::keyless::parse_pasted(text).songs;
        if songs.is_empty() {
            return Ok(Vec::new());
        }
        let inner = self.cur();
        self.spawn(async move { InnerReader(inner).songs_with_progress(songs, progress.as_ref(), None).await }).await
    }

    /// What the connected account holds (counts, playlists).
    pub async fn library_overview(&self, src: Arc<dyn import::accounts::LibrarySource>) -> anyhow::Result<import::accounts::Overview> {
        self.spawn(async move { src.overview().await }).await?
    }

    /// Moves the picked collections one after the other: reads each (reporting
    /// live reading progress), matches its songs (8 in parallel, metadata-only)
    /// and reports it as `MigrationEvent::Done` for the app to save. `cancel`
    /// stops immediately; a cancelled collection is not reported as done.
    pub async fn migrate(
        &self,
        src: Arc<dyn import::accounts::LibrarySource>,
        collections: Vec<import::accounts::Collection>,
        events: flume_like::Sender<import::accounts::MigrationEvent>,
        cancel: Arc<std::sync::atomic::AtomicBool>,
    ) -> anyhow::Result<()> {
        use import::accounts::{Fetched, Kind, MigrationEvent as Ev, MigrationPhase, Migrated};
        use std::sync::atomic::Ordering;
        let inner = self.cur();
        self.spawn(async move {
            if inner.server_providers.as_ref().is_none_or(|p| p.is_empty()) {
                if let Some(server) = &inner.server {
                    if let Ok(health) = server.health().await {
                        library::set_playlist_track_limit(health.playlist_max_tracks);
                    }
                }
            }
            let total = collections.len();
            // Sum known track counts up front so transferring e.g. 15 playlists
            // of 70 songs (= 1,050 songs) immediately defers matching to playback
            // instead of firing 1,050 resolve/search requests.
            let known_total: usize = collections
                .iter()
                .filter(|c| matches!(c.kind, Kind::Liked | Kind::Playlist))
                .filter_map(|c| c.count)
                .sum();
            let mut eager_matched: usize = 0;
            let match_guard = Arc::new(inner::ImportMatchGuard::new());
            let stopped = || cancel.load(Ordering::Relaxed);
            for (index, c) in collections.into_iter().enumerate() {
                if stopped() {
                    let _ = events.send(Ev::Finished { cancelled: true });
                    return;
                }
                let _ = events.send(Ev::Collection { index, total, collection: c.clone() });
                let (rtx, mut rrx) = flume_like::channel::<ImportProgress>();
                let read_events = events.clone();
                let read_fwd = tokio::spawn(async move {
                    while let Some(p) = rrx.recv().await {
                        let _ = read_events.send(Ev::Progress { phase: MigrationPhase::Reading, done: p.done, total: p.total });
                    }
                });
                let fetched = src.fetch_with_progress(&c, Some(&rtx), Some(&cancel)).await;
                drop(rtx);
                let _ = read_fwd.await;
                if stopped() {
                    let _ = events.send(Ev::Finished { cancelled: true });
                    return;
                }
                let result = match fetched {
                    Err(e) => {
                        let _ = events.send(Ev::Failed { collection: c, error: format!("{e:#}") });
                        continue;
                    }
                    Ok(fetched @ (Fetched::Tracks(_) | Fetched::Named(..))) => {
                        let (name, tracks) = match fetched {
                            Fetched::Named(name, tracks) if c.name.trim().is_empty() => (name, tracks),
                            Fetched::Named(_, tracks) | Fetched::Tracks(tracks) => (c.name.clone(), tracks),
                            _ => unreachable!(),
                        };
                        if c.kind != Kind::Liked && tracks.len() > library::playlist_track_limit() {
                            let _ = events.send(Ev::Failed { collection: c, error: format!("Playlists may contain at most {} songs", library::playlist_track_limit()) });
                            continue;
                        }
                        let defer = known_total > import::MAX_EAGER_MATCH_TRACKS
                            || eager_matched.saturating_add(tracks.len()) > import::MAX_EAGER_MATCH_TRACKS;
                        if !defer {
                            eager_matched = eager_matched.saturating_add(tracks.len());
                        }
                        let (ptx, mut prx) = flume_like::channel::<ImportProgress>();
                        let fwd_events = events.clone();
                        let fwd = tokio::spawn(async move {
                            while let Some(p) = prx.recv().await {
                                let _ = fwd_events.send(Ev::Progress { phase: MigrationPhase::Matching, done: p.done, total: p.total });
                            }
                        });
                        let kind = match c.kind {
                            Kind::Liked => "liked",
                            _ => "playlist",
                        };
                        let list = import::files::ParsedList { name, label: format!("{}/{kind}", src.service().key()), tracks };
                        let worker = inner.clone();
                        let guard = match_guard.clone();
                        let res = import::match_all_with_options(list, c.origin.clone(), ptx, Some(cancel.clone()), defer, move |t| {
                            let inner = worker.clone();
                            let guard = guard.clone();
                            async move { inner.match_for_import_guarded(&t, &guard).await }
                        })
                        .await;
                        let _ = fwd.await;
                        inner.resolver.cache().flush();
                        if stopped() {
                            let _ = events.send(Ev::Finished { cancelled: true });
                            return;
                        }
                        Migrated::Tracks(res)
                    }
                    Ok(Fetched::Albums(a)) => Migrated::Albums(a),
                    Ok(Fetched::Artists(a)) => Migrated::Artists(a),
                };
                let _ = events.send(Ev::Done { collection: c, result });
            }
            let _ = events.send(Ev::Finished { cancelled: false });
        })
        .await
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

/// Reads links and files for the library move like a pasted link import.
struct InnerReader(Arc<Inner>);

#[async_trait::async_trait]
impl import::accounts::LinkReader for InnerReader {
    async fn list(&self, input: ImportInput) -> anyhow::Result<import::files::ParsedList> {
        self.list_with_progress(input, None, None).await
    }

    async fn songs(&self, songs: Vec<import::keyless::SongLink>) -> Vec<Track> {
        self.songs_with_progress(songs, None, None).await
    }

    async fn list_with_progress(
        &self,
        input: ImportInput,
        progress: Option<&flume_like::Sender<ImportProgress>>,
        cancel: Option<&Arc<std::sync::atomic::AtomicBool>>,
    ) -> anyhow::Result<import::files::ParsedList> {
        let i = &self.0;
        Ok(import::fetch_list_with_options(&input, &i.providers, i.server.as_ref(), &i.http, &i.config.keys, progress, cancel).await?.0)
    }

    async fn songs_with_progress(
        &self,
        songs: Vec<import::keyless::SongLink>,
        progress: Option<&flume_like::Sender<ImportProgress>>,
        cancel: Option<&Arc<std::sync::atomic::AtomicBool>>,
    ) -> Vec<Track> {
        let i = &self.0;
        let dz = i.providers.deezer.clone().unwrap_or_else(|| Arc::new(providers::deezer::Deezer::new(i.http.clone())));
        import::keyless::read_songs_with_progress(&songs, i.providers.spotify.as_ref(), &dz, &i.http, progress, cancel).await
    }

    async fn peek_link(&self, url: &str, src: &import::RemoteSource) -> Option<(String, Option<String>, Option<usize>)> {
        import::keyless::peek_link_meta(&self.0.http, url, src).await
    }

    async fn fill_takeout(
        &self,
        tracks: Vec<Track>,
        progress: Option<&flume_like::Sender<ImportProgress>>,
        cancel: Option<&Arc<std::sync::atomic::AtomicBool>>,
    ) -> Vec<Track> {
        import::keyless::fill_takeout_with_progress(&self.0.http, tracks, progress, cancel).await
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

/// Saves what belongs to a downloaded song besides its audio: the album name
/// (also remembered in the download index), the cover (kept apart from the
/// cover cache so it is never pruned) and the lyrics (lyrics cache). Best
/// effort: a failure only means the song shows less while offline.
async fn save_download_extras(inner: Arc<Inner>, dl: Arc<downloads::Downloads>, track: Track) {
    let mut full = track.clone();
    if full.album.as_deref().is_none_or(|a| a.trim().is_empty()) {
        match inner.covers.resolve_meta(&full).await {
            Ok(Some((cover_url, album))) => {
                dl.update_meta(&track, album.as_deref(), cover_url.as_deref());
                if album.is_some() {
                    full.album = album;
                }
                if let Some(u) = cover_url.filter(|u| !cover::is_youtube_cover(u)) {
                    if full.cover_url.as_deref().is_none_or(cover::is_youtube_cover) {
                        full.cover_url = Some(u);
                    }
                }
            }
            Ok(None) => {}
            Err(e) => tracing::debug!("album lookup for download failed: {e:#}"),
        }
    }
    if !downloads::kept_cover_path(&track).is_file() {
        match inner.covers.get_with_meta(&full).await {
            Ok(Some(found)) => {
                if found.album.is_some() || found.cover_url.is_some() {
                    dl.update_meta(&track, found.album.as_deref(), found.cover_url.as_deref());
                }
                if let Err(e) = downloads::keep_cover(&track, &found.path) {
                    tracing::debug!("could not keep cover of download: {e:#}");
                }
            }
            Ok(None) => {}
            Err(e) => tracing::debug!("cover for download failed: {e:#}"),
        }
    }
    if let Err(e) = inner.lyrics(&full).await {
        tracing::debug!("lyrics for download failed: {e:#}");
    }
}

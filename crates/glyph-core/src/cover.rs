//! Cover cache: size-normalised JPEGs on disk (LRU, 500 MB) with the fallback
//! chain non-YouTube cover -> Spotify/Deezer -> MusicBrainz Cover Art Archive,
//! falling back to YouTube thumbnails only when no other cover exists.
//! If everything fails the UI draws a generated ASCII pattern (`None`).

use crate::dedupe::{artist_similarity, normalize_artist, normalize_title, title_similarity, track_key};
use crate::paths;
use crate::providers::Providers;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use glyph_protocol::{ProviderId, Track};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

/// Data saver on: covers are fetched in a small size.
static DATA_SAVER: AtomicBool = AtomicBool::new(false);

pub fn set_data_saver(on: bool) {
    DATA_SAVER.store(on, Ordering::Relaxed);
}

pub fn data_saver() -> bool {
    DATA_SAVER.load(Ordering::Relaxed)
}

/// The same picture in a small size (~200-250 px) where the host supports it.
pub fn small_cover_url(url: &str) -> String {
    glyph_protocol::images::low_quality_url(url)
}

/// The same picture in medium resolution (~480-544 px) where the host supports it.
pub fn medium_cover_url(url: &str) -> String {
    glyph_protocol::images::medium_quality_url(url)
}

/// The same picture in high resolution (up to 1000 px) where the host supports it.
pub fn high_cover_url(url: &str) -> String {
    glyph_protocol::images::high_quality_url(url)
}

/// `true` when `url` (or its `/v1/upstream?url=` target) points to a YouTube
/// image host (`ytimg.com`, `youtube.com`, `ggpht.com`).
pub fn is_youtube_cover(url: &str) -> bool {
    fn yt_host(host: &str) -> bool {
        const YT_HOSTS: &[&str] = &["ytimg.com", "youtube.com", "ggpht.com"];
        let h = host.to_ascii_lowercase();
        YT_HOSTS.iter().any(|s| h == *s || h.ends_with(&format!(".{s}")))
    }
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.path().ends_with("/v1/upstream") {
        if let Some((_, inner)) = parsed.query_pairs().find(|(k, _)| k == "url") {
            if let Ok(inner_url) = reqwest::Url::parse(&inner) {
                return inner_url.host_str().is_some_and(yt_host);
            }
        }
    }
    parsed.host_str().is_some_and(yt_host)
}

/// `true` when the cached file's header dimensions are within 10% of 1:1
/// (so 4:3 and 16:9 YouTube thumbnails are detected without decoding pixels).
fn is_roughly_square(path: &Path) -> bool {
    match image::image_dimensions(path) {
        Ok((w, h)) if w > 0 && h > 0 => w.min(h) * 100 >= w.max(h) * 90,
        _ => true,
    }
}

/// The device has no network (Android reports it; elsewhere unknown = online)
/// or the server is known to be down.
fn device_offline() -> bool {
    crate::connectivity::platform_online() == Some(false) || crate::outage::current().is_some()
}

pub const MAX_CACHE_BYTES: u64 = 500 * 1024 * 1024;
/// Longest edge of a high-quality cached cover.
pub const COVER_PX: u32 = 1000;
/// Longest edge of a medium-quality cached cover.
pub const COVER_MED_PX: u32 = 512;
/// Longest edge of a low-quality / data-saver cached cover.
pub const COVER_LOW_PX: u32 = 200;
pub(crate) const MAX_DOWNLOAD: usize = 12 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverQuality {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoverPair {
    pub low: Option<PathBuf>,
    pub medium: Option<PathBuf>,
    pub high: Option<PathBuf>,
}
/// Cap simultaneous full-res cover/artist image decodes to keep peak heap small.
const MAX_CONCURRENT_IMAGE_DECODES: usize = 4;
const PRUNE_INTERVAL: Duration = Duration::from_secs(60);

fn image_decode_semaphore() -> &'static tokio::sync::Semaphore {
    static SEM: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    SEM.get_or_init(|| tokio::sync::Semaphore::new(MAX_CONCURRENT_IMAGE_DECODES))
}

#[derive(Debug, Clone)]
pub struct CoverResult {
    pub path: PathBuf,
    pub album: Option<String>,
    pub cover_url: Option<String>,
}

/// Pacing between `/v1/upstream` cover downloads (~660/min, well inside the
/// media bucket of 1200/min per IP).
const SERVER_REQ_GAP: Duration = Duration::from_millis(90);
/// So many downloads may start at once after a quiet time, so a new page fills
/// in together. The worst minute (this and ~660) still stays well below the
/// bucket, which artist pictures and audio share.
const SERVER_REQ_BURST: u32 = 24;
/// Base pacing between `POST /v1/cover` metadata lookups (covered by the strict API
/// bucket: <= 133 req/min base, adaptively slows to ~50 req/min on 429).
const SERVER_META_REQ_GAP_BASE_MS: u64 = 450;
const SERVER_META_REQ_GAP_MAX_MS: u64 = 1_200;
const SERVER_RATE_LIMIT_DEFAULT_SECS: u64 = 30;

/// How long a track whose entire cover chain failed is skipped before retrying.
const MISS_TTL: Duration = Duration::from_secs(120);
/// How long an in-memory `POST /v1/cover` answer is reused across Low/Medium/High tiers.
const SERVER_META_CACHE_TTL: Duration = Duration::from_secs(600);

pub struct CoverCache {
    server: Option<crate::server_client::ServerClient>,
    server_musicbrainz: Option<Arc<crate::providers::musicbrainz::MusicBrainz>>,
    dir: PathBuf,
    max_bytes: u64,
    http: reqwest::Client,
    providers: Arc<Providers>,
    /// Songs for which the whole chain failed recently (expires after `MISS_TTL`).
    misses: Mutex<HashMap<String, std::time::Instant>>,
    /// Coalesces concurrent Low/Medium/High `POST /v1/cover` lookups for the same song.
    server_meta_cache: Mutex<HashMap<String, (std::time::Instant, crate::server_client::CoverMeta)>>,
    meta_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Tracks whose album metadata was already checked cleanly this session.
    meta_checked: Mutex<HashSet<String>>,
    /// Non-square cached covers already checked for a non-YouTube upgrade this session.
    upgraded: Mutex<HashSet<String>>,
    last_prune: Mutex<Option<std::time::Instant>>,
    pruning: Arc<AtomicBool>,
    /// Bounds concurrent network high-res cover lookups so large playlists load progressively.
    fetch_sem: tokio::sync::Semaphore,
    /// Separate higher-concurrency pool for fast low-res previews so they never stall behind high-res.
    fetch_low_sem: tokio::sync::Semaphore,
    /// Medium covers (grids) get their own pool, so they never hold up the big
    /// now-playing cover.
    fetch_med_sem: tokio::sync::Semaphore,
    /// Album look-ups for list rows (`resolve_meta`) have their own pool, so
    /// they never hold up a cover download.
    meta_sem: tokio::sync::Semaphore,
    /// One medium/high download per song at a time: the high download also
    /// writes the medium file, so the medium ask waits and reads it instead of
    /// downloading the same picture again.
    fetch_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// The server has no `POST /v1/cover/img` (older version): not asked again.
    server_img_unsupported: AtomicBool,
    /// When the next download would start at one per `SERVER_REQ_GAP`; the
    /// real ones run ahead of it by up to `SERVER_REQ_BURST`.
    next_server_req: tokio::sync::Mutex<Option<std::time::Instant>>,
    last_server_meta_req: tokio::sync::Mutex<Option<std::time::Instant>>,
    server_meta_gap_ms: std::sync::atomic::AtomicU64,
    server_cooldown_until: Mutex<Option<std::time::Instant>>,
}

impl CoverCache {
    pub fn new(dir: PathBuf, http: reqwest::Client, providers: Arc<Providers>) -> Self {
        Self {
            server: None,
            server_musicbrainz: None,
            dir,
            max_bytes: MAX_CACHE_BYTES,
            http,
            providers,
            misses: Mutex::new(HashMap::new()),
            server_meta_cache: Mutex::new(HashMap::new()),
            meta_locks: Mutex::new(HashMap::new()),
            meta_checked: Mutex::new(HashSet::new()),
            upgraded: Mutex::new(HashSet::new()),
            last_prune: Mutex::new(None),
            pruning: Arc::new(AtomicBool::new(false)),
            fetch_sem: tokio::sync::Semaphore::new(3),
            fetch_low_sem: tokio::sync::Semaphore::new(6),
            fetch_med_sem: tokio::sync::Semaphore::new(3),
            meta_sem: tokio::sync::Semaphore::new(2),
            fetch_locks: Mutex::new(HashMap::new()),
            server_img_unsupported: AtomicBool::new(false),
            next_server_req: tokio::sync::Mutex::new(None),
            last_server_meta_req: tokio::sync::Mutex::new(None),
            server_meta_gap_ms: std::sync::atomic::AtomicU64::new(SERVER_META_REQ_GAP_BASE_MS),
            server_cooldown_until: Mutex::new(None),
        }
    }

    pub fn with_server(mut self, server: Option<crate::server_client::ServerClient>) -> Self {
        self.server_musicbrainz = server.as_ref().filter(|_| self.providers.musicbrainz.is_some())
            .map(|s| Arc::new(crate::providers::musicbrainz::MusicBrainz::new(self.http.clone()).with_server(s.clone())));
        self.server = server;
        self
    }

    pub fn with_max_bytes(mut self, max: u64) -> Self {
        self.max_bytes = max;
        self
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_for_low(&self, key: &str) -> PathBuf {
        self.dir.join(format!("validated-v3-low-{key}.jpg"))
    }

    fn path_for_medium(&self, key: &str) -> PathBuf {
        self.dir.join(format!("validated-v3-med-{key}.jpg"))
    }

    fn path_for_high(&self, key: &str) -> PathBuf {
        self.dir.join(format!("validated-v3-high-{key}.jpg"))
    }

    fn path_for_legacy(&self, key: &str) -> PathBuf {
        self.dir.join(format!("validated-v2-{key}.jpg"))
    }

    fn path_for_quality(&self, key: &str, quality: CoverQuality) -> PathBuf {
        match quality {
            CoverQuality::Low => self.path_for_low(key),
            CoverQuality::Medium => self.path_for_medium(key),
            CoverQuality::High => self.path_for_high(key),
        }
    }

    fn path_for(&self, key: &str) -> PathBuf {
        // Low and high quality covers live under distinct filenames so a
        // data-saver fetch never poisons the full-resolution cache.
        self.path_for_quality(key, if data_saver() { CoverQuality::Low } else { CoverQuality::High })
    }

    fn try_claim_upgrade(&self, key: &str) -> bool {
        self.upgraded.lock().unwrap_or_else(|e| e.into_inner()).insert(key.to_string())
    }

    fn server_cooling_down(&self) -> bool {
        let now = std::time::Instant::now();
        let mut g = self.server_cooldown_until.lock().unwrap_or_else(|e| e.into_inner());
        match *g {
            Some(until) if until > now => true,
            Some(_) => { *g = None; false }
            None => false,
        }
    }

    /// How long the server still asks us to wait (after a "too many requests").
    pub fn busy_for(&self) -> Option<Duration> {
        let now = std::time::Instant::now();
        let g = self.server_cooldown_until.lock().unwrap_or_else(|e| e.into_inner());
        g.filter(|until| *until > now).map(|until| until - now)
    }

    /// The cover already on disk, without asking the network. `None` when it is
    /// missing, broken, or not square (those go through [`Self::get_with_meta`]).
    pub fn cached(&self, track: &Track) -> Option<PathBuf> {
        let path = self.path_for(&paths::hash_hex(&track_key(track)));
        if !path.is_file() || cached_truncated(&path) || !is_roughly_square(&path) {
            return None;
        }
        touch(&path);
        Some(path)
    }

    /// Any cover of the song on disk, also a non-square one (a YouTube
    /// thumbnail). Always prefers the sharpest file already cached locally
    /// (zero network bytes, even under Data Saver).
    pub fn cached_any(&self, track: &Track) -> Option<PathBuf> {
        let key = paths::hash_hex(&track_key(track));
        let candidates = [
            self.path_for_high(&key),
            self.path_for_medium(&key),
            self.path_for_low(&key),
            self.path_for_legacy(&key),
        ];
        for path in candidates {
            if path.is_file() && !cached_truncated(&path) {
                touch(&path);
                return Some(path);
            }
        }
        None
    }

    /// Cached low-, medium-, and high-quality cover paths already on disk
    /// without touching the network. Even under Data Saver, locally cached
    /// high-resolution files are returned since displaying them costs 0 bytes.
    pub fn cached_pair(&self, track: &Track) -> CoverPair {
        let key = paths::hash_hex(&track_key(track));
        let settled = device_offline()
            || self.server_cooling_down()
            || self.upgraded.lock().unwrap_or_else(|e| e.into_inner()).contains(&key);
        let valid = |p: &Path| p.is_file() && !cached_truncated(p) && (is_roughly_square(p) || settled);
        let low_p = self.path_for_low(&key);
        let legacy_p = self.path_for_legacy(&key);
        let low = if valid(&low_p) {
            touch(&low_p);
            Some(low_p)
        } else if valid(&legacy_p) {
            touch(&legacy_p);
            Some(legacy_p)
        } else {
            None
        };
        let med_p = self.path_for_medium(&key);
        let medium = if valid(&med_p) {
            touch(&med_p);
            Some(med_p)
        } else {
            None
        };
        let high_p = self.path_for_high(&key);
        let high = if valid(&high_p) {
            touch(&high_p);
            Some(high_p)
        } else {
            None
        };
        CoverPair { low, medium, high }
    }

    /// The cover on disk without the network, also a non-square one when it
    /// will not be upgraded right now (offline, server busy, or already tried
    /// this session). `None` = ask [`Self::get_with_meta`].
    pub fn cached_now(&self, track: &Track) -> Option<PathBuf> {
        if let Some(p) = self.cached(track) {
            return Some(p);
        }
        let key = paths::hash_hex(&track_key(track));
        let settled = device_offline()
            || self.server_cooling_down()
            || self.upgraded.lock().unwrap_or_else(|e| e.into_inner()).contains(&key);
        if settled { self.cached_any(track) } else { None }
    }

    fn note_rate_limit(&self, retry_after_s: Option<u64>, is_abuse_block: bool) {
        let default_s = if is_abuse_block { 900 } else { SERVER_RATE_LIMIT_DEFAULT_SECS };
        let secs = retry_after_s.unwrap_or(default_s).clamp(5, 86_400);
        let until = std::time::Instant::now() + Duration::from_secs(secs);
        let mut g = self.server_cooldown_until.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none_or(|cur| until > cur) {
            *g = Some(until);
        }
        // Slow down future POST /v1/cover metadata lookups so browsing a 1,000-song
        // imported playlist stays well below even guest per-minute API caps.
        let cur = self.server_meta_gap_ms.load(Ordering::Relaxed);
        let next = (cur.saturating_mul(3) / 2).clamp(650, SERVER_META_REQ_GAP_MAX_MS);
        self.server_meta_gap_ms.store(next, Ordering::Relaxed);
    }

    fn note_server_error(&self, err: &anyhow::Error) -> bool {
        if let Some(se) = err.downcast_ref::<crate::server_client::ServerError>() {
            if se.status == 429 || (se.status == 503 && se.retry_after_s.is_some()) {
                let blocked = matches!(se.code.as_str(), "temporarily_blocked" | "banned");
                self.note_rate_limit(se.retry_after_s, blocked);
                return true;
            }
            return se.status >= 500 || se.status == 408;
        }
        if let Some(re) = err.downcast_ref::<reqwest::Error>() {
            if re.status() == Some(reqwest::StatusCode::TOO_MANY_REQUESTS) {
                self.note_rate_limit(None, false);
                return true;
            }
            return re.is_timeout() || re.is_connect() || re.status().is_some_and(|s| s.is_server_error());
        }
        false
    }

    /// Waits for this download's turn, first come, first served (the lock
    /// queues in order). `false`: the server asked for a pause meanwhile, so a
    /// burst does not run on into its rate limit.
    async fn pace_server(&self) -> bool {
        let mut next = self.next_server_req.lock().await;
        if let Some(at) = *next {
            let ahead = at.saturating_duration_since(std::time::Instant::now());
            let wait = ahead.saturating_sub(SERVER_REQ_GAP * (SERVER_REQ_BURST - 1));
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
        }
        if self.server_cooling_down() { return false; }
        let now = std::time::Instant::now();
        *next = Some(next.map_or(now, |at| at.max(now)) + SERVER_REQ_GAP);
        true
    }

    async fn pace_server_meta(&self) -> bool {
        let mut last = self.last_server_meta_req.lock().await;
        if self.server_cooling_down() { return false; }
        let gap = Duration::from_millis(self.server_meta_gap_ms.load(Ordering::Relaxed));
        if let Some(at) = *last {
            let elapsed = at.elapsed();
            if elapsed < gap {
                tokio::time::sleep(gap - elapsed).await;
            }
        }
        if self.server_cooling_down() { return false; }
        *last = Some(std::time::Instant::now());
        true
    }

    /// A fetched cover; an album found on the way is remembered for the song.
    fn found(&self, track: &Track, path: PathBuf, album: Option<String>, cover_url: Option<String>) -> CoverResult {
        if album.as_deref().is_some_and(|a| !a.trim().is_empty()) {
            crate::album_names::remember(track, album.as_deref());
        }
        CoverResult { path: self.finish(path), album, cover_url }
    }

    /// Cached cover for the song, fetching it through the fallback chain if needed.
    pub async fn get(&self, track: &Track) -> Result<Option<PathBuf>> {
        Ok(self.get_with_meta(track).await?.map(|r| r.path))
    }

    /// Cached cover plus any freshly discovered album / cover URL metadata.
    /// Respects Data Saver (fetches low quality when Data Saver is on, high otherwise).
    pub async fn get_with_meta(&self, track: &Track) -> Result<Option<CoverResult>> {
        let quality = if data_saver() { CoverQuality::Low } else { CoverQuality::High };
        self.get_quality_with_meta(track, quality).await
    }

    /// Fast low-quality cover (~200 px) for immediate display and Data Saver.
    /// If a higher-resolution cover is already cached locally on disk, returns
    /// it immediately without an extra network fetch (even under Data Saver).
    pub async fn get_low_with_meta(&self, track: &Track) -> Result<Option<CoverResult>> {
        let key = paths::hash_hex(&track_key(track));
        for better in [self.path_for_high(&key), self.path_for_medium(&key)] {
            if better.is_file() && !cached_truncated(&better) && is_roughly_square(&better) {
                touch(&better);
                return Ok(Some(CoverResult { path: better, album: None, cover_url: None }));
            }
        }
        self.get_quality_with_meta(track, CoverQuality::Low).await
    }

    /// Medium-quality cover (~512 px) loaded between low and high. Returns
    /// locally cached high/medium if present; otherwise returns `Ok(None)` under
    /// Data Saver without touching the network.
    pub async fn get_medium_with_meta(&self, track: &Track) -> Result<Option<CoverResult>> {
        let key = paths::hash_hex(&track_key(track));
        for better in [self.path_for_high(&key), self.path_for_medium(&key)] {
            if better.is_file() && !cached_truncated(&better) && is_roughly_square(&better) {
                touch(&better);
                return Ok(Some(CoverResult { path: better, album: None, cover_url: None }));
            }
        }
        if data_saver() {
            return Ok(None);
        }
        self.get_quality_with_meta(track, CoverQuality::Medium).await
    }

    /// Full high-quality cover (up to 1000 px). Returns a locally cached high
    /// file if already on disk (even under Data Saver), otherwise returns
    /// `Ok(None)` under Data Saver so high-res covers are never downloaded.
    pub async fn get_high_with_meta(&self, track: &Track) -> Result<Option<CoverResult>> {
        let key = paths::hash_hex(&track_key(track));
        let high = self.path_for_high(&key);
        if high.is_file() && !cached_truncated(&high) && is_roughly_square(&high) {
            touch(&high);
            return Ok(Some(CoverResult { path: high, album: None, cover_url: None }));
        }
        if data_saver() {
            return Ok(None);
        }
        self.get_quality_with_meta(track, CoverQuality::High).await
    }

    /// The cover straight from the server (`POST /v1/cover/img`), stored as
    /// `path`. `None`: not there, server busy or too old; the lookup goes on.
    async fn from_server_picture(&self, track: &Track, path: &Path, quality: CoverQuality) -> Option<CoverResult> {
        let server = self.server.as_ref()?;
        if self.server_img_unsupported.load(Ordering::Relaxed) || self.server_cooling_down() {
            return None;
        }
        let size = match quality {
            CoverQuality::Low => "low",
            CoverQuality::Medium => "medium",
            CoverQuality::High => "high",
        };
        let picture = match server.cover_image(track, size).await {
            Ok(Some(p)) => p,
            Ok(None) => return None,
            Err(e) => {
                if e.downcast_ref::<crate::server_client::CoverImageUnsupported>().is_some() {
                    self.server_img_unsupported.store(true, Ordering::Relaxed);
                } else {
                    self.note_server_error(&e);
                }
                return None;
            }
        };
        // Checked like any download: a cut-off or broken file is never kept.
        if is_truncated_jpeg(&picture.bytes) {
            return None;
        }
        let bytes = picture.bytes;
        let dest = path.to_path_buf();
        let stored = tokio::task::spawn_blocking(move || -> Result<()> {
            decode_image(&bytes)?;
            paths::write_atomic(&dest, &bytes)
        })
        .await
        .ok()?;
        stored.ok()?;
        Some(self.found(track, path.to_path_buf(), picture.album, picture.cover_url))
    }

    fn sem_for(&self, quality: CoverQuality) -> &tokio::sync::Semaphore {
        match quality {
            CoverQuality::Low => &self.fetch_low_sem,
            CoverQuality::Medium => &self.fetch_med_sem,
            CoverQuality::High => &self.fetch_sem,
        }
    }

    fn fetch_lock(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.fetch_locks.lock().unwrap_or_else(|e| e.into_inner());
        if locks.len() > 1024 {
            locks.retain(|_, l| Arc::strong_count(l) > 1);
        }
        locks.entry(key.to_string()).or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))).clone()
    }

    fn is_recent_miss(&self, key: &str) -> bool {
        let mut g = self.misses.lock().unwrap_or_else(|e| e.into_inner());
        match g.get(key).copied() {
            Some(at) if at.elapsed() < MISS_TTL => true,
            Some(_) => {
                g.remove(key);
                false
            }
            None => false,
        }
    }

    fn record_miss(&self, key: String) {
        let mut g = self.misses.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() > 2048 {
            g.retain(|_, at| at.elapsed() < MISS_TTL);
        }
        g.insert(key, std::time::Instant::now());
    }

    async fn fetch_server_meta_coalesced(
        &self,
        server: &crate::server_client::ServerClient,
        key: &str,
        candidate: &Track,
    ) -> Result<Option<crate::server_client::CoverMeta>> {
        // Album backfill and image loading can share the same search. Keep
        // provider covers separate from requests to replace a broken URL.
        let cache_key = paths::hash_hex(&format!("{key}|{}|{}|{}|{}", data_saver(),
            candidate.isrc.as_deref().unwrap_or_default(),
            candidate.album.as_deref().unwrap_or_default(),
            candidate.cover_url.as_deref().unwrap_or_default()));
        let key = cache_key.as_str();
        {
            let mut cache = self.server_meta_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, meta)) = cache.get(key) {
                if at.elapsed() < SERVER_META_CACHE_TTL {
                    return Ok(Some(meta.clone()));
                }
                cache.remove(key);
            }
        }
        let lock = {
            let mut locks = self.meta_locks.lock().unwrap_or_else(|e| e.into_inner());
            if locks.len() > 1024 {
                locks.retain(|_, l| Arc::strong_count(l) > 1);
            }
            locks
                .entry(key.to_string())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
                .clone()
        };
        let _guard = lock.lock().await;
        {
            let cache = self.server_meta_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, meta)) = cache.get(key) {
                if at.elapsed() < SERVER_META_CACHE_TTL {
                    return Ok(Some(meta.clone()));
                }
            }
        }
        if !self.pace_server_meta().await { return Ok(None); }
        let meta = server.cover_meta(candidate).await?;
        let mut cache = self.server_meta_cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() > 1024 {
            cache.retain(|_, (at, _)| at.elapsed() < SERVER_META_CACHE_TTL);
        }
        cache.insert(key.to_string(), (std::time::Instant::now(), meta.clone()));
        Ok(Some(meta))
    }

    async fn get_quality_with_meta(&self, track: &Track, quality: CoverQuality) -> Result<Option<CoverResult>> {
        if quality != CoverQuality::Low && data_saver() {
            return Ok(None);
        }
        let key = paths::hash_hex(&track_key(track));
        let path = self.path_for_quality(&key, quality);
        let low_sidecar = (quality != CoverQuality::Low).then(|| self.path_for_low(&key));
        let med_sidecar = (quality == CoverQuality::High).then(|| self.path_for_medium(&key));
        if path.is_file() {
            // Covers cached before cut-off downloads were rejected may be
            // half grey: fetch those again.
            if cached_truncated(&path) {
                let _ = std::fs::remove_file(&path);
            } else if !is_roughly_square(&path) && !self.server_cooling_down() && self.try_claim_upgrade(&key) {
                let sem = self.sem_for(quality);
                let _permit = sem.acquire().await?;
                let (ok, _, album, cover_url) = self.fetch_non_youtube_meta(track, &key, &path, quality, low_sidecar.as_deref(), med_sidecar.as_deref()).await;
                if ok {
                    return Ok(Some(self.found(track, path, album, cover_url)));
                }
                touch(&path);
                return Ok(Some(CoverResult { path, album: None, cover_url: None }));
            } else {
                touch(&path);
                return Ok(Some(CoverResult { path, album: None, cover_url: None }));
            }
        }
        if self.is_recent_miss(&key) {
            return Ok(None);
        }
        tokio::fs::create_dir_all(&self.dir).await?;
        let key_lock = (quality != CoverQuality::Low).then(|| self.fetch_lock(&key));
        let _key_guard = match &key_lock {
            Some(l) => Some(l.lock().await),
            None => None,
        };
        let sem = self.sem_for(quality);
        let _permit = sem.acquire().await?;
        if quality != CoverQuality::Low && data_saver() {
            return Ok(None);
        }
        // Another ask of this song finished while this one waited.
        if quality == CoverQuality::Medium {
            let high = self.path_for_high(&key);
            if high.is_file() && !cached_truncated(&high) {
                touch(&high);
                return Ok(Some(CoverResult { path: high, album: None, cover_url: None }));
            }
        }
        if path.is_file() && !cached_truncated(&path) {
            touch(&path);
            return Ok(Some(CoverResult { path, album: None, cover_url: None }));
        }
        if self.is_recent_miss(&key) {
            return Ok(None);
        }
        // The song already knows its (non-YouTube) cover: one plain download
        // (~0.15 s) is much faster than the server's lookup (~1.5 s when cold).
        if let (Some(u), Some(server)) = (track.cover_url.as_deref().filter(|u| !is_youtube_cover(u)), &self.server) {
            if !self.server_cooling_down() {
                let scaled = match quality {
                    CoverQuality::Low => small_cover_url(u),
                    CoverQuality::Medium => medium_cover_url(u),
                    CoverQuality::High => high_cover_url(u),
                };
                if self.pace_server().await {
                    match self.download_and_store(&server.upstream_url(&scaled), &path, quality, low_sidecar.as_deref(), med_sidecar.as_deref()).await {
                        Ok(()) => return Ok(Some(self.found(track, path, None, None))),
                        Err(e) => {
                            self.note_server_error(&e);
                        }
                    }
                }
            }
        }
        // One request: the server made this size from the big picture and keeps it.
        if let Some(found) = self.from_server_picture(track, &path, quality).await {
            return Ok(Some(found));
        }
        let (ok, mut transient, album, cover_url) = self.fetch_non_youtube_meta(track, &key, &path, quality, low_sidecar.as_deref(), med_sidecar.as_deref()).await;
        if ok {
            return Ok(Some(self.found(track, path, album, cover_url)));
        }
        // Last resort: YouTube thumbnail only when no square/non-YouTube cover exists.
        if let Some(u) = track.cover_url.as_deref().filter(|u| is_youtube_cover(u)) {
            if let Some(server) = &self.server {
                if self.server_cooling_down() || !self.pace_server().await {
                    transient = true;
                } else {
                    let target = match quality {
                        CoverQuality::Low => small_cover_url(u),
                        CoverQuality::Medium => medium_cover_url(u),
                        CoverQuality::High => high_cover_url(u),
                    };
                    match self.download_and_store(&server.upstream_url(&target), &path, quality, low_sidecar.as_deref(), med_sidecar.as_deref()).await {
                        Ok(()) => return Ok(Some(CoverResult { path: self.finish(path), album: None, cover_url: None })),
                        Err(e) => { transient |= self.note_server_error(&e); }
                    }
                }
            }
            let mut tried = Vec::new();
            if self.try_url(u, &path, quality, low_sidecar.as_deref(), med_sidecar.as_deref(), &mut tried, &mut transient).await {
                return Ok(Some(CoverResult { path: self.finish(path), album: None, cover_url: None }));
            }
        }
        // Offline or transient network error: never treat as a real "no cover".
        if !transient && !device_offline() {
            self.record_miss(key);
        }
        Ok(None)
    }

    /// Resolves missing album (and upgraded cover URL) progressively when a track's
    /// cover is already cached locally or has no album tag stored.
    pub async fn resolve_meta(&self, track: &Track) -> Result<Option<(Option<String>, Option<String>)>> {
        if track.album.as_deref().is_some_and(|a| !a.trim().is_empty()) {
            return Ok(None);
        }
        if track.title.trim().is_empty() || track.artist.trim().is_empty() {
            return Ok(None);
        }
        // Found (or not found) before, also in an earlier run: no network.
        match crate::album_names::lookup(track) {
            crate::album_names::Known::Album(a) => return Ok(Some((None, Some(a)))),
            crate::album_names::Known::Missing => return Ok(None),
            crate::album_names::Known::Unknown => {}
        }
        let key = paths::hash_hex(&track_key(track));
        if self.meta_checked.lock().unwrap_or_else(|e| e.into_inner()).contains(&key) {
            return Ok(None);
        }
        if self.server.is_some() && self.server_cooling_down() {
            return Ok(None);
        }
        let _permit = self.meta_sem.acquire().await?;
        let mut transient = false;
        let mut found_album: Option<String> = None;
        let mut found_cover: Option<String> = None;
        if let Some(server) = &self.server {
            if self.server_cooling_down() {
                return Ok(None);
            }
            match self.fetch_server_meta_coalesced(server, &key, track).await {
                Ok(None) => return Ok(None),
                Ok(Some(meta)) => {
                    found_album = meta.album;
                    found_cover = meta.raw_url.filter(|u| !is_youtube_cover(u));
                }
                Err(e) => {
                    transient = self.note_server_error(&e);
                    tracing::debug!("server meta backfill failed: {e}");
                }
            }
        }
        if found_album.is_none() && !transient {
            let hits = self.metadata_cover_hits(track);
            futures::pin_mut!(hits);
            while let Some((cover, album)) = hits.next().await {
                if found_cover.is_none() && !is_youtube_cover(&cover) {
                    found_cover = Some(cover);
                }
                if found_album.is_none() {
                    found_album = album.filter(|a| !a.trim().is_empty());
                }
                if found_album.is_some() {
                    break;
                }
            }
        }
        if !transient {
            self.meta_checked.lock().unwrap_or_else(|e| e.into_inner()).insert(key);
            crate::album_names::remember(track, found_album.as_deref());
        }
        if found_album.is_some() || found_cover.is_some() {
            Ok(Some((found_cover, found_album)))
        } else {
            Ok(None)
        }
    }

    /// Fetch a non-YouTube cover into `path`: non-YouTube provider URL,
    /// server metadata / Spotify / Deezer / Apple Music / SoundCloud / Audius,
    /// then MusicBrainz Cover Art Archive.
    async fn fetch_non_youtube_meta(
        &self,
        track: &Track,
        key: &str,
        path: &Path,
        quality: CoverQuality,
        low_sidecar: Option<&Path>,
        med_sidecar: Option<&Path>,
    ) -> (bool, bool, Option<String>, Option<String>) {
        let mut server_mb_checked = false;
        let mut transient = false;
        if let Some(u) = track.cover_url.as_deref().filter(|u| !is_youtube_cover(u)) {
            let scaled = match quality {
                CoverQuality::Low => small_cover_url(u),
                CoverQuality::Medium => medium_cover_url(u),
                CoverQuality::High => high_cover_url(u),
            };
            if let Some(server) = &self.server {
                if self.server_cooling_down() || !self.pace_server().await {
                    transient = true;
                } else {
                    match self.download_and_store(&server.upstream_url(&scaled), path, quality, low_sidecar, med_sidecar).await {
                        Ok(()) => return (true, false, None, None),
                        Err(e) => { transient |= self.note_server_error(&e); }
                    }
                }
            } else if self.download_and_store(&scaled, path, quality, low_sidecar, med_sidecar).await.is_ok() {
                return (true, false, None, None);
            }
        }
        if let Some(server) = &self.server {
            if self.server_cooling_down() {
                transient = true;
            } else {
                let mut candidate = track.clone();
                // Own non-YouTube URL was already tried above; ask server to search metadata if missing/failed.
                candidate.cover_url = None;
                let mut server_ok = true;
                match self.fetch_server_meta_coalesced(server, key, &candidate).await {
                    Ok(None) => {
                        server_ok = false;
                        transient = true;
                    }
                    Ok(Some(meta)) => {
                        let chosen = match quality {
                            CoverQuality::Low => meta.low_url.or(meta.url),
                            CoverQuality::Medium => meta.medium_url.or(meta.url),
                            CoverQuality::High => meta.url,
                        };
                        let raw_chosen = match quality {
                            CoverQuality::Low => meta.raw_low_url.or_else(|| meta.raw_url.clone()),
                            CoverQuality::Medium => meta.raw_medium_url.or_else(|| meta.raw_url.clone()),
                            CoverQuality::High => meta.raw_url.clone(),
                        };
                        if let Some(url) = chosen.filter(|u| !is_youtube_cover(u)) {
                            let stored = if self.pace_server().await {
                                self.download_and_store(&url, path, quality, low_sidecar, med_sidecar).await
                            } else {
                                transient = true;
                                Err(anyhow!("the server asked for a pause"))
                            };
                            match stored {
                                Ok(()) => {
                                    let clean_cover = meta.raw_url.filter(|u| !is_youtube_cover(u));
                                    return (true, false, meta.album, clean_cover);
                                }
                                Err(e) => {
                                    transient |= self.note_server_error(&e);
                                    // If the proxy denied or failed on a newly-added CDN host, try direct HTTPS once.
                                    if let Some(raw_u) = raw_chosen.filter(|u| !is_youtube_cover(u)) {
                                        if self.download_and_store(&raw_u, path, quality, low_sidecar, med_sidecar).await.is_ok() {
                                            let clean_cover = meta.raw_url.filter(|u| !is_youtube_cover(u));
                                            return (true, false, meta.album, clean_cover);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        tracing::debug!("server cover failed, going direct: {e}");
                        server_ok = false;
                        transient |= self.note_server_error(&e);
                    }
                }
                if server_ok && !self.server_cooling_down() {
                    if let Some(mb) = &self.server_musicbrainz {
                        server_mb_checked = true;
                        for url in Self::mb_cover_urls(mb, track).await {
                            if !self.pace_server().await {
                                transient = true;
                                break;
                            }
                            let scaled = match quality {
                                CoverQuality::Low => small_cover_url(&url),
                                CoverQuality::Medium => medium_cover_url(&url),
                                CoverQuality::High => high_cover_url(&url),
                            };
                            match self.download_and_store(&server.upstream_url(&scaled), path, quality, low_sidecar, med_sidecar).await {
                                Ok(()) => return (true, false, None, None),
                                Err(e) => {
                                    if self.note_server_error(&e) {
                                        transient = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut tried: Vec<String> = Vec::new();
        // 1. Non-YouTube provider cover (direct fallback)
        if let Some(u) = track.cover_url.as_deref().filter(|u| !is_youtube_cover(u)) {
            if self.try_url(u, path, quality, low_sidecar, med_sidecar, &mut tried, &mut transient).await {
                return (true, false, None, None);
            }
        }
        // 2. Deezer / Spotify / Apple Music / SoundCloud / Audius
        let hits = self.metadata_cover_hits(track);
        futures::pin_mut!(hits);
        while let Some((u, album)) = hits.next().await {
            if !is_youtube_cover(&u) && self.try_url(&u, path, quality, low_sidecar, med_sidecar, &mut tried, &mut transient).await {
                return (true, false, album, Some(high_cover_url(&u)));
            }
        }
        // 3. Cover Art Archive via MusicBrainz
        if !server_mb_checked {
            if let Some(mb) = &self.providers.musicbrainz {
                for u in Self::mb_cover_urls(mb, track).await {
                    if self.try_url(&u, path, quality, low_sidecar, med_sidecar, &mut tried, &mut transient).await {
                        return (true, false, None, None);
                    }
                }
            }
        }
        (false, transient, None, None)
    }

    async fn mb_cover_urls(mb: &crate::providers::musicbrainz::MusicBrainz, track: &Track) -> Vec<String> {
        match mb.cover_urls(&track.artist, &track.title).await {
            Ok(urls) if !urls.is_empty() => return urls,
            Ok(_) => {}
            Err(e) => tracing::debug!("musicbrainz cover lookup failed: {e}"),
        }
        let (na, nt) = (normalize_artist(&track.artist), normalize_title(&track.title));
        if !na.is_empty() && !nt.is_empty() && (!na.eq_ignore_ascii_case(&track.artist) || !nt.eq_ignore_ascii_case(&track.title)) {
            if let Ok(urls) = mb.cover_urls(&na, &nt).await {
                return urls;
            }
        }
        Vec::new()
    }

    fn try_claim_prune(&self) -> bool {
        let now = std::time::Instant::now();
        {
            let guard = self.last_prune.lock().unwrap_or_else(|e| e.into_inner());
            if guard.is_some_and(|t| now.saturating_duration_since(t) < PRUNE_INTERVAL) {
                return false;
            }
        }
        if self.pruning.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return false;
        }
        *self.last_prune.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
        true
    }

    /// Schedules a background prune against `self.max_bytes` if none is running
    /// and the cooldown has elapsed. No-op when the cache is unlimited (`u64::MAX`).
    pub fn spawn_prune(&self) {
        if self.max_bytes == u64::MAX || !self.try_claim_prune() {
            return;
        }
        let dir = self.dir.clone();
        let max = self.max_bytes;
        let pruning = self.pruning.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(e) = prune(&dir, max) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::debug!("cover cache prune failed: {e}");
                }
            }
            pruning.store(false, Ordering::Release);
        });
    }

    fn finish(&self, path: PathBuf) -> PathBuf {
        self.spawn_prune();
        path
    }

    /// Cover URLs and album names from Deezer / Spotify / Apple Music (iTunes) /
    /// SoundCloud / Audius (known ids first, then ISRC / text match).
    fn metadata_cover_hits<'a>(&'a self, track: &'a Track) -> impl futures::Stream<Item = (String, Option<String>)> + 'a {
        let clean_title_raw = track
            .title
            .split_once(" - ")
            .filter(|(prefix, rest)| !rest.trim().is_empty() && artist_similarity(&track.artist, prefix) >= 0.8)
            .map(|(_, rest)| rest.trim())
            .unwrap_or(track.title.trim());
        // Try the next catalog only if the caller still needs a cover or album.
        // A broken image can still fall through to every lower priority source.
        let sources = [ProviderId::Deezer, ProviderId::Spotify, ProviderId::SoundCloud, ProviderId::Audius];
        futures::stream::unfold((sources.into_iter(), false), move |(mut sources, found)| async move {
            for id in sources.by_ref() {
                if let Some(t) = self.metadata_cover_track(track, clean_title_raw, id).await {
                    if let Some(url) = t.cover_url.filter(|u| !is_youtube_cover(u)) {
                        let album = t.album.filter(|a| !a.trim().is_empty());
                        return Some(((url, album), (sources, true)));
                    }
                }
            }
            if found { return None; }
            self.itunes_cover_hit(&track.artist, clean_title_raw).await.map(|hit| (hit, (sources, true)))
        })
    }

    async fn metadata_cover_track(&self, track: &Track, clean_title_raw: &str, id: ProviderId) -> Option<Track> {
        let p = self.providers.get(id)?;
        if track.source == id && track.cover_url.as_deref().is_some_and(|u| !is_youtube_cover(u)) {
            return None;
        }
        let pick_best = |hits: Vec<Track>| -> Option<Track> {
            hits.into_iter()
                .filter(|h| {
                    h.cover_url.as_deref().is_some_and(|u| !is_youtube_cover(u))
                        && artist_similarity(&track.artist, &h.artist) >= 0.75
                })
                .map(|h| {
                    let sim = title_similarity(clean_title_raw, &h.title);
                    (sim, h)
                })
                .filter(|(sim, _)| *sim >= 0.72)
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, h)| h)
        };
        if track.source == id {
            if let Ok(t) = p.track(&track.id).await {
                if t.cover_url.as_deref().is_some_and(|u| !is_youtube_cover(u)) {
                    return Some(t);
                }
            }
        }
        if let Some(known) = track.external_ids.get(&id) {
            if let Ok(t) = p.track(known).await {
                if t.cover_url.as_deref().is_some_and(|u| !is_youtube_cover(u)) {
                    return Some(t);
                }
            }
        }
        if let Some(isrc) = &track.isrc {
            if let Ok(Some(t)) = p.find_by_isrc(isrc).await {
                if t.cover_url.as_deref().is_some_and(|u| !is_youtube_cover(u)) {
                    return Some(t);
                }
            }
        }
        let q = format!("{} {}", track.artist, clean_title_raw);
        if let Ok(hits) = p.search(&q).await {
            if let Some(hit) = pick_best(hits) {
                return Some(hit);
            }
        }
        let (na, nt) = (normalize_artist(&track.artist), normalize_title(clean_title_raw));
        let clean_q = format!("{na} {nt}");
        if !na.is_empty() && !nt.is_empty() && !clean_q.eq_ignore_ascii_case(&q) {
            if let Ok(hits) = p.search(&clean_q).await {
                if let Some(hit) = pick_best(hits) {
                    return Some(hit);
                }
            }
        }
        None
    }

    /// Direct keyless iTunes/Apple Music cover search fallback (runs only if Deezer/Spotify missed).
    async fn itunes_cover_hit(&self, artist: &str, title: &str) -> Option<(String, Option<String>)> {
        #[derive(serde::Deserialize)]
        struct ItResp {
            #[serde(default)]
            results: Vec<ItSong>,
        }
        #[derive(serde::Deserialize)]
        struct ItSong {
            #[serde(rename = "trackName", default)]
            track_name: String,
            #[serde(rename = "artistName", default)]
            artist_name: String,
            #[serde(rename = "collectionName")]
            collection_name: Option<String>,
            #[serde(rename = "artworkUrl100")]
            artwork_url_100: Option<String>,
        }
        let na = normalize_artist(artist);
        let nt = normalize_title(title);
        if na.is_empty() || nt.is_empty() {
            return None;
        }
        let q = format!("{na} {nt}");
        let url = reqwest::Url::parse_with_params(
            "https://itunes.apple.com/search",
            &[("term", q.as_str()), ("media", "music"), ("entity", "song"), ("limit", "6")],
        )
        .ok()?;
        let resp: ItResp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json()
            .await
            .ok()?;
        resp.results
            .into_iter()
            .filter(|s| {
                s.artwork_url_100.as_deref().is_some_and(|u| u.starts_with("https://"))
                    && artist_similarity(artist, &s.artist_name) >= 0.75
            })
            .map(|s| (title_similarity(title, &s.track_name), s))
            .filter(|(sim, _)| *sim >= 0.72)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .and_then(|(_, s)| {
                let u = high_cover_url(&s.artwork_url_100?);
                let album = s.collection_name.map(|a| a.trim().to_string()).filter(|a| !a.is_empty());
                Some((u, album))
            })
    }

    /// Downloads + normalises one URL into `dest`. Returns `true` on success.
    async fn try_url(
        &self,
        url: &str,
        dest: &Path,
        quality: CoverQuality,
        low_sidecar: Option<&Path>,
        med_sidecar: Option<&Path>,
        tried: &mut Vec<String>,
        transient: &mut bool,
    ) -> bool {
        if tried.iter().any(|t| t == url) || !(url.starts_with("https://") || url.starts_with("http://")) {
            return false;
        }
        tried.push(url.to_string());
        match self.download_and_store(url, dest, quality, low_sidecar, med_sidecar).await {
            Ok(()) => true,
            Err(e) => {
                *transient |= self.note_server_error(&e);
                tracing::debug!(%url, "cover download failed: {e}");
                false
            }
        }
    }

    async fn download_and_store(
        &self,
        url: &str,
        dest: &Path,
        quality: CoverQuality,
        low_sidecar: Option<&Path>,
        med_sidecar: Option<&Path>,
    ) -> Result<()> {
        let target_url = match quality {
            CoverQuality::Low => small_cover_url(url),
            CoverQuality::Medium => medium_cover_url(url),
            CoverQuality::High => high_cover_url(url),
        };
        // Try the requested size first, then fall back to original / medium / low
        // CDN variants when a rewritten size (e.g. 1000x1000, t500x500, maxresdefault)
        // 404s on the upstream host.
        let mut candidates = vec![target_url];
        for alt in [
            url.to_string(),
            medium_cover_url(url),
            small_cover_url(url),
        ] {
            if !candidates.contains(&alt) {
                candidates.push(alt);
            }
        }
        if url.contains("maxresdefault.") || url.contains("sddefault.") {
            let hq = url.replace("maxresdefault.", "hqdefault.").replace("sddefault.", "hqdefault.");
            if !candidates.contains(&hq) {
                candidates.push(hq);
            }
        }
        if url.contains("-t500x500.") {
            let lg = url.replace("-t500x500.", "-large.");
            if !candidates.contains(&lg) {
                candidates.push(lg);
            }
        }
        let mut last_err = None;
        let mut img_opt = None;
        for cand in candidates {
            match download_image(&self.http, &cand, self.server.as_ref()).await {
                Ok(img) => {
                    img_opt = Some(img);
                    break;
                }
                Err(e) => {
                    let is_rate_or_server = self.note_server_error(&e);
                    last_err = Some(e);
                    if is_rate_or_server && self.server_cooling_down() {
                        break;
                    }
                }
            }
        }
        let img = match img_opt {
            Some(img) => img,
            None => return Err(last_err.unwrap_or_else(|| anyhow!("image unavailable"))),
        };
        let dest = dest.to_path_buf();
        let low_sidecar = low_sidecar.filter(|p| !p.is_file()).map(Path::to_path_buf);
        let med_sidecar = med_sidecar.filter(|p| !p.is_file()).map(Path::to_path_buf);
        tokio::task::spawn_blocking(move || -> Result<()> {
            if let Some(low_dest) = low_sidecar {
                if let Ok(low_jpeg) = encode_cover_sized(&img, COVER_LOW_PX, 72) {
                    let _ = paths::write_atomic(&low_dest, &low_jpeg);
                }
            }
            if let Some(med_dest) = med_sidecar {
                if let Ok(med_jpeg) = encode_cover_sized(&img, COVER_MED_PX, 82) {
                    let _ = paths::write_atomic(&med_dest, &med_jpeg);
                }
            }
            let jpeg = match quality {
                CoverQuality::Low => encode_cover_sized(&img, COVER_LOW_PX, 72)?,
                CoverQuality::Medium => encode_cover_sized(&img, COVER_MED_PX, 82)?,
                CoverQuality::High => encode_cover_sized(&img, COVER_PX, 90)?,
            };
            paths::write_atomic(&dest, &jpeg)
        })
        .await??;
        Ok(())
    }
}

/// Decodes any supported image and returns a JPEG with the longest edge <= [`COVER_PX`].
pub fn normalize_image(bytes: &[u8]) -> Result<Vec<u8>> {
    // The JPEG decoder fills a cut-off file with grey instead of failing;
    // such a cover would be cached half grey for good.
    if is_truncated_jpeg(bytes) {
        return Err(anyhow!("truncated JPEG"));
    }
    encode_cover(decode_image(bytes)?)
}

fn encode_cover(img: image::DynamicImage) -> Result<Vec<u8>> {
    encode_cover_sized(&img, COVER_PX, 90)
}

fn encode_cover_sized(img: &image::DynamicImage, max_px: u32, jpeg_quality: u8) -> Result<Vec<u8>> {
    use image::codecs::jpeg::JpegEncoder;
    let resized;
    let target = if img.width().max(img.height()) > max_px {
        resized = img.thumbnail(max_px, max_px);
        &resized
    } else {
        img
    };
    let rgb = target.to_rgb8();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, jpeg_quality).encode_image(&rgb)?;
    Ok(out)
}

/// The default image decoder tolerates broken JPEG entropy and paints grey.
/// libjpeg warnings are errors here: tolerant decoders silently fill missing rows.
pub(crate) fn decode_image(bytes: &[u8]) -> Result<image::DynamicImage> {
    if bytes.starts_with(&[0xff, 0xd8]) {
        if is_truncated_jpeg(bytes) { return Err(anyhow!("truncated JPEG")); }
        return decode_jpeg(bytes);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode()?)
}

std::thread_local! { static JPEG_WARNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

extern "C-unwind" fn jpeg_fatal(_: &mut mozjpeg_sys::jpeg_common_struct) {
    // Matches mozjpeg's unwinding error manager; caught at the decode boundary.
    std::panic::resume_unwind(Box::new("invalid JPEG"));
}

extern "C-unwind" fn jpeg_message(_: &mut mozjpeg_sys::jpeg_common_struct, level: std::ffi::c_int) {
    if level < 0 { JPEG_WARNING.with(|warning| warning.set(true)); }
}

fn decode_jpeg(bytes: &[u8]) -> Result<image::DynamicImage> {
    JPEG_WARNING.with(|warning| warning.set(false));
    std::panic::catch_unwind(|| -> Result<image::DynamicImage> {
        // SAFETY: jpeg_error_mgr contains nullable function pointers, pointers
        // and integers. Zero initialization is valid; jpeg_std_error then
        // installs its defaults before the owned manager reaches the decoder.
        let mut errors = unsafe {
            let mut errors = std::mem::zeroed();
            mozjpeg_sys::jpeg_std_error(&mut errors);
            errors
        };
        errors.error_exit = Some(jpeg_fatal);
        errors.emit_message = Some(jpeg_message);
        let decoder = mozjpeg::Decompress::with_err(errors).from_mem(bytes)?;
        let (width, height) = (decoder.width(), decoder.height());
        if width > 4096 || height > 4096 || width.checked_mul(height).and_then(|n| n.checked_mul(3)).is_none_or(|n| n > 48 * 1024 * 1024) {
            return Err(anyhow!("image too large"));
        }
        let mut decoder = decoder.rgb()?;
        let pixels = decoder.read_scanlines::<u8>()?;
        decoder.finish()?;
        if JPEG_WARNING.with(|warning| warning.get()) { return Err(anyhow!("incomplete JPEG scan")); }
        let rgb = image::RgbImage::from_raw(width as u32, height as u32, pixels).ok_or_else(|| anyhow!("invalid JPEG pixels"))?;
        Ok(image::DynamicImage::ImageRgb8(rgb))
    }).map_err(|_| anyhow!("invalid JPEG"))?
}

/// Fetch completely and validate before publishing; retry cut-off transfers.
pub(crate) async fn download_image(http: &reqwest::Client, url: &str, server: Option<&crate::server_client::ServerClient>) -> Result<image::DynamicImage> {
    let mut last = None;
    for attempt in 0..2 {
        if attempt > 0 { tokio::time::sleep(Duration::from_millis(300)).await; }
        let result: Result<image::DynamicImage> = async {
            let request = server.map(|s| s.authorize_url(http.get(url), url)).unwrap_or_else(|| http.get(url));
            let response = request.timeout(Duration::from_secs(15)).send().await?.error_for_status()?;
            if response.status() != reqwest::StatusCode::OK { return Err(anyhow!("incomplete image response")); }
            if is_deezer_blank_placeholder(response.url().as_str()) { return Err(anyhow!(BLANK_PLACEHOLDER)); }
            let expected = response.content_length();
            if expected.is_some_and(|n| n > MAX_DOWNLOAD as u64) { return Err(anyhow!("image too large")); }
            let mut bytes = Vec::new();
            let mut stream = response.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk?;
                if bytes.len() + chunk.len() > MAX_DOWNLOAD { return Err(anyhow!("image too large")); }
                bytes.extend_from_slice(&chunk);
            }
            if expected.is_some_and(|n| n != bytes.len() as u64) { return Err(anyhow!("image download cut off")); }
            let _permit = image_decode_semaphore().acquire().await?;
            tokio::task::spawn_blocking(move || decode_image(&bytes)).await?
        }.await;
        match result {
            Ok(image) => return Ok(image),
            Err(error) if error.to_string() == BLANK_PLACEHOLDER => return Err(error),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or_else(|| anyhow!("image unavailable")))
}

const BLANK_PLACEHOLDER: &str = "blank placeholder image";

/// Deezer keeps a picture hash for artists without a photo, but its CDN
/// redirects that hash to the empty-file hash, which serves a grey person icon.
pub(crate) fn is_deezer_blank_placeholder(final_url: &str) -> bool {
    const EMPTY: &str = "d41d8cd98f00b204e9800998ecf8427e";
    let Ok(u) = reqwest::Url::parse(final_url) else { return false };
    u.host_str().is_some_and(|h| h == "dzcdn.net" || h.ends_with(".dzcdn.net"))
        && ["/images/artist/", "/images/cover/"].iter().any(|p| {
            u.path().strip_prefix(p).is_some_and(|rest| {
                let hash = rest.split('/').next().unwrap_or("");
                hash.is_empty() || hash.eq_ignore_ascii_case(EMPTY)
            })
        })
}

/// A JPEG without its end-of-image marker (FF D9) near the end.
fn is_truncated_jpeg(bytes: &[u8]) -> bool {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return false;
    }
    // Some encoders leave a few bytes of padding after the marker.
    let tail = &bytes[bytes.len().saturating_sub(64)..];
    !tail.windows(2).any(|w| w == [0xFF, 0xD9])
}

fn cached_truncated(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return true };
    let mut head = [0u8; 2];
    if f.read_exact(&mut head).is_err() || head != [0xFF, 0xD8] {
        return true;
    }
    let mut tail = Vec::new();
    if f.seek(SeekFrom::End(-64)).is_err() || f.read_to_end(&mut tail).is_err() {
        return true;
    }
    !tail.windows(2).any(|w| w == [0xFF, 0xD9])
}

fn touch(path: &Path) {
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Deletes least-recently-used files until the directory is below 90 % of `max_bytes`.
/// Returns the number of removed files.
pub fn prune(dir: &Path, max_bytes: u64) -> std::io::Result<usize> {
    if max_bytes == u64::MAX {
        return Ok(0);
    }
    let mut files: Vec<(PathBuf, u64, SystemTime)> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            md.is_file().then(|| (e.path(), md.len(), md.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max_bytes {
        return Ok(0);
    }
    files.sort_by_key(|f| f.2); // oldest first
    let target = max_bytes / 10 * 9;
    let mut removed = 0;
    for (path, size, _) in files {
        if total <= target {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_placeholder_and_youtube_cover_urls() {
        assert!(is_deezer_blank_placeholder("https://cdn-images.dzcdn.net/images/artist/d41d8cd98f00b204e9800998ecf8427e/250x250-000000-80-0-0.jpg"));
        assert!(is_deezer_blank_placeholder("https://e-cdns-images.dzcdn.net/images/artist//500x500-000000-80-0-0.jpg"));
        assert!(!is_deezer_blank_placeholder("https://cdn-images.dzcdn.net/images/artist/92983f13e1302db5d683f9bf7b519609/250x250-000000-80-0-0.jpg"));
        assert!(!is_deezer_blank_placeholder("https://example.com/images/artist/d41d8cd98f00b204e9800998ecf8427e/1.jpg"));

        assert!(is_youtube_cover("https://i.ytimg.com/vi/abc/hqdefault.jpg"));
        assert!(is_youtube_cover("https://i1.ytimg.com/vi/abc/maxresdefault.jpg"));
        assert!(is_youtube_cover("https://img.youtube.com/vi/abc/0.jpg"));
        assert!(is_youtube_cover("https://yt3.ggpht.com/abc=s900"));
        assert!(is_youtube_cover("https://glyph.my/v1/upstream?url=https%3A%2F%2Fi.ytimg.com%2Fvi%2Fabc%2Fhqdefault.jpg"));
        assert!(!is_youtube_cover("https://e-cdns-images.dzcdn.net/images/cover/x/500x500.jpg"));
        assert!(!is_youtube_cover("https://i.scdn.co/image/ab67616d0000b273"));
        assert!(!is_youtube_cover("https://coverartarchive.org/release/123/front-500"));
        assert!(!is_youtube_cover("https://evil-ytimg.com/vi/abc/hqdefault.jpg"));
        assert!(!is_youtube_cover("https://glyph.my/v1/upstream?url=https%3A%2F%2Fe-cdns-images.dzcdn.net%2Fx.jpg"));
    }

    #[test]
    fn image_normalization_rejects_truncated_and_accepts_progressive() {
        let img = image::RgbImage::from_fn(256, 256, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, ((x * y) % 255) as u8]));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&img).unwrap();
        assert!(!is_truncated_jpeg(&jpeg));
        assert!(normalize_image(&jpeg).is_ok());
        let cut = &jpeg[..jpeg.len() * 6 / 10];
        assert!(is_truncated_jpeg(cut));
        assert!(normalize_image(cut).is_err());
        assert!(!is_truncated_jpeg(&[0x89, b'P', b'N', b'G']));

        for length in [jpeg.len() * 2 / 3, jpeg.len() * 9 / 10, jpeg.len() - 24] {
            let mut broken = jpeg[..length].to_vec();
            broken.extend_from_slice(&[0xff, 0xd9]);
            assert!(!is_truncated_jpeg(&broken));
            assert!(normalize_image(&broken).is_err(), "accepted a {length}-byte partial scan");
        }
        assert!(normalize_image(&[0xff, 0xd8, 0xff, 0xd9]).is_err());
        assert!(normalize_image(b"not an image").is_err());

        let grey_img = image::RgbImage::from_fn(64, 64, |_, y| if y > 32 { image::Rgb([128, 128, 128]) } else { image::Rgb([20, 180, 50]) });
        let mut encoder = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
        encoder.set_size(64, 64);
        encoder.set_progressive_mode();
        let mut encoder = encoder.start_compress(Vec::new()).unwrap();
        encoder.write_scanlines(grey_img.as_raw()).unwrap();
        let progressive = encoder.finish().unwrap();
        assert!(progressive.windows(2).any(|b| b == [0xff, 0xc2]));
        assert!(normalize_image(&progressive).is_ok());

        let big = image::RgbImage::from_fn(1200, 800, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 90]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(big).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let out = normalize_image(&png).unwrap();
        let back = image::load_from_memory(&out).unwrap();
        assert_eq!((back.width(), back.height()), (COVER_PX, 667));
    }

    #[tokio::test]
    async fn retries_incomplete_image_before_accepting_the_complete_one() {
        use std::io::{Read, Write};
        let image = image::RgbImage::from_pixel(16, 16, image::Rgb([220, 30, 20]));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&image).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            for complete in [false, true] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                let body = if complete { &jpeg[..] } else { &jpeg[..jpeg.len() / 2] };
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(body).unwrap();
            }
        });
        let result = download_image(&reqwest::Client::new(), &format!("http://{addr}"), None).await.unwrap();
        thread.join().unwrap();
        assert_eq!((result.width(), result.height()), (16, 16));
    }

    #[tokio::test]
    async fn downloads_image_concurrently_beyond_decode_slots() {
        use std::io::{Read, Write};
        const N: usize = MAX_CONCURRENT_IMAGE_DECODES + 2;
        let image = image::RgbImage::from_pixel(16, 16, image::Rgb([30, 140, 220]));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&image).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut streams = Vec::with_capacity(N);
            for _ in 0..N {
                let (mut stream, _) = listener.accept().unwrap();
                let mut req = [0; 4096];
                let _ = stream.read(&mut req);
                streams.push(stream);
            }
            for mut stream in streams {
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    jpeg.len()
                )
                .unwrap();
                stream.write_all(&jpeg).unwrap();
            }
        });
        let client = reqwest::Client::builder().timeout(Duration::from_secs(3)).build().unwrap();
        let url = format!("http://{addr}");
        let handles: Vec<_> = (0..N)
            .map(|_| {
                let c = client.clone();
                let u = url.clone();
                tokio::spawn(async move { download_image(&c, &u, None).await })
            })
            .collect();
        for h in handles {
            let img = h.await.unwrap().unwrap();
            assert_eq!((img.width(), img.height()), (16, 16));
        }
        server.join().unwrap();
    }

    #[test]
    fn prune_removes_oldest_and_coalesces_claims() {
        let dir = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        for (i, age_s) in [(0, 300u64), (1, 200), (2, 100), (3, 10)] {
            let p = dir.path().join(format!("{i}.jpg"));
            std::fs::write(&p, vec![0u8; 100]).unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
            f.set_modified(now - Duration::from_secs(age_s)).unwrap();
        }
        assert_eq!(prune(dir.path(), 250).unwrap(), 2);
        assert!(!dir.path().join("0.jpg").exists() && !dir.path().join("1.jpg").exists());
        assert!(dir.path().join("2.jpg").exists() && dir.path().join("3.jpg").exists());
        assert_eq!(prune(dir.path(), 10_000).unwrap(), 0);

        let cache = CoverCache::new(dir.path().to_path_buf(), reqwest::Client::new(), Arc::new(Providers::default()));
        assert!(cache.try_claim_prune());
        assert!(!cache.try_claim_prune(), "second concurrent/immediate prune must coalesce");
        cache.pruning.store(false, Ordering::Release);
        assert!(!cache.try_claim_prune(), "cooldown must skip immediate repeat prune");
    }

    #[tokio::test]
    async fn prefers_metadata_cover_over_youtube_and_upgrades_non_square_cache() {
        use async_trait::async_trait;
        use crate::provider::MusicProvider;
        use glyph_protocol::{Capabilities, PlaybackSource};
        use std::io::{Read, Write};

        struct MockCatalog {
            provider: ProviderId,
            cover: String,
        }
        #[async_trait]
        impl MusicProvider for MockCatalog {
            fn id(&self) -> ProviderId { self.provider }
            fn capabilities(&self) -> Capabilities { Capabilities::MetadataOnly }
            async fn search(&self, _q: &str) -> Result<Vec<Track>> {
                assert_eq!(self.provider, ProviderId::Deezer, "a usable cover must stop the catalog search");
                Ok(vec![Track {
                    id: "dz1".into(),
                    source: ProviderId::Deezer,
                    title: "Get Lucky".into(),
                    artist: "Daft Punk".into(),
                    album: Some("RAM".into()),
                    duration_ms: Some(248_000),
                    cover_url: Some(self.cover.clone()),
                    isrc: None,
                    permalink: None,
                    external_ids: Default::default(),
                    explicit: false, explicit_rating: None,
                    popularity: None,
                }])
            }
            async fn track(&self, _id: &str) -> Result<Track> { Err(anyhow!("unused")) }
            async fn playback_source(&self, _t: &Track) -> Result<PlaybackSource> { Err(anyhow!("unused")) }
        }

        let square = image::RgbImage::from_pixel(32, 32, image::Rgb([40, 180, 90]));
        let mut square_jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut square_jpeg).encode_image(&square).unwrap();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut req = [0; 4096];
                let _ = stream.read(&mut req);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    square_jpeg.len()
                ).unwrap();
                stream.write_all(&square_jpeg).unwrap();
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let mut providers = Providers::default();
        for provider in [ProviderId::Deezer, ProviderId::Spotify] {
            providers.insert(Arc::new(MockCatalog { provider, cover: format!("http://{addr}/cover.jpg") }));
        }
        let cache = CoverCache::new(dir.path().to_path_buf(), reqwest::Client::new(), Arc::new(providers));

        let yt_track = Track {
            id: "yt1".into(),
            source: ProviderId::YouTube,
            title: "Get Lucky (Official Video)".into(),
            artist: "Daft Punk - Topic".into(),
            album: None,
            duration_ms: Some(248_000),
            cover_url: Some("https://i.ytimg.com/vi/yt1/hqdefault.jpg".into()),
            isrc: None,
            permalink: None,
            external_ids: Default::default(),
            explicit: false, explicit_rating: None,
            popularity: None,
        };

        // 1. Fresh lookup skips YouTube and caches Deezer's 32x32 square cover.
        let path = cache.get(&yt_track).await.unwrap().unwrap();
        assert_eq!(image::image_dimensions(&path).unwrap(), (32, 32));

        // 2. Previously cached 4:3 (64x48) thumbnail on disk is upgraded to 32x32 square.
        let rect = image::RgbImage::from_pixel(64, 48, image::Rgb([10, 10, 10]));
        let mut rect_jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut rect_jpeg).encode_image(&rect).unwrap();
        std::fs::write(&path, &rect_jpeg).unwrap();
        assert_eq!(image::image_dimensions(&path).unwrap(), (64, 48));

        let upgraded = cache.get(&yt_track).await.unwrap().unwrap();
        assert_eq!(image::image_dimensions(&upgraded).unwrap(), (32, 32));
        server.join().unwrap();
    }

    #[test]
    fn cover_rate_limit_and_cached_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let cache = CoverCache::new(dir.path().to_path_buf(), reqwest::Client::new(), Arc::new(Providers::default()));
        assert!(cache.busy_for().is_none());
        let initial_gap = cache.server_meta_gap_ms.load(Ordering::Relaxed);
        assert!(initial_gap >= SERVER_META_REQ_GAP_BASE_MS);
        let soft_429 = anyhow::Error::new(crate::server_client::ServerError {
            status: 429,
            code: "rate_limited".into(),
            error_code: glyph_errors::codes::GX_SRV_005.into(),
            message: "slow down".into(),
            retry_after_s: Some(25),
        });
        assert!(cache.note_server_error(&soft_429));
        assert!(cache.server_cooling_down());
        assert!(cache.server_meta_gap_ms.load(Ordering::Relaxed) > initial_gap);

        let hard_block = anyhow::Error::new(crate::server_client::ServerError {
            status: 429,
            code: "temporarily_blocked".into(),
            error_code: glyph_errors::codes::GX_SRV_006.into(),
            message: "abuse".into(),
            retry_after_s: Some(900),
        });
        assert!(cache.note_server_error(&hard_block));
        let until = cache.server_cooldown_until.lock().unwrap().unwrap();
        assert!(until.saturating_duration_since(std::time::Instant::now()) >= std::time::Duration::from_secs(850));
        assert!(cache.busy_for().unwrap() >= std::time::Duration::from_secs(850));
        let busy = anyhow::Error::new(crate::server_client::ServerError {
            status: 503, retry_after_s: Some(1800), ..soft_429.downcast_ref::<crate::server_client::ServerError>().unwrap().clone()
        });
        assert!(cache.note_server_error(&busy));
        assert!(cache.busy_for().unwrap() >= Duration::from_secs(1799));

        let cache = CoverCache::new(dir.path().to_path_buf(), reqwest::Client::new(), Arc::new(Providers::default()));
        let song = Track {
            id: "d1".into(),
            source: ProviderId::Deezer,
            title: "Song".into(),
            artist: "Artist".into(),
            album: None,
            duration_ms: None,
            cover_url: None,
            isrc: None,
            permalink: None,
            external_ids: Default::default(),
            explicit: false, explicit_rating: None,
            popularity: None,
        };
        assert!(cache.cached(&song).is_none());
        let path = cache.path_for(&paths::hash_hex(&track_key(&song)));
        let save = |w: u32, h: u32| {
            let img = image::RgbImage::from_pixel(w, h, image::Rgb([10, 20, 30]));
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&img).unwrap();
            std::fs::write(&path, jpeg).unwrap();
        };
        save(32, 32);
        assert_eq!(cache.cached(&song), Some(path.clone()));
        save(64, 36);
        assert!(cache.cached(&song).is_none());
        assert_eq!(cache.cached_any(&song), Some(path.clone()));
        if crate::connectivity::platform_online() != Some(false) && crate::outage::current().is_none() {
            assert!(cache.cached_now(&song).is_none());
        }
        assert!(cache.try_claim_upgrade(&paths::hash_hex(&track_key(&song))));
        assert_eq!(cache.cached_now(&song), Some(path));
    }
}

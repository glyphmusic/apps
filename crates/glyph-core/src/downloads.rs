//! Offline downloads.
//!
//! Only songs whose source allows downloading are saved: Jamendo tracks with
//! `audiodownload_allowed`, Audius tracks the artist marked downloadable, and
//! Creative-Commons / public-domain items on the Internet Archive, and YouTube
//! audio through the configured local extractor or server/companion streaming path (see
//! [`crate::ytdlp`]). Everything else (Spotify, Deezer previews, SoundCloud
//! embeds) is never downloaded.
//!
//! Files go to `storage::downloads_dir()`, with an `index.json` next to them
//! mapping songs (normalised title + artist) to their file.
//!
//! A download runs as a [`Job`] (task-local): the code that fetches bytes
//! reports into its [`Progress`], and providers read its quality, without
//! threading both through the provider trait.

use crate::config::AudioQuality;
use crate::dedupe::track_key;
use crate::paths;
use anyhow::{bail, Result};
use futures::StreamExt;
use glyph_protocol::{ProviderId, Track};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Shared admission for all download batches. Existing transfers finish when
/// the limit falls; only admission of new transfers is delayed.
#[derive(Default)]
pub struct DownloadQueue {
    active: std::sync::atomic::AtomicUsize,
    maximum: std::sync::atomic::AtomicUsize,
    adaptive: std::sync::atomic::AtomicBool,
    changed: tokio::sync::Notify,
}

pub fn parallelism(maximum: usize, adaptive: bool, class: glyph_protocol::network::Class) -> usize {
    let maximum = maximum.clamp(1, 10);
    if !adaptive { return maximum; }
    maximum.min(match class {
        glyph_protocol::network::Class::Slow => 1,
        glyph_protocol::network::Class::Standard => 3,
        glyph_protocol::network::Class::Fast => 10,
    })
}

impl DownloadQueue {
    pub fn configure(&self, maximum: usize, adaptive: bool) {
        self.maximum.store(maximum.clamp(1, 10), Ordering::SeqCst);
        self.adaptive.store(adaptive, Ordering::SeqCst);
        self.changed.notify_waiters();
    }

    pub async fn acquire(self: &Arc<Self>) -> DownloadPermit {
        loop {
            let changed = self.changed.notified();
            let limit = parallelism(self.maximum.load(Ordering::SeqCst), self.adaptive.load(Ordering::SeqCst), glyph_protocol::network::class());
            if self.active.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < limit).then_some(n + 1)).is_ok() {
                return DownloadPermit(self.clone());
            }
            // Network estimates can change without a download completing.
            tokio::select! { _ = changed => {}, _ = tokio::time::sleep(Duration::from_millis(250)) => {} }
        }
    }
}

pub struct DownloadPermit(Arc<DownloadQueue>);
impl Drop for DownloadPermit {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
        self.0.changed.notify_waiters();
    }
}

/// Bytes fetched so far of one download.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
}

impl Progress {
    pub fn set_total(&self, bytes: u64) {
        self.total.store(bytes, Ordering::Relaxed);
    }

    pub fn add(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Starts over (another file is fetched instead).
    pub fn reset(&self) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
    }

    /// Marks the download complete (a cached file needs no fetching).
    pub fn finish(&self) {
        let total = self.total.load(Ordering::Relaxed).max(1);
        self.total.store(total, Ordering::Relaxed);
        self.done.store(total, Ordering::Relaxed);
    }

    /// 0..=1, `None` while the size is unknown.
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        (total > 0).then(|| (self.done.load(Ordering::Relaxed) as f64 / total as f64).min(1.0) as f32)
    }
}

/// The download running in this task.
#[derive(Debug, Clone)]
pub struct Job {
    pub progress: Arc<Progress>,
    pub quality: AudioQuality,
}

tokio::task_local! {
    static JOB: Job;
}

/// The current download job, if this task runs one.
pub fn job() -> Option<Job> {
    JOB.try_with(|j| j.clone()).ok()
}

/// Quality wanted by the current download (`Standard` outside a download).
pub fn job_quality() -> AudioQuality {
    job().map(|j| j.quality.effective()).unwrap_or(AudioQuality::Standard)
}

/// Reports fetched bytes to the current job, if any.
pub fn report(f: impl FnOnce(&Progress)) {
    if let Some(j) = job() {
        f(&j.progress);
    }
}

/// Runs `fut` as download `job`.
pub async fn run_job<F: Future>(job: Job, fut: F) -> F::Output {
    JOB.scope(job, fut).await
}

struct PublicMediaResolver;

impl reqwest::dns::Resolve for PublicMediaResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<_> = tokio::net::lookup_host((host.as_str(), 443))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
                .collect();
            if addrs.is_empty() || addrs.iter().any(|a| !glyph_protocol::network::public_ip(a.ip())) {
                return Err(Box::new(std::io::Error::other("invalid media destination")) as Box<dyn std::error::Error + Send + Sync>);
            }
            let iter: reqwest::dns::Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

async fn media_client(http: &reqwest::Client, url: &str) -> Result<reqwest::Client> {
    let parsed = reqwest::Url::parse(url)?;
    if parsed.domain().is_some_and(glyph_protocol::network::media_host) {
        anyhow::ensure!(parsed.scheme() == "https", "invalid media destination");
        static MEDIA_HOST: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        if let Some(c) = MEDIA_HOST.get() {
            return Ok(c.clone());
        }
        let built = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .no_proxy()
            .dns_resolver(Arc::new(PublicMediaResolver))
            .build()?;
        return Ok(MEDIA_HOST.get_or_init(|| built).clone());
    }
    if parsed.path().contains("/v1/download/") || parsed.path().contains("/v1/audio/") {
        static NO_REDIRECT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        if let Some(c) = NO_REDIRECT.get() {
            return Ok(c.clone());
        }
        let built = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        return Ok(NO_REDIRECT.get_or_init(|| built).clone());
    }
    Ok(http.clone())
}

/// Jamendo download URLs name their format in the path
/// (`.../download/track/<id>/mp32/`); other qualities are the same URL with
/// another format.
pub fn jamendo_format_url(url: &str, q: AudioQuality) -> Option<String> {
    let fmt = match q.effective() {
        AudioQuality::Low => "mp31",
        AudioQuality::Auto | AudioQuality::Standard => return None,
        AudioQuality::High => "flac",
    };
    url.contains("/download/track/").then(|| url.replacen("/mp32/", &format!("/{fmt}/"), 1)).filter(|u| u != url)
}

/// `true` for failures worth another try: timeouts, dropped connections and
/// gateway errors (a server that had to prepare the file for too long).
fn transient(e: &anyhow::Error) -> bool {
    if e.downcast_ref::<tokio::time::error::Elapsed>().is_some() { return true; }
    e.chain().any(|c| {
        if let Some(r) = c.downcast_ref::<reqwest::Error>() {
            return r.is_timeout() || r.is_connect() || r.is_body() || r.is_request() || r.status().is_some_and(|s| s.is_server_error() || s.as_u16() == 429);
        }
        let m = c.to_string().to_lowercase();
        m.contains("timed out") || m.contains("connection") || m.contains("reset")
    })
}

/// [`Downloads::fetch`] with up to three tries. A server download that first
/// converts to a smaller quality can hit the gateway's time limit on long
/// songs; the second try then takes the original stream, which starts at once.
pub async fn fetch_with_retry(
    dl: &Downloads,
    http: &reqwest::Client,
    t: &Track,
    provider: ProviderId,
    url: &str,
    server: Option<&crate::server_client::ServerClient>,
) -> Result<PathBuf> {
    let mut url = url.to_string();
    let mut last = None;
    for attempt in 0..3u32 {
        if attempt > 0 {
            report(|p| p.reset());
            tokio::time::sleep(Duration::from_millis(1500 * u64::from(attempt))).await;
        }
        match dl.fetch(http, t, provider, &url, server).await {
            Ok(p) => return Ok(p),
            Err(e) if transient(&e) => {
                tracing::info!(attempt, "download failed, trying again: {e:#}");
                // Converted server streams: fall back to the original quality.
                if attempt == 1 {
                    if let Ok(mut parsed) = reqwest::Url::parse(&url) {
                        if parsed.path().starts_with("/v1/download/") && parsed.query_pairs().any(|(k, v)| k == "quality" && v != "high") {
                            let mut pairs: Vec<(String, String)> = parsed.query_pairs().filter(|(k, _)| k != "quality").map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
                            pairs.push(("quality".into(), "high".into()));
                            parsed.query_pairs_mut().clear().extend_pairs(pairs);
                            url = parsed.into();
                        }
                    }
                }
                last = Some(e);
            }
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("download failed")))
}

/// Larger files are refused (an album rip in one file, a broken server).
const MAX_BYTES: u64 = 500 * 1024 * 1024;
const INDEX: &str = "index.json";

/// Owns a reservation until publication, including when an async job is cancelled.
struct PendingFile {
    file: Option<std::io::BufWriter<std::fs::File>>,
    path: PathBuf,
}

impl PendingFile {
    fn new(file: std::fs::File, path: PathBuf) -> Self {
        Self { file: Some(std::io::BufWriter::with_capacity(64 * 1024, file)), path }
    }

    fn commit(mut self, destination: &Path) -> Result<()> {
        self.file.as_mut().unwrap().flush()?;
        drop(self.file.take());
        std::fs::rename(&self.path, destination)?;
        Ok(())
    }
}

impl Drop for PendingFile {
    fn drop(&mut self) {
        // Windows requires closing the file before removing it.
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Revision {
    pub etag: Option<String>,
    pub modified: Option<String>,
    pub sha256: Option<String>,
    pub checked_at: u64,
    pub hashed_at: u64,
    pub quality: AudioQuality,
}

// A custom folder can contain unrelated music and even an unrelated index.
// Only delete files still matching Glyph's index, never the folder itself.
pub fn clear_indexed_downloads(dir: PathBuf) -> Result<()> {
    let index = dir.join(INDEX);
    if !dir.is_absolute() || dir.is_symlink() || index.is_symlink() {
        return Ok(());
    }
    let Some(entries) = paths::read_json::<std::collections::HashMap<String, Entry>>(&index) else {
        return Ok(());
    };
    for entry in entries.values() {
        if entry.file.contains(['/', '\\', ':']) || entry.file.is_empty() {
            continue;
        }
        let file = dir.join(&entry.file);
        match file.symlink_metadata() {
            Ok(m) if m.is_file() && m.len() == entry.bytes => {
                if let Some(expected) = &entry.revision.sha256 {
                    if digest_file(&file)? != *expected {
                        continue;
                    }
                }
                std::fs::remove_file(file)?;
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    std::fs::remove_file(index)?;
    Ok(())
}

fn digest_file(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut hash = Sha256::new();
    let mut file = std::fs::File::open(path)?;
    let mut block = [0u8; 64 * 1024];
    loop { let n = file.read(&mut block)?; if n == 0 { break; } hash.update(&block[..n]); }
    Ok(format!("{:x}", hash.finalize()))
}

/// Covers of downloaded songs, kept apart from the cover cache (which drops
/// old pictures when it is full), so a saved song keeps its cover offline.
pub fn kept_covers_dir() -> PathBuf {
    paths::data_dir().join("download-covers")
}

/// Where the kept cover of a downloaded song lives (may not exist yet).
pub fn kept_cover_path(t: &Track) -> PathBuf {
    kept_covers_dir().join(format!("{}.jpg", paths::hash_hex(&track_key(t))))
}

/// Copies a cover into [`kept_covers_dir`] for `t`.
pub fn keep_cover(t: &Track, src: &Path) -> Result<()> {
    std::fs::create_dir_all(kept_covers_dir())?;
    let dest = kept_cover_path(t);
    let part = dest.with_extension("part");
    std::fs::copy(src, &part)?;
    std::fs::rename(&part, &dest)?;
    Ok(())
}

/// Drops the kept cover of `t` (its download was removed).
pub fn forget_cover(t: &Track) {
    let _ = std::fs::remove_file(kept_cover_path(t));
}

/// One downloaded song.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub track: Track,
    /// File name inside the downloads folder.
    pub file: String,
    pub provider: ProviderId,
    pub bytes: u64,
    /// Unix seconds.
    pub ts: u64,
    #[serde(default)]
    pub revision: Revision,
}

/// The downloads folder and its index.
pub struct Downloads {
    pub(crate) relocation: tokio::sync::RwLock<()>,
    /// Changes when the user picks another folder ([`Downloads::move_to`]).
    dir: std::sync::RwLock<PathBuf>,
    map: Mutex<HashMap<String, Entry>>,
    index_io: Mutex<()>,
    tracks_snapshot: Mutex<Option<Arc<Vec<Track>>>>,
}

impl Downloads {
    /// Called by maintenance, never by playback. Claiming also backs off errors.
    /// YouTube songs are never checked: their lookup alone fetches the whole
    /// audio again (r-dlp / yt-dlp, the server's conversion), and the audio
    /// of a video does not change.
    pub fn claim_refresh(&self, limit: usize) -> Vec<Entry> {
        let mut map = self.map.lock().unwrap();
        let mut due: Vec<_> = map.values_mut()
            .filter(|e| e.provider != ProviderId::YouTube && now().saturating_sub(e.revision.checked_at.max(e.ts)) >= 86400)
            .collect();
        due.sort_by_key(|e| e.revision.checked_at.max(e.ts));
        let entries: Vec<Entry> = due.into_iter().take(limit).map(|e| { e.revision.checked_at = now(); e.clone() }).collect();
        drop(map);
        if !entries.is_empty() { self.save(); }
        entries
    }

    pub async fn refresh(self: &std::sync::Arc<Self>, http: &reqwest::Client, old: Entry, url: &str, server: Option<&crate::server_client::ServerClient>) -> Result<()> {
        let http = &media_client(http, url).await?;
        let mut request = match server {
            Some(s) => s.authorize_url_async(http.head(url), url).await,
            None => http.head(url),
        };
        if let Some(etag) = &old.revision.etag { request = request.header("if-none-match", etag); }
        else if let Some(modified) = &old.revision.modified { request = request.header("if-modified-since", modified); }
        let response = request.timeout(Duration::from_secs(15)).send().await?;
        if response.status() == reqwest::StatusCode::NOT_MODIFIED { return Ok(()); }
        let supported = response.status().is_success();
        if !supported && !matches!(response.status().as_u16(), 405 | 501) { response.error_for_status()?; return Ok(()); }
        let etag = response.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_string);
        let modified = response.headers().get("last-modified").and_then(|v| v.to_str().ok()).map(str::to_string);
        let size = response.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
        let changed = supported && (size.is_some_and(|n| n != old.bytes)
            || old.revision.etag.as_ref().zip(etag.as_ref()).is_some_and(|(a,b)| a != b)
            || old.revision.modified.as_ref().zip(modified.as_ref()).is_some_and(|(a,b)| a != b));
        let matched = supported && (old.revision.etag.as_ref().zip(etag.as_ref()).is_some_and(|(a,b)| a == b)
            || old.revision.modified.as_ref().zip(modified.as_ref()).is_some_and(|(a,b)| a == b));
        let new_validator = old.revision.etag.is_none() && etag.is_some() || old.revision.modified.is_none() && modified.is_some();
        // Without a validator there is nothing cheap to compare: an unchanged
        // size counts as unchanged instead of fetching the whole file again.
        if !changed && (matched || !new_validator) { return Ok(()); }
        drop(response);
        // A disposable download cannot replace the index or the playing file.
        let temp = tempfile::tempdir_in(self.path())?;
        let staged = Downloads::load(temp.path().to_path_buf());
        let path = staged.fetch(http, &old.track, old.provider, url, server).await?;
        let fresh = staged.map.lock().unwrap().get(&track_key(&old.track)).cloned().unwrap();
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let _temp = temp;
            this.install_refresh(&old, fresh, &path)
        }).await??;
        Ok(())
    }

    fn install_refresh(&self, old: &Entry, mut fresh: Entry, source: &Path) -> Result<()> {
        let old_path = self.path().join(&old.file);
        let old_hash = match &old.revision.sha256 { Some(hash) => hash.clone(), None => digest_file(&old_path)? };
        let changed = fresh.revision.sha256.as_ref() != Some(&old_hash);
        let replacement = if changed {
            let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
            let name = format!("{}-{nonce}.{}", paths::hash_hex(&track_key(&old.track)), extension("", &source.to_string_lossy()));
            let path = self.path().join(&name);
            std::fs::copy(source, &path)?;
            fresh.file = name;
            Some(path)
        } else { fresh.file = old.file.clone(); fresh.ts = old.ts; None };
        let _index_io = self.index_io.lock().unwrap();
        let mut map = self.map.lock().unwrap();
        if !map.get(&track_key(&old.track)).is_some_and(|e| e.file == old.file) {
            if let Some(path) = replacement { let _ = std::fs::remove_file(path); }
            return Ok(()); // Removed or manually replaced during the check.
        }
        let mut snapshot = map.clone();
        snapshot.insert(track_key(&old.track), fresh);
        if let Err(e) = paths::write_json(&self.path().join(INDEX), &snapshot) {
            if let Some(path) = replacement { let _ = std::fs::remove_file(path); }
            return Err(e);
        }
        *map = snapshot;
        drop(map);
        // On Windows an active decoder may still hold this file. Keep it if
        // deletion is refused; the new index already points at the new version.
        if changed { let _ = std::fs::remove_file(old_path); }
        Ok(())

    }
    pub fn load(dir: PathBuf) -> Self {
        let d = Self { relocation: Default::default(), dir: std::sync::RwLock::new(dir), map: Mutex::new(HashMap::new()), index_io: Mutex::new(()), tracks_snapshot: Mutex::new(None) };
        d.reload();
        d
    }

    /// Re-reads the index (after the folder was cleared in settings). Entries
    /// whose file is gone are dropped.
    pub fn reload(&self) {
        let dir = self.path();
        let mut map: HashMap<String, Entry> = paths::read_json(&dir.join(INDEX)).unwrap_or_default();
        map.retain(|_, e| dir.join(&e.file).is_file());
        *self.map.lock().unwrap() = map;
        *self.tracks_snapshot.lock().unwrap() = None;
    }

    /// Moves every downloaded file and the index into `new_dir` and saves
    /// there from now on. Files already in `new_dir` are never overwritten
    /// (a moved file gets a free name); songs `new_dir` already has stay as
    /// they are there. On failure the originals and their index stay intact.
    /// Blocking: run off the UI thread while holding `relocation` exclusively.
    pub fn move_to(&self, new_dir: PathBuf) -> Result<MoveReport> {
        let _index_io = self.index_io.lock().unwrap();
        let old_dir = self.path();
        let mut report = MoveReport::default();
        if same_dir(&old_dir, &new_dir) {
            return Ok(report);
        }
        std::fs::create_dir_all(&new_dir)?;
        let mut map = self.map.lock().unwrap();
        let index = new_dir.join(INDEX);
        let mut merged: HashMap<String, Entry> = match std::fs::read(&index) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => return Err(e.into()),
        };
        merged.retain(|_, e| new_dir.join(&e.file).is_file());
        let mut copied = Vec::new();
        for (key, mut e) in map.clone() {
            if merged.contains_key(&key) {
                continue;
            }
            let from = old_dir.join(&e.file);
            let (stem, ext) = match e.file.rsplit_once('.') {
                Some((a, b)) => (a.to_string(), format!(".{b}")),
                None => (e.file.clone(), String::new()),
            };
            let mut name = e.file.clone();
            let mut i = 2;
            while new_dir.join(&name).exists() {
                name = format!("{stem} ({i}){ext}");
                i += 1;
            }
            let to = new_dir.join(&name);
            // Keep the originals until the complete destination index is durable.
            // create_new also protects a file created after the name check.
            let moved = (|| -> std::io::Result<()> {
                let mut dest = std::fs::OpenOptions::new().write(true).create_new(true).open(&to)?;
                copied.push((from.clone(), to.clone()));
                let mut source = std::fs::File::open(&from)?;
                std::io::copy(&mut source, &mut dest)?;
                dest.sync_all()
            })();
            if moved.is_ok() {
                e.file = name;
                merged.insert(key, e);
                report.moved += 1;
            } else {
                for (_, path) in &copied { let _ = std::fs::remove_file(path); }
                return Err(moved.unwrap_err().into());
            }
        }
        if let Err(e) = paths::write_json(&new_dir.join(INDEX), &merged) {
            for (_, path) in &copied { let _ = std::fs::remove_file(path); }
            return Err(e);
        }
        *map = merged;
        drop(map);
        *self.dir.write().unwrap() = new_dir;
        *self.tracks_snapshot.lock().unwrap() = None;
        for (from, _) in copied { let _ = std::fs::remove_file(from); }
        // The old index points at files that are gone now.
        let _ = std::fs::remove_file(old_dir.join(INDEX));
        Ok(report)
    }

    fn save(&self) {
        *self.tracks_snapshot.lock().unwrap() = None;
        let _index_io = self.index_io.lock().unwrap();
        let snapshot = self.map.lock().unwrap().clone();
        let _ = std::fs::create_dir_all(self.path());
        if let Err(e) = paths::write_json(&self.path().join(INDEX), &snapshot) {
            tracing::warn!("could not save download index: {e}");
        }
    }

    pub fn dir(&self) -> PathBuf {
        self.path()
    }

    fn path(&self) -> PathBuf {
        self.dir.read().unwrap().clone()
    }

    pub fn saved_bytes(&self, tracks: &[Track]) -> u64 {
        let map = self.map.lock().unwrap();
        let keys: std::collections::HashSet<_> = tracks.iter().map(track_key).collect();
        keys.iter().filter_map(|k| map.get(k)).map(|e| e.bytes).sum()
    }

    /// Cheap check for the UI (index only, no disk access).
    pub fn contains(&self, t: &Track) -> bool {
        self.map.lock().unwrap().contains_key(&track_key(t))
    }

    /// The local file of `t` (checked on disk) and the source it came from.
    pub fn local(&self, t: &Track) -> Option<(PathBuf, ProviderId)> {
        let e = self.map.lock().unwrap().get(&track_key(t)).cloned()?;
        let p = self.path().join(&e.file);
        p.is_file().then_some((p, e.provider))
    }

    /// Downloaded songs, newest first.
    pub fn tracks(&self) -> Vec<Track> {
        (*self.tracks_snapshot()).clone()
    }

    /// Sorting and cloning are paid once per index change, not per UI frame.
    pub fn tracks_snapshot(&self) -> Arc<Vec<Track>> {
        let mut cached = self.tracks_snapshot.lock().unwrap();
        if let Some(tracks) = cached.as_ref() { return tracks.clone(); }
        let mut v: Vec<Entry> = self.map.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| track_key(&a.track).cmp(&track_key(&b.track))));
        let tracks: Arc<Vec<Track>> = Arc::new(v.into_iter().map(|e| e.track).collect());
        *cached = Some(tracks.clone());
        tracks
    }

    /// Deletes the file of `t`. `true` if there was one.
    pub fn remove(&self, t: &Track) -> bool {
        let gone = self.map.lock().unwrap().remove(&track_key(t));
        match gone {
            Some(e) => {
                let _ = std::fs::remove_file(self.path().join(&e.file));
                self.save();
                true
            }
            None => false,
        }
    }

    /// Copies an already downloaded file (YouTube audio cache) into the
    /// folder and records it for `t`.
    pub fn store_copy(&self, t: &Track, provider: ProviderId, src: &Path) -> Result<PathBuf> {
        self.store_file(t, provider, src, extension("", &src.to_string_lossy()))
    }

    /// Copies `src` into the folder as `<name>.<ext>` and records it for `t`.
    pub fn store_file(&self, t: &Track, provider: ProviderId, src: &Path, ext: &str) -> Result<PathBuf> {
        self.copy_file(t, provider, src, ext, true)
    }

    /// Same as [`Self::store_file`] without immediately rewriting `index.json`;
    /// call [`Self::flush_index`] once after a batch import to avoid O(N²) disk writes.
    pub(crate) fn store_file_unflushed(&self, t: &Track, provider: ProviderId, src: &Path, ext: &str) -> Result<PathBuf> {
        self.copy_file(t, provider, src, ext, false)
    }

    fn copy_file(&self, t: &Track, provider: ProviderId, src: &Path, ext: &str, flush: bool) -> Result<PathBuf> {
        use sha2::{Digest, Sha256};
        use std::io::Read;
        let mut source = std::fs::File::open(src)?;
        let len = source.metadata()?.len();
        if len == 0 || len > MAX_BYTES {
            bail!("unusable source file");
        }
        std::fs::create_dir_all(self.path())?;
        let (name, part, reservation) = self.reserve_name(t, ext)?;
        let mut out = PendingFile::new(reservation, part);
        // Hash during the copy. Never publish a truncated or growing source.
        let mut digest = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        let mut copied = 0u64;
        loop {
            let n = source.read(&mut buf)?;
            if n == 0 { break; }
            copied += n as u64;
            if copied > len { bail!("source grew during copy"); }
            out.file.as_mut().unwrap().write_all(&buf[..n])?;
            digest.update(&buf[..n]);
        }
        if copied != len { bail!("source truncated during copy"); }
        let path = self.path().join(&name);
        out.commit(&path)?;
        let entry = Entry { track: t.clone(), file: name, provider, bytes: len, ts: now(),
            revision: Revision { sha256: Some(format!("{:x}", digest.finalize())), checked_at: now(), hashed_at: now(), quality: job_quality(), ..Default::default() } };
        if flush {
            self.commit_entry(entry, path)
        } else {
            self.map.lock().unwrap().insert(track_key(t), entry);
            Ok(path)
        }
    }

    /// Fills in the album and cover link found after `t` was saved. The key
    /// stays the same, so lookups with the original song still match.
    /// `true` if something changed.
    pub fn update_meta(&self, t: &Track, album: Option<&str>, cover_url: Option<&str>) -> bool {
        let album = album.map(str::trim).filter(|a| !a.is_empty());
        let cover_url = cover_url.map(str::trim).filter(|u| !u.is_empty());
        let changed = {
            let mut map = self.map.lock().unwrap();
            let Some(e) = map.get_mut(&track_key(t)) else { return false };
            let mut changed = false;
            if let Some(a) = album {
                if e.track.album.as_deref().is_none_or(|x| x.trim().is_empty()) {
                    e.track.album = Some(a.to_string());
                    changed = true;
                }
            }
            if let Some(u) = cover_url {
                let weak = e.track.cover_url.as_deref().is_none_or(|x| x.trim().is_empty() || crate::cover::is_youtube_cover(x));
                if weak && !crate::cover::is_youtube_cover(u) {
                    e.track.cover_url = Some(u.to_string());
                    changed = true;
                }
            }
            changed
        };
        if changed {
            self.save();
        }
        changed
    }

    /// Fills a missing or zero `duration_ms` on an already-saved track entry.
    /// `true` if updated.
    pub fn update_duration(&self, t: &Track, duration_ms: u64) -> bool {
        if duration_ms < 1_000 {
            return false;
        }
        let changed = {
            let mut map = self.map.lock().unwrap();
            let Some(e) = map.get_mut(&track_key(t)) else { return false };
            if e.track.duration_ms.is_some_and(|d| d >= 1_000) {
                return false;
            }
            e.track.duration_ms = Some(duration_ms);
            true
        };
        if changed {
            self.save();
        }
        changed
    }

    /// Saved songs that still miss their kept cover or album, oldest first.
    pub fn missing_extras(&self, limit: usize) -> Vec<Track> {
        let mut v: Vec<Entry> = self.map.lock().unwrap().values()
            .filter(|e| e.track.album.as_deref().is_none_or(|a| a.trim().is_empty()) || !kept_cover_path(&e.track).is_file())
            .cloned()
            .collect();
        v.sort_by_key(|e| e.ts);
        v.into_iter().take(limit).map(|e| e.track).collect()
    }

    /// Persists batched index updates (see [`Self::store_file_unflushed`]).
    pub(crate) fn flush_index(&self) {
        self.save();
    }

    /// Fetches `url` into the folder and records it for `t`.
    pub async fn fetch(&self, http: &reqwest::Client, t: &Track, provider: ProviderId, url: &str, server: Option<&crate::server_client::ServerClient>) -> Result<PathBuf> {
        if !url.starts_with("https://") {
            bail!("refusing non-HTTPS download URL");
        }
        std::fs::create_dir_all(self.path())?;
        let http = &media_client(http, url).await?;
        if is_youtube_high_download(url) {
            return self.fetch_ranged(http, t, provider, url, server).await;
        }
        let request = match server {
            Some(s) => s.authorize_url_async(http.get(url), url).await,
            None => http.get(url),
        };
        let resp = request.timeout(Duration::from_secs(15 * 60)).send().await?.error_for_status()?;
        self.save_response(resp, t, provider).await
    }

    /// Bounded byte-range download for `/v1/download/youtube/*?quality=high`.
    ///
    /// Upstream googlevideo throttles single non-ranged GETs to playback pace
    /// (~25-35 KB/s), and Cloudflare strips `Content-Length` on streamed 200
    /// misses. Ranged 206 requests bypass the throttle (2-5 MB/s) and carry
    /// the exact total length in `Content-Range` on the very first response.
    async fn fetch_ranged(
        &self,
        http: &reqwest::Client,
        t: &Track,
        provider: ProviderId,
        url: &str,
        server: Option<&crate::server_client::ServerClient>,
    ) -> Result<PathBuf> {
        use sha2::{Digest, Sha256};
        const RANGE_PART: u64 = 1024 * 1024;
        const RANGE_PARALLEL: usize = 4;

        let started = std::time::Instant::now();
        let transfer = glyph_protocol::network::Transfer::start();
        let first_req = match server {
            Some(s) => s.authorize_url_async(http.get(url), url).await,
            None => http.get(url),
        };
        let resp = first_req
            .header(reqwest::header::RANGE, format!("bytes=0-{}", RANGE_PART - 1))
            .timeout(Duration::from_secs(60))
            .send()
            .await?
            .error_for_status()?;
        if resp.status() == reqwest::StatusCode::OK {
            return self.save_response(resp, t, provider).await;
        }
        if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            bail!("expected a partial download, got HTTP {}", resp.status());
        }
        let content_range = resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| anyhow::anyhow!("missing Content-Range header"))?;
        let (start, end, total) = parse_content_range(content_range)
            .ok_or_else(|| anyhow::anyhow!("invalid Content-Range header"))?;
        if start != 0 || end >= RANGE_PART || total > MAX_BYTES {
            bail!("unexpected range bounds");
        }
        if end + 1 == total {
            // Stream the complete range directly to disk, even without
            // Content-Length. Content-Range supplies the exact byte count.
            drop(transfer);
            return self.save_body(resp, t, provider, Some(total), AudioQuality::High).await;
        }
        let etag = resp.headers().get("etag").and_then(|h| h.to_str().ok()).map(str::to_string);
        let modified = resp.headers().get("last-modified").and_then(|h| h.to_str().ok()).map(str::to_string);
        let mime = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if mime.starts_with("text/") || mime.contains("json") {
            bail!("server returned a document instead of audio");
        }
        report(|p| p.set_total(total));
        let ext = extension(&mime, resp.url().path());
        let (name, part, file) = self.reserve_name(t, ext)?;
        let mut out = PendingFile::new(file, part);
        // Schedule the rest on receipt of the first headers, counting that
        // response against the same concurrency and memory budget. A proxy
        // may have shortened the first range, so follow its actual end.
        let tail = ((end + 1)..total)
            .step_by(RANGE_PART as usize)
            .map(|from| (from, (from + RANGE_PART).min(total) - 1, None));
        let ranges = std::iter::once((0, end, Some(resp))).chain(tail);
        let transfer = &transfer;
        let mut parts = futures::stream::iter(ranges)
            .map(|(from, to, first)| async move {
                let resp = if let Some(first) = first {
                    first
                } else {
                    let req = match server {
                        Some(s) => s.authorize_url_async(http.get(url), url).await,
                        None => http.get(url),
                    };
                    let resp = req
                        .header(reqwest::header::RANGE, format!("bytes={from}-{to}"))
                        .timeout(Duration::from_secs(60))
                        .send()
                        .await?
                        .error_for_status()?;
                    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                        bail!("expected HTTP 206 for range, got {}", resp.status());
                    }
                    let cr = resp
                        .headers()
                        .get(reqwest::header::CONTENT_RANGE)
                        .and_then(|v| v.to_str().ok())
                        .and_then(parse_content_range)
                        .ok_or_else(|| anyhow::anyhow!("invalid Content-Range on range part"))?;
                    if cr != (from, to, total) {
                        bail!("range response changed during download");
                    }
                    resp
                };
                let want = (to - from + 1) as usize;
                let mut buf = Vec::with_capacity(want);
                let mut stream = resp.bytes_stream();
                while let Some(chunk) = tokio::time::timeout(Duration::from_secs(30), stream.next()).await? {
                    let chunk = chunk?;
                    transfer.progress();
                    if chunk.len() > want - buf.len() {
                        bail!("range part exceeded requested length");
                    }
                    buf.extend_from_slice(&chunk);
                    report(|p| p.add(chunk.len() as u64));
                }
                if buf.len() != want {
                    bail!("download cut off");
                }
                Ok::<_, anyhow::Error>(buf)
            })
            .buffered(RANGE_PARALLEL);
        // Ordered delivery lets us hash the exact byte stream as we write it.
        let mut digest = Sha256::new();
        while let Some(part) = parts.next().await {
            let buf = part?;
            out.file.as_mut().unwrap().write_all(&buf)?;
            digest.update(&buf);
        }
        let sha256 = format!("{:x}", digest.finalize());
        glyph_protocol::network::observe(total, started.elapsed());
        let path = self.path().join(&name);
        out.commit(&path)?;
        let entry = Entry {
            track: t.clone(),
            file: name,
            provider,
            bytes: total,
            ts: now(),
            revision: Revision {
                etag,
                modified,
                sha256: Some(sha256),
                checked_at: now(),
                hashed_at: now(),
                quality: AudioQuality::High,
            },
        };
        self.commit_entry(entry, path)
    }

    async fn save_response(&self, resp: reqwest::Response, t: &Track, provider: ProviderId) -> Result<PathBuf> {
        if resp.status() != reqwest::StatusCode::OK {
            bail!("expected a complete download, got HTTP {}", resp.status());
        }
        let quality = if resp.url().path().starts_with("/v1/download/") && resp.url().query_pairs().any(|(k, v)| k == "quality" && v == "high") {
            AudioQuality::High
        } else { job_quality() };
        let expected = resp.content_length();
        self.save_body(resp, t, provider, expected, quality).await
    }

    async fn save_body(&self, resp: reqwest::Response, t: &Track, provider: ProviderId, expected: Option<u64>, quality: AudioQuality) -> Result<PathBuf> {
        use sha2::{Digest, Sha256};
        let etag = resp.headers().get("etag").and_then(|h| h.to_str().ok()).map(str::to_string);
        let modified = resp.headers().get("last-modified").and_then(|h| h.to_str().ok()).map(str::to_string);
        if expected.is_some_and(|n| n > MAX_BYTES) {
            bail!("file too large");
        }
        // Transcoded or chunked responses omit Content-Length; seed an estimate
        // from track duration so the UI leaves "Preparing download" as soon as
        // headers arrive instead of staying indeterminate for the whole transfer.
        let mut estimated = expected.unwrap_or_else(|| estimated_bytes(t.duration_ms, quality));
        report(|p| p.set_total(estimated));
        let mime = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
        if mime.starts_with("text/") || mime.contains("json") {
            bail!("server returned a document instead of audio");
        }
        let ext = extension(&mime, resp.url().path());
        let (name, part, file) = self.reserve_name(t, ext)?;
        let mut out = PendingFile::new(file, part);
        let mut digest = Sha256::new();
        let mut bytes = 0u64;
        let started = std::time::Instant::now();
        let transfer = glyph_protocol::network::Transfer::start();
        let mut body = resp.bytes_stream();
        while let Some(chunk) = tokio::time::timeout(Duration::from_secs(30), body.next()).await? {
            let chunk = chunk?;
            transfer.progress();
            bytes += chunk.len() as u64;
            if bytes > expected.unwrap_or(MAX_BYTES) {
                bail!("download exceeded expected length");
            }
            out.file.as_mut().unwrap().write_all(&chunk)?;
            digest.update(&chunk);
            if expected.is_none() && bytes.saturating_mul(100) >= estimated.saturating_mul(95) {
                estimated = (bytes.saturating_mul(100) / 95).max(bytes.saturating_add(64 * 1024));
                report(|p| p.set_total(estimated));
            }
            report(|p| p.add(chunk.len() as u64));
        }
        if expected.is_some_and(|n| n != bytes) { bail!("download cut off"); }
        if bytes == 0 {
            bail!("empty file");
        }
        if expected.is_none() {
            report(|p| p.finish());
        }
        glyph_protocol::network::observe(bytes, started.elapsed());
        let path = self.path().join(&name);
        out.commit(&path)?;
        let entry = Entry { track: t.clone(), file: name, provider, bytes, ts: now(),
            revision: Revision { etag, modified, sha256: Some(format!("{:x}", digest.finalize())), checked_at: now(), hashed_at: now(), quality } };
        self.commit_entry(entry, path)
    }

    // Publish a download only after its index entry has been persisted.
    // On failure remove only the new copy so the same song can be retried.
    fn commit_entry(&self, entry: Entry, path: PathBuf) -> Result<PathBuf> {
        let _index_io = self.index_io.lock().unwrap();
        let key = track_key(&entry.track);
        // Written from a copy: `contains` and `local` (asked for every song
        // that is about to play) must not wait for the disk.
        let mut snapshot = self.map.lock().unwrap().clone();
        snapshot.insert(key.clone(), entry.clone());
        if let Err(e) = paths::write_json(&self.path().join(INDEX), &snapshot) {
            let _ = std::fs::remove_file(&path);
            return Err(e.context("save offline music index"));
        }
        // Only this entry: a song removed or changed meanwhile stays that way,
        // its own `save` waits for `index_io` and writes the index again.
        self.map.lock().unwrap().insert(key, entry);
        *self.tracks_snapshot.lock().unwrap() = None;
        Ok(path)
    }

    fn reserve_name(&self, t: &Track, ext: &str) -> Result<(String, PathBuf, std::fs::File)> {
        let _lock = self.index_io.lock().unwrap();
        loop {
            let name = self.free_name(t, ext);
            let part = self.path().join(format!("{name}.part"));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&part) {
                Ok(file) => return Ok((name, part, file)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// "Artist - Title.ext", numbered if taken by another song.
    fn free_name(&self, t: &Track, ext: &str) -> String {
        let base = sanitize(&format!("{} - {}", t.artist, t.title));
        let dir = self.path();
        let taken = |n: &str| dir.join(n).exists() || dir.join(format!("{n}.part")).exists();
        let mut name = format!("{base}.{ext}");
        let mut i = 2;
        while taken(&name) {
            name = format!("{base} ({i}).{ext}");
            i += 1;
        }
        name
    }
}

/// What [`Downloads::move_to`] did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MoveReport {
    pub moved: usize,
    pub failed: usize,
}

/// The same folder (also when spelled differently).
fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn is_youtube_high_download(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else { return false };
    if !parsed.path().contains("/v1/download/youtube/") {
        return false;
    }
    parsed.query_pairs().find(|(k, _)| k == "quality").is_none_or(|(_, v)| v == "high")
}

fn parse_content_range(header: &str) -> Option<(u64, u64, u64)> {
    let (bounds, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = bounds.split_once('-')?;
    let (start, end, total) = (start.parse().ok()?, end.parse().ok()?, total.parse().ok()?);
    (start <= end && end < total).then_some((start, end, total))
}

fn estimated_bytes(duration_ms: Option<u64>, quality: AudioQuality) -> u64 {
    let kbps: u64 = match quality.effective() {
        AudioQuality::Low => 48,
        AudioQuality::Standard | AudioQuality::Auto => 96,
        AudioQuality::High => 128,
    };
    let ms = duration_ms.filter(|&d| d > 0).unwrap_or(180_000);
    // bytes ≈ ms * kbps / 8 (with a small floor so short tracks still have a valid total).
    (ms.saturating_mul(kbps) / 8).max(64 * 1024)
}

/// Checks `glyph-audio`'s persistent `audio-ranges` cache for a **complete**
/// cached playback file matching one of `urls`. Returns `(path, ext)` only
/// when the manifest confirms `[0, total)` is present on disk.
pub(crate) fn cached_audio_range(dir: &Path, urls: &[String]) -> Option<(PathBuf, &'static str)> {
    use sha2::{Digest, Sha256};
    for url in urls {
        let hash = Sha256::digest(url.as_bytes());
        let key: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        let audio = dir.join(format!("{key}.audio"));
        let manifest_path = audio.with_extension("json");
        let Ok(raw) = std::fs::read(&manifest_path) else { continue };
        let Ok((total, ranges)) = serde_json::from_slice::<(u64, Vec<(u64, u64)>)>(&raw) else { continue };
        if total == 0 || total > MAX_BYTES || ranges != [(0, total)] {
            continue;
        }
        if std::fs::metadata(&audio).is_ok_and(|m| m.is_file() && m.len() == total) {
            let ext = sniff_extension(&audio);
            return Some((audio, ext));
        }
    }
    None
}

fn sniff_extension(path: &Path) -> &'static str {
    use std::io::Read;
    let mut head = [0u8; 16];
    let Ok(mut f) = std::fs::File::open(path) else { return "mp3" };
    let Ok(n) = f.read(&mut head) else { return "mp3" };
    let b = &head[..n];
    if b.len() >= 8 && &b[4..8] == b"ftyp" {
        "m4a"
    } else if b.starts_with(b"OggS") {
        "ogg"
    } else if b.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        "webm"
    } else if b.starts_with(b"fLaC") {
        "flac"
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" {
        "wav"
    } else if b.len() >= 2 && b[0] == 0xff && (b[1] & 0xf6) == 0xf0 {
        "aac"
    } else {
        "mp3"
    }
}

/// File extension from the content type, else from the URL path.
fn extension(mime: &str, path: &str) -> &'static str {
    let m = mime.to_ascii_lowercase();
    let p = path.to_ascii_lowercase();
    if m.contains("ogg") || p.ends_with(".ogg") {
        "ogg"
    } else if m.contains("flac") || p.ends_with(".flac") {
        "flac"
    } else if m.contains("wav") || p.ends_with(".wav") {
        "wav"
    } else if m.contains("webm") || p.ends_with(".webm") {
        "webm"
    } else if m.contains("aac") || p.ends_with(".aac") {
        "aac"
    } else if m.contains("mp4") || p.ends_with(".m4a") {
        "m4a"
    } else {
        "mp3"
    }
}

/// MIME type for a downloaded file (playback hint).
pub fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "oga" => "audio/ogg",
        "m4a" | "mp4" => "audio/mp4",
        "aac" => "audio/aac",
        "mka" => "audio/x-matroska",
        "webm" => "audio/webm",
        _ => "audio/mpeg",
    }
}

/// Safe file name on every platform.
fn sanitize(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    let short: String = trimmed.chars().take(120).collect();
    if short.is_empty() {
        "track".into()
    } else {
        short
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parallelism_filenames_and_quality_urls() {
        use glyph_protocol::network::Class::*;
        assert_eq!(super::parallelism(5, true, Slow), 1);
        assert_eq!(super::parallelism(5, true, Standard), 3);
        assert_eq!(super::parallelism(5, true, Fast), 5);
        assert_eq!(super::parallelism(5, false, Slow), 5);
        assert_eq!(super::parallelism(999, false, Fast), 10);
        assert_eq!(super::parallelism(0, false, Fast), 1);

        let u = "https://prod-1.storage.jamendo.com/download/track/168/mp32/";
        assert_eq!(jamendo_format_url(u, AudioQuality::High).as_deref(), Some("https://prod-1.storage.jamendo.com/download/track/168/flac/"));
        assert_eq!(jamendo_format_url(u, AudioQuality::Low).as_deref(), Some("https://prod-1.storage.jamendo.com/download/track/168/mp31/"));
        assert_eq!(jamendo_format_url(u, AudioQuality::Standard), None);
        assert_eq!(jamendo_format_url("https://x.test/a.mp3", AudioQuality::High), None);

        assert_eq!(sanitize("AC/DC - What? <Live>"), "AC_DC - What_ _Live_");
        assert_eq!(sanitize("  ..  "), "track");
        assert_eq!(extension("audio/ogg", "/x"), "ogg");
        assert_eq!(extension("", "/a/b.flac"), "flac");
        assert_eq!(extension("application/octet-stream", "/download"), "mp3");
        assert_eq!(extension("audio/webm", "/download"), "webm");
        assert_eq!(extension("audio/aac", "/download"), "aac");
    }

    #[tokio::test]
    async fn download_queue_is_shared_and_reconfiguration_does_not_cancel_transfers() {
        let queue = std::sync::Arc::new(super::DownloadQueue::default());
        queue.configure(2, false);
        let first = queue.acquire().await;
        let second = queue.acquire().await;
        let mut waiting = tokio::spawn({ let queue = queue.clone(); async move { queue.acquire().await } });
        assert!(tokio::time::timeout(std::time::Duration::from_millis(20), &mut waiting).await.is_err());
        queue.configure(1, false);
        drop(first);
        assert!(tokio::time::timeout(std::time::Duration::from_millis(20), &mut waiting).await.is_err());
        drop(second);
        let permit = tokio::time::timeout(std::time::Duration::from_secs(1), waiting).await.unwrap().unwrap();
        drop(permit);
    }

    #[test]
    fn index_snapshot_metadata_and_roundtrip() {
        use std::sync::Arc;
        let dir = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let downloads = super::Downloads::load(dir.path().to_path_buf());
        let empty = downloads.tracks_snapshot();
        assert!(Arc::ptr_eq(&empty, &downloads.tracks_snapshot()));
        let src = dir.path().join("src.mp3");
        std::fs::write(&src, b"abc").unwrap();
        let song = crate::dedupe::test_track(glyph_protocol::ProviderId::Archive, "1", "Song", "Band", Some(200));
        downloads.store_file(&song, glyph_protocol::ProviderId::Archive, &src, "mp3").unwrap();
        let saved = downloads.tracks_snapshot();
        assert_eq!(saved.len(), 1);
        assert!(Arc::ptr_eq(&saved, &downloads.tracks_snapshot()));
        assert!(downloads.update_meta(&song, Some("Album"), Some("https://e-cdns-images.dzcdn.net/images/cover/x/500x500.jpg")));
        assert!(!downloads.update_meta(&song, Some("Other"), Some("https://i.ytimg.com/vi/abc/hqdefault.jpg")));

        let mut other_src = song.clone();
        other_src.source = glyph_protocol::ProviderId::Spotify;
        let reloaded = super::Downloads::load(dir.path().to_path_buf());
        assert!(reloaded.contains(&song) && reloaded.contains(&other_src));
        let t = reloaded.tracks().pop().unwrap();
        assert_eq!(t.album.as_deref(), Some("Album"));
        assert!(t.cover_url.unwrap().contains("dzcdn"));
        assert_eq!(reloaded.free_name(&song, "mp3"), "Band - Song (2).mp3");

        downloads.move_to(dest.path().to_path_buf()).unwrap();
        assert_eq!(downloads.tracks_snapshot().len(), 1);
        assert!(downloads.local(&song).is_some());
        assert!(downloads.remove(&song));
        assert!(downloads.tracks_snapshot().is_empty());
        assert_eq!(saved.len(), 1);
    }

    #[test]
    fn folder_move_preserves_files_and_handles_failures() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let downloads = super::Downloads::load(a.path().to_path_buf());
        let src = a.path().join("src.mp3");
        std::fs::write(&src, b"abc").unwrap();
        let song = crate::dedupe::test_track(glyph_protocol::ProviderId::Archive, "1", "Song", "Band", Some(200));
        let stored = downloads.store_file(&song, glyph_protocol::ProviderId::Archive, &src, "mp3").unwrap();
        let name = stored.file_name().unwrap().to_owned();
        std::fs::write(b.path().join(&name), b"mine").unwrap();
        let report = downloads.move_to(b.path().to_path_buf()).unwrap();
        assert_eq!(report, super::MoveReport { moved: 1, failed: 0 });
        assert_eq!(std::fs::read(b.path().join(&name)).unwrap(), b"mine");
        let (path, _) = downloads.local(&song).unwrap();
        assert!(path.starts_with(b.path()));
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert!(super::Downloads::load(b.path().to_path_buf()).contains(&song));

        let c = tempfile::tempdir().unwrap();
        std::fs::create_dir(c.path().join(super::INDEX)).unwrap();
        assert!(downloads.move_to(c.path().to_path_buf()).is_err());
        assert_eq!(downloads.dir(), b.path());
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert!(super::Downloads::load(b.path().to_path_buf()).contains(&song));

        // Reset must preserve both unrelated files and same-size replacements.
        let other = crate::dedupe::test_track(glyph_protocol::ProviderId::Archive, "2", "Other", "Band", Some(200));
        let replaced = downloads.store_file(&other, glyph_protocol::ProviderId::Archive, &src, "mp3").unwrap();
        std::fs::write(&replaced, b"xyz").unwrap();
        super::clear_indexed_downloads(b.path().to_path_buf()).unwrap();
        assert!(!path.exists() && !b.path().join(super::INDEX).exists());
        assert_eq!(std::fs::read(b.path().join(&name)).unwrap(), b"mine");
        assert_eq!(std::fs::read(replaced).unwrap(), b"xyz");
    }

    #[test]
    fn failed_index_write_does_not_publish_a_download_or_remove_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = Downloads::load(dir.path().to_owned());
        let source = dir.path().join("original.mp3");
        std::fs::write(&source, b"audio").unwrap();
        let song = track("Retry");
        let index = dir.path().join(INDEX);
        std::fs::create_dir(&index).unwrap();
        let result = downloads.store_copy(&song, ProviderId::Archive, &source);
        assert!(result.is_err());
        assert!(!downloads.contains(&song));
        assert_eq!(std::fs::read(&source).unwrap(), b"audio");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
        std::fs::remove_dir(index).unwrap();
        downloads.store_copy(&song, ProviderId::Archive, &source).unwrap();
        assert!(Downloads::load(dir.path().to_owned()).contains(&song));
    }

    #[test]
    fn pending_reservations_are_unique_and_cleaned_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = super::Downloads::load(dir.path().to_path_buf());
        let track = crate::dedupe::test_track(glyph_protocol::ProviderId::YouTube, "test", "Song", "Band", Some(200));
        let first = downloads.reserve_name(&track, "m4a").unwrap();
        let second = downloads.reserve_name(&track, "m4a").unwrap();
        assert_ne!(first.0, second.0);
        assert_ne!(first.1, second.1);

        let path = dir.path().join("song.part");
        let mut pending = PendingFile::new(std::fs::File::create(&path).unwrap(), path.clone());
        pending.file.as_mut().unwrap().write_all(b"unfinished").unwrap();
        drop(pending);
        assert!(!path.exists());
    }

    use super::*;

    fn track(title: &str) -> Track {
        Track {
            id: "1".into(),
            source: ProviderId::Archive,
            title: title.into(),
            artist: "Band".into(),
            album: None,
            duration_ms: None,
            cover_url: None,
            isrc: None,
            permalink: None,
            external_ids: Default::default(),
            explicit: false, explicit_rating: None,
            popularity: None,
        }
    }

    #[tokio::test]
    async fn job_reports_progress_and_quality() {
        assert!(job().is_none());
        assert_eq!(job_quality(), AudioQuality::Standard);
        let job = Job { progress: Arc::default(), quality: AudioQuality::Low };
        let p = job.progress.clone();
        assert_eq!(p.fraction(), None);
        run_job(job, async {
            assert_eq!(job_quality(), AudioQuality::Low);
            report(|p| p.set_total(200));
            report(|p| p.add(50));
        })
        .await;
        assert_eq!(p.fraction(), Some(0.25));
        p.finish();
        assert_eq!(p.fraction(), Some(1.0));
        p.reset();
        assert_eq!(p.fraction(), None);
    }

    #[tokio::test]
    async fn http_downloads_hash_complete_chunked_and_drop_broken() {
        use std::io::{Read, Write};
        let dir = tempfile::tempdir().unwrap();
        let d = Downloads::load(dir.path().to_path_buf());
        for (i, response) in [
            "HTTP/1.1 200 OK\r\nContent-Type: audio/webm\r\nContent-Length: 4\r\nConnection: close\r\n\r\nsong",
            "HTTP/1.1 200 OK\r\nContent-Type: audio/mp4\r\nContent-Length: 20\r\nConnection: close\r\n\r\nshort",
            "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/mp4\r\nContent-Length: 4\r\nConnection: close\r\n\r\npart",
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 4\r\nConnection: close\r\n\r\noops",
        ].into_iter().enumerate() {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                stream.write_all(response.as_bytes()).unwrap();
            });
            let response = reqwest::Client::new().get(format!("http://{address}")).send().await.unwrap();
            let song = track(&format!("Download {i}"));
            let result = d.save_response(response, &song, ProviderId::YouTube).await;
            server.join().unwrap();
            if i == 0 {
                let path = result.unwrap();
                assert_eq!(path.extension().unwrap(), "webm");
                assert_eq!(std::fs::read(&path).unwrap(), b"song");
                assert_eq!(d.map.lock().unwrap()[&track_key(&song)].revision.sha256.as_ref(), Some(&digest_file(&path).unwrap()));
            } else {
                assert!(result.is_err());
                assert!(!d.contains(&song));
            }
            assert!(!std::fs::read_dir(dir.path()).unwrap().any(|e| e.unwrap().path().extension().is_some_and(|x| x == "part")));
        }

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            let body = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: audio/mp4\r\n",
                "Transfer-Encoding: chunked\r\n",
                "Connection: close\r\n\r\n",
                "4\r\nabcd\r\n",
                "4\r\nefgh\r\n",
                "0\r\n\r\n"
            );
            stream.write_all(body.as_bytes()).unwrap();
        });
        let job = Job { progress: Arc::default(), quality: AudioQuality::Standard };
        let prog = job.progress.clone();
        let mut song = track("Chunked");
        song.duration_ms = Some(10_000);
        let response = reqwest::Client::new().get(format!("http://{address}")).send().await.unwrap();
        let path = run_job(job, d.save_response(response, &song, ProviderId::YouTube)).await.unwrap();
        server.join().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abcdefgh");
        assert_eq!(prog.fraction(), Some(1.0));
    }

    #[test]
    fn refresh_updates_safely_and_skips_youtube_or_removed() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.mp3");
        std::fs::write(&source, b"old").unwrap();
        let d = Downloads::load(dir.path().join("downloads"));
        let t = track("Refresh");
        d.store_copy(&t, ProviderId::Archive, &source).unwrap();
        let old = d.map.lock().unwrap()[&track_key(&t)].clone();
        let held = std::fs::File::open(d.dir().join(&old.file)).unwrap();
        std::fs::write(&source, b"new complete audio").unwrap();
        let mut fresh = old.clone();
        fresh.bytes = 18;
        fresh.revision.sha256 = Some(digest_file(&source).unwrap());
        d.install_refresh(&old, fresh.clone(), &source).unwrap();
        let changed = d.map.lock().unwrap()[&track_key(&t)].clone();
        assert_ne!(changed.file, old.file);
        assert_eq!(std::fs::read(d.local(&t).unwrap().0).unwrap(), b"new complete audio");
        d.install_refresh(&changed, changed.clone(), &source).unwrap();
        assert_eq!(d.map.lock().unwrap()[&track_key(&t)].file, changed.file);
        let mut different = fresh.clone();
        different.revision.sha256 = Some("different".into());
        assert!(d.install_refresh(&changed, different, &dir.path().join("missing.mp3")).is_err());
        drop(held);
        assert!(d.remove(&t));
        d.install_refresh(&changed, fresh, &source).unwrap();
        assert!(!d.contains(&t));

        let yt = track("Video");
        let archive = track("Archived");
        d.store_copy(&yt, ProviderId::YouTube, &source).unwrap();
        d.store_copy(&archive, ProviderId::Archive, &source).unwrap();
        for e in d.map.lock().unwrap().values_mut() {
            e.ts = 0;
            e.revision.checked_at = 0;
        }
        let claimed = d.claim_refresh(10);
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].provider, ProviderId::Archive);
    }

    #[test]
    fn cached_audio_range_only_returns_complete_entries_and_sniffs_extension() {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir().unwrap();
        let url_partial = "https://api.glyph.my/v1/audio/youtube/abcdefghijk?quality=high".to_string();
        let url_complete = "https://api.glyph.my/v1/audio/youtube/12345678901?quality=high".to_string();
        let write_entry = |url: &str, bytes: &[u8], ranges: Vec<(u64, u64)>| {
            let hash = Sha256::digest(url.as_bytes());
            let key: String = hash.iter().map(|b| format!("{b:02x}")).collect();
            let audio = dir.path().join(format!("{key}.audio"));
            std::fs::write(&audio, bytes).unwrap();
            std::fs::write(audio.with_extension("json"), serde_json::to_vec(&(bytes.len() as u64, ranges)).unwrap()).unwrap();
            audio
        };
        let payload = b"\x00\x00\x00\x18ftypM4A \x00\x00\x00\x00M4A ";
        write_entry(&url_partial, payload, vec![(0, 8)]);
        assert!(cached_audio_range(dir.path(), &[url_partial.clone()]).is_none());
        let expected = write_entry(&url_complete, payload, vec![(0, payload.len() as u64)]);
        let (path, ext) = cached_audio_range(dir.path(), &[url_partial, url_complete]).unwrap();
        assert_eq!(path, expected);
        assert_eq!(ext, "m4a");
    }

    #[tokio::test]
    async fn ranged_download_reassembles_multiple_parts_and_reports_exact_progress() {
        use std::io::{Read, Write};
        let dir = tempfile::tempdir().unwrap();
        let d = Downloads::load(dir.path().to_path_buf());
        let payload: Vec<u8> = (0..(2 * 1024 * 1024 + 512 * 1024)).map(|i| (i % 251) as u8).collect();
        let total = payload.len();
        let payload_srv = Arc::new(payload.clone());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut handles = Vec::new();
            let (started, ready) = std::sync::mpsc::channel();
            let mut first = Some(ready);
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let data = payload_srv.clone();
                let started = started.clone();
                let ready = first.take();
                handles.push(std::thread::spawn(move || {
                    let mut req = [0u8; 4096];
                    let n = stream.read(&mut req).unwrap();
                    let text = String::from_utf8_lossy(&req[..n]);
                    let range = text
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("range:").map(|v| v.trim().to_string()))
                        .expect("range header");
                    let (a, b) = range.strip_prefix("bytes=").unwrap().split_once('-').unwrap();
                    let start: usize = a.parse().unwrap();
                    let end = b.parse::<usize>().unwrap().min(data.len() - 1);
                    let slice = &data[start..=end];
                    let header = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/mp4\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len(),
                        slice.len()
                    );
                    stream.write_all(header.as_bytes()).unwrap();
                    if let Some(ready) = ready {
                        // Require overlap and force the first part to finish last.
                        for _ in 0..2 {
                            ready.recv_timeout(Duration::from_secs(3)).expect("later ranges must start before the first body");
                        }
                        stream.write_all(slice).unwrap();
                    } else {
                        stream.write_all(slice).unwrap();
                        started.send(()).unwrap();
                    }
                }));
            }
            for h in handles { h.join().unwrap(); }
        });
        let job = Job { progress: Arc::default(), quality: AudioQuality::High };
        let prog = job.progress.clone();
        let song = track("Ranged");
        let url = format!("http://{address}/v1/download/youtube/abcdefghijk?quality=high");
        let http = reqwest::Client::new();
        let path = run_job(job, d.fetch_ranged(&http, &song, ProviderId::YouTube, &url, None)).await.unwrap();
        server.join().unwrap();
        assert_eq!(path.extension().unwrap(), "m4a");
        assert_eq!(std::fs::read(&path).unwrap(), payload);
        assert_eq!(prog.fraction(), Some(1.0));
        let entry = d.map.lock().unwrap()[&track_key(&song)].clone();
        assert_eq!(entry.bytes, total as u64);
        assert_eq!(entry.revision.sha256, Some(digest_file(&path).unwrap()));

        // A complete 206 without Content-Length must still match its declared size.
        for bytes in ["song", "cut", "extra"] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/file", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                assert!(stream.read(&mut request).unwrap() > 0);
                write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/mp4\r\nContent-Range: bytes 0-3/4\r\nConnection: close\r\n\r\n{bytes}").unwrap();
            });
            let song = track(bytes);
            let result = d.fetch_ranged(&http, &song, ProviderId::YouTube, &url, None).await;
            server.join().unwrap();
            if bytes == "song" {
                assert_eq!(std::fs::read(result.unwrap()).unwrap(), b"song");
            } else {
                assert!(result.is_err() && !d.contains(&song));
            }
        }
    }
}

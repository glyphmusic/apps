//! Song identification for the native apps. The webview can request a picker,
//! pass selected file bytes, or supply a recording. It cannot name a local path.
mod fingerprint;
mod local;
mod online;
mod social;

use crate::controller::Core;
use base64::{engine::general_purpose::STANDARD, Engine};
use fingerprint::*;
use futures::StreamExt;
use glyph_audio::pcm::Pcm;
use glyph_core::{dedupe, import::keyless, ytdlp};
use glyph_protocol::{PlaybackSource, ProviderId, SearchEvent, Track};
use serde::Deserialize;
use serde_json::json;
use std::io::Write;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use tempfile::NamedTempFile;

static ACTIVE: AtomicU64 = AtomicU64::new(0);
static DROP: Mutex<Option<(u64, NamedTempFile)>> = Mutex::new(None);

fn temp_file() -> std::io::Result<NamedTempFile> {
    let dir = glyph_core::paths::cache_dir();
    std::fs::create_dir_all(&dir)?;
    NamedTempFile::new_in(dir)
}

pub fn cancel(job: u64) {
    let _ = ACTIVE.compare_exchange(job, 0, Ordering::SeqCst, Ordering::SeqCst);
    if let Ok(mut file) = DROP.lock() {
        if file.as_ref().is_some_and(|(id, _)| *id == job) {
            *file = None
        }
    }
}

// Dragged files and phone picks have no accessible path. Stage bounded
// chunks in a private temporary file, removed on finish, error or cancel.
pub fn append(job: u64, chunk: String, first: bool) -> Result<(), String> {
    if chunk.len() > 1_500_000 {
        return Err("media".into());
    }
    let bytes = STANDARD.decode(chunk).map_err(|_| "media")?;
    let mut slot = DROP.lock().map_err(|_| "media")?;
    if first {
        *slot = Some((job, temp_file().map_err(|_| "media")?));
    }
    let (_, file) = slot
        .as_mut()
        .filter(|(id, _)| *id == job)
        .ok_or("cancelled")?;
    if file.as_file().metadata().map_err(|_| "media")?.len() + bytes.len() as u64 > 2_147_483_648 {
        return Err("size".into());
    }
    file.write_all(&bytes).map_err(|_| "media".into())
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Picker,
    File,
    Video { link: String },
    Recording { pcm: String },
    /// What the computer plays right now (Windows).
    System,
}

/// One link to a video whose sound can be checked. `music.youtube.com` only
/// has songs, which are read by their address.
pub fn is_video_link(text: &str) -> bool {
    if text.contains(char::is_whitespace) {
        return false;
    }
    reqwest::Url::parse(text).is_ok_and(|url| {
        social::supported(&url)
            || (url.host_str() != Some("music.youtube.com") && keyless::youtube_video_id(&url).is_some())
    })
}

fn bare_track(source: ProviderId, id: String) -> Track {
    Track {
        id,
        source,
        title: String::new(),
        artist: String::new(),
        isrc: None,
        album: None,
        duration_ms: None,
        cover_url: None,
        permalink: None,
        external_ids: Default::default(),
        explicit: false,
        explicit_rating: None,
        popularity: None,
    }
}

struct Job {
    id: u64,
    core: Arc<Core>,
}

impl Job {
    fn check(&self) -> Result<(), String> {
        if ACTIVE.load(Ordering::SeqCst) != self.id {
            return Err("cancelled".into());
        }
        Ok(())
    }

    fn progress(&self, phase: &str, done: usize, total: usize) {
        self.core.emit(
            "identify",
            json!({"job":self.id,"phase":phase,"done":done,"total":total}),
        );
    }
}

struct Window {
    at: u32,
    samples: usize,
    peaks: Vec<Peak>,
}

fn read_window(pcm: &mut Pcm) -> Vec<i16> {
    let mut stereo = Vec::with_capacity(WINDOW * 2);
    pcm.read(&mut stereo, WINDOW);
    stereo
        .chunks_exact(2)
        .map(|p| ((p[0] as i32 + p[1] as i32) / 2) as i16)
        .collect()
}

fn decode(job: &Job, path: &str, mime: Option<&str>) -> Result<Vec<Window>, String> {
    let mut pcm = Pcm::open(path, mime, RATE as u32).map_err(|_| "media")?;
    let total = pcm.duration().unwrap_or_default().ceil() as usize;
    let mut windows = Vec::new();
    let mut at = 0;
    loop {
        job.check()?;
        job.progress("decode", at, total);
        let samples = read_window(&mut pcm);
        if samples.is_empty() {
            break;
        }
        if at >= 3 * 3600 {
            return Err("size".into());
        }
        if samples.len() >= RATE * 2 {
            windows.push(Window {
                at: at as u32,
                samples: samples.len(),
                peaks: peaks(&samples),
            });
        }
        if samples.len() < WINDOW {
            break;
        }
        at += WINDOW / RATE;
    }
    if windows.is_empty() {
        return Err("media".into());
    }
    Ok(windows)
}

fn recorded(samples: Vec<i16>) -> Vec<Window> {
    vec![Window {
        at: 0,
        samples: samples.len(),
        peaks: peaks(&samples),
    }]
}

#[cfg(windows)]
fn record_system(job: &Job) -> Result<Vec<Window>, String> {
    let secs = (WINDOW / RATE) as f32;
    let mut samples = glyph_audio::loopback::record(secs, RATE as u32, |part| {
        job.progress("listening", (part * 100.0) as usize, 100);
        job.check().is_ok()
    })
    .map_err(|e| {
        tracing::warn!("identify: system audio: {e}");
        "media"
    })?;
    job.check()?;
    samples.truncate(WINDOW);
    if samples.len() < RATE * 2 {
        return Err("silent".into());
    }
    Ok(recorded(samples))
}

/// Address and type of a YouTube video's sound: from the extractor on this
/// computer, else from wherever the player would get it.
async fn youtube_audio(job: &Job, id: String) -> Option<(String, Option<String>)> {
    let resolver = {
        let cfg = &job.core.st().config.providers;
        ytdlp::YtDlp::with_extractor(cfg.ytdlp_path.as_deref(), cfg.rdlp_path.as_deref(), cfg.extractor)
    };
    if let Some(resolver) = resolver {
        match resolver.resolve(&id).await {
            Ok(audio) => {
                ytdlp::register_playing_stream(&audio);
                return Some((audio.url, audio.mime));
            }
            Err(e) => tracing::info!("identify: local extractor: {e:#}"),
        }
    }
    let backend = job.core.backend()?;
    match backend.resolve_exact(&bare_track(ProviderId::YouTube, id)).await {
        Ok(Some(found)) => match found.source {
            PlaybackSource::Stream { url, mime, .. } => Some((url, mime)),
            _ => None,
        },
        Ok(None) => None,
        Err(e) => {
            tracing::info!("identify: video: {e:#}");
            None
        }
    }
}

/// The page itself first, then yt-dlp when it is installed.
async fn social_video(job: &Job, url: reqwest::Url) -> Option<(String, Box<dyn Send>)> {
    match social::fetch(url.clone(), || job.check().is_err()).await {
        Ok(file) => return Some((file.path().to_string_lossy().into_owned(), Box::new(file))),
        Err(e) => tracing::info!("identify: video page: {e:#}"),
    }
    if !social::supported(&url) || job.check().is_err() {
        return None;
    }
    let configured = job.core.st().config.providers.ytdlp_path.clone();
    let tool = ytdlp::YtDlp::locate(configured.as_deref())?;
    let dir = tempfile::tempdir_in(glyph_core::paths::cache_dir()).ok()?;
    let path = dir.path().join("video");
    if let Err(e) = tool.fetch_page(url.as_str(), &path).await {
        tracing::info!("identify: yt-dlp: {e:#}");
        return None;
    }
    Some((path.to_string_lossy().into_owned(), Box::new(dir)))
}

async fn extract(job: &Arc<Job>, source: Source) -> Result<Vec<Window>, String> {
    let mut staged: Option<Box<dyn Send>> = None;
    let mut mime = None;
    let path = match source {
        Source::Picker => job
            .core
            .host
            .pick_file(
                None,
                "Audio / Video",
                &[
                    "mp4", "m4v", "mov", "mkv", "webm", "mp3", "m4a", "aac", "flac", "wav", "ogg",
                ],
            )
            .await
            .map_err(|_| "media")?
            .ok_or("cancelled")?
            .to_string_lossy()
            .into_owned(),
        Source::File => {
            let mut slot = DROP.lock().map_err(|_| "media")?;
            if !slot.as_ref().is_some_and(|(id, _)| *id == job.id) {
                return Err("media".into());
            }
            let (_, file) = slot.take().ok_or("media")?;
            let path = file.path().to_string_lossy().into_owned();
            staged = Some(Box::new(file));
            path
        }
        Source::Video { link } => {
            let url = reqwest::Url::parse(link.trim()).map_err(|_| "link")?;
            if let Some(id) = keyless::youtube_video_id(&url) {
                if let Some(path) = ytdlp::cached_audio(&id) {
                    path.to_string_lossy().into_owned()
                } else {
                    if crate::storage::is_offline() {
                        return Err("link".into());
                    }
                    let (url, kind) = youtube_audio(job, id).await.ok_or("link")?;
                    mime = kind;
                    url
                }
            } else {
                if crate::storage::is_offline() {
                    return Err("link".into());
                }
                let (path, file) = social_video(job, url).await.ok_or("link")?;
                staged = Some(file);
                path
            }
        }
        Source::Recording { pcm } => {
            if pcm.len() > WINDOW * 3 {
                return Err("media".into());
            }
            let bytes = STANDARD.decode(pcm).map_err(|_| "media")?;
            let samples: Vec<_> = bytes
                .chunks_exact(2)
                .map(|v| i16::from_le_bytes([v[0], v[1]]))
                .collect();
            if !(RATE * 2..=WINDOW).contains(&samples.len()) {
                return Err("media".into());
            }
            return crate::rt::spawn_blocking(move || recorded(samples))
                .await
                .map_err(|_| "media".into());
        }
        #[cfg(windows)]
        Source::System => {
            let job = job.clone();
            return crate::rt::spawn_blocking(move || record_system(&job))
                .await
                .map_err(|_| "media")?;
        }
        #[cfg(not(windows))]
        Source::System => return Err("media".into()),
    };
    let job = job.clone();
    crate::rt::spawn_blocking(move || {
        let _keep_file = staged;
        job.check()?;
        decode(&job, &path, mime.as_deref())
    })
    .await
    .map_err(|_| "media")?
}

async fn catalog_track(job: &Job, song: Track) -> Track {
    if let Some(b) = job.core.backend() {
        let mut results = b.search(&format!("{} {}", song.artist, song.title));
        let found = async {
            while let Some(event) = results.next().await {
                if let SearchEvent::Results { tracks, .. } = event {
                    if let Some(t) = tracks.into_iter().find(|t| dedupe::same_song(&song, t)) {
                        return Some(t);
                    }
                }
            }
            None
        };
        if let Ok(Some(t)) = tokio::time::timeout(Duration::from_secs(5), found).await {
            return t;
        }
    }
    song
}

pub async fn run(
    core: &Arc<Core>,
    id: u64,
    online: bool,
    source: Source,
) -> Result<Vec<(u32, Track)>, String> {
    if id == 0 {
        return Err("cancelled".into());
    }
    ACTIVE.store(id, Ordering::SeqCst);
    let job = Arc::new(Job {
        id,
        core: core.clone(),
    });
    let windows = extract(&job, source).await?;
    job.check()?;
    if windows.iter().all(|w| w.peaks.len() < 10) {
        return Err("silent".into());
    }
    let mut hits = Vec::<(u32, Track)>::new();
    if !online {
        let backend = core.backend().ok_or("library")?;
        let matches = crate::rt::spawn_blocking(move || local::lookup(&job, &backend, &windows))
            .await
            .map_err(|_| "media")??;
        for (at, track) in matches {
            if !hits.iter().any(|(_, t)| dedupe::same_song(t, &track)) {
                hits.push((at, track))
            }
        }
        return Ok(hits);
    }
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "network")?;
    let mut next = tokio::time::Instant::now();
    let (mut answered, mut failed) = (false, 0);
    for (i, window) in windows.iter().enumerate() {
        job.check()?;
        job.progress("lookup", i, windows.len());
        if window.peaks.len() < 10 {
            continue;
        }
        tokio::time::sleep_until(next).await;
        job.check()?;
        if crate::storage::is_offline() {
            return Err("network".into());
        }
        next = tokio::time::Instant::now() + Duration::from_secs(3);
        let song = match online::lookup(&http, &window.peaks, window.samples).await {
            Ok(song) => song,
            // One lost request must not throw away a long video.
            Err(e) => {
                tracing::warn!("identify: shazam: {e:#}");
                failed += 1;
                if failed >= 3 {
                    break;
                }
                continue;
            }
        };
        answered = true;
        failed = 0;
        job.check()?;
        let Some(song) = song else { continue };
        if hits.iter().any(|(_, t)| dedupe::same_song(t, &song)) {
            continue;
        }
        let track = catalog_track(&job, song).await;
        job.check()?;
        core.emit("identify", json!({"job":id, "hit":[window.at, &track]}));
        hits.push((window.at, track));
    }
    if !answered {
        return Err("network".into());
    }
    Ok(hits)
}

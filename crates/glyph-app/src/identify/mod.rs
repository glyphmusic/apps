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
use glyph_protocol::{SearchEvent, Track};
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

async fn extract(job: &Arc<Job>, source: Source) -> Result<Vec<Window>, String> {
    let mut staged = None;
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
            staged = Some(file);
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
                    let (ytdlp_path, rdlp_path, extractor) = {
                        let cfg = &job.core.st().config.providers;
                        (cfg.ytdlp_path.clone(), cfg.rdlp_path.clone(), cfg.extractor)
                    };
                    let resolver = ytdlp::YtDlp::with_extractor(ytdlp_path.as_deref(), rdlp_path.as_deref(), extractor).ok_or("link")?;
                    let audio = resolver.resolve(&id).await.map_err(|_| "link")?;
                    ytdlp::register_playing_stream(&audio);
                    mime = audio.mime;
                    audio.url
                }
            } else {
                if crate::storage::is_offline() {
                    return Err("link".into());
                }
                let file = social::fetch(url, || job.check().is_err())
                    .await
                    .map_err(|_| "link")?;
                let path = file.path().to_string_lossy().into_owned();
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
            return crate::rt::spawn_blocking(move || {
                vec![Window {
                    at: 0,
                    samples: samples.len(),
                    peaks: peaks(&samples),
                }]
            })
            .await
            .map_err(|_| "media".into());
        }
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
        let found = online::lookup(&http, &window.peaks, window.samples)
            .await
            .map_err(|_| "network")?;
        job.check()?;
        let Some(song) = found else { continue };
        if hits.iter().any(|(_, t)| dedupe::same_song(t, &song)) {
            continue;
        }
        let track = catalog_track(&job, song).await;
        job.check()?;
        core.emit("identify", json!({"job":id, "hit":[window.at, &track]}));
        hits.push((window.at, track));
    }
    Ok(hits)
}

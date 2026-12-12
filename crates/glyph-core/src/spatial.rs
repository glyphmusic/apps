//! Real spatial audio: which songs have a multichannel (5.1 / 7.1) version.
//!
//! Spatial audio only renders songs that really carry more than two
//! channels; stereo songs play as plain stereo. In the background, each song
//! is checked once:
//!
//! 1. A downloaded or imported file: its own channel count.
//! 2. The song's YouTube video: does it offer a multichannel stream?
//! 3. Otherwise a search for another upload of the same song in 5.1
//!    ("Artist - Title 5.1 surround"), checked the same way. Only uploads
//!    whose title, artist and length match the song count.
//!
//! Results are kept on disk ([`STORE_FILE`]), so a song is not checked again
//! for weeks. Checks run one at a time with a pause in between, so YouTube
//! sees a trickle, never a burst.

use crate::provider::Candidate;
use crate::ytdlp::{self, YtDlp};
use crate::{dedupe, paths};
use glyph_protocol::{ProviderId, Track};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const STORE_FILE: &str = "spatial.json";
/// A found spatial version is trusted this long, "none found" a bit shorter
/// (new uploads appear).
const FOUND_TTL_S: u64 = 60 * 24 * 3600;
const NONE_TTL_S: u64 = 21 * 24 * 3600;
/// Most entries kept on disk.
const MAX_ENTRIES: usize = 20_000;
/// Pause after each check that went to YouTube.
const PACE: Duration = Duration::from_millis(900);
/// Search results looked at, and how many matching uploads are checked.
const SEARCH_N: usize = 12;
const MAX_CANDIDATES: usize = 6;
/// Lengths may differ this much between the song and its 5.1 upload.
const MAX_LENGTH_DIFF_MS: u64 = 15_000;

/// What the check found for one song.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialInfo {
    /// Channels of the best version (2 or less = stereo only).
    pub channels: u8,
    /// The YouTube video that carries the multichannel stream (none for a
    /// local file).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_id: Option<String>,
    /// The multichannel stream is another upload of the song (a 5.1
    /// version), not the song's own video.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alternative: bool,
    /// Unix seconds of the check.
    pub checked: u64,
}

impl SpatialInfo {
    pub fn is_spatial(&self) -> bool {
        self.channels > 2
    }

    fn fresh(&self, now: u64) -> bool {
        let ttl = if self.is_spatial() { FOUND_TTL_S } else { NONE_TTL_S };
        self.checked + ttl > now
    }

    fn none(now: u64) -> Self {
        Self { channels: 2, video_id: None, alternative: false, checked: now }
    }
}

/// What the Glyph server said about one song.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerFact {
    /// A surround version (already kept on this device).
    Found(SpatialInfo),
    /// Checked: no surround version.
    None,
    /// The server could not finish the check yet; ask again later.
    Pending,
}

static STORE: Mutex<Option<HashMap<String, SpatialInfo>>> = Mutex::new(None);
/// One check at a time. Charge the pause to the next network operation
/// so a completed check can immediately return its answer.
static GATE: tokio::sync::Mutex<Option<tokio::time::Instant>> = tokio::sync::Mutex::const_new(None);

async fn paced<T>(next: &mut Option<tokio::time::Instant>, work: impl std::future::Future<Output = T>) -> T {
    if let Some(at) = *next {
        if at > tokio::time::Instant::now() { tokio::time::sleep_until(at).await; }
    }
    let result = work.await;
    *next = Some(tokio::time::Instant::now() + PACE);
    result
}

fn store_path() -> PathBuf {
    paths::cache_dir().join(STORE_FILE)
}

fn with_store<R>(f: impl FnOnce(&mut HashMap<String, SpatialInfo>) -> R) -> R {
    let mut g = STORE.lock().unwrap();
    let m = g.get_or_insert_with(|| paths::read_json(&store_path()).unwrap_or_default());
    f(m)
}

/// The store key of a song.
pub fn key(t: &Track) -> String {
    dedupe::track_key(t)
}

/// The kept result for a song, if it is still fresh.
pub fn cached(t: &Track) -> Option<SpatialInfo> {
    let now = paths::now_unix();
    with_store(|m| m.get(&key(t)).filter(|i| i.fresh(now)).cloned())
}

fn remember(t: &Track, info: &SpatialInfo) {
    let snapshot = with_store(|m| {
        if m.len() >= MAX_ENTRIES {
            let now = paths::now_unix();
            m.retain(|_, i| i.fresh(now));
            if m.len() >= MAX_ENTRIES {
                m.clear();
            }
        }
        m.insert(key(t), info.clone());
        m.clone()
    });
    let path = store_path();
    // Written off the async threads; a lost write only means a check again.
    std::thread::spawn(move || {
        if let Err(e) = paths::write_json(&path, &snapshot) {
            tracing::debug!("spatial store not saved: {e:#}");
        }
    });
}

/// Keeps a version the server found, so the song is not checked here again.
pub fn remember_hint(t: &Track, hint: &glyph_protocol::SpatialHint) -> SpatialInfo {
    let now = paths::now_unix();
    let info = SpatialInfo {
        channels: hint.channels,
        video_id: Some(hint.video_id.as_str().to_string()),
        alternative: hint.alternative,
        // A future date (a wrong clock) would keep it "fresh" forever.
        checked: hint.checked.min(now),
    };
    remember(t, &info);
    info
}

/// Channels of a local audio file (its first audio track), read from the
/// container header without decoding.
pub fn file_channels(path: &Path) -> Option<u8> {
    use symphonia::core::{formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
    let file = std::fs::File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let track = probed.format.default_track()?;
    let n = track
        .codec_params
        .channels
        .map(|c| c.count())
        .or_else(|| track.codec_params.channel_layout.map(|l| l.into_channels().count()))?;
    Some(n.clamp(1, 16) as u8)
}

/// Lower-case words of a text (letters and digits only).
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

/// The core of a title: without "(feat. ...)", "[Remastered]", "- Live" etc.
fn core_title(title: &str) -> &str {
    let cut = title.find(['(', '[']).unwrap_or(title.len());
    let t = &title[..cut];
    t.split(" - ").next().unwrap_or(t).trim()
}

/// The first named artist ("A, B & C feat. D" -> "A").
fn main_artist(artist: &str) -> &str {
    let lower = artist.to_lowercase();
    let mut end = artist.len();
    for sep in [",", " & ", " and ", " feat", " ft.", " x ", " / "] {
        if let Some(i) = lower.find(sep) {
            end = end.min(i);
        }
    }
    artist[..end].trim()
}

/// Words in an upload title that mean a different recording or a stereo-only
/// effect / isolated stem.
const OTHER_VERSION: [&str; 16] = [
    "cover", "karaoke", "instrumental", "remix", "live", "nightcore", "slowed", "reverb",
    "sped", "acoustic", "piano", "8d", "binaural", "isolated", "stems", "acapella",
];

/// Phrases that mean only a subset of channels (not the full song).
const STEM_PHRASES: [&str; 2] = ["channels only", "surround only"];

/// Markers that an alternative upload is actually trying to be a surround mix.
const SURROUND_HINTS: [&str; 11] = [
    "5.1", "7.1", "surround", "atmos", "multichannel", "multi-channel",
    "dts", "quadraphonic", "spatial", "sacd", "dolby",
];

fn has_surround_hint(cand: &Track) -> bool {
    let title = cand.title.to_lowercase();
    let artist = cand.artist.to_lowercase();
    SURROUND_HINTS.iter().any(|h| title.contains(h) || artist.contains(h))
}

/// `true` when `cand` is plausibly the same recording as `t`.
fn same_song(t: &Track, cand: &Track) -> bool {
    let title = words(core_title(&t.title));
    let artist = words(main_artist(&t.artist));
    if title.is_empty() || artist.is_empty() {
        return false;
    }
    let cand_title = words(&cand.title);
    let cand_all: Vec<String> = cand_title.iter().cloned().chain(words(&cand.artist)).collect();
    if !title.iter().all(|w| cand_all.contains(w)) || !artist.iter().all(|w| cand_all.contains(w)) {
        return false;
    }
    let original = words(&t.title);
    if OTHER_VERSION.iter().any(|w| cand_title.iter().any(|c| c == w) && !original.iter().any(|o| o == w)) {
        return false;
    }
    let low_title = cand.title.to_lowercase();
    if STEM_PHRASES.iter().any(|p| low_title.contains(p)) {
        return false;
    }
    match (t.duration_ms, cand.duration_ms) {
        (Some(a), Some(b)) => a.abs_diff(b) <= MAX_LENGTH_DIFF_MS,
        _ => true,
    }
}

/// Outcome of asking one video for its multichannel stream.
enum Probe {
    Found(u8),
    StereoOnly,
    /// Network trouble, bot check, ...: try another time.
    Failed,
}

async fn probe_video(yt: &YtDlp, video_id: &str) -> Probe {
    match yt.resolve_surround(video_id).await {
        Ok(a) if a.is_surround() => Probe::Found(a.channels),
        Ok(_) => Probe::StereoOnly,
        Err(e) => match e.downcast_ref::<crate::provider::ProviderError>() {
            Some(crate::provider::ProviderError::Unsupported | crate::provider::ProviderError::NotFound) => Probe::StereoOnly,
            _ => {
                tracing::debug!(video_id, "spatial check failed: {e:#}");
                Probe::Failed
            }
        },
    }
}

async fn search(http: &reqwest::Client, yt: &YtDlp, query: &str) -> Option<Vec<Candidate>> {
    match crate::ytnative::search(http, query, SEARCH_N).await {
        Ok(found) => Some(found),
        Err(e) if yt.bin.is_some() => {
            tracing::debug!("native search failed, trying yt-dlp: {e:#}");
            yt.search(query, SEARCH_N).await.ok()
        }
        Err(_) => None,
    }
}

/// Checks one song (see the module docs). `video` is the song's own YouTube
/// video when known; `local` its file on this computer. `None` when the
/// check could not finish (try again later); the result is kept otherwise.
pub(crate) async fn check(
    http: &reqwest::Client,
    yt: Option<&YtDlp>,
    t: &Track,
    video: Option<String>,
    local: Option<PathBuf>,
) -> Option<SpatialInfo> {
    if let Some(hit) = cached(t) {
        return Some(hit);
    }
    let mut next = GATE.lock().await;
    // Another caller may have checked it while this one waited.
    if let Some(hit) = cached(t) {
        return Some(hit);
    }
    let now = paths::now_unix();
    if let Some(path) = local {
        let channels = tokio::task::spawn_blocking(move || file_channels(&path)).await.ok().flatten()?;
        let info = SpatialInfo { channels, ..SpatialInfo::none(now) };
        remember(t, &info);
        return Some(info);
    }
    let yt = yt?;
    let mut failed = false;
    if let Some(id) = video.filter(|id| ytdlp::valid_video_id(id)) {
        match paced(&mut next, probe_video(yt, &id)).await {
            Probe::Found(channels) => {
                let info = SpatialInfo { channels, video_id: Some(id), alternative: false, checked: now };
                remember(t, &info);
                return Some(info);
            }
            Probe::StereoOnly => {}
            Probe::Failed => failed = true,
        }
    }
    // Another upload of the same song in 5.1.
    let artist = main_artist(&t.artist);
    let title = core_title(&t.title);
    if !artist.is_empty() && !title.is_empty() {
        let query = format!("{artist} - {title} 5.1 surround");
        match paced(&mut next, search(http, yt, &query)).await {
            Some(found) => {
                let own = crate::provider::id_at(ProviderId::YouTube, t).map(str::to_string);
                let picks = found
                    .into_iter()
                    .map(|c| c.track)
                    .filter(|c| own.as_deref() != Some(c.id.as_str()) && has_surround_hint(c) && same_song(t, c))
                    .take(MAX_CANDIDATES);
                for cand in picks {
                    match paced(&mut next, probe_video(yt, &cand.id)).await {
                        Probe::Found(channels) => {
                            tracing::info!(video_id = %cand.id, channels, "spatial version found");
                            let info = SpatialInfo { channels, video_id: Some(cand.id), alternative: true, checked: now };
                            remember(t, &info);
                            return Some(info);
                        }
                        Probe::StereoOnly => {}
                        Probe::Failed => failed = true,
                    }
                }
            }
            None => failed = true,
        }
    }
    if failed {
        return None;
    }
    let info = SpatialInfo::none(now);
    remember(t, &info);
    Some(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str, dur: Option<u64>) -> Track {
        Track {
            id: "abcdefghijk".into(),
            source: ProviderId::YouTube,
            title: title.into(),
            artist: artist.into(),
            album: None,
            duration_ms: dur,
            cover_url: None,
            isrc: None,
            permalink: None,
            external_ids: Default::default(),
            explicit: false,
            explicit_rating: None,
            popularity: None,
        }
    }

    #[test]
    fn matches_songs_trims_and_checks_freshness() {
        let song = track("Money (2011 Remaster)", "Pink Floyd", Some(382_000));
        assert!(same_song(&song, &track("Pink Floyd - Money 5.1 Surround", "Some Channel", Some(384_000))));
        assert!(same_song(&song, &track("Money [5.1]", "Pink Floyd", None)));
        assert!(same_song(&song, &track("Pink Floyd (5.1 Surround)", "Money", Some(382_000))));
        assert!(!same_song(&song, &track("Money 5.1", "Other Band", Some(382_000))));
        assert!(!same_song(&song, &track("Pink Floyd - Money (Live) 5.1", "x", Some(382_000))));
        assert!(!same_song(&song, &track("Pink Floyd - Money (Binaural Surround)", "x", Some(382_000))));
        assert!(!same_song(&song, &track("Pink Floyd - Money (5.1 Surround Channels Only)", "x", Some(382_000))));
        assert!(!same_song(&song, &track("Pink Floyd - Money 5.1", "x", Some(500_000))));
        assert!(!same_song(&song, &track("Pink Floyd - Time 5.1", "x", Some(382_000))));
        assert!(has_surround_hint(&track("Money (5.1 Surround)", "Pink Floyd", Some(382_000))));
        assert!(!has_surround_hint(&track("Money (2023 Remaster)", "Pink Floyd", Some(382_000))));
        let live = track("Money (Live)", "Pink Floyd", None);
        assert!(same_song(&live, &track("Pink Floyd - Money live 5.1", "x", None)));

        assert_eq!(core_title("Song (feat. X) - Remastered"), "Song");
        assert_eq!(main_artist("A, B & C"), "A");
        assert_eq!(main_artist("Daft Punk feat. Pharrell"), "Daft Punk");

        let found = SpatialInfo { channels: 6, video_id: Some("abcdefghijk".into()), alternative: true, checked: 1000 };
        assert!(found.is_spatial() && found.fresh(1000 + FOUND_TTL_S - 1) && !found.fresh(1000 + FOUND_TTL_S));
        assert!(!SpatialInfo::none(0).is_spatial());
    }
}

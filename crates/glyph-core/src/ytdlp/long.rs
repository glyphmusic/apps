//! Long songs and videos (over 10 minutes) are never kept whole. They load in
//! blocks of about 10 minutes, just ahead of what plays. Each block is read in
//! one go, so the googlevideo URL stays alive (see the audio cache above).
//! Only the first block stays in the cache, so the song starts at once next
//! time; the other blocks are temporary and go as playback moves on.

use super::*;
use std::collections::{HashMap as Map, HashSet};
use std::time::Instant;

/// Longer than this counts as a long song.
pub const LONG_MS: u64 = 10 * 60 * 1000;
/// Length of one block.
const BLOCK_MS: u64 = 10 * 60 * 1000;
/// Long songs whose blocks are held at once (playing and next).
const MAX_STREAMS: usize = 3;
/// A failed block is not tried again before this.
const RETRY_AFTER: Duration = Duration::from_secs(3);

pub fn is_long(audio: &LocalAudio) -> bool {
    !audio.is_surround() && audio.duration_ms.is_some_and(|ms| ms > LONG_MS)
}

/// Long according to the URLs already looked up.
pub fn known_long(video_id: &str) -> bool {
    cached(video_id, paths::now_unix()).is_some_and(|a| is_long(&a))
}

fn parts_dir() -> PathBuf {
    paths::cache_dir().join("youtube-parts")
}

struct Long {
    runner: YtDlp,
    http: reqwest::Client,
    rt: tokio::runtime::Handle,
    audio: LocalAudio,
    /// Every URL handed to the player for this song (a 403 brings a new one).
    urls: Vec<String>,
    /// Byte size of the song and of one block, once known.
    size: Option<(u64, u64)>,
    ready: HashSet<u64>,
    busy: HashSet<u64>,
    failed: Map<u64, Instant>,
    used: Instant,
}

static LONG: Mutex<Option<Map<String, Long>>> = Mutex::new(None);

impl Long {
    fn block_path(&self, k: u64) -> PathBuf {
        let (total, _) = self.size.unwrap_or_default();
        if k == 0 {
            audio_cache_dir().join(format!("{}.{total}.head", self.audio.video_id))
        } else {
            parts_dir().join(format!("{}.{total}.{k}.part", self.audio.video_id))
        }
    }
}

/// The kept first block of a song, if any: (file, song size).
fn find_head(video_id: &str) -> Option<(PathBuf, u64)> {
    std::fs::read_dir(audio_cache_dir()).ok()?.flatten().find_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let total: u64 = name.strip_prefix(video_id)?.strip_prefix('.')?.strip_suffix(".head")?.parse().ok()?;
        Some((e.path(), total))
    })
}

/// Plays `audio` (a long song) block by block from now on.
pub fn start(runner: YtDlp, http: reqwest::Client, audio: &LocalAudio) {
    static CLEARED: std::sync::Once = std::sync::Once::new();
    // Blocks left from an earlier run are never needed again.
    CLEARED.call_once(|| { let _ = std::fs::remove_dir_all(parts_dir()); });
    let Ok(rt) = tokio::runtime::Handle::try_current() else { return };
    let mut g = LONG.lock().unwrap();
    let map = g.get_or_insert_with(Map::new);
    if let Some(s) = map.get_mut(&audio.video_id) {
        if !s.urls.contains(&audio.url) { s.urls.push(audio.url.clone()); }
        s.audio = audio.clone();
        s.used = Instant::now();
        return;
    }
    while map.len() >= MAX_STREAMS {
        let Some(oldest) = map.iter().min_by_key(|(_, s)| s.used).map(|(k, _)| k.clone()) else { break };
        if let Some(s) = map.remove(&oldest) { drop_parts(&s); }
    }
    let mut s = Long {
        runner, http, rt, audio: audio.clone(), urls: vec![audio.url.clone()], size: None,
        ready: HashSet::new(), busy: HashSet::new(), failed: Map::new(), used: Instant::now(),
    };
    if let Some((path, total)) = find_head(&audio.video_id) {
        if let Some(block) = std::fs::metadata(&path).ok().map(|m| m.len()).filter(|n| *n > 0 && *n < total) {
            s.size = Some((total, block));
            s.ready.insert(0);
        }
    }
    map.insert(audio.video_id.clone(), s);
}

fn drop_parts(s: &Long) {
    for k in s.ready.iter().filter(|k| **k > 0) {
        let _ = std::fs::remove_file(s.block_path(*k));
    }
}

/// For the player: where the bytes at `at` of a long song lie, as (file,
/// offset in it, bytes ready there). Zero ready means the block is still
/// loading (asking starts it). `None` when `url` is no long song.
pub fn part_access(url: &str, at: u64) -> Option<(PathBuf, u64, u64)> {
    let mut g = LONG.lock().unwrap();
    let map = g.as_mut()?;
    let id = map.iter().find(|(_, s)| s.urls.iter().any(|u| u == url))?.0.clone();
    let s = map.get_mut(&id)?;
    s.used = Instant::now();
    let Some((total, block)) = s.size else {
        want(s, 0);
        return Some((PathBuf::new(), 0, 0));
    };
    let k = at / block;
    // Keep this block and the next one; older blocks go (the first one stays).
    for old in s.ready.iter().copied().filter(|o| *o > 0 && *o + 1 < k).collect::<Vec<_>>() {
        let _ = std::fs::remove_file(s.block_path(old));
        s.ready.remove(&old);
    }
    want(s, k);
    if (k + 1) * block < total { want(s, k + 1); }
    if !s.ready.contains(&k) {
        return Some((PathBuf::new(), 0, 0));
    }
    let end = ((k + 1) * block).min(total);
    Some((s.block_path(k), at - k * block, end.saturating_sub(at)))
}

fn want(s: &mut Long, k: u64) {
    if s.ready.contains(&k) || s.busy.contains(&k)
        || s.failed.get(&k).is_some_and(|at| at.elapsed() < RETRY_AFTER) { return; }
    s.busy.insert(k);
    let id = s.audio.video_id.clone();
    s.rt.spawn(async move {
        let result = load_block(&id, k).await;
        let mut g = LONG.lock().unwrap();
        let Some(s) = g.as_mut().and_then(|m| m.get_mut(&id)) else { return };
        s.busy.remove(&k);
        match result {
            Ok(()) => { s.failed.remove(&k); }
            Err(e) => {
                tracing::debug!(video_id = %id, block = k, "long song block failed: {e:#}");
                s.failed.insert(k, Instant::now());
            }
        }
    });
}

fn snapshot(id: &str) -> Option<(YtDlp, reqwest::Client, LocalAudio, Option<(u64, u64)>)> {
    let g = LONG.lock().unwrap();
    let s = g.as_ref()?.get(id)?;
    Some((s.runner.clone(), s.http.clone(), s.audio.clone(), s.size))
}

async fn load_block(id: &str, k: u64) -> Result<()> {
    match try_block(id, k).await {
        Err(e) if is_forbidden(&e) => {
            // The URL expired: look it up again and go on with the new one.
            forget_url(id);
            let (runner, ..) = snapshot(id).context("song no longer playing")?;
            let audio = runner.resolve(id).await?;
            if let Some(s) = LONG.lock().unwrap().as_mut().and_then(|m| m.get_mut(id)) {
                s.audio = audio;
            }
            try_block(id, k).await
        }
        other => other,
    }
}

async fn try_block(id: &str, k: u64) -> Result<()> {
    let (_, http, audio, size) = snapshot(id).context("song no longer playing")?;
    let (total, block) = match size {
        Some(size) => size,
        None => {
            let probe = open_range(&http, &audio, 0, 0).await?;
            let total = probe.total.context("song size unknown")?;
            let ms = audio.duration_ms.unwrap_or(LONG_MS).max(1);
            let block = (total as u128 * BLOCK_MS as u128 / ms as u128) as u64;
            (total, block.clamp(PART, total))
        }
    };
    let from = k * block;
    if from >= total { return Ok(()); }
    let to = ((k + 1) * block).min(total) - 1;
    let data = read_span(&http, &audio, from, to, total).await?;
    let path = {
        let mut g = LONG.lock().unwrap();
        let s = g.as_mut().and_then(|m| m.get_mut(id)).context("song no longer playing")?;
        if s.size.is_some_and(|v| v != (total, block)) { bail!("song size changed"); }
        s.size = Some((total, block));
        s.block_path(k)
    };
    let dest = path.clone();
    tokio::task::spawn_blocking(move || {
        if let Some(dir) = dest.parent() { std::fs::create_dir_all(dir)?; }
        paths::write_atomic(&dest, &data)
    }).await??;
    if k == 0 {
        tokio::task::spawn_blocking(|| prune_audio_cache(&audio_cache_dir(), AUDIO_CACHE_MAX_BYTES));
    }
    let mut g = LONG.lock().unwrap();
    match g.as_mut().and_then(|m| m.get_mut(id)) {
        Some(s) => { s.ready.insert(k); }
        // Stopped meanwhile: only the first block is kept.
        None if k > 0 => { let _ = std::fs::remove_file(path); }
        None => {}
    }
    Ok(())
}

/// Bytes `from..=to` read at once in parallel parts (like a whole song).
async fn read_span(http: &reqwest::Client, a: &LocalAudio, from: u64, to: u64, total: u64) -> Result<Vec<u8>> {
    let mut data = vec![0u8; (to - from + 1) as usize];
    let mut parts = futures::stream::FuturesUnordered::new();
    let mut start = from;
    for dest in data.chunks_mut(PART as usize) {
        let at = start;
        start += dest.len() as u64;
        parts.push(async move {
            let part = open_range(http, a, at, at + dest.len() as u64 - 1).await?;
            if part.total != Some(total) { bail!("audio size changed during download"); }
            part.read_into(dest).await
        });
        if parts.len() == PARALLEL {
            if let Some(result) = parts.next().await { result?; }
        }
    }
    while let Some(result) = parts.next().await { result?; }
    drop(parts);
    Ok(data)
}

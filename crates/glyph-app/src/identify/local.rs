//! Offline lookup walks the current library, one reference at a time.
//! Persist only reference landmarks. A recording never enters this cache.
use super::{fingerprint::*, read_window, Job, Window};
use glyph_audio::pcm::Pcm;
use glyph_core::{paths, Backend};
use glyph_protocol::Track;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    Mutex,
};

fn index_file(path: &Path) -> Option<PathBuf> {
    let key = paths::hash_hex(path.to_str()?);
    Some(paths::cache_dir().join("identify-v1").join(key))
}

fn reference(path: &Path, job: &Job) -> Option<Vec<u8>> {
    let meta = path.metadata().ok()?;
    let stamp = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let file = index_file(path)?;
    let stamp = [
        meta.len().to_le_bytes(),
        (stamp.as_nanos() as u64).to_le_bytes(),
    ]
    .concat();
    if let Ok(data) = std::fs::read(&file) {
        if data.starts_with(&stamp) && data.len() % 6 == 4 {
            return Some(data);
        }
    }
    let mut pcm = Pcm::open(path.to_str()?, None, RATE as u32).ok()?;
    let mut data = stamp;
    let mut frame = 0;
    while frame < 125 * 60 * 60 * 3 {
        job.check().ok()?;
        let samples = read_window(&mut pcm);
        if samples.is_empty() {
            break;
        }
        for peak in peaks(&samples) {
            data.extend_from_slice(&peak.bin.to_le_bytes());
            data.extend_from_slice(&(frame + peak.frame).to_le_bytes());
        }
        frame += (samples.len() / 128) as u32;
        if samples.len() < WINDOW {
            break;
        }
    }
    if data.len() <= 16 {
        return None;
    }
    let _ = paths::write_atomic(&file, &data);
    Some(data)
}

// A matching recording has many different frequencies at the same time
// offset. Vote once per query frame and require a spread across time to
// reject sustained tones and isolated transients.
#[derive(Default)]
struct Votes {
    count: u32,
    start: u32,
    last: u32,
    bands: u64,
}

/// Busy audio produces many accidental coincidences. Require a larger
/// cluster for dense queries, even if the reference is very long.
fn needed(query: &[Peak]) -> u32 {
    18.max(query.len() as u32 / 30)
}

fn score(query: &[Peak], index: &HashMap<u16, Vec<u32>>) -> u32 {
    let mut offsets = HashMap::<i32, Votes>::new();
    let mut best = 0;
    for peak in query {
        let bin = peak.bin / 16;
        for key in bin - 1..=bin + 1 {
            let Some(frames) = index.get(&key) else {
                continue;
            };
            if frames.len() > 256 {
                continue;
            }
            for frame in frames {
                let delta = *frame as i32 - peak.frame as i32;
                let v = offsets.entry(delta.div_euclid(5)).or_default();
                if v.count == 0 {
                    v.start = peak.frame
                } else if v.last == peak.frame {
                    continue;
                }
                v.last = peak.frame;
                v.count += 1;
                v.bands |= 1 << (bin % 64);
                if v.bands.count_ones() >= 7 && v.last - v.start >= 180 {
                    best = best.max(v.count);
                }
            }
        }
    }
    if best >= needed(query) {
        best
    } else {
        0
    }
}

pub fn lookup(
    job: &Job,
    backend: &Backend,
    windows: &[Window],
) -> Result<Vec<(u32, Track)>, String> {
    let mut tracks = backend.local_library().tracks();
    tracks.extend(backend.downloaded_tracks());
    let mut seen = HashSet::new();
    let mut songs: Vec<(PathBuf, Track)> = tracks
        .into_iter()
        .filter_map(|t| Some((backend.local_file_path(&t)?, t)))
        .filter(|(path, _)| seen.insert(path.clone()))
        .collect();
    if songs.is_empty() {
        return Err("library".into());
    }
    // Indexed songs take milliseconds, new ones have to be decoded first.
    songs.sort_by_cached_key(|(path, _)| !index_file(path).is_some_and(|f| f.is_file()));
    let best = Mutex::new(vec![(0, None); windows.len()]);
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let (readable, found) = (AtomicBool::new(false), AtomicBool::new(false));
    let work = || {
        while !found.load(Relaxed) && job.check().is_ok() {
            let i = next.fetch_add(1, Relaxed);
            let Some((path, _)) = songs.get(i) else { break };
            if let Some(data) = reference(path, job) {
                readable.store(true, Relaxed);
                let index = landmarks(&data);
                for (w, window) in windows.iter().enumerate() {
                    let confidence = score(&window.peaks, &index);
                    let Ok(mut best) = best.lock() else { return };
                    if confidence > best[w].0 {
                        best[w] = (confidence, Some(i));
                    }
                }
                // Clear matches everywhere: the other songs cannot win.
                if best.lock().is_ok_and(|best| {
                    best.iter().zip(windows).all(|((n, _), w)| *n >= 3 * needed(&w.peaks))
                }) {
                    found.store(true, Relaxed);
                }
            }
            job.progress("library", done.fetch_add(1, Relaxed) + 1, songs.len());
        }
    };
    // Half the cores: playback and the app stay responsive.
    let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 6));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(work);
        }
    });
    job.check()?;
    if !readable.into_inner() {
        return Err("media".into());
    }
    let best = best.into_inner().map_err(|_| "media")?;
    Ok(windows
        .iter()
        .zip(best)
        .filter_map(|(window, (_, song))| Some((window.at, songs[song?].1.clone())))
        .collect())
}

fn landmarks(data: &[u8]) -> HashMap<u16, Vec<u32>> {
    let mut index = HashMap::<u16, Vec<u32>>::new();
    for row in data[16..].chunks_exact(6) {
        let bin = u16::from_le_bytes([row[0], row[1]]) / 16;
        let frame = u32::from_le_bytes([row[2], row[3], row[4], row[5]]);
        index.entry(bin).or_default().push(frame);
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_a_shifted_noisy_excerpt_but_rejects_an_unrelated_recording() {
        let noise = |mut seed: u32| {
            std::iter::repeat_with(move || {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 17) as i16 - 16384
            })
        };
        let original: Vec<_> = noise(3).take(WINDOW).collect();
        let recording: Vec<_> = original
            .iter()
            .skip(29471)
            .zip(noise(5))
            .map(|(sample, interference)| sample / 2 + interference / 10)
            .collect();
        let mut index = HashMap::<_, Vec<_>>::new();
        for p in peaks(&original) {
            index.entry(p.bin / 16).or_default().push(p.frame);
        }
        assert!(score(&peaks(&recording), &index) > 0);
        let other: Vec<_> = noise(17).take(WINDOW).collect();
        assert_eq!(score(&peaks(&other), &index), 0);
    }
}

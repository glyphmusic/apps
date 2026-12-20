//! Offline lookup walks the current library, one reference at a time.
//! Persist only reference landmarks. A recording never enters this cache.
use super::{fingerprint::*, read_window, Job, Window};
use glyph_audio::pcm::Pcm;
use glyph_core::{paths, Backend};
use glyph_protocol::Track;
use std::collections::HashMap;
use std::path::Path;

fn reference(path: &Path, job: &Job) -> Option<Vec<u8>> {
    let meta = path.metadata().ok()?;
    let stamp = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let key = paths::hash_hex(path.to_str()?);
    let file = paths::cache_dir().join("identify-v1").join(key);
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
    // Busy audio produces many accidental coincidences. Require a larger
    // cluster for dense queries, even if the reference is very long.
    if best >= 18.max(query.len() as u32 / 30) {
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
    if tracks.is_empty() {
        return Err("library".into());
    }
    let mut best = vec![(0, None); windows.len()];
    let mut readable = false;
    for (i, track) in tracks.iter().enumerate() {
        job.check()?;
        job.progress("library", i, tracks.len());
        let Some(path) = backend.local_file_path(track) else {
            continue;
        };
        let Some(data) = reference(&path, job) else {
            continue;
        };
        readable = true;
        let mut index = HashMap::<u16, Vec<u32>>::new();
        for row in data[16..].chunks_exact(6) {
            let bin = u16::from_le_bytes([row[0], row[1]]) / 16;
            index
                .entry(bin)
                .or_default()
                .push(u32::from_le_bytes(row[2..].try_into().unwrap()));
        }
        for (window, current) in windows.iter().zip(&mut best) {
            job.check()?;
            let confidence = score(&window.peaks, &index);
            if confidence > current.0 {
                *current = (confidence, Some(track))
            }
        }
    }
    if !readable {
        return Err("media".into());
    }
    Ok(windows
        .iter()
        .zip(best)
        .filter_map(|(window, (_, track))| Some((window.at, track?.clone())))
        .collect())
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

//! Spectral landmarks and the 16 kHz Shazam signature format. Adapted from
//! shazamio/shazamio-core (083d6388), see LICENSE-ShazamIO. Both lookup
//! modes use the same landmarks, only online mode serializes a signature.
use base64::{engine::general_purpose::STANDARD, Engine};
use rustfft::{num_complex::Complex32, FftPlanner};

pub const RATE: usize = 16000;
pub const WINDOW: usize = RATE * 12;
const FFT: usize = 2048;
const HOP: usize = 128;
const BINS: usize = 720;

#[derive(Clone, Copy)]
pub struct Peak {
    pub frame: u32,
    pub bin: u16,
    magnitude: u16,
    band: usize,
}

pub fn peaks(samples: &[i16]) -> Vec<Peak> {
    let fft = FftPlanner::new().plan_fft_forward(FFT);
    let mut scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
    let window: Vec<_> = (1..=FFT)
        .map(|i| {
            (std::f32::consts::PI * i as f32 / (FFT + 1) as f32)
                .sin()
                .powi(2)
        })
        .collect();
    let mut spectrum = vec![Complex32::default(); FFT];
    // Ring buffer. A peak needs 45 frames of lookahead and 45 of history.
    let mut power = vec![[0.0f32; BINS]; 96];
    let mut spread = power.clone();
    let mut out = Vec::new();
    let mut audio = [0i16; FFT];
    for (n, hop) in samples.chunks_exact(HOP).enumerate() {
        audio.copy_within(HOP.., 0);
        audio[FFT - HOP..].copy_from_slice(hop);
        for ((x, w), s) in spectrum.iter_mut().zip(&window).zip(audio.iter()) {
            *x = Complex32::new(*s as f32 * w, 0.0);
        }
        fft.process_with_scratch(&mut spectrum, &mut scratch);
        let slot = |lag: usize| (n + 96 - lag) % 96;
        let row = &mut power[slot(0)];
        for (p, x) in row.iter_mut().zip(&spectrum) {
            *p = (x.norm_sqr() / 131072.0).max(1e-10);
        }
        for (i, triple) in row.windows(3).enumerate() {
            let v = triple[0].max(triple[1]).max(triple[2]);
            spread[slot(0)][i] = v;
            for lag in [1, 3, 6] {
                let p = &mut spread[slot(lag)][i];
                *p = p.max(v);
            }
        }
        if n < 45 {
            continue;
        }
        let candidate = &power[slot(45)];
        let reference = &spread[slot(48)];
        for i in 31..=705 {
            let p = candidate[i];
            let j = i - 1;
            if p < 1.0 / 64.0
                || p < reference[j]
                || [2, 3, 6, 9]
                    .iter()
                    .any(|d| p <= reference[j - d] || p <= reference[j + d])
                || [4, 7, 14, 21, 28, 35, 42]
                    .iter()
                    .any(|d| p <= spread[slot(48 - d)][j] || p <= spread[slot(48 + d)][j])
            {
                continue;
            }
            let mag = |x: f32| x.ln().max(1.0 / 64.0) * 1477.3 + 6144.0;
            let (left, mid, right) = (mag(candidate[i - 1]), mag(p), mag(candidate[i + 1]));
            let offset = (right - left) * 32.0 / (2.0 * mid - left - right);
            let bin = (i as i32 * 64 + offset.clamp(-32.0, 32.0) as i32) as u16;
            let band = match u32::from(bin) * 125 / 1024 {
                250..=519 => 0,
                520..=1449 => 1,
                1450..=3499 => 2,
                3500..=5500 => 3,
                _ => continue,
            };
            out.push(Peak {
                frame: (n - 45) as u32,
                bin,
                magnitude: mid as u16,
                band,
            });
        }
    }
    out
}

pub fn signature(peaks: &[Peak], samples: usize) -> String {
    let mut bytes = vec![0u8; 56];
    for band in 0..4 {
        let start = bytes.len();
        let mut previous = 0;
        for peak in peaks.iter().filter(|p| p.band == band) {
            if bytes.len() == start {
                bytes.extend_from_slice(&(0x60030040 + band as u32).to_le_bytes());
                bytes.extend_from_slice(&[0; 4]);
            }
            if peak.frame - previous >= 255 {
                bytes.push(255);
                bytes.extend_from_slice(&peak.frame.to_le_bytes());
                previous = peak.frame;
            }
            bytes.push((peak.frame - previous) as u8);
            bytes.extend_from_slice(&peak.magnitude.to_le_bytes());
            bytes.extend_from_slice(&peak.bin.to_le_bytes());
            previous = peak.frame;
        }
        if bytes.len() > start {
            let size = (bytes.len() - start - 8) as u32;
            bytes[start + 4..start + 8].copy_from_slice(&size.to_le_bytes());
            bytes.resize(bytes.len().next_multiple_of(4), 0);
        }
    }
    let size = (bytes.len() - 48) as u32;
    let header = [
        0xcafe2580,
        0,
        size,
        0x94119c00,
        0,
        0,
        0,
        3 << 27,
        0,
        0,
        samples as u32 + 3840,
        0x007c0000,
        0x40000000,
        size,
    ];
    for (word, dest) in header.iter().zip(bytes.chunks_exact_mut(4)) {
        dest.copy_from_slice(&word.to_le_bytes());
    }
    let checksum = crc32fast::hash(&bytes[8..]);
    bytes[4..8].copy_from_slice(&checksum.to_le_bytes());
    format!(
        "data:audio/vnd.shazam.sig;base64,{}",
        STANDARD.encode(bytes)
    )
}

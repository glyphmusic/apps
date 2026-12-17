//! Real-time playback effects for natively decoded songs: speed, pitch
//! shifting (linked vinyl/tape varispeed or independent WSOLA time-stretching
//! + resampling), and stereo Freeverb reverb.
//!
//! Settings are global and apply live; each song's processor picks up changes
//! within a few milliseconds and bypasses completely when neutral.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 2.0;
pub const MIN_PITCH_ST: f32 = -12.0;
pub const MAX_PITCH_ST: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// Playback speed multiplier (0.5 ..= 2.0, 1.0 = normal).
    pub speed: f32,
    /// Pitch shift in semitones (-12.0 ..= 12.0, 0.0 = normal).
    /// Ignored when `link_speed_pitch` is true (pitch follows `speed`).
    pub pitch_st: f32,
    /// Vinyl / tape mode: speed alters pitch naturally without time-stretching.
    pub link_speed_pitch: bool,
    /// Stereo room reverb on/off.
    pub reverb_enabled: bool,
    /// Reverb wet mix (0.0 ..= 1.0).
    pub reverb_mix: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            speed: 1.0,
            pitch_st: 0.0,
            link_speed_pitch: true,
            reverb_enabled: false,
            reverb_mix: 0.35,
        }
    }
}

impl Params {
    pub fn sanitized(self) -> Self {
        let speed = if self.speed.is_finite() {
            self.speed.clamp(MIN_SPEED, MAX_SPEED)
        } else {
            1.0
        };
        let pitch_st = if self.pitch_st.is_finite() {
            self.pitch_st.clamp(MIN_PITCH_ST, MAX_PITCH_ST)
        } else {
            0.0
        };
        let reverb_mix = if self.reverb_mix.is_finite() {
            self.reverb_mix.clamp(0.0, 1.0)
        } else {
            0.35
        };
        Self {
            speed,
            pitch_st,
            link_speed_pitch: self.link_speed_pitch,
            reverb_enabled: self.reverb_enabled,
            reverb_mix,
        }
    }

    /// Pitch ratio (`> 1` = higher pitch).
    pub fn pitch_ratio(&self) -> f32 {
        if self.link_speed_pitch {
            self.speed
        } else {
            2.0_f32.powf(self.pitch_st / 12.0)
        }
    }

    /// Time-stretch ratio (`speed / pitch_ratio`, `1.0` = no time-stretching).
    pub fn stretch_ratio(&self) -> f32 {
        if self.link_speed_pitch {
            1.0
        } else {
            (self.speed / self.pitch_ratio()).clamp(0.25, 4.0)
        }
    }
}

// The audio thread never waits for the UI: each field is an atomic (f32 as
// bits), published by bumping `GEN` (Release) after the values. A reader
// racing a second write may see a mix for one block; that write's own `GEN`
// bump makes it refresh again right after. `WRITE` only orders writers.
static SPEED: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static PITCH_ST: AtomicU32 = AtomicU32::new(0.0f32.to_bits());
static LINK_SPEED_PITCH: AtomicBool = AtomicBool::new(true);
static REVERB_ENABLED: AtomicBool = AtomicBool::new(false);
static REVERB_MIX: AtomicU32 = AtomicU32::new(0.35f32.to_bits());
static GEN: AtomicU32 = AtomicU32::new(0);
static WRITE: Mutex<()> = Mutex::new(());
static ACTIVE_RATE: AtomicU32 = AtomicU32::new(48_000);
static ACTIVE_CH: AtomicU32 = AtomicU32::new(2);
/// Live non-bypass processors `(lifetime_token, sample_rate, channels)` so
/// `prepare_for` pre-allocates one instance per active track (including
/// crossfade pairs). Holding a second strong `Arc<()>` here guarantees that
/// dropping `Processor` on the audio thread only decrements strong count from
/// 2 to 1 (wait-free, no lock, and never deallocates on the audio thread);
/// final token deallocation happens off-thread when `retain` sweeps entries
/// whose `Arc::strong_count` dropped to 1.
static ACTIVE_SPECS: Mutex<Vec<(Arc<()>, u32, usize)>> = Mutex::new(Vec::new());

const MAX_POOLED_PER_KIND: usize = 4;

struct PreparedBank {
    wsola: Vec<(u32, usize, Wsola)>,
    pitch: Vec<(usize, PitchResampler)>,
    reverb: Vec<(u32, Freeverb)>,
}

static PREPARED: Mutex<PreparedBank> = Mutex::new(PreparedBank {
    wsola: Vec::new(),
    pitch: Vec::new(),
    reverb: Vec::new(),
});

/// Pre-allocates needed FX processors off the real-time audio thread for every
/// live processor whenever the user turns an effect on mid-song. Allocations
/// happen outside `PREPARED.lock()` so the audio thread's `try_lock()` only
/// ever sees a brief pointer pop.
fn prepare_for(p: Params) {
    let need_stretch = (p.stretch_ratio() - 1.0).abs() >= 1e-3;
    let need_pitch = (p.pitch_ratio() - 1.0).abs() >= 1e-3;
    let need_reverb = p.reverb_enabled && p.reverb_mix > 1e-4;
    if !need_stretch && !need_pitch && !need_reverb {
        return;
    }
    let mut specs: Vec<(u32, usize)> = {
        let mut active = ACTIVE_SPECS.lock().unwrap_or_else(|e| e.into_inner());
        active.retain(|(token, _, _)| Arc::strong_count(token) > 1);
        active.iter().map(|&(_, r, c)| (r, c)).collect()
    };
    if specs.is_empty() {
        specs.push((
            ACTIVE_RATE.load(Ordering::Relaxed).max(8_000),
            (ACTIVE_CH.load(Ordering::Relaxed) as usize).max(1),
        ));
    }
    specs.truncate(MAX_POOLED_PER_KIND);

    let (missing_wsola, missing_pitch, missing_reverb) = {
        let bank = PREPARED.lock().unwrap_or_else(|e| e.into_inner());
        let mut mw = Vec::new();
        let mut mp = Vec::new();
        let mut mr = Vec::new();
        if need_stretch {
            let mut have: Vec<(u32, usize)> = bank.wsola.iter().map(|(r, c, _)| (*r, *c)).collect();
            for &(r, c) in &specs {
                if let Some(pos) = have.iter().position(|x| *x == (r, c)) {
                    have.swap_remove(pos);
                } else {
                    mw.push((r, c));
                }
            }
        }
        if need_pitch {
            let mut have: Vec<usize> = bank.pitch.iter().map(|(c, _)| *c).collect();
            for &(_, c) in &specs {
                if let Some(pos) = have.iter().position(|x| *x == c) {
                    have.swap_remove(pos);
                } else {
                    mp.push(c);
                }
            }
        }
        if need_reverb {
            let mut have: Vec<u32> = bank.reverb.iter().map(|(r, _)| *r).collect();
            for &(r, _) in &specs {
                if let Some(pos) = have.iter().position(|x| *x == r) {
                    have.swap_remove(pos);
                } else {
                    mr.push(r);
                }
            }
        }
        (mw, mp, mr)
    };

    if missing_wsola.is_empty() && missing_pitch.is_empty() && missing_reverb.is_empty() {
        return;
    }

    let built_wsola: Vec<(u32, usize, Wsola)> =
        missing_wsola.into_iter().map(|(r, c)| (r, c, Wsola::new(r, c))).collect();
    let built_pitch: Vec<(usize, PitchResampler)> =
        missing_pitch.into_iter().map(|c| (c, PitchResampler::new(c))).collect();
    let built_reverb: Vec<(u32, Freeverb)> =
        missing_reverb.into_iter().map(|r| (r, Freeverb::new(r))).collect();

    let mut bank = PREPARED.lock().unwrap_or_else(|e| e.into_inner());
    for item in built_wsola {
        if bank.wsola.len() >= MAX_POOLED_PER_KIND {
            bank.wsola.remove(0);
        }
        bank.wsola.push(item);
    }
    for item in built_pitch {
        if bank.pitch.len() >= MAX_POOLED_PER_KIND {
            bank.pitch.remove(0);
        }
        bank.pitch.push(item);
    }
    for item in built_reverb {
        if bank.reverb.len() >= MAX_POOLED_PER_KIND {
            bank.reverb.remove(0);
        }
        bank.reverb.push(item);
    }
}

/// Applies immediately to every natively playing song.
pub fn set(params: Params) {
    let p = params.sanitized();
    prepare_for(p);
    let _w = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    // Re-check under WRITE so a Processor::new racing between prepare_for and
    // WRITE.lock() is guaranteed to have a prepared instance before GEN bumps.
    prepare_for(p);
    SPEED.store(p.speed.to_bits(), Ordering::Relaxed);
    PITCH_ST.store(p.pitch_st.to_bits(), Ordering::Relaxed);
    LINK_SPEED_PITCH.store(p.link_speed_pitch, Ordering::Relaxed);
    REVERB_ENABLED.store(p.reverb_enabled, Ordering::Relaxed);
    REVERB_MIX.store(p.reverb_mix.to_bits(), Ordering::Relaxed);
    GEN.fetch_add(1, Ordering::Release);
}

pub fn get() -> Params {
    let _w = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    load()
}

/// Lock-free read for the audio thread.
fn load() -> Params {
    let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    Params {
        speed: f(&SPEED),
        pitch_st: f(&PITCH_ST),
        link_speed_pitch: LINK_SPEED_PITCH.load(Ordering::Relaxed),
        reverb_enabled: REVERB_ENABLED.load(Ordering::Relaxed),
        reverb_mix: f(&REVERB_MIX),
    }
}

// ---------------------------------------------------------------------------
// WSOLA time-stretcher (operates on interleaved multichannel frames)
// ---------------------------------------------------------------------------

struct Wsola {
    ch: usize,
    win_len: usize,
    half_win: usize,
    seek_len: usize,
    /// Hann window of length `win_len`.
    window: Vec<f32>,
    /// FIFO of interleaved input samples.
    in_buf: Vec<f32>,
    /// Fractional input frame cursor.
    in_pos: f64,
    /// Last analysis frame's second half (for overlap-add with next frame).
    overlap: Vec<f32>,
    /// Ready interleaved output samples.
    out_buf: Vec<f32>,
    out_pos: usize,
    /// Scratch buffer for pulling one frame from upstream.
    pull_frame: Vec<f32>,
    primed: bool,
    eof: bool,
}

impl Wsola {
    fn new(rate: u32, channels: usize) -> Self {
        // ~40 ms analysis window, even length for clean 50% overlap.
        let win_len = (((rate as f32 * 0.040) as usize).clamp(256, 4096) / 2) * 2;
        let half_win = win_len / 2;
        let seek_len = ((rate as f32 * 0.012) as usize).clamp(32, half_win);
        let window: Vec<f32> = (0..win_len)
            .map(|i| {
                let x = std::f32::consts::PI * i as f32 / win_len as f32;
                let s = x.sin();
                s * s
            })
            .collect();
        Self {
            ch: channels,
            win_len,
            half_win,
            seek_len,
            window,
            // Worst-case input demand across the full 0.25..=4.0 stretch range:
            // on hop 2, `in_pos` can be up to `4 * half_win = 2 * win_len`,
            // so `need = in_pos + win_len + seek_len + 2 <= 3 * win_len + seek_len + 2`.
            in_buf: Vec::with_capacity((win_len * 3 + seek_len + 4) * channels),
            in_pos: 0.0,
            overlap: vec![0.0; half_win * channels],
            out_buf: Vec::with_capacity(half_win * channels),
            out_pos: 0,
            pull_frame: vec![0.0; channels],
            primed: false,
            eof: false,
        }
    }

    fn reset(&mut self) {
        self.in_buf.clear();
        self.in_pos = 0.0;
        self.overlap.fill(0.0);
        self.out_buf.clear();
        self.out_pos = 0;
        self.primed = false;
        self.eof = false;
    }

    fn in_frames(&self) -> usize {
        self.in_buf.len() / self.ch
    }

    fn fill_input(&mut self, needed_frames: usize, pull: &mut impl FnMut(&mut [f32]) -> bool) {
        while !self.eof && self.in_frames() < needed_frames {
            if pull(&mut self.pull_frame) {
                self.in_buf.extend_from_slice(&self.pull_frame);
            } else {
                self.eof = true;
            }
        }
    }

    /// Finds the frame offset in `nominal..=nominal+seek_len` whose first
    /// `half_win` frames correlate best with `self.overlap` (mono sum).
    fn best_offset(&self, nominal: usize) -> usize {
        let avail = self.in_frames();
        if avail <= nominal + self.win_len {
            return nominal.min(avail.saturating_sub(self.win_len));
        }
        let max_delta = self.seek_len.min(avail - nominal - self.win_len);
        if max_delta == 0 {
            return nominal;
        }
        let ch = self.ch;
        // Stride by 2 samples for fast correlation with negligible quality loss.
        let step = 2usize;
        let cmp_len = self.half_win;
        let mut best_off = nominal;
        let mut best_score = f32::NEG_INFINITY;

        for delta in (0..=max_delta).step_by(2) {
            let cand = nominal + delta;
            let mut dot = 0.0f32;
            let mut norm_a = 1e-9f32;
            let mut norm_b = 1e-9f32;
            let mut i = 0;
            while i < cmp_len {
                let mut a = 0.0f32;
                let mut b = 0.0f32;
                let o_base = i * ch;
                let c_base = (cand + i) * ch;
                for c in 0..ch {
                    a += self.overlap[o_base + c];
                    b += self.in_buf[c_base + c];
                }
                dot += a * b;
                norm_a += a * a;
                norm_b += b * b;
                i += step;
            }
            let score = dot / (norm_a * norm_b).sqrt();
            if score > best_score {
                best_score = score;
                best_off = cand;
            }
        }
        best_off
    }

    /// Produces the next time-stretched frame into `out`.
    /// `stretch > 1.0` plays faster (shorter); `stretch < 1.0` plays slower (longer).
    fn next_frame(
        &mut self,
        stretch: f32,
        out: &mut [f32],
        pull: &mut impl FnMut(&mut [f32]) -> bool,
    ) -> bool {
        let ch = self.ch;
        if self.out_pos + ch <= self.out_buf.len() {
            out[..ch].copy_from_slice(&self.out_buf[self.out_pos..self.out_pos + ch]);
            self.out_pos += ch;
            return true;
        }

        // Produce one `half_win` synthesis hop.
        let need = (self.in_pos as usize) + self.win_len + self.seek_len + 2;
        self.fill_input(need, pull);

        let avail = self.in_frames();
        if !self.primed {
            if avail == 0 {
                return false;
            }
            self.primed = true;
            let copy_frames = self.half_win.min(avail);
            self.out_buf.clear();
            self.out_buf.extend_from_slice(&self.in_buf[..copy_frames * ch]);
            self.out_pos = 0;
            self.overlap.fill(0.0);
            let tail_start = copy_frames.min(avail);
            let tail_avail = (avail - tail_start).min(self.half_win);
            if tail_avail > 0 {
                self.overlap[..tail_avail * ch]
                    .copy_from_slice(&self.in_buf[tail_start * ch..(tail_start + tail_avail) * ch]);
            }
            self.in_pos = (self.half_win as f64) * (stretch as f64);
            if self.out_pos + ch <= self.out_buf.len() {
                out[..ch].copy_from_slice(&self.out_buf[self.out_pos..self.out_pos + ch]);
                self.out_pos += ch;
                return true;
            }
            return false;
        }

        let nominal = self.in_pos as usize;
        if nominal + self.half_win >= avail {
            // Drain any remaining samples at EOF.
            if nominal < avail {
                let rem = avail - nominal;
                self.out_buf.clear();
                self.out_buf.extend_from_slice(&self.in_buf[nominal * ch..avail * ch]);
                self.in_buf.clear();
                self.in_pos = 0.0;
                self.out_pos = 0;
                if rem > 0 && self.out_pos + ch <= self.out_buf.len() {
                    out[..ch].copy_from_slice(&self.out_buf[self.out_pos..self.out_pos + ch]);
                    self.out_pos += ch;
                    return true;
                }
            }
            return false;
        }

        let best = if nominal + self.win_len <= avail {
            self.best_offset(nominal)
        } else {
            nominal
        };

        self.out_buf.clear();
        self.out_buf.resize(self.half_win * ch, 0.0);
        for i in 0..self.half_win {
            // Raised-cosine crossfade between `self.overlap` (fading out) and
            // `in_buf[best + i]` (fading in). `window[0..half_win]` rises 0 -> 1
            // and `window[half_win..win_len]` falls 1 -> 0 with sum == 1.
            let w_in = self.window[i];
            let w_out = self.window[self.half_win + i];
            let dst = i * ch;
            let src = (best + i) * ch;
            for c in 0..ch {
                let a = self.overlap[dst + c];
                let b = self.in_buf.get(src + c).copied().unwrap_or(0.0);
                self.out_buf[dst + c] = a * w_out + b * w_in;
            }
        }
        self.out_pos = 0;

        // Save second half of this chosen grain for the next overlap.
        let next_start = best + self.half_win;
        for i in 0..self.half_win {
            let dst = i * ch;
            let src = (next_start + i) * ch;
            for c in 0..ch {
                self.overlap[dst + c] = self.in_buf.get(src + c).copied().unwrap_or(0.0);
            }
        }

        self.in_pos += (self.half_win as f64) * (stretch as f64);

        // Trim consumed input prefix so `in_buf` stays small and bounded.
        let drop_frames = (self.in_pos as usize).min(avail);
        if drop_frames > 0 {
            self.in_buf.drain(..drop_frames * ch);
            self.in_pos -= drop_frames as f64;
        }

        if self.out_pos + ch <= self.out_buf.len() {
            out[..ch].copy_from_slice(&self.out_buf[self.out_pos..self.out_pos + ch]);
            self.out_pos += ch;
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Cubic Catmull-Rom variable-rate resampler (for pitch / vinyl varispeed)
// ---------------------------------------------------------------------------

struct PitchResampler {
    ch: usize,
    /// 4-frame sliding history (`hist[0]` oldest .. `hist[3]` newest).
    hist: [Vec<f32>; 4],
    t: f64,
    primed: bool,
    eof_tail: usize,
    eof: bool,
}

impl PitchResampler {
    fn new(channels: usize) -> Self {
        Self {
            ch: channels,
            hist: [
                vec![0.0; channels],
                vec![0.0; channels],
                vec![0.0; channels],
                vec![0.0; channels],
            ],
            t: 0.0,
            primed: false,
            eof_tail: 2,
            eof: false,
        }
    }

    fn reset(&mut self) {
        for h in &mut self.hist {
            h.fill(0.0);
        }
        self.t = 0.0;
        self.primed = false;
        self.eof_tail = 2;
        self.eof = false;
    }

    fn shift(&mut self, pull: &mut impl FnMut(&mut [f32]) -> bool) -> bool {
        self.hist.rotate_left(1);
        if !self.eof && pull(&mut self.hist[3]) {
            return true;
        }
        self.eof = true;
        self.hist[3].fill(0.0);
        if self.eof_tail == 0 {
            return false;
        }
        self.eof_tail -= 1;
        true
    }

    fn next_frame(
        &mut self,
        ratio: f32,
        out: &mut [f32],
        pull: &mut impl FnMut(&mut [f32]) -> bool,
    ) -> bool {
        if !self.primed {
            self.primed = true;
            // Prime with 2 frames so hist[1] is the first real sample.
            if !self.shift(pull) {
                return false;
            }
            self.shift(pull);
            self.shift(pull);
        }
        while self.t >= 1.0 {
            self.t -= 1.0;
            if !self.shift(pull) {
                return false;
            }
        }
        let t = self.t as f32;
        let t2 = t * t;
        let t3 = t2 * t;
        for c in 0..self.ch {
            let y0 = self.hist[0][c];
            let y1 = self.hist[1][c];
            let y2 = self.hist[2][c];
            let y3 = self.hist[3][c];
            // Catmull-Rom cubic spline.
            let a0 = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
            let a1 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let a2 = -0.5 * y0 + 0.5 * y2;
            let a3 = y1;
            out[c] = ((a0 * t3 + a1 * t2 + a2 * t) + a3).clamp(-2.0, 2.0);
        }
        self.t += ratio as f64;
        true
    }
}

// ---------------------------------------------------------------------------
// Stereo Freeverb (atmospheric ambient room reverb)
// ---------------------------------------------------------------------------

const COMB_TUNING: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNING: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0, filter_store: 0.0 }
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        let out = self.buf[self.idx];
        self.filter_store = out * damp2 + self.filter_store * damp1;
        // Flush denormals.
        if self.filter_store.abs() < 1e-20 {
            self.filter_store = 0.0;
        }
        self.buf[self.idx] = input + self.filter_store * feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.filter_store = 0.0;
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0 }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let bufout = self.buf[self.idx];
        let out = -input + bufout;
        self.buf[self.idx] = input + bufout * 0.5;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

struct Freeverb {
    combs_l: Vec<Comb>,
    combs_r: Vec<Comb>,
    allpasses_l: Vec<Allpass>,
    allpasses_r: Vec<Allpass>,
    wet: f32,
    glide: f32,
}

impl Freeverb {
    fn new(rate: u32) -> Self {
        let scale = rate.max(8_000) as f32 / 44_100.0;
        let scaled = |n: usize| ((n as f32 * scale).round() as usize).max(1);
        Self {
            combs_l: COMB_TUNING.iter().map(|&n| Comb::new(scaled(n))).collect(),
            combs_r: COMB_TUNING.iter().map(|&n| Comb::new(scaled(n + STEREO_SPREAD))).collect(),
            allpasses_l: ALLPASS_TUNING.iter().map(|&n| Allpass::new(scaled(n))).collect(),
            allpasses_r: ALLPASS_TUNING
                .iter()
                .map(|&n| Allpass::new(scaled(n + STEREO_SPREAD)))
                .collect(),
            wet: 0.0,
            glide: 1.0 - (-1.0 / (0.04 * rate.max(8_000) as f32)).exp(),
        }
    }

    fn clear(&mut self) {
        for c in &mut self.combs_l {
            c.clear();
        }
        for c in &mut self.combs_r {
            c.clear();
        }
        for a in &mut self.allpasses_l {
            a.clear();
        }
        for a in &mut self.allpasses_r {
            a.clear();
        }
    }

    fn process_frame(&mut self, frame: &mut [f32], target_wet: f32) {
        self.wet += (target_wet - self.wet) * self.glide;
        if target_wet <= 1e-4 && self.wet <= 1e-4 {
            if self.wet != 0.0 {
                self.wet = 0.0;
                self.clear();
            }
            return;
        }

        let (in_l, in_r) = match frame.len() {
            0 => return,
            1 => (frame[0], frame[0]),
            _ => (frame[0], frame[1]),
        };

        // Warm atmospheric tuning: spacious tail with soft high-frequency damping.
        let mono_in = (in_l + in_r) * 0.015;
        let feedback = 0.84;
        let damp1 = 0.28;
        let damp2 = 1.0 - damp1;

        let mut out_l = 0.0f32;
        let mut out_r = 0.0f32;
        for c in &mut self.combs_l {
            out_l += c.process(mono_in, feedback, damp1, damp2);
        }
        for c in &mut self.combs_r {
            out_r += c.process(mono_in, feedback, damp1, damp2);
        }
        for a in &mut self.allpasses_l {
            out_l = a.process(out_l);
        }
        for a in &mut self.allpasses_r {
            out_r = a.process(out_r);
        }

        // Gentle stereo cross-bleed + equal-ish dry/wet blend so levels stay balanced.
        let w = self.wet;
        let wet_gain = w * 0.95;
        let dry_gain = 1.0 - w * 0.35;
        let l = in_l * dry_gain + (out_l * 0.85 + out_r * 0.15) * wet_gain;
        let r = in_r * dry_gain + (out_r * 0.85 + out_l * 0.15) * wet_gain;

        if frame.len() == 1 {
            frame[0] = (l + r) * 0.5;
        } else {
            frame[0] = l;
            frame[1] = r;
        }
    }
}

// ---------------------------------------------------------------------------
// Per-track FX processor (wraps WSOLA + PitchResampler + Freeverb)
// ---------------------------------------------------------------------------

pub struct Processor {
    /// Lifetime marker paired with a second strong `Arc<()>` in `ACTIVE_SPECS`
    /// so retired processors are swept off-thread without locking or freeing
    /// the token on the audio thread.
    _alive: Option<Arc<()>>,
    rate: u32,
    channels: usize,
    gen: u32,
    params: Params,
    check: u32,
    bypass: bool,
    // Lazily populated from off-thread pre-allocations so default playback pays zero heap overhead.
    wsola: Option<Wsola>,
    pitch: Option<PitchResampler>,
    reverb: Option<Freeverb>,
    /// Track whether WSOLA or PitchResampler was active on the previous frame
    /// so we cleanly reset stale buffers when transitioning on/off.
    was_stretching: bool,
    was_pitching: bool,
}

impl Processor {
    pub fn bypass(channels: usize) -> Self {
        Self {
            _alive: None,
            rate: 48_000,
            channels: channels.max(1),
            gen: u32::MAX,
            params: Params::default(),
            check: 0,
            bypass: true,
            wsola: None,
            pitch: None,
            reverb: None,
            was_stretching: false,
            was_pitching: false,
        }
    }

    pub fn new(rate: u32, channels: usize) -> Self {
        let ch = channels.max(1);
        let eff_rate = rate.max(8_000);
        let alive = Arc::new(());
        let reg_token = Arc::clone(&alive);
        let mut p = Self {
            _alive: Some(alive),
            rate: eff_rate,
            channels: ch,
            gen: u32::MAX,
            params: Params::default(),
            check: 0,
            bypass: false,
            wsola: None,
            pitch: None,
            reverb: None,
            was_stretching: false,
            was_pitching: false,
        };
        {
            // Coordinate registration and initial params read with `fx::set`
            // under WRITE (never acquired by the audio callback) so a concurrent
            // `fx::set` can never miss this processor.
            let _w = WRITE.lock().unwrap_or_else(|e| e.into_inner());
            ACTIVE_RATE.store(eff_rate, Ordering::Relaxed);
            ACTIVE_CH.store(ch as u32, Ordering::Relaxed);
            if let Ok(mut active) = ACTIVE_SPECS.lock() {
                active.retain(|(token, _, _)| Arc::strong_count(token) > 1);
                active.push((reg_token, eff_rate, ch));
            }
            p.refresh();
        }
        // If effects are already enabled at track open, allocate here off the
        // audio callback thread; when neutral (default), stay zero-allocation.
        if (p.params.stretch_ratio() - 1.0).abs() >= 1e-3 {
            p.wsola = Some(Wsola::new(eff_rate, ch));
        }
        if (p.params.pitch_ratio() - 1.0).abs() >= 1e-3 {
            p.pitch = Some(PitchResampler::new(ch));
        }
        if p.params.reverb_enabled && p.params.reverb_mix > 1e-4 {
            p.reverb = Some(Freeverb::new(eff_rate));
        }
        p
    }

    fn try_take_wsola(rate: u32, ch: usize) -> Option<Wsola> {
        let mut bank = PREPARED.try_lock().ok()?;
        let pos = bank.wsola.iter().position(|(r, c, _)| *r == rate && *c == ch)?;
        Some(bank.wsola.swap_remove(pos).2)
    }

    fn try_take_pitch(ch: usize) -> Option<PitchResampler> {
        let mut bank = PREPARED.try_lock().ok()?;
        let pos = bank.pitch.iter().position(|(c, _)| *c == ch)?;
        Some(bank.pitch.swap_remove(pos).1)
    }

    fn try_take_reverb(rate: u32) -> Option<Freeverb> {
        let mut bank = PREPARED.try_lock().ok()?;
        let pos = bank.reverb.iter().position(|(r, _)| *r == rate)?;
        Some(bank.reverb.swap_remove(pos).1)
    }

    fn refresh(&mut self) {
        if self.bypass {
            return;
        }
        let gen = GEN.load(Ordering::Acquire);
        if gen == self.gen {
            return;
        }
        self.gen = gen;
        self.params = load();
    }

    /// Resets internal delay/overlap buffers (e.g. after a seek).
    pub fn reset(&mut self) {
        if let Some(w) = self.wsola.as_mut() {
            w.reset();
        }
        if let Some(p) = self.pitch.as_mut() {
            p.reset();
        }
        if let Some(r) = self.reverb.as_mut() {
            r.clear();
        }
        self.was_stretching = false;
        self.was_pitching = false;
    }

    /// Pulls upstream frames as needed and writes the next processed output
    /// frame (`channels` samples) into `out`. Returns `false` at end of song.
    pub fn next_frame(
        &mut self,
        out: &mut [f32],
        mut pull: impl FnMut(&mut [f32]) -> bool,
    ) -> bool {
        if self.bypass {
            return pull(out);
        }
        self.check = self.check.wrapping_add(1);
        if self.check & 255 == 0 {
            self.refresh();
        }

        let pitch_ratio = self.params.pitch_ratio();
        let stretch_ratio = self.params.stretch_ratio();
        let do_stretch = (stretch_ratio - 1.0).abs() >= 1e-3;
        let do_pitch = (pitch_ratio - 1.0).abs() >= 1e-3;

        if do_stretch != self.was_stretching {
            if let Some(w) = self.wsola.as_mut() {
                w.reset();
            }
            self.was_stretching = do_stretch;
        }
        if do_pitch != self.was_pitching {
            if let Some(p) = self.pitch.as_mut() {
                p.reset();
            }
            self.was_pitching = do_pitch;
        }

        let rate = self.rate;
        let channels = self.channels;
        // Never allocate on the real-time audio callback: only activate an
        // effect once its pre-allocated instance is ready in `PREPARED`.
        if do_stretch && self.wsola.is_none() {
            self.wsola = Self::try_take_wsola(rate, channels);
        }
        if do_pitch && self.pitch.is_none() {
            self.pitch = Self::try_take_pitch(channels);
        }
        let ok = match (
            do_pitch.then(|| self.pitch.as_mut()).flatten(),
            do_stretch.then(|| self.wsola.as_mut()).flatten(),
        ) {
            (None, None) => pull(out),
            (Some(pitch), None) => pitch.next_frame(pitch_ratio, out, &mut pull),
            (None, Some(wsola)) => wsola.next_frame(stretch_ratio, out, &mut pull),
            (Some(pitch), Some(wsola)) => pitch.next_frame(pitch_ratio, out, &mut |f| {
                wsola.next_frame(stretch_ratio, f, &mut pull)
            }),
        };

        if !ok {
            return false;
        }

        let target_wet = if self.params.reverb_enabled {
            self.params.reverb_mix
        } else {
            0.0
        };
        if target_wet > 1e-4 {
            if self.reverb.is_none() {
                self.reverb = Self::try_take_reverb(rate);
            }
            if let Some(rev) = self.reverb.as_mut() {
                rev.process_frame(&mut out[..channels], target_wet);
            }
        } else if let Some(rev) = self.reverb.as_mut() {
            if rev.wet > 1e-4 {
                rev.process_frame(&mut out[..channels], 0.0);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_frames(n: usize, freq: f32, rate: f32) -> Vec<[f32; 2]> {
        (0..n)
            .map(|i| {
                let v = (std::f32::consts::TAU * freq * i as f32 / rate).sin() * 0.5;
                [v, v]
            })
            .collect()
    }

    #[test]
    fn bypass_is_bit_exact() {
        let p = Params {
            speed: f32::NAN,
            pitch_st: 99.0,
            link_speed_pitch: false,
            reverb_enabled: true,
            reverb_mix: -5.0,
        }
        .sanitized();
        assert_eq!(p.speed, 1.0);
        assert_eq!(p.pitch_st, MAX_PITCH_ST);
        assert_eq!(p.reverb_mix, 0.0);

        let input = sine_frames(1000, 440.0, 48_000.0);
        let mut proc = Processor::bypass(2);
        let mut idx = 0usize;
        let mut out = [0.0f32; 2];
        let mut count = 0usize;
        while proc.next_frame(&mut out, |f| {
            if idx < input.len() {
                f[0] = input[idx][0];
                f[1] = input[idx][1];
                idx += 1;
                true
            } else {
                false
            }
        }) {
            assert_eq!(out, input[count]);
            count += 1;
        }
        assert_eq!(count, input.len());
    }

    #[test]
    fn speed_scaling_linked_and_unlinked() {
        for (link, n_in, tol) in [(true, 24_000, 64), (false, 48_000, 2500)] {
            let input = sine_frames(n_in, 440.0, 48_000.0);
            let mut proc = Processor::new(48_000, 2);
            proc.params = Params {
                speed: 1.25,
                pitch_st: 0.0,
                link_speed_pitch: link,
                reverb_enabled: false,
                reverb_mix: 0.0,
            };
            // Match a live speed change. The callback never allocates DSP
            // buffers and otherwise stays at normal speed.
            prepare_for(proc.params);
            proc.gen = GEN.load(Ordering::Relaxed);
            let mut idx = 0usize;
            let mut out = [0.0f32; 2];
            let mut count = 0usize;
            while proc.next_frame(&mut out, |f| {
                if idx < input.len() {
                    f[0] = input[idx][0];
                    f[1] = input[idx][1];
                    idx += 1;
                    true
                } else {
                    false
                }
            }) {
                assert!(out[0].is_finite() && out[1].is_finite());
                count += 1;
            }
            let expected = (input.len() as f32 / 1.25) as isize;
            assert!((count as isize - expected).abs() < tol, "link={link}: got {count}, expected ~{expected}");
        }
    }

    #[test]
    fn reverb_produces_ambient_tail() {
        let mut rv = Freeverb::new(48_000);
        let mut frame = [1.0f32, 1.0];
        rv.process_frame(&mut frame, 0.5);
        // Feed silence for a while after the impulse and verify reverb energy appears.
        let mut energy = 0.0f32;
        for _ in 0..4000 {
            let mut z = [0.0f32, 0.0];
            rv.process_frame(&mut z, 0.5);
            energy += z[0] * z[0] + z[1] * z[1];
        }
        assert!(energy > 1e-4, "expected reverb tail energy, got {energy}");
    }
}

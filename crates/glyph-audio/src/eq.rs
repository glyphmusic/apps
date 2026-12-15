//! 10-band graphic equalizer for natively decoded songs (biquads: low shelf,
//! eight peaking bands, high shelf), plus a bass shelf and a headroom cut
//! before it. Settings are global and apply live; each song's processor
//! picks up changes within a few milliseconds.
//!
//! Boosts need room below the top. A song that volume levelling turned down
//! already has that room ([`Equalizer::set_room`]), so the equalizer only
//! turns the whole song down by what is still missing, so boosted peaks end
//! right at the top and the limiter after it has (almost) nothing to do.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Band centre frequencies (Hz).
pub const BANDS: [f32; 10] = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// Gain range per band (dB).
pub const MAX_DB: f32 = 12.0;

// The audio thread never waits for the UI: settings are plain atomics (f32
// stored as bits), published by bumping `GEN` (Release) after the values.
// A reader racing a second write may see a mix for one block; that write's
// own `GEN` bump makes it refresh again right after.
static ENABLED: AtomicBool = AtomicBool::new(false);
static GEN: AtomicU32 = AtomicU32::new(0);
static GAINS: [AtomicU32; 10] = [const { AtomicU32::new(0) }; 10];
/// Bass shelf gain and extra headroom (dB).
static BASS: AtomicU32 = AtomicU32::new(0);
static HEADROOM: AtomicU32 = AtomicU32::new(0);

fn load_f32(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}
/// Corner of the bass shelf (Hz).
pub const BASS_HZ: f32 = 90.0;

/// Applies immediately to everything playing.
pub fn set(enabled: bool, gains: [f32; 10]) {
    for (slot, g) in GAINS.iter().zip(gains) {
        let g = if g.is_finite() { g.clamp(-MAX_DB, MAX_DB) } else { 0.0 };
        slot.store(g.to_bits(), Ordering::Relaxed);
    }
    ENABLED.store(enabled, Ordering::Relaxed);
    GEN.fetch_add(1, Ordering::Release);
}

/// Bass shelf (-12 ..= 12 dB) and headroom taken off before the equalizer
/// (0 ..= 12 dB). Both only act while the equalizer is on.
pub fn set_extras(bass_db: f32, headroom_db: f32) {
    let clean = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
    BASS.store(clean(bass_db, -MAX_DB, MAX_DB).to_bits(), Ordering::Relaxed);
    HEADROOM.store(clean(headroom_db, 0.0, MAX_DB).to_bits(), Ordering::Relaxed);
    GEN.fetch_add(1, Ordering::Release);
}

#[derive(Clone, Copy, Default)]
struct Coef {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

#[derive(Clone, Copy, Default)]
struct St {
    z1: f32,
    z2: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    LowShelf,
    Peak,
    HighShelf,
}

fn design(kind: Kind, f: f32, gain_db: f32, rate: f32) -> Coef {
    let a = 10f32.powf(gain_db / 40.0);
    let w0 = 2.0 * std::f32::consts::PI * f / rate;
    let (s, c) = w0.sin_cos();
    let (b0, b1, b2, a0, a1, a2) = match kind {
        Kind::Peak => {
            let alpha = s / (2.0 * 1.1);
            (1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a)
        }
        Kind::LowShelf => {
            let alpha = s / 2.0 * std::f32::consts::SQRT_2;
            let k = 2.0 * a.sqrt() * alpha;
            (
                a * ((a + 1.0) - (a - 1.0) * c + k),
                2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                a * ((a + 1.0) - (a - 1.0) * c - k),
                (a + 1.0) + (a - 1.0) * c + k,
                -2.0 * ((a - 1.0) + (a + 1.0) * c),
                (a + 1.0) + (a - 1.0) * c - k,
            )
        }
        Kind::HighShelf => {
            let alpha = s / 2.0 * std::f32::consts::SQRT_2;
            let k = 2.0 * a.sqrt() * alpha;
            (
                a * ((a + 1.0) + (a - 1.0) * c + k),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                a * ((a + 1.0) + (a - 1.0) * c - k),
                (a + 1.0) - (a - 1.0) * c + k,
                2.0 * ((a - 1.0) - (a + 1.0) * c),
                (a + 1.0) - (a - 1.0) * c - k,
            )
        }
    };
    Coef { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
}

/// Highest gain of the filter chain over 20 Hz .. 20 kHz (dB, at least 0).
fn curve_max_db(coefs: &[Coef], rate: f32) -> f32 {
    let mut max = 0f32;
    for i in 0..=160 {
        let f = 20.0 * 1000f32.powf(i as f32 / 160.0);
        if f >= rate * 0.5 {
            break;
        }
        let w = 2.0 * std::f32::consts::PI * f / rate;
        let (c1, s1, c2, s2) = (w.cos(), -w.sin(), (2.0 * w).cos(), -(2.0 * w).sin());
        let mut g = 1f32;
        for k in coefs {
            let (nr, ni) = (k.b0 + k.b1 * c1 + k.b2 * c2, k.b1 * s1 + k.b2 * s2);
            let (dr, di) = (1.0 + k.a1 * c1 + k.a2 * c2, k.a1 * s1 + k.a2 * s2);
            g *= ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-12)).sqrt();
        }
        max = max.max(20.0 * g.max(1e-9).log10());
    }
    max
}

/// Per-song filter state (one set of biquads per channel).
pub struct Equalizer {
    rate: f32,
    channels: usize,
    ch: usize,
    gen: u32,
    on: bool,
    /// Gain before the filters (moves smoothly to `want`).
    pre: f32,
    want: f32,
    /// Per-sample step of `pre` towards `want`.
    glide: f32,
    /// Room the boosts need (dB, the biggest boost).
    need_db: f32,
    /// What the user takes off on top (dB).
    extra_db: f32,
    /// Room the song has below the top before the equalizer (dB).
    room_db: f32,
    started: bool,
    coefs: Vec<Coef>,
    state: Vec<St>,
    check: u32,
    bypass: bool,
}

impl Equalizer {
    /// Never filters (tests of the decode path).
    pub fn bypass() -> Self {
        Self { bypass: true, ..Self::new(48_000, 2) }
    }

    pub fn new(rate: u32, channels: u16) -> Self {
        let mut e = Self {
            rate: rate.max(1) as f32,
            channels: channels.max(1) as usize,
            ch: 0,
            gen: u32::MAX,
            on: false,
            pre: 1.0,
            want: 1.0,
            glide: 1.0 - (-1.0 / (0.08 * rate.max(1) as f32 * channels.max(1) as f32)).exp(),
            need_db: 0.0,
            extra_db: 0.0,
            room_db: 0.0,
            started: false,
            coefs: Vec::new(),
            state: Vec::new(),
            check: 0,
            bypass: false,
        };
        e.refresh();
        e
    }

    fn refresh(&mut self) {
        let gen = GEN.load(Ordering::Acquire);
        if gen == self.gen {
            return;
        }
        self.gen = gen;
        self.on = ENABLED.load(Ordering::Relaxed);
        let gains: [f32; 10] = std::array::from_fn(|i| load_f32(&GAINS[i]));
        let (bass, headroom) = (load_f32(&BASS), load_f32(&HEADROOM));
        self.coefs.clear();
        self.need_db = 0.0;
        self.extra_db = 0.0;
        if self.on {
            for (i, (&f, &g)) in BANDS.iter().zip(gains.iter()).enumerate() {
                if g.abs() < 0.05 || f >= self.rate * 0.45 {
                    continue;
                }
                let kind = match i {
                    0 => Kind::LowShelf,
                    9 => Kind::HighShelf,
                    _ => Kind::Peak,
                };
                self.coefs.push(design(kind, f, g, self.rate));
            }
            if bass.abs() >= 0.05 {
                self.coefs.push(design(Kind::LowShelf, BASS_HZ, bass, self.rate));
            }
            // Room for boosts (the limiter after this catches the rest),
            // plus what the user takes off on top.
            // A boost can lift the loudest peak by its full amount (a bass
            // shelf lifts every kick), and neighbouring bands add up: the
            // room is the highest point of the whole curve. Asking for less
            // made the limiter duck each kick, which sounded flat and pumping.
            self.need_db = curve_max_db(&self.coefs, self.rate);
            self.extra_db = headroom;
        }
        if self.coefs.is_empty() && self.extra_db < 0.05 {
            self.on = false;
        }
        self.aim();
        let n = self.coefs.len() * self.channels;
        if self.state.len() != n {
            self.state = vec![St::default(); n];
        }
    }

    /// How far the song already sits below the top before the equalizer
    /// (dB, from volume levelling). Boosts use that room first; only what
    /// is missing is taken off the whole song.
    #[inline]
    pub fn set_room(&mut self, db: f32) {
        self.room_db = if db.is_finite() { db.clamp(0.0, 24.0) } else { 0.0 };
    }

    /// The gain before the filters for the current settings and room.
    fn aim(&mut self) {
        let cut = (self.need_db - self.room_db).max(0.0) + self.extra_db;
        self.want = if self.on { 10f32.powf(-cut / 20.0) } else { 1.0 };
    }

    /// One interleaved sample in, filtered sample out.
    #[inline]
    pub fn process(&mut self, s: f32) -> f32 {
        if self.bypass {
            return s;
        }
        self.check = self.check.wrapping_add(1);
        if !self.started || self.check % 512 == 0 {
            self.refresh();
            self.aim();
            if !self.started {
                // A new song starts right at its gain, no slide.
                self.started = true;
                self.pre = self.want;
            }
        }
        let ch = self.ch;
        self.ch = (self.ch + 1) % self.channels;
        if !self.on {
            self.pre = 1.0;
            return s;
        }
        if self.pre != self.want {
            let d = self.want - self.pre;
            self.pre = if d.abs() < 1e-5 { self.want } else { self.pre + d * self.glide };
        }
        let mut x = s * self.pre;
        let nb = self.coefs.len();
        for b in 0..nb {
            let c = self.coefs[b];
            let st = &mut self.state[ch * nb + b];
            // Transposed direct form II.
            let y = c.b0 * x + st.z1;
            st.z1 = c.b1 * x - c.a1 * y + st.z2;
            st.z2 = c.b2 * x - c.a2 * y;
            x = y;
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms_through(f: f32, gains: [f32; 10]) -> f32 {
        set(true, gains);
        let rate = 48_000.0;
        let mut e = Equalizer::new(48_000, 1);
        let mut acc = 0.0f64;
        let n = 48_000;
        for i in 0..n {
            let s = (2.0 * std::f32::consts::PI * f * i as f32 / rate).sin() * 0.25;
            let y = e.process(s);
            if i > n / 2 {
                acc += (y * y) as f64;
            }
        }
        ((acc / (n / 2) as f64).sqrt() / (0.25 / std::f64::consts::SQRT_2)) as f32
    }

    #[test]
    fn bands_boost_and_cut_where_they_should() {
        // One test: the settings are global (shared with the loudness tests).
        let _g = crate::loudness::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let flat = rms_through(1000.0, [0.0; 10]);
        assert!((flat - 1.0).abs() < 0.02, "flat changed the level: {flat}");
        let mut g = [0.0; 10];
        g[5] = 9.0; // 1 kHz up
        let boosted = rms_through(1000.0, g);
        let other = rms_through(125.0, g);
        assert!(boosted > other * 1.8, "1k {boosted} vs 125 Hz {other}");
        let mut cut = [0.0; 10];
        cut[2] = -12.0;
        assert!(rms_through(125.0, cut) < 0.4);
        // Bass shelf lifts the lows, not the highs; headroom lowers all.
        set_extras(9.0, 0.0);
        let low = rms_through(50.0, [0.0; 10]);
        let high = rms_through(4000.0, [0.0; 10]);
        assert!(low > high * 1.5, "bass {low} vs 4k {high}");
        set_extras(0.0, 6.0);
        let quiet = rms_through(1000.0, [0.0; 10]);
        assert!((quiet - 0.5).abs() < 0.03, "6 dB headroom gave {quiet}");
        set_extras(0.0, 0.0);
        set(false, [0.0; 10]);

        // Neighbouring bands add up past the biggest single band.
        let g = [6.0, 5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let coefs: Vec<Coef> = BANDS.iter().zip(g).enumerate().filter(|(_, (_, g))| *g != 0.0)
            .map(|(i, (&f, g))| design(if i == 0 { Kind::LowShelf } else { Kind::Peak }, f, g, 48_000.0)).collect();
        let m = curve_max_db(&coefs, 48_000.0);
        assert!((6.4..7.2).contains(&m), "{m}");
        assert_eq!(curve_max_db(&[], 48_000.0), 0.0);
    }
}

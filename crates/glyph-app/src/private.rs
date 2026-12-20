//! Private listening: for a while, or for the next song (a search and the
//! song picked from it), nothing is remembered. No statistics, no taste
//! learning, no "recently played", no search history, no community charts.
//! Only on this device and not saved: a restart ends it.

use glyph_core::dedupe::track_key;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::sync::Mutex;

use crate::controller::Core;

enum Once {
    Off,
    /// Set, but the private song has not started yet.
    Armed,
    /// This song is the private one; the next other song ends it.
    Song(String),
}

struct State {
    /// Unix seconds; 0 = no timed private listening.
    until: u64,
    /// Private listening stays active until the user turns it off.
    indefinite: bool,
    once: Once,
    /// The private song that just ended: feedback about it that arrives
    /// late (search picks) must still stay private.
    last: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State { until: 0, indefinite: false, once: Once::Off, last: None });

fn now() -> u64 {
    glyph_core::paths::now_unix()
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `mins` minutes, indefinitely (`indefinite`), the next song (`next_song`), or off.
pub fn set(mins: Option<u32>, next_song: bool, indefinite: bool) {
    let mut s = lock();
    s.until = mins.filter(|m| *m > 0).map(|m| now() + m as u64 * 60).unwrap_or(0);
    s.indefinite = indefinite;
    s.once = if next_song { Once::Armed } else { Once::Off };
    s.last = None;
}

/// Private listening is on right now (searches are not saved).
pub fn active() -> bool {
    let s = lock();
    s.indefinite || s.until > now() || !matches!(s.once, Once::Off)
}

/// False while this song is played privately: it must not count anywhere.
pub fn counts(track: &Track) -> bool {
    let s = lock();
    if s.indefinite || s.until > now() {
        return false;
    }
    !matches!(&s.once, Once::Song(k) if *k == track_key(track))
}

/// Like [`counts`], but also false for the private song that just ended.
pub fn counts_late(track: &Track) -> bool {
    counts(track) && lock().last.as_deref() != Some(track_key(track).as_str())
}

/// Hook: a song starts. "Next song" turns into this song; a different song
/// after the private one ends it (the UI hears it through the `private` event).
pub fn on_track_start(core: &Core, track: &Track) {
    let ended = {
        let mut s = lock();
        let key = track_key(track);
        match &s.once {
            Once::Armed => {
                s.once = Once::Song(key);
                false
            }
            Once::Song(k) if *k != key => {
                s.last = Some(k.clone());
                s.once = Once::Off;
                s.until <= now()
            }
            _ => false,
        }
    };
    if ended {
        core.emit("private", json!({ "active": false }));
    }
}

pub fn status() -> Value {
    let s = lock();
    let left = s.until.saturating_sub(now());
    json!({
        "active": s.indefinite || left > 0 || !matches!(s.once, Once::Off),
        "remaining_s": (left > 0).then_some(left),
        "next_song": !matches!(s.once, Once::Off),
        "indefinite": s.indefinite,
    })
}

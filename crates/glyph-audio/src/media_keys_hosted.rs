//! Media keys on phones. Same API as the desktop `MediaKeys` (souvlaki); the
//! native app shell registers a [`NowPlayingSink`] (notification + lock screen)
//! and feeds button presses back through [`push_event`].

use crate::MediaKeyEvent;
use anyhow::Result;
use glyph_protocol::Track;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What the shell shows.
pub struct NowPlaying<'a> {
    /// `None`: nothing loaded.
    pub track: Option<&'a Track>,
    pub playing: bool,
    pub buffering: bool,
    pub position: Duration,
    /// Cached cover file (the notification's artwork).
    pub cover: Option<&'a Path>,
    /// The song is in Liked Songs (the add button shows a check).
    pub liked: bool,
    /// A network device plays at this volume (0..=100): the volume keys
    /// set it and send [`MediaKeyEvent::Volume`]. `None`: playing here.
    pub remote_volume: Option<u8>,
}

pub type NowPlayingSink = Box<dyn Fn(&NowPlaying<'_>) + Send>;

static SINK: Mutex<Option<NowPlayingSink>> = Mutex::new(None);
static EVENTS: Mutex<Option<flume::Sender<MediaKeyEvent>>> = Mutex::new(None);
static BEFORE_OUTPUT: Mutex<Option<fn()>> = Mutex::new(None);

/// Called once by the iOS shell: `hook` runs on the audio thread right before
/// an output opens, so the audio session is active only when Glyph plays.
pub fn set_before_output(hook: fn()) {
    *BEFORE_OUTPUT.lock().unwrap() = Some(hook);
}

#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) fn before_output() {
    let hook = *BEFORE_OUTPUT.lock().unwrap();
    if let Some(hook) = hook {
        hook();
    }
}

/// Called once by the app shell.
pub fn set_now_playing_sink(sink: NowPlayingSink) {
    *SINK.lock().unwrap() = Some(sink);
}

/// A media button from the shell (notification, lock screen, headset).
pub fn push_event(ev: MediaKeyEvent) {
    if let Some(tx) = EVENTS.lock().unwrap().as_ref() {
        let _ = tx.send(ev);
    }
}

#[derive(Default)]
struct Shown {
    track: Option<Track>,
    playing: bool,
    buffering: bool,
    position: Duration,
    latest_position: Duration,
    sent_at: Option<Instant>,
    cover: Option<PathBuf>,
    liked: bool,
    remote_volume: Option<u8>,
}

pub struct MediaKeys {
    events: flume::Receiver<MediaKeyEvent>,
    /// Last state handed to the shell; `set_artwork` resends it.
    shown: Mutex<Shown>,
}

impl MediaKeys {
    pub fn new(_hwnd: Option<*mut c_void>) -> Result<Self> {
        let (tx, events) = flume::unbounded();
        *EVENTS.lock().unwrap() = Some(tx);
        Ok(Self { events, shown: Mutex::default() })
    }

    pub fn events(&self) -> flume::Receiver<MediaKeyEvent> {
        self.events.clone()
    }

    pub fn set_now_playing(&self, track: Option<&Track>, playing: bool, position: Duration) {
        self.set_playback_state(track, playing, false, position);
    }

    /// Keep background playback alive while loading without claiming audio is playing.
    pub fn set_playback_state(&self, track: Option<&Track>, playing: bool, buffering: bool, position: Duration) {
        let mut shown = self.shown.lock().unwrap();
        let now = Instant::now();
        shown.latest_position = position;
        let same_core = shown.track.as_ref() == track
            && shown.playing == playing
            && shown.buffering == buffering;
        if same_core {
            if let Some(at) = shown.sent_at {
                if playing && !buffering {
                    // Android/iOS media sessions extrapolate the seekbar at 1.0x speed:
                    // only resync on seeks/drifts (> 1.5 s) or once per minute instead of
                    // waking SystemUI via Binder IPC every 5 s.
                    let elapsed = now.saturating_duration_since(at);
                    let expected = shown.position + elapsed;
                    if position.abs_diff(expected) < Duration::from_millis(1500)
                        && elapsed < Duration::from_secs(60)
                    {
                        return;
                    }
                } else if position.abs_diff(shown.position) < Duration::from_secs(1) {
                    return;
                }
            }
        }
        if shown.track.as_ref() != track {
            shown.cover = None;
        }
        shown.track = track.cloned();
        shown.playing = playing;
        shown.buffering = buffering;
        shown.position = position;
        shown.sent_at = Some(now);
        send(&shown);
    }

    /// Cover file and like state of the current song; sent when they change.
    pub fn set_artwork(&self, cover: Option<&Path>, liked: bool) {
        let mut shown = self.shown.lock().unwrap();
        if shown.cover.as_deref() == cover && shown.liked == liked {
            return;
        }
        shown.cover = cover.map(Path::to_path_buf);
        shown.liked = liked;
        if shown.track.is_some() {
            shown.position = shown.latest_position;
            shown.sent_at = Some(Instant::now());
            send(&shown);
        }
    }

    /// Volume of the network device playing now (`None`: this phone plays).
    pub fn set_remote_volume(&self, volume: Option<u8>) {
        let mut shown = self.shown.lock().unwrap();
        if shown.remote_volume == volume {
            return;
        }
        shown.remote_volume = volume;
        shown.position = shown.latest_position;
        shown.sent_at = Some(Instant::now());
        send(&shown);
    }
}

fn send(shown: &Shown) {
    if let Some(sink) = SINK.lock().unwrap().as_ref() {
        sink(&NowPlaying {
            track: shown.track.as_ref(),
            playing: shown.playing,
            buffering: shown.buffering,
            position: shown.position,
            cover: shown.cover.as_deref(),
            liked: shown.liked,
            remote_volume: shown.remote_volume,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_state_coalesces_drift_and_publishes_transitions_and_seeks() {
        let events = std::sync::Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        set_now_playing_sink(Box::new(move |now| {
            captured.lock().unwrap().push((now.playing, now.buffering, now.position));
        }));
        let keys = MediaKeys::new(None).unwrap();
        keys.set_playback_state(None, false, true, Duration::ZERO);
        keys.set_playback_state(None, false, true, Duration::from_millis(100));
        keys.set_playback_state(None, true, false, Duration::from_millis(200));
        // Small drift under 1.5 s while playing does not emit another IPC update.
        keys.set_playback_state(None, true, false, Duration::from_millis(700));
        // A user seek (> 1.5 s jump) publishes immediately.
        keys.set_playback_state(None, true, false, Duration::from_secs(42));
        keys.set_playback_state(None, false, false, Duration::from_secs(42));
        assert_eq!(
            *events.lock().unwrap(),
            [
                (false, true, Duration::ZERO),
                (true, false, Duration::from_millis(200)),
                (true, false, Duration::from_secs(42)),
                (false, false, Duration::from_secs(42)),
            ]
        );
        *SINK.lock().unwrap() = None;
    }
}

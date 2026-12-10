//! Account-scoped remote playback. Presence and commands expire on the server.
use crate::{Device, Track};
use serde::{Deserialize, Serialize};

/// Maximum upcoming tracks synced per device in [`State::upcoming`].
/// Keeps live WebSocket reports and Durable Object storage compact.
pub const MAX_SYNC_UPCOMING: usize = 50;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub acknowledgements: bool,
    /// Whether this app accepts direct `Live::Command` frames over `/v1/devices/playback/live`.
    #[serde(default)]
    pub live_commands: bool,
    pub track: Option<Track>,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub volume: f32,
    /// Whether this app can accept playback commands (disabled during a jam).
    pub available: bool,
    /// Upcoming tracks in this device's queue (capped at [`MAX_SYNC_UPCOMING`]).
    #[serde(default)]
    pub upcoming: Vec<Track>,
    /// How many tracks at the start of `upcoming` were manually queued ("Up next").
    #[serde(default)]
    pub manual_len: usize,
    /// Name of the playlist, album, or source currently playing, if any.
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub shuffle: bool,
    /// `"off"`, `"all"`, or `"one"`.
    #[serde(default)]
    pub repeat: String,
    /// The Jam this app is in, so a desktop that relays this device to
    /// Discord can show it as a party (and a Join button when `join_url`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jam: Option<JamParty>,
    /// Active real-time playback effects (speed, pitch, reverb), omitted when neutral.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_fx: Option<AudioFx>,
}

/// Real-time playback effects active on a device (speed, pitch, reverb).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioFx {
    pub speed: f32,
    pub pitch_st: f32,
    pub link_speed_pitch: bool,
    pub reverb_enabled: bool,
    pub reverb_mix: f32,
}

impl Default for AudioFx {
    fn default() -> Self {
        Self {
            speed: 1.0,
            pitch_st: 0.0,
            link_speed_pitch: true,
            reverb_enabled: false,
            reverb_mix: 0.0,
        }
    }
}

impl AudioFx {
    pub fn is_valid(&self) -> bool {
        self.speed.is_finite()
            && (0.5..=2.0).contains(&self.speed)
            && self.pitch_st.is_finite()
            && (-12.0..=12.0).contains(&self.pitch_st)
            && self.reverb_mix.is_finite()
            && (0.0..=1.0).contains(&self.reverb_mix)
    }

    pub fn is_neutral(&self) -> bool {
        (self.speed - 1.0).abs() <= 0.005
            && self.pitch_st.abs() <= 0.05
            && (!self.reverb_enabled || self.reverb_mix <= 0.005)
    }

    pub fn differs(&self, other: &Self) -> bool {
        (self.speed - other.speed).abs() > 0.005
            || (self.pitch_st - other.pitch_st).abs() > 0.05
            || self.link_speed_pitch != other.link_speed_pitch
            || self.reverb_enabled != other.reverb_enabled
            || (self.reverb_mix - other.reverb_mix).abs() > 0.005
    }
}

/// A Jam as Discord shows it (see [`State::jam`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JamParty {
    /// Stable, not the Jam code itself.
    pub id: String,
    pub members: usize,
    pub max: usize,
    /// Only when this device shares the Jam's Join button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_url: Option<String>,
}

impl State {
    /// Whether `next` is worth telling the other devices: another song,
    /// play/pause, volume, availability, queue/mode changes, or a jump of
    /// the position (more than 3 s off from where `self` would be after
    /// `elapsed_ms`).
    pub fn differs(&self, next: &State, elapsed_ms: u64) -> bool {
        fn track_id(s: &State) -> Option<(crate::ProviderId, &str)> {
            s.track.as_ref().map(|t| (t.source, t.id.as_str()))
        }
        if track_id(self) != track_id(next)
            || self.playing != next.playing
            || self.available != next.available
            || self.acknowledgements != next.acknowledgements
            || self.live_commands != next.live_commands
            || self.duration_ms != next.duration_ms
            || (self.volume - next.volume).abs() > 0.005
            || self.manual_len != next.manual_len
            || self.context != next.context
            || self.shuffle != next.shuffle
            || self.repeat != next.repeat
            || self.jam != next.jam
            || match (&self.audio_fx, &next.audio_fx) {
                (None, None) => false,
                (Some(a), Some(b)) => a.differs(b),
                _ => true,
            }
            || self.upcoming.len() != next.upcoming.len()
            || self
                .upcoming
                .iter()
                .zip(next.upcoming.iter())
                .any(|(a, b)| a.source != b.source || a.id != b.id)
        {
            return true;
        }
        let expected = if self.playing { self.position_ms.saturating_add(elapsed_ms) } else { self.position_ms };
        expected.abs_diff(next.position_ms) > 3_000
    }
}

/// Messages on `/v1/devices/playback/live` (JSON, tagged by `t`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Live {
    /// Server -> app: a command waits for this device; poll now.
    Wake,
    /// App -> server: this app's own state, sent when it [`State::differs`].
    Report { state: State },
    /// Server -> apps: another device of the account changed.
    State { device: String, state: State },
    /// Server -> apps: a device's live line closed (it may still poll).
    Gone { device: String },
    /// Server -> app: this room supports direct `Live::Send` / `Live::Command`.
    Ready,
    /// App -> server: send a control command directly to another device over WS.
    Send { target: String, command: Command },
    /// Server -> app: direct control command pushed over WS (no poll needed).
    Command { command: Command },
    /// Server -> sender app: confirmed command (`Transfer` / `Download`) was acknowledged.
    Receipt { receipt: Receipt },
    /// Server -> app: an MCP call or approval waits; pull now (`wait=0`).
    McpWake,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Output {
    pub device: Device,
    pub online: bool,
    pub state: State,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Command {
    Transfer {
        tracks: Vec<Track>,
        index: usize,
        position_ms: u64,
        playing: bool,
    },
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek {
        position_ms: u64,
    },
    Volume {
        volume: f32,
    },
    /// Download these songs on the target device ("Download on another
    /// device"). `from` is the sending device's name, for the toast there.
    Download {
        tracks: Vec<Track>,
        #[serde(default)]
        from: String,
    },
    /// Add songs to the target device's queue (`next: true` = play next).
    QueueAdd {
        tracks: Vec<Track>,
        #[serde(default)]
        next: bool,
    },
    /// Jump to an upcoming song (`index` is 0-based into `upcoming`).
    QueueJump {
        index: usize,
    },
    /// Remove an upcoming song (`index` is 0-based into `upcoming`).
    QueueRemove {
        index: usize,
    },
    /// Move an upcoming song (`from` and `to` are 0-based into `upcoming`).
    QueueMove {
        from: usize,
        to: usize,
    },
    /// Clear all upcoming songs in the target device's queue.
    QueueClear,
    /// Toggle shuffle on the target device.
    Shuffle {
        on: bool,
    },
    /// Set repeat mode (`"off"`, `"all"`, `"one"`) on the target device.
    Repeat {
        mode: String,
    },
    /// Set real-time playback effects (speed, pitch, reverb) on the target device.
    AudioFx {
        speed: f32,
        pitch_st: f32,
        link_speed_pitch: bool,
        reverb_enabled: bool,
        reverb_mix: f32,
    },
}

impl Command {
    /// Checks command arguments before accepting or relaying.
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Command::Transfer { tracks, index, position_ms, .. }
                if tracks.is_empty() || tracks.len() > 100 || *index >= tracks.len() || *position_ms > 604_800_000 =>
            {
                Err("invalid transfer")
            }
            Command::Volume { volume } if !volume.is_finite() || !(0.0..=1.0).contains(volume) => {
                Err("invalid volume")
            }
            Command::Seek { position_ms } if *position_ms > 604_800_000 => Err("invalid seek"),
            Command::QueueAdd { tracks, .. } if tracks.is_empty() || tracks.len() > 100 => {
                Err("invalid queue add")
            }
            Command::Repeat { mode } if !matches!(mode.as_str(), "off" | "all" | "one") => {
                Err("invalid repeat mode")
            }
            Command::AudioFx { speed, pitch_st, link_speed_pitch, reverb_enabled, reverb_mix }
                if !(AudioFx {
                    speed: *speed,
                    pitch_st: *pitch_st,
                    link_speed_pitch: *link_speed_pitch,
                    reverb_enabled: *reverb_enabled,
                    reverb_mix: *reverb_mix,
                })
                .is_valid() =>
            {
                Err("invalid audio fx")
            }
            _ => Ok(()),
        }
    }

    /// True when this command needs confirmed delivery (`Transfer`, `Download`).
    pub fn requires_confirm(&self) -> bool {
        matches!(self, Command::Transfer { .. } | Command::Download { .. })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Send {
    #[serde(default)]
    pub request_id: Option<String>,
    pub target: String,
    pub command: Command,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Poll {
    pub devices: Vec<Output>,
    pub commands: Vec<Command>,
    #[serde(default)]
    pub deliveries: Vec<Delivery>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Delivery {
    pub id: String,
    pub command: Command,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Receipt {
    pub id: String,
    pub done: bool,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(position_ms: u64) -> State {
        State { playing: true, position_ms, volume: 0.5, available: true, ..State::default() }
    }

    #[test]
    fn differs_detects_state_mode_and_queue_changes() {
        assert!(!playing(10_000).differs(&playing(15_200), 5_000));
        assert!(playing(10_000).differs(&playing(40_000), 5_000));
        let mut paused = playing(10_000);
        paused.playing = false;
        assert!(playing(10_000).differs(&paused, 0));
        assert!(!paused.differs(&paused.clone(), 60_000));

        let base = playing(10_000);
        let mut with_shuffle = base.clone();
        with_shuffle.shuffle = true;
        assert!(base.differs(&with_shuffle, 0));

        let mut with_repeat = base.clone();
        with_repeat.repeat = "all".into();
        assert!(base.differs(&with_repeat, 0));

        let mut with_queue = base.clone();
        with_queue.upcoming.push(Track {
            id: "t1".into(),
            source: crate::ProviderId::YouTube,
            title: "Song".into(),
            artist: "Artist".into(),
            album: None,
            duration_ms: None,
            cover_url: None,
            isrc: None,
            permalink: None,
            external_ids: Default::default(),
            explicit: false,
            explicit_rating: None,
            popularity: None,
        });
        assert!(base.differs(&with_queue, 0));
        assert!(!with_queue.differs(&with_queue.clone(), 0));
    }
}

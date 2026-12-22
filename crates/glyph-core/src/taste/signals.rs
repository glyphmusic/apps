//! Persisted listening signals, session events and explicit feedback.

use super::{
    credited_named, detect_versions, song_key, TimeBucket, SHORT_DECAY_HALF_LIFE_S, VERSION_STYLES,
};
use crate::dedupe::{normalize_artist, primary_artist};
use glyph_protocol::taste::{
    ArtistTags, CollabArtistRec, InferredIntent, SessionEventContext, SessionEventOutcome,
    TasteCollabResponse,
};
use glyph_protocol::Track;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const MAX_TRACK_SIGNALS: usize = 600;
const ROTATION_WINDOW: u64 = 3 * 86_400;
const MAX_ARTIST_SIGNALS: usize = 800;
const MAX_TAG_CACHE: usize = 500;
const MAX_DISLIKED_TRACKS: usize = 300;
const MAX_SESSION_EVENTS: usize = 24;
const MAX_SESSION_PAIRS: usize = 40;

/// Explicit high-intent user actions beyond raw playback end/skip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentAction {
    /// User clicked this specific track deliberately (search/artist/album/home).
    DeliberatePick,
    /// User rewound or repeated this track to hear it again.
    Replayed,
    /// User explicitly queued this track ("Play next" / "Add to queue").
    Queued,
    /// User curated this track into one of their playlists.
    PlaylistAdd,
    /// User downloaded this song by itself (not a whole list): saving it
    /// to keep is a strong "I want this" (library saves, like likes).
    Saved,
    /// User liked this track.
    Liked,
    /// User removed a like from this track (gentle taste cooling).
    Unliked,
}

/// One persisted event in the rolling current-session ring buffer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionEvent {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default)]
    pub outcome: SessionEventOutcome,
    #[serde(default)]
    pub context: SessionEventContext,
    #[serde(default)]
    pub timestamp_s: u64,
}

/// Per-track implicit playback & intent signals (completions, skip timing,
/// replays, deliberate picks, queue/playlist adds, streaks).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackSignal {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub plays: u32,
    #[serde(default)]
    pub completions: u32,
    /// Explicit replays / rewinds / repeat-one loops.
    #[serde(default)]
    pub replays: u32,
    /// Deliberate user clicks (search, artist page, album, home).
    #[serde(default)]
    pub deliberate_plays: u32,
    /// Manual "Add to queue" / "Play next" actions.
    #[serde(default)]
    pub queue_adds: u32,
    /// Manual playlist additions.
    #[serde(default)]
    pub playlist_adds: u32,
    /// Downloaded by hand, one song at a time (whole-list downloads and
    /// auto-downloads do not count: the list already does).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub saves: u32,
    /// Skipped before 5 s or < 5 % of track length.
    #[serde(default)]
    pub instant_skips: u32,
    /// Skipped between 5 s and 20 s (or 5 to 20 %).
    #[serde(default)]
    pub early_skips: u32,
    /// Abandoned between 20 s and 40 % of track length.
    #[serde(default)]
    pub mid_abandons: u32,
    /// Consecutive manual skips without a completion or like.
    #[serde(default)]
    pub consecutive_skips: u16,
    /// Exponentially smoothed completion ratio (`0.0..=1.0`).
    #[serde(default)]
    pub avg_ratio: f32,
    #[serde(default)]
    pub last_event_s: u64,
    /// Timestamp of last positive play/completion (for recency fatigue).
    #[serde(default)]
    pub last_played_s: u64,
    /// Last five plays within three days. A pair of skips after heavy rotation
    /// should pause recommendations without changing artist or style affinity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rotation_s: Vec<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_skip_s: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatigue: Option<(String, u64)>,
}

impl TrackSignal {
    pub fn weighted_skips(&self) -> f32 {
        self.instant_skips as f32 * 1.35
            + self.early_skips as f32 * 0.85
            + self.mid_abandons as f32 * 0.35
    }

    pub fn total_skips(&self) -> u32 {
        self.instant_skips + self.early_skips + self.mid_abandons
    }
}

/// Per-artist implicit playback signals, 7-day recent momentum, and time profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArtistSignal {
    #[serde(default)]
    pub display: String,
    #[serde(default)]
    pub plays: u32,
    #[serde(default)]
    pub completions: u32,
    #[serde(default)]
    pub replays: u32,
    #[serde(default)]
    pub deliberate_plays: u32,
    #[serde(default)]
    pub instant_skips: u32,
    #[serde(default)]
    pub early_skips: u32,
    #[serde(default)]
    pub mid_abandons: u32,
    #[serde(default)]
    pub consecutive_skips: u16,
    /// Completions while Glyph chose the song (Radio, mixes, autoplay). They
    /// show less taste than songs the listener picked, so they count less
    /// (selection bias, Zhao et al. 2019).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub passive_completions: u32,
    /// Weighted listens per `[Morning, Afternoon, Evening, Night]`.
    #[serde(default)]
    pub time_buckets: [f32; 4],
    /// Weighted skips per `[Morning, Afternoon, Evening, Night]`: "not at
    /// this time of day" (a skip from the own library counts a little).
    #[serde(default, skip_serializing_if = "all_zero")]
    pub bucket_skips: [f32; 4],
    /// Short-term (~7 day) exponentially decayed momentum score.
    #[serde(default)]
    pub recent_score: f32,
    #[serde(default)]
    pub recent_updated_s: u64,
    #[serde(default)]
    pub weekend_plays: f32,
    #[serde(default)]
    pub weekday_plays: f32,
    #[serde(default)]
    pub last_event_s: u64,
}

impl ArtistSignal {
    pub fn weighted_skips(&self) -> f32 {
        self.instant_skips as f32 * 1.30
            + self.early_skips as f32 * 0.80
            + self.mid_abandons as f32 * 0.30
    }

    pub fn total_skips(&self) -> u32 {
        self.instant_skips + self.early_skips + self.mid_abandons
    }

    /// Bayesian-smoothed abandonment rate in `0.0..=1.0`.
    pub fn abandon_rate(&self) -> f32 {
        let sk = self.weighted_skips();
        let pos = self.plays as f32 + self.completions as f32 * 0.55 + self.replays as f32 * 1.1;
        if sk <= 0.0 {
            return 0.0;
        }
        (sk / (pos + sk + 2.5)).clamp(0.0, 1.0)
    }

    /// Decays `recent_score` to `now_s` (7-day half-life) and adds `delta`.
    fn bump_recent(&mut self, delta: f32, now_s: u64) {
        let prev = self.decayed_recent(now_s);
        self.recent_score = (prev + delta).clamp(-6.0, 30.0);
        self.recent_updated_s = now_s;
    }

    pub fn decayed_recent(&self, now_s: u64) -> f32 {
        if self.recent_updated_s == 0 || self.recent_score == 0.0 {
            return 0.0;
        }
        let age = now_s.saturating_sub(self.recent_updated_s) as f64;
        self.recent_score * ((-age / SHORT_DECAY_HALF_LIFE_S).exp2() as f32)
    }
}

/// Per-version/style implicit behavioral counts (`live`, `remix`, `sped_up`, ...).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VersionSignal {
    #[serde(default)]
    pub plays: u32,
    #[serde(default)]
    pub completions: u32,
    #[serde(default)]
    pub skips: u32,
    #[serde(default)]
    pub last_event_s: u64,
}

/// Locally cached genres, moods, eras, tags and similar artists for one normalized artist.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CachedArtistTags {
    #[serde(default)]
    pub artist: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moods: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eras: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub similar: Vec<String>,
    #[serde(default)]
    pub fetched_at_s: u64,
}

/// Cached server collaborative recommendations (cleared when `server_collab` is turned off).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CollabCache {
    #[serde(default)]
    pub recommendations: Vec<CollabArtistRec>,
    #[serde(default)]
    pub contributors: u32,
    #[serde(default)]
    pub model_ready: bool,
    #[serde(default)]
    pub fetched_at_s: u64,
}

/// High-frequency playback taste signals stored in `LibraryActivity`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteActivity {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub track_signals: BTreeMap<String, TrackSignal>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub artist_signals: BTreeMap<String, ArtistSignal>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub version_signals: BTreeMap<String, VersionSignal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_events: Vec<SessionEvent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_pairs: Vec<(String, String, u64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub misfits: Vec<super::misfits::StoredMisfit>,
}

impl TasteActivity {
    pub fn is_empty(&self) -> bool {
        self.track_signals.is_empty()
            && self.artist_signals.is_empty()
            && self.version_signals.is_empty()
            && self.session_events.is_empty()
            && self.session_pairs.is_empty()
            && self.misfits.is_empty()
    }
}

/// Persistent local taste store embedded in [`Library`](crate::library::Library).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteData {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub track_signals: BTreeMap<String, TrackSignal>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub artist_signals: BTreeMap<String, ArtistSignal>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub version_signals: BTreeMap<String, VersionSignal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub onboarding_artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub onboarding_tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub onboarding_genres: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub onboarding_done: bool,
    /// Tracks explicitly marked "Not interested / Less like this" (keyed by `song_key`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub disliked_tracks: BTreeMap<String, Track>,
    /// Manual breaks from recommendations. Deliberate playback remains available.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub snoozed_tracks: BTreeMap<String, (String, u64)>,
    /// Explicit genre/mood feedback (`+1` like, `-1` dislike), keyed by lowercased tag.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_feedback: BTreeMap<String, i8>,
    /// Explicit version/style feedback (`+1` prefer, `-1` avoid), keyed by canonical style.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub version_feedback: BTreeMap<String, i8>,
    /// Locally cached genre/mood/era/similar metadata per normalized artist.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub artist_tags: BTreeMap<String, CachedArtistTags>,
    /// Last server collaborative filtering response (cleared when opted out to local-only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collab_cache: Option<CollabCache>,
    /// Rolling ring buffer of recent session events (newest first, max 24).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_events: Vec<SessionEvent>,
    /// Sequential artist transition pairs completed within the same session `(a, b, ts)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_pairs: Vec<(String, String, u64)>,
    /// Most recent server-inferred listening intention (cleared on local-only opt-out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_server_intent: Option<InferredIntent>,
    /// Songs removed from, or skipped early in, mixes and queues Glyph made
    /// (newest first, see [`super::misfits`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub misfits: Vec<super::misfits::StoredMisfit>,
}

fn ui_key(track: &Track) -> String {
    crate::dedupe::ui_track_key(track)
}

impl TasteData {
    pub fn snooze(&mut self, track: &Track, days: u8, now: u64) {
        let k = song_key(track);
        self.snoozed_tracks.retain(|_, (_, until)| *until > now);
        if days == 0 {
            self.snoozed_tracks.remove(&k);
            if let Some(sig) = self.track_signals.get_mut(&k) {
                sig.fatigue = None;
                sig.rotation_skip_s = None;
            }
        } else {
            self.snoozed_tracks.insert(k, (ui_key(track), now.saturating_add(u64::from(days.min(30)) * 86_400)));
        }
    }

    pub fn active_breaks(&self, now: u64) -> impl Iterator<Item = (&String, &(String, u64))> {
        self.track_signals.iter()
            .filter_map(|(k, s)| s.fatigue.as_ref().map(|v| (k, v)))
            .chain(self.snoozed_tracks.iter())
            .filter(move |(_, (_, until))| *until > now)
    }

    pub fn is_snoozed(&self, track: &Track, now: u64) -> bool {
        let key = song_key(track);
        self.snoozed_tracks.get(&key).is_some_and(|(_, until)| *until > now)
            || self.track_signals.get(&key).and_then(|s| s.fatigue.as_ref()).is_some_and(|(_, until)| *until > now)
    }

    /// Applies to the legacy skip counter as well as detailed taste signals.
    pub fn temporary_skip(&self, track: &Track, now: u64) -> bool {
        self.is_snoozed(track, now) || self.track_signals.get(&song_key(track))
            .is_some_and(|s| s.rotation_s.iter().filter(|at| now.saturating_sub(**at) <= ROTATION_WINDOW).count() >= 5)
    }

    pub fn is_excluded(&self, track: &Track) -> bool {
        self.is_disliked_track(track) || self.is_snoozed(track, crate::paths::now_unix())
    }

    pub fn is_empty(&self) -> bool {
        self.track_signals.is_empty()
            && self.artist_signals.is_empty()
            && self.version_signals.is_empty()
            && self.onboarding_artists.is_empty()
            && self.onboarding_tracks.is_empty()
            && self.onboarding_genres.is_empty()
            && !self.onboarding_done
            && self.disliked_tracks.is_empty()
            && self.snoozed_tracks.is_empty()
            && self.tag_feedback.is_empty()
            && self.version_feedback.is_empty()
            && self.artist_tags.is_empty()
            && self.collab_cache.is_none()
            && self.session_events.is_empty()
            && self.session_pairs.is_empty()
            && self.misfits.is_empty()
    }

    pub fn activity_snapshot(&self) -> TasteActivity {
        TasteActivity {
            track_signals: self.track_signals.clone(),
            artist_signals: self.artist_signals.clone(),
            version_signals: self.version_signals.clone(),
            session_events: self.session_events.clone(),
            session_pairs: self.session_pairs.clone(),
            misfits: self.misfits.clone(),
        }
    }

    pub fn apply_activity(&mut self, act: TasteActivity) {
        if !act.track_signals.is_empty() {
            self.track_signals = act.track_signals;
        }
        if !act.artist_signals.is_empty() {
            self.artist_signals = act.artist_signals;
        }
        if !act.version_signals.is_empty() {
            self.version_signals = act.version_signals;
        }
        if !act.session_events.is_empty() {
            self.session_events = act.session_events;
        }
        if !act.session_pairs.is_empty() {
            self.session_pairs = act.session_pairs;
        }
        if !act.misfits.is_empty() {
            self.misfits = act.misfits;
        }
    }

    /// Backwards-compatible playback outcome recorder (defaults to `Unknown` context).
    pub fn record_playback_outcome(
        &mut self,
        track: &Track,
        position_ms: u64,
        duration_ms: Option<u64>,
        manual_skip: bool,
        completed: bool,
        hour: u8,
        now_s: u64,
    ) {
        self.record_playback_outcome_ctx(
            track,
            position_ms,
            duration_ms,
            manual_skip,
            completed,
            SessionEventContext::Unknown,
            hour,
            false,
            now_s,
        );
    }

    /// Context-aware & burst-aware playback outcome recorder:
    /// - Distinguishes rapid queue-surfing (`>= 2` instant skips within 12 s)
    ///   from genuine artist rejection.
    /// - Calibrates skip penalties by listening context (`Radio` rejection is
    ///   stronger than skipping a track in your own `Library`).
    /// - Captures sequential same-session artist transition pairs for session CF.
    #[allow(clippy::too_many_arguments)]
    pub fn record_playback_outcome_ctx(
        &mut self,
        track: &Track,
        position_ms: u64,
        duration_ms: Option<u64>,
        manual_skip: bool,
        completed: bool,
        context: SessionEventContext,
        hour: u8,
        is_weekend: bool,
        now_s: u64,
    ) {
        let dur = duration_ms.or(track.duration_ms).filter(|d| *d >= 5_000);
        let ratio: f32 = if completed {
            1.0
        } else if let Some(d) = dur {
            (position_ms as f32 / d as f32).clamp(0.0, 1.0)
        } else {
            (position_ms as f32 / 180_000.0).clamp(0.0, 1.0)
        };

        let is_complete = completed || ratio >= 0.80;
        let is_instant_skip = manual_skip && !is_complete && (position_ms < 5_000 || ratio < 0.05);
        let is_early_skip =
            manual_skip && !is_complete && !is_instant_skip && (position_ms < 20_000 || ratio < 0.20);
        let is_mid_abandon =
            manual_skip && !is_complete && !is_instant_skip && !is_early_skip && ratio < 0.40;
        let is_play = is_complete
            || (!is_instant_skip
                && !is_early_skip
                && !is_mid_abandon
                && (position_ms >= 20_000 || ratio >= 0.40));

        if !is_play && !is_instant_skip && !is_early_skip && !is_mid_abandon {
            return;
        }

        // Detect rapid queue-surfing (browsing through tracks < 4 s each within 12 s).
        // Don't poison long-term artist/track hatred while the user is merely skipping
        // forward in a playlist/album to reach a specific song.
        let rapid_burst = is_instant_skip
            && position_ms < 4_000
            && self
                .session_events
                .iter()
                .take(2)
                .filter(|e| {
                    matches!(e.outcome, SessionEventOutcome::SkippedEarly)
                        && now_s.saturating_sub(e.timestamp_s) <= 12
                })
                .count()
                >= 2;

        // Context-aware skip handling:
        // - Library skip ("not in the mood right now"): only record a mild mid-abandon
        //   on the artist instead of full instant hate.
        // - Rapid queue-surfing burst: record session event for VibeReset, but skip
        //   long-term permanent artist/track hate accumulation.
        let is_library_skip = context == SessionEventContext::Library && !is_play;
        let bucket = TimeBucket::from_hour(hour).index();
        let sk = song_key(track);

        let explicit_break = self.snoozed_tracks.get(&sk).is_some_and(|(_, until)| *until > now_s);
        let ts = self.track_signals.entry(sk).or_insert_with(|| TrackSignal {
            title: track.title.clone(),
            artist: primary_artist(&track.artist),
            ..Default::default()
        });
        if ts.title.is_empty() {
            ts.title = track.title.clone();
        }
        if ts.artist.is_empty() {
            ts.artist = primary_artist(&track.artist);
        }
        ts.avg_ratio = if ts.last_event_s == 0 {
            ratio
        } else {
            ts.avg_ratio * 0.65 + ratio * 0.35
        };
        ts.last_event_s = now_s;

        ts.rotation_s.retain(|s| now_s.saturating_sub(*s) <= ROTATION_WINDOW);
        let overplayed = ts.rotation_s.len() >= 5;
        if is_play {
            ts.rotation_s.insert(0, now_s);
            ts.rotation_s.truncate(5);
            ts.rotation_skip_s = None;
            ts.fatigue = None;
        } else if overplayed && !rapid_burst {
            if ts.rotation_skip_s.is_some_and(|s| now_s.saturating_sub(s) <= 86_400) {
                ts.fatigue = Some((ui_key(track), now_s.saturating_add(ROTATION_WINDOW)));
            }
            ts.rotation_skip_s = Some(now_s);
        }
        // A break from one song says nothing about the artist or session intent.
        if !is_play && (overplayed || explicit_break || ts.fatigue.as_ref().is_some_and(|(_, until)| *until > now_s)) {
            self.trim();
            return;
        }

        if is_complete {
            ts.plays = ts.plays.saturating_add(1);
            ts.completions = ts.completions.saturating_add(1);
            ts.consecutive_skips = 0;
            ts.last_played_s = now_s;
        } else if is_play {
            ts.plays = ts.plays.saturating_add(1);
            ts.consecutive_skips = 0;
            ts.last_played_s = now_s;
        } else if !rapid_burst {
            if is_instant_skip && !is_library_skip {
                ts.instant_skips = ts.instant_skips.saturating_add(1);
                ts.consecutive_skips = ts.consecutive_skips.saturating_add(1);
            } else if is_early_skip || (is_instant_skip && is_library_skip) {
                ts.early_skips = ts.early_skips.saturating_add(1);
                ts.consecutive_skips = ts.consecutive_skips.saturating_add(1);
            } else if is_mid_abandon {
                ts.mid_abandons = ts.mid_abandons.saturating_add(1);
                ts.consecutive_skips = ts.consecutive_skips.saturating_add(1);
            }
        }

        // Update per-artist signals for every credited artist.
        let primary_disp = primary_artist(&track.artist);
        let primary_norm = normalize_artist(&primary_disp);
        for (norm, display) in credited_named(&track.artist).into_iter().take(3) {
            let entry = self.artist_signals.entry(norm).or_insert_with(|| ArtistSignal {
                display: display.clone(),
                ..Default::default()
            });
            if entry.display.is_empty() {
                entry.display = display;
            }
            entry.last_event_s = now_s;
            if is_complete {
                let passive = context == SessionEventContext::Radio;
                entry.plays = entry.plays.saturating_add(1);
                entry.completions = entry.completions.saturating_add(1);
                if passive {
                    entry.passive_completions = entry.passive_completions.saturating_add(1);
                }
                entry.consecutive_skips = 0;
                entry.time_buckets[bucket] += 1.0;
                if is_weekend { entry.weekend_plays += 1.0; } else { entry.weekday_plays += 1.0; }
                entry.bump_recent(if passive { 1.0 } else { 1.5 }, now_s);
            } else if is_play {
                entry.plays = entry.plays.saturating_add(1);
                entry.consecutive_skips = 0;
                entry.time_buckets[bucket] += 0.65;
                if is_weekend { entry.weekend_plays += 0.65; } else { entry.weekday_plays += 0.65; }
                entry.bump_recent(0.85, now_s);
            } else if !rapid_burst {
                entry.bucket_skips[bucket] += if is_library_skip {
                    0.5
                } else if is_instant_skip {
                    1.0
                } else if is_early_skip {
                    0.7
                } else {
                    0.3
                };
                if is_library_skip {
                    // Skipping a song from your own library is "not right now", not artist hatred.
                    entry.mid_abandons = entry.mid_abandons.saturating_add(1);
                    entry.bump_recent(-0.35, now_s);
                } else {
                    let ctx_mult = if context == SessionEventContext::Radio { 1.25 } else { 1.0 };
                    if is_instant_skip {
                        entry.instant_skips = entry.instant_skips.saturating_add(1);
                        entry.consecutive_skips = entry.consecutive_skips.saturating_add(1);
                        entry.bump_recent(-1.4 * ctx_mult, now_s);
                    } else if is_early_skip {
                        entry.early_skips = entry.early_skips.saturating_add(1);
                        entry.consecutive_skips = entry.consecutive_skips.saturating_add(1);
                        entry.bump_recent(-0.85 * ctx_mult, now_s);
                    } else if is_mid_abandon {
                        entry.mid_abandons = entry.mid_abandons.saturating_add(1);
                        entry.consecutive_skips = entry.consecutive_skips.saturating_add(1);
                        entry.bump_recent(-0.35 * ctx_mult, now_s);
                    }
                }
            }
        }

        // Update version/style signals if the track carries version cues.
        for style in detect_versions(&track.title, track.album.as_deref()) {
            let v = self.version_signals.entry(style.to_string()).or_default();
            v.last_event_s = now_s;
            if is_complete {
                v.plays = v.plays.saturating_add(1);
                v.completions = v.completions.saturating_add(1);
            } else if is_play {
                v.plays = v.plays.saturating_add(1);
            } else if !rapid_burst {
                v.skips = v.skips.saturating_add(1);
            }
        }

        // Capture sequential same-session artist transition pair on positive plays!
        if (is_complete || is_play) && !primary_norm.is_empty() {
            if let Some(prev) = self.session_events.iter().find(|e| {
                matches!(
                    e.outcome,
                    SessionEventOutcome::Completed
                        | SessionEventOutcome::Played
                        | SessionEventOutcome::Replayed
                        | SessionEventOutcome::Liked
                ) && now_s.saturating_sub(e.timestamp_s) <= 1800
            }) {
                let prev_disp = primary_artist(&prev.artist);
                let prev_norm = normalize_artist(&prev_disp);
                if !prev_norm.is_empty() && prev_norm != primary_norm {
                    self.push_session_pair(prev_disp, primary_disp.clone(), now_s);
                }
            }
        }

        // Append to rolling session event ring buffer (newest first).
        let outcome = if is_complete {
            SessionEventOutcome::Completed
        } else if is_play {
            SessionEventOutcome::Played
        } else if is_instant_skip || is_early_skip {
            SessionEventOutcome::SkippedEarly
        } else {
            SessionEventOutcome::SkippedMid
        };
        self.push_session_event(SessionEvent {
            title: track.title.clone(),
            artist: primary_disp,
            album: track.album.clone(),
            outcome,
            context,
            timestamp_s: now_s,
        });

        self.trim();
    }

    /// Records explicit high-intent actions (replays, deliberate clicks, manual
    /// queueing, playlist curation, likes, unlikes) to deeply understand intent.
    pub fn record_intent_action(
        &mut self,
        track: &Track,
        action: IntentAction,
        context: SessionEventContext,
        now_s: u64,
    ) {
        let sk = song_key(track);
        let primary_disp = primary_artist(&track.artist);
        let ts = self.track_signals.entry(sk).or_insert_with(|| TrackSignal {
            title: track.title.clone(),
            artist: primary_disp.clone(),
            ..Default::default()
        });
        if ts.title.is_empty() {
            ts.title = track.title.clone();
        }
        if ts.artist.is_empty() {
            ts.artist = primary_disp.clone();
        }
        ts.last_event_s = now_s;

        let (recent_delta, outcome_opt) = match action {
            IntentAction::Replayed => {
                ts.replays = ts.replays.saturating_add(1);
                ts.consecutive_skips = 0;
                ts.last_played_s = now_s;
                (2.2, Some(SessionEventOutcome::Replayed))
            }
            IntentAction::DeliberatePick => {
                ts.deliberate_plays = ts.deliberate_plays.saturating_add(1);
                (0.75, None)
            }
            IntentAction::Queued => {
                ts.queue_adds = ts.queue_adds.saturating_add(1);
                ts.consecutive_skips = 0;
                (1.4, Some(SessionEventOutcome::Queued))
            }
            IntentAction::PlaylistAdd => {
                ts.playlist_adds = ts.playlist_adds.saturating_add(1);
                ts.consecutive_skips = 0;
                (1.5, None)
            }
            IntentAction::Saved => {
                ts.saves = ts.saves.saturating_add(1);
                ts.consecutive_skips = 0;
                (1.3, None)
            }
            IntentAction::Liked => {
                ts.consecutive_skips = 0;
                (2.0, Some(SessionEventOutcome::Liked))
            }
            IntentAction::Unliked => (-1.1, Some(SessionEventOutcome::Unliked)),
        };

        for (norm, display) in credited_named(&track.artist).into_iter().take(3) {
            let entry = self.artist_signals.entry(norm).or_insert_with(|| ArtistSignal {
                display: display.clone(),
                ..Default::default()
            });
            if entry.display.is_empty() {
                entry.display = display;
            }
            entry.last_event_s = now_s;
            match action {
                IntentAction::Replayed => {
                    entry.replays = entry.replays.saturating_add(1);
                    entry.consecutive_skips = 0;
                }
                IntentAction::DeliberatePick => {
                    entry.deliberate_plays = entry.deliberate_plays.saturating_add(1);
                }
                IntentAction::Queued | IntentAction::PlaylistAdd | IntentAction::Saved | IntentAction::Liked => {
                    entry.consecutive_skips = 0;
                }
                IntentAction::Unliked => {}
            }
            entry.bump_recent(recent_delta, now_s);
        }

        if let Some(outcome) = outcome_opt {
            self.push_session_event(SessionEvent {
                title: track.title.clone(),
                artist: primary_disp,
                album: track.album.clone(),
                outcome,
                context,
                timestamp_s: now_s,
            });
        }
        self.trim();
    }

    fn push_session_event(&mut self, ev: SessionEvent) {
        self.session_events.insert(0, ev);
        self.session_events.truncate(MAX_SESSION_EVENTS);
    }

    fn push_session_pair(&mut self, a: String, b: String, now_s: u64) {
        let ka = normalize_artist(&a);
        let kb = normalize_artist(&b);
        self.session_pairs.retain(|(x, y, _)| {
            let kx = normalize_artist(x);
            let ky = normalize_artist(y);
            !((kx == ka && ky == kb) || (kx == kb && ky == ka))
        });
        self.session_pairs.insert(0, (a, b, now_s));
        self.session_pairs.truncate(MAX_SESSION_PAIRS);
    }

    /// Saves the user's onboarding favorites (artists, songs, genres).
    pub fn set_onboarding(&mut self, artists: Vec<String>, tracks: Vec<Track>, genres: Vec<String>) {
        let mut seen_a = HashSet::new();
        self.onboarding_artists = artists
            .into_iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty() && seen_a.insert(normalize_artist(a)))
            .take(30)
            .collect();
        let mut seen_t = HashSet::new();
        self.onboarding_tracks = tracks
            .into_iter()
            .filter(|t| !t.title.trim().is_empty() && seen_t.insert(song_key(t)))
            .take(30)
            .collect();
        let mut seen_g = HashSet::new();
        self.onboarding_genres = genres
            .into_iter()
            .map(|g| g.trim().to_string())
            .filter(|g| !g.is_empty() && seen_g.insert(g.to_lowercase()))
            .take(15)
            .collect();
        self.onboarding_done = true;
    }

    /// Marks or unmarks a specific song as "Not interested / Disliked".
    pub fn set_disliked_track(&mut self, track: &Track, disliked: bool) {
        let key = song_key(track);
        if disliked {
            self.disliked_tracks.insert(key, track.clone());
            if self.disliked_tracks.len() > MAX_DISLIKED_TRACKS {
                if let Some(first) = self.disliked_tracks.keys().next().cloned() {
                    self.disliked_tracks.remove(&first);
                }
            }
        } else {
            self.disliked_tracks.remove(&key);
        }
    }

    pub fn is_disliked_track(&self, track: &Track) -> bool {
        self.disliked_tracks.contains_key(&song_key(track))
    }

    /// Sets explicit genre/mood feedback (`Some(1)` like, `Some(-1)` dislike, `None` neutral).
    pub fn set_tag_feedback(&mut self, tag: &str, pref: Option<i8>) {
        let key = tag.trim().to_lowercase();
        if key.is_empty() {
            return;
        }
        match pref.filter(|p| *p != 0) {
            Some(p) => {
                self.tag_feedback.insert(key, p.clamp(-1, 1));
            }
            None => {
                self.tag_feedback.remove(&key);
            }
        }
    }

    /// Sets explicit style/version feedback (`Some(1)` prefer, `Some(-1)` avoid, `None` neutral).
    pub fn set_version_feedback(&mut self, style: &str, pref: Option<i8>) {
        let key = style.trim().to_lowercase();
        if !VERSION_STYLES.contains(&key.as_str()) {
            return;
        }
        match pref.filter(|p| *p != 0) {
            Some(p) => {
                self.version_feedback.insert(key, p.clamp(-1, 1));
            }
            None => {
                self.version_feedback.remove(&key);
            }
        }
    }

    /// Merges server/provider artist tag metadata into the local cache.
    pub fn merge_artist_tags(&mut self, items: &[ArtistTags], now_s: u64) {
        for item in items {
            let key = normalize_artist(&item.artist);
            if key.is_empty() {
                continue;
            }
            let item_empty = item.genres.is_empty()
                && item.moods.is_empty()
                && item.eras.is_empty()
                && item.tags.is_empty()
                && item.similar.is_empty();
            if item_empty {
                if let Some(prev) = self.artist_tags.get_mut(&key) {
                    if !prev.genres.is_empty() || !prev.similar.is_empty() {
                        prev.fetched_at_s = now_s;
                        continue;
                    }
                }
            }
            self.artist_tags.insert(
                key,
                CachedArtistTags {
                    artist: item.artist.clone(),
                    genres: item.genres.clone(),
                    moods: item.moods.clone(),
                    eras: item.eras.clone(),
                    tags: item.tags.clone(),
                    similar: item.similar.clone(),
                    fetched_at_s: now_s,
                },
            );
        }
        if self.artist_tags.len() > MAX_TAG_CACHE {
            let mut entries: Vec<(String, CachedArtistTags)> =
                std::mem::take(&mut self.artist_tags).into_iter().collect();
            entries.sort_by(|a, b| b.1.fetched_at_s.cmp(&a.1.fetched_at_s));
            entries.truncate(MAX_TAG_CACHE);
            self.artist_tags = entries.into_iter().collect();
        }
    }

    pub fn set_collab_cache(&mut self, resp: TasteCollabResponse, now_s: u64) {
        self.collab_cache = Some(CollabCache {
            recommendations: resp.recommendations,
            contributors: resp.contributors,
            model_ready: resp.model_ready,
            fetched_at_s: now_s,
        });
    }

    pub fn clear_collab_cache(&mut self) {
        self.collab_cache = None;
        self.last_server_intent = None;
    }

    /// Clears learned taste signals and preferences while preserving the rest of the library.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn trim(&mut self) {
        if self.track_signals.len() > MAX_TRACK_SIGNALS {
            let mut entries: Vec<(String, TrackSignal)> =
                std::mem::take(&mut self.track_signals).into_iter().collect();
            entries.sort_by(|a, b| {
                b.1.last_event_s
                    .cmp(&a.1.last_event_s)
                    .then_with(|| (b.1.plays + b.1.total_skips()).cmp(&(a.1.plays + a.1.total_skips())))
            });
            entries.truncate(MAX_TRACK_SIGNALS);
            self.track_signals = entries.into_iter().collect();
        }
        if self.artist_signals.len() > MAX_ARTIST_SIGNALS {
            let mut entries: Vec<(String, ArtistSignal)> =
                std::mem::take(&mut self.artist_signals).into_iter().collect();
            entries.sort_by(|a, b| {
                b.1.last_event_s
                    .cmp(&a.1.last_event_s)
                    .then_with(|| (b.1.plays + b.1.total_skips()).cmp(&(a.1.plays + a.1.total_skips())))
            });
            entries.truncate(MAX_ARTIST_SIGNALS);
            self.artist_signals = entries.into_iter().collect();
        }
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn all_zero(v: &[f32; 4]) -> bool {
    v.iter().all(|x| *x == 0.0)
}

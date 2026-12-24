//! Listening taste & user-intent engine, personalized Daily Mixes, visible
//! Taste Profile, recommendation/radio scoring, and search ranking.
//!
//! Architecture (server-first by default, with strict local-only opt-out):
//! - Default (`config.taste.enabled && config.taste.server_collab`): sends a
//!   compact, anonymized taste + session-intent summary (no handles, no raw
//!   history) to `POST /v1/taste/recommend` so the Glyph server handles
//!   multi-channel candidate discovery, hub-demoted collaborative filtering,
//!   intent-aware scoring, MMR diversity re-ranking, Daily Mixes, and Radio.
//! - Opt-out (`config.taste.server_collab = false`): strictly 100 % on-device.
//!   Zero taste requests are sent to the server, server caches are cleared, and
//!   this local engine runs the full dual-horizon intent & MMR pipeline offline
//!   or directly on-device.
//! - Positive signals: likes, follows, playlists, onboarding picks, completions,
//!   replays/rewinds, deliberate clicks, manual queue adds, search picks &
//!   search mood/genre queries, time-of-day & weekday/weekend habits, "more".
//! - Negative signals: context-aware & burst-aware skip timing (differentiates
//!   rapid queue-surfing and library skips from Radio/Discovery rejection),
//!   Bayesian abandonment rate, repeated-skip streaks, explicit "less"/"block"/
//!   "hide", track-level dislikes, unlikes, explicit tag dislikes, and adaptive
//!   version/style avoidance.

mod graph;
mod inference;
mod misfits;
mod mixes;
mod profile;
mod search;
mod signals;
#[cfg(test)]
mod tests;

pub use graph::build_artist_links;
pub use misfits::{MisfitPlace, StoredMisfit, MADE_PLAYLIST_ORIGIN};
pub use mixes::{
    build_daily_mixes, build_theme_mix, build_weekly_mix, keep_theme_fits, mixes_for_query,
    title_contradicts_theme,
};
pub use profile::{
    build_profile, ArtistAffinityInsight, ArtistDislikeInsight, ListeningHabits, TasteProfile,
    VersionInsight, WeightedTag,
};
pub use search::{matches_phrases, parse_query, score, Arranged, Places, SearchQuery};
pub use signals::{
    ArtistSignal, CachedArtistTags, CollabCache, IntentAction, SessionEvent, TasteActivity,
    TasteData, TrackSignal, VersionSignal,
};

use crate::dedupe::{normalize_artist, normalize_title, primary_artist};
use crate::library::Library;
pub use glyph_protocol::taste::{
    mix_query_norm, DailyMix, MixTheme, InferredIntent, ListeningMode, RecommendedTrack, SessionEventContext,
    SessionEventOutcome, SessionEventSignal, TastePurpose, TasteRecommendRequest,
    TasteRecommendResponse, TasteSeedTrack, TasteSessionContext, TasteTagSignal,
};
use glyph_protocol::taste::{
    builtin_artist_genres, extract_query_intent, genre_default_moods, genre_similarity,
    mood_similarity, TasteArtistSignal,
};
use glyph_protocol::Track;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const TAG_CACHE_TTL_S: u64 = 14 * 86_400;
const SHORT_DECAY_HALF_LIFE_S: f64 = 7.0 * 86_400.0;
const SESSION_WINDOW_S: u64 = 3 * 3600;

/// Canonical version/style identifiers tracked by the taste engine.
pub const VERSION_STYLES: &[&str] = &[
    "live",
    "acoustic",
    "remix",
    "slowed",
    "sped_up",
    "nightcore",
    "instrumental",
    "karaoke",
    "cover",
    "8d",
    "lofi",
    "demo",
];

/// Version styles that carry a mild negative prior until the listener's own
/// behavior or explicit feedback shows they enjoy them.
const DEFAULT_ODD_VERSIONS: &[&str] = &[
    "karaoke",
    "instrumental",
    "8d",
    "nightcore",
    "sped_up",
    "slowed",
    "cover",
];

/// Current local hour (`0..=23`).
pub fn local_hour() -> u8 {
    use chrono::Timelike;
    chrono::Local::now().hour() as u8
}

/// Whether today is Saturday or Sunday in local time.
pub fn local_is_weekend() -> bool {
    use chrono::Datelike;
    matches!(chrono::Local::now().weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun)
}

/// Current local calendar date key (`YYYY-MM-DD`) for deterministic Daily Mixes.
pub fn local_date_key() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Current local week key (`YYYY-Www`, ISO week): the Weekly Mix stays the same all week.
pub fn local_week_key() -> String {
    use chrono::Datelike;
    let w = chrono::Local::now().iso_week();
    format!("{}-W{:02}", w.year(), w.week())
}

/// Four coarse local time-of-day periods for listening habits & Time-of-Day mixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeBucket {
    Morning,
    Afternoon,
    Evening,
    Night,
}

impl TimeBucket {
    pub fn from_hour(hour: u8) -> Self {
        match hour % 24 {
            5..=10 => Self::Morning,
            11..=16 => Self::Afternoon,
            17..=21 => Self::Evening,
            _ => Self::Night,
        }
    }

    pub fn now() -> Self {
        Self::from_hour(local_hour())
    }

    pub fn index(self) -> usize {
        match self {
            Self::Morning => 0,
            Self::Afternoon => 1,
            Self::Evening => 2,
            Self::Night => 3,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Morning,
            1 => Self::Afternoon,
            2 => Self::Evening,
            _ => Self::Night,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Morning => "morning",
            Self::Afternoon => "afternoon",
            Self::Evening => "evening",
            Self::Night => "night",
        }
    }

    /// Mood affinities naturally aligned with each time of day.
    pub fn aligned_moods(self) -> &'static [&'static str] {
        match self {
            Self::Morning => &["Warm", "Upbeat", "Chill", "Focus"],
            Self::Afternoon => &["Energetic", "Upbeat", "Groovy", "Focus"],
            Self::Evening => &["Chill", "Warm", "Nostalgic", "Dreamy"],
            Self::Night => &["Late Night", "Atmospheric", "Dreamy", "Dark", "Chill"],
        }
    }
}

/// Detects canonical version/style tokens from a track title and optional album
/// using strict word boundaries so regular words like `"Discover"` or `"Alive"`
/// are never misclassified.
pub fn detect_versions(title: &str, album: Option<&str>) -> Vec<&'static str> {
    let norm = |s: &str| -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push(' ');
        for c in s.to_lowercase().chars() {
            if c.is_alphanumeric() {
                out.push(c);
            } else {
                out.push(' ');
            }
        }
        out.push(' ');
        out
    };
    let t = norm(title);
    let a = album.map(norm).unwrap_or_default();
    let has_word = |hay: &str, phrase: &str| hay.contains(&format!(" {phrase} "));

    let mut out: Vec<&'static str> = Vec::new();
    let mut push = |style: &'static str| {
        if !out.contains(&style) {
            out.push(style);
        }
    };

    if has_word(&t, "karaoke") || has_word(&t, "backing track") { push("karaoke"); }
    if has_word(&t, "instrumental") { push("instrumental"); }
    if has_word(&t, "8d") || has_word(&t, "8d audio") { push("8d"); }
    if has_word(&t, "nightcore") { push("nightcore"); }
    if has_word(&t, "sped up") || has_word(&t, "speed up") || has_word(&t, "spedups") { push("sped_up"); }
    if has_word(&t, "slowed") || has_word(&t, "slowed reverb") || has_word(&t, "slowed down") { push("slowed"); }
    if has_word(&t, "cover") || has_word(&t, "tribute") || has_word(&t, "remake") { push("cover"); }
    if has_word(&t, "remix") || has_word(&t, "club mix") || has_word(&t, "extended mix") || has_word(&t, "vip mix") {
        push("remix");
    }
    if has_word(&t, "acoustic") || has_word(&t, "unplugged") { push("acoustic"); }
    if has_word(&t, "live")
        || has_word(&t, "live at")
        || has_word(&t, "live from")
        || has_word(&a, "live at")
        || has_word(&a, "live from")
        || has_word(&a, "unplugged")
    {
        push("live");
    }
    if has_word(&t, "lofi") || has_word(&t, "lo fi") { push("lofi"); }
    if has_word(&t, "demo") || has_word(&t, "demo version") { push("demo"); }
    out
}

/// Multi-dimensional listening taste & real-time session intent computed from a [`Library`].
#[derive(Debug, Default, Clone)]
pub struct Taste {
    /// Positive normalized artist weights (`0.0..=1.0`), sublinearly compressed.
    artists: HashMap<String, f32>,
    /// Short-term (~7 day) positive artist momentum (`0.0..=1.0`).
    artist_recent: HashMap<String, f32>,
    /// Signed artist affinities (`-1.0..=1.0`), capturing both love and dislike.
    artist_affinities: HashMap<String, f32>,
    /// Display spelling for known normalized artists.
    artist_display: HashMap<String, String>,
    /// Human-readable reason keys per artist (`"liked"`, `"followed"`, `"replayed"`, ...).
    artist_reasons: HashMap<String, Vec<String>>,
    /// Per-artist time-of-day normalized weights `[Morning, Afternoon, Evening, Night]`.
    artist_time: HashMap<String, [f32; 4]>,
    /// Per-genre lift for each time of day (`-1.0..=1.0`): above `0` the
    /// listener plays this genre more at that time than over the whole day,
    /// below `0` less, or skips it then.
    genre_time: HashMap<String, [f32; 4]>,
    /// Cached normalized artist -> `(genres, moods, eras, similar)`.
    artist_meta: HashMap<String, (Vec<String>, Vec<String>, Vec<String>, Vec<String>)>,
    /// Signed genre affinities (`-1.0..=1.0`), keyed by canonical genre name.
    genre_scores: HashMap<String, f32>,
    /// Signed mood affinities (`-1.0..=1.0`), keyed by canonical mood name.
    mood_scores: HashMap<String, f32>,
    /// Signed decade/era affinities (`-1.0..=1.0`), keyed by canonical era (`"90s"`, ...).
    era_scores: HashMap<String, f32>,
    /// Learned + explicit version/style preference (`-1.0..=1.0`).
    version_scores: HashMap<String, f32>,
    /// Track-level skip suppression (`0.0..=1.0`), keyed by `song_key`.
    track_penalties: HashMap<String, f32>,
    /// Track-level replay/curation affinity (`0.0..=1.0`), keyed by `song_key`.
    track_love: HashMap<String, f32>,
    /// Track-level recency fatigue (`0.0..=1.0`, high if just played within a few hours).
    track_fatigue: HashMap<String, f32>,
    /// Tracks explicitly disliked by the user (`song_key`).
    disliked_tracks: HashSet<String>,
    snoozed_tracks: HashSet<String>,
    /// Hidden / blocked artists (normalized).
    hidden: HashSet<String>,
    /// Liked tracks (`song_key`).
    liked: HashSet<String>,
    /// Active session genre vector (derived from recent session events + search queries).
    session_genres: HashMap<String, f32>,
    /// Active session mood vector.
    session_moods: HashMap<String, f32>,
    /// Recently skipped artists/genres/moods in current session (for VibeReset pivot).
    repelled_artists: HashSet<String>,
    repelled_genres: HashSet<String>,
    repelled_moods: HashSet<String>,
    /// Real-time inferred local listening intent.
    intent: InferredIntent,
    /// Variety score (`0.0..=1.0`) for exploration calibration.
    variety_score: f32,
    /// The user's country ("DE"), for a small lift of songs released there.
    region: Option<String>,
    /// Glyph's own artist graph: normalized artist -> linked artists with a
    /// strength in `0.0..=1.0`, strongest first. Built from cached similar
    /// artists, co-listened session pairs, playlist neighbours and the
    /// collaborative cache (see [`build_artist_links`]).
    artist_links: HashMap<String, Vec<(String, f32)>>,
    /// How close an artist is to what the listener loves, through the graph
    /// (`0.0..=1.0`). Artists the listener rejected are never in it.
    artist_graph: HashMap<String, f32>,
    /// Songs the listener picked from search before (`song_key`).
    search_picks: HashSet<String>,
}

/// Country part of a locale: "de-DE", "en_US.UTF-8", "zh-Hans-CN" -> DE, US, CN.
fn region_of(locale: &str) -> Option<String> {
    let base = locale.split(['.', '@']).next()?;
    base.split(['-', '_'])
        .skip(1)
        .find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic()))
        .map(|p| p.to_ascii_uppercase())
}

/// The user's country from the system locale (read once).
pub fn user_region() -> Option<String> {
    static REGION: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    REGION.get_or_init(|| sys_locale::get_locale().as_deref().and_then(region_of)).clone()
}

/// Registrant country of an ISRC ("DEUM71500123" -> DE).
fn isrc_country(isrc: &str) -> Option<String> {
    let c: String = isrc.trim().chars().take(2).collect();
    (c.len() == 2 && c.chars().all(|c| c.is_ascii_alphabetic())).then(|| c.to_ascii_uppercase())
}

/// Every credited artist of "A, B feat. C" (normalised).
pub fn credited(credit: &str) -> Vec<String> {
    credited_named(credit).into_iter().map(|(k, _)| k).collect()
}

const CREDIT_SEPS: [&str; 15] = [
    " feat. ", " feat ", " ft. ", " ft ", " featuring ", " & ", " x ", " × ", " with ", " vs. ", " vs ", " и ", ";", "/", ",",
];

fn credit_parts(credit: &str) -> Vec<&str> {
    let lower = credit.to_lowercase();
    if lower.len() != credit.len() {
        return credit.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    }
    let mut out: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < lower.len() {
        let hit = CREDIT_SEPS
            .iter()
            .filter(|sep| {
                lower[i..].starts_with(**sep)
                    && !(**sep == "," && lower[i..].starts_with(", the creator"))
            })
            .map(|sep| sep.len())
            .max();
        if let Some(len) = hit {
            let part = credit[start..i].trim();
            if !part.is_empty() {
                out.push(part);
            }
            i += len;
            start = i;
        } else {
            i += lower[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        }
    }
    let tail = credit[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

/// Every credited artist of "A, B feat. C" as (normalised key, name as written).
pub fn credited_named(credit: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for part in credit_parts(credit) {
        let key = normalize_artist(part);
        if key.is_empty() || out.iter().any(|(k, _)| *k == key) {
            continue;
        }
        out.push((key, part.to_string()));
    }
    out
}

pub fn song_key(t: &Track) -> String {
    format!("{}|{}", normalize_title(&t.title), normalize_artist(&t.artist))
}

impl Taste {
    /// Same weights for another country (tests, server-side ranking).
    pub fn with_region(mut self, region: Option<&str>) -> Self {
        self.region = region.map(str::to_ascii_uppercase);
        self
    }

    pub fn inferred_intent(&self) -> &InferredIntent {
        &self.intent
    }

    pub fn variety_score(&self) -> f32 {
        self.variety_score
    }

    /// 0..1, the best positive weight of the credited artists.
    pub fn artist_weight(&self, credit: &str) -> f32 {
        credited(credit)
            .iter()
            .filter_map(|a| self.artists.get(a))
            .cloned()
            .fold(0.0, f32::max)
    }

    /// Signed artist affinity in `-1.0..=1.0`.
    pub fn artist_affinity(&self, credit: &str) -> f32 {
        let mut best: Option<f32> = None;
        for a in credited(credit) {
            if self.hidden.contains(&a) {
                return -1.0;
            }
            if let Some(&v) = self.artist_affinities.get(&a) {
                best = Some(match best {
                    Some(cur) => cur.max(v),
                    None => v,
                });
            }
        }
        best.unwrap_or(0.0)
    }

    pub fn is_hidden(&self, credit: &str) -> bool {
        credited(credit).iter().any(|a| self.hidden.contains(a))
    }

    pub fn is_liked(&self, t: &Track) -> bool {
        self.liked.contains(&song_key(t))
    }

    pub fn is_excluded(&self, t: &Track) -> bool {
        let key = song_key(t);
        self.disliked_tracks.contains(&key) || self.snoozed_tracks.contains(&key)
    }

    pub fn is_disliked_track(&self, t: &Track) -> bool {
        self.disliked_tracks.contains(&song_key(t))
    }

    /// How close `credit` is to the listener's favourites through Glyph's
    /// artist graph (`0.0..=1.0`); `0.0` for unknown or rejected artists.
    pub fn graph_affinity(&self, credit: &str) -> f32 {
        credited(credit)
            .iter()
            .filter_map(|a| self.artist_graph.get(a))
            .copied()
            .fold(0.0, f32::max)
    }

    /// Linked artists of one normalized artist, strongest first.
    pub fn artist_links(&self, artist_key: &str) -> &[(String, f32)] {
        self.artist_links.get(artist_key).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Display spelling of a normalized artist (the key itself when unknown).
    pub fn display_artist(&self, artist_key: &str) -> String {
        self.artist_display.get(artist_key).cloned().unwrap_or_else(|| title_case(artist_key))
    }

    /// The listener picked this song from search before.
    pub fn is_search_pick(&self, t: &Track) -> bool {
        self.search_picks.contains(&song_key(t))
    }

    /// Canonical genres, moods and eras of `t` (from its credited artists).
    pub fn track_tags(&self, t: &Track) -> (Vec<String>, Vec<String>, Vec<String>) {
        self.track_genres_moods_eras(t)
    }

    pub fn track_skip_penalty(&self, t: &Track) -> f32 {
        self.track_penalties.get(&song_key(t)).copied().unwrap_or(0.0)
    }

    pub fn track_love_score(&self, t: &Track) -> f32 {
        self.track_love.get(&song_key(t)).copied().unwrap_or(0.0)
    }

    pub fn track_fatigue(&self, t: &Track) -> f32 {
        self.track_fatigue.get(&song_key(t)).copied().unwrap_or(0.0)
    }

    /// Signed version/style affinity in `-1.0..=1.0` for `t`.
    pub fn version_affinity(&self, t: &Track) -> f32 {
        let styles = detect_versions(&t.title, t.album.as_deref());
        if styles.is_empty() {
            return 0.0;
        }
        let mut sum = 0.0f32;
        for s in &styles {
            sum += self.version_scores.get(*s).copied().unwrap_or(0.0);
        }
        (sum / styles.len() as f32).clamp(-1.0, 1.0)
    }

    /// Genres and moods of the track's primary credited artist (for genre mixes),
    /// avoiding leaking a featured artist's tags onto an unknown primary artist.
    pub(super) fn primary_artist_genres_moods(&self, t: &Track) -> (Vec<String>, Vec<String>) {
        let primary = normalize_artist(&primary_artist(&t.artist));
        if primary.is_empty() {
            return (Vec::new(), Vec::new());
        }
        if let Some((genres, moods, _, _)) = self.artist_meta.get(&primary) {
            let mut ms = moods.clone();
            if ms.is_empty() {
                for g in genres {
                    for &m in genre_default_moods(g) {
                        if !ms.iter().any(|x| x == m) {
                            ms.push(m.to_string());
                        }
                    }
                }
            }
            return (genres.clone(), ms);
        }
        if let Some(builtin) = builtin_artist_genres(&primary) {
            let gs: Vec<String> = builtin.iter().map(|g| (*g).to_string()).collect();
            let mut ms: Vec<String> = Vec::new();
            for &g in builtin {
                for &m in genre_default_moods(g) {
                    if !ms.iter().any(|x| x == m) {
                        ms.push(m.to_string());
                    }
                }
            }
            return (gs, ms);
        }
        (Vec::new(), Vec::new())
    }

    fn track_genres_moods_eras(&self, t: &Track) -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut gs: Vec<String> = Vec::new();
        let mut ms: Vec<String> = Vec::new();
        let mut es: Vec<String> = Vec::new();
        for a in credited(&t.artist) {
            if let Some((genres, moods, eras, _)) = self.artist_meta.get(&a) {
                for g in genres {
                    if !gs.contains(g) { gs.push(g.clone()); }
                }
                for m in moods {
                    if !ms.contains(m) { ms.push(m.clone()); }
                }
                for e in eras {
                    if !es.contains(e) { es.push(e.clone()); }
                }
            } else if let Some(builtin) = builtin_artist_genres(&a) {
                for &g in builtin {
                    if !gs.iter().any(|x| x == g) { gs.push(g.to_string()); }
                    for &m in genre_default_moods(g) {
                        if !ms.iter().any(|x| x == m) { ms.push(m.to_string()); }
                    }
                }
            }
        }
        (gs, ms, es)
    }

    /// Signed soft genre/mood/era affinity in `-1.0..=1.0` using canonical
    /// genre-family & mood similarity normalized over all candidate tags so
    /// unrelated tracks cannot get inflated scores from a single loose mood overlap.
    pub fn track_tag_affinity(&self, t: &Track) -> f32 {
        let (gs, ms, es) = self.track_genres_moods_eras(t);
        let mut sum = 0.0f32;
        let mut total_w = 0.0f32;
        if !self.genre_scores.is_empty() {
            for g in &gs {
                total_w += 1.0;
                let mut best_sim = 0.0f32;
                let mut best_sc = 0.0f32;
                for (ug, &us) in &self.genre_scores {
                    let sim = genre_similarity(g, ug);
                    if sim > best_sim {
                        best_sim = sim;
                        best_sc = us;
                    }
                }
                if best_sim >= 0.55 {
                    sum += best_sc * best_sim;
                }
            }
        }
        if !self.mood_scores.is_empty() {
            for m in &ms {
                total_w += 0.45;
                let mut best_sim = 0.0f32;
                let mut best_sc = 0.0f32;
                for (um, &us) in &self.mood_scores {
                    let sim = mood_similarity(m, um);
                    if sim > best_sim {
                        best_sim = sim;
                        best_sc = us;
                    }
                }
                if best_sim >= 0.55 {
                    sum += best_sc * best_sim * 0.45;
                }
            }
        }
        if !self.era_scores.is_empty() {
            for e in &es {
                total_w += 0.25;
                if let Some(&us) = self.era_scores.get(e) {
                    sum += us * 0.25;
                }
            }
        }
        if total_w > 0.0 {
            (sum / total_w).clamp(-1.0, 1.0)
        } else {
            0.0
        }
    }

    /// Short-term session intent alignment in `-1.0..=1.0` (includes VibeReset repulsion).
    pub fn session_intent_affinity(&self, t: &Track) -> f32 {
        let (gs, ms, _) = self.track_genres_moods_eras(t);
        let mut sum = 0.0f32;
        let mut total_w = 0.0f32;
        if !self.session_genres.is_empty() {
            for g in &gs {
                total_w += 1.0;
                let mut best_sim = 0.0f32;
                let mut best_ss = 0.0f32;
                for (sg, &ss) in &self.session_genres {
                    let sim = genre_similarity(g, sg);
                    if sim > best_sim {
                        best_sim = sim;
                        best_ss = ss;
                    }
                }
                if best_sim >= 0.60 {
                    sum += best_ss.clamp(-1.5, 1.5) * best_sim;
                }
            }
        }
        if !self.session_moods.is_empty() {
            for m in &ms {
                total_w += 0.50;
                let mut best_sim = 0.0f32;
                let mut best_ss = 0.0f32;
                for (sm, &ss) in &self.session_moods {
                    let sim = mood_similarity(m, sm);
                    if sim > best_sim {
                        best_sim = sim;
                        best_ss = ss;
                    }
                }
                if best_sim >= 0.60 {
                    sum += best_ss.clamp(-1.5, 1.5) * best_sim * 0.50;
                }
            }
        }
        let mut base = if total_w > 0.0 { (sum / total_w).clamp(-1.0, 1.0) } else { 0.0 };
        if self.intent.vibe_pivot {
            if gs.iter().any(|g| self.repelled_genres.contains(g)) {
                base -= 0.75;
            }
            if ms.iter().any(|m| self.repelled_moods.contains(m)) {
                base -= 0.45;
            }
        }
        base.clamp(-1.0, 1.0)
    }

    /// Time-of-day alignment in `0.0..=1.0` for `t` in `bucket`.
    pub fn time_affinity(&self, t: &Track, bucket: TimeBucket) -> f32 {
        let idx = bucket.index();
        let mut best = 0.0f32;
        let aligned = bucket.aligned_moods();
        for a in credited(&t.artist) {
            if let Some(arr) = self.artist_time.get(&a) {
                best = best.max(arr[idx]);
            }
            if let Some((_, moods, _, _)) = self.artist_meta.get(&a) {
                let hits = moods.iter().filter(|m| aligned.contains(&m.as_str())).count();
                if hits > 0 {
                    best = best.max((hits as f32 * 0.35).min(0.75));
                }
            } else if let Some(gs) = builtin_artist_genres(&a) {
                let mut hits = 0usize;
                for &g in gs {
                    hits += genre_default_moods(g)
                        .iter()
                        .filter(|m| aligned.contains(m))
                        .count();
                }
                if hits > 0 {
                    best = best.max((hits as f32 * 0.30).min(0.75));
                }
            }
        }
        best.clamp(0.0, 1.0)
    }

    /// Whether the listener likes the genres of `t` at this time of day
    /// (`-1.0..=1.0`, `0.0` without enough listening yet). Learned from
    /// plays and skips per time of day, so it follows changes: songs
    /// suggested in the morning and skipped then lower that genre for
    /// mornings only.
    pub fn time_genre_affinity(&self, t: &Track, bucket: TimeBucket) -> f32 {
        if self.genre_time.is_empty() {
            return 0.0;
        }
        let (gs, _, _) = self.track_genres_moods_eras(t);
        let b = bucket.index();
        let (mut sum, mut n) = (0.0f32, 0.0f32);
        for g in &gs {
            let mut best: Option<(f32, f32)> = None;
            for (tg, lifts) in &self.genre_time {
                let sim = genre_similarity(g, tg);
                if sim >= 0.7 && best.is_none_or(|(s, _)| sim > s) {
                    best = Some((sim, lifts[b]));
                }
            }
            if let Some((sim, lift)) = best {
                sum += lift * sim;
                n += 1.0;
            }
        }
        if n > 0.0 { (sum / n).clamp(-1.0, 1.0) } else { 0.0 }
    }

    /// Genres that fit each time of day best: `[Morning, Afternoon, Evening, Night]`.
    pub fn day_genres(&self, per_bucket: usize) -> [Vec<String>; 4] {
        let mut out: [Vec<String>; 4] = Default::default();
        for (b, slot) in out.iter_mut().enumerate() {
            let mut v: Vec<(&String, f32)> = self.genre_time.iter().map(|(g, l)| (g, l[b])).filter(|(_, l)| *l >= 0.15).collect();
            v.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
            *slot = v.into_iter().take(per_bucket).map(|(g, _)| g.clone()).collect();
        }
        out
    }

    /// Unified intent-aware score for Home recommendations, Radio / Autoplay,
    /// Daily Mixes, and playlist suggestions.
    pub fn score_recommendation(
        &self,
        t: &Track,
        base_sim: f32,
        bucket: TimeBucket,
        is_familiar: bool,
    ) -> f32 {
        if self.is_hidden(&t.artist) || self.is_excluded(t) {
            return f32::NEG_INFINITY;
        }
        let artist_aff = self.artist_affinity(&t.artist);
        let tag_aff = self.track_tag_affinity(t);
        let sess_aff = self.session_intent_affinity(t);
        let time_aff = self.time_affinity(t, bucket);
        let day_aff = self.time_genre_affinity(t, bucket);
        let ver_aff = self.version_affinity(t);
        let skip_pen = self.track_skip_penalty(t);
        let love = self.track_love_score(t);
        let fatigue = self.track_fatigue(t);

        let artist_scale = match self.intent.mode {
            ListeningMode::Comfort => 1.15,
            ListeningMode::ArtistDive => 1.10,
            ListeningMode::Discovery => 0.70,
            _ => 0.95,
        };

        let mut sc = base_sim;
        sc += if artist_aff >= 0.0 {
            artist_aff * artist_scale
        } else {
            artist_aff * 2.6
        };
        sc += tag_aff * 0.90;
        sc += sess_aff * 0.75;
        sc += time_aff * 0.35;
        sc += day_aff * 0.7;
        sc += ver_aff * 1.1;
        sc += love * 0.45;
        sc -= skip_pen * 2.8;
        if !is_familiar {
            sc -= fatigue * 0.85;
        } else {
            sc -= fatigue * 0.35;
        }

        // Session repulsion for artists just skipped in this session.
        if credited(&t.artist).iter().any(|a| self.repelled_artists.contains(a)) {
            sc -= 2.2;
        }

        // Glyph artist graph: a new artist next to several favourites is a
        // far better bet than a random one with matching tags. Known artists
        // already carry their own affinity, so the lift fades for them.
        if artist_aff >= 0.0 {
            let graph = self.graph_affinity(&t.artist);
            if graph > 0.0 {
                let known = self.artist_weight(&t.artist);
                let novelty = if is_familiar { 0.5 } else { 0.7 + 0.3 * self.intent.novelty.clamp(0.0, 1.0) };
                sc += graph * 0.85 * (1.0 - known).max(0.25) * novelty;
            }
        }

        // Discovery lift calibrated to user's inferred novelty preference.
        if !is_familiar && tag_aff > 0.15 && artist_aff >= 0.0 {
            sc += 0.40 * self.intent.novelty.clamp(0.25, 1.0);
        }
        if t.cover_url.as_deref().is_none_or(|c| c.trim().is_empty()) {
            sc -= 0.2;
        }
        sc
    }

    /// Maximal Marginal Relevance (MMR) local re-ranker for Home / Radio lists:
    /// prevents consecutive same-artist tracks and clusters of identical genres.
    pub fn mmr_rank_tracks(
        &self,
        scored: &[(Track, f32)],
        limit: usize,
        max_per_artist: usize,
    ) -> Vec<Track> {
        if scored.is_empty() || limit == 0 {
            return Vec::new();
        }
        let pool_len = scored.len().min(limit * 4).max(limit.min(scored.len()));
        let slice = &scored[..pool_len];
        let max_s = slice.first().map(|x| x.1).unwrap_or(1.0);
        let min_s = slice.last().map(|x| x.1).unwrap_or(0.0);
        let span = (max_s - min_s).max(0.001);
        let lambda = match self.intent.mode {
            ListeningMode::ArtistDive => 0.84,
            ListeningMode::Discovery | ListeningMode::VibeReset => 0.66,
            _ => 0.74,
        };

        let track_genres: Vec<Vec<String>> = slice
            .iter()
            .map(|(t, _)| self.track_genres_moods_eras(t).0)
            .collect();
        let mut used = vec![false; pool_len];
        let mut per_artist: HashMap<String, usize> = HashMap::new();
        let mut picked_artists: Vec<String> = Vec::with_capacity(limit);
        let mut picked_genres: Vec<&[String]> = Vec::with_capacity(limit);
        let mut out: Vec<Track> = Vec::with_capacity(limit);

        while out.len() < limit {
            let last_artist = picked_artists.last().map(String::as_str);
            let mut best_idx: Option<usize> = None;
            let mut best_mmr = f32::NEG_INFINITY;

            for (i, (track, raw_sc)) in slice.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let ak = normalize_artist(&primary_artist(&track.artist));
                let cnt = per_artist.get(&ak).copied().unwrap_or(0);
                if cnt >= max_per_artist {
                    continue;
                }
                let back_to_back = last_artist == Some(ak.as_str());
                let rel = ((*raw_sc - min_s) / span).clamp(0.0, 1.0);
                let mut max_red: f32 = if back_to_back { 1.0 } else { 0.0 };
                if cnt > 0 {
                    max_red = max_red.max(0.72);
                }
                for prev_g in picked_genres.iter().rev().take(3) {
                    for g1 in &track_genres[i] {
                        for g2 in *prev_g {
                            let sim = genre_similarity(g1, g2);
                            if sim > 0.6 {
                                max_red = max_red.max(sim * 0.42);
                            }
                        }
                    }
                }
                let mmr = lambda * rel - (1.0 - lambda) * max_red - if back_to_back { 2.0 } else { 0.0 };
                if mmr > best_mmr {
                    best_mmr = mmr;
                    best_idx = Some(i);
                }
            }

            let Some(idx) = best_idx else { break };
            used[idx] = true;
            let track = slice[idx].0.clone();
            let ak = normalize_artist(&primary_artist(&track.artist));
            *per_artist.entry(ak.clone()).or_default() += 1;
            picked_artists.push(ak);
            picked_genres.push(&track_genres[idx]);
            out.push(track);
        }
        out
    }

    /// Builds a compact, anonymized `TasteRecommendRequest` for the server-first
    /// Taste Engine (`POST /v1/taste/recommend`), keeping payload well under 20 KB.
    #[allow(clippy::too_many_arguments)]
    pub fn build_recommend_request(
        &self,
        lib: &Library,
        purpose: TastePurpose,
        seed_tracks: Vec<TasteSeedTrack>,
        extra_exclude_keys: &[String],
        date_key: String,
        hour: u8,
        is_weekend: bool,
        hide_explicit: bool,
        now_s: u64,
        limit: Option<usize>,
    ) -> TasteRecommendRequest {
        let positive_artists = self.top_positive_signals(32);
        let negative_artists = self.negative_artists(28);
        let avoided_tags = self.avoided_tags(16);

        // The server sees the genres as they fit this time of day.
        let bucket = TimeBucket::from_hour(hour).index();
        let mut timed: HashMap<String, f32> = self.genre_scores.clone();
        for (g, lifts) in &self.genre_time {
            let v = timed.entry(g.clone()).or_default();
            *v = (*v + lifts[bucket] * 0.35).clamp(-1.0, 1.0);
        }
        let mut genre_scores: Vec<TasteTagSignal> = timed
            .into_iter()
            .filter(|(_, s)| s.abs() > 0.08)
            .map(|(k, s)| TasteTagSignal { tag: k, score: s })
            .collect();
        genre_scores.sort_by(|a, b| b.score.abs().total_cmp(&a.score.abs()).then_with(|| a.tag.cmp(&b.tag)));
        genre_scores.truncate(18);

        let mut mood_scores: Vec<TasteTagSignal> = self
            .mood_scores
            .iter()
            .filter(|(_, s)| s.abs() > 0.08)
            .map(|(k, s)| TasteTagSignal { tag: k.clone(), score: *s })
            .collect();
        mood_scores.sort_by(|a, b| b.score.abs().total_cmp(&a.score.abs()));
        mood_scores.truncate(14);

        let mut era_scores: Vec<TasteTagSignal> = self
            .era_scores
            .iter()
            .filter(|(_, s)| s.abs() > 0.08)
            .map(|(k, s)| TasteTagSignal { tag: k.clone(), score: *s })
            .collect();
        era_scores.sort_by(|a, b| b.score.abs().total_cmp(&a.score.abs()));
        era_scores.truncate(6);

        let version_scores: BTreeMap<String, f32> = self
            .version_scores
            .iter()
            .filter(|(_, v)| v.abs() > 0.05)
            .map(|(k, v)| (k.clone(), *v))
            .collect();

        // Compact session events (quantized to age_mins, never raw timestamps).
        let recent_events: Vec<SessionEventSignal> = lib
            .taste
            .session_events
            .iter()
            .filter(|e| now_s.saturating_sub(e.timestamp_s) <= SESSION_WINDOW_S)
            .take(14)
            .map(|e| SessionEventSignal {
                title: e.title.clone(),
                artist: e.artist.clone(),
                album: e.album.clone(),
                outcome: e.outcome,
                context: e.context,
                age_mins: (now_s.saturating_sub(e.timestamp_s) / 60).min(720) as u16,
            })
            .collect();

        let recent_skip_streak = recent_events
            .iter()
            .take_while(|e| matches!(e.outcome, SessionEventOutcome::SkippedEarly | SessionEventOutcome::SkippedMid))
            .count()
            .min(10) as u8;

        let mut query_genres = Vec::new();
        let mut query_moods = Vec::new();
        let mut query_eras = Vec::new();
        for item in lib.search_items.iter().take(6) {
            if let crate::library::SearchItem::Query { text } = item {
                let (gs, ms, es) = extract_query_intent(text);
                for g in gs { if !query_genres.contains(&g) && query_genres.len() < 4 { query_genres.push(g); } }
                for m in ms { if !query_moods.contains(&m) && query_moods.len() < 4 { query_moods.push(m); } }
                for e in es { if !query_eras.contains(&e) && query_eras.len() < 2 { query_eras.push(e); } }
            }
        }

        let session_pairs: Vec<(String, String)> = lib
            .taste
            .session_pairs
            .iter()
            .take(12)
            .map(|(a, b, _)| (a.clone(), b.clone()))
            .collect();

        // Compact, artist-diverse sample of familiar tracks (up to 48, stripped of
        // heavy external_ids) for Home Daily Mixes so one heavily-liked artist never
        // starves other genres in the user's library.
        let mut familiar_tracks: Vec<Track> = Vec::new();
        if purpose == TastePurpose::Home {
            let mut seen_fam: HashSet<String> = HashSet::new();
            let mut per_artist: HashMap<String, usize> = HashMap::new();
            let mut overflow: Vec<Track> = Vec::new();
            let playlist_tracks = lib
                .playlists
                .iter()
                .filter(|pl| pl.shared_by.is_none())
                .flat_map(|pl| pl.tracks.iter());
            for t in lib
                .liked
                .iter()
                .chain(lib.taste.onboarding_tracks.iter())
                .chain(playlist_tracks)
                .chain(lib.recent_tracks().take(25))
            {
                if (hide_explicit && t.maybe_explicit())
                    || self.is_hidden(&t.artist)
                    || self.is_excluded(t)
                {
                    continue;
                }
                let k = song_key(t);
                if !seen_fam.insert(k) {
                    continue;
                }
                let mut slim = t.clone();
                slim.external_ids.clear();
                let ak = normalize_artist(&primary_artist(&slim.artist));
                let cnt = per_artist.entry(ak).or_default();
                if *cnt < 3 {
                    *cnt += 1;
                    familiar_tracks.push(slim);
                    if familiar_tracks.len() >= 48 {
                        break;
                    }
                } else if overflow.len() < 24 {
                    overflow.push(slim);
                }
            }
            for slim in overflow {
                if familiar_tracks.len() >= 48 {
                    break;
                }
                familiar_tracks.push(slim);
            }
        }

        let mut known_track_keys: Vec<String> = Vec::new();
        let mut seen_known: HashSet<String> = HashSet::new();
        for k in extra_exclude_keys
            .iter()
            .cloned()
            .chain(self.snoozed_tracks.iter().cloned())
            .chain(lib.recent_tracks().take(35).map(song_key))
            .chain(lib.liked.iter().take(60).map(song_key))
        {
            if seen_known.insert(k.clone()) {
                known_track_keys.push(k);
                if known_track_keys.len() >= 110 {
                    break;
                }
            }
        }

        let disliked_track_keys: Vec<String> = self
            .disliked_tracks
            .iter()
            .chain(
                self.track_penalties
                    .iter()
                    .filter(|(_, p)| **p >= 0.65)
                    .map(|(k, _)| k),
            )
            .take(80)
            .cloned()
            .collect();

        TasteRecommendRequest {
            purpose,
            positive_artists,
            negative_artists,
            seed_tracks,
            familiar_tracks,
            known_track_keys,
            disliked_track_keys,
            genre_scores,
            mood_scores,
            era_scores,
            avoided_tags,
            version_scores,
            session_pairs,
            session: TasteSessionContext {
                recent_events,
                query_genres,
                query_moods,
                query_eras,
                recent_skip_streak,
                hour,
                is_weekend,
            },
            variety_preference: self.variety_score,
            date_key,
            hide_explicit,
            region: self.region.clone(),
            limit,
            contribute: true,
            misfits: lib.taste.misfit_signals(now_s),
        }
    }

    /// The `n` artists with the most positive weight (normalised names).
    pub fn top_artists(&self, n: usize) -> Vec<String> {
        let mut v: Vec<(&String, &f32)> = self.artists.iter().collect();
        v.sort_by(|a, b| {
            b.1.partial_cmp(a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(b.0))
        });
        v.into_iter().take(n).map(|(a, _)| a.clone()).collect()
    }

    /// Anonymized top positive artist signals (with short-term momentum) for server engine.
    pub fn top_positive_signals(&self, limit: usize) -> Vec<TasteArtistSignal> {
        let mut v: Vec<(&String, &f32)> = self.artists.iter().collect();
        v.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
        v.into_iter()
            .take(limit)
            .map(|(k, w)| TasteArtistSignal {
                artist: self.artist_display.get(k).cloned().unwrap_or_else(|| k.clone()),
                weight: *w,
                recent_weight: self.artist_recent.get(k).copied().filter(|r| *r > 0.05),
            })
            .collect()
    }

    /// Normalized display names of artists to suppress in collaborative recommendations.
    pub fn negative_artists(&self, limit: usize) -> Vec<String> {
        let mut v: Vec<(&String, &f32)> = self
            .artist_affinities
            .iter()
            .filter(|(_, w)| **w <= -0.25)
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(b.1).then_with(|| a.0.cmp(b.0)));
        v.into_iter()
            .take(limit)
            .map(|(k, _)| self.artist_display.get(k).cloned().unwrap_or_else(|| k.clone()))
            .collect()
    }

    /// Genre/mood tags the user avoids, for collaborative suppression.
    pub fn avoided_tags(&self, limit: usize) -> Vec<String> {
        let mut v: Vec<(&String, &f32)> = self
            .genre_scores
            .iter()
            .chain(self.mood_scores.iter())
            .filter(|(_, s)| **s <= -0.25)
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(b.1).then_with(|| a.0.cmp(b.0)));
        v.into_iter().take(limit).map(|(k, _)| k.clone()).collect()
    }

    /// Returns top user artists whose cached tags are missing or stale (> 14 days).
    pub fn missing_tag_artists(&self, lib: &Library, now_s: u64, limit: usize) -> Vec<String> {
        let mut candidates: Vec<(&String, f32)> = self
            .artist_affinities
            .iter()
            .map(|(k, v)| (k, v.abs()))
            .collect();
        candidates.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let mut out = Vec::new();
        for (norm, _) in candidates {
            let fresh = lib
                .taste
                .artist_tags
                .get(norm)
                .is_some_and(|c| {
                    let ttl = if c.genres.is_empty() && c.similar.is_empty() {
                        3600
                    } else {
                        TAG_CACHE_TTL_S
                    };
                    now_s.saturating_sub(c.fetched_at_s) < ttl
                });
            if !fresh {
                let disp = self
                    .artist_display
                    .get(norm)
                    .cloned()
                    .unwrap_or_else(|| norm.clone());
                out.push(disp);
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.artists.is_empty()
    }
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

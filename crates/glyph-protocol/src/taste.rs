//! Shared wire types, canonical genre/mood/era normalization, sonic-similarity
//! tables, and intent signal structures for Glyph's server-first music taste
//! engine (server-powered by default, with strict local-only opt-out).

use crate::Track;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

fn default_true() -> bool {
    true
}

// ------------------------------------------------ tag enrichment wire types

/// Batch request for normalized genre/mood/era/similar tags (`POST /v1/taste/tags`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteTagsRequest {
    #[serde(default)]
    pub artists: Vec<String>,
}

/// Enriched metadata for one artist, cached globally on the server.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArtistTags {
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
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteTagsResponse {
    #[serde(default)]
    pub items: Vec<ArtistTags>,
}

// ------------------------------------------------ collaborative wire types

/// Anonymized artist affinity sent to `/v1/taste/collab` & `/v1/taste/recommend`.
/// Never contains user handles, raw timestamps, or raw playback history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TasteArtistSignal {
    pub artist: String,
    /// Normalized long-term preference strength in `0.0..=1.0`.
    pub weight: f32,
    /// Optional short-term / recent phase strength in `0.0..=1.0` (last ~7 days).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_weight: Option<f32>,
}

/// Signed genre, mood, or era affinity (`-1.0..=1.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TasteTagSignal {
    pub tag: String,
    pub score: f32,
}

/// Request for collaborative artist recommendations (`POST /v1/taste/collab`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteCollabRequest {
    /// User's top liked/listened artists with normalized weights.
    #[serde(default)]
    pub positive: Vec<TasteArtistSignal>,
    /// Artists to exclude from recommendations (hidden, disliked, high-skip).
    #[serde(default)]
    pub negative: Vec<String>,
    /// Genre/mood tags the user avoids (penalized/filtered).
    #[serde(default)]
    pub avoided_tags: Vec<String>,
    /// Optional signed genre affinities for genre-bridge scoring.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genre_scores: Vec<TasteTagSignal>,
    /// Optional signed mood affinities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mood_scores: Vec<TasteTagSignal>,
    /// Anonymized artist pairs completed in the same listening session
    /// (stronger vibe-transition signal than static library overlap).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_pairs: Vec<(String, String)>,
    /// Max recommended artists to return (default 15, max 30).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Whether the server may incorporate this anonymized profile into the
    /// community co-occurrence graph.
    #[serde(default = "default_true")]
    pub contribute: bool,
}

/// One artist recommended by collaborative filtering / community co-occurrence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollabArtistRec {
    pub artist: String,
    /// Recommendation strength (`> 0.0`).
    pub score: f32,
    /// Up to 3 seed artists from the user's profile that drove this match.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub because_of: Vec<String>,
    /// Genres/tags associated with this recommended artist.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    /// Whether this recommendation came from Glyph community co-occurrence
    /// (`true`) or metadata/related-artist cold-start fallback (`false`).
    #[serde(default)]
    pub collaborative: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteCollabResponse {
    #[serde(default)]
    pub recommendations: Vec<CollabArtistRec>,
    /// Approximate number of unique community contributors reflected in matched seeds.
    #[serde(default)]
    pub contributors: u32,
    /// True when collaborative co-occurrence data contributed directly.
    #[serde(default)]
    pub model_ready: bool,
}

// ------------------------------------------------ server-first engine wire types

/// Which surface requested recommendations from `POST /v1/taste/recommend`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TastePurpose {
    /// Home feed recommendations, Daily Mixes, collab recs, and tag enrichment.
    #[default]
    Home,
    /// Session-aware Radio / Autoplay continuation from seed tracks.
    Radio,
    /// Focused fresh discovery list.
    Discovery,
}

/// Real-time inferred user listening intention.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListeningMode {
    #[default]
    Balanced,
    /// Exploring new artists, searching broadly, playing radio/discovery.
    Discovery,
    /// Replaying favorites, rewinding, listening to liked songs / playlists.
    Comfort,
    /// Long uninterrupted completions with focus/ambient/instrumental/lo-fi cues.
    DeepFocus,
    /// Multiple recent plays concentrated on 1–2 artists.
    ArtistDive,
    /// Consecutive rapid skips: current vibe isn't landing, pivot deliberately.
    VibeReset,
    /// High-energy / upbeat / party / workout trajectory.
    HighEnergy,
    /// Late-night / calm / atmospheric wind-down trajectory.
    LateNightWindDown,
}

impl ListeningMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::Discovery => "discovery",
            Self::Comfort => "comfort",
            Self::DeepFocus => "deep_focus",
            Self::ArtistDive => "artist_dive",
            Self::VibeReset => "vibe_reset",
            Self::HighEnergy => "high_energy",
            Self::LateNightWindDown => "late_night_wind_down",
        }
    }
}

/// Outcome of a single recent session event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionEventOutcome {
    #[default]
    Played,
    Completed,
    Replayed,
    Queued,
    Liked,
    Unliked,
    SkippedEarly,
    SkippedMid,
}

/// Where the user started a track from, used to interpret skip/play intention.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionEventContext {
    #[default]
    Unknown,
    /// User deliberately picked a specific track (artist page, album, home card).
    Explicit,
    /// Playing from user's own Liked songs or custom playlist.
    Library,
    /// Passive Radio / Autoplay / Daily Mix / Recommendations.
    Radio,
    /// Picked from Search results.
    Search,
}

/// How a listener said a song does not belong where Glyph put it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MisfitKind {
    /// Removed from a server-made mix or playlist.
    #[default]
    Removed,
    /// Skipped in the first seconds while playing from a server-made mix or queue.
    SkippedEarly,
}

/// "This song does not fit here": one song a listener removed from, or skipped
/// early in, a server-made mix, playlist or radio queue. The server lets it
/// leave that place for this listener at once and, once two different people
/// agree, for everyone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MisfitSignal {
    pub title: String,
    pub artist: String,
    /// The place, in plain words: `genre:hip-hop`, `theme:<theme key>`,
    /// `radio:<artist>`, `mix:discovery`, `mix:time`, `mix:intent`, `mix:weekly`
    /// or `mix:recs`.
    pub context: String,
    /// Canonical genres of that place (at most 3), so the vote also counts for
    /// the genre itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context_genres: Vec<String>,
    #[serde(default)]
    pub kind: MisfitKind,
    /// Days ago (`0..=60`), so no wall-clock time is sent.
    #[serde(default)]
    pub age_days: u16,
}

/// Longest `MisfitSignal::context` the server keeps.
pub const MISFIT_CONTEXT_MAX: usize = 80;
/// Most misfit signals one request carries.
pub const MAX_MISFITS: usize = 40;

/// One compact, anonymized event from the user's current listening session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionEventSignal {
    pub title: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default)]
    pub outcome: SessionEventOutcome,
    #[serde(default)]
    pub context: SessionEventContext,
    /// Minutes ago (`0..=720`), quantized so raw wall-clock timestamps are never sent.
    #[serde(default)]
    pub age_mins: u16,
}

/// Current listening session snapshot for real-time intent understanding.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteSessionContext {
    /// Most recent events first (up to 16, within the active session window).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_events: Vec<SessionEventSignal>,
    /// Canonical genres extracted from recent search queries (never raw query text).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub query_genres: Vec<String>,
    /// Canonical moods extracted from recent search queries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub query_moods: Vec<String>,
    /// Canonical eras extracted from recent search queries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub query_eras: Vec<String>,
    /// Current consecutive manual skip count.
    #[serde(default)]
    pub recent_skip_streak: u8,
    /// Local hour (`0..=23`).
    #[serde(default)]
    pub hour: u8,
    /// Whether today is Saturday or Sunday locally.
    #[serde(default)]
    pub is_weekend: bool,
}

/// A seed track sent to the server engine for candidate retrieval & radio.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteSeedTrack {
    pub title: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default = "default_one")]
    pub weight: f32,
    /// True when this seed came from the active session or explicit radio trigger.
    #[serde(default)]
    pub is_session: bool,
}

fn default_one() -> f32 {
    1.0
}

/// Request to the server-side Taste Engine (`POST /v1/taste/recommend`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteRecommendRequest {
    #[serde(default)]
    pub purpose: TastePurpose,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positive_artists: Vec<TasteArtistSignal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub negative_artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seed_tracks: Vec<TasteSeedTrack>,
    /// Optional compact sample of familiar tracks so the server can blend
    /// 50/50 familiar + fresh Daily Mixes for `purpose = Home`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub familiar_tracks: Vec<Track>,
    /// Normalized `title|artist` song keys already known/recently played.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_track_keys: Vec<String>,
    /// Normalized `title|artist` song keys explicitly disliked or heavily skipped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disliked_track_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genre_scores: Vec<TasteTagSignal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mood_scores: Vec<TasteTagSignal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub era_scores: Vec<TasteTagSignal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub avoided_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub version_scores: BTreeMap<String, f32>,
    /// Anonymized artist pairs completed in the same listening session.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_pairs: Vec<(String, String)>,
    #[serde(default)]
    pub session: TasteSessionContext,
    /// User's natural artist variety preference (`0.0..=1.0`).
    #[serde(default)]
    pub variety_preference: f32,
    /// Local date key (`YYYY-MM-DD`) for deterministic daily rotation.
    #[serde(default)]
    pub date_key: String,
    #[serde(default)]
    pub hide_explicit: bool,
    /// Optional ISO-2 country code (e.g. `"DE"`) for subtle regional lift.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Whether anonymized signals may refine the community co-occurrence graph.
    #[serde(default = "default_true")]
    pub contribute: bool,
    /// Songs the user removed from or skipped early in server-made mixes and
    /// queues lately (newest first, at most [`MAX_MISFITS`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub misfits: Vec<MisfitSignal>,
}

/// One scored and explained track returned by the Taste Engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecommendedTrack {
    pub track: Track,
    pub score: f32,
    /// Machine-readable reason key (`"session_vibe"`, `"collab"`, `"because_of"`,
    /// `"genre_bridge"`, `"mood_match"`, `"vibe_reset"`, `"comfort"`, `"discovery"`).
    #[serde(default)]
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub because_of: Vec<String>,
}

/// Personalized mix card shared between server and local engines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyMix {
    pub id: String,
    /// `"intent"`, `"genre"`, `"time"`, `"discovery"`, `"weekly"` or `"theme"`.
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Deterministic hue `0..360` for subtle card tinting.
    pub accent_hue: u16,
    pub tracks: Vec<Track>,
}

/// Real-time inferred user intention snapshot surfaced in UI and used in scoring.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InferredIntent {
    #[serde(default)]
    pub mode: ListeningMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub focus_genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub focus_moods: Vec<String>,
    /// Target energy level in `0.0..=1.0` (0 = calm/ambient, 1 = intense/high-energy).
    #[serde(default = "default_half")]
    pub energy: f32,
    /// Exploration vs comfort balance in `0.0..=1.0` (0 = comfort, 1 = pure discovery).
    #[serde(default = "default_half")]
    pub novelty: f32,
    /// True when recent consecutive skips triggered an intentional vibe shift.
    #[serde(default)]
    pub vibe_pivot: bool,
}

fn default_half() -> f32 {
    0.5
}

/// Complete response from `POST /v1/taste/recommend`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteRecommendResponse {
    #[serde(default)]
    pub recommendations: Vec<RecommendedTrack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mixes: Vec<DailyMix>,
    #[serde(default)]
    pub collab: TasteCollabResponse,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artist_tags: Vec<ArtistTags>,
    #[serde(default)]
    pub intent: InferredIntent,
    /// `"server"` when computed by the server Taste Engine.
    #[serde(default)]
    pub engine: String,
}

// ------------------------------------------------ onboarding catalog

/// One starter artist offered during onboarding (`GET /v1/taste/onboarding`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OnboardingArtist {
    pub name: String,
    pub genre: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_track: Option<Track>,
}

/// Starter artists and songs offered in the onboarding taste picker.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OnboardingCatalogResponse {
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub artists: Vec<OnboardingArtist>,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

// ------------------------------------------------ canonical tag & era normalization

/// Noise tags frequently returned by community taggers (Last.fm, MusicBrainz)
/// that describe listener bookkeeping rather than musical sound.
const NOISE_TAGS: &[&str] = &[
    "seen live",
    "favorites",
    "favourites",
    "favorite",
    "favourite",
    "loved",
    "awesome",
    "good",
    "great",
    "best",
    "spotify",
    "albums i own",
    "my music",
    "under 2000 listeners",
    "all",
    "music",
    "male vocalists",
    "female vocalists",
    "singer",
    "band",
    "american",
    "british",
    "uk",
    "usa",
    "german",
    "french",
    "swedish",
    "canadian",
    "australian",
    "japanese",
    "korean",
    "russian",
    "polish",
    "spanish",
    "italian",
    "brazilian",
    "check out",
    "to listen",
    "fip",
    "radio",
    "2000s",
    "2010s",
    "2020s",
    "90s",
    "80s",
    "70s",
    "60s",
    "00s",
    "10s",
    "20s",
];

/// Canonical decade/era extraction rules (including German decade notation like `90er`).
const ERA_RULES: &[(&str, &str)] = &[
    ("1960s", "60s"),
    ("60s", "60s"),
    ("60er", "60s"),
    ("1970s", "70s"),
    ("70s", "70s"),
    ("70er", "70s"),
    ("1980s", "80s"),
    ("80s", "80s"),
    ("80er", "80s"),
    ("1990s", "90s"),
    ("90s", "90s"),
    ("90er", "90s"),
    ("2000s", "2000s"),
    ("00s", "2000s"),
    ("2000er", "2000s"),
    ("2010s", "2010s"),
    ("10s", "2010s"),
    ("2010er", "2010s"),
    ("2020s", "2020s"),
    ("20s", "2020s"),
    ("2020er", "2020s"),
];

/// Canonical genre rules: `(needle, canonical_label)`.
/// Compound tags use the longest matching phrase.
const GENRE_RULES: &[(&str, &str)] = &[
    ("electronic dance music", "EDM"),
    ("liquid drum and bass", "Liquid DnB"),
    ("liquid drum & bass", "Liquid DnB"),
    ("liquid drum n bass", "Liquid DnB"),
    ("psychedelic trance", "Psytrance"),
    ("progressive trance", "Progressive Trance"),
    ("industrial techno", "Industrial Techno"),
    ("funk brasileiro", "Brazilian Funk"),
    ("melodic dubstep", "Melodic Dubstep"),
    ("brazilian phonk", "Brazilian Phonk"),
    ("big room house", "Big Room"),
    ("tropical house", "Tropical House"),
    ("happy hardcore", "Happy Hardcore"),
    ("brazilian funk", "Brazilian Funk"),
    ("electro house", "Electro House"),
    ("hyper techno", "Hypertechno"),
    ("funk carioca", "Brazilian Funk"),
    ("future house", "Future House"),
    ("drum n bass", "Drum & Bass"),
    ("drum'n'bass", "Drum & Bass"),
    ("electro pop", "Electropop"),
    ("liquid d&b", "Liquid DnB"),
    ("hardtechno", "Hard Techno"),
    ("psy trance", "Psytrance"),
    ("baile funk", "Brazilian Funk"),
    ("bass house", "Bass House"),
    ("frenchcore", "Frenchcore"),
    ("drum&bass", "Drum & Bass"),
    ("reggaetón", "Reggaeton"),
    ("dance-pop", "Dance Pop"),
    ("neurofunk", "Neurofunk"),
    ("eurodance", "Eurodance"),
    ("dance pop", "Dance Pop"),
    ("breakbeat", "Breakbeat"),
    ("big room", "Big Room"),
    ("gabber", "Gabber"),
    ("d&b", "Drum & Bass"),
    ("ukg", "UK Garage"),
    ("drum and bass", "Drum & Bass"),
    ("drum & bass", "Drum & Bass"),
    ("dnb", "Drum & Bass"),
    ("liquid funk", "Liquid DnB"),
    ("liquid dnb", "Liquid DnB"),
    ("breakcore", "Breakcore"),
    ("jungle", "Jungle"),
    ("psychedelic rock", "Psychedelic"),
    ("psychedelic pop", "Psychedelic"),
    ("neo-psychedelia", "Psychedelic"),
    ("psychedelic", "Psychedelic"),
    ("krautrock", "Psychedelic"),
    ("dream pop", "Dream Pop"),
    ("dreampop", "Dream Pop"),
    ("shoegaze", "Shoegaze"),
    ("synthpop", "Synthpop"),
    ("synth-pop", "Synthpop"),
    ("synth pop", "Synthpop"),
    ("synthwave", "Synthwave"),
    ("retrowave", "Synthwave"),
    ("darkwave", "Darkwave"),
    ("coldwave", "Darkwave"),
    ("chillwave", "Chillwave"),
    ("vaporwave", "Vaporwave"),
    ("post-punk", "Post-Punk"),
    ("post punk", "Post-Punk"),
    ("post-rock", "Post-Rock"),
    ("post rock", "Post-Rock"),
    ("math rock", "Indie Rock"),
    ("midwest emo", "Emo"),
    ("indie rock", "Indie Rock"),
    ("indie pop", "Indie Pop"),
    ("indie folk", "Indie Folk"),
    ("bedroom pop", "Indie Pop"),
    ("alternative rock", "Alternative"),
    ("alt-rock", "Alternative"),
    ("alt rock", "Alternative"),
    ("alternative metal", "Metal"),
    ("alternative r&b", "R&B"),
    ("alt r&b", "R&B"),
    ("alternative", "Alternative"),
    ("indie", "Indie"),
    ("hip-hop", "Hip-Hop"),
    ("hip hop", "Hip-Hop"),
    ("hiphop", "Hip-Hop"),
    ("boom bap", "Hip-Hop"),
    ("conscious hip hop", "Hip-Hop"),
    ("deutschrap", "Deutschrap"),
    ("german rap", "Deutschrap"),
    ("german hip-hop", "Deutschrap"),
    ("german hip hop", "Deutschrap"),
    ("cloud rap", "Trap & Cloud Rap"),
    ("melodic rap", "Melodic Rap"),
    ("trap", "Trap"),
    ("uk drill", "Drill"),
    ("drill", "Drill"),
    ("grime", "Grime"),
    ("rap", "Rap"),
    ("r&b", "R&B"),
    ("rnb", "R&B"),
    ("rhythm and blues", "R&B"),
    ("contemporary r&b", "R&B"),
    ("neo-soul", "Soul"),
    ("neo soul", "Soul"),
    ("soul", "Soul"),
    ("funk", "Funk"),
    ("disco", "Disco"),
    ("nu-disco", "Disco"),
    ("afro house", "Afro House"),
    ("melodic house", "Melodic House"),
    ("deep house", "Deep House"),
    ("tech house", "Tech House"),
    ("french house", "French House"),
    ("progressive house", "Progressive House"),
    ("house", "House"),
    ("hard techno", "Hard Techno"),
    ("melodic techno", "Melodic Techno"),
    ("acid techno", "Acid Techno"),
    ("minimal techno", "Minimal Techno"),
    ("hypertechno", "Hypertechno"),
    ("techno", "Techno"),
    ("hardstyle", "Hardstyle"),
    ("trance", "Trance"),
    ("psytrance", "Psytrance"),
    ("future bass", "Future Bass"),
    ("dubstep", "Dubstep"),
    ("uk garage", "UK Garage"),
    ("2-step", "UK Garage"),
    ("garage", "UK Garage"),
    ("idm", "IDM"),
    ("downtempo", "Downtempo"),
    ("trip-hop", "Trip-Hop"),
    ("trip hop", "Trip-Hop"),
    ("ambient", "Ambient"),
    ("dark ambient", "Ambient"),
    ("lo-fi", "Lo-Fi"),
    ("lofi", "Lo-Fi"),
    ("chillhop", "Lo-Fi"),
    ("edm", "EDM"),
    ("electropop", "Electropop"),
    ("dark pop", "Electropop"),
    ("electro", "Electro"),
    ("electronic", "Electronic"),
    ("electronica", "Electronic"),
    ("hyperpop", "Hyperpop"),
    ("k-pop", "K-Pop"),
    ("kpop", "K-Pop"),
    ("k-r&b", "R&B"),
    ("j-pop", "J-Pop"),
    ("jpop", "J-Pop"),
    ("j-rock", "Rock"),
    ("anime", "J-Pop"),
    ("city pop", "City Pop"),
    ("deutschpop", "Pop"),
    ("german pop", "Pop"),
    ("pop rock", "Pop"),
    ("art pop", "Art Pop"),
    ("chamber pop", "Indie Pop"),
    ("pop", "Pop"),
    ("heavy metal", "Metal"),
    ("death metal", "Death Metal"),
    ("black metal", "Black Metal"),
    ("thrash metal", "Thrash Metal"),
    ("nu metal", "Nu Metal"),
    ("nu-metal", "Nu Metal"),
    ("metalcore", "Metalcore"),
    ("deathcore", "Deathcore"),
    ("progressive metal", "Progressive Metal"),
    ("doom metal", "Metal"),
    ("metal", "Metal"),
    ("hardcore punk", "Punk"),
    ("pop punk", "Pop Punk"),
    ("pop-punk", "Pop Punk"),
    ("punk rock", "Punk"),
    ("skate punk", "Punk"),
    ("punk", "Punk"),
    ("emo", "Emo"),
    ("grunge", "Grunge"),
    ("stoner rock", "Rock"),
    ("deutschrock", "Rock"),
    ("hard rock", "Hard Rock"),
    ("classic rock", "Classic Rock"),
    ("progressive rock", "Progressive Rock"),
    ("prog rock", "Progressive Rock"),
    ("blues rock", "Rock"),
    ("garage rock", "Rock"),
    ("folk rock", "Folk & Acoustic"),
    ("rock", "Rock"),
    ("jazz fusion", "Jazz"),
    ("nu jazz", "Jazz"),
    ("smooth jazz", "Jazz"),
    ("jazz rap", "Hip-Hop"),
    ("jazz", "Jazz"),
    ("blues", "Blues"),
    ("classical", "Classical"),
    ("neoclassical", "Classical"),
    ("orchestral", "Classical"),
    ("soundtrack", "Soundtrack"),
    ("ost", "Soundtrack"),
    ("film score", "Soundtrack"),
    ("video game music", "Soundtrack"),
    ("piano", "Instrumental"),
    ("instrumental", "Instrumental"),
    ("singer-songwriter", "Folk & Acoustic"),
    ("singer songwriter", "Folk & Acoustic"),
    ("acoustic", "Folk & Acoustic"),
    ("folk", "Folk & Acoustic"),
    ("country", "Country"),
    ("americana", "Country"),
    ("reggae", "Reggae"),
    ("dub", "Reggae"),
    ("reggaeton", "Reggaeton"),
    ("latin", "Latin"),
    ("bossa nova", "Bossa Nova"),
    ("afrobeats", "Afrobeats"),
    ("afrobeat", "Afrobeats"),
    ("afropop", "Afrobeats"),
    ("amapiano", "Amapiano"),
    ("dancehall", "Dancehall"),
    ("dance", "Dance"),
    ("drift phonk", "Drift Phonk"),
    ("phonk", "Phonk"),
    ("gospel", "Soul"),
    ("new wave", "New Wave"),
    ("britpop", "Indie Rock"),
];

/// Mood rules mapping raw tags or search query words (EN + DE) to user-facing moods.
const MOOD_TAG_RULES: &[(&str, &str)] = &[
    ("chill", "Chill"),
    ("chillout", "Chill"),
    ("relax", "Chill"),
    ("entspannt", "Chill"),
    ("ruhig", "Chill"),
    ("mellow", "Chill"),
    ("calm", "Chill"),
    ("laid-back", "Chill"),
    ("melanchol", "Melancholic"),
    ("sad", "Melancholic"),
    ("traurig", "Melancholic"),
    ("bittersweet", "Melancholic"),
    ("depressive", "Melancholic"),
    ("heartbreak", "Melancholic"),
    ("dreamy", "Dreamy"),
    ("verträumt", "Dreamy"),
    ("ethereal", "Dreamy"),
    ("hazy", "Dreamy"),
    ("energetic", "Energetic"),
    ("energie", "Energetic"),
    ("upbeat", "Upbeat"),
    ("happy", "Upbeat"),
    ("fröhlich", "Upbeat"),
    ("feel good", "Upbeat"),
    ("gute laune", "Upbeat"),
    ("summer", "Upbeat"),
    ("sommer", "Upbeat"),
    ("party", "Energetic"),
    ("workout", "Energetic"),
    ("training", "Energetic"),
    ("gym", "Energetic"),
    ("hype", "Energetic"),
    ("aggressive", "Intense"),
    ("heavy", "Intense"),
    ("hart", "Intense"),
    ("angry", "Intense"),
    ("dark", "Dark"),
    ("dunkel", "Dark"),
    ("düster", "Dark"),
    ("gothic", "Dark"),
    ("moody", "Dark"),
    ("noir", "Dark"),
    ("atmospheric", "Atmospheric"),
    ("cinematic", "Atmospheric"),
    ("space", "Atmospheric"),
    ("ambient", "Atmospheric"),
    ("focus", "Focus"),
    ("fokus", "Focus"),
    ("study", "Focus"),
    ("lernen", "Focus"),
    ("coding", "Focus"),
    ("konzentration", "Focus"),
    ("work", "Focus"),
    ("night", "Late Night"),
    ("nacht", "Late Night"),
    ("nocturnal", "Late Night"),
    ("midnight", "Late Night"),
    ("late night", "Late Night"),
    ("groovy", "Groovy"),
    ("funky", "Groovy"),
    ("danceable", "Groovy"),
    ("nostalgic", "Nostalgic"),
    ("nostalg", "Nostalgic"),
    ("retro", "Nostalgic"),
    ("vintage", "Nostalgic"),
    ("warm", "Warm"),
    ("cozy", "Warm"),
    ("gemütlich", "Warm"),
    ("intimate", "Warm"),
    ("romantic", "Warm"),
];

/// Default mood associations inferred from canonical genres when explicit mood
/// tags are absent.
const GENRE_MOODS: &[(&str, &[&str])] = &[
    ("Dream Pop", &["Dreamy", "Atmospheric"]),
    ("Shoegaze", &["Dreamy", "Atmospheric"]),
    ("Psychedelic", &["Dreamy", "Groovy"]),
    ("Synthwave", &["Late Night", "Nostalgic"]),
    ("Darkwave", &["Dark", "Late Night"]),
    ("Chillwave", &["Chill", "Dreamy"]),
    ("Vaporwave", &["Nostalgic", "Dreamy"]),
    ("Lo-Fi", &["Chill", "Focus"]),
    ("Ambient", &["Atmospheric", "Focus"]),
    ("Downtempo", &["Chill", "Late Night"]),
    ("Trip-Hop", &["Dark", "Late Night"]),
    ("House", &["Groovy", "Energetic"]),
    ("Techno", &["Energetic", "Dark"]),
    ("Trance", &["Energetic", "Atmospheric"]),
    ("Hardstyle", &["Intense", "Energetic"]),
    ("Drum & Bass", &["Energetic", "Intense"]),
    ("Breakcore", &["Intense", "Energetic"]),
    ("Dubstep", &["Intense", "Dark"]),
    ("UK Garage", &["Groovy", "Late Night"]),
    ("IDM", &["Atmospheric", "Focus"]),
    ("Deep House", &["Groovy", "Chill"]),
    ("Melodic Techno", &["Atmospheric", "Energetic"]),
    ("Hard Techno", &["Intense", "Energetic"]),
    ("Liquid DnB", &["Atmospheric", "Groovy"]),
    ("Future Bass", &["Upbeat", "Atmospheric"]),
    ("Gabber", &["Intense", "Energetic"]),
    ("Frenchcore", &["Intense", "Energetic"]),
    ("Happy Hardcore", &["Energetic", "Upbeat"]),
    ("Electronic", &["Energetic", "Atmospheric"]),
    ("Synthpop", &["Upbeat", "Nostalgic"]),
    ("Electropop", &["Upbeat", "Energetic"]),
    ("Hyperpop", &["Energetic", "Intense"]),
    ("Pop", &["Upbeat"]),
    ("Art Pop", &["Dreamy", "Atmospheric"]),
    ("K-Pop", &["Upbeat", "Energetic"]),
    ("J-Pop", &["Upbeat", "Nostalgic"]),
    ("City Pop", &["Nostalgic", "Groovy"]),
    ("Hip-Hop", &["Groovy", "Energetic"]),
    ("Rap", &["Energetic", "Intense"]),
    ("Grime", &["Intense", "Dark"]),
    ("Trap", &["Dark", "Energetic"]),
    ("Trap & Cloud Rap", &["Late Night", "Atmospheric"]),
    ("Drill", &["Dark", "Intense"]),
    ("Phonk", &["Dark", "Energetic"]),
    ("R&B", &["Warm", "Late Night"]),
    ("Soul", &["Warm", "Groovy"]),
    ("Funk", &["Groovy", "Upbeat"]),
    ("Disco", &["Groovy", "Upbeat"]),
    ("Indie", &["Chill", "Nostalgic"]),
    ("Indie Rock", &["Nostalgic", "Energetic"]),
    ("Indie Pop", &["Dreamy", "Upbeat"]),
    ("Indie Folk", &["Warm", "Melancholic"]),
    ("Folk & Acoustic", &["Warm", "Chill"]),
    ("Country", &["Warm", "Nostalgic"]),
    ("Alternative", &["Melancholic", "Energetic"]),
    ("Post-Punk", &["Dark", "Melancholic"]),
    ("Post-Rock", &["Atmospheric", "Melancholic"]),
    ("Rock", &["Energetic"]),
    ("Punk", &["Intense", "Energetic"]),
    ("Emo", &["Melancholic", "Intense"]),
    ("Grunge", &["Dark", "Intense"]),
    ("Metal", &["Intense", "Dark"]),
    ("Metalcore", &["Intense"]),
    ("Jazz", &["Chill", "Warm"]),
    ("Blues", &["Warm", "Melancholic"]),
    ("Bossa Nova", &["Chill", "Warm"]),
    ("Classical", &["Focus", "Atmospheric"]),
    ("Soundtrack", &["Atmospheric", "Focus"]),
    ("Instrumental", &["Focus", "Chill"]),
    ("Reggae", &["Chill", "Warm"]),
    ("Dancehall", &["Groovy", "Upbeat"]),
    ("Latin", &["Upbeat", "Groovy"]),
    ("Afrobeats", &["Groovy", "Upbeat"]),
    ("Dance", &["Energetic", "Upbeat"]),
    ("New Wave", &["Nostalgic", "Upbeat"]),
];

/// Returns default moods associated with a canonical genre.
pub fn genre_default_moods(genre: &str) -> &'static [&'static str] {
    GENRE_MOODS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(genre))
        .map(|(_, moods)| *moods)
        .or_else(|| genre_parent(genre).map(genre_default_moods))
        .unwrap_or(&[])
}

/// Approximate `(energy, valence)` coordinates in `0.0..=1.0` for canonical moods,
/// used to gauge sonic/emotional continuity and vibe pivots.
pub fn mood_energy_valence(mood: &str) -> (f32, f32) {
    match mood {
        "Intense" => (0.95, 0.28),
        "Energetic" => (0.86, 0.72),
        "Upbeat" => (0.76, 0.90),
        "Groovy" => (0.70, 0.78),
        "Dark" => (0.60, 0.18),
        "Nostalgic" => (0.45, 0.55),
        "Warm" => (0.42, 0.74),
        "Melancholic" => (0.35, 0.22),
        "Late Night" => (0.38, 0.40),
        "Dreamy" => (0.34, 0.56),
        "Atmospheric" => (0.32, 0.46),
        "Chill" => (0.26, 0.65),
        "Focus" => (0.22, 0.52),
        _ => (0.50, 0.50),
    }
}

/// Pairwise genre-family similarity table `(a, b, similarity)` for closely related
/// genres so recommendations and mixes smoothly bridge adjacent scenes.
const GENRE_NEIGHBORS: &[(&str, &str, f32)] = &[
    // Indie / Dream / Shoegaze / Alt
    ("Dream Pop", "Shoegaze", 0.85),
    ("Dream Pop", "Indie Pop", 0.78),
    ("Dream Pop", "Chillwave", 0.75),
    ("Dream Pop", "Indie", 0.70),
    ("Dream Pop", "Psychedelic", 0.68),
    ("Dream Pop", "Art Pop", 0.65),
    ("Shoegaze", "Post-Punk", 0.65),
    ("Shoegaze", "Post-Rock", 0.68),
    ("Shoegaze", "Alternative", 0.62),
    ("Indie", "Indie Rock", 0.84),
    ("Indie", "Indie Pop", 0.84),
    ("Indie", "Indie Folk", 0.76),
    ("Indie", "Alternative", 0.74),
    ("Indie Rock", "Alternative", 0.80),
    ("Indie Rock", "Rock", 0.72),
    ("Indie Rock", "Post-Punk", 0.70),
    ("Indie Pop", "Electropop", 0.68),
    ("Indie Pop", "Synthpop", 0.66),
    ("Indie Pop", "Pop", 0.65),
    ("Indie Folk", "Folk & Acoustic", 0.88),
    ("Post-Punk", "Darkwave", 0.80),
    ("Post-Punk", "New Wave", 0.76),
    ("Post-Punk", "Alternative", 0.65),
    ("Post-Rock", "Ambient", 0.65),
    ("Psychedelic", "Rock", 0.62),
    ("Psychedelic", "Funk", 0.58),
    // Electronic / Club / Synth
    ("Electronic", "House", 0.78),
    ("Electronic", "Techno", 0.72),
    ("Electronic", "Electropop", 0.75),
    ("Electronic", "Downtempo", 0.72),
    ("Electronic", "IDM", 0.76),
    ("Electronic", "Drum & Bass", 0.68),
    ("Electronic", "UK Garage", 0.72),
    ("Electronic", "Dance", 0.78),
    ("Electronic", "Synthpop", 0.70),
    ("Electronic", "Synthwave", 0.70),
    ("Electronic", "Trance", 0.70),
    ("House", "Techno", 0.74),
    ("House", "Disco", 0.76),
    ("House", "UK Garage", 0.76),
    ("House", "Dance", 0.82),
    ("House", "EDM", 0.80),
    ("Dance", "Disco", 0.78),
    ("Dance", "EDM", 0.82),
    ("Techno", "Trance", 0.74),
    ("Techno", "Hardstyle", 0.72),
    ("Techno", "Darkwave", 0.60),
    ("Drum & Bass", "UK Garage", 0.72),
    ("Drum & Bass", "Dubstep", 0.74),
    ("Drum & Bass", "Breakcore", 0.76),
    ("Synthpop", "Synthwave", 0.82),
    ("Synthpop", "New Wave", 0.82),
    ("Synthpop", "Electropop", 0.80),
    ("Synthpop", "City Pop", 0.68),
    ("Synthwave", "Darkwave", 0.76),
    ("Synthwave", "Chillwave", 0.72),
    ("Chillwave", "Vaporwave", 0.74),
    ("Chillwave", "Lo-Fi", 0.70),
    ("Downtempo", "Trip-Hop", 0.82),
    ("Downtempo", "Ambient", 0.74),
    ("Downtempo", "Lo-Fi", 0.74),
    ("Ambient", "Instrumental", 0.72),
    ("Ambient", "Classical", 0.62),
    ("Ambient", "Soundtrack", 0.68),
    ("Hyperpop", "Electropop", 0.70),
    // Hip-Hop / Rap / R&B / Soul
    ("Hip-Hop", "Rap", 0.88),
    ("Hip-Hop", "Trap", 0.78),
    ("Hip-Hop", "Trap & Cloud Rap", 0.76),
    ("Hip-Hop", "Lo-Fi", 0.62),
    ("Hip-Hop", "R&B", 0.66),
    ("Hip-Hop", "Soul", 0.62),
    ("Rap", "Trap", 0.82),
    ("Rap", "Drill", 0.80),
    ("Rap", "Grime", 0.78),
    ("Rap", "Trap & Cloud Rap", 0.80),
    ("Trap", "Drill", 0.78),
    ("Trap", "Trap & Cloud Rap", 0.84),
    ("Trap", "Phonk", 0.72),
    ("R&B", "Soul", 0.85),
    ("R&B", "Pop", 0.64),
    ("R&B", "Funk", 0.68),
    ("Soul", "Funk", 0.80),
    ("Soul", "Jazz", 0.64),
    ("Soul", "Blues", 0.68),
    ("Funk", "Disco", 0.82),
    ("Funk", "City Pop", 0.72),
    // Rock / Punk / Metal
    ("Rock", "Alternative", 0.78),
    ("Rock", "Grunge", 0.78),
    ("Rock", "Punk", 0.72),
    ("Rock", "Metal", 0.68),
    ("Rock", "Blues", 0.64),
    ("Alternative", "Grunge", 0.82),
    ("Alternative", "Emo", 0.72),
    ("Punk", "Emo", 0.78),
    ("Punk", "Metalcore", 0.65),
    ("Metal", "Metalcore", 0.84),
    ("Metal", "Grunge", 0.65),
    // Pop / Global
    ("Pop", "Electropop", 0.82),
    ("Pop", "Dance Pop", 0.75),
    ("Pop", "Dance", 0.55),
    ("Pop", "Disco", 0.70),
    ("Pop", "Art Pop", 0.72),
    ("Pop", "K-Pop", 0.72),
    ("Pop", "J-Pop", 0.68),
    ("J-Pop", "City Pop", 0.74),
    ("J-Pop", "K-Pop", 0.66),
    ("Latin", "Dancehall", 0.72),
    ("Latin", "Afrobeats", 0.68),
    ("Afrobeats", "Dancehall", 0.78),
    ("Afrobeats", "Reggae", 0.65),
    ("Reggae", "Dancehall", 0.80),
    // Jazz / Classical / Acoustic
    ("Jazz", "Bossa Nova", 0.80),
    ("Jazz", "Blues", 0.74),
    ("Jazz", "Lo-Fi", 0.68),
    ("Jazz", "Instrumental", 0.66),
    ("Classical", "Soundtrack", 0.82),
    ("Classical", "Instrumental", 0.80),
    ("Soundtrack", "Instrumental", 0.78),
    ("Folk & Acoustic", "Country", 0.72),
];

/// A subgenre can stand in for its parent in mixes without both taking a
/// share of the same artist in the listening stats.
pub fn genre_parent(genre: &str) -> Option<&'static str> {
    Some(match genre {
        "Deep House" | "Tech House" | "Afro House" | "Melodic House" | "Progressive House"
        | "French House" | "Tropical House" | "Future House" | "Bass House" | "Electro House"
        | "Big Room" => "House",
        "Hard Techno" | "Melodic Techno" | "Acid Techno" | "Minimal Techno"
        | "Industrial Techno" | "Hypertechno" => "Techno",
        "Psytrance" | "Progressive Trance" => "Trance",
        "Liquid DnB" | "Neurofunk" | "Jungle" => "Drum & Bass",
        "Melodic Dubstep" => "Dubstep",
        "Eurodance" | "Dance Pop" | "House" => "Dance",
        "Electro" | "Future Bass" | "Breakbeat" | "Gabber" | "Happy Hardcore" | "Frenchcore"
        | "Hardstyle" | "Techno" | "Trance" | "Drum & Bass" | "Dubstep" | "UK Garage" => "EDM",
        "IDM" | "Breakcore" | "Downtempo" | "Trip-Hop" | "Ambient"
        | "Synthwave" | "Chillwave" | "Vaporwave" | "Electropop" | "Synthpop" | "Hyperpop"
        | "Phonk" | "Dance" | "EDM" => "Electronic",
        "Drift Phonk" | "Brazilian Phonk" => "Phonk",
        "Brazilian Funk" => "Funk",
        "Deutschrap" | "Melodic Rap" => "Rap",
        "Reggaeton" => "Latin",
        "Amapiano" => "Afrobeats",
        "Pop Punk" => "Punk",
        "Nu Metal" | "Death Metal" | "Black Metal" | "Thrash Metal" | "Progressive Metal"
        | "Metalcore" => "Metal",
        "Deathcore" => "Metalcore",
        "Hard Rock" | "Progressive Rock" | "Classic Rock" => "Rock",
        _ => return None,
    })
}

fn genre_ancestors(genre: &str) -> impl Iterator<Item = &'static str> {
    std::iter::successors(genre_parent(genre), |p| genre_parent(p))
}

fn prefer_specific_genres(genres: &mut Vec<String>) {
    if genres.len() > 1 {
        let mut redundant: HashSet<&'static str> = genres.iter().flat_map(|g| genre_ancestors(g)).collect();
        // When a specific EDM subgenre (Techno, Drum & Bass, Dubstep, etc.) is present,
        // drop coarse "Dance" tags from providers like Deezer.
        if redundant.contains("EDM") {
            redundant.insert("Dance");
        }
        genres.retain(|g| !redundant.contains(g.as_str()));
    }
}

/// Recover specific styles from provider tags saved by older clients and servers.
/// The clean tag list can be truncated, so keep any other known genres too.
pub fn artist_genres(norm: &str, cached: &[String], tags: &[String]) -> Vec<String> {
    let mut genres = Vec::new();
    for g in tags.iter().filter_map(|t| exact_genre(t)).chain(cached.iter().map(String::as_str)) {
        if !genres.iter().any(|label| label == g) {
            genres.push(g.to_owned());
        }
    }
    prefer_specific_genres(&mut genres);
    if let Some(known) = builtin_artist_genres(norm) {
        if genres.iter().all(|g| matches!(g.as_str(), "Electronic" | "Dance" | "EDM")) {
            return known.iter().map(|g| g.to_string()).collect();
        }
        // A provider may only know the parent, for example House for Daft Punk.
        if let Some(primary) = known.first() {
            if genre_parent(primary).is_some_and(|p| genres.iter().any(|g| g == p)) {
                genres.insert(0, primary.to_string());
                prefer_specific_genres(&mut genres);
            }
        }
    }
    genres.truncate(6);
    genres
}

/// Soft similarity between two canonical genres in `0.0..=1.0`.
pub fn genre_similarity(a: &str, b: &str) -> f32 {
    if a.eq_ignore_ascii_case(b) {
        return 1.0;
    }
    for &(x, y, sim) in GENRE_NEIGHBORS {
        if (x.eq_ignore_ascii_case(a) && y.eq_ignore_ascii_case(b))
            || (x.eq_ignore_ascii_case(b) && y.eq_ignore_ascii_case(a))
        {
            return sim;
        }
    }
    let pa = genre_parent(a);
    let pb = genre_parent(b);
    if pa.is_some_and(|p| p.eq_ignore_ascii_case(b)) || pb.is_some_and(|p| p.eq_ignore_ascii_case(a)) {
        return 0.86;
    }
    if genre_ancestors(a).skip(1).any(|p| p.eq_ignore_ascii_case(b))
        || genre_ancestors(b).skip(1).any(|p| p.eq_ignore_ascii_case(a))
    {
        return 0.68;
    }
    if pa == pb && !matches!(pa, None | Some("Electronic" | "Dance" | "EDM")) {
        return 0.70;
    }
    0.0
}

/// Minimum directional [`mix_genre_fit`] score required for a track to enter a
/// genre Daily Mix or searched genre Theme Mix.
pub const MIX_GENRE_FIT_THRESHOLD: f32 = 0.72;

fn is_broad_umbrella(genre: &str) -> bool {
    matches!(
        genre.to_ascii_lowercase().as_str(),
        "electronic" | "pop" | "rock" | "alternative" | "indie"
    )
}

fn is_umbrella_or_club_hub(genre: &str) -> bool {
    is_broad_umbrella(genre)
        || matches!(genre.to_ascii_lowercase().as_str(), "dance" | "edm")
}

fn direct_genre_fit(track_genre: &str, target_genre: &str) -> f32 {
    if track_genre.eq_ignore_ascii_case(target_genre) {
        return 1.0;
    }
    if genre_parent(track_genre).is_some_and(|p| p.eq_ignore_ascii_case(target_genre)) {
        return 0.92;
    }
    if let Some(depth) = genre_ancestors(track_genre)
        .skip(1)
        .position(|p| p.eq_ignore_ascii_case(target_genre))
    {
        return if depth == 0 { 0.82 } else { 0.76 };
    }
    0.0
}

fn neighbor_genre_fit(a: &str, b: &str) -> f32 {
    for &(x, y, sim) in GENRE_NEIGHBORS {
        if (x.eq_ignore_ascii_case(a) && y.eq_ignore_ascii_case(b))
            || (x.eq_ignore_ascii_case(b) && y.eq_ignore_ascii_case(a))
        {
            return sim;
        }
    }
    let pa = genre_parent(a);
    let pb = genre_parent(b);
    if pa == pb && pa.is_some_and(|p| !is_umbrella_or_club_hub(p)) {
        return 0.74;
    }
    0.0
}

/// Directional fit of a single track genre inside a mix or theme targeting
/// `target_genre` (`0.0..=1.0`).
///
/// Specific subgenres fit broader parent mixes (`Deep House` -> `House`, `Dance`,
/// or `Electronic`), whereas broad umbrella tags (`Electronic`, `Pop`, `Rock`,
/// `Alternative`, `Indie`) never qualify a track for a narrower subgenre mix.
pub fn genre_fit_for_target(track_genre: &str, target_genre: &str) -> f32 {
    let direct = direct_genre_fit(track_genre, target_genre);
    if direct > 0.0 {
        return direct;
    }
    if genre_ancestors(target_genre).any(|p| p.eq_ignore_ascii_case(track_genre)) {
        return 0.0;
    }
    if is_broad_umbrella(track_genre) && !is_broad_umbrella(target_genre) {
        return 0.0;
    }
    let neigh = neighbor_genre_fit(track_genre, target_genre);
    if neigh > 0.0 {
        return neigh;
    }
    if let Some(parent) = genre_parent(track_genre) {
        if !is_umbrella_or_club_hub(parent) {
            let p_neigh = neighbor_genre_fit(parent, target_genre);
            if p_neigh >= 0.78 {
                return p_neigh * 0.92;
            }
        }
    }
    0.0
}

/// Evaluates how well a track with rank-ordered `track_genres` fits a mix
/// targeting `target_genre`. Returns `(score, is_direct)` where `is_direct`
/// is true when one of the artist's top 3 genres is an exact match or subgenre
/// of `target_genre` (not merely a lateral neighbor).
pub fn mix_genre_fit(track_genres: &[String], target_genre: &str) -> (f32, bool) {
    let mut best = 0.0f32;
    let mut is_direct = false;
    for (idx, g) in track_genres.iter().enumerate() {
        let rank_w = match idx {
            0 => 1.0,
            1 => 0.90,
            2 => 0.78,
            _ => 0.62,
        };
        let direct = direct_genre_fit(g, target_genre);
        if idx < 3 && direct >= 0.76 {
            is_direct = true;
        }
        let fit = if direct > 0.0 {
            direct
        } else {
            genre_fit_for_target(g, target_genre)
        };
        let weighted = fit * rank_w;
        if weighted > best {
            best = weighted;
        }
    }
    (best, is_direct)
}

/// Expected energy (`0.0..=1.0`) of a canonical genre from its default moods.
pub fn genre_energy_target(genre: &str) -> Option<f32> {
    let moods = genre_default_moods(genre);
    if moods.is_empty() {
        return None;
    }
    let sum: f32 = moods.iter().map(|m| mood_energy_valence(m).0).sum();
    Some(sum / moods.len() as f32)
}

/// Soft similarity between two canonical moods in `0.0..=1.0`, based on
/// explicit mood adjacency and continuous energy/valence proximity.
pub fn mood_similarity(a: &str, b: &str) -> f32 {
    if a.eq_ignore_ascii_case(b) {
        return 1.0;
    }
    let (ea, va) = mood_energy_valence(a);
    let (eb, vb) = mood_energy_valence(b);
    let dist = ((ea - eb).powi(2) + (va - vb).powi(2)).sqrt();
    // Smooth cosine-like decay: distance 0 -> 1.0, distance >= 0.65 -> 0.0.
    (1.0 - dist / 0.65).clamp(0.0, 0.85)
}

/// Built-in genre lookup for well-known artists across global & European
/// scenes so cold-start, offline, and newly started servers immediately understand
/// artist genres & moods without waiting on upstream APIs.
pub fn builtin_artist_genres(norm_artist: &str) -> Option<&'static [&'static str]> {
    Some(match norm_artist {
        "tame impala" => &["Psychedelic", "Indie", "Dream Pop"],
        "arctic monkeys" => &["Indie Rock", "Alternative", "Rock"],
        "men i trust" => &["Dream Pop", "Indie Pop", "Chillwave"],
        "daft punk" => &["French House", "Disco"],
        "fred again" => &["House", "UK Garage"],
        "kaytranada" => &["House", "R&B"],
        "kendrick lamar" => &["Hip-Hop", "Rap"],
        "tyler" | "tyler the creator" => &["Hip-Hop", "Alternative", "Soul"],
        "travis scott" => &["Trap", "Hip-Hop"],
        "frank ocean" => &["R&B", "Soul", "Alternative"],
        "sza" => &["R&B", "Soul", "Pop"],
        "weeknd" | "the weeknd" => &["Pop", "R&B", "Synthpop"],
        "billie eilish" => &["Pop", "Alternative", "Electropop"],
        "dua lipa" => &["Pop", "Disco", "Dance"],
        "radiohead" => &["Alternative", "Indie Rock", "Art Pop"],
        "linkin park" => &["Rock", "Alternative", "Metal"],
        "metallica" => &["Metal", "Rock"],
        "deftones" => &["Metal", "Shoegaze", "Alternative"],
        "miles davis" => &["Jazz"],
        "nujabes" => &["Lo-Fi", "Hip-Hop", "Jazz"],
        "lana del rey" => &["Dream Pop", "Indie Pop", "Pop"],
        "bon iver" => &["Indie Folk", "Folk & Acoustic", "Indie"],
        "bad bunny" => &["Latin", "Trap"],
        "burna boy" => &["Afrobeats", "Pop"],
        "hans zimmer" => &["Soundtrack", "Classical"],
        "ludovico einaudi" => &["Classical", "Instrumental"],
        "gorillaz" => &["Alternative", "Hip-Hop"],
        "flume" => &["Future Bass", "Downtempo"],
        "khruangbin" => &["Psychedelic", "Funk", "Soul"],
        "crumb" => &["Psychedelic", "Indie", "Jazz"],
        "m83" => &["Synthpop", "Dream Pop"],
        "beach house" => &["Dream Pop", "Shoegaze", "Indie"],
        "mac demarco" => &["Indie", "Indie Rock", "Dream Pop"],
        "clairo" => &["Indie Pop", "Dream Pop"],
        "kanye west" | "ye" => &["Hip-Hop", "Rap"],
        "drake" => &["Hip-Hop", "R&B", "Pop"],
        "pink floyd" => &["Rock", "Psychedelic"],
        "nirvana" => &["Grunge", "Rock", "Alternative"],
        "taylor swift" => &["Pop", "Indie Folk"],
        "justice" => &["French House", "Electro", "Disco"],
        "disclosure" => &["House", "UK Garage"],
        "bicep" => &["House", "Breakbeat", "Techno"],
        "four tet" => &["IDM", "House"],
        "aphex twin" => &["IDM", "Ambient"],
        "boards of canada" => &["IDM", "Ambient", "Downtempo"],
        "bonobo" => &["Downtempo", "Trip-Hop"],
        "massive attack" => &["Trip-Hop", "Downtempo"],
        "portishead" => &["Trip-Hop", "Downtempo", "Alternative"],
        "burial" => &["UK Garage", "Dubstep", "Ambient"],
        "charlotte de witte" => &["Acid Techno"],
        "amelie lens" => &["Techno"],
        "peggy gou" => &["House", "Techno"],
        "paul kalkbrenner" => &["Melodic Techno"],
        "skrillex" => &["Dubstep", "Electro House"],
        "deadmau5" => &["Progressive House", "Electro House"],
        "avicii" => &["Progressive House", "Dance Pop"],
        "martin garrix" => &["Big Room", "Progressive House"],
        "kygo" => &["Tropical House", "Dance Pop"],
        "fisher" => &["Tech House"],
        "dom dolla" => &["Tech House"],
        "black coffee" => &["Afro House"],
        "boris brejcha" => &["Minimal Techno"],
        "anyma" => &["Melodic Techno"],
        "armin van buuren" => &["Trance"],
        "sub focus" => &["Drum & Bass"],
        "pendulum" => &["Drum & Bass", "Rock"],
        "netsky" => &["Liquid DnB"],
        "noisia" => &["Neurofunk", "Dubstep"],
        "the prodigy" | "prodigy" => &["Breakbeat", "Rock"],
        "illenium" => &["Melodic Dubstep", "Future Bass"],
        "kordhell" => &["Drift Phonk"],
        "interworld" => &["Drift Phonk"],
        "headhunterz" => &["Hardstyle"],
        "charli xcx" => &["Hyperpop", "Electropop", "Pop"],
        "lorde" => &["Electropop", "Indie Pop", "Art Pop"],
        "fka twigs" => &["Art Pop", "R&B"],
        "bjork" => &["Art Pop", "Alternative"],
        "slowdive" => &["Shoegaze", "Dream Pop"],
        "my bloody valentine" => &["Shoegaze", "Alternative"],
        "cigarettes after sex" => &["Dream Pop", "Ambient", "Indie"],
        "the smiths" | "smiths" => &["Indie Rock", "Post-Punk", "New Wave"],
        "the cure" | "cure" => &["Post-Punk", "New Wave", "Darkwave"],
        "joy division" => &["Post-Punk", "Darkwave"],
        "depeche mode" => &["Synthpop", "Darkwave", "New Wave"],
        "the strokes" | "strokes" => &["Indie Rock", "Rock", "Alternative"],
        "tame" | "pond" => &["Psychedelic", "Indie Rock"],
        "mgmt" => &["Psychedelic", "Synthpop", "Indie"],
        "phoenix" => &["Indie Pop", "Synthpop", "Indie Rock"],
        "vampire weekend" => &["Indie Rock", "Indie Pop"],
        "phoebe bridgers" => &["Indie Folk", "Indie Rock"],
        "mitski" => &["Indie Rock", "Art Pop", "Alternative"],
        "j cole" => &["Hip-Hop", "Rap"],
        "playboi carti" => &["Trap", "Hip-Hop"],
        "mf doom" => &["Hip-Hop", "Rap"],
        "outkast" => &["Hip-Hop", "Funk", "Soul"],
        "mac miller" => &["Hip-Hop", "Jazz", "Soul"],
        "anderson paak" => &["R&B", "Funk", "Soul"],
        "daniel caesar" => &["R&B", "Soul"],
        "steve lacy" => &["R&B", "Funk", "Indie"],
        "bring me the horizon" => &["Metalcore", "Rock", "Alternative"],
        "rammstein" => &["Metal", "Rock"],
        "kraftklub" => &["Indie Rock", "Rock"],
        "annenmaykantereit" => &["Indie", "Pop", "Rock"],
        "provinz" => &["Indie Pop", "Indie"],
        "apache 207" => &["Deutschrap", "Pop"],
        "pashanim" => &["Deutschrap", "Hip-Hop"],
        "cro" => &["Deutschrap", "Pop"],
        "peter fox" => &["Hip-Hop", "Dancehall", "Pop"],
        "seeed" => &["Dancehall", "Reggae", "Hip-Hop"],
        "nina chuba" => &["Pop", "Rap"],
        "kiz" | "k i z" => &["Deutschrap", "Hip-Hop"],
        "alligatoah" => &["Deutschrap", "Hip-Hop", "Pop"],
        "casper" => &["Deutschrap", "Indie Rock", "Alternative"],
        "bill evans" => &["Jazz", "Instrumental"],
        "john coltrane" => &["Jazz"],
        "robert glasper" => &["Jazz", "R&B", "Hip-Hop"],
        "badbadnotgood" => &["Jazz", "Hip-Hop", "Soul"],
        "j dilla" => &["Hip-Hop", "Lo-Fi", "Jazz"],
        "tatsuro yamashita" => &["City Pop", "Funk", "Pop"],
        "yoasobi" => &["J-Pop", "Pop"],
        "newjeans" => &["K-Pop", "R&B", "UK Garage"],
        "bts" => &["K-Pop", "Pop"],
        "blackpink" => &["K-Pop", "Pop"],
        "rosalia" => &["Latin", "Pop", "Art Pop"],
        "stromae" => &["Electropop", "Hip-Hop", "Dance"],
        "kavinsky" => &["Synthwave"],
        "perturbator" => &["Synthwave", "Darkwave"],
        "the midnight" | "midnight" => &["Synthwave", "Synthpop"],
        "system of a down" => &["Metal", "Alternative", "Rock"],
        "tool" => &["Metal", "Rock"],
        "foo fighters" => &["Rock", "Alternative"],
        "red hot chili peppers" => &["Rock", "Funk", "Alternative"],
        "queen" => &["Rock", "Pop"],
        "fleetwood mac" => &["Rock", "Pop", "Folk & Acoustic"],
        "david bowie" => &["Rock", "Art Pop", "New Wave"],
        "bob marley" => &["Reggae"],
        _ => return None,
    })
}

fn clean_tag(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .replace(['_', '\t', '\n', '\r'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn match_era(tag: &str) -> Option<&'static str> {
    for &(needle, era) in ERA_RULES {
        if tag == needle {
            return Some(era);
        }
    }
    let padded = format!(" {} ", tag.replace(['-', '/'], " "));
    for &(needle, era) in ERA_RULES {
        if padded.contains(&format!(" {needle} ")) {
            return Some(era);
        }
    }
    None
}

fn is_noise(tag: &str, artist_lower: &str) -> bool {
    if tag.len() < 2 || tag.len() > 40 {
        return true;
    }
    if tag.chars().all(|c| c.is_ascii_digit() || c == 's' || c == '-') {
        return true;
    }
    if !artist_lower.is_empty() {
        let t_bare = tag.strip_prefix("the ").unwrap_or(tag);
        let a_bare = artist_lower.strip_prefix("the ").unwrap_or(artist_lower);
        if tag == artist_lower || (!t_bare.is_empty() && t_bare == a_bare) {
            return true;
        }
    }
    NOISE_TAGS.contains(&tag)
}

fn exact_genre(tag: &str) -> Option<&'static str> {
    static RULES: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    let rules = RULES.get_or_init(|| GENRE_RULES.iter().copied().collect());
    rules.get(tag).copied().or_else(|| {
        if tag.contains(['-', '/']) {
            rules.get(tag.replace(['-', '/'], " ").as_str()).copied()
        } else {
            None
        }
    })
}

fn match_genre(tag: &str) -> Option<&'static str> {
    if let Some(canonical) = exact_genre(tag) {
        return Some(canonical);
    }
    // Word-level containment fallback for compound tags like "french indie pop" or "uk rap".
    let padded = format!(" {tag} ");
    let dehyphen = format!(" {} ", tag.replace(['-', '/'], " "));
    GENRE_RULES.iter()
        .filter(|(needle, _)| {
            let token = format!(" {needle} ");
            padded.contains(&token) || dehyphen.contains(&token)
        })
        .max_by_key(|(needle, _)| needle.len())
        .map(|&(_, label)| label)
}

fn match_mood(tag: &str) -> Option<&'static str> {
    let padded = format!(" {} ", tag.replace(['-', '/'], " "));
    let words: Vec<&str> = padded.split_whitespace().collect();
    for &(needle, mood) in MOOD_TAG_RULES {
        if tag == needle || padded.contains(&format!(" {needle} ")) {
            return Some(mood);
        }
        if needle.len() >= 5 && words.iter().any(|w| w.starts_with(needle)) {
            return Some(mood);
        }
    }
    None
}

/// Extracts canonical decade/era labels (`"80s"`, `"90s"`, `"2000s"`, ...) from raw tags.
pub fn extract_eras(raw_tags: &[String]) -> Vec<String> {
    let mut eras = Vec::new();
    let mut seen = HashSet::new();
    for raw in raw_tags {
        let tag = clean_tag(raw);
        if let Some(era) = match_era(&tag) {
            if eras.len() < 3 && seen.insert(era) {
                eras.push(era.to_string());
            }
        }
    }
    eras
}

/// Normalizes raw provider tags into `(genres, moods, eras, clean_tags)`.
pub fn classify_tags_full(
    raw_tags: &[String],
    artist_name: &str,
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let artist_lower = clean_tag(artist_name);
    let mut genres: Vec<String> = Vec::new();
    let mut moods: Vec<String> = Vec::new();
    let mut eras: Vec<String> = Vec::new();
    let mut clean: Vec<String> = Vec::new();
    let mut seen_g = HashSet::new();
    let mut seen_m: HashSet<String> = HashSet::new();
    let mut seen_e: HashSet<String> = HashSet::new();
    let mut seen_c: HashSet<String> = HashSet::new();

    for raw in raw_tags {
        let tag = clean_tag(raw);
        if let Some(era) = match_era(&tag) {
            if eras.len() < 3 && seen_e.insert(era.to_string()) {
                eras.push(era.to_string());
            }
        }
        if is_noise(&tag, &artist_lower) {
            continue;
        }
        if let Some(g) = match_genre(&tag) {
            if seen_g.insert(g) {
                genres.push(g.to_string());
            }
        }
        if let Some(m) = match_mood(&tag) {
            if moods.len() < 5 && seen_m.insert(m.to_string()) {
                moods.push(m.to_string());
            }
        }
        if clean.len() < 10 && seen_c.insert(tag.clone()) {
            clean.push(tag);
        }
    }

    prefer_specific_genres(&mut genres);
    genres.truncate(6);

    // Fill moods from canonical genres if provider returned genres without mood words.
    if moods.len() < 3 {
        for g in &genres {
            for &m in genre_default_moods(g) {
                if moods.len() >= 4 {
                    break;
                }
                if seen_m.insert(m.to_string()) {
                    moods.push(m.to_string());
                }
            }
        }
    }

    (genres, moods, eras, clean)
}

/// Normalizes a list of raw provider tags (e.g. from Last.fm, Deezer, or
/// MusicBrainz) into deduplicated `(genres, moods, clean_tags)`.
pub fn classify_tags(
    raw_tags: &[String],
    artist_name: &str,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (genres, moods, _, clean) = classify_tags_full(raw_tags, artist_name);
    (genres, moods, clean)
}

fn collapse_repeats(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev: Option<char> = None;
    for ch in s.chars() {
        if prev != Some(ch) {
            out.push(ch);
            prev = Some(ch);
        }
    }
    out
}

/// Bounded optimal string alignment (Damerau-Levenshtein) distance.
/// Returns `max_dist + 1` as soon as the bound is exceeded.
fn damerau_levenshtein(a: &str, b: &str, max_dist: usize) -> usize {
    if a == b {
        return 0;
    }
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let (la, lb) = (ac.len(), bc.len());
    if la.abs_diff(lb) > max_dist {
        return max_dist + 1;
    }
    if la == 0 {
        return lb;
    }
    if lb == 0 {
        return la;
    }
    let mut prev_prev = vec![0usize; lb + 1];
    let mut prev: Vec<usize> = (0..=lb).collect();
    let mut cur = vec![0usize; lb + 1];
    for i in 1..=la {
        cur[0] = i;
        let mut row_min = i;
        for j in 1..=lb {
            let cost = usize::from(ac[i - 1] != bc[j - 1]);
            let mut val = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && ac[i - 1] == bc[j - 2] && ac[i - 2] == bc[j - 1] {
                val = val.min(prev_prev[j - 2] + 1);
            }
            cur[j] = val;
            row_min = row_min.min(val);
        }
        if row_min > max_dist {
            return max_dist + 1;
        }
        std::mem::swap(&mut prev_prev, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[lb]
}

/// True when `word` matches `target` exactly, via collapsed repeated letters,
/// optional prefix (`>= 4` chars), or a small typo (transposition on 3 chars,
/// edit distance `<= 1` on 4..=6 chars, `<= 2` on 7+ chars).
pub fn fuzzy_word_eq(word: &str, target: &str, allow_prefix: bool) -> bool {
    if word.is_empty() || target.is_empty() {
        return false;
    }
    if word == target {
        return true;
    }
    let wl = word.chars().count();
    let tl = target.chars().count();
    if allow_prefix && wl >= 4 && target.starts_with(word) {
        return true;
    }
    let wc = collapse_repeats(word);
    let tc = collapse_repeats(target);
    if wc.chars().count() >= 3 && wc == tc {
        return true;
    }
    let min_len = wl.min(tl);
    let max_len = wl.max(tl);
    if min_len < 3 {
        return false;
    }
    if max_len == 3 {
        let a: Vec<char> = word.chars().collect();
        let b: Vec<char> = target.chars().collect();
        return a.len() == 3
            && b.len() == 3
            && ((a[0] == b[1] && a[1] == b[0] && a[2] == b[2])
                || (a[0] == b[0] && a[1] == b[2] && a[2] == b[1]));
    }
    let max_dist = if max_len >= 7 { 2 } else { 1 };
    if damerau_levenshtein(word, target, max_dist) <= max_dist {
        return true;
    }
    if wc != word && wc.chars().count() >= 4 && damerau_levenshtein(&wc, &tc, 1) <= 1 {
        return true;
    }
    false
}

fn phrase_fuzzy_in(words: &[&str], needle: &str) -> bool {
    let parts: Vec<&str> = needle.split_whitespace().collect();
    if parts.is_empty() || words.len() < parts.len() {
        return false;
    }
    if parts.len() == 1 {
        let p = parts[0];
        if p.chars().count() < 5 {
            let pc = collapse_repeats(p);
            return p.chars().count() >= 4
                && words.iter().any(|w| {
                    let wc = collapse_repeats(w);
                    wc.chars().count() >= 3 && wc == pc
                });
        }
        return words.iter().any(|w| fuzzy_word_eq(w, p, false));
    }
    for win in words.windows(parts.len()) {
        if win.iter().zip(parts.iter()).all(|(w, p)| fuzzy_word_eq(w, p, false)) {
            return true;
        }
    }
    false
}

/// Extracts musical intent `(genres, moods, eras)` from a free-text search query
/// such as `"chill late night"`, `"90s hip hop"`, `"hipp hop"`, `"traurig indie"`, or `"techno workout"`.
pub fn extract_query_intent(query: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let q = clean_tag(query);
    if q.is_empty() {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    let mut genres: Vec<String> = Vec::new();
    let mut moods: Vec<String> = Vec::new();
    let mut eras: Vec<String> = Vec::new();
    let mut seen_g: HashSet<&'static str> = HashSet::new();
    let mut seen_m: HashSet<&'static str> = HashSet::new();
    let mut seen_e: HashSet<&'static str> = HashSet::new();

    let padded = format!(" {} ", q.replace(['-', '/', ',', '&'], " "));
    let orig_padded = format!(" {q} ");
    let words: Vec<&str> = padded.split_whitespace().collect();

    if let Some(g) = exact_genre(&q) {
        genres.push(g.to_string());
    } else {
        for &(needle, canonical) in GENRE_RULES {
            let token = format!(" {needle} ");
            if (orig_padded.contains(&token) || padded.contains(&token)) && seen_g.insert(canonical) {
                genres.push(canonical.to_string());
            }
        }
        if genres.is_empty() {
            for &(needle, canonical) in GENRE_RULES {
                if phrase_fuzzy_in(&words, needle) && seen_g.insert(canonical) {
                    genres.push(canonical.to_string());
                }
            }
        }
        prefer_specific_genres(&mut genres);
        genres.truncate(4);
    }
    for &(needle, mood) in MOOD_TAG_RULES {
        let token = format!(" {needle} ");
        let matched = orig_padded.contains(&token)
            || padded.contains(&token)
            || (needle.len() >= 5 && words.iter().any(|w| w.starts_with(needle)))
            || phrase_fuzzy_in(&words, needle);
        if matched && seen_m.insert(mood) {
            moods.push(mood.to_string());
            if moods.len() >= 4 {
                break;
            }
        }
    }
    for &(needle, era) in ERA_RULES {
        let token = format!(" {needle} ");
        if (orig_padded.contains(&token) || padded.contains(&token)) && seen_e.insert(era) {
            eras.push(era.to_string());
            if eras.len() >= 2 {
                break;
            }
        }
    }

    (genres, moods, eras)
}

// ------------------------------------------------ theme mixes (search)

/// Words that do not change what a theme search asks for ("chill songs", "hip hop mix").
const THEME_FILLER: &[&str] = &[
    "mix", "mixes", "playlist", "playlists", "song", "songs", "music", "musik", "lieder", "beats",
    "vibes", "vibe", "mood", "tracks", "radio", "für", "fur", "for", "zum", "to", "and", "und",
    "&", "my", "mein", "meine", "dein", "deine", "glyph",
];

/// A search query the way mix names are compared: lower case, no apostrophes,
/// single spaces ("Today's  Mix" -> "todays mix").
pub fn mix_query_norm(q: &str) -> String {
    q.to_lowercase()
        .replace(['\'', '\u{2019}', '`'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The theme a search asks for: canonical genres, moods and eras
/// ("hip hop", "chill", "90er rap"). Shared by the app and the server, so
/// both use the same cache key for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MixTheme {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moods: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eras: Vec<String>,
}

impl MixTheme {
    /// The theme of `query`, or `None` when the query is not only a theme.
    /// Every word has to count: "Daft Punk" is an artist, not a punk theme.
    pub fn from_query(query: &str) -> Option<Self> {
        let q = mix_query_norm(query);
        let words: Vec<&str> = q.split_whitespace().collect();
        if words.is_empty() || words.len() > 5 {
            return None;
        }
        let intent = extract_query_intent(&q);
        let theme = Self { genres: intent.0.clone(), moods: intent.1.clone(), eras: intent.2.clone() };
        if theme.is_empty() {
            return None;
        }
        for (i, w) in words.iter().enumerate() {
            if THEME_FILLER.contains(w)
                || THEME_FILLER.iter().any(|f| f.chars().count() >= 3 && fuzzy_word_eq(w, f, false))
            {
                continue;
            }
            let without: Vec<&str> = words.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, x)| *x).collect();
            if extract_query_intent(&without.join(" ")) == intent {
                return None;
            }
        }
        Some(theme)
    }

    pub fn is_empty(&self) -> bool {
        self.genres.is_empty() && self.moods.is_empty() && self.eras.is_empty()
    }

    /// Only known canonical names, at most 4 of each (what a server accepts).
    pub fn cleaned(&self) -> Self {
        let keep = |v: &[String], max: usize| -> Vec<String> {
            let mut out: Vec<String> = Vec::new();
            for x in v {
                let x = x.trim();
                if !x.is_empty() && x.len() <= 32 && !out.iter().any(|o| o.eq_ignore_ascii_case(x)) {
                    out.push(x.to_string());
                }
                if out.len() >= max {
                    break;
                }
            }
            out
        };
        Self { genres: keep(&self.genres, 4), moods: keep(&self.moods, 4), eras: keep(&self.eras, 2) }
    }

    /// Stable cache key, the same for "hip hop" and "Hip-Hop".
    pub fn key(&self) -> String {
        let part = |v: &[String]| {
            let mut v: Vec<String> = v.iter().map(|s| s.to_lowercase()).collect();
            v.sort();
            v.join(",")
        };
        format!("g:{}|m:{}|e:{}", part(&self.genres), part(&self.moods), part(&self.eras))
    }

    /// The words of the theme: "Chill 90s Hip-Hop".
    pub fn name(&self) -> String {
        let mut words: Vec<&str> = Vec::new();
        words.extend(self.moods.first().map(String::as_str));
        words.extend(self.eras.first().map(String::as_str));
        words.extend(self.genres.first().map(String::as_str));
        words.join(" ")
    }

    /// Mix title: "Chill 90s Hip-Hop Mix".
    pub fn title(&self) -> String {
        format!("{} Mix", self.name())
    }

    /// Tags shown on the mix (up to 3).
    pub fn tags(&self) -> Vec<String> {
        self.genres.iter().chain(self.moods.iter()).chain(self.eras.iter()).take(3).cloned().collect()
    }

    /// How well a track/artist with `(genres, moods, eras)` fits this theme in `0.0..=1.0`.
    /// Returns `None` when it contradicts the theme, or `Some(None)` when not enough tags
    /// are known to judge.
    pub fn fit_tags(&self, genres: &[String], moods: &[String], eras: &[String]) -> Option<Option<f32>> {
        if genres.is_empty() && moods.is_empty() {
            return Some(None);
        }
        let mut parts: Vec<f32> = Vec::new();
        if !self.genres.is_empty() {
            if genres.is_empty() {
                return Some(None);
            }
            let g = self
                .genres
                .iter()
                .map(|q| mix_genre_fit(genres, q).0)
                .fold(0.0f32, f32::max);
            if g < MIX_GENRE_FIT_THRESHOLD {
                return None;
            }
            parts.push(g);
        }
        if !self.moods.is_empty() {
            let mut all_moods: Vec<&str> = moods.iter().map(String::as_str).collect();
            for g in genres {
                for &gm in genre_default_moods(g) {
                    if !all_moods.iter().any(|x| x.eq_ignore_ascii_case(gm)) {
                        all_moods.push(gm);
                    }
                }
            }
            if all_moods.is_empty() {
                if self.genres.is_empty() {
                    return Some(None);
                }
            } else {
                let m = self
                    .moods
                    .iter()
                    .flat_map(|q| all_moods.iter().map(move |md| mood_similarity(q, md)))
                    .fold(0.0f32, f32::max);
                let target_e = self.moods.iter().map(|q| mood_energy_valence(q).0).sum::<f32>()
                    / self.moods.len() as f32;
                let avg_e = all_moods.iter().map(|md| mood_energy_valence(md).0).sum::<f32>()
                    / all_moods.len() as f32;
                let has_intense = all_moods.iter().any(|md| mood_energy_valence(md).0 >= 0.90);
                let has_energetic = all_moods.iter().any(|md| mood_energy_valence(md).0 >= 0.75);
                if target_e <= 0.35 {
                    // Low-energy moods (Chill, Focus, Dreamy, Atmospheric, Melancholic):
                    // reject intense/high-energy tracks even if one secondary tag overlaps.
                    if has_intense || (has_energetic && m < 0.99) || avg_e > target_e + 0.30 {
                        return None;
                    }
                } else if target_e >= 0.75 && avg_e < target_e - 0.32 {
                    return None;
                }
                if self.genres.is_empty() && m < 0.78 {
                    return None;
                }
                parts.push(m);
            }
        }
        if !self.eras.is_empty() {
            let e = if eras.iter().any(|e| self.eras.iter().any(|q| q.eq_ignore_ascii_case(e))) {
                1.0
            } else if eras.is_empty() {
                0.4
            } else {
                0.0
            };
            if self.genres.is_empty() && self.moods.is_empty() && e == 0.0 {
                return None;
            }
            parts.push(e);
        }
        Some(Some(parts.iter().sum::<f32>() / parts.len().max(1) as f32))
    }
}

/// A natural-language search like `"Let It Happen von Tame Impala"`,
/// `"Borderline by Tame Impala"`, or `"songs von Tame Impala"` split into
/// optional song title, artist name, and a clean provider query (`alt_query`)
/// without the preposition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitArtistQuery {
    pub title: Option<String>,
    pub artist: String,
    pub alt_query: String,
}

const SPLIT_PREPS: &[&str] = &["von", "by"];
const SPLIT_NON_ARTISTS: &[&str] = &[
    "me", "you", "us", "him", "her", "them", "it", "myself", "yourself",
    "mir", "dir", "uns", "ihm", "ihr", "euch", "ihnen", "sich", "dem", "den", "der", "das",
    "ein", "eine", "einem", "einer", "alles", "nichts", "allem", "allen",
];
const SPLIT_GENERIC_LEFT: &[&str] = &[
    "song", "songs", "track", "tracks", "lied", "lieder", "titel", "musik", "music",
    "alles", "all", "best", "beste", "besten", "top", "hit", "hits", "neu", "neue", "neuen", "new",
    "der", "die", "das", "ein", "eine", "den", "dem", "the", "a", "an",
];

/// Splits `"<title> von <artist>"` or `"<title> by <artist>"` (and `"songs von <artist>"` / `"von <artist>"`).
/// Returns `None` for normal titles like `"Stand by Me"` or `"Bilder von dir"`.
pub fn split_artist_query(query: &str) -> Option<SplitArtistQuery> {
    let raw: Vec<&str> = query.split_whitespace().collect();
    if raw.len() < 2 {
        return None;
    }
    let clean_word = |w: &str| {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let idx = raw.iter().rposition(|w| SPLIT_PREPS.contains(&clean_word(w).as_str()))?;
    if idx + 1 >= raw.len() {
        return None;
    }
    let artist_words = &raw[idx + 1..];
    let artist = artist_words.join(" ").trim().to_string();
    let artist_norm = artist_words.iter().map(|w| clean_word(w)).collect::<Vec<_>>().join(" ");
    if artist_norm.chars().count() < 2 || SPLIT_NON_ARTISTS.contains(&artist_norm.as_str()) {
        return None;
    }
    let mut left_words: Vec<&str> = raw[..idx].to_vec();
    // Strip leading generic words like "song", "lied", "track" ("song Borderline von Tame Impala").
    while let Some(first) = left_words.first() {
        if SPLIT_GENERIC_LEFT.contains(&clean_word(first).as_str()) {
            left_words.remove(0);
        } else {
            break;
        }
    }
    let title = if left_words.is_empty() {
        None
    } else {
        Some(left_words.join(" "))
    };
    let alt_query = match &title {
        Some(t) => format!("{artist} {t}"),
        None => artist.clone(),
    };
    Some(SplitArtistQuery { title, artist, alt_query })
}

/// `POST /v1/taste/theme` (`capability::TASTE_THEME`): songs for a searched
/// theme. The songs are the same for everyone and cached on the server, so
/// the next user searching "hip hop" gets them at once. With `taste` (Server
/// Taste mode only) the server also ranks a personal theme mix and caches it
/// for this user alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteThemeRequest {
    #[serde(default)]
    pub theme: MixTheme,
    /// The raw search text, for clients that cannot read a theme out of it
    /// themselves (the web player): the server does, with [`MixTheme::from_query`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default)]
    pub hide_explicit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taste: Option<TasteRecommendRequest>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TasteThemeResponse {
    /// Songs of the theme, shared by everyone.
    #[serde(default)]
    pub tracks: Vec<Track>,
    /// Known genres of the songs' artists (cached or built-in, no extra lookups).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artist_tags: Vec<ArtistTags>,
    /// The personal theme mix (only when `taste` was sent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix: Option<DailyMix>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_tags_extracts_infers_and_handles_edge_cases() {
        let raw: Vec<String> = [
            "seen live",
            "Tame Impala",
            "psychedelic rock",
            "dream pop",
            "2010s",
            "australian",
            "chill",
            "indie",
            "favorites",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let (genres, moods, eras, clean) = classify_tags_full(&raw, "Tame Impala");
        assert!(genres.contains(&"Psychedelic".to_string()));
        assert!(genres.contains(&"Dream Pop".to_string()));
        assert!(genres.contains(&"Indie".to_string()));
        assert!(moods.contains(&"Chill".to_string()));
        assert!(moods.contains(&"Dreamy".to_string()));
        assert_eq!(eras, vec!["2010s"]);
        assert!(!clean
            .iter()
            .any(|t| t == "seen live" || t == "favorites" || t == "tame impala" || t == "2010s"));

        let (genres, moods, _) = classify_tags(&["synthwave".to_string(), "darkwave".to_string()], "Perturbator");
        assert_eq!(genres, vec!["Synthwave", "Darkwave"]);
        assert!(moods.contains(&"Late Night".to_string()) && moods.contains(&"Dark".to_string()));

        let (g, m, c) = classify_tags(&[], "Nobody");
        assert!(g.is_empty() && m.is_empty() && c.is_empty());

        let (g, _, _) = classify_tags(&["french indie pop".to_string(), "drum and bass".to_string()], "Artist");
        assert!(g.contains(&"Indie Pop".to_string()) && g.contains(&"Drum & Bass".to_string()));

        // The narrowest tag may arrive after the six-genre display limit.
        let raw = ["electronic", "dance", "edm", "house", "d&b", "jazz", "deep-house", "liquid dnb"]
            .map(String::from);
        let (g, _, tags) = classify_tags(&raw, "Artist");
        assert_eq!(g, ["Jazz", "Deep House", "Liquid DnB"]);
        assert_eq!(artist_genres("artist", &["Electronic".into(), "House".into()], &tags), g);
        assert_eq!(artist_genres("unknown", &["Electronic".into()], &[]), ["Electronic"]);
        assert_eq!(artist_genres("flume", &["Electronic".into()], &[])[0], "Future Bass");
    }

    #[test]
    fn genre_and_mood_similarity_captures_sonic_proximity() {
        assert_eq!(genre_similarity("Dream Pop", "Dream Pop"), 1.0);
        assert!(genre_similarity("Dream Pop", "Shoegaze") > 0.8);
        assert!(genre_similarity("Shoegaze", "Dream Pop") > 0.8);
        assert_eq!(genre_similarity("Classical", "Metalcore"), 0.0);
        assert!(genre_similarity("House", "Deep House") > genre_similarity("Electronic", "Deep House"));
        assert!(genre_similarity("Electronic", "Deep House") >= 0.65);

        // Directional mix genre fit: subgenres fit broader mixes, never the reverse.
        assert!(mix_genre_fit(&["Electronic".into()], "Dance").0 < MIX_GENRE_FIT_THRESHOLD);
        assert!(mix_genre_fit(&["Pop".into(), "Latin".into(), "R&B".into()], "Dance").0 < MIX_GENRE_FIT_THRESHOLD);
        assert!(mix_genre_fit(&["Electronic".into()], "Deep House").0 < MIX_GENRE_FIT_THRESHOLD);
        assert!(mix_genre_fit(&["Drum & Bass".into()], "Dance").0 < MIX_GENRE_FIT_THRESHOLD);
        assert!(
            mix_genre_fit(
                &["Alternative".into(), "Soundtrack".into(), "Rock".into(), "Electronic".into()],
                "Electronic",
            )
            .0 < MIX_GENRE_FIT_THRESHOLD
        );
        let (house_in_dance, house_direct) = mix_genre_fit(&["French House".into(), "Disco".into()], "Dance");
        assert!(house_in_dance >= MIX_GENRE_FIT_THRESHOLD && house_direct);
        let (dh_in_elec, dh_direct) = mix_genre_fit(&["Deep House".into()], "Electronic");
        assert!(dh_in_elec >= MIX_GENRE_FIT_THRESHOLD && dh_direct);
        let (de_rap_in_hh, _) = mix_genre_fit(&["Deutschrap".into()], "Hip-Hop");
        assert!(de_rap_in_hh >= MIX_GENRE_FIT_THRESHOLD);

        assert_eq!(mood_similarity("Chill", "Chill"), 1.0);
        assert!(mood_similarity("Dreamy", "Atmospheric") > 0.6);
        assert!(mood_similarity("Chill", "Intense") < 0.1);
    }

    #[test]
    fn theme_search_and_query_intent_parse_moods_genres_and_eras() {
        let hh = MixTheme::from_query("hip hop").expect("hip hop is a theme");
        assert!(hh.genres.iter().any(|g| g == "Hip-Hop"));
        assert_eq!(hh.title(), "Hip-Hop Mix");
        assert_eq!(MixTheme::from_query("Hip-Hop Mix").map(|t| t.key()), Some(hh.key()));
        assert!(MixTheme::from_query("chill").is_some_and(|t| t.moods == vec!["Chill".to_string()]));
        assert_eq!(extract_query_intent("liquid dnb mix").0, ["Liquid DnB"]);
        assert_eq!(extract_query_intent("tech house").0, ["Tech House"]);
        assert!(MixTheme::from_query("Daft Punk").is_none());
        assert!(MixTheme::from_query("Kendrick Lamar").is_none());
        assert!(MixTheme::from_query("Today's Mix").is_none());
        assert_eq!(mix_query_norm("Today\u{2019}s  Mix"), "todays mix");

        let (g, m, e) = extract_query_intent("90er entspannt hip hop");
        assert!(g.contains(&"Hip-Hop".to_string()) && m.contains(&"Chill".to_string()) && e.contains(&"90s".to_string()));

        let (g2, m2, _) = extract_query_intent("late night techno workout");
        assert!(g2.contains(&"Techno".to_string()) && m2.contains(&"Late Night".to_string()) && m2.contains(&"Energetic".to_string()));
    }

    #[test]
    fn splits_von_and_by_queries_without_breaking_real_titles() {
        let s = split_artist_query("Let It Happen von Tame Impala").unwrap();
        assert_eq!(s.title.as_deref(), Some("Let It Happen"));
        assert_eq!(s.artist, "Tame Impala");
        assert_eq!(s.alt_query, "Tame Impala Let It Happen");

        let s2 = split_artist_query("song Borderline by Tame Impala").unwrap();
        assert_eq!(s2.title.as_deref(), Some("Borderline"));
        assert_eq!(s2.artist, "Tame Impala");

        let artist_only = split_artist_query("songs von Tame Impala").unwrap();
        assert_eq!(artist_only.title, None);
        assert_eq!(artist_only.artist, "Tame Impala");
        assert_eq!(artist_only.alt_query, "Tame Impala");

        let nested = split_artist_query("Bilder von dir von Clueso").unwrap();
        assert_eq!(nested.title.as_deref(), Some("Bilder von dir"));
        assert_eq!(nested.artist, "Clueso");

        assert_eq!(split_artist_query("Stand by Me"), None);
        assert_eq!(split_artist_query("Bilder von dir"), None);
        assert_eq!(split_artist_query("Tame Impala"), None);
    }
}

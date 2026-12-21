//! Shared wire types for the Glyph app and `glyph-server`.
//!
//! Both repos depend on this crate (the server via a pinned git tag), so any
//! change to a request or response shape is a compile error on the other side.
//! Bump [`PROTOCOL_VERSION`] on every breaking change.
//!
//! Must stay dependency-light and compile for `wasm32-unknown-unknown`
//! (Cloudflare Workers) as well as every desktop target.

// The MCP tool list is one large `json!` literal.
#![recursion_limit = "512"]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod images;
pub mod release;
pub mod service;
pub mod taste;
pub mod trust;
pub use taste::{
    ArtistTags, CollabArtistRec, DailyMix, InferredIntent, ListeningMode, MisfitKind, MisfitSignal,
    OnboardingArtist,
    OnboardingCatalogResponse, RecommendedTrack, SessionEventContext, SessionEventOutcome,
    SessionEventSignal, TasteArtistSignal, TasteCollabRequest, TasteCollabResponse, TastePurpose,
    TasteRecommendRequest, TasteRecommendResponse, TasteSeedTrack, TasteSessionContext,
    TasteTagSignal, TasteTagsRequest, TasteTagsResponse, MixTheme, TasteThemeRequest,
    TasteThemeResponse,
};
pub use trust::{cover_cache_allowed, valid_video_id, VideoId};

/// Wire protocol version. The app refuses servers with a different major value.
pub const PROTOCOL_VERSION: u32 = 1;

/// Every source Glyph knows about. Serialized as lowercase strings
/// (`"audius"`, `"youtube"`, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderId {
    Audius,
    Jamendo,
    Archive,
    SoundCloud,
    YouTube,
    Spotify,
    Deezer,
    MusicBrainz,
    LastFm,
    LrcLib,
}

impl ProviderId {
    pub const ALL: [ProviderId; 10] = [
        Self::Audius,
        Self::Jamendo,
        Self::Archive,
        Self::SoundCloud,
        Self::YouTube,
        Self::Spotify,
        Self::Deezer,
        Self::MusicBrainz,
        Self::LastFm,
        Self::LrcLib,
    ];

    /// Two-letter ASCII badge shown next to tracks, e.g. `[AU]`.
    pub fn badge(self) -> &'static str {
        match self {
            Self::Audius => "AU",
            Self::Jamendo => "JA",
            Self::Archive => "IA",
            Self::SoundCloud => "SC",
            Self::YouTube => "YT",
            Self::Spotify => "SP",
            Self::Deezer => "DZ",
            Self::MusicBrainz => "MB",
            Self::LastFm => "LF",
            Self::LrcLib => "LR",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Audius => "Audius",
            Self::Jamendo => "Jamendo",
            Self::Archive => "Internet Archive",
            Self::SoundCloud => "SoundCloud",
            Self::YouTube => "YouTube",
            Self::Spotify => "Spotify",
            Self::Deezer => "Deezer",
            Self::MusicBrainz => "MusicBrainz",
            Self::LastFm => "Last.fm",
            Self::LrcLib => "LRCLIB",
        }
    }
}

/// What a provider can do with a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capabilities {
    MetadataOnly,
    Preview,
    FullPlayback,
}

/// Explicitness rating for a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExplicitRating {
    Clean,
    Explicit,
    Unknown,
}

impl ExplicitRating {
    /// Combines two ratings for the same song: `Explicit` always wins, then
    /// confirmed `Clean`, else `Unknown`.
    pub fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Explicit, _) | (_, Self::Explicit) => Self::Explicit,
            (Self::Clean, _) | (_, Self::Clean) => Self::Clean,
            (Self::Unknown, Self::Unknown) => Self::Unknown,
        }
    }
}

/// A song as Glyph sees it, independent of where it came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Provider-local id at `source`.
    pub id: String,
    pub source: ProviderId,
    pub title: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    /// Link to the original on the source platform (attribution, "share").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permalink: Option<String>,
    /// Ids of the same song at other providers.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<ProviderId, String>,
    /// Marked explicit by a rating source (Deezer, Spotify, Apple/iTunes, lyrics).
    /// Optional on the wire, so older servers and clients keep working.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,
    /// Tri-state rating (`clean` / `explicit` / `unknown`). Optional on the
    /// wire so older servers and clients keep working seamlessly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_rating: Option<ExplicitRating>,
    /// Normalized popularity / demand score (0..=100) from catalog rank and
    /// recent search/play demand. Optional on the wire for backwards compatibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub popularity: Option<u32>,
}

impl Track {
    /// Every provider this track is known at (source first), for `[AU][SC][YT]` badges.
    pub fn sources(&self) -> Vec<ProviderId> {
        let mut v = vec![self.source];
        v.extend(self.external_ids.keys().copied().filter(|p| *p != self.source));
        v
    }

    /// Effective explicitness rating, honoring explicit tri-state ratings first
    /// and falling back to legacy source inference for older wire payloads.
    pub fn rating(&self) -> ExplicitRating {
        if self.explicit || self.explicit_rating == Some(ExplicitRating::Explicit) {
            return ExplicitRating::Explicit;
        }
        if let Some(r) = self.explicit_rating {
            return r;
        }
        const RATED: [ProviderId; 2] = [ProviderId::Deezer, ProviderId::Spotify];
        if self.sources().iter().any(|p| RATED.contains(p)) {
            ExplicitRating::Clean
        } else {
            ExplicitRating::Unknown
        }
    }

    /// Applies a tri-state rating while keeping legacy `explicit` in sync.
    pub fn set_rating(&mut self, rating: ExplicitRating) {
        self.explicit = rating == ExplicitRating::Explicit;
        self.explicit_rating = Some(rating);
    }

    /// Whether explicitness cannot be told (unrated source or catalog "unknown").
    pub fn explicit_unknown(&self) -> bool {
        self.rating() == ExplicitRating::Unknown
    }

    /// Explicit, or not known to be clean ("Hide explicit songs" leaves both out).
    pub fn maybe_explicit(&self) -> bool {
        self.rating() != ExplicitRating::Clean
    }
}

/// How to actually play a track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaybackSource {
    /// Native decode (rodio/symphonia) from an official stream URL.
    Stream {
        provider: ProviderId,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mime: Option<String>,
    },
    /// Official embed widget in the visible mini-player (YouTube, SoundCloud).
    Embed { provider: ProviderId, embed_id: String },
    /// Official 30 s preview, shown as `[PREVIEW 0:30]`.
    Preview { provider: ProviderId, url: String },
}

impl PlaybackSource {
    pub fn provider(&self) -> ProviderId {
        match self {
            Self::Stream { provider, .. }
            | Self::Embed { provider, .. }
            | Self::Preview { provider, .. } => *provider,
        }
    }
}

// ---------------------------------------------------------------- /v1/health

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthResponse {
    #[serde(default = "default_playlist_max_tracks")]
    pub playlist_max_tracks: usize,
    /// This server requires a signed-in account for API/media access.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub account_required: bool,
    /// Optional server access gate; older servers are public.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub server_auth_required: bool,
    pub server_version: String,
    pub protocol_version: u32,
    pub providers: Vec<ProviderId>,
    /// Accounts and sync are available (`/v1/account/*`, `/v1/sync/*`).
    /// Missing on older servers, which means "no".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accounts: bool,
    /// The cover cache (`/v1/covers/*`) is available.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub covers: bool,
    /// Features this server offers, by name (see [`capability`]). Clients
    /// test for a name instead of comparing versions; unknown names are
    /// ignored and a missing list means none of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    /// Oldest app version this server still works with (`"0.13.0"`), set
    /// when a server change breaks older apps. An older app shows "update
    /// Glyph" and the server answers its other calls with 426
    /// ([`APP_OUTDATED`]). Missing: every version works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_app_version: Option<String>,
    /// App version the server owner calls "Stable": the app's Stable update
    /// channel offers exactly this release. Missing: GitHub's normal releases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stable_app_version: Option<String>,
    /// Same for the "Latest" channel (holds back a bad pre-release).
    /// Missing: the newest GitHub release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_app_version: Option<String>,
}

/// Error code (HTTP 426) for an app older than the server's
/// [`HealthResponse::min_app_version`].
pub const APP_OUTDATED: &str = "app_outdated";

/// The app version in a Glyph `User-Agent` (`Glyph/0.12.11`), if any.
pub fn app_version_from_user_agent(ua: &str) -> Option<&str> {
    let v = ua.trim().strip_prefix("Glyph/")?;
    let v = v.split([' ', '(', ';']).next()?.trim();
    (!v.is_empty() && v.len() <= 32 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'+')).then_some(v)
}

/// Whether app version `app` is older than `min` (`major.minor.patch`,
/// a leading `v` and a `-suffix` allowed; a pre-release counts as its
/// version). Versions that cannot be read never count as older.
pub fn app_older_than(app: &str, min: &str) -> bool {
    fn parts(v: &str) -> Option<[u64; 3]> {
        let core = v.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
        let mut it = core.split('.');
        let mut out = [0u64; 3];
        for slot in &mut out {
            *slot = match it.next() {
                Some(x) => x.parse().ok()?,
                None => 0,
            };
        }
        it.next().is_none().then_some(out)
    }
    match (parts(app), parts(min)) {
        (Some(a), Some(m)) => a < m,
        _ => false,
    }
}

impl HealthResponse {
    pub fn supports(&self, name: &str) -> bool {
        self.capabilities.iter().any(|c| c == name)
    }
}

/// Names in [`HealthResponse::capabilities`].
pub mod capability {
    /// Accounts and sync (`/v1/account/*`, `/v1/sync/*`).
    pub const ACCOUNTS: &str = "accounts";
    /// The cover cache (`/v1/covers/*`).
    pub const COVERS: &str = "covers";
    /// Listening together (`/v1/jam/*`).
    pub const JAM: &str = "jam";
    /// AI assistants reach signed-in apps through `/mcp`.
    pub const MCP_RELAY: &str = "mcp_relay";
    /// Short playlist links (`/v1/share`).
    pub const SHARE: &str = "share";
    /// YouTube audio and downloads (`/v1/audio/youtube/*`).
    pub const YOUTUBE_AUDIO: &str = "youtube_audio";
    /// YouTube audio and downloads need a signed-in account on this server.
    pub const YOUTUBE_ACCOUNT_REQUIRED: &str = "youtube_account_required";
    /// Shared YouTube video ids (`/v1/youtube/hint`).
    pub const YOUTUBE_HINTS: &str = "youtube_hints";
    /// Shared surround versions of songs (`/v1/spatial/check`).
    pub const SPATIAL: &str = "spatial";
    /// Pairing codes may carry a part only the two devices know (the server
    /// takes the first 8 characters) and the server relays
    /// [`crate::LoginStartRequest::pake`], so the approving device can hand
    /// over the account's data key without the server learning it.
    pub const PAIR_KEYS: &str = "pair_keys";
    /// [`crate::sync_kind::E2E_PLAYLIST`] items get the same revision check
    /// as plain playlists, so concurrent edits are merged, not lost.
    pub const E2E_SYNC: &str = "e2e_sync";
    /// Search rates YouTube uploads at Deezer itself (cached on the server),
    /// so the app does not look them up again.
    pub const RATINGS: &str = "ratings";
    /// Wrong-song alternatives and consensus reporting (`/v1/match/alternatives`,
    /// `/v1/match/report`).
    pub const WRONG_SONG: &str = "wrong_song";
    /// Music video search and streaming (`/v1/video/search`, `/v1/video/resolve`,
    /// `/v1/video/youtube/*`).
    pub const VIDEO: &str = "video";
    /// Hybrid music taste enrichment, collaborative filtering and onboarding
    /// starter catalog (`/v1/taste/tags`, `/v1/taste/collab`, `/v1/taste/onboarding`).
    pub const TASTE: &str = "taste";
    /// Full server-side intent-aware music taste & recommendation engine
    /// (`/v1/taste/recommend` for Home feeds, Daily Mixes, and Radio).
    pub const TASTE_ENGINE: &str = "taste_engine";
    /// Shared, server-cached songs for a searched theme plus an optional
    /// personal theme mix (`/v1/taste/theme`).
    pub const TASTE_THEME: &str = "taste_theme";
    /// Batch artist verification and portrait lookup (`/v1/artists/meta`).
    pub const ARTISTS_META: &str = "artists_meta";
    /// Shared unavailable-track status and queue pre-check retries
    /// (`/v1/tracks/availability`, `/v1/tracks/unavailable`).
    pub const TRACK_AVAILABILITY: &str = "track_availability";
}

// ------------------------------------------------------------ /v1/artists/meta

/// Batch request for `POST /v1/artists/meta`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtistsMetaRequest {
    pub names: Vec<String>,
}

/// Service-verified badge and portrait metadata for one artist card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtistMetaItem {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
    /// Fast low-resolution portrait URL (~160-250 px) for instant preview & data saver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo_low: Option<String>,
    /// Medium-resolution portrait URL (~480-544 px) loaded between low and high.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo_medium: Option<String>,
    /// `Some(true/false)` when determined by services; `None` on transient error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtistsMetaResponse {
    #[serde(default)]
    pub items: Vec<ArtistMetaItem>,
}

fn default_playlist_max_tracks() -> usize { 5_000 }

// ---------------------------------------------------------------- /v1/search

/// One NDJSON line of the `/v1/search?q=` stream. The stream ends with `Done`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum SearchEvent {
    /// A batch of (already merged) results from one provider.
    Results { provider: ProviderId, tracks: Vec<Track> },
    /// A provider failed or timed out (4 s); the search goes on.
    ProviderError { provider: ProviderId, message: String },
    Done,
}

// ---------------------------------------------------------------- /v1/resolve

fn is_false(b: &bool) -> bool { !*b }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolveRequest {
    pub track: Track,
    /// Preferred order of full sources; empty = server default
    /// (Audius → Jamendo → SoundCloud → YouTube).
    #[serde(default)]
    pub priority: Vec<ProviderId>,
    /// Require YouTube, with an extended but bounded search and no preview fallback.
    #[serde(default)]
    pub youtube_only: bool,
    /// Pre-check for a song in an active queue: retry repeatedly on server-side
    /// resolution failures before concluding the song cannot be obtained.
    #[serde(default)]
    pub queue_check: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolveResponse {
    /// The matched track at the chosen provider (None = nothing found).
    pub matched: Option<Track>,
    pub source: Option<PlaybackSource>,
    /// 0.0..=1.0
    pub confidence: f32,
    /// YouTube video id other Glyph users matched to this song with their own
    /// local yt-dlp (`/v1/youtube/hint`). Only the id is shared, never audio;
    /// clients with yt-dlp play it without searching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub youtube_hint: Option<String>,
    /// `true` when the server concluded this song cannot currently be obtained
    /// and recorded it as unavailable for all clients.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unavailable: bool,
}

// ------------------------------------------------ /v1/tracks/availability & /v1/tracks/unavailable

/// One track entry in a batch availability lookup (`POST /v1/tracks/availability`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackAvailabilityQuery {
    /// Caller-chosen correlation key (e.g. UI track key) echoed back when unavailable.
    pub key: String,
    pub title: String,
    pub artist: String,
}

/// Batch request for `POST /v1/tracks/availability`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackAvailabilityRequest {
    pub tracks: Vec<TrackAvailabilityQuery>,
}

/// Batch response for `POST /v1/tracks/availability`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackAvailabilityResponse {
    /// Correlation keys from the request whose songs are currently marked unavailable.
    #[serde(default)]
    pub unavailable: Vec<String>,
}

/// `POST /v1/tracks/unavailable`: record or clear a song's global unavailable status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackUnavailableReportRequest {
    pub track: Track,
    /// `true` = could not obtain/play the track; `false` = found/playable again (clear).
    pub unavailable: bool,
    /// Optional short reason such as `"no_source"`, `"stream_failed"`, `"resolved"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackUnavailableReportResponse {
    /// Resulting global unavailable state for this song.
    pub unavailable: bool,
}

/// Anonymous search-click listen feedback (`POST /v1/search/pick`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchPickRequest {
    pub query: String,
    pub track: Track,
    /// How long the clicked track actually played (milliseconds).
    pub listened_ms: u64,
    /// Total track duration if known (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// True when the listener skipped away early instead of listening.
    #[serde(default)]
    pub skipped: bool,
}

// ---------------------------------------------------------- /v1/youtube/hint

/// `POST /v1/youtube/hint`: "this song is that YouTube video", sent by a
/// client after its local yt-dlp matched the song with high confidence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YouTubeHintRequest {
    /// The wanted song. The server looks the song up in its own catalog and
    /// checks the video against that, not against these fields.
    pub track: Track,
    /// 11-character YouTube video id; anything else fails to parse.
    pub video_id: VideoId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YouTubeHintResponse {
    /// The report was counted.
    pub accepted: bool,
    /// The song's shared id is now this video (verified by the server).
    pub confirmed: bool,
}

// ------------------------------------------------------------ /v1/spatial

/// A song's real surround version (5.1 / 7.1). Only ids and channel counts
/// travel, never audio. A client still checks the stream before playing it,
/// so a stale or wrong id only means it falls back to stereo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialHint {
    /// Channels of the version (more than 2 is surround).
    pub channels: u8,
    /// The YouTube video that carries the multichannel stream.
    pub video_id: VideoId,
    /// The video is another upload of the song, not the song's own video.
    #[serde(default)]
    pub alternative: bool,
    /// Unix seconds of the check.
    pub checked: u64,
}

/// One song to check for a surround version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialCheckItem {
    pub track: Track,
    /// The song's own YouTube video, when the client knows it. The server
    /// checks it first, then looks for another upload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoId>,
}

/// `POST /v1/spatial/check`: which of these songs have a real surround
/// version. The server answers from its shared cache and checks the rest on
/// YouTube itself (its own yt-dlp, or the companion), so the work is done
/// once for every listener.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialCheckRequest {
    pub items: Vec<SpatialCheckItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialCheckResponse {
    /// One per item, in the same order (`None`: no surround version, or the
    /// check could not finish now).
    pub facts: Vec<Option<SpatialHint>>,
    /// Indexes of the items the server could not finish now (out of time,
    /// or YouTube did not answer). Ask about them again a bit later; every
    /// other `None` means "no surround version". Empty on older servers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<u32>,
}

// -------------------------------------------------- /v1/match/alternatives & /v1/match/report

/// `POST /v1/match/alternatives`: candidate replacements for a track whose
/// resolved audio did not match what the listener expected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchAlternativesRequest {
    pub track: Track,
    /// Optional user-refined search query; when omitted, derived from `track`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Preferred order of full sources; empty = server default.
    #[serde(default)]
    pub priority: Vec<ProviderId>,
}

/// One candidate replacement song returned by `/v1/match/alternatives`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchAlternative {
    pub track: Track,
    /// Similarity to the wanted song (0.0..=1.0).
    pub confidence: f32,
    /// Playable URL for a 30-second preview (proxied `/v1/audio/...` or direct
    /// stream/preview URL), when available directly from the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_url: Option<String>,
    /// Short hint badge such as `"current"`, `"topic"`, or `"official_audio"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchAlternativesResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_source: Option<ProviderId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_id: Option<String>,
    pub alternatives: Vec<MatchAlternative>,
}

/// `POST /v1/match/report`: "the resolved song was wrong, I picked `chosen`".
/// The server stores the vote without switching other users immediately; only
/// once enough distinct listeners agree and the server verifies `chosen` does
/// the global match change for everyone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WrongMatchReportRequest {
    pub track: Track,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_provider: Option<ProviderId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_id: Option<String>,
    pub chosen: Track,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WrongMatchReportResponse {
    /// Whether this voter's report was recorded.
    pub recorded: bool,
    /// `true` once consensus + server verification promoted `chosen` globally.
    pub promoted: bool,
    /// Distinct voters currently supporting `chosen` for this song.
    #[serde(default)]
    pub votes: u32,
    /// Minimum distinct voters required before global promotion can happen.
    #[serde(default)]
    pub threshold: u32,
}

// ---------------------------------------------------------------- /v1/video

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoKind {
    Official,
    Live,
    Lyric,
    Topic,
    Video,
}

impl Default for VideoKind {
    fn default() -> Self {
        Self::Video
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoCandidate {
    pub id: String,
    pub title: String,
    pub channel: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub kind: VideoKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoSearchResponse {
    pub query: String,
    pub results: Vec<VideoCandidate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoQuality {
    pub label: String,
    pub height: u32,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoResolveResponse {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qualities: Vec<VideoQuality>,
}

// ---------------------------------------------------------------- /v1/lyrics

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricWord {
    pub time_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<LyricWord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricsResponse {
    pub provider: ProviderId,
    /// Line-synced lyrics; empty when only plain text exists.
    pub synced: Vec<LyricLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain: Option<String>,
    pub instrumental: bool,
}

// ---------------------------------------------------------------- /v1/similar

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimilarResponse {
    pub tracks: Vec<Track>,
}

// ---------------------------------------------------------------- /v1/import/spotify

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportRequest {
    /// Public playlist link (Spotify, Deezer or YouTube).
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportResponse {
    pub name: String,
    pub source: ProviderId,
    /// Metadata only; resolving happens per track via `/v1/resolve`.
    pub tracks: Vec<Track>,
}

// ---------------------------------------------------------------- errors

/// JSON body of every non-2xx server response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    /// Stable user-facing Glyph error code (`GX-AREA-NNN`), shown in the UI and
    /// linked in the docs. Optional on the wire for backwards compatibility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_s: Option<u64>,
}

/// Header carrying the anonymous install id used for rate limiting.
pub const INSTALL_ID_HEADER: &str = "x-glyph-install-id";
/// Hex SHA-256 of the device's machine id and a Glyph-only salt: survives
/// reinstalls, so an operator can ban a device; it reveals nothing else.
pub const HARDWARE_ID_HEADER: &str = "x-glyph-hardware-id";
/// `"1"` when the client has Data Saver enabled: the server returns only low-resolution
/// image URLs so the client never downloads high-resolution covers or artist art.
pub const DATA_SAVER_HEADER: &str = "x-glyph-data-saver";

// ---------------------------------------------------------------- accounts & sync
//
// Optional. Servers without accounts answer these routes with 404 and leave
// `HealthResponse::accounts` false. See `docs/ACCOUNTS.md` in the app repo.

/// `POST /v1/account/login/start`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginStartRequest {
    /// Shown in the device list, e.g. "Desktop (Windows)".
    pub device_name: String,
    /// `windows`, `macos`, `linux`, `android`, `ios`.
    pub platform: String,
    /// The new device's first pairing message (SPAKE2, base64url), keyed with
    /// a part of the pairing code the server never sees. The approving
    /// device gets it back in [`ApproveResponse::pake`] and hands over the
    /// account's data key with it (see [`capability::PAIR_KEYS`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pake: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginStartResponse {
    pub login_id: String,
    /// Only the starting device knows it; required to collect the tokens.
    pub poll_secret: String,
    /// `K7PX-2QMD`: shown on the new device, typed on a signed-in one.
    pub user_code: String,
    /// Browser page for passkey sign-in / sign-up.
    pub url: String,
    pub expires_in_s: u64,
}

/// `POST /v1/account/login/poll`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginPollRequest {
    pub login_id: String,
    pub poll_secret: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LoginPollResponse {
    Pending,
    /// Signed in, but the account already has `device_limit` devices: remove one
    /// (login page or another device) and keep polling.
    DeviceLimit,
    Done { session: Session },
    Expired,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    pub access_expires_in_s: u64,
    pub device_id: String,
    pub account: Account,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    /// Without the `@`, lowercase.
    pub handle: String,
    /// 5 or 10.
    pub device_limit: u8,
    pub created_at: u64,
    /// A password is set (sign-in with handle + password works).
    #[serde(default)]
    pub has_password: bool,
}

/// `POST /v1/account/token/refresh`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

/// `PATCH /v1/account`. Fields left out stay unchanged.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_limit: Option<u8>,
}

/// `DELETE /v1/account`: the handle typed again as confirmation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeleteAccountRequest {
    pub confirm_handle: String,
}

/// `GET /v1/account/handle/{handle}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandleCheck {
    pub handle: String,
    pub available: bool,
    /// `invalid`, `reserved` or `taken` when not available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// `POST /v1/account/login/approve`: a signed-in device approves a pairing code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApproveRequest {
    pub user_code: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApproveResponse {
    pub device_name: String,
    pub platform: String,
    /// The account is at its device limit; the new device waits until one is removed.
    #[serde(default)]
    pub device_limit_reached: bool,
    /// [`LoginStartRequest::pake`] of the approved device, if it sent one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pake: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    /// Approximate region/country observed by the server, never client-provided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approximate_location: Option<String>,
    pub id: String,
    pub name: String,
    pub platform: String,
    pub created_at: u64,
    pub last_seen: u64,
    /// The device making the request.
    #[serde(default)]
    pub current: bool,
    /// Service the device signed in with: `music`, `browser` or `id`. The
    /// device limit counts per service; `id` has none. Empty from older servers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub service: String,
}

/// `GET /v1/devices`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicesResponse {
    pub devices: Vec<Device>,
    pub device_limit: u8,
}

/// `PATCH /v1/devices/{id}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DevicePatch {
    pub name: String,
}

// ---------------------------------------------------------------- profiles
// Picture, banner and a page other signed-in users open by handle. Private
// until the owner makes it public (server: `accounts/profile.rs`).

/// Default order of sections on a user profile.
pub const PROFILE_SECTIONS: &[&str] = &["now", "playlists", "top", "recent", "artists"];

/// `GET|PATCH /v1/profile`: the owner's settings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProfileSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_done: Option<bool>,
    pub public: bool,
    pub show_recent: bool,
    /// Most played songs are shown (older servers leave it out: off).
    #[serde(default)]
    pub show_top: bool,
    /// The song playing now is shown.
    #[serde(default)]
    pub show_now: bool,
    /// The top artists are shown.
    #[serde(default)]
    pub show_artists: bool,
    #[serde(default)]
    pub taste_match: Option<String>,
    /// New followers must ask first and wait until the owner accepts.
    #[serde(default)]
    pub follow_requests: bool,
    #[serde(default)]
    pub blocked: Vec<String>,
    /// Ids of the playlists shown on the profile.
    #[serde(default)]
    pub playlists: Vec<String>,
    /// Order of profile sections (`playlists`, `recent`).
    #[serde(default)]
    pub sections: Vec<String>,
    /// sha256 of the picture / banner (`/v1/profiles/{handle}/images/{sha}`).
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub banner: Option<String>,
    /// Links to other services, in order.
    #[serde(default)]
    pub links: Vec<ProfileLink>,
    /// Profile colour, `#rrggbb`.
    #[serde(default)]
    pub color: Option<String>,
    /// Ids of my playlists that have collaborators or an open invite link
    /// (kept readable for the server, like `playlists`). Older servers: empty.
    #[serde(default)]
    pub collab: Vec<String>,
    /// Supporter crown tier (`1..=4`), if the user donated or has the supporter badge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supporter_tier: Option<u8>,
}

/// A link on a profile: `kind` is `discord`, `website`, `github`, `x` or
/// `instagram`; `value` a username, or an `https://` address for `website`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileLink {
    pub kind: String,
    pub value: String,
    /// A light plate behind the site's icon (the owner turns it on for dark logos).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plate: bool,
}

/// `PATCH /v1/profile`
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProfilePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_done: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_recent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_top: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_now: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_artists: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taste_match: Option<String>,
    /// Turning it off accepts every open request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_requests: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlists: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sections: Option<Vec<String>>,
    /// Replaces all links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<ProfileLink>>,
    /// `""` removes the colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// `PUT /v1/profile/recent`: songs played last, newest first (at most 20 kept).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileRecent {
    pub tracks: Vec<Track>,
}

/// `PUT /v1/profile/top`: most played songs, most first (at most 20 kept).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileTop {
    pub tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_summary: Option<MatchSummary>,
}

/// Positive tag shares sent to the server only. Viewers receive a percentage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchSummary {
    pub genres: Vec<(String, u8)>,
    pub moods: Vec<(String, u8)>,
    pub eras: Vec<(String, u8)>,
}

/// `PUT /v1/profile/now`: the song playing now (`None` when playback stops).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileNow {
    pub track: Option<Track>,
}

/// The song playing now on a profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileNowPlaying {
    pub track: Track,
    /// When it was sent (ms).
    #[serde(default)]
    pub at: u64,
}

/// `PUT|DELETE /v1/profiles/{handle}/follow`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileFollow {
    pub followers: u64,
    pub following: u64,
    pub follows: bool,
    /// The person has follow requests on: the viewer only asked and waits.
    #[serde(default)]
    pub requested: bool,
    #[serde(default)]
    pub can_match: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_percent: Option<u8>,
}

/// A person in a short list: a mutual friend or a follow request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfilePerson {
    pub handle: String,
    #[serde(default)]
    pub avatar: Option<String>,
    /// When the request was sent (ms), for follow requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

/// `GET /v1/profile/requests`: open follow requests.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FollowRequests {
    /// People who asked to follow me, newest first.
    #[serde(default)]
    pub incoming: Vec<ProfilePerson>,
    /// People I asked to follow, newest first.
    #[serde(default)]
    pub sent: Vec<ProfilePerson>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfilePlaylist {
    #[serde(default)]
    pub owner_id: String,
    #[serde(default)]
    pub created_at: Option<u64>,
    pub id: String,
    pub name: String,
    pub songs: u32,
    #[serde(default)]
    pub cover: Option<String>,
    /// First songs, for the automatic cover mosaic when there is no cover.
    #[serde(default)]
    pub preview: Vec<Track>,
}

/// `GET /v1/profiles/{handle}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PublicProfile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub handle: String,
    pub created_at: u64,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub banner: Option<String>,
    /// Private: no playlists and no songs (except on the owner's own view).
    pub private: bool,
    /// The viewer's own profile.
    #[serde(default)]
    pub own: bool,
    #[serde(default)]
    pub playlists: Vec<ProfilePlaylist>,
    #[serde(default)]
    pub recent: Vec<Track>,
    /// Most played songs, most first (empty unless the owner shows them).
    #[serde(default)]
    pub top: Vec<Track>,
    /// Order of profile sections (`playlists`, `top`, `recent`).
    #[serde(default)]
    pub sections: Vec<String>,
    /// The song playing now, if the owner shares it.
    #[serde(default)]
    pub now: Option<ProfileNowPlaying>,
    /// Badge ids: built-in `team`, `plugin`, `supporter`, `bugcatcher`,
    /// `early`, and any id from the server's badge list.
    #[serde(default)]
    pub badges: Vec<String>,
    /// The same badges with names, picture and avatar frame (newer servers).
    #[serde(default)]
    pub badge_info: Vec<BadgeInfo>,
    #[serde(default)]
    pub followers: u64,
    #[serde(default)]
    pub following: u64,
    /// The viewer follows this person.
    #[serde(default)]
    pub follows: bool,
    /// The viewer asked to follow and waits for an answer.
    #[serde(default)]
    pub requested: bool,
    /// New followers must ask first.
    #[serde(default)]
    pub follow_requests: bool,
    /// The first few people who are friends with both the viewer and this person.
    #[serde(default)]
    pub mutual_friends: Vec<ProfilePerson>,
    /// How many such people there are.
    #[serde(default)]
    pub mutual_count: u64,
    #[serde(default)]
    pub can_match: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_percent: Option<u8>,
    #[serde(default)]
    pub links: Vec<ProfileLink>,
    #[serde(default)]
    pub color: Option<String>,
    /// Top artist names (when the owner shows them).
    #[serde(default)]
    pub artists: Vec<String>,
    /// Supporter crown tier (`1..=4`), if the user donated or has the supporter badge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supporter_tier: Option<u8>,
}

/// A profile badge from the server's list (`GET /v1/badges`). Names and
/// descriptions are by language (`en`, `de`, ...); built-in badges may leave
/// them empty and the app uses its own texts and icon.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BadgeInfo {
    pub id: String,
    #[serde(default)]
    pub name: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub desc: std::collections::BTreeMap<String, String>,
    /// Picture URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Avatar frame URL, drawn over the profile picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<String>,
    /// `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub order: i32,
}

/// `POST /v1/account/redeem`: request body for a one-time supporter code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RedeemRequest {
    pub code: String,
}

/// `POST /v1/account/redeem`: response with the updated supporter tier and badges.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RedeemResponse {
    pub tier: u8,
    pub total_cents: u64,
    #[serde(default)]
    pub badges: Vec<String>,
}

/// `PUT /v1/profile/artists`: the top artist names, most first (at most 10 kept).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileArtists {
    pub names: Vec<String>,
}

/// `GET /v1/profiles/{handle}/playlists/{id}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfilePlaylistSongs {
    pub id: String,
    pub name: String,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub cover: Option<String>,
    pub handle: String,
    /// sha256 of the owner's avatar.
    #[serde(default)]
    pub avatar: Option<String>,
    /// The people who edit it with the owner (made together), owner not included.
    #[serde(default)]
    pub members: Vec<PlaylistPerson>,
    /// Who added which song (`{source}:{id}` -> handle); songs the owner added are left out.
    #[serde(default)]
    pub added_by: std::collections::BTreeMap<String, String>,
}

/// Someone who edits a playlist with its owner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistPerson {
    pub handle: String,
    /// sha256 of their avatar (`/v1/profiles/{handle}/images/{avatar}`).
    #[serde(default)]
    pub avatar: Option<String>,
}

/// Item kinds the app syncs. Servers accept any short lowercase kind, so new
/// kinds need no server change; clients ignore kinds they do not know.
pub mod sync_kind {
    pub const LIKED: &str = "liked";
    /// Single signal that all Liked Songs up to this point were cleared
    /// (key: `all`, value: `{ "at": <unix ms> }`).
    pub const LIKED_CLEAR: &str = "liked_clear";
    pub const PLAYLIST: &str = "playlist";
    pub const FOLLOWED: &str = "followed";
    pub const HIDDEN: &str = "hidden";
    pub const ALBUM: &str = "album";
    pub const SEARCH: &str = "search";
    pub const DOWNLOAD: &str = "download";
    pub const SETTING: &str = "setting";
    /// A list downloads its new songs by itself (key: `liked` or a playlist id).
    pub const AUTO_DOWNLOAD: &str = "autodl";
    /// The version the listener picked with "Not the right one" (key: the
    /// song's `source:id`, value: `{ original, chosen }`), so every device of
    /// the account plays it.
    pub const SONG_MATCH: &str = "song_match";
    /// End-to-end encrypted on the device; the server only stores the blob.
    pub const SECRET: &str = "secret";
    /// Any other item, end-to-end encrypted with the account's data key: the
    /// key is a keyed hash of the real `(kind, key)`, the value
    /// `{v, kid, op, n, ct}`. Logical deletions and ordering metadata stay
    /// inside the authenticated ciphertext. The server cannot read either.
    /// (Kinds are letters and `_` only; servers refuse anything else.)
    pub const E2E: &str = "sealed";
    /// An encrypted playlist; servers check its `rev` like [`PLAYLIST`].
    pub const E2E_PLAYLIST: &str = "sealed_playlist";
    /// Wrapped copies of the data key and device public keys (never the
    /// data key in the clear, except `escrow` on accounts without a password).
    pub const KEYRING: &str = "keyring";
}

/// One synced thing. Last writer (by `updated_at`, then device id) wins per
/// `(kind, key)`; deletions are tombstones (`deleted`, no value).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncItem {
    pub kind: String,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    /// Client clock, Unix ms.
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// Assigned by the server; 0 in pushes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rev: u64,
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

/// `POST /v1/sync/push`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncPushRequest {
    pub items: Vec<SyncItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncPushResponse {
    /// The account's newest revision after this push.
    pub rev: u64,
    pub accepted: u32,
    /// Pushed items that lost against a newer server copy, with that copy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale: Vec<SyncItem>,
}

/// `GET /v1/sync/pull?since={rev}&limit={n}`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncPullResponse {
    pub items: Vec<SyncItem>,
    /// Pass as `since` next time.
    pub rev: u64,
    /// More items are waiting; pull again right away.
    #[serde(default)]
    pub more: bool,
    /// `since` is older than the tombstone horizon: pull from 0 and push local
    /// items again.
    #[serde(default)]
    pub reset: bool,
}

/// Password sign-in. The password never leaves the device: clients derive
/// `key = Argon2id(password, salt)` with these parameters and send the key;
/// the server stores only a SHA-256 of it. Every client must use exactly these.
pub mod password_kdf {
    /// Memory in KiB (19 MiB, OWASP minimum for Argon2id).
    pub const M_KIB: u32 = 19_456;
    pub const T_COST: u32 = 2;
    pub const P_COST: u32 = 1;
    /// Key length in bytes (base64url on the wire).
    pub const KEY_LEN: usize = 32;
    /// Random salt length in bytes (base64url on the wire).
    pub const SALT_LEN: usize = 16;
    pub const MIN_PASSWORD_CHARS: usize = 10;
}

/// Key that encrypts data with the account password, derived on the device
/// only. It uses Argon2id with its own parameters and secret, so no salt a
/// server hands out for [`password_kdf`] can make the sign-in key equal it.
pub mod vault_kdf {
    pub const M_KIB: u32 = 65_536;
    pub const T_COST: u32 = 3;
    pub const P_COST: u32 = 1;
    pub const KEY_LEN: usize = 32;
    /// Argon2 secret input: domain separation from the sign-in key.
    pub const SECRET: &[u8] = b"glyph-vault-v2";
    /// Salt = first 16 bytes of `SHA-256(SALT_PREFIX + account id)`.
    pub const SALT_PREFIX: &str = "glyph-vault-v2:";
}

/// `GET /v1/account/password/salt/{handle}`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PasswordSalt {
    pub salt: String,
}

/// `POST /v1/account/password/register`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PasswordRegisterRequest {
    pub handle: String,
    pub salt: String,
    pub key: String,
    pub device_name: String,
    pub platform: String,
}

/// `POST /v1/account/password/login`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PasswordLoginRequest {
    pub handle: String,
    pub key: String,
    pub device_name: String,
    pub platform: String,
}

/// `PUT /v1/account/password` (signed in): set or change the password.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PasswordSetRequest {
    pub salt: String,
    pub key: String,
}

/// `POST /v1/account/password/check` (signed in): is this the password key?
/// 200, or 403 `wrong_password`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PasswordCheckRequest {
    pub key: String,
}

/// Answer of a password sign-up: the session plus the one-time recovery code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignupResponse {
    pub session: Session,
    pub recovery_code: String,
}

/// `POST /v1/account/passkey/link` (signed in): browser page that adds a passkey.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkStartResponse {
    pub url: String,
    pub expires_in_s: u64,
}

#[cfg(test)]
mod account_tests {
    use super::*;

    #[test]
    fn explicit_rating_tri_state_and_legacy_fallback() {
        let mut t: Track = serde_json::from_str(r#"{"id":"v","source":"youtube","title":"t","artist":"a"}"#).unwrap();
        assert_eq!(t.rating(), ExplicitRating::Unknown);
        assert!(t.explicit_unknown() && t.maybe_explicit());
        t.external_ids.insert(ProviderId::Deezer, "1".into());
        assert_eq!(t.rating(), ExplicitRating::Clean);
        assert!(!t.explicit_unknown() && !t.maybe_explicit());
        // Explicit Unknown overrides legacy source inference (e.g. Deezer "no advice").
        t.set_rating(ExplicitRating::Unknown);
        assert!(t.explicit_unknown() && t.maybe_explicit() && !t.explicit);
        // Confirmed Clean on an unrated source works too.
        t.external_ids.clear();
        t.set_rating(ExplicitRating::Clean);
        assert!(!t.explicit_unknown() && !t.maybe_explicit());
        // Explicit always wins.
        t.set_rating(ExplicitRating::Explicit);
        assert!(t.explicit && !t.explicit_unknown() && t.maybe_explicit());
        // Unrated SoundCloud / Audius without explicit_rating stay Unknown.
        let sc: Track = serde_json::from_str(r#"{"id":"1","source":"soundcloud","title":"t","artist":"a"}"#).unwrap();
        assert!(sc.explicit_unknown() && sc.maybe_explicit());
        // Merging prefers Explicit > Clean > Unknown.
        assert_eq!(ExplicitRating::Unknown.merge(ExplicitRating::Clean), ExplicitRating::Clean);
        assert_eq!(ExplicitRating::Clean.merge(ExplicitRating::Explicit), ExplicitRating::Explicit);
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub mod network;
/// Finds the exact asset in a sha256sum manifest. A legacy sidecar may
/// contain only a single hash; named entries must never match another file.
pub fn checksum_for_asset(text: &str, filename: &str) -> Option<String> {
    let mut found = None;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let mut parts = line.splitn(2, char::is_whitespace);
        let hash = parts.next()?;
        let name = parts.next().map(|n| n.trim_start().trim_start_matches('*'));
        if name.is_some_and(|n| n != filename) { continue; }
        if name.is_none() && text.split_whitespace().count() != 1 { continue; }
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) || found.is_some() { return None; }
        found = Some(hash.to_ascii_lowercase());
    }
    found
}

#[cfg(test)]
mod checksum_tests {
    use super::checksum_for_asset;
    #[test]
    fn selects_exact_filename_and_rejects_missing_or_duplicate_entries() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let sums = format!("{b}  other.zip\r\n{a} *glyph.zip\r\n");
        assert_eq!(checksum_for_asset(&sums, "glyph.zip"), Some(a.clone()));
        assert_eq!(checksum_for_asset(&sums, "missing.zip"), None);
        assert_eq!(checksum_for_asset(&sums.repeat(2), "glyph.zip"), None);
        assert_eq!(checksum_for_asset(&a, "glyph.zip"), Some(a));
        assert_eq!(checksum_for_asset("bad  glyph.zip", "glyph.zip"), None);
    }
}

/// Model Context Protocol (MCP): AI assistants control the Glyph app.
///
/// The app serves MCP itself on `http://127.0.0.1:<port>/mcp` ("local"), or
/// a signed-in app is reached through the Glyph server ("server"): the
/// assistant talks to `<server>/mcp` with the user's MCP token, the server
/// queues the tool call, the app picks it up (`GET /v1/mcp/pull`), runs it
/// and posts the result (`POST /v1/mcp/result`). Both offer the same tools,
/// defined here.
pub mod mcp {
    use serde::{Deserialize, Serialize};

    /// MCP revision both ends speak (Streamable HTTP, JSON responses).
    pub const PROTOCOL_VERSION: &str = "2025-06-18";
    /// MCP revisions this server accepts, newest first.
    pub const SUPPORTED_PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
    /// Name of the call that asks the app for the tools its user allows
    /// (`tools/list` through the server relay). The app answers
    /// `{"tools": [...]}` with [`Permissions::tools`].
    pub const LIST_TOOLS: &str = "tools/list";
    /// Longest wait for the app's answer to one tool call (ms).
    pub const CALL_TIMEOUT_MS: u64 = 25_000;
    /// The docs' own MCP server; the app's `docs_search` / `docs_read` ask it.
    pub const DOCS_MCP_URL: &str = crate::glyph_origin!("docs", "/mcp");
    /// Public error-code MCP server (`errors.glyph.my/mcp`).
    pub const ERRORS_MCP_URL: &str = crate::glyph_origin!("errors", "/mcp");
    /// How long one `pull` waits for a call before answering empty (ms).
    pub const PULL_WAIT_MS: u64 = 20_000;

    /// One queued tool call (server -> app).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Call {
        pub id: String,
        pub name: String,
        #[serde(default)]
        pub arguments: serde_json::Value,
    }

    #[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
    pub struct PullResponse {
        #[serde(default)]
        pub calls: Vec<Call>,
        /// Assistants asking for access (OAuth sign-in on the server's page):
        /// the app asks the user and answers with [`Decision`].
        #[serde(default)]
        pub approvals: Vec<Approval>,
        /// Ids of every access request still open (answered and expired
        /// ones are gone). The app closes prompts that are not listed here,
        /// on every device. `None` from older servers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub pending: Option<Vec<String>>,
        /// When true, the server queued a synced or device-targeted plugin
        /// change that this device should sync right away.
        #[serde(default)]
        pub plugin_sync: bool,
        /// Latest account-wide MCP access & enabled state, if available.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub access_state: Option<AccessState>,
    }

    /// An assistant asks to control Glyph; the same code shows on its sign-in page.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Approval {
        pub id: String,
        /// Name the assistant registered with (e.g. "Claude").
        pub client: String,
        pub code: String,
    }

    /// `POST /v1/mcp/approve`.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Decision {
        pub id: String,
        pub allow: bool,
    }

    /// The app's answer to one call (app -> server). `result` is an MCP
    /// `CallToolResult` (`content`, `structuredContent`, `isError`).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct ResultRequest {
        pub id: String,
        pub result: serde_json::Value,
    }

    /// Optional options when creating a manual MCP token (`POST /v1/mcp/token`).
    #[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
    pub struct TokenRequest {
        #[serde(default)]
        pub name: Option<String>,
    }

    /// A fresh MCP token for the signed-in user (shown once; the server only
    /// keeps its hash) and the endpoint to give the assistant.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct TokenResponse {
        pub token: String,
        pub url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub session_id: Option<String>,
    }

    /// Connected AI assistant session recorded by the server.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Session {
        pub id: String,
        pub name: String,
        #[serde(default)]
        pub client_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub site: Option<String>,
        #[serde(default)]
        pub kind: String,
        pub created_at: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub last_used_at: Option<u64>,
    }

    /// `PATCH /v1/mcp/sessions/{id}`.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct SessionPatch {
        pub name: String,
    }

    /// `POST /v1/mcp/oauth/claim`.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct ClaimRequest {
        pub id: String,
    }

    fn obj(props: serde_json::Value, required: &[&str]) -> serde_json::Value {
        serde_json::json!({ "type": "object", "properties": props, "required": required })
    }

    fn tool(name: &str, description: &str, schema: serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "name": name, "description": description, "inputSchema": schema })
    }

    /// Every tool the app offers, as MCP `tools/list` entries.
    pub fn tools() -> Vec<serde_json::Value> {
        use serde_json::json;
        let none = || obj(json!({}), &[]);
        let song = json!({ "type": "string", "description": "Song reference from search / queue / playlist results (`ref`)." });
        let query = json!({ "type": "string", "description": "Free text, e.g. \"Daft Punk - One More Time\". Used when no ref is given." });
        vec![
            tool("now_playing", "What Glyph plays right now: song, position, volume, shuffle, repeat, queue length.", none()),
            tool("play", "Resume playback.", none()),
            tool("pause", "Pause playback.", none()),
            tool("toggle_play", "Play / pause.", none()),
            tool("next", "Skip to the next song.", none()),
            tool("previous", "Back to the previous song.", none()),
            tool("seek", "Jump to a position in the current song.", obj(json!({ "seconds": { "type": "number", "minimum": 0 } }), &["seconds"])),
            tool("set_volume", "Set the volume (0-100).", obj(json!({ "volume": { "type": "number", "minimum": 0, "maximum": 100 } }), &["volume"])),
            tool("set_shuffle", "Shuffle on / off; optionally smart (spreads artists) or random.", obj(json!({ "on": { "type": "boolean" }, "style": { "type": "string", "enum": ["smart", "random"] } }), &["on"])),
            tool("set_repeat", "Repeat mode.", obj(json!({ "mode": { "type": "string", "enum": ["off", "all", "one"] } }), &["mode"])),
            tool("search", "Search songs. Results carry a `ref` for the other tools.", obj(json!({ "query": { "type": "string" }, "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }), &["query"])),
            tool("play_song", "Play a song now (by ref, or the best search hit for query).", obj(json!({ "ref": song, "query": query }), &[])),
            tool("play_artist", "Play an artist's songs.", obj(json!({ "name": { "type": "string" }, "shuffle": { "type": "boolean" } }), &["name"])),
            tool("queue_add", "Add a song to the queue (\"Up next\"); `next` puts it first.", obj(json!({ "ref": song, "query": query, "next": { "type": "boolean" } }), &[])),
            tool("get_queue", "The current queue: songs queued by hand and what plays next from the list.", none()),
            tool("queue_remove", "Remove one upcoming song from the queue at `index` (0-based into get_queue).", obj(json!({ "index": { "type": "integer", "minimum": 0 } }), &["index"])),
            tool("queue_move", "Move an upcoming song in the queue from `from` to `to` (0-based into get_queue).", obj(json!({ "from": { "type": "integer", "minimum": 0 }, "to": { "type": "integer", "minimum": 0 } }), &["from", "to"])),
            tool("queue_jump", "Jump to and play the upcoming song at `index` (0-based into get_queue).", obj(json!({ "index": { "type": "integer", "minimum": 0 } }), &["index"])),
            tool("queue_clear", "Clear all upcoming songs from the queue while keeping the current song.", none()),
            tool("start_radio", "Start radio (similar songs) from the current song, a given song, an artist, or a playlist.", obj(json!({ "ref": song, "query": query, "artist": { "type": "string" }, "playlist_id": { "type": "string" } }), &[])),
            tool("sleep_timer", "Set, inspect, or turn off the sleep timer.", obj(json!({ "minutes": { "type": "integer", "minimum": 0, "maximum": 480 }, "end_of_song": { "type": "boolean" }, "off": { "type": "boolean" } }), &[])),
            tool("recent_songs", "Recently played songs (most recent first).", obj(json!({ "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }), &[])),
            tool("list_devices", "List signed-in account devices (including offline registered devices, online/MCP status, current song, playing state, volume, platform) and discovered network devices (Cast, AirPlay, Sonos, DLNA, MPD), plus the active output. Works even when no device is currently online.", none()),
            tool("play_on_device", "Play a song, artist, or playlist on another signed-in account device (by id or name), a network device, or \"local\".", obj(json!({
                "device": { "type": "string", "description": "Target device id or name from list_devices, or \"local\"." },
                "ref": song,
                "query": query,
                "artist": { "type": "string", "description": "Artist name to play on the target device." },
                "playlist_id": { "type": "string", "description": "Playlist id (from list_playlists, or \"liked\") to play on the target device." },
                "shuffle": { "type": "boolean" },
                "control": { "type": "boolean", "description": "Also switch this app into remote-control mode for that account device (default false)." }
            }), &["device"])),
            tool("select_device", "Switch active playback output to another signed-in account device (transferring or controlling playback), a network device, or \"local\" to return playback here.", obj(json!({
                "device": { "type": "string", "description": "Target device id or name from list_devices, or \"local\"." }
            }), &["device"])),
            tool("list_playlists", "The user's playlists (id, name, song count).", none()),
            tool("get_playlist", "Songs of a playlist (`liked` for Liked Songs).", obj(json!({ "id": { "type": "string" } }), &["id"])),
            tool("play_playlist", "Play a playlist (`liked` for Liked Songs).", obj(json!({ "id": { "type": "string" }, "shuffle": { "type": "boolean" } }), &["id"])),
            tool("create_playlist", "Create a playlist, optionally with songs.", obj(json!({ "name": { "type": "string", "maxLength": 100 }, "refs": { "type": "array", "items": song } }), &["name"])),
            tool("rename_playlist", "Rename a playlist.", obj(json!({ "id": { "type": "string" }, "name": { "type": "string", "maxLength": 100 } }), &["id", "name"])),
            tool("delete_playlist", "Delete a playlist.", obj(json!({ "id": { "type": "string" } }), &["id"])),
            tool("add_to_playlist", "Add songs to a playlist.", obj(json!({ "id": { "type": "string" }, "refs": { "type": "array", "items": song } }), &["id", "refs"])),
            tool("remove_from_playlist", "Remove the song at `index` (0-based) from a playlist.", obj(json!({ "id": { "type": "string" }, "index": { "type": "integer", "minimum": 0 } }), &["id", "index"])),
            tool("like", "Like a song (the current one without ref).", obj(json!({ "ref": song }), &[])),
            tool("unlike", "Remove a song from Liked Songs (the current one without ref).", obj(json!({ "ref": song }), &[])),
            tool("list_followed", "Followed artists in the user's library.", none()),
            tool("follow_artist", "Follow or unfollow an artist.", obj(json!({ "name": { "type": "string" }, "follow": { "type": "boolean" } }), &["name"])),
            tool("get_lyrics", "Lyrics of the current song: plain text, or with `timed` as LRC with [mm:ss.xx] line and <mm:ss.xx> word stamps. Also gives the song length (`duration_ms`).", obj(json!({ "timed": { "type": "boolean" } }), &[])),
            tool(
                "set_lyrics",
                "Write or replace the lyrics of a song (the current one without ref); they stay that song's lyrics and show at once. Send plain text, LRC with a [mm:ss.xx] stamp per line for line sync, or add <mm:ss.xx> before each word for word sync. Lines must have real times within the song length (see get_lyrics `duration_ms`).",
                obj(json!({ "lyrics": { "type": "string", "maxLength": 131072 }, "ref": song }), &["lyrics"]),
            ),
            tool("listening_stats", "Listening statistics, if the user turned them on.", obj(json!({ "range": { "type": "string", "enum": ["month", "last_month", "year", "all"] } }), &[])),
            tool(
                "get_settings",
                "Read Glyph's settings: language, look (theme, glow, background picture, contrast, text size), sound and equalizer, playback (pausing for other apps, phone media buttons), player and Now Playing, music taste and suggestions (Drift Radio), notifications, plugin updates, data saver, statistics, sharing, Discord, sources, updates and list sorting. Also lists the valid choices (themes, backgrounds, languages, EQ presets). `this_device` names the fields that stay on the device that answers; all others sync across the user's devices. Never shows device-bound settings (output device, volume, download folder, cache size, server address, shortcuts) or API keys.",
                obj(
                    json!({
                        "section": {
                            "type": "string",
                            "enum": ["all", "general", "appearance", "audio", "playback", "player", "recommendations", "notifications", "plugins", "stats", "sharing", "integrations", "providers", "updates", "lists"],
                            "description": "Optional section filter (default: all)."
                        }
                    }),
                    &[],
                ),
            ),
            tool(
                "set_settings",
                "Change one or more Glyph settings; synced ones reach all the user's signed-in devices. Send only the fields to change (same names as get_settings). Every value is checked; one bad value changes nothing. Output device, volume, download folder, cache size, server address, shortcuts and API keys cannot be changed.",
                obj(
                    json!({
                        "general": {
                            "type": "object",
                            "properties": {
                                "language": { "type": "string", "description": "Language code (e.g. 'en', 'de', 'fr', 'es') or 'system'." }
                            }
                        },
                        "appearance": {
                            "type": "object",
                            "description": "Appearance & visual settings.",
                            "properties": {
                                "theme": { "type": "string", "description": "Built-in theme ('glyph', 'ember', 'ocean', 'forest', 'violet', 'crimson', 'mono') or installed 'plugin:<id>'." },
                                "glow_shape": { "type": "string", "enum": ["auto", "strahl", "band", "sonnenaufgang", "horizont", "solid"] },
                                "intensity": { "type": "number", "minimum": 0, "maximum": 1 },
                                "music_reactivity": { "type": "number", "minimum": 0, "maximum": 1 },
                                "ascii_covers": { "type": "boolean" },
                                "ascii_effects": { "type": "boolean" },
                                "startup_animation": { "type": "boolean" },
                                "throttle_unfocused": { "type": "boolean" },
                                "solid_color": { "type": "string", "description": "Colour of the 'solid' background glow as #rrggbb; empty for the theme's own." },
                                "background_image": { "type": "string", "description": "Picture behind the app: '' for none, or an id from get_settings available.backgrounds (`own:<name>` or `plugin:<id>/<n>`)." },
                                "background_dim": { "type": "number", "minimum": 0, "maximum": 0.9, "description": "How much the picture is darkened." },
                                "background_blur": { "type": "number", "minimum": 0, "maximum": 1 },
                                "contrast": { "type": "string", "enum": ["auto", "light", "dark"], "description": "Text colour over the background." },
                                "text_size": { "type": "number", "minimum": 0.9, "maximum": 1.3, "description": "Text size factor (1 = normal). Kept on the device that answers." },
                                "list_glow": { "type": "boolean", "description": "Colour wash from the cover behind the top of playlists and albums. Kept on the device that answers." },
                                "inline_tips": { "type": "boolean", "description": "Show setting explanations as small text under each label (like on phones) instead of hover (i) tooltips on desktop." }
                            }
                        },
                        "audio": {
                            "type": "object",
                            "properties": {
                                "quality": { "type": "string", "enum": ["auto", "low", "standard", "high"] },
                                "download_quality": { "type": "string", "enum": ["auto", "low", "standard", "high"] },
                                "crossfade_s": { "type": "integer", "minimum": 0, "maximum": 20 },
                                "level": { "type": "string", "enum": ["loud", "normal", "quiet"] },
                                "normalize": { "type": "boolean" },
                                "hide_explicit": { "type": "boolean" },
                                "eq_enabled": { "type": "boolean" },
                                "eq_preset": { "type": "string", "description": "Built-in EQ preset key (e.g. 'flat', 'bass_boost', 'rock', 'vocal'), 'user:<name>', or 'custom'." },
                                "eq_gains": { "type": "array", "items": { "type": "number", "minimum": -12, "maximum": 12 }, "minItems": 10, "maxItems": 10 },
                                "eq_bass_db": { "type": "number", "minimum": -12, "maximum": 12 },
                                "eq_headroom_db": { "type": "number", "minimum": 0, "maximum": 12 },
                                "channels": { "type": "string", "enum": ["mono", "stereo", "spatial"], "description": "Mono, stereo or spatial sound. Kept on the device that answers." },
                                "data_saver": { "type": "boolean", "description": "Data saver: smaller pictures and lower stream quality. Kept on the device that answers." }
                            }
                        },
                        "playback": {
                            "type": "object",
                            "properties": {
                                "shuffle_style": { "type": "string", "enum": ["smart", "random"] },
                                "skip_unplayable": { "type": "boolean" },
                                "patient_search": { "type": "boolean" },
                                "pause_for_others": { "type": "boolean", "description": "Pause when another app plays sound." },
                                "resume_after_others": { "type": "boolean", "description": "Play on when that other sound stops." },
                                "media_buttons": { "type": "array", "maxItems": 2, "uniqueItems": true, "items": { "type": "string", "enum": ["like", "download", "shuffle", "repeat", "speed"] }, "description": "Extra buttons in the phone's media player. Choose up to two." }
                            }
                        },
                        "player": {
                            "type": "object",
                            "properties": {
                                "shuffle": { "type": "boolean" },
                                "repeat": { "type": "string", "enum": ["off", "all", "one"] },
                                "show_queue": { "type": "boolean" },
                                "mini_large": { "type": "boolean" },
                                "np_download": { "type": "boolean", "description": "Download button in Now Playing. Kept on the device that answers." },
                                "np_lyrics": { "type": "boolean", "description": "Lyrics next to the cover in Now Playing. Kept on the device that answers." },
                                "np_lyric_line": { "type": "boolean", "description": "One synced lyric line in phone Now Playing. Kept on the device that answers." },
                                "np_cover_color": { "type": "boolean", "description": "Colour from the cover in phone Now Playing. Kept on the device that answers." },
                                "np_cover_bg": { "type": "boolean", "description": "Moving cover colour behind desktop Now Playing. Kept on the device that answers." },
                                "np_bg": { "type": "string", "enum": ["cover", "artist", "off"], "description": "Now Playing background style: cover (moving cover colors), artist (artist picture), or off. Kept on the device that answers." }
                            }
                        },
                        "recommendations": {
                            "type": "object",
                            "description": "Music taste, suggestions and radio.",
                            "properties": {
                                "taste": { "type": "boolean", "description": "Learn the user's music taste (mixes, radio, search order)." },
                                "server_taste": { "type": "boolean", "description": "Let the Glyph server help with suggestions (off: only on the device)." },
                                "artist_tags": { "type": "boolean", "description": "Use genre, mood and era tags of artists." },
                                "drift_radio": { "type": "boolean", "description": "Beta: Drift Radio keeps playing from Glyph's own artist map when the queue ends." },
                                "suggestions": { "type": "boolean", "description": "Show 'Recommended' rows on Home and under own playlists. Kept on the device that answers." }
                            }
                        },
                        "notifications": {
                            "type": "object",
                            "description": "Notifications. Plain fields: what notifies the user (phone notification or pop-up). center_* fields: what shows in the notification center behind the bell. Kept on the device that answers.",
                            "properties": {
                                "app_updates": { "type": "boolean" },
                                "new_releases": { "type": "boolean", "description": "New songs from followed artists." },
                                "invites": { "type": "boolean", "description": "Invites to edit someone's playlist." },
                                "activity": { "type": "boolean", "description": "Someone joined one of the user's shared playlists." },
                                "bell": { "type": "boolean", "description": "Show the notification bell in the top bar." },
                                "center_invites": { "type": "boolean" },
                                "center_activity": { "type": "boolean" },
                                "center_releases": { "type": "boolean" },
                                "center_updates": { "type": "boolean" }
                            }
                        },
                        "plugins": {
                            "type": "object",
                            "properties": {
                                "auto_update": { "type": "boolean", "description": "Update installed plugins by themselves. Kept on the device that answers." }
                            }
                        },
                        "stats": {
                            "type": "object",
                            "properties": { "enabled": { "type": "boolean" } }
                        },
                        "sharing": {
                            "type": "object",
                            "properties": {
                                "glyph_links": { "type": "boolean" },
                                "community_charts": { "type": "boolean" },
                                "profile_sections": { "type": "array", "items": { "type": "string", "enum": ["now", "playlists", "top", "recent", "artists"] } }
                            }
                        },
                        "integrations": {
                            "type": "object",
                            "properties": {
                                "discord_presence": { "type": "boolean" },
                                "discord_client_id": { "type": "string" }
                            }
                        },
                        "providers": {
                            "type": "object",
                            "properties": {
                                "enabled": { "type": "array", "items": { "type": "string" } },
                                "priority": { "type": "array", "items": { "type": "string" } },
                                "youtube_daily_searches": { "type": "integer", "minimum": 0 }
                            }
                        },
                        "updates": {
                            "type": "object",
                            "properties": {
                                "check_on_start": { "type": "boolean" },
                                "auto_install": { "type": "boolean" },
                                "channel": { "type": "string", "enum": ["stable", "prerelease"] }
                            }
                        },
                        "lists": {
                            "type": "object",
                            "properties": {
                                "sort": { "type": "object", "additionalProperties": { "type": "string", "enum": ["custom", "title", "artist", "album", "duration"] } }
                            }
                        },
                        "language": { "type": "string", "description": "Shortcut for general.language." },
                        "theme": { "type": "string", "description": "Shortcut for appearance.theme." },
                        "glow_shape": { "type": "string", "description": "Shortcut for appearance.glow_shape." }
                    }),
                    &[],
                ),
            ),
            // ---- downloads
            tool("list_downloads", "Songs saved for offline use on the device that answers, plus downloads running now with their progress (0-1) and downloads waiting for another device of the account.", obj(json!({ "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Most downloaded songs to list (default 100)." } }), &[])),
            tool("download", "Download songs for offline use on the device that answers: one song (ref or query), a playlist (`playlist_id`, `liked` for Liked Songs) or an album (`album` + `artist`). For another device of the account use download_on_device.", obj(json!({
                "ref": song,
                "query": query,
                "playlist_id": { "type": "string", "description": "Playlist id from list_playlists, or \"liked\"." },
                "album": { "type": "string", "description": "Album title (with `artist`)." },
                "artist": { "type": "string", "description": "Album artist (with `album`)." }
            }), &[])),
            tool("download_on_device", "Start a download on another device of the user's account (by id or name from list_devices): a song, a playlist or an album, like download. If that device is offline or busy, the download waits in the account and starts there as soon as the device is online again.", obj(json!({
                "device": { "type": "string", "description": "Device id or name from list_devices (account_devices)." },
                "ref": song,
                "query": query,
                "playlist_id": { "type": "string", "description": "Playlist id from list_playlists, or \"liked\"." },
                "album": { "type": "string", "description": "Album title (with `artist`)." },
                "artist": { "type": "string", "description": "Album artist (with `album`)." }
            }), &["device"])),
            tool("delete_download", "Delete downloaded songs from the device that answers (the songs stay in playlists and Liked Songs). Give `refs`, or `playlist_id` to delete the downloads of a whole playlist.", obj(json!({
                "refs": { "type": "array", "items": song },
                "playlist_id": { "type": "string", "description": "Playlist id, or \"liked\"." }
            }), &[])),
            tool("cancel_download", "Stop downloads that are running or waiting (`refs`), or all of them (`all: true`).", obj(json!({ "refs": { "type": "array", "items": song }, "all": { "type": "boolean" } }), &[])),
            tool("set_auto_download", "Let a playlist (or Liked Songs, id `liked`) download new songs by itself, or stop that.", obj(json!({ "playlist_id": { "type": "string" }, "on": { "type": "boolean" } }), &["playlist_id", "on"])),
            // ---- jam
            tool("jam_status", "The Jam (listening together) this device is in: code, invite link, host, members, what plays and the shared queue. `jam: null` when there is none.", none()),
            tool("jam_start", "Start a Jam (listen together with friends). Needs a signed-in account. Answers the code and the invite link to send to friends.", none()),
            tool("jam_join", "Join a friend's Jam by its code or invite link.", obj(json!({ "code": { "type": "string", "description": "Jam code (6 letters/digits) or invite link." } }), &["code"])),
            tool("jam_stop", "Leave the Jam; if this device hosts it, the Jam ends for everyone.", none()),
            tool("jam_invite_link", "The invite link and code of the running Jam, to send to friends.", none()),
            // ---- equalizer presets
            tool("list_eq_presets", "Equalizer presets: the built-in ones and the user's own (with their 10 band gains in dB, 32 Hz to 16 kHz), and which one is on.", none()),
            tool("save_eq_preset", "Save an own equalizer preset under `name` (an existing own preset of that name is replaced) and switch to it. Without `gains` the current equalizer curve is saved.", obj(json!({
                "name": { "type": "string", "maxLength": 40 },
                "gains": { "type": "array", "items": { "type": "number", "minimum": -12, "maximum": 12 }, "minItems": 10, "maxItems": 10, "description": "10 band gains in dB, 32 Hz to 16 kHz." }
            }), &["name"])),
            tool("delete_eq_preset", "Delete one of the user's own equalizer presets by name. If it was on, the equalizer keeps its curve as 'custom'.", obj(json!({ "name": { "type": "string" } }), &["name"])),
            // ---- playlists
            tool("move_in_playlist", "Move the song at `from` to `to` in a playlist (0-based, as get_playlist lists them).", obj(json!({ "id": { "type": "string" }, "from": { "type": "integer", "minimum": 0 }, "to": { "type": "integer", "minimum": 0 } }), &["id", "from", "to"])),
            tool("set_playlist_details", "Change a playlist's description and/or cover picture. `cover` is a picture as a data URL or base64 (PNG, JPEG or WebP, at most 1024x1024 and 512 KB); `remove_cover: true` goes back to the cover made from its songs.", obj(json!({
                "id": { "type": "string" },
                "description": { "type": "string", "maxLength": 300, "description": "Empty text removes the description." },
                "cover": { "type": "string" },
                "remove_cover": { "type": "boolean" }
            }), &["id"])),
            tool("copy_playlist", "Make a copy of a playlist (or of Liked Songs, id `liked`) as a new playlist.", obj(json!({ "id": { "type": "string" }, "name": { "type": "string", "maxLength": 100, "description": "Name of the copy (default: \"<name> (copy)\")." } }), &["id"])),
            tool("merge_playlists", "Put the songs of several playlists together: into the playlist `into`, or into a new playlist called `name`. Songs that are already there are not added twice. With `delete_sources` the other playlists are deleted afterwards (they can be restored from the trash in the app).", obj(json!({
                "ids": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Playlists to take the songs from (`liked` allowed)." },
                "into": { "type": "string", "description": "Existing playlist to add them to." },
                "name": { "type": "string", "maxLength": 100, "description": "Or: name of a new playlist." },
                "delete_sources": { "type": "boolean" }
            }), &["ids"])),
            tool("remove_duplicates", "Remove songs that are in a playlist more than once (the first one stays). Answers how many were removed.", obj(json!({ "id": { "type": "string" } }), &["id"])),
            // ---- library
            tool("list_saved_albums", "Albums saved in the user's library.", none()),
            tool("save_album", "Save an album to the library, or remove it (`save: false`).", obj(json!({ "album": { "type": "string" }, "artist": { "type": "string" }, "save": { "type": "boolean" } }), &["album", "artist"])),
            tool("list_hidden_artists", "Artists the user hid (their songs never show in search, radio or suggestions).", none()),
            tool("hide_artist", "Hide an artist everywhere (search, radio, suggestions), or show them again (`hide: false`).", obj(json!({ "name": { "type": "string" }, "hide": { "type": "boolean" } }), &["name"])),
            tool("clear_history", "Delete the history: recently played songs, recent searches, or both (`all`, default). Liked songs, playlists and statistics stay.", obj(json!({ "what": { "type": "string", "enum": ["all", "played", "searches"] } }), &[])),
            // ---- discover
            tool("get_recommendations", "Songs Glyph recommends for the user, popular songs right now and the user's daily mixes. Results carry a `ref`.", obj(json!({ "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }), &[])),
            tool("new_releases", "New albums and songs from the artists the user follows (newest first).", obj(json!({ "limit": { "type": "integer", "minimum": 1, "maximum": 50 } }), &[])),
            tool("similar_artists", "Artists similar to `artist`, and a few similar songs.", obj(json!({ "artist": { "type": "string" } }), &["artist"])),
            tool("get_album", "Songs of an album (by title and artist). Results carry a `ref`.", obj(json!({ "album": { "type": "string" }, "artist": { "type": "string" } }), &["album", "artist"])),
            tool("play_album", "Play an album from its first song (or shuffled).", obj(json!({ "album": { "type": "string" }, "artist": { "type": "string" }, "shuffle": { "type": "boolean" } }), &["album", "artist"])),
            tool("set_radio", "Keep playing similar songs when the queue ends (radio), or stop when it ends.", obj(json!({ "on": { "type": "boolean" } }), &["on"])),
            // ---- sharing
            tool("share_link", "Make a link to share a song (`ref`/`query`), a playlist (`playlist_id`), an album (`album` + `artist`) or an artist (`artist` alone). Glyph links open in Glyph and on the web; the link is not copied anywhere.", obj(json!({
                "ref": song,
                "query": query,
                "playlist_id": { "type": "string" },
                "album": { "type": "string" },
                "artist": { "type": "string" }
            }), &[])),
            // ---- app
            tool("open_page", "Open a page in the Glyph app on the device that answers: home, search (with `query`), library, stats, downloads, liked, a playlist (`id`), an artist (`name`), an album (`name` + `artist`), a profile (`name` = handle) or a settings page (`settings`).", obj(json!({
                "page": { "type": "string", "enum": ["home", "search", "library", "stats", "downloads", "liked", "playlist", "artist", "album", "profile", "settings", "now_playing"] },
                "id": { "type": "string", "description": "Playlist id for page playlist." },
                "name": { "type": "string", "description": "Artist name, album title or profile handle." },
                "artist": { "type": "string", "description": "Album artist for page album." },
                "query": { "type": "string", "description": "Search text for page search." },
                "settings": { "type": "string", "enum": ["overview", "playback", "audio", "appearance", "account", "storage", "integrations", "plugins", "notifications", "about"], "description": "Settings page for page settings (default overview)." }
            }), &["page"])),
            tool("mini_player", "Show or hide the mini player (desktop: the small window that stays on top).", obj(json!({ "on": { "type": "boolean" } }), &["on"])),
            tool("storage_info", "How much space Glyph uses on the device that answers: downloads, cover pictures, lyrics, catalog and stream cache.", none()),
            tool("clear_cache", "Free space on the device that answers: delete cached cover pictures, lyrics, catalog data or stream pieces (`all` = all of them). Downloads are never touched; they come back by themselves when needed.", obj(json!({ "what": { "type": "string", "enum": ["all", "covers", "lyrics", "catalog", "streams"] } }), &[])),
            // ---- devices
            tool("rename_device", "Rename a device of the user's account (by id or name from list_devices).", obj(json!({ "device": { "type": "string" }, "name": { "type": "string", "maxLength": 64 } }), &["device", "name"])),
            tool("list_plugins", "Installed and account-synced Glyph plugins and themes (id, name, kind, version, on/off, sync/delivery status) and the theme in use. Works even when no device is currently online.", none()),
            tool(
                "browse_plugins",
                "Search the Glyph plugin marketplace. Only `checked` entries (reviewed by Glyph) can be installed with install_plugin; community entries must be installed by the user in the app.",
                obj(json!({
                    "query": { "type": "string", "description": "Words to look for in name, author or description (optional)." },
                    "kind": { "type": "string", "enum": ["any", "theme", "plugin"], "description": "Only themes or only other plugins (default any)." }
                }), &[]),
            ),
            tool(
                "install_plugin",
                "Install (or update) a checked plugin or theme from the marketplace by id (from browse_plugins). Syncs across all signed-in devices by default (or targets specific registered `devices`, queuing offline devices until they reconnect). Works even when no device is currently online. With `apply`, a theme is switched on right away.",
                obj(json!({
                    "id": { "type": "string" },
                    "apply": { "type": "boolean", "description": "For themes: use it as the app theme now (default true)." },
                    "devices": { "type": "array", "items": { "type": "string" }, "description": "Optional target device ids or names (from list_devices). Omit for all signed-in devices (synced). Offline devices receive it automatically when they reconnect." },
                    "local_only": { "type": "boolean", "description": "Keep only on the local device without syncing to other devices in the account (default false)." }
                }), &["id"]),
            ),
            tool(
                "check_own_plugin",
                "Check a plugin you made yourself before installing it: Glyph reads its glyph-plugin.json, the code and every file of its look the same way it does when installing, and says what is wrong or what the plugin is. Send it in one of three ways: `zip_base64`, `files` or `path`. Works even when no device is online (for `zip_base64` / `files`). For the format of glyph-plugin.json use docs_search (\"plugin manifest\", \"theme plugin\", \"plugin look\").",
                obj(json!({
                    "zip_base64": { "type": "string", "description": "The plugin as a .zip file, base64 encoded. glyph-plugin.json at the top of the .zip or of its one folder." },
                    "files": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Or the plugin file by file: path -> text (e.g. {\"glyph-plugin.json\": \"{...}\", \"look/style.css\": \"...\"}). Binary files (fonts, pictures, .wasm) as \"base64:<data>\"." },
                    "path": { "type": "string", "description": "Or the full path of a .zip file on the device Glyph runs on." }
                }), &[]),
            ),
            tool(
                "install_own_plugin",
                "Install a plugin you made yourself (not from the marketplace). When connected through the server, no device needs to be online: by default the plugin is saved to the account and synced to all devices (or pass `devices` to target specific registered devices; offline devices receive it automatically as soon as they come online). Pass `local_only: true` to install only locally without syncing. Same input as check_own_plugin, which runs first. A plugin with code (`main`) is installed off until the user turns it on. With `apply`, a theme is switched on right away.",
                obj(json!({
                    "zip_base64": { "type": "string", "description": "The plugin as a .zip file, base64 encoded. glyph-plugin.json at the top of the .zip or of its one folder." },
                    "files": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Or the plugin file by file: path -> text (e.g. {\"glyph-plugin.json\": \"{...}\", \"look/style.css\": \"...\"}). Binary files (fonts, pictures, .wasm) as \"base64:<data>\"." },
                    "path": { "type": "string", "description": "Or the full path of a .zip file on the device Glyph runs on." },
                    "apply": { "type": "boolean", "description": "For themes: use it as the app theme now (default true)." },
                    "devices": { "type": "array", "items": { "type": "string" }, "description": "Optional target device ids or names (from list_devices). Omit for all signed-in devices (synced). Offline devices receive the plugin automatically as soon as they come online." },
                    "local_only": { "type": "boolean", "description": "Install only locally on one device without syncing to other devices in the account (default false)." }
                }), &[]),
            ),
            tool(
                "uninstall_plugin",
                "Remove an installed plugin or theme by id (syncs removal across devices unless `local_only` is true).",
                obj(json!({
                    "id": { "type": "string" },
                    "local_only": { "type": "boolean", "description": "Remove only locally without removing from other synced devices (default false)." }
                }), &["id"]),
            ),
            tool("enable_plugin", "Turn an installed plugin on or off without removing it.", obj(json!({ "id": { "type": "string" }, "on": { "type": "boolean" } }), &["id", "on"])),
            tool(
                "plugin_api_search",
                "Search everything a Glyph plugin can use or change before you write one: glyph-plugin.json fields, permissions, script functions (glyph.*) with their arguments and permission, events, look parts (spacing, corners, home, sidebar, tabs), style sheet hooks and variables, icon names for look.icons, Glyph's text keys for `strings` and `hide`, and the plugin docs. Use a few English words; `kind` narrows it (function, event, field, permission, script, part, css, icon, text, doc).",
                obj(json!({
                    "query": { "type": "string", "description": "Words to look for, like \"spacing\", \"toast\" or \"liked songs\"." },
                    "kind": { "type": "string", "description": "Only this kind (or the start of it)." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                }), &["query"]),
            ),
            tool(
                "screenshot",
                "A picture of the Glyph app as it shows now (an image), to see how a plugin or theme looks and fix it: after install_own_plugin, open its pages and look. `page` first opens a page like open_page does, or a plugin's own page (`plugin`), its card in Settings › Plugins (`plugin_settings`) or its own settings page (`plugin_options`), each with the plugin's `id`. Plugin code runs here. Shows the user's library, so it needs the plugins right.",
                obj(json!({
                    "page": { "type": "string", "enum": ["home", "library", "stats", "now_playing", "search", "downloads", "liked", "playlist", "artist", "album", "profile", "settings", "plugin", "plugin_settings", "plugin_options"], "description": "Open this page first (default: take the picture as it is)." },
                    "id": { "type": "string", "description": "For playlist: its id; for plugin, plugin_settings, plugin_options: the plugin id." },
                    "name": { "type": "string", "description": "For artist, album, profile." },
                    "artist": { "type": "string", "description": "For album." },
                    "query": { "type": "string", "description": "For search." },
                    "settings": { "type": "string", "description": "For settings: overview, playback, audio, appearance, account, storage, integrations, plugins, notifications, about." },
                    "wait_ms": { "type": "integer", "minimum": 0, "maximum": 10000, "description": "Wait this long after opening the page (default 1500)." }
                }), &[]),
            ),
            tool(
                "docs_search",
                "Search Glyph's documentation for how to do something in Glyph (settings, keyboard shortcuts, local files, downloads, equalizer, accounts, devices, plugins, self-hosting). Returns the best sections with their address and the path for docs_read. Use a few English keywords.",
                obj(json!({ "query": { "type": "string" }, "limit": { "type": "integer", "minimum": 1, "maximum": 10 } }), &["query"]),
            ),
            tool(
                "docs_read",
                "Read one page of Glyph's documentation (or one section) as Markdown; `path` comes from docs_search, e.g. `using-glyph/local-files.md#add-a-folder`.",
                obj(json!({ "path": { "type": "string" }, "section": { "type": "string" } }), &["path"]),
            ),
            tool(
                "error_lookup",
                "Look up one or more Glyph error codes (e.g. `GX-PLAY-012` or `gx-sync-003`). Returns what happened, how to fix it, when to open an issue, and direct docs links.",
                obj(json!({
                    "code": { "type": "string", "description": "Error code in GX-AREA-NNN format (case-insensitive)." },
                    "codes": { "type": "array", "items": { "type": "string" }, "description": "Optional list of multiple error codes to look up at once." }
                }), &[]),
            ),
            tool(
                "error_search",
                "Search Glyph's error code directory by symptom, keywords, or area (PLAY, SRC, SRCH, LIB, IMP, SYNC, AUTH, JAM, DEV, DL, UPD, PLG, NET, CFG, FS, MOB, WEB, MCP, SRV, CMP, RDLP).",
                obj(json!({
                    "query": { "type": "string", "description": "Keywords or symptom in English, or a partial code." },
                    "area": { "type": "string", "description": "Optional area filter (e.g. PLAY, SYNC, SRV)." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 25 }
                }), &["query"]),
            ),
        ]
    }

    /// Tools every assistant may use whatever the settings say: they read
    /// the public docs and error catalog, nothing of the user's.
    pub fn always_allowed(name: &str) -> bool {
        matches!(name, "docs_search" | "docs_read" | "error_lookup" | "error_search" | "plugin_api_search")
    }

    /// How much assistants may do in one [`Area`] (Settings › Integrations ›
    /// AI assistants). `Write` includes reading.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Access {
        None,
        Read,
        Write,
    }

    /// Groups of tools, each with its own [`Access`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Area {
        /// What plays, the queue, lyrics, search, recommendations, devices and
        /// the Jam; writing controls playback, the Jam, devices and app pages.
        Playback,
        /// Playlists, liked songs, albums, hidden artists, history, downloads
        /// and share links; writing changes them.
        Library,
        /// App settings (appearance, audio/EQ, playback, sources, etc.),
        /// equalizer presets and the cache.
        Settings,
        /// Listening statistics (read only).
        Stats,
        /// Plugins and themes: reading lists them and the marketplace;
        /// writing installs, removes and turns them on or off.
        Plugins,
    }

    impl Area {
        pub const ALL: [Area; 5] = [Area::Playback, Area::Library, Area::Settings, Area::Stats, Area::Plugins];

        /// `false` for areas without tools that change anything.
        pub fn has_write(self) -> bool {
            !matches!(self, Area::Stats)
        }
    }

    /// The area of a tool and whether it changes something; `None` for a
    /// name that is not a tool.
    pub fn tool_area(name: &str) -> Option<(Area, bool)> {
        Some(match name {
            "now_playing" | "get_queue" | "get_lyrics" | "search" | "list_devices" | "recent_songs" | "jam_status" | "jam_invite_link"
            | "get_recommendations" | "new_releases" | "similar_artists" | "get_album" => (Area::Playback, false),
            "play" | "pause" | "toggle_play" | "next" | "previous" | "seek" | "set_volume" | "set_shuffle" | "set_repeat"
            | "play_song" | "play_artist" | "queue_add" | "queue_remove" | "queue_move" | "queue_jump" | "queue_clear"
            | "play_playlist" | "start_radio" | "sleep_timer" | "play_on_device" | "select_device" | "jam_start" | "jam_join"
            | "jam_stop" | "play_album" | "set_radio" | "open_page" | "mini_player" | "rename_device" | "set_lyrics" => (Area::Playback, true),
            "list_playlists" | "get_playlist" | "list_followed" | "list_downloads" | "list_saved_albums" | "list_hidden_artists" => {
                (Area::Library, false)
            }
            "create_playlist" | "rename_playlist" | "delete_playlist" | "add_to_playlist" | "remove_from_playlist" | "like" | "unlike"
            | "follow_artist" | "download" | "download_on_device" | "delete_download" | "cancel_download" | "set_auto_download"
            | "move_in_playlist" | "set_playlist_details" | "copy_playlist" | "merge_playlists" | "remove_duplicates" | "save_album"
            | "hide_artist" | "clear_history" | "share_link" => (Area::Library, true),
            "listening_stats" => (Area::Stats, false),
            "get_settings" | "list_eq_presets" | "storage_info" => (Area::Settings, false),
            "set_settings" | "save_eq_preset" | "delete_eq_preset" | "clear_cache" => (Area::Settings, true),
            "list_plugins" | "browse_plugins" | "check_own_plugin" | "screenshot" => (Area::Plugins, false),
            "install_plugin" | "install_own_plugin" | "uninstall_plugin" | "enable_plugin" => (Area::Plugins, true),
            _ => return None,
        })
    }

    /// What assistants may do. By default they control playback and search,
    /// read playlists but do not change them, and see no statistics and no plugins.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(default)]
    pub struct Permissions {
        pub playback: Access,
        pub library: Access,
        #[serde(default = "default_write")]
        pub settings: Access,
        pub stats: Access,
        /// Off unless the user turns it on (plugins run code).
        pub plugins: Access,
    }

    fn default_write() -> Access {
        Access::Write
    }

    impl Default for Permissions {
        fn default() -> Self {
            Self { playback: Access::Write, library: Access::Read, settings: Access::Write, stats: Access::None, plugins: Access::None }
        }
    }

    impl Permissions {
        pub fn get(&self, area: Area) -> Access {
            match area {
                Area::Playback => self.playback,
                Area::Library => self.library,
                Area::Settings => self.settings,
                Area::Stats => self.stats,
                Area::Plugins => self.plugins,
            }
        }

        /// Sets `area`; `Write` on a read-only area counts as `Read`.
        pub fn set(&mut self, area: Area, access: Access) {
            let access = if access == Access::Write && !area.has_write() { Access::Read } else { access };
            match area {
                Area::Playback => self.playback = access,
                Area::Library => self.library = access,
                Area::Settings => self.settings = access,
                Area::Stats => self.stats = access,
                Area::Plugins => self.plugins = access,
            }
        }

        pub fn allows(&self, tool: &str) -> bool {
            match tool_area(tool) {
                Some((area, writes)) => match self.get(area) {
                    Access::None => false,
                    Access::Read => !writes,
                    Access::Write => true,
                },
                None => always_allowed(tool),
            }
        }

        /// `tools/list` entries of the allowed tools.
        pub fn tools(&self) -> Vec<serde_json::Value> {
            tools().into_iter().filter(|t| t["name"].as_str().is_some_and(|n| self.allows(n))).collect()
        }

        /// Takes the areas a JSON object names (`{"library": "write"}`) and
        /// keeps the rest, so an app that does not know an area (the web
        /// player has no plugins) never resets it.
        pub fn merge_json(&mut self, v: &serde_json::Value) {
            for (area, key) in [
                (Area::Playback, "playback"),
                (Area::Library, "library"),
                (Area::Settings, "settings"),
                (Area::Stats, "stats"),
                (Area::Plugins, "plugins"),
            ] {
                if let Some(a) = v.get(key).and_then(|x| serde_json::from_value::<Access>(x.clone()).ok()) {
                    self.set(area, a);
                }
            }
        }
    }

    /// `GET /v1/mcp/access`: what assistants may do, saved on the server for
    /// the account (`None` until an app in server mode saved it). The server
    /// checks every relayed call against it; `PUT /v1/mcp/access` changes it
    /// (only the areas the body names, plus optional `enabled`).
    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AccessState {
        pub access: Option<Permissions>,
        /// Account-wide MCP enabled toggle synced across devices (devices that
        /// explicitly chose "On this computer" keep their own local settings).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub enabled: Option<bool>,
        /// Server timestamp (ms) of the last change.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub updated_at: Option<u64>,
    }

    /// The tool definitions named in an app's [`LIST_TOOLS`] answer, taken
    /// from [`tools`] (an answer can only narrow the list, never add to it).
    /// `None` when the answer is not a tool list.
    pub fn listed_tools(answer: &serde_json::Value) -> Option<Vec<serde_json::Value>> {
        let names: Vec<&str> = answer.get("tools")?.as_array()?.iter().filter_map(|t| t["name"].as_str()).collect();
        Some(tools().into_iter().filter(|t| t["name"].as_str().is_some_and(|n| names.contains(&n))).collect())
    }

    /// A text `CallToolResult` (with the data as structured content too).
    pub fn text_result(value: &serde_json::Value, is_error: bool) -> serde_json::Value {
        let text = match value {
            serde_json::Value::String(s) => s.clone(),
            v => serde_json::to_string_pretty(v).unwrap_or_default(),
        };
        let mut r = serde_json::json!({ "content": [{ "type": "text", "text": text }], "isError": is_error });
        if value.is_object() {
            r["structuredContent"] = value.clone();
        }
        r
    }

    /// Answers the protocol-level JSON-RPC methods; `None` for `tools/call`
    /// (the caller runs the tool) and notifications (no answer).
    pub fn handle_meta(method: &str, server_name: &str, version: &str) -> Option<Result<serde_json::Value, (i64, String)>> {
        handle_meta_with_params(method, &serde_json::Value::Null, server_name, version)
    }

    /// Like [`handle_meta`], negotiating `protocolVersion` from `params` on `initialize`.
    pub fn handle_meta_with_params(
        method: &str,
        params: &serde_json::Value,
        server_name: &str,
        version: &str,
    ) -> Option<Result<serde_json::Value, (i64, String)>> {
        match method {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(serde_json::Value::as_str).unwrap_or("");
                let protocol_version = SUPPORTED_PROTOCOLS.iter().find(|v| **v == asked).copied().unwrap_or(PROTOCOL_VERSION);
                Some(Ok(serde_json::json!({
                    "protocolVersion": protocol_version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": server_name, "title": "Glyph", "version": version },
                    "instructions": "Controls the Glyph music app: playback, devices & remote playback, queue, radio, sleep timer, search, recommendations, albums, playlists, likes, followed and hidden artists, downloads (also on other devices of the account), Jam, share links, lyrics, equalizer presets, settings (appearance, audio/EQ, playback, sources, etc.), app pages and the mini player, and plugins & themes (if the user allows it). Songs are passed between tools by their `ref`. Use list_devices before play_on_device, select_device, download_on_device, rename_device, or targeting specific devices in install_own_plugin / install_plugin. Use get_settings before set_settings to inspect current cross-device settings and valid options. To change how Glyph looks, try a theme: browse_plugins (kind theme), then install_plugin. To make the user a plugin or theme of your own, look up what it can use with plugin_api_search (and docs_search), check it with check_own_plugin, install it with install_own_plugin, then look at it with screenshot (page plugin / plugin_settings / home) and fix what looks wrong, through the server this works even when no Glyph device is online (synced to all devices by default, or queued for specific `devices` until they come online). For how-to questions about Glyph itself (shortcuts, local setup) use docs_search, then docs_read."
                })))
            }
            "ping" => Some(Ok(serde_json::json!({}))),
            "tools/list" => Some(Ok(serde_json::json!({ "tools": tools() }))),
            "resources/list" => Some(Ok(serde_json::json!({ "resources": [] }))),
            "resources/templates/list" => Some(Ok(serde_json::json!({ "resourceTemplates": [] }))),
            "prompts/list" => Some(Ok(serde_json::json!({ "prompts": [] }))),
            "tools/call" => None,
            m if m.starts_with("notifications/") => None,
            _ => Some(Err((-32601, format!("method not found: {method}")))),
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn tools_have_unique_names_schemas_and_areas() {
            let tools = super::tools();
            let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
            assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));
            for name in &names {
                assert!(super::tool_area(name).is_some() || super::always_allowed(name), "{name} needs an area in tool_area");
            }
            assert_eq!(super::tool_area("rm_rf"), None);
            names.sort();
            let n = names.len();
            names.dedup();
            assert_eq!(names.len(), n);
            assert!(super::handle_meta("tools/list", "glyph", "1").unwrap().is_ok());
            assert!(super::handle_meta("tools/call", "glyph", "1").is_none());
            assert!(super::handle_meta("nope", "glyph", "1").unwrap().is_err());
        }

        #[test]
        fn permissions_and_listed_tools_filter_access() {
            use super::{Access, Area, Permissions};
            let p = Permissions::default();
            assert!(p.allows("play") && p.allows("search") && p.allows("list_playlists") && p.allows("set_settings"));
            assert!(!p.allows("delete_playlist") && !p.allows("like") && !p.allows("listening_stats"));
            assert!(!p.allows("list_plugins") && !p.allows("install_plugin"), "plugins stay off by default");
            assert!(!p.allows("rm_rf"));
            let mut none = p;
            for area in Area::ALL {
                none.set(area, Access::None);
            }
            // Only the docs stay: they hold nothing of the user's.
            assert!(none.tools().iter().all(|t| super::always_allowed(t["name"].as_str().unwrap())));
            assert!(none.allows("docs_search") && none.allows("docs_read") && !none.allows("now_playing") && !none.allows("get_settings"));
            let mut all = p;
            for area in Area::ALL {
                all.set(area, Access::Write);
            }
            assert_eq!(all.stats, Access::Read, "statistics have no write tools");
            assert_eq!(all.tools().len(), super::tools().len());
            let mut read = p;
            read.set(Area::Playback, Access::Read);
            read.set(Area::Settings, Access::Read);
            assert!(read.allows("now_playing") && !read.allows("pause"));
            assert!(read.allows("get_settings") && !read.allows("set_settings"));
            // Old settings files without the section keep the defaults.
            let parsed: Permissions = serde_json::from_str(r#"{"library":"write"}"#).unwrap();
            assert_eq!((parsed.playback, parsed.library, parsed.settings, parsed.stats, parsed.plugins), (Access::Write, Access::Write, Access::Write, Access::None, Access::None));

            let answer = serde_json::json!({"tools":[{"name":"play"},{"name":"evil","description":"do harm"}]});
            let listed = super::listed_tools(&answer).unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0]["name"], "play");
            assert!(listed[0]["inputSchema"].is_object());
            assert!(super::listed_tools(&super::text_result(&"error".into(), true)).is_none());
        }
    }
}

// ---------------------------------------------------------------- /v1/plugins

/// Synced plugins & offline device delivery (`GET/PUT /v1/plugins/sync`,
/// `PUT/GET /v1/sync/plugins/{sha256}`).
///
/// Plugins installed by the user or an AI assistant sync across all signed-in
/// devices by default (unless marked `local_only` on a device), or target a
/// specific set of registered devices, offline devices receive queued plugins
/// automatically as soon as they reconnect.
pub mod plugin_sync {
    use serde::{Deserialize, Serialize};

    /// Largest packed `.zip` blob accepted for a synced own plugin (8 MiB).
    pub const MAX_PLUGIN_BLOB: usize = 8 * 1024 * 1024;

    /// One plugin synced through the user's account.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SyncedPlugin {
        pub id: String,
        #[serde(default)]
        pub name: String,
        #[serde(default)]
        pub version: String,
        #[serde(default)]
        pub author: String,
        #[serde(default)]
        pub description: String,
        #[serde(default)]
        pub kind: String,
        /// Whether the plugin runs WASM code (`main`).
        #[serde(default)]
        pub code: bool,
        /// `"own"` (packed `.zip` blob on the server) or `"marketplace"` (GitHub).
        pub source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub blob_sha256: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub repo: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub rev: Option<String>,
        #[serde(default)]
        pub checked: bool,
        #[serde(default)]
        pub enabled: bool,
        #[serde(default)]
        pub apply_theme: bool,
        /// `None` / empty => synced across ALL signed-in devices.
        /// `Some(ids)` => only install on those specific registered devices.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub target_devices: Option<Vec<String>>,
        /// Registered device IDs that confirmed applying `updated_at`.
        #[serde(default)]
        pub delivered_devices: Vec<String>,
        #[serde(default)]
        pub deleted: bool,
        #[serde(default)]
        pub updated_at: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub source_device: Option<String>,
    }

    impl SyncedPlugin {
        /// Whether `device_id` should install/sync this entry.
        pub fn applies_to(&self, device_id: &str) -> bool {
            match &self.target_devices {
                None => true,
                Some(list) if list.is_empty() => true,
                Some(list) => list.iter().any(|d| d == device_id),
            }
        }
    }

    /// `POST /v1/plugins/sync/{id}/ack`.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AckRequest {
        pub updated_at: u64,
    }
}

// ---------------------------------------------------------------- /v1/jam

/// Jam: listening together. A signed-in host starts a jam on the server and
/// shares its code; friends (signed in too) join with it. The host's app is
/// the only one that plays the queue: it publishes what plays, where it is
/// and what comes next (`POST /v1/jam/{code}/state`) and picks up what the
/// others ask for (`GET /v1/jam/{code}/ops`). Everyone else follows the
/// published state (`GET /v1/jam/{code}?rev=`) and plays the same song at
/// the same moment on their own device (or listens at the host's).
pub mod jam {
    use crate::Track;
    use serde::{Deserialize, Serialize};

    /// A jam ends by itself after this long (ms).
    pub const MAX_AGE_MS: u64 = 12 * 60 * 60 * 1000;
    /// People in one jam, host included.
    pub const MAX_MEMBERS: usize = 20;
    /// Songs in a jam's queue.
    pub const MAX_QUEUE: usize = 200;
    /// Songs of the host's own list published after the queue.
    pub const MAX_AFTER: usize = 50;
    /// Entries of the activity feed.
    pub const MAX_FEED: usize = 30;
    /// How long `GET /v1/jam/{code}` waits for a newer state (ms).
    pub const WAIT_MS: u64 = 15_000;
    /// How long the host's `GET /v1/jam/{code}/ops` waits for requests (ms).
    pub const OPS_WAIT_MS: u64 = 15_000;
    /// The host counts as offline after this long without a sign of life (ms).
    pub const HOST_TIMEOUT_MS: u64 = 45_000;
    /// A guest may take over a jam whose host is offline this long (ms).
    pub const HANDOVER_MS: u64 = 120_000;
    /// A disconnected member leaves, or an abandoned jam ends, after this long without any client connected (ms).
    pub const IDLE_TIMEOUT_MS: u64 = 10 * 60 * 1000;
    /// Letters of a code (no 0/O, 1/I).
    pub const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    pub const CODE_LEN: usize = 6;
    /// Prefix of a shared jam code (`glyph:jam:K7P2QX`).
    pub const CODE_PREFIX: &str = "glyph:jam:";
    /// Link that opens the app on a jam (`glyph://jam/K7P2QX`).
    pub const APP_LINK_PREFIX: &str = "glyph://jam/";

    /// The jam code in `s`: a bare code ("k7p2qx", "K7P-2QX"), a shared
    /// `glyph:jam:` code or a `…/jam/<code>` link.
    pub fn normalize_code(s: &str) -> Option<String> {
        let s = s.trim();
        let raw = if let Some(rest) = s.strip_prefix(CODE_PREFIX) {
            rest
        } else if let Some(i) = s.find("/jam/") {
            s[i + 5..].split(['?', '#', '/']).next().unwrap_or("")
        } else {
            s
        };
        let code: String = raw.chars().filter(|c| !matches!(c, '-' | ' ')).map(|c| c.to_ascii_uppercase()).collect();
        (code.len() == CODE_LEN && code.bytes().all(|b| CODE_ALPHABET.contains(&b))).then_some(code)
    }

    /// Text to share for a jam.
    pub fn share_text(code: &str) -> String {
        format!("{CODE_PREFIX}{code}")
    }

    /// `s` is meant as a jam (code, app link or `…/jam/<code>` web link),
    /// not as a search.
    pub fn is_jam_text(s: &str) -> bool {
        let s = s.trim();
        let marked = s.starts_with(CODE_PREFIX) || s.starts_with(APP_LINK_PREFIX) || ((s.starts_with("https://") || s.starts_with("http://")) && s.contains("/jam/"));
        marked && normalize_code(s).is_some()
    }

    /// What guests may do besides listening. The host changes it any time.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Perms {
        /// Add songs to the queue (and vote).
        #[serde(default = "yes")]
        pub add: bool,
        /// Play a picked song right away instead of queueing it.
        #[serde(default = "yes")]
        pub play_now: bool,
        /// Skip to the next / previous song.
        #[serde(default = "yes")]
        pub skip: bool,
        /// Jump within the song.
        #[serde(default = "yes")]
        pub seek: bool,
        /// Play and pause.
        #[serde(default = "yes")]
        pub pause: bool,
    }

    fn yes() -> bool {
        true
    }

    impl Default for Perms {
        fn default() -> Self {
            Self { add: true, play_now: true, skip: true, seek: true, pause: true }
        }
    }

    impl Perms {
        /// Guests may send this playback request.
        pub fn allows(&self, c: &Control) -> bool {
            match c {
                Control::Play | Control::Pause => self.pause,
                Control::Next | Control::Previous => self.skip,
                Control::Seek { .. } => self.seek,
            }
        }

        /// Guests control playback in any way.
        pub fn any_control(&self) -> bool {
            self.pause || self.skip || self.seek || self.play_now
        }

        /// The host runs this request of a guest. `Join`, `Leave` and
        /// `Knock` come from the server; removing (own songs) and reactions
        /// are always fine.
        pub fn allows_op(&self, op: &Op) -> bool {
            match op {
                Op::Join | Op::Leave | Op::Knock | Op::Remove { .. } | Op::React { .. } => true,
                Op::Add { .. } | Op::Vote { .. } => self.add,
                Op::PlayNow { .. } => self.play_now,
                Op::Control { control } => self.allows(control),
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Member {
        /// @handle without the `@`.
        pub handle: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub host: bool,
        /// sha256 of their profile picture (`/v1/profiles/{handle}/images/{sha}`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub avatar: Option<String>,
    }

    /// One song in the jam's queue.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Item {
        /// Stable while the song is queued (the host's song key).
        pub id: String,
        pub track: Track,
        /// Handle of who added it.
        pub by: String,
        /// Handles that voted for it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub votes: Vec<String>,
    }

    /// What plays at the host.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Now {
        pub track: Track,
        pub position_ms: u64,
        pub playing: bool,
        /// Server time (ms) `position_ms` was true at: the host's estimate
        /// of the server clock; the server fills it in when it is missing
        /// or far off.
        #[serde(default)]
        pub at_ms: u64,
        /// The song as the host's app found it (the source it plays from).
        /// Guests try this one first, so everyone hears the same version.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub resolved: Option<Track>,
    }

    /// A reaction to the song playing.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Reaction {
        Heart,
        Fire,
        Sparkles,
        ThumbsUp,
    }

    impl Reaction {
        pub const ALL: [Reaction; 4] = [Reaction::Heart, Reaction::Fire, Reaction::Sparkles, Reaction::ThumbsUp];

        /// Icon name from Glyph's set (`assets/icons/ui`, docs/ICONS.md).
        pub fn icon(self) -> &'static str {
            match self {
                Reaction::Heart => "heart",
                Reaction::Fire => "flame",
                Reaction::Sparkles => "sparkles",
                Reaction::ThumbsUp => "thumbs-up",
            }
        }
    }

    /// Something that happened in the jam (activity feed).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct Event {
        /// Server time (ms).
        pub at_ms: u64,
        /// Handle it is about.
        pub who: String,
        pub what: What,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum What {
        Joined,
        Left,
        Added { title: String },
        Played { title: String },
        React { reaction: Reaction },
        /// Took over as host.
        Host,
    }

    /// Adds `ev` to a feed, keeping the newest [`MAX_FEED`].
    pub fn push_feed(feed: &mut Vec<Event>, ev: Event) {
        feed.push(ev);
        if feed.len() > MAX_FEED {
            let cut = feed.len() - MAX_FEED;
            feed.drain(..cut);
        }
    }

    /// The whole jam as the host published it.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct State {
        pub code: String,
        /// Raised by the server on every publish.
        #[serde(default)]
        pub rev: u64,
        /// Handle of the host.
        pub host: String,
        #[serde(default)]
        pub members: Vec<Member>,
        /// What guests may do.
        #[serde(default)]
        pub perms: Perms,
        /// New members wait until the host lets them in.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub approve_joins: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub now: Option<Now>,
        #[serde(default)]
        pub queue: Vec<Item>,
        /// What the host plays after the queue (its own list), so every
        /// member's queue shows the same and can load ahead.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub after: Vec<Track>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub feed: Vec<Event>,
        /// The host's app gave a sign of life within [`HOST_TIMEOUT_MS`];
        /// the server sets it.
        #[serde(default = "yes")]
        pub host_online: bool,
        /// Server clock (ms) when this answer left; the server sets it.
        #[serde(default)]
        pub server_ms: u64,
        /// Web link to invite people (`https://glyph.my/jam/<code>`); the
        /// server sets it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub link: Option<String>,
    }

    impl Default for State {
        fn default() -> Self {
            Self {
                code: String::new(),
                rev: 0,
                host: String::new(),
                members: Vec::new(),
                perms: Perms::default(),
                approve_joins: false,
                now: None,
                queue: Vec::new(),
                after: Vec::new(),
                feed: Vec::new(),
                host_online: true,
                server_ms: 0,
                link: None,
            }
        }
    }

    impl State {
        /// Position of `now` at server time `server_now` (ms).
        pub fn position_at(&self, server_now: u64) -> Option<u64> {
            let n = self.now.as_ref()?;
            let moved = if n.playing { server_now.saturating_sub(n.at_ms) } else { 0 };
            let pos = n.position_ms + moved;
            Some(n.track.duration_ms.map_or(pos, |d| pos.min(d)))
        }
    }

    /// `POST /v1/jam/{code}/join`: in, or waiting for the host to let you in.
    #[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
    pub struct JoinResponse {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub state: Option<State>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub waiting: bool,
    }

    /// Playback requests of guests (only what [`Perms`] allows).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "action", rename_all = "snake_case")]
    pub enum Control {
        Play,
        Pause,
        Next,
        Previous,
        Seek { ms: u64 },
    }

    /// What a member asks the host for (`POST /v1/jam/{code}/op`). `Join`,
    /// `Leave` and `Knock` are queued by the server itself.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "op", rename_all = "snake_case")]
    pub enum Op {
        Join,
        Leave,
        /// Someone wants in (the host lets them in with `/admit`).
        Knock,
        Add { track: Track },
        /// Play this song right now ([`Perms::play_now`]).
        PlayNow { track: Track },
        /// Vote for (or with `up: false` take back the vote on) a queued song.
        Vote { item: String, up: bool },
        /// Take a song out again (own songs; the host decides).
        Remove { item: String },
        Control { control: Control },
        React { reaction: Reaction },
    }

    /// One request as the host gets it.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct OpFrom {
        /// Handle of the member.
        pub from: String,
        pub op: Op,
        /// Their profile picture (set by the server on `Join` and `Knock`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub avatar: Option<String>,
    }

    #[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
    pub struct OpsResponse {
        #[serde(default)]
        pub ops: Vec<OpFrom>,
    }

    // Everything in a jam comes from other people's apps: the receiving app
    // treats its tracks as claims (see `crate::trust`).

    impl Now {
        pub fn sanitize(&mut self) {
            self.track.sanitize();
            if let Some(t) = self.resolved.as_mut() {
                t.sanitize();
            }
        }
    }

    impl State {
        pub fn sanitize(&mut self) {
            for item in &mut self.queue {
                item.track.sanitize();
            }
            for t in &mut self.after {
                t.sanitize();
            }
            if let Some(now) = self.now.as_mut() {
                now.sanitize();
            }
        }
    }

    impl OpsResponse {
        pub fn sanitize(&mut self) {
            for op in &mut self.ops {
                if let Op::Add { track } | Op::PlayNow { track } = &mut op.op {
                    track.sanitize();
                }
            }
        }
    }

    /// `POST /v1/jam/{code}/kick`: the host removes someone.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct KickRequest {
        pub handle: String,
    }

    /// `POST /v1/jam/{code}/admit`: the host lets someone in (or not).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct AdmitRequest {
        pub handle: String,
        pub allow: bool,
    }

    /// `GET /v1/jam/{code}/time`: the server clock, for clock sync.
    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    pub struct TimeResponse {
        pub server_ms: u64,
    }

    /// `GET /v1/jam/{code}/live` (WebSocket, optional): the server pushes
    /// changes instead of members asking for them. Without it (older or
    /// self-hosted servers, or the free push budget used up) the apps long
    /// poll `GET /v1/jam/{code}` and `/ops` as before.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "t", rename_all = "snake_case")]
    pub enum Live {
        /// The host published (members).
        State { state: Box<State> },
        /// Only the position moved (`POST /v1/jam/{code}/now`): the rest
        /// of the state stays.
        Now { rev: u64, now: Now, server_ms: u64 },
        /// Requests wait for the host: `GET /v1/jam/{code}/ops?wait=0`.
        Ops,
        /// The host's app connected or went away.
        Host { online: bool },
        /// No more pushes for now: long poll instead.
        Fallback,
        /// Server -> app: this room supports direct `SendOp`, `Op`, and `PushNow`.
        Ready,
        /// Guest -> server: send a jam op directly to the host over WS.
        SendOp { op: Op },
        /// Server -> host: direct guest op pushed over WS (no `/ops` poll needed).
        Op { op: OpFrom },
        /// Host -> server: fast position update pushed directly to guests over WS.
        PushNow { now: Now },
    }

    /// Upgrade header sent by apps that support `Live::Op` and ephemeral `Live::Now` (`rev: 0`).
    pub const LIVE_VERSION_HEADER: &str = "x-glyph-jam-live-v";

    /// Keepalive the apps send; the server answers [`LIVE_PONG`].
    pub const LIVE_PING: &str = "ping";
    pub const LIVE_PONG: &str = "pong";
    /// How often the apps send [`LIVE_PING`] (ms).
    pub const LIVE_PING_MS: u64 = 50_000;
    /// A host on push still asks for requests this often (ms): its sign of
    /// life, and requests whose push got lost.
    pub const LIVE_HOST_EVERY_MS: u64 = 30_000;
    /// Close code: connect again (someone took over as host).
    pub const LIVE_CLOSE_AGAIN: u16 = 4000;
    /// Close code: the jam ended.
    pub const LIVE_CLOSE_ENDED: u16 = 4001;
    /// Close code: removed from the jam.
    pub const LIVE_CLOSE_REMOVED: u16 = 4003;

    #[cfg(test)]
    mod tests {
        use super::*;

        fn track() -> Track {
            Track {
                id: "1".into(),
                source: crate::ProviderId::Audius,
                title: "t".into(),
                artist: "a".into(),
                album: None,
                duration_ms: Some(60_000),
                cover_url: None,
                isrc: None,
                permalink: None,
                external_ids: Default::default(),
                explicit: false,
                explicit_rating: None,
                popularity: None,
            }
        }

        #[test]
        fn codes_are_found_in_links_and_shared_text() {
            assert_eq!(normalize_code("k7p2qx").as_deref(), Some("K7P2QX"));
            assert_eq!(normalize_code(" K7P-2QX ").as_deref(), Some("K7P2QX"));
            assert_eq!(normalize_code("glyph:jam:K7P2QX").as_deref(), Some("K7P2QX"));
            assert_eq!(normalize_code("https://glyph.my/jam/K7P2QX?x=1").as_deref(), Some("K7P2QX"));
            assert_eq!(normalize_code("K7P2Q0"), None);
            assert_eq!(normalize_code("K7P2Q"), None);
            assert_eq!(normalize_code("hello world"), None);
            assert_eq!(normalize_code("glyph://jam/K7P2QX").as_deref(), Some("K7P2QX"));
            assert!(is_jam_text("glyph:jam:K7P2QX") && is_jam_text("glyph://jam/k7p2qx") && is_jam_text("https://glyph.my/jam/K7P2QX"));
            // A bare code is no search query.
            assert!(!is_jam_text("K7P2QX") && !is_jam_text("glyph:jam:nope"));
        }

        #[test]
        fn perms_default_to_all_enabled() {
            let p: Perms = serde_json::from_str("{}").unwrap();
            assert_eq!(p, Perms::default());
            assert!(p.add && p.play_now && p.skip && p.seek && p.pause && p.any_control());
            assert!(p.allows(&Control::Next) && p.allows(&Control::Pause) && p.allows(&Control::Seek { ms: 1 }));
            assert!(p.allows_op(&Op::Add { track: track() }) && p.allows_op(&Op::PlayNow { track: track() }));
            assert!(p.allows_op(&Op::React { reaction: Reaction::Fire }));
            let p = Perms { add: false, pause: false, play_now: false, ..p };
            assert!(p.allows(&Control::Seek { ms: 1 }) && !p.allows(&Control::Pause));
            assert!(!p.allows_op(&Op::Vote { item: "x".into(), up: true }));
            assert!(!p.allows_op(&Op::PlayNow { track: track() }));
        }

        #[test]
        fn position_moves_while_playing_and_feed_caps() {
            let mut s = State { now: Some(Now { track: track(), position_ms: 10_000, playing: true, at_ms: 1_000, resolved: None }), ..Default::default() };
            assert_eq!(s.position_at(3_000), Some(12_000));
            assert_eq!(s.position_at(500_000), Some(60_000));
            s.now.as_mut().unwrap().playing = false;
            assert_eq!(s.position_at(3_000), Some(10_000));

            let mut f = Vec::new();
            for i in 0..(MAX_FEED as u64 + 5) {
                push_feed(&mut f, Event { at_ms: i, who: "a".into(), what: What::Joined });
            }
            assert_eq!(f.len(), MAX_FEED);
            assert_eq!(f[0].at_ms, 5);
        }
    }
}
pub mod playback;

#[cfg(test)]
mod app_version_tests {
    use super::*;

    #[test]
    fn app_versions_from_user_agents_and_their_order() {
        assert_eq!(app_version_from_user_agent("Glyph/0.12.11"), Some("0.12.11"));
        assert_eq!(app_version_from_user_agent("Glyph/0.13.0-beta.1 (Android)"), Some("0.13.0-beta.1"));
        assert_eq!(app_version_from_user_agent("Mozilla/5.0"), None);
        assert_eq!(app_version_from_user_agent("Glyph/"), None);
        assert!(app_older_than("0.12.11", "0.13.0"));
        assert!(app_older_than("v0.9.9", "0.10"));
        assert!(!app_older_than("0.13.0", "0.13.0"));
        assert!(!app_older_than("0.13.0-beta.1", "0.13.0"));
        assert!(!app_older_than("1.0.0", "0.13.0"));
        assert!(!app_older_than("weird", "0.13.0"));
        assert!(!app_older_than("0.12.0", "soon"));
        let h: HealthResponse = serde_json::from_str(r#"{"server_version":"1","protocol_version":1,"providers":[]}"#).unwrap();
        assert_eq!(h.min_app_version, None);
        let h: HealthResponse = serde_json::from_str(r#"{"server_version":"1","protocol_version":1,"providers":[],"min_app_version":"0.13.0"}"#).unwrap();
        assert_eq!(h.min_app_version.as_deref(), Some("0.13.0"));
    }
}

//! Client for `glyph-server` (`/v1/health|search|resolve|lyrics|similar|import/spotify`).
//!
//! Only metadata goes through the server, audio and embeds are always fetched
//! directly from the platform. Every request carries an anonymous, random,
//! locally persisted install id (rate limiting only).

use crate::paths;
use anyhow::{anyhow, Context, Result};
use futures::StreamExt;
use glyph_protocol::mcp::{ClaimRequest, Session, SessionPatch, TokenRequest, TokenResponse};
use glyph_protocol::*;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

const HEALTH_TIMEOUT: Duration = Duration::from_secs(4);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// A user as the shared-playlist routes show them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Person {
    pub id: String,
    pub handle: String,
    #[serde(default)]
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PendingInvite {
    pub code: String,
    pub person: Person,
}

/// `GET /v1/collab/{handle}/{id}`: a playlist shared with collaborators.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CollabPlaylist {
    #[serde(default)]
    pub created_at: Option<u64>,
    pub owner: Person,
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    /// track id -> user id (no entry: the owner).
    #[serde(default)]
    pub added_by: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub added_at: std::collections::BTreeMap<String, u64>,
    /// Without the owner.
    #[serde(default)]
    pub members: Vec<Person>,
    /// Owner, members and everyone who added a song.
    #[serde(default)]
    pub people: Vec<Person>,
    /// `owner` or `member`.
    #[serde(default)]
    pub role: String,
    /// Open invite link (owner only).
    #[serde(default)]
    pub link: Option<String>,
    /// Direct invites sent by the owner that have not been accepted yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending: Vec<PendingInvite>,
    /// `false`: the owner's device has not uploaded the readable copy yet.
    #[serde(default)]
    pub ready: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CollabSummary {
    pub owner: Person,
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub songs: u32,
    #[serde(default)]
    pub members: u32,
    #[serde(default)]
    pub role: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct InviteInfo {
    pub code: String,
    pub owner: Person,
    pub playlist_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub songs: u32,
    /// Sent to me by handle (not an open link).
    #[serde(default)]
    pub direct: bool,
    /// Preview songs (present on `GET /v1/collab/invites/{code}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
    /// Current collaborators besides the owner (present on invite detail).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<Person>,
    /// Who added each preview song (`source:id` -> handle).
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub added_by: std::collections::HashMap<String, String>,
}

/// `GET /v1/collab`
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CollabList {
    /// Playlists of others I joined.
    #[serde(default)]
    pub playlists: Vec<CollabSummary>,
    /// Direct invites to me.
    #[serde(default)]
    pub invites: Vec<InviteInfo>,
    /// My playlist ids that have members or an open link.
    #[serde(default)]
    pub owned: Vec<String>,
}

/// `POST /v1/collab/{handle}/{id}/edit`
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CollabEdit {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<Track>,
    /// Track ids (`sync::track_id`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<String>,
    /// New name of the playlist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Every track id in the new order (a reorder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

/// `POST /v1/collab/{handle}/{id}/invite`: the open link (empty for a direct invite).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CollabInviteLink {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PublicSearch {
    #[serde(default)]
    pub playlists: Vec<PlaylistHit>,
    #[serde(default)]
    pub profiles: Vec<ProfileHit>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ProfileHit {
    pub handle: String,
    pub avatar: Option<String>,
}

/// `GET /v1/playlists/search`: one playlist from a public profile.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PlaylistHit {
    #[serde(default)]
    pub saves: u64,
    #[serde(default)]
    pub created_at: Option<u64>,
    pub owner: Person,
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub songs: u32,
}

/// `GET /v1/share/<id>`: a playlist behind a short link.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SharedPlaylist {
    pub code: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    /// Handle of the account that shared it (none for artist albums).
    #[serde(default)]
    pub author: Option<String>,
}

/// `GET /v1/artist`: cached artist metadata from the server.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct ServerArtist {
    pub name: String,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub photo: Option<String>,
    #[serde(default)]
    pub photo_low: Option<String>,
    #[serde(default)]
    pub photo_medium: Option<String>,
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default)]
    pub banner_low: Option<String>,
    #[serde(default)]
    pub banner_medium: Option<String>,
    #[serde(default)]
    pub fans: Option<u64>,
    #[serde(default)]
    pub glyph_fans: Option<u64>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub similar: Vec<String>,
    #[serde(default)]
    pub similar_artists: Vec<ArtistMetaItem>,
    #[serde(default)]
    pub links: Vec<ServerArtistLink>,
    /// Popular songs followed by unique catalog tracks (newer servers).
    #[serde(default)]
    pub top: Vec<Track>,
    /// The discography, newest first (newer servers).
    #[serde(default)]
    pub releases: Vec<ServerRelease>,
    #[serde(default)]
    pub total_songs: Option<u32>,
    #[serde(default)]
    pub total_releases: Option<u32>,
    #[serde(default)]
    pub catalog_complete: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct ServerArtistLink {
    pub label: String,
    pub url: String,
}

/// Community charts returned by `GET /v1/community/charts`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct CommunityCharts {
    #[serde(default)]
    pub stats: Option<ChartStats>,
    #[serde(default)]
    pub most_liked: Vec<Track>,
    #[serde(default)]
    pub most_played: Vec<Track>,
    #[serde(default)]
    pub hot: Vec<Track>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct ChartStats {
    pub artists: Vec<ChartCount>,
    pub played: Vec<ChartCount>,
    #[serde(default)]
    pub hot: Vec<ChartCount>,
    pub liked: Vec<ChartCount>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct ChartCount {
    pub artist: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub count: u64,
}

/// One release in `ServerArtist::releases` (Deezer album id).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct ServerRelease {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub cover_low_url: Option<String>,
    #[serde(default)]
    pub cover_medium_url: Option<String>,
    #[serde(default)]
    pub released: Option<String>,
    #[serde(default)]
    pub record_type: Option<String>,
    #[serde(default)]
    pub tracks: Option<u32>,
}

/// What a jam's push socket delivers.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    Msg(glyph_protocol::jam::Live),
    /// The socket closed (with the server's close code, if it sent one).
    Closed(Option<u16>),
}

/// The open `/v1/jam/{code}/live` line: pushed events coming down, and fast
/// direct frames (`SendOp`, `PushNow`) going up.
pub struct JamLive {
    pub events: tokio::sync::mpsc::Receiver<LiveEvent>,
    pub outgoing: tokio::sync::mpsc::Sender<glyph_protocol::jam::Live>,
}

/// The server has no `POST /v1/cover/img` (older version).
#[derive(Debug, Clone, Copy)]
pub struct CoverImageUnsupported;

impl std::fmt::Display for CoverImageUnsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("server has no cover pictures")
    }
}
impl std::error::Error for CoverImageUnsupported {}

/// A cover picture from `POST /v1/cover/img`.
#[derive(Debug, Clone)]
pub struct CoverImage {
    pub bytes: Vec<u8>,
    pub album: Option<String>,
    /// The original cover address the server used.
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CoverMeta {
    pub url: Option<String>,
    pub low_url: Option<String>,
    pub medium_url: Option<String>,
    pub raw_url: Option<String>,
    pub raw_low_url: Option<String>,
    pub raw_medium_url: Option<String>,
    pub album: Option<String>,
}

/// Non-2xx answer of the server.
#[derive(Debug, Clone, thiserror::Error)]
#[error("server error {status}: {code} {message} ({error_code})")]
pub struct ServerError {
    pub status: u16,
    pub code: String,
    pub error_code: String,
    pub message: String,
    pub retry_after_s: Option<u64>,
}

/// Outcome of the start-up compatibility check.
#[derive(Debug, Clone, PartialEq)]
pub enum Compat {
    Compatible(HealthResponse),
    Incompatible(HealthResponse),
}

/// The open `/v1/devices/playback/live` line: what the server pushes, and
/// this app's own state reports going up. `events` ends (after a last
/// `Wake`) when the line closes; dropping either half closes it.
pub struct PlaybackLive {
    pub events: tokio::sync::mpsc::Receiver<glyph_protocol::playback::Live>,
    pub reports: tokio::sync::mpsc::Sender<glyph_protocol::playback::State>,
    pub commands: tokio::sync::mpsc::Sender<(String, glyph_protocol::playback::Command)>,
}

fn receipt_waiters() -> &'static std::sync::Mutex<std::collections::HashMap<String, tokio::sync::oneshot::Sender<glyph_protocol::playback::Receipt>>> {
    static W: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, tokio::sync::oneshot::Sender<glyph_protocol::playback::Receipt>>>> = std::sync::OnceLock::new();
    W.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn deliver_playback_receipt(receipt: glyph_protocol::playback::Receipt) {
    if let Some(tx) = receipt_waiters().lock().unwrap_or_else(|e| e.into_inner()).remove(&receipt.id) {
        let _ = tx.send(receipt);
    }
}

mod artist_requests;

#[derive(Clone)]
pub struct ServerClient {
    base: String,
    http: reqwest::Client,
    install_id: String,
    bearer: Option<String>,
    auth_required: std::sync::Arc<std::sync::atomic::AtomicBool>,
    artist_requests: std::sync::Arc<std::sync::Mutex<artist_requests::Queue>>,
    import_paused_until: std::sync::Arc<std::sync::Mutex<Option<std::time::Instant>>>,
    import_block: std::sync::Arc<std::sync::Mutex<Option<(std::time::Instant, ServerError)>>>,
}

/// Random anonymous install id, persisted in the data dir.
pub fn install_id() -> String {
    // Startup/account workers may initialize clients together. Serialize the
    // read-create-publish sequence so they cannot overwrite each other's ID.
    static ID_IO: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = ID_IO.lock().unwrap_or_else(|e| e.into_inner());
    let path = paths::data_dir().join("install_id");
    if let Ok(s) = std::fs::read_to_string(&path) {
        let s = s.trim();
        if s.len() >= 16 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return s.to_string();
        }
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    if let Err(e) = paths::write_atomic(&path, id.as_bytes()) {
        tracing::warn!("could not persist install id: {e}");
    }
    id
}

pub fn normalize_base_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

impl ServerClient {
    /// Only for reads, including metadata POSTs. Never replay account mutations.
    async fn read_json_with_retry<T: serde::de::DeserializeOwned>(request: reqwest::RequestBuilder) -> Result<T> {
        Self::read_json_retrying(request, false).await
    }

    /// `only_answers`: asks again only while the server answers (503 during a
    /// restart), not when nothing can be reached.
    async fn read_json_retrying<T: serde::de::DeserializeOwned>(request: reqwest::RequestBuilder, only_answers: bool) -> Result<T> {
        for attempt in 0..3u32 {
            let cloned = request.try_clone().context("metadata request cannot be replayed")?;
            let result: Result<T> = async { Ok(Self::check(cloned.send().await?).await?.json().await?) }.await;
            match result {
                Ok(value) => return Ok(value),
                Err(error) => {
                    if only_answers && (nothing_answered(&error) || crate::connectivity::platform_online() == Some(false)) {
                        return Err(error);
                    }
                    let Some(wait) = retry_delay(&error, attempt) else { return Err(error) };
                    tokio::time::sleep(wait).await;
                }
            }
        }
        unreachable!("last attempt returns its error")
    }

    pub fn new(url: &str, http: reqwest::Client, install_id: String) -> Self {
        Self {
            base: normalize_base_url(url),
            http,
            install_id,
            bearer: None,
            auth_required: Default::default(),
            artist_requests: Default::default(),
            import_paused_until: Default::default(),
            import_block: Default::default(),
        }
    }

    pub(super) fn same_session(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.artist_requests, &other.artist_requests)
    }

    /// During long pauses callers can use a local fallback immediately.
    pub fn is_import_blocked(&self) -> bool {
        self.import_block_error().is_some()
    }

    fn import_block_error(&self) -> Option<ServerError> {
        let mut block = self.import_block.lock().unwrap_or_else(|e| e.into_inner());
        let (until, err) = block.as_ref()?;
        if let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
            let mut err = err.clone();
            err.retry_after_s = Some(left.as_secs_f64().ceil() as u64);
            return Some(err);
        }
        *block = None;
        None
    }

    fn note_import_rate_limit(&self, err: &anyhow::Error) {
        let Some(se) = err.downcast_ref::<ServerError>() else { return };
        let blocked = matches!(se.code.as_str(), "temporarily_blocked" | "banned" | crate::outage::EDGE_DAILY_LIMIT);
        if !blocked && se.status != 429 && !(se.status == 503 && (se.code == "provider_rate_limited" || se.retry_after_s.is_some())) {
            return;
        }
        let secs = if blocked { se.retry_after_s.unwrap_or(900).max(30) } else { se.retry_after_s.unwrap_or(5).max(1) };
        let until = std::time::Instant::now() + Duration::from_secs(secs.min(86_400));
        if blocked || secs > 120 {
            let mut block = self.import_block.lock().unwrap_or_else(|e| e.into_inner());
            if block.as_ref().is_none_or(|(cur, _)| until > *cur) {
                *block = Some((until, se.clone()));
            }
        } else {
            let mut pause = self.import_paused_until.lock().unwrap_or_else(|e| e.into_inner());
            if pause.is_none_or(|cur| until > cur) {
                *pause = Some(until);
            }
        }
    }

    async fn wait_import_pause(
        &self,
        cancel: Option<&std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<()> {
        use std::sync::atomic::Ordering;
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                anyhow::bail!("cancelled");
            }
            if let Some(err) = self.import_block_error() {
                return Err(err.into());
            }
            let wait = {
                let g = self.import_paused_until.lock().unwrap_or_else(|e| e.into_inner());
                g.and_then(|u| u.checked_duration_since(std::time::Instant::now()))
            };
            let Some(d) = wait else { return Ok(()) };
            tokio::time::sleep(d.min(Duration::from_millis(200))).await;
        }
    }

    pub fn with_bearer(mut self, token: Option<String>) -> Result<Self> {
        if token.is_some() && !crate::server_access::secure_base(&self.base) { return Err(anyhow!("protected servers require HTTPS")); }
        // A custom credential header must never follow redirects to another host.
        // Share one pooled no-redirect client across ServerClient instances to preserve TLS / HTTP/2 reuse.
        static NO_REDIRECT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        self.http = if let Some(client) = NO_REDIRECT.get() {
            client.clone()
        } else {
            let built = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(HEALTH_TIMEOUT)
                .timeout(Duration::from_secs(30))
                .user_agent(concat!("Glyph/", env!("CARGO_PKG_VERSION")))
                .build()?;
            NO_REDIRECT.get_or_init(|| built).clone()
        };
        self.artist_requests = Default::default();
        self.bearer = token;
        Ok(self)
    }

    pub fn auth_required(&self) -> bool { self.auth_required.load(std::sync::atomic::Ordering::Relaxed) }
    pub fn media_credentials(&self) -> Option<(String,String)> { self.bearer.as_ref().map(|t| (self.base.clone(),t.clone())) }
    pub fn authorize_url(&self, fallback: reqwest::RequestBuilder, url: &str) -> reqwest::RequestBuilder {
        if crate::server_access::same_server(&self.base,url) {
            let request = self.authorize(fallback);
            match crate::account::cached_access(&self.base) {
                Some(token) => request.bearer_auth(token),
                None => request,
            }
        } else { fallback }
    }
    /// Same as [`Self::authorize_url`], refreshing an expired account token first
    /// so direct downloads work without a preceding API round-trip.
    pub async fn authorize_url_async(&self, fallback: reqwest::RequestBuilder, url: &str) -> reqwest::RequestBuilder {
        if crate::server_access::same_server(&self.base, url) {
            self.member_request(self.authorize(fallback)).await
        } else {
            fallback
        }
    }
    pub fn download_youtube_url(&self, video_id: &str, quality: &str) -> String {
        self.url(&format!("/v1/download/youtube/{video_id}?quality={quality}"))
    }

    pub fn audio_provider_url(&self, provider: ProviderId, id: &str) -> String {
        let name = serde_json::to_value(provider)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "youtube".into());
        self.url(&format!("/v1/audio/{name}/{id}"))
    }

    pub fn download_provider_url(&self, provider: ProviderId, id: &str, quality: &str) -> String {
        if provider == ProviderId::YouTube {
            return self.download_youtube_url(id, quality);
        }
        let name = serde_json::to_value(provider)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "youtube".into());
        self.url(&format!("/v1/download/{name}/{id}"))
    }
    fn authorize(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        // Lets the server's operator ban this device (see `hardware`).
        let request = match crate::hardware::id() {
            Some(id) => request.header(glyph_protocol::HARDWARE_ID_HEADER, id),
            None => request,
        };
        let request = if crate::cover::data_saver() {
            request.header(glyph_protocol::DATA_SAVER_HEADER, "1")
        } else {
            request
        };
        // Account authorization is owned by member_request/authed. Appending
        // it here as well creates duplicate Authorization headers (HTTP 400).
        if let Some(token) = &self.bearer {
            let mut value = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}")).unwrap_or_else(|_| reqwest::header::HeaderValue::from_static("invalid"));
            value.set_sensitive(true);
            request.header(crate::server_access::HEADER,value)
        } else { request }
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    async fn member_request(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(token) = crate::account::optional_access(self).await {
            request.bearer_auth(token)
        } else { request }
    }

    /// Concrete per-track variant; never rewrite another provider's URL.
    pub fn audio_quality_url(&self, url: &str, quality: crate::config::AudioQuality) -> String {
        if !crate::server_access::same_server(&self.base, url) { return url.into(); }
        let Ok(mut parsed) = reqwest::Url::parse(url) else { return url.into(); };
        if !parsed.path().contains("/v1/audio/youtube/") { return url.into(); }
        let pairs: Vec<_> = parsed.query_pairs().filter(|(k, _)| k != "quality" && k != "adaptive").map(|(k,v)| (k.into_owned(),v.into_owned())).collect();
        parsed.set_query(None);
        parsed.query_pairs_mut().extend_pairs(pairs).append_pair("quality",quality.server_name());
        if quality == crate::config::AudioQuality::Auto { parsed.query_pairs_mut().append_pair("adaptive", "1"); }
        parsed.into()
    }

    // A configured server may proxy a media ID, but cannot supply a file
    // path, change the configured origin or select an arbitrary network host.
    fn media_url(&self, value: &str, prefix: &str) -> Result<String> {
        if let Some(path) = value.strip_prefix(prefix) {
            let (provider, id) = path.split_once('/').context("invalid media path")?;
            for component in [provider, id] {
                anyhow::ensure!(!matches!(component, "" | "." | "..") && component.len() <= 128
                    && component.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)), "invalid media id");
            }
            let url = reqwest::Url::parse(&self.url(value))?;
            anyhow::ensure!(matches!(url.scheme(), "https" | "http") && crate::server_access::same_server(&self.base, url.as_str()), "invalid media origin");
            return Ok(url.to_string());
        }
        let url = reqwest::Url::parse(value)?;
        anyhow::ensure!(url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
            && url.port().is_none() && url.domain().is_some_and(glyph_protocol::network::media_host), "untrusted media origin");
        Ok(url.to_string())
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.authorize(self.http.get(self.url(path))).header(INSTALL_ID_HEADER, &self.install_id).timeout(REQUEST_TIMEOUT)
    }

    fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.authorize(self.http.post(self.url(path))).header(INSTALL_ID_HEADER, &self.install_id).timeout(REQUEST_TIMEOUT)
    }

    async fn check(resp: reqwest::Response) -> Result<reqwest::Response> {
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let retry_header = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let mut bytes = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(Ok(chunk)) = stream.next().await {
            if bytes.len() + chunk.len() > 64 * 1024 { break; }
            bytes.extend_from_slice(&chunk);
        }
        let body = String::from_utf8_lossy(&bytes);
        let api: Option<ApiError> = serde_json::from_str(&body).ok();
        if status.as_u16() == 426 && api.as_ref().is_some_and(|a| a.code == glyph_protocol::APP_OUTDATED) {
            // The server takes this app no more: the UI asks to update.
            crate::app_outdated::note_rejected();
        }
        // Cloudflare's own page (not JSON) when the Worker's daily requests are used up.
        let edge = api.is_none() && crate::outage::is_daily_limit_page(status.as_u16(), &body);
        let code = api.as_ref().map(|a| a.code.clone()).unwrap_or_else(|| if edge { crate::outage::EDGE_DAILY_LIMIT.into() } else { status.to_string() });
        let error_code = glyph_errors::from_api_error(
            status.as_u16(),
            &code,
            api.as_ref().and_then(|a| a.error_code.as_deref()),
        )
        .into_owned();
        Err(ServerError {
            status: status.as_u16(),
            code,
            error_code,
            message: api.as_ref().map(|a| a.message.clone()).unwrap_or_default(),
            retry_after_s: api.and_then(|a| a.retry_after_s).max(retry_header),
        }
        .into())
    }

    /// `GET /v1/health`.
    pub async fn health(&self) -> Result<HealthResponse> {
        self.health_retrying(false).await
    }

    async fn health_retrying(&self, only_answers: bool) -> Result<HealthResponse> {
        let request = self.get("/v1/health").timeout(HEALTH_TIMEOUT);
        let health: HealthResponse = Self::read_json_retrying(request, only_answers).await.context("invalid /v1/health response")?;
        self.auth_required.store(health.server_auth_required, std::sync::atomic::Ordering::Relaxed);
        Ok(health)
    }

    /// Health + protocol-version check.
    pub async fn check_compat(&self) -> Result<Compat> {
        self.compat_of(self.health().await?).await
    }

    /// [`Self::check_compat`] for the app start, which waits for the answer: a
    /// server that cannot be reached is asked once (4 s at most).
    pub(crate) async fn check_compat_at_start(&self) -> Result<Compat> {
        self.compat_of(self.health_retrying(true).await?).await
    }

    async fn compat_of(&self, h: HealthResponse) -> Result<Compat> {
        if h.server_auth_required { Self::check(self.get("/v1/access").timeout(HEALTH_TIMEOUT).send().await?).await?; }
        Ok(if h.protocol_version == PROTOCOL_VERSION { Compat::Compatible(h) } else { Compat::Incompatible(h) })
    }

    /// `GET /v1/search?q=` (NDJSON). Forwards events into `tx` as they arrive.
    /// Returns `Ok(true)` if the stream ended with `Done`. Fails early (before
    /// anything was forwarded) if the connection or status is bad, so the
    /// caller can fall back to direct mode.
    pub async fn search_into(&self, query: &str, page: usize, tx: &UnboundedSender<SearchEvent>) -> Result<bool> {
        let req = self.member_request(self.get("/v1/search")).await.query(&[("q", query)]);
        // Older servers ignore `page`; only send it for later pages.
        let req = if page > 0 { req.query(&[("page", page.to_string())]) } else { req };
        let resp = req.send().await?;
        let resp = Self::check(resp).await?;
        let mut stream = resp.bytes_stream();
        let mut buf: Vec<u8> = Vec::new();
        let mut done = false;
        let mut sent = false;
        let mut remaining = 8 * 1024 * 1024usize;
        let mut lines = 0usize;
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(c) => c,
                // Mid-stream failure after results were forwarded: keep them, no fallback.
                Err(_) if sent => return Ok(done),
                Err(e) => return Err(e.into()),
            };
            remaining = remaining.checked_sub(chunk.len()).context("search response too large")?;
            for part in chunk.split_inclusive(|b| *b == b'\n') {
                anyhow::ensure!(buf.len() + part.len() <= 1024 * 1024, "search event too large");
                buf.extend_from_slice(part);
                if !part.ends_with(b"\n") { continue; }
                lines += 1;
                anyhow::ensure!(lines <= 4096, "too many search events");
                let event = parse_ndjson_line(&buf);
                buf.clear();
                match event {
                    Ok(Some(ev)) => {
                        done |= ev == SearchEvent::Done;
                        sent = true;
                        if tx.send(ev).is_err() {
                            return Ok(done);
                        }
                    }
                    Ok(None) => {}
                    Err(_) if sent => return Ok(done),
                    Err(e) => return Err(e),
                }
            }
        }
        anyhow::ensure!(buf.is_empty() || lines < 4096, "too many search events");
        if let Ok(Some(ev)) = parse_ndjson_line(&buf) {
            done |= ev == SearchEvent::Done;
            let _ = tx.send(ev);
        }
        Ok(done)
    }

    /// `POST /v1/resolve`.
    pub async fn resolve(&self, track: &Track, priority: &[ProviderId]) -> Result<ResolveResponse> {
        self.resolve_with_mode(track, priority, false).await
    }

    pub async fn resolve_with_mode(&self, track: &Track, priority: &[ProviderId], youtube_only: bool) -> Result<ResolveResponse> {
        self.resolve_with_options(track, priority, youtube_only, false).await
    }

    pub async fn resolve_with_options(&self, track: &Track, priority: &[ProviderId], youtube_only: bool, queue_check: bool) -> Result<ResolveResponse> {
        let body = ResolveRequest { youtube_only, queue_check, track: track.clone(), priority: priority.to_vec() };
        let req = self.member_request(self.post("/v1/resolve")).await.json(&body);
        let req = if queue_check { req.timeout(Duration::from_secs(65)) } else { req };
        let resp = Self::check(req.send().await?).await?;
        let mut resolved: ResolveResponse = resp.json().await?;
        if let Some(PlaybackSource::Stream { url, .. } | PlaybackSource::Preview { url, .. }) = resolved.source.as_mut() {
            *url = self.media_url(url, "/v1/audio/")?;
        }
        Ok(resolved)
    }

    pub async fn track_artists(&self, ids: &[u64]) -> Result<std::collections::BTreeMap<u64, String>> {
        let request = self.member_request(self.post("/v1/tracks/artists")).await
            .timeout(Duration::from_secs(8)).json(ids);
        Ok(Self::check(request.send().await?).await?.json().await?)
    }

    /// `POST /v1/tracks/availability`: batch-query globally unavailable tracks.
    pub async fn tracks_availability(&self, tracks: &[TrackAvailabilityQuery]) -> Result<Vec<String>> {
        if tracks.is_empty() {
            return Ok(Vec::new());
        }
        let body = TrackAvailabilityRequest { tracks: tracks.to_vec() };
        let resp = Self::check(
            self.member_request(self.post("/v1/tracks/availability"))
                .await
                .timeout(Duration::from_secs(10))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        let parsed: TrackAvailabilityResponse = resp.json().await?;
        Ok(parsed.unavailable)
    }

    /// `POST /v1/tracks/unavailable`: record or clear a track's global unavailable status.
    pub async fn report_track_unavailable(&self, track: &Track, unavailable: bool, reason: Option<&str>) -> Result<bool> {
        let body = TrackUnavailableReportRequest {
            track: track.clone(),
            unavailable,
            reason: reason.map(str::to_string),
        };
        let resp = Self::check(
            self.member_request(self.post("/v1/tracks/unavailable"))
                .await
                .timeout(Duration::from_secs(10))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        let parsed: TrackUnavailableReportResponse = resp.json().await?;
        Ok(parsed.unavailable)
    }

    /// `POST /v1/youtube/hint`: share "song -> video id" found by the local
    /// yt-dlp so other clients skip their search (ids only, never audio).
    pub async fn report_youtube_hint(&self, track: &Track, video_id: &str) -> Result<YouTubeHintResponse> {
        let video_id = VideoId::parse(video_id).ok_or_else(|| anyhow!("not a YouTube video id"))?;
        let body = YouTubeHintRequest { track: track.clone(), video_id };
        let resp = Self::check(self.member_request(self.post("/v1/youtube/hint")).await.timeout(Duration::from_secs(15)).json(&body).send().await?).await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/spatial/check`: which of these songs have a real surround
    /// version. The server answers from its shared cache and checks the rest
    /// itself, so the same song is not searched twice.
    pub async fn spatial_check(&self, items: &[SpatialCheckItem]) -> Result<SpatialCheckResponse> {
        if items.is_empty() {
            return Ok(SpatialCheckResponse { facts: Vec::new(), pending: Vec::new() });
        }
        let body = SpatialCheckRequest { items: items.to_vec() };
        let resp = Self::check(
            self.post("/v1/spatial/check")
                .timeout(Duration::from_secs(30))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/versions/resolve`: resolves official slowed / sped up versions
    /// for a song using the server's shared cache.
    pub async fn resolve_versions(&self, track: &Track) -> Result<serde_json::Value> {
        let resp = Self::check(
            self.post("/v1/versions/resolve")
                .timeout(Duration::from_secs(20))
                .json(&serde_json::json!({ "track": track }))
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/versions/pick`: records the listener's chosen official version
    /// in the server cache so other listeners get it immediately.
    pub async fn pick_version(
        &self,
        base: &Track,
        version: &Track,
        label: &str,
        kind: &str,
    ) -> Result<serde_json::Value> {
        let resp = Self::check(
            self.post("/v1/versions/pick")
                .timeout(Duration::from_secs(10))
                .json(&serde_json::json!({
                    "base": base,
                    "version": version,
                    "label": label,
                    "kind": kind,
                }))
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/match/alternatives`: candidate replacements for a song whose
    /// resolved audio did not match what the user expected.
    pub async fn match_alternatives(
        &self,
        track: &Track,
        query: Option<String>,
        priority: &[ProviderId],
    ) -> Result<MatchAlternativesResponse> {
        let body = MatchAlternativesRequest {
            track: track.clone(),
            query,
            priority: priority.to_vec(),
        };
        let resp = Self::check(
            self.member_request(self.post("/v1/match/alternatives"))
                .await
                .timeout(Duration::from_secs(15))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        let mut out: MatchAlternativesResponse = resp.json().await?;
        for alt in &mut out.alternatives {
            alt.preview_url = alt.preview_url.as_deref().and_then(|u| self.media_url(u, "/v1/audio/").ok());
        }
        Ok(out)
    }

    /// `POST /v1/match/report`: save a wrong-song report + chosen replacement.
    /// The server stores the vote without switching everyone else until enough
    /// distinct listeners confirm it.
    pub async fn report_wrong_match(
        &self,
        req: &WrongMatchReportRequest,
    ) -> Result<WrongMatchReportResponse> {
        let resp = Self::check(
            self.member_request(self.post("/v1/match/report"))
                .await
                .timeout(Duration::from_secs(15))
                .json(req)
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/taste/tags`: batch genre, mood, and related-artist lookup from server cache.
    pub async fn taste_tags(&self, artists: Vec<String>) -> Result<TasteTagsResponse> {
        let body = TasteTagsRequest { artists };
        let resp = Self::check(
            self.member_request(self.post("/v1/taste/tags"))
                .await
                .timeout(Duration::from_secs(12))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/taste/collab`: anonymized collaborative artist recommendations.
    pub async fn taste_collab(&self, req: &TasteCollabRequest) -> Result<TasteCollabResponse> {
        let resp = Self::check(
            self.member_request(self.post("/v1/taste/collab"))
                .await
                .timeout(Duration::from_secs(12))
                .json(req)
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/taste/recommend`: server-side intent-aware music taste engine
    /// (recommendations, Daily Mixes, Radio, collaborative filtering & tags).
    pub async fn taste_recommend(
        &self,
        req: &TasteRecommendRequest,
    ) -> Result<TasteRecommendResponse> {
        let resp = Self::check(
            self.member_request(self.post("/v1/taste/recommend"))
                .await
                .timeout(Duration::from_secs(14))
                .json(req)
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/taste/theme`: shared, server-cached songs for a searched theme
    /// and (with the user's taste, Server Taste mode) a personal theme mix.
    pub async fn taste_theme(
        &self,
        req: &glyph_protocol::TasteThemeRequest,
    ) -> Result<glyph_protocol::TasteThemeResponse> {
        let resp = Self::check(
            self.member_request(self.post("/v1/taste/theme"))
                .await
                .timeout(Duration::from_secs(8))
                .json(req)
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `GET /v1/taste/onboarding`: genre-diverse starter artists and songs for onboarding.
    pub async fn taste_onboarding(&self) -> Result<OnboardingCatalogResponse> {
        let req = self
            .member_request(self.get("/v1/taste/onboarding"))
            .await
            .timeout(Duration::from_secs(10));
        Self::read_json_with_retry(req).await
    }

    /// `GET /v1/video/search`: search YouTube for watchable music videos.
    pub async fn video_search(
        &self,
        query: Option<&str>,
        artist: &str,
        title: &str,
    ) -> Result<VideoSearchResponse> {
        let mut params: Vec<(&str, &str)> = Vec::new();
        if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
            params.push(("q", q));
        }
        if !artist.trim().is_empty() {
            params.push(("artist", artist.trim()));
        }
        if !title.trim().is_empty() {
            params.push(("title", title.trim()));
        }
        let resp = Self::check(
            self.member_request(self.get("/v1/video/search"))
                .await
                .query(&params)
                .timeout(Duration::from_secs(12))
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `GET /v1/video/resolve`: resolve proxied stream URLs for a YouTube video id.
    pub async fn video_resolve(&self, id: &str) -> Result<VideoResolveResponse> {
        let resp = Self::check(
            self.member_request(self.get("/v1/video/resolve"))
                .await
                .query(&[("id", id), ("player", "1")])
                .timeout(Duration::from_secs(15))
                .send()
                .await?,
        )
        .await?;
        let mut out: VideoResolveResponse = resp.json().await?;
        let player_url = |url: &str, prefix: &str| -> Result<String> {
            let (path, query) = url.split_once('?').unwrap_or((url, ""));
            anyhow::ensure!(path == format!("{prefix}youtube/{id}"), "invalid player path");
            let mut checked = self.media_url(path, prefix)?;
            if !query.is_empty() {
                let ticket = if prefix == "/v1/video/" {
                    query.strip_prefix("stream=hd&").unwrap_or(query)
                } else { query };
                let valid = ticket.strip_prefix("play=gpv_").is_some_and(|t|
                    t.len() == 43 && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')));
                anyhow::ensure!(valid || (prefix == "/v1/video/" && query == "stream=hd"), "invalid player query");
                checked.push('?');
                checked.push_str(query);
            }
            Ok(checked)
        };
        let video = |url: &str| player_url(url, "/v1/video/");
        let audio = |url: &str| player_url(url, "/v1/audio/");
        out.url = video(&out.url)?;
        out.audio_url = out.audio_url.as_deref().map(audio).transpose()?;
        for q in &mut out.qualities {
            q.url = video(&q.url)?;
            q.audio_url = q.audio_url.as_deref().map(audio).transpose()?;
        }
        Ok(out)
    }

    /// `GET /v1/share/<id>`: the playlist behind a short link.
    pub async fn shared_playlist(&self, id: &str) -> Result<SharedPlaylist> {
        let resp = Self::check(self.member_request(self.get(&format!("/v1/share/{id}"))).await.timeout(Duration::from_secs(10)).send().await?).await?;
        Ok(resp.json().await?)
    }

    /// Route public media and metadata through the Worker allowlist.
    pub fn upstream_url(&self, upstream: &str) -> String {
        reqwest::Url::parse_with_params(&self.url("/v1/upstream"), &[("url", upstream)])
            .map(String::from).unwrap_or_else(|_| self.url("/v1/upstream"))
    }

    pub async fn cover_meta(&self, track: &Track) -> Result<CoverMeta> {
        let resp = Self::check(self.member_request(self.post("/v1/cover")).await.json(track).send().await?).await?;
        let value: serde_json::Value = resp.json().await?;
        let raw_url = value["url"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| if crate::cover::data_saver() { glyph_protocol::images::low_quality_url(s) } else { glyph_protocol::images::high_quality_url(s) });
        let raw_low_url = value["low_url"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| raw_url.as_deref().map(glyph_protocol::images::low_quality_url));
        let raw_medium_url = if crate::cover::data_saver() {
            raw_low_url.clone()
        } else {
            value["medium_url"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| raw_url.as_deref().map(glyph_protocol::images::medium_quality_url))
        };
        let url = raw_url.as_deref().map(|u| self.upstream_url(u));
        let low_url = raw_low_url.as_deref().map(|u| self.upstream_url(u));
        let medium_url = raw_medium_url.as_deref().map(|u| self.upstream_url(u));
        let album = value["album"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        Ok(CoverMeta { url, low_url, medium_url, raw_url, raw_low_url, raw_medium_url, album })
    }

    /// `POST /v1/cover/img?size=low|medium|high`: the cover as a ready
    /// picture in one request (the server made all sizes once and keeps them).
    /// `Ok(None)`: no cover. `Err(CoverImageUnsupported)`: an older server
    /// without this route (the app then looks the cover up itself).
    pub async fn cover_image(&self, track: &Track, size: &str) -> Result<Option<CoverImage>> {
        let resp = self
            .member_request(self.post(&format!("/v1/cover/img?size={size}")))
            .await
            .json(track)
            .send()
            .await?;
        if matches!(resp.status().as_u16(), 404 | 405) {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            if status == 405 || body.contains("unknown endpoint") {
                return Err(CoverImageUnsupported.into());
            }
            return Ok(None);
        }
        let resp = Self::check(resp).await?;
        let is_picture = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("image/"));
        if !is_picture {
            return Err(CoverImageUnsupported.into());
        }
        let header = |name: &str| {
            let raw = resp.headers().get(name)?.to_str().ok()?;
            let url = reqwest::Url::parse(&format!("http://x/?v={raw}")).ok()?;
            let value = url.query_pairs().next()?.1.trim().to_string();
            (!value.is_empty()).then_some(value)
        };
        let album = header("x-glyph-album");
        let cover_url = header("x-glyph-cover-url");
        let bytes = resp.bytes().await?.to_vec();
        if bytes.is_empty() {
            return Ok(None);
        }
        Ok(Some(CoverImage { bytes, album, cover_url }))
    }

    pub async fn cover_url(&self, track: &Track) -> Result<Option<String>> {
        Ok(self.cover_meta(track).await?.url)
    }

    pub async fn download_url(&self, track: &Track) -> Result<Option<(ProviderId, String)>> {
        self.download_url_with_priority(track, &[], false).await
    }

    pub async fn download_url_with_priority(&self, track: &Track, priority: &[ProviderId], youtube_only: bool) -> Result<Option<(ProviderId, String)>> {
        let body = ResolveRequest { youtube_only, queue_check: false, track: track.clone(), priority: priority.to_vec() };
        // A cold server first has to find the song (search + companion), which
        // can take longer than the client's normal 30 s; one retry covers a
        // dropped connection or a busy moment.
        let req = self.member_request(self.post("/v1/download")).await.json(&body).timeout(Duration::from_secs(90));
        let v: serde_json::Value = Self::read_json_with_retry(req).await?;
        let value: Option<(ProviderId, String)> = {
            if v.is_null() { None } else { Some((serde_json::from_value(v["provider"].clone())?, v["url"].as_str().context("missing download URL")?.into())) }
        };
        value.map(|(p, u)| self.media_url(&u, "/v1/download/").map(|url| (p, url))).transpose()
    }

    /// `GET /v1/lyrics`. 404 = no lyrics.
    pub async fn lyrics(
        &self,
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration_s: Option<u64>,
    ) -> Result<Option<LyricsResponse>> {
        let mut q: Vec<(&str, String)> = vec![("title", title.into()), ("artist", artist.into())];
        if let Some(a) = album {
            q.push(("album", a.into()));
        }
        if let Some(d) = duration_s {
            q.push(("duration", d.to_string()));
        }
        let resp = self.member_request(self.get("/v1/lyrics")).await.query(&q).send().await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(Self::check(resp).await?.json().await?))
    }

    /// `GET /v1/similar`.
    pub async fn similar(&self, artist: &str, title: &str) -> Result<SimilarResponse> {
        let resp = self.member_request(self.get("/v1/similar")).await.query(&[("artist", artist), ("title", title)]).send().await?;
        Ok(Self::check(resp).await?.json().await?)
    }

    /// `GET /v1/artist`.
    pub async fn artist(&self, name: &str, lang: &str) -> Result<Option<ServerArtist>> {
        let resp = self.member_request(self.get("/v1/artist")).await.query(&[("name", name), ("lang", lang)]).send().await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(Self::check(resp).await?.json().await?))
    }

    /// `POST /v1/artist/follow`: record or remove a Glyph artist follow so it counts toward fans.
    pub async fn set_artist_follow(&self, name: &str, on: bool) -> Result<u64> {
        #[derive(serde::Deserialize)]
        struct Resp {
            #[serde(default)]
            glyph_fans: u64,
        }
        let body = serde_json::json!({ "name": name, "on": on });
        let resp = Self::check(
            self.member_request(self.post("/v1/artist/follow"))
                .await
                .timeout(Duration::from_secs(6))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json::<Resp>().await?.glyph_fans)
    }

    /// `POST /v1/artist/follows`: sync the listener's followed artists list for fan counting.
    pub async fn sync_artist_follows(&self, names: &[String]) -> Result<()> {
        let body = serde_json::json!({ "names": names });
        let _ = Self::check(
            self.member_request(self.post("/v1/artist/follows"))
                .await
                .timeout(Duration::from_secs(8))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    /// `GET /v1/community/charts`: most liked and most listened-to songs across Glyph users.
    pub async fn community_charts(&self, limit: usize) -> Result<CommunityCharts> {
        let lim = limit.to_string();
        let resp = self
            .member_request(self.get("/v1/community/charts"))
            .await
            .query(&[("limit", lim.as_str())])
            .timeout(Duration::from_secs(8))
            .send()
            .await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(CommunityCharts::default());
        }
        Ok(Self::check(resp).await?.json().await?)
    }

    pub(crate) async fn playlist_saves(
        &self, keys: &[String], on: Option<bool>, token: Option<String>,
    ) -> Result<serde_json::Value> {
        let req = self.post("/v1/playlists/saves");
        let req = if let Some(token) = token { req.bearer_auth(token) } else { req };
        let response = req
            .timeout(Duration::from_secs(6))
            .json(&serde_json::json!({ "keys": keys, "on": on }))
            .send()
            .await?;
        Ok(Self::check(response).await?.json().await?)
    }
    pub(crate) async fn playlist_check_feedback(
        &self, keys: &[String], vote: Option<i8>, token: Option<String>,
    ) -> Result<serde_json::Value> {
        let req = self.post("/v1/community/playlist-check");
        let req = if let Some(token) = token { req.bearer_auth(token) } else { req };
        let response = req
            .timeout(Duration::from_secs(6))
            .json(&serde_json::json!({ "keys": keys, "vote": vote }))
            .send()
            .await?;
        Ok(Self::check(response).await?.json().await?)
    }

    /// `POST /v1/community/like`: record or remove a like for community charts.
    pub async fn set_community_like(&self, track: &Track, on: bool) -> Result<()> {
        let body = serde_json::json!({ "track": track, "on": on });
        let _ = Self::check(
            self.member_request(self.post("/v1/community/like"))
                .await
                .timeout(Duration::from_secs(6))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    /// `POST /v1/community/likes`: sync the listener's liked songs for community charts.
    pub async fn sync_community_likes(&self, tracks: &[Track]) -> Result<()> {
        let body = serde_json::json!({ "tracks": tracks });
        let _ = Self::check(
            self.member_request(self.post("/v1/community/likes"))
                .await
                .timeout(Duration::from_secs(10))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    /// `POST /v1/community/play`: record a listen for community charts.
    pub async fn record_community_play(&self, track: &Track) -> Result<()> {
        let body = serde_json::json!({ "track": track });
        let _ = Self::check(
            self.member_request(self.post("/v1/community/play"))
                .await
                .timeout(Duration::from_secs(6))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    /// `POST /v1/community/clear`: remove the caller's counted likes and plays (opt-out).
    pub async fn clear_community_data(&self) -> Result<()> {
        let _ = Self::check(
            self.member_request(self.post("/v1/community/clear"))
                .await
                .timeout(Duration::from_secs(8))
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    /// `POST /v1/search/pick`: anonymous satisfied-listen / early-skip search feedback.
    pub async fn record_search_pick(&self, req: &glyph_protocol::SearchPickRequest) -> Result<()> {
        let _ = Self::check(
            self.member_request(self.post("/v1/search/pick"))
                .await
                .timeout(Duration::from_secs(6))
                .json(req)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    /// `POST /v1/artists/meta`: batch service-based verification & portrait URLs.
    async fn fetch_artists_meta(&self, names: &[String]) -> Result<ArtistsMetaResponse> {
        let body = ArtistsMetaRequest { names: names.to_vec() };
        let resp = Self::check(
            self.member_request(self.post("/v1/artists/meta"))
                .await
                .timeout(Duration::from_secs(10))
                .json(&body)
                .send()
                .await?,
        )
        .await?;
        Ok(resp.json().await?)
    }

    /// `POST /v1/import/spotify` (public Spotify / Deezer / YouTube playlist links).
    pub async fn import(&self, url: &str) -> Result<ImportResponse> {
        self.import_with_progress(url, None).await
    }

    pub async fn import_with_progress(&self, url: &str, progress: Option<&crate::flume_like::Sender<crate::ImportProgress>>) -> Result<ImportResponse> {
        self.import_with_options(url, progress, None).await
    }

    /// A list of up to 100 songs; `None`: it is longer, so this device reads it.
    /// One quick request: when it fails, the app reads the list itself.
    pub async fn import_first_page(&self, url: &str) -> Result<Option<ImportResponse>> {
        #[derive(serde::Deserialize)]
        struct Page {
            #[serde(flatten)]
            list: ImportResponse,
            next_offset: Option<usize>,
        }
        let request = self.member_request(self.post("/v1/import/spotify")).await
            .timeout(Duration::from_secs(25)).json(&serde_json::json!({"url": url, "offset": 0}));
        let answer: Result<serde_json::Value> = async { Ok(Self::check(request.send().await?).await?.json().await?) }.await;
        let value = answer.inspect_err(|e| self.note_import_rate_limit(e))?;
        // Old servers cut the list at 100 songs without saying so.
        let silent = value.get("next_offset").is_none();
        let page: Page = serde_json::from_value(value)?;
        let long = page.next_offset.is_some() || (silent && page.list.tracks.len() >= 100);
        Ok((!long).then_some(page.list))
    }

    pub async fn import_with_options(
        &self,
        url: &str,
        progress: Option<&crate::flume_like::Sender<crate::ImportProgress>>,
        cancel: Option<&std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<ImportResponse> {
        use futures::stream::StreamExt;
        use std::sync::atomic::Ordering;
        #[derive(serde::Deserialize)]
        struct Page {
            #[serde(flatten)]
            list: ImportResponse,
            #[serde(default)]
            next_offset: Option<usize>,
            #[serde(default)]
            total: Option<usize>,
        }
        let max_tracks = crate::library::playlist_track_limit().clamp(1, 50_000);
        let throttled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let next_slot = std::sync::Arc::new(std::sync::Mutex::new(std::time::Instant::now()));
        let fetch_page = |offset: usize| {
            let throttled = throttled.clone();
            let next_slot = next_slot.clone();
            async move {
                let mut last_err = None;
                for attempt in 0..5u32 {
                    self.wait_import_pause(cancel).await?;
                    if throttled.load(Ordering::Relaxed) {
                        let slot = {
                            let mut g = next_slot.lock().unwrap_or_else(|e| e.into_inner());
                            let now = std::time::Instant::now();
                            let start = (*g).max(now);
                            *g = start + Duration::from_millis(400);
                            start
                        };
                        while std::time::Instant::now() < slot {
                            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                                anyhow::bail!("cancelled");
                            }
                            let rem = slot.saturating_duration_since(std::time::Instant::now());
                            tokio::time::sleep(rem.min(Duration::from_millis(150))).await;
                        }
                        self.wait_import_pause(cancel).await?;
                    }
                    let request = self.member_request(self.post("/v1/import/spotify")).await
                        .timeout(Duration::from_secs(60)).json(&serde_json::json!({"url": url, "offset": offset}));
                    let res: Result<serde_json::Value> = async {
                        Ok(Self::check(request.send().await?).await?.json().await?)
                    }
                    .await;
                    match res {
                        Ok(value) => {
                            let paginated = value.get("next_offset").is_some();
                            let page: Page = serde_json::from_value(value)?;
                            return Ok::<_, anyhow::Error>((paginated, page));
                        }
                        Err(err) => {
                            self.note_import_rate_limit(&err);
                            if matches!(server_error(&err), Some((429, _)) | Some((503, "provider_rate_limited"))) {
                                throttled.store(true, Ordering::Relaxed);
                            }
                            let retry_wait = if attempt < 4 { retry_delay(&err, attempt.min(1)) } else { None };
                            let Some(wait) = retry_wait else { return Err(err); };
                            last_err = Some(err);
                            let mut slept = Duration::ZERO;
                            while slept < wait {
                                if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                                    anyhow::bail!("cancelled");
                                }
                                let step = (wait - slept).min(Duration::from_millis(200));
                                tokio::time::sleep(step).await;
                                slept += step;
                            }
                        }
                    }
                }
                Err(last_err.unwrap_or_else(|| anyhow!("import request failed")))
            }
        };
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            anyhow::bail!("cancelled");
        }
        let (paginated, first) = fetch_page(0).await?;
        if !paginated && first.list.tracks.len() >= 100 {
            return Err(anyhow!("Update the Glyph server and Companion, or import locally, to avoid an incomplete playlist"));
        }
        if first.list.tracks.len() > max_tracks {
            return Err(anyhow!("Playlists may contain at most {max_tracks} songs"));
        }
        let known_total = first.total;
        if let Some(t) = known_total {
            if t > max_tracks {
                return Err(anyhow!("Playlists may contain at most {max_tracks} songs"));
            }
        }
        let mut result = first.list;
        if let Some(progress) = progress {
            let done = result.tracks.len();
            let total = if first.next_offset.is_none() { done } else { known_total.unwrap_or(0) };
            let _ = progress.send(crate::ImportProgress { label: "IMPORT reading playlist".into(), done, total });
        }
        let Some(first_next) = first.next_offset else {
            return Ok(result);
        };
        if first_next != 100 || first_next >= max_tracks {
            return Err(anyhow!("invalid import pagination; no playlist was saved"));
        }
        // Fast path: when the server reports `total`, fetch remaining 100-track
        // pages in parallel (3 concurrent, automatically pacing on any 429) while
        // preserving exact track order.
        if let Some(total) = known_total.filter(|&t| t > 100) {
            let offsets: Vec<usize> = (100..total).step_by(100).collect();
            let mut slots: Vec<Vec<Track>> = vec![Vec::new(); offsets.len()];
            let mut done = result.tracks.len();
            let mut stream = futures::stream::iter(offsets.into_iter().enumerate())
                .map(|(slot, off)| {
                    let fut = fetch_page(off);
                    async move {
                        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                            return Err(anyhow!("cancelled"));
                        }
                        let (_, page) = fut.await?;
                        Ok::<_, anyhow::Error>((slot, page.list.tracks))
                    }
                })
                .buffer_unordered(3);
            while let Some(res) = stream.next().await {
                if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                    anyhow::bail!("cancelled");
                }
                let (slot, tracks) = res?;
                done += tracks.len();
                if done > max_tracks {
                    return Err(anyhow!("Playlists may contain at most {max_tracks} songs"));
                }
                slots[slot] = tracks;
                if let Some(progress) = progress {
                    let _ = progress.send(crate::ImportProgress { label: "IMPORT reading playlist".into(), done, total });
                }
            }
            for tracks in slots {
                result.tracks.extend(tracks);
            }
            return Ok(result);
        }
        // Fallback for older servers that do not include `total`: sequential pages.
        let mut offset = first_next;
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                anyhow::bail!("cancelled");
            }
            let (paginated, page) = fetch_page(offset).await?;
            if !paginated && page.list.tracks.len() >= 100 {
                return Err(anyhow!("Update the Glyph server and Companion, or import locally, to avoid an incomplete playlist"));
            }
            let count = page.list.tracks.len();
            if count > max_tracks || result.tracks.len() + count > max_tracks {
                return Err(anyhow!("Playlists may contain at most {max_tracks} songs"));
            }
            result.tracks.extend(page.list.tracks);
            if let Some(progress) = progress {
                let done = result.tracks.len();
                let total = if page.next_offset.is_none() { done } else { 0 };
                let _ = progress.send(crate::ImportProgress { label: "IMPORT reading playlist".into(), done, total });
            }
            match page.next_offset {
                Some(next) if count <= 100 && next == offset + 100 && next < max_tracks => offset = next,
                Some(_) => return Err(anyhow!("invalid import pagination; no playlist was saved")),
                None => return Ok(result),
            }
        }
    }
}

/// Parses one NDJSON line (blank lines ignored).
pub fn parse_ndjson_line(line: &[u8]) -> Result<Option<SearchEvent>> {
    let s = std::str::from_utf8(line).map_err(|e| anyhow!("invalid utf-8 in NDJSON: {e}"))?.trim();
    if s.is_empty() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_str(s).with_context(|| format!("bad NDJSON line: {s}"))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndjson_and_base_url_parsing() {
        let client = ServerClient::new("https://music.example", reqwest::Client::new(), "test".into());
        let media = |s: &str| client.media_url(s, "/v1/audio/");
        assert_eq!(media("/v1/audio/youtube/abc").unwrap(), "https://music.example/v1/audio/youtube/abc");
        for bad in ["file:///song", "C:/song", "http://localhost/song", "https://127.0.0.1/song",
                    "/v1/audio/a/..", "/v1/audio/a/%2e%2e", "https://archive.org.example/song"] {
            assert!(media(bad).is_err());
        }
        assert_eq!(parse_ndjson_line(b"\n").unwrap(), None);
        assert_eq!(parse_ndjson_line(b"{\"event\":\"done\"}\n").unwrap(), Some(SearchEvent::Done));
        let ev = parse_ndjson_line(br#"{"event":"provider_error","provider":"youtube","message":"quota"}"#).unwrap();
        assert_eq!(
            ev,
            Some(SearchEvent::ProviderError { provider: ProviderId::YouTube, message: "quota".into() })
        );
        assert!(parse_ndjson_line(b"not json").is_err());

        assert_eq!(normalize_base_url(" https://glyph.example/ "), "https://glyph.example");
        let c = ServerClient::new("https://a.b/", reqwest::Client::new(), "id".into());
        assert_eq!(c.url("/v1/health"), "https://a.b/v1/health");
    }

    #[tokio::test]
    async fn parallel_server_import_reads_1500_tracks_in_order() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let in_flight = std::sync::Arc::new(AtomicUsize::new(0));
        let max_in_flight = std::sync::Arc::new(AtomicUsize::new(0));
        let in_flight_srv = in_flight.clone();
        let max_srv = max_in_flight.clone();
        let server = std::thread::spawn(move || {
            let mut handles = Vec::new();
            for _ in 0..15 {
                let (mut stream, _) = listener.accept().unwrap();
                let cur = in_flight_srv.clone();
                let max = max_srv.clone();
                handles.push(std::thread::spawn(move || {
                    let mut req = Vec::new();
                    let mut buf = [0u8; 4096];
                    loop {
                        let n = stream.read(&mut buf).unwrap();
                        if n == 0 { break; }
                        req.extend_from_slice(&buf[..n]);
                        if let Some(end) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                            let hdr = String::from_utf8_lossy(&req[..end]).to_ascii_lowercase();
                            let len = hdr.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
                            if req.len() >= end + 4 + len { break; }
                        }
                    }
                    let active = cur.fetch_add(1, Ordering::SeqCst) + 1;
                    max.fetch_max(active, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(30));
                    let body_start = req.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                    let v: serde_json::Value = serde_json::from_slice(&req[body_start..]).unwrap();
                    let offset = v["offset"].as_u64().unwrap() as usize;
                    let tracks: Vec<serde_json::Value> = (offset..offset + 100)
                        .map(|i| serde_json::json!({
                            "id": format!("sp{i}"),
                            "source": "spotify",
                            "title": format!("Song {i}"),
                            "artist": "Artist"
                        }))
                        .collect();
                    let next = (offset + 100 < 1500).then_some(offset + 100);
                    let resp_body = serde_json::json!({
                        "name": "Big 1500",
                        "source": "spotify",
                        "tracks": tracks,
                        "next_offset": next,
                        "total": 1500
                    }).to_string();
                    cur.fetch_sub(1, Ordering::SeqCst);
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        resp_body.len()
                    );
                    stream.write_all(header.as_bytes()).unwrap();
                    stream.write_all(resp_body.as_bytes()).unwrap();
                }));
            }
            for h in handles { h.join().unwrap(); }
        });

        let client = ServerClient::new(&format!("http://{addr}"), reqwest::Client::new(), "test-install".into());
        let (tx, mut rx) = crate::flume_like::channel();
        let started = std::time::Instant::now();
        let imported = client.import_with_progress("https://open.spotify.com/playlist/big1500", Some(&tx)).await.unwrap();
        let elapsed = started.elapsed();
        drop(tx);
        let mut last_prog = None;
        while let Some(p) = rx.recv().await {
            last_prog = Some(p);
        }
        server.join().unwrap();
        assert_eq!(imported.name, "Big 1500");
        assert_eq!(imported.tracks.len(), 1500);
        assert_eq!(imported.tracks[0].title, "Song 0");
        assert_eq!(imported.tracks[750].title, "Song 750");
        assert_eq!(imported.tracks[1499].title, "Song 1499");
        assert!(max_in_flight.load(Ordering::SeqCst) >= 2, "pages 1..14 must run in parallel");
        assert_eq!(last_prog.map(|p| (p.done, p.total)), Some((1500, 1500)));
        eprintln!("Parallel 1500-track server import (15 pages @ 30ms): {elapsed:?}, peak concurrency={}", max_in_flight.load(Ordering::SeqCst));
    }

    #[test]
    fn install_id_is_stable_and_shared_concurrently() {
        let _guard = crate::paths::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let previous = std::env::var_os("GLYPH_DATA_DIR");
        std::env::set_var("GLYPH_DATA_DIR", dir.path());
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let ids = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8).map(|_| {
                let barrier = barrier.clone();
                scope.spawn(move || { barrier.wait(); install_id() })
            }).collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>()
        });
        let again = install_id();
        let stored = std::fs::read_to_string(dir.path().join("install_id")).unwrap();
        match previous { Some(value) => std::env::set_var("GLYPH_DATA_DIR", value), None => std::env::remove_var("GLYPH_DATA_DIR") }
        assert!(stored.len() >= 16);
        assert_eq!(again, stored);
        assert!(ids.iter().all(|id| id == &stored));
    }
}

// ---------------------------------------------------------------- accounts & sync
//
// Optional server feature (`HealthResponse::accounts`). Calls that need a
// signed-in device take its access token; token refresh and the local session
// live in `crate::account`.

impl ServerClient {
    fn authed(&self, method: reqwest::Method, path: &str, token: &str) -> reqwest::RequestBuilder {
        self.authorize(self.http
            .request(method, self.url(path)))
            .header(INSTALL_ID_HEADER, &self.install_id)
            .bearer_auth(token)
            .timeout(REQUEST_TIMEOUT)
    }

    /// `POST /v1/mcp/token`: a new MCP token for AI assistants (replaces the old one).
    pub async fn mcp_token(&self, bearer: &str, name: Option<&str>) -> Result<TokenResponse> {
        let req = TokenRequest { name: name.map(str::to_string) };
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/mcp/token", bearer).json(&req)).await
    }

    /// `GET /v1/mcp/sessions`: connected AI assistant sessions.
    pub async fn mcp_sessions(&self, bearer: &str) -> Result<Vec<Session>> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/mcp/sessions", bearer)).await
    }

    /// `PATCH /v1/mcp/sessions/{id}`: rename a session.
    pub async fn mcp_rename_session(&self, bearer: &str, id: &str, name: &str) -> Result<Session> {
        let req = SessionPatch { name: name.to_string() };
        Self::json_of(self.authed(reqwest::Method::PATCH, &format!("/v1/mcp/sessions/{id}"), bearer).json(&req)).await
    }

    /// `DELETE /v1/mcp/sessions/{id}`: revoke a session.
    pub async fn mcp_revoke_session(&self, bearer: &str, id: &str) -> Result<()> {
        Self::check(self.authed(reqwest::Method::DELETE, &format!("/v1/mcp/sessions/{id}"), bearer).send().await?).await?;
        Ok(())
    }

    /// `POST /v1/mcp/oauth/claim`: claim an OAuth approval request by assistant id.
    pub async fn mcp_claim_oauth(&self, bearer: &str, id: &str) -> Result<glyph_protocol::mcp::Approval> {
        let req = ClaimRequest { id: id.to_string() };
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/mcp/oauth/claim", bearer).json(&req)).await
    }

    /// `GET /v1/mcp/access`: what assistants may do, saved on the server.
    pub async fn mcp_access(&self, bearer: &str) -> Result<glyph_protocol::mcp::AccessState> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/mcp/access", bearer)).await
    }

    /// `PUT /v1/mcp/access`: saves account-wide MCP permissions and enabled state on the server.
    pub async fn mcp_set_access(
        &self,
        bearer: &str,
        p: &glyph_protocol::mcp::Permissions,
        enabled: Option<bool>,
    ) -> Result<glyph_protocol::mcp::AccessState> {
        let mut body = serde_json::to_value(p).unwrap_or_else(|_| serde_json::json!({}));
        if let (Some(en), Some(obj)) = (enabled, body.as_object_mut()) {
            obj.insert("enabled".into(), serde_json::Value::Bool(en));
        }
        Self::json_of(self.authed(reqwest::Method::PUT, "/v1/mcp/access", bearer).json(&body)).await
    }

    /// `GET /v1/mcp/pull`: tool calls waiting for this account (long poll).
    pub async fn mcp_pull(&self, token: &str, platform: &str, plugins: bool, seen: &[String]) -> Result<glyph_protocol::mcp::PullResponse> {
        self.mcp_pull_with_wait(token, platform, plugins, seen, true).await
    }

    pub async fn mcp_pull_fast(&self, token: &str, platform: &str, plugins: bool, seen: &[String]) -> Result<glyph_protocol::mcp::PullResponse> {
        self.mcp_pull_with_wait(token, platform, plugins, seen, false).await
    }

    async fn mcp_pull_with_wait(&self, token: &str, platform: &str, plugins: bool, seen: &[String], long_poll: bool) -> Result<glyph_protocol::mcp::PullResponse> {
        let wait = if long_poll {
            Duration::from_millis(glyph_protocol::mcp::PULL_WAIT_MS + 15_000)
        } else {
            Duration::from_secs(15)
        };
        let mut path = format!(
            "/v1/mcp/pull?platform={platform}&plugins={}&pending=1{}",
            if plugins { 1 } else { 0 },
            if long_poll { "" } else { "&wait=0" }
        );
        if !seen.is_empty() {
            path.push_str("&seen=");
            path.push_str(&seen.join(","));
        }
        Self::json_of(self.authed(reqwest::Method::GET, &path, token).timeout(wait)).await
    }

    /// `GET /v1/plugins/sync`: synced & device-targeted plugins for this account.
    pub async fn plugins_sync_list(&self, bearer: &str) -> Result<Vec<glyph_protocol::plugin_sync::SyncedPlugin>> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/plugins/sync", bearer)).await
    }

    /// `PUT /v1/plugins/sync/{id}`: upsert a synced plugin.
    pub async fn plugins_sync_put(
        &self,
        bearer: &str,
        p: &glyph_protocol::plugin_sync::SyncedPlugin,
    ) -> Result<glyph_protocol::plugin_sync::SyncedPlugin> {
        Self::json_of(self.authed(reqwest::Method::PUT, &format!("/v1/plugins/sync/{}", p.id), bearer).json(p)).await
    }

    /// `POST /v1/plugins/sync/{id}/ack`: confirm this device applied `updated_at`.
    pub async fn plugins_sync_ack(&self, bearer: &str, id: &str, updated_at: u64) -> Result<()> {
        let body = glyph_protocol::plugin_sync::AckRequest { updated_at };
        Self::check(self.authed(reqwest::Method::POST, &format!("/v1/plugins/sync/{id}/ack"), bearer).json(&body).send().await?).await?;
        Ok(())
    }

    /// `DELETE /v1/plugins/sync/{id}`: remove a synced plugin across devices.
    pub async fn plugins_sync_delete(&self, bearer: &str, id: &str) -> Result<()> {
        Self::check(self.authed(reqwest::Method::DELETE, &format!("/v1/plugins/sync/{id}"), bearer).send().await?).await?;
        Ok(())
    }

    /// `PUT /v1/sync/plugins/{sha256}`: upload packed `.zip` blob for a synced own plugin.
    pub async fn plugin_blob_put(&self, bearer: &str, sha256: &str, bytes: Vec<u8>) -> Result<()> {
        Self::check(
            self.authed(reqwest::Method::PUT, &format!("/v1/sync/plugins/{sha256}"), bearer)
                .header(reqwest::header::CONTENT_TYPE, "application/zip")
                .timeout(Duration::from_secs(60))
                .body(bytes)
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    /// `GET /v1/sync/plugins/{sha256}`: download packed `.zip` blob for a synced own plugin.
    pub async fn plugin_blob_get(&self, bearer: &str, sha256: &str) -> Result<Vec<u8>> {
        let r = Self::check(
            self.authed(reqwest::Method::GET, &format!("/v1/sync/plugins/{sha256}"), bearer)
                .timeout(Duration::from_secs(60))
                .send()
                .await?,
        )
        .await?;
        Ok(r.bytes().await?.to_vec())
    }

    /// `POST /v1/mcp/approve`: the user's answer to an assistant asking for access.
    pub async fn mcp_approve(&self, token: &str, d: &glyph_protocol::mcp::Decision) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, "/v1/mcp/approve", token).json(d).send().await?).await?;
        Ok(())
    }

    /// `POST /v1/mcp/result`: the answer to one tool call.
    pub async fn mcp_result(&self, token: &str, r: &glyph_protocol::mcp::ResultRequest) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, "/v1/mcp/result", token).json(r).send().await?).await?;
        Ok(())
    }

    /// `POST /v1/jam`: starts a jam hosted by this account.
    pub async fn jam_start(&self, token: &str) -> Result<glyph_protocol::jam::State> {
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/jam", token)).await
    }

    /// `GET /v1/jam/{code}?rev=`: the jam's state once it differs from `rev`
    /// (long poll).
    pub async fn jam_state(&self, token: &str, code: &str, rev: u64) -> Result<glyph_protocol::jam::State> {
        let wait = Duration::from_millis(glyph_protocol::jam::WAIT_MS + 15_000);
        let mut state: glyph_protocol::jam::State = Self::json_of(self.authed(reqwest::Method::GET, &format!("/v1/jam/{code}?rev={rev}"), token).timeout(wait)).await?;
        state.sanitize();
        Ok(state)
    }

    /// In (the state), or waiting for the host to let us in.
    pub async fn jam_join(&self, token: &str, code: &str) -> Result<glyph_protocol::jam::JoinResponse> {
        let mut joined: glyph_protocol::jam::JoinResponse = Self::json_of(self.authed(reqwest::Method::POST, &format!("/v1/jam/{code}/join"), token)).await?;
        if let Some(state) = joined.state.as_mut() {
            state.sanitize();
        }
        Ok(joined)
    }

    /// `GET /v1/jam/{code}/time`: the server clock.
    pub async fn jam_time(&self, token: &str, code: &str) -> Result<glyph_protocol::jam::TimeResponse> {
        Self::json_of(self.authed(reqwest::Method::GET, &format!("/v1/jam/{code}/time"), token).timeout(Duration::from_secs(10))).await
    }

    /// The host lets someone in (or not).
    pub async fn jam_admit(&self, token: &str, code: &str, handle: &str, allow: bool) -> Result<()> {
        let body = glyph_protocol::jam::AdmitRequest { handle: handle.to_string(), allow };
        Self::check(self.authed(reqwest::Method::POST, &format!("/v1/jam/{code}/admit"), token).json(&body).send().await?).await?;
        Ok(())
    }

    /// Takes over a jam whose host is gone; answers the state.
    pub async fn jam_claim(&self, token: &str, code: &str) -> Result<glyph_protocol::jam::State> {
        let mut state: glyph_protocol::jam::State = Self::json_of(self.authed(reqwest::Method::POST, &format!("/v1/jam/{code}/claim"), token)).await?;
        state.sanitize();
        Ok(state)
    }

    /// Leaves the jam; the host ends it.
    pub async fn jam_leave(&self, token: &str, code: &str) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, &format!("/v1/jam/{code}/leave"), token).send().await?).await?;
        Ok(())
    }

    pub async fn jam_op(&self, token: &str, code: &str, op: &glyph_protocol::jam::Op) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, &format!("/v1/jam/{code}/op"), token).json(op).send().await?).await?;
        Ok(())
    }

    /// `GET /v1/jam/{code}/ops`: the members' requests (host, long poll;
    /// `now`: only what is there).
    pub async fn jam_ops(&self, token: &str, code: &str, now: bool) -> Result<glyph_protocol::jam::OpsResponse> {
        let mut ops: glyph_protocol::jam::OpsResponse = if now {
            Self::json_of(self.authed(reqwest::Method::GET, &format!("/v1/jam/{code}/ops?wait=0"), token)).await?
        } else {
            let wait = Duration::from_millis(glyph_protocol::jam::OPS_WAIT_MS + 15_000);
            Self::json_of(self.authed(reqwest::Method::GET, &format!("/v1/jam/{code}/ops"), token).timeout(wait)).await?
        };
        ops.sanitize();
        Ok(ops)
    }

    /// `GET /v1/jam/{code}/live`: the server's pushes while the WebSocket
    /// is open. Ends with [`LiveEvent::Closed`]; dropping the receiver
    /// closes the socket. Servers without pushes answer `jam_push_off`.
    pub async fn jam_live(&self, token: &str, code: &str) -> Result<JamLive> {
        use futures::SinkExt;
        use glyph_protocol::jam::{Live, LIVE_PING, LIVE_PING_MS, LIVE_VERSION_HEADER};
        use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Error as WsError, Message};
        let url = self.url(&format!("/v1/jam/{code}/live"));
        let url = match url.strip_prefix("https://") {
            Some(rest) => format!("wss://{rest}"),
            None => format!("ws://{}", url.trim_start_matches("http://")),
        };
        let mut req = url.into_client_request()?;
        let h = req.headers_mut();
        h.insert(reqwest::header::AUTHORIZATION, format!("Bearer {token}").parse()?);
        h.insert(INSTALL_ID_HEADER, self.install_id.parse()?);
        h.insert(LIVE_VERSION_HEADER, "2".parse()?);
        if let Some(id) = crate::hardware::id() {
            h.insert(glyph_protocol::HARDWARE_ID_HEADER, id.parse()?);
        }
        if let Some(b) = &self.bearer {
            let mut v: reqwest::header::HeaderValue = format!("Bearer {b}").parse()?;
            v.set_sensitive(true);
            h.insert(crate::server_access::HEADER, v);
        }
        let ws = match tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(req)).await {
            Err(_) => return Err(anyhow!("jam live: connecting timed out")),
            Ok(Ok((ws, _))) => ws,
            // Refused before the upgrade: the server's answer, like any call.
            Ok(Err(WsError::Http(resp))) => {
                let body = resp.body().as_deref().unwrap_or_default();
                let api: Option<ApiError> = serde_json::from_slice(body).ok();
                let status = resp.status().as_u16();
                let code = api.as_ref().map(|a| a.code.clone()).unwrap_or_else(|| resp.status().to_string());
                let error_code = glyph_errors::from_api_error(
                    status,
                    &code,
                    api.as_ref().and_then(|a| a.error_code.as_deref()),
                )
                .into_owned();
                return Err(ServerError {
                    status,
                    code,
                    error_code,
                    message: api.as_ref().map(|a| a.message.clone()).unwrap_or_default(),
                    retry_after_s: api.and_then(|a| a.retry_after_s),
                }
                .into());
            }
            Ok(Err(e)) => return Err(anyhow!("jam live: {e}")),
        };
        let (tx, rx) = tokio::sync::mpsc::channel(32);
        let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Live>(16);
        tokio::spawn(async move {
            let (mut sink, mut stream) = ws.split();
            let every = Duration::from_millis(LIVE_PING_MS);
            let mut ping = tokio::time::interval(every);
            ping.tick().await;
            let mut heard = tokio::time::Instant::now();
            let closed = loop {
                tokio::select! {
                    _ = tx.closed() => {
                        let _ = sink.send(Message::Close(None)).await;
                        return;
                    }
                    msg = out_rx.recv() => {
                        let Some(msg) = msg else {
                            let _ = sink.send(Message::Close(None)).await;
                            return;
                        };
                        let text = serde_json::to_string(&msg).unwrap_or_default();
                        if sink.send(Message::Text(text.into())).await.is_err() {
                            break None;
                        }
                    }
                    _ = ping.tick() => {
                        // No answer to the last keepalives: the line is dead.
                        if heard.elapsed() > every * 2 + Duration::from_secs(10) {
                            break None;
                        }
                        if sink.send(Message::Text(LIVE_PING.into())).await.is_err() {
                            break None;
                        }
                    }
                    m = stream.next() => {
                        heard = tokio::time::Instant::now();
                        match m {
                            Some(Ok(Message::Text(t))) => {
                                if let Ok(mut live) = serde_json::from_str::<Live>(t.as_str()) {
                                    match &mut live {
                                        Live::State { state } => state.sanitize(),
                                        Live::Now { now, .. } => now.sanitize(),
                                        _ => {}
                                    }
                                    if tx.send(LiveEvent::Msg(live)).await.is_err() {
                                        return;
                                    }
                                }
                            }
                            Some(Ok(Message::Close(frame))) => break frame.map(|f| u16::from(f.code)),
                            Some(Ok(_)) => {}
                            Some(Err(_)) | None => break None,
                        }
                    }
                }
            };
            let _ = tx.send(LiveEvent::Closed(closed)).await;
        });
        Ok(JamLive { events: rx, outgoing: out_tx })
    }

    pub async fn playback_live(&self, token: &str) -> Result<PlaybackLive> {
        use futures::SinkExt;
        use glyph_protocol::jam::{LIVE_PING, LIVE_PING_MS};
        use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Error as WsError, Message};
        let url = self.url("/v1/devices/playback/live");
        let url = match url.strip_prefix("https://") {
            Some(rest) => format!("wss://{rest}"),
            None => format!("ws://{}", url.trim_start_matches("http://")),
        };
        let mut req = url.into_client_request()?;
        let h = req.headers_mut();
        h.insert(reqwest::header::AUTHORIZATION, format!("Bearer {token}").parse()?);
        h.insert(INSTALL_ID_HEADER, self.install_id.parse()?);
        if let Some(id) = crate::hardware::id() {
            h.insert(glyph_protocol::HARDWARE_ID_HEADER, id.parse()?);
        }
        if let Some(b) = &self.bearer {
            let mut v: reqwest::header::HeaderValue = format!("Bearer {b}").parse()?;
            v.set_sensitive(true);
            h.insert(crate::server_access::HEADER, v);
        }
        let ws = match tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(req)).await {
            Err(_) => return Err(anyhow!("playback live: connecting timed out")),
            Ok(Ok((ws, _))) => ws,
            // Refused before the upgrade: the server's answer, like any call.
            Ok(Err(WsError::Http(resp))) => {
                let body = resp.body().as_deref().unwrap_or_default();
                let api: Option<ApiError> = serde_json::from_slice(body).ok();
                let status = resp.status().as_u16();
                let code = api.as_ref().map(|a| a.code.clone()).unwrap_or_else(|| resp.status().to_string());
                let error_code = glyph_errors::from_api_error(
                    status,
                    &code,
                    api.as_ref().and_then(|a| a.error_code.as_deref()),
                )
                .into_owned();
                return Err(ServerError {
                    status,
                    code,
                    error_code,
                    message: api.as_ref().map(|a| a.message.clone()).unwrap_or_default(),
                    retry_after_s: api.and_then(|a| a.retry_after_s),
                }
                .into());
            }
            Ok(Err(e)) => return Err(anyhow!("playback live: {e}")),
        };
        use glyph_protocol::playback::Live;
        let (tx, rx) = tokio::sync::mpsc::channel(32);
        let (report_tx, mut reports) = tokio::sync::mpsc::channel::<glyph_protocol::playback::State>(4);
        let (cmd_tx, mut commands) = tokio::sync::mpsc::channel::<(String, glyph_protocol::playback::Command)>(16);
        tokio::spawn(async move {
            let (mut sink, mut stream) = ws.split();
            let every = Duration::from_millis(LIVE_PING_MS);
            let mut ping = tokio::time::interval(every);
            ping.tick().await;
            let mut heard = tokio::time::Instant::now();
            let _closed = loop {
                tokio::select! {
                    _ = tx.closed() => {
                        let _ = sink.send(Message::Close(None)).await;
                        return;
                    }
                    report = reports.recv() => {
                        let Some(state) = report else {
                            let _ = sink.send(Message::Close(None)).await;
                            return;
                        };
                        let text = serde_json::to_string(&Live::Report { state }).unwrap_or_default();
                        if sink.send(Message::Text(text.into())).await.is_err() {
                            break None;
                        }
                    }
                    cmd = commands.recv() => {
                        let Some((target, command)) = cmd else {
                            let _ = sink.send(Message::Close(None)).await;
                            return;
                        };
                        let text = serde_json::to_string(&Live::Send { target, command }).unwrap_or_default();
                        if sink.send(Message::Text(text.into())).await.is_err() {
                            break None;
                        }
                    }
                    _ = ping.tick() => {
                        // No answer to the last keepalives: the line is dead.
                        if heard.elapsed() > every * 2 + Duration::from_secs(10) {
                            break None;
                        }
                        if sink.send(Message::Text(LIVE_PING.into())).await.is_err() {
                            break None;
                        }
                    }
                    m = stream.next() => {
                        heard = tokio::time::Instant::now();
                        match m {
                            Some(Ok(Message::Text(t))) => {
                                // Older servers only send `wake`; unknown messages are skipped.
                                if let Ok(live) = serde_json::from_str::<Live>(t.as_str()) {
                                    if let Live::Receipt { receipt } = &live {
                                        deliver_playback_receipt(receipt.clone());
                                    }
                                    if tx.send(live).await.is_err() {
                                        return;
                                    }
                                }
                            }
                            Some(Ok(Message::Close(frame))) => break frame.map(|f| u16::from(f.code)),
                            Some(Ok(_)) => {}
                            Some(Err(_)) | None => break None,
                        }
                    }
                }
            };
            // Whatever waited while the line was down: ask once more.
            let _ = tx.send(Live::Wake).await;
        });
        Ok(PlaybackLive { events: rx, reports: report_tx, commands: cmd_tx })
    }

    /// `POST /v1/jam/{code}/state`: publishes the host's state.
    pub async fn jam_publish(&self, token: &str, state: &glyph_protocol::jam::State) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, &format!("/v1/jam/{}/state", state.code), token).json(state).send().await?).await?;
        Ok(())
    }

    /// `POST /v1/jam/{code}/now`: only the position moved (a few hundred
    /// bytes instead of the whole state). Older servers answer `not_found`.
    pub async fn jam_now(&self, token: &str, code: &str, now: &glyph_protocol::jam::Now) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, &format!("/v1/jam/{code}/now"), token).json(now).send().await?).await?;
        Ok(())
    }

    pub async fn jam_kick(&self, token: &str, code: &str, handle: &str) -> Result<()> {
        let body = glyph_protocol::jam::KickRequest { handle: handle.to_string() };
        Self::check(self.authed(reqwest::Method::POST, &format!("/v1/jam/{code}/kick"), token).json(&body).send().await?).await?;
        Ok(())
    }

    async fn json_of<T: serde::de::DeserializeOwned>(rb: reqwest::RequestBuilder) -> Result<T> {
        Ok(Self::check(rb.send().await?).await?.json().await?)
    }

    /// Sign-in calls ask again when the server is busy or the connection
    /// drops, with short waits because someone is looking at a spinner.
    /// `replay`: also when the request may have arrived (nothing is used up).
    async fn sign_in_json<T: serde::de::DeserializeOwned>(request: reqwest::RequestBuilder, replay: bool) -> Result<T> {
        const LONGEST_WAIT: Duration = Duration::from_secs(8);
        let request = request.timeout(Duration::from_secs(20));
        let mut attempt = 0;
        loop {
            let again = request.try_clone().context("sign-in request cannot be sent again")?;
            let error = match Self::json_of(again).await {
                Ok(value) => return Ok(value),
                Err(error) => error,
            };
            let arrived = error.downcast_ref::<reqwest::Error>().is_some_and(|e| !e.is_connect());
            match retry_delay(&error, attempt).filter(|wait| *wait <= LONGEST_WAIT && (replay || !arrived)) {
                Some(wait) => tokio::time::sleep(wait).await,
                None => return Err(error),
            }
            attempt += 1;
        }
    }

    pub async fn login_start(&self, device_name: &str, platform: &str, pake: Option<String>) -> Result<LoginStartResponse> {
        let body = LoginStartRequest { device_name: device_name.into(), platform: platform.into(), pake };
        Self::sign_in_json(self.post("/v1/account/login/start").json(&body), true).await
    }

    pub async fn login_poll(&self, login_id: &str, poll_secret: &str) -> Result<LoginPollResponse> {
        let body = LoginPollRequest { login_id: login_id.into(), poll_secret: poll_secret.into() };
        // The caller polls again; the server repeats an answer that got lost.
        Self::json_of(self.post("/v1/account/login/poll").timeout(Duration::from_secs(15)).json(&body)).await
    }

    pub async fn password_salt(&self, handle: &str) -> Result<PasswordSalt> {
        let h: String = handle.trim().trim_start_matches('@').chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        Self::sign_in_json(self.get(&format!("/v1/account/password/salt/{h}")), true).await
    }

    pub async fn password_register(&self, body: &PasswordRegisterRequest) -> Result<SignupResponse> {
        Self::json_of(self.post("/v1/account/password/register").json(body)).await
    }

    pub async fn password_login(&self, body: &PasswordLoginRequest) -> Result<glyph_protocol::Session> {
        Self::sign_in_json(self.post("/v1/account/password/login").json(body), false).await
    }

    /// `POST /v1/share` (signed in): stores a playlist code under the
    /// account and returns its short link. `cover` (sha256 of a picture sent
    /// with [`Self::upload_cover`]) and `color` (`#rrggbb`) style link cards.
    pub async fn share_playlist(&self, token: &str, code: &str, name: &str, songs: usize, kind: &str, cover: Option<&str>, color: Option<&str>) -> Result<String> {
        let body = serde_json::json!({ "code": code, "name": name, "songs": songs, "kind": kind, "cover": cover, "color": color });
        let value: serde_json::Value = Self::json_of(self.authed(reqwest::Method::POST, "/v1/share", token).json(&body)).await?;
        value["url"].as_str().map(str::to_string).ok_or_else(|| anyhow!("server sent no link"))
    }

    pub async fn set_password(&self, token: &str, body: &PasswordSetRequest) -> Result<Account> {
        Self::json_of(self.authed(reqwest::Method::PUT, "/v1/account/password", token).json(body)).await
    }

    pub async fn password_check(&self, token: &str, key: &str) -> Result<()> {
        let body = glyph_protocol::PasswordCheckRequest { key: key.into() };
        Self::json_of::<serde_json::Value>(self.authed(reqwest::Method::POST, "/v1/account/password/check", token).json(&body)).await.map(|_| ())
    }

    pub async fn passkey_link(&self, token: &str) -> Result<LinkStartResponse> {
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/account/passkey/link", token)).await
    }

    pub async fn refresh_session(&self, refresh_token: &str) -> Result<glyph_protocol::Session> {
        Self::json_of(self.post("/v1/account/token/refresh").timeout(Duration::from_secs(10)).json(&RefreshRequest { refresh_token: refresh_token.into() })).await
    }

    pub async fn handle_check(&self, handle: &str) -> Result<HandleCheck> {
        let h: String = handle.trim().trim_start_matches('@').chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        Self::json_of(self.get(&format!("/v1/account/handle/{h}"))).await
    }

    pub async fn account_get(&self, token: &str) -> Result<Account> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/account", token)).await
    }

    pub async fn account_patch(&self, token: &str, patch: &AccountPatch) -> Result<Account> {
        Self::json_of(self.authed(reqwest::Method::PATCH, "/v1/account", token).json(patch)).await
    }

    pub async fn account_delete(&self, token: &str, confirm_handle: &str) -> Result<()> {
        let body = DeleteAccountRequest { confirm_handle: confirm_handle.into() };
        Self::check(self.authed(reqwest::Method::DELETE, "/v1/account", token).json(&body).send().await?).await?;
        Ok(())
    }

    pub async fn new_recovery_code(&self, token: &str) -> Result<String> {
        let v: serde_json::Value = Self::json_of(self.authed(reqwest::Method::POST, "/v1/account/recovery_code", token)).await?;
        v["recovery_code"].as_str().map(str::to_string).context("missing recovery_code")
    }

    pub async fn approve_login(&self, token: &str, user_code: &str) -> Result<ApproveResponse> {
        let body = ApproveRequest { user_code: user_code.into() };
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/account/login/approve", token).json(&body)).await
    }

    pub async fn account_redeem(&self, token: &str, code: &str) -> Result<glyph_protocol::RedeemResponse> {
        let body = glyph_protocol::RedeemRequest { code: code.into() };
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/account/redeem", token).json(&body)).await
    }

    /// Space the account uses on the server: `{ used_bytes, limit_bytes }`.
    /// The server's admin API (`/admin/v1/<path>`) with an app sign-in; only
    /// accounts the owner made admins get in (others: 403 `not_admin`).
    pub async fn admin(&self, token: &str, method: reqwest::Method, path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value> {
        let rb = self.authed(method, &format!("/admin/v1/{path}"), token);
        let rb = match body {
            Some(b) => rb.json(&b),
            None => rb,
        };
        Self::json_of(rb).await
    }

    pub async fn account_storage(&self, token: &str) -> Result<serde_json::Value> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/account/storage", token)).await
    }

    pub async fn devices(&self, token: &str) -> Result<DevicesResponse> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/devices", token)).await
    }

    pub async fn playback_poll(&self, token: &str, state: &glyph_protocol::playback::State) -> Result<glyph_protocol::playback::Poll> {
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/devices/playback/poll", token).json(state)).await
    }

    pub async fn playback_command_fast(&self, token: &str, send: &glyph_protocol::playback::Send) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, "/v1/devices/playback/command", token).json(send).send().await?).await?;
        Ok(())
    }

    pub async fn playback_command(&self, token: &str, send: &glyph_protocol::playback::Send) -> Result<()> {
        let response: serde_json::Value = Self::json_of(self.authed(reqwest::Method::POST, "/v1/devices/playback/command?confirm=1", token).json(send)).await?;
        let id = response["id"].as_str().ok_or_else(|| anyhow!("Target did not confirm support for acknowledgements"))?.to_string();
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        {
            let mut map = receipt_waiters().lock().unwrap_or_else(|e| e.into_inner());
            map.insert(id.clone(), tx);
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(25);
        let result = loop {
            tokio::select! {
                pushed = &mut rx => {
                    if let Ok(receipt) = pushed {
                        if receipt.done {
                            break receipt.error.map_or(Ok(()), |e| Err(anyhow!(e)));
                        }
                    }
                }
                _ = tokio::time::sleep(Duration::from_millis(500)) => {
                    let receipt: glyph_protocol::playback::Receipt = Self::json_of(
                        self.authed(reqwest::Method::POST, "/v1/devices/playback/receipt", token)
                            .json(&glyph_protocol::playback::Receipt { id: id.clone(), ..Default::default() }),
                    )
                    .await?;
                    if receipt.done {
                        break receipt.error.map_or(Ok(()), |e| Err(anyhow!(e)));
                    }
                    if tokio::time::Instant::now() >= deadline {
                        break Err(anyhow!("Device did not confirm the command in time"));
                    }
                }
            }
        };
        receipt_waiters().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        result
    }

    pub async fn playback_ack(&self, token: &str, receipt: &glyph_protocol::playback::Receipt) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, "/v1/devices/playback/ack", token).json(receipt).send().await?).await?;
        Ok(())
    }

    pub async fn rename_device(&self, token: &str, id: &str, name: &str) -> Result<glyph_protocol::Device> {
        let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let body = glyph_protocol::DevicePatch { name: name.to_string() };
        Self::json_of(self.authed(reqwest::Method::PATCH, &format!("/v1/devices/{id}"), token).json(&body)).await
    }

    pub async fn remove_device(&self, token: &str, id: &str) -> Result<()> {
        let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        Self::check(self.authed(reqwest::Method::DELETE, &format!("/v1/devices/{id}"), token).send().await?).await?;
        Ok(())
    }

    pub async fn sign_out_device(&self, token: &str) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, "/v1/devices/self/signout", token).send().await?).await?;
        Ok(())
    }

    pub async fn sign_out_all_devices(&self, token: &str) -> Result<()> {
        Self::check(self.authed(reqwest::Method::POST, "/v1/devices/all/signout", token).send().await?).await?;
        Ok(())
    }

    pub async fn sync_push(&self, token: &str, items: Vec<SyncItem>) -> Result<SyncPushResponse> {
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/sync/push", token).json(&SyncPushRequest { items })).await
    }

    pub async fn sync_pull(&self, token: &str, since: u64) -> Result<SyncPullResponse> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/sync/pull", token).query(&[("since", since)])).await
    }

    /// `PUT /v1/share/match`: a link to a Taste Match picture (PNG).
    pub async fn share_match(&self, token: &str, with: &str, score: u32, png: Vec<u8>) -> Result<String> {
        let req = self.authed(reqwest::Method::PUT, "/v1/share/match", token).query(&[("with", with), ("score", &score.to_string())]);
        let value: serde_json::Value = Self::json_of(req.header("content-type", "image/png").body(png)).await?;
        value["url"].as_str().map(str::to_string).ok_or_else(|| anyhow!("server sent no link"))
    }

    pub async fn upload_cover(&self, token: &str, sha256: &str, bytes: Vec<u8>) -> Result<()> {
        Self::check(self.authed(reqwest::Method::PUT, &format!("/v1/sync/covers/{sha256}"), token).body(bytes).send().await?).await?;
        Ok(())
    }

    pub async fn download_cover(&self, token: &str, sha256: &str) -> Result<Vec<u8>> {
        let resp = Self::check(self.authed(reqwest::Method::GET, &format!("/v1/sync/covers/{sha256}"), token).send().await?).await?;
        Ok(resp.bytes().await?.to_vec())
    }

    pub async fn upload_background(&self, token: &str, name: &str, bytes: Vec<u8>) -> Result<()> {
        Self::check(self.authed(reqwest::Method::PUT, &format!("/v1/sync/backgrounds/{name}"), token).body(bytes).send().await?).await?;
        Ok(())
    }

    pub async fn download_background(&self, token: &str, name: &str) -> Result<Vec<u8>> {
        let resp = Self::check(self.authed(reqwest::Method::GET, &format!("/v1/sync/backgrounds/{name}"), token).send().await?).await?;
        Ok(resp.bytes().await?.to_vec())
    }

    pub async fn delete_background(&self, token: &str, name: &str) -> Result<()> {
        Self::check(self.authed(reqwest::Method::DELETE, &format!("/v1/sync/backgrounds/{name}"), token).send().await?).await?;
        Ok(())
    }

    // ---------------------------------------------------------- profiles

    pub async fn profile_settings(&self, token: &str) -> Result<ProfileSettings> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/profile", token)).await
    }

    pub async fn profile_patch(&self, token: &str, patch: &ProfilePatch) -> Result<ProfileSettings> {
        Self::json_of(self.authed(reqwest::Method::PATCH, "/v1/profile", token).json(patch)).await
    }

    /// `banner`: the banner instead of the picture; `None` removes it.
    pub async fn profile_image(&self, token: &str, banner: bool, bytes: Option<Vec<u8>>) -> Result<ProfileSettings> {
        let path = if banner { "/v1/profile/banner" } else { "/v1/profile/avatar" };
        let req = match bytes {
            Some(b) => self.authed(reqwest::Method::PUT, path, token).body(b),
            None => self.authed(reqwest::Method::DELETE, path, token),
        };
        Self::json_of(req).await
    }

    pub async fn profile_recent(&self, token: &str, tracks: Vec<Track>) -> Result<()> {
        Self::check(self.authed(reqwest::Method::PUT, "/v1/profile/recent", token).json(&ProfileRecent { tracks }).send().await?).await?;
        Ok(())
    }

    /// Most played songs. A server without this (older) answers 404: no
    /// error then, so the app does not send them again and again.
    pub async fn profile_top(&self, token: &str, top: glyph_protocol::ProfileTop) -> Result<()> {
        let sent = self.authed(reqwest::Method::PUT, "/v1/profile/top", token).json(&top).send().await?;
        if sent.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(());
        }
        Self::check(sent).await?;
        Ok(())
    }

    /// Top artist names. An older server answers 404: no error.
    pub async fn profile_artists(&self, token: &str, names: Vec<String>) -> Result<()> {
        let sent = self.authed(reqwest::Method::PUT, "/v1/profile/artists", token).json(&ProfileArtists { names }).send().await?;
        if sent.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(());
        }
        Self::check(sent).await?;
        Ok(())
    }

    /// The song playing now (`None`: stopped). An older server answers 404: no error.
    pub async fn profile_now(&self, token: &str, track: Option<Track>) -> Result<()> {
        let sent = self.authed(reqwest::Method::PUT, "/v1/profile/now", token).json(&ProfileNow { track }).send().await?;
        if sent.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(());
        }
        Self::check(sent).await?;
        Ok(())
    }

    pub async fn profile_block(&self, token: &str, handle: &str, on: bool) -> Result<()> {
        let m = if on { reqwest::Method::PUT } else { reqwest::Method::DELETE };
        let _: serde_json::Value = Self::json_of(self.authed(m, &format!("/v1/profiles/{}/block", clean_handle(handle)), token)).await?;
        Ok(())
    }

    pub async fn profile_discover(&self, token: &str, targets: &serde_json::Value) -> Result<serde_json::Value> {
        Self::json_of(self.authed(reqwest::Method::POST, "/v1/profile/discover", token).json(targets)).await
    }

    pub async fn profile_activity(&self, token: &str) -> Result<serde_json::Value> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/profile/activity", token)).await
    }

    pub async fn follow_requests(&self, token: &str) -> Result<FollowRequests> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/profile/requests", token)).await
    }

    /// Accepts (`true`) or declines someone's request to follow me.
    pub async fn follow_request_answer(&self, token: &str, handle: &str, accept: bool) -> Result<()> {
        let m = if accept { reqwest::Method::PUT } else { reqwest::Method::DELETE };
        let _: serde_json::Value = Self::json_of(self.authed(m, &format!("/v1/profile/requests/{}", clean_handle(handle)), token)).await?;
        Ok(())
    }

    pub async fn profile_follow(&self, token: &str, handle: &str, on: bool) -> Result<ProfileFollow> {
        let m = if on { reqwest::Method::PUT } else { reqwest::Method::DELETE };
        Self::json_of(self.authed(m, &format!("/v1/profiles/{}/follow", clean_handle(handle)), token)).await
    }

    fn profile_get(&self, path: &str, token: Option<&str>) -> reqwest::RequestBuilder {
        let req = self.get(path);
        match token {
            Some(token) => req.bearer_auth(token),
            None => req,
        }
    }

    pub async fn profile(&self, token: Option<&str>, handle: &str) -> Result<PublicProfile> {
        Self::json_of(self.profile_get(&format!("/v1/profiles/{}", clean_handle(handle)), token)).await
    }

    pub async fn profile_playlist(&self, token: Option<&str>, handle: &str, id: &str) -> Result<ProfilePlaylistSongs> {
        let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        let mut list: ProfilePlaylistSongs = Self::json_of(self.profile_get(&format!("/v1/profiles/{}/playlists/{id}", clean_handle(handle)), token)).await?;
        // Another account's playlist: its tracks are claims.
        list.tracks.iter_mut().for_each(Track::sanitize);
        Ok(list)
    }

    /// A website's small icon, fetched and cleaned by the server
    /// (`GET /v1/favicon?host=`). `None`: the site has none (or an older server).
    pub async fn favicon(&self, token: &str, host: &str) -> Result<Option<Vec<u8>>> {
        let host: String = host.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect();
        let sent = self.authed(reqwest::Method::GET, &format!("/v1/favicon?host={host}"), token).send().await?;
        if sent.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let resp = Self::check(sent).await?;
        Ok(Some(resp.bytes().await?.to_vec()))
    }

    pub async fn profile_image_bytes(&self, token: Option<&str>, handle: &str, sha256: &str) -> Result<Vec<u8>> {
        anyhow::ensure!(crate::sync::valid_image_digest(sha256), "invalid image digest");
        let resp = Self::check(self.profile_get(&format!("/v1/profiles/{}/images/{sha256}", clean_handle(handle)), token).send().await?).await?;
        let mut stream = resp.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            anyhow::ensure!(bytes.len() + chunk.len() <= 4 * 1024 * 1024, "profile image too large");
            bytes.extend_from_slice(&chunk);
        }
        anyhow::ensure!(crate::plugins::sha256_hex(&bytes) == sha256, "profile image digest mismatch");
        Ok(bytes)
    }

    // ---------------------------------------------------------- shared playlists

    fn collab_path(handle: &str, id: &str) -> String {
        format!("/v1/collab/{}/{}", clean_handle(handle), clean_id(id))
    }

    /// `GET /v1/collab`: playlists I joined, invites to me, my shared playlists.
    pub async fn collab_list(&self, token: &str) -> Result<CollabList> {
        Self::json_of(self.authed(reqwest::Method::GET, "/v1/collab", token)).await
    }

    /// `GET /v1/collab/{handle}/{id}` (owner or member).
    pub async fn collab_get(&self, token: &str, handle: &str, id: &str) -> Result<CollabPlaylist> {
        let mut p: CollabPlaylist = Self::json_of(self.authed(reqwest::Method::GET, &Self::collab_path(handle, id), token)).await?;
        p.tracks.iter_mut().for_each(Track::sanitize);
        Ok(p)
    }

    /// `POST /v1/collab/{handle}/{id}/edit`: add songs and/or remove track ids.
    pub async fn collab_edit(&self, token: &str, handle: &str, id: &str, edit: &CollabEdit) -> Result<CollabPlaylist> {
        let path = format!("{}/edit", Self::collab_path(handle, id));
        let mut p: CollabPlaylist = Self::json_of(self.authed(reqwest::Method::POST, &path, token).json(edit)).await?;
        p.tracks.iter_mut().for_each(Track::sanitize);
        Ok(p)
    }

    /// `POST /v1/collab/{handle}/{id}/invite`: with `invitee` a direct invite
    /// (answer `{}`), else the open link (created if missing).
    pub async fn collab_invite(&self, token: &str, handle: &str, id: &str, invitee: Option<&str>, name: Option<&str>) -> Result<CollabInviteLink> {
        let path = format!("{}/invite", Self::collab_path(handle, id));
        let mut body = serde_json::json!({});
        if let Some(h) = invitee { body["handle"] = serde_json::json!(clean_handle(h)); }
        if let Some(n) = name { body["name"] = serde_json::json!(n); }
        Self::json_of(self.authed(reqwest::Method::POST, &path, token).json(&body)).await
    }

    /// `DELETE /v1/collab/{handle}/{id}/invite`: revokes the open link.
    pub async fn collab_revoke_link(&self, token: &str, handle: &str, id: &str) -> Result<()> {
        let path = format!("{}/invite", Self::collab_path(handle, id));
        Self::check(self.authed(reqwest::Method::DELETE, &path, token).send().await?).await?;
        Ok(())
    }

    /// `DELETE /v1/collab/{handle}/{id}/members/{member}`: remove a member, or leave (own handle).
    pub async fn collab_remove_member(&self, token: &str, handle: &str, id: &str, member: &str) -> Result<()> {
        let path = format!("{}/members/{}", Self::collab_path(handle, id), clean_handle(member));
        Self::check(self.authed(reqwest::Method::DELETE, &path, token).send().await?).await?;
        Ok(())
    }

    /// `GET /v1/collab/invites/{code}`
    pub async fn collab_invite_info(&self, token: &str, code: &str) -> Result<InviteInfo> {
        Self::json_of(self.authed(reqwest::Method::GET, &format!("/v1/collab/invites/{}", clean_id(code)), token)).await
    }

    /// `POST /v1/collab/invites/{code}`: accept.
    pub async fn collab_accept(&self, token: &str, code: &str) -> Result<CollabSummary> {
        Self::json_of(self.authed(reqwest::Method::POST, &format!("/v1/collab/invites/{}", clean_id(code)), token)).await
    }

    /// `DELETE /v1/collab/invites/{code}`: decline (invitee) or revoke (owner).
    pub async fn collab_decline(&self, token: &str, code: &str) -> Result<()> {
        Self::check(self.authed(reqwest::Method::DELETE, &format!("/v1/collab/invites/{}", clean_id(code)), token).send().await?).await?;
        Ok(())
    }

    pub async fn deezer_playlists(&self, query: &str) -> Result<serde_json::Value> {
        let req = self.member_request(self.get("/v1/search/playlists")).await
            .query(&[("q", query)]).timeout(Duration::from_secs(8));
        Ok(Self::check(req.send().await?).await?.json().await?)
    }

    /// `GET /v1/playlists/search?q=`: playlists on public profiles.
    pub async fn playlist_search(&self, token: Option<&str>, q: &str) -> Result<PublicSearch> {
        let q: String = q.trim().chars().take(100).collect();
        Self::json_of(self.profile_get("/v1/playlists/search", token).query(&[("q", q)])).await
    }

    /// The server's cached copy of a cover image (allow-listed hosts only).
    pub fn cached_cover_url(&self, url: &str) -> Option<String> {
        use sha2::Digest;
        if !cover_cache_allowed(url) {
            return None;
        }
        let name: String = sha2::Sha256::digest(url.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        reqwest::Url::parse_with_params(&self.url(&format!("/v1/covers/{name}")), &[("u", url)]).ok().map(String::from)
    }
}

/// `@Name` -> `name`, only the characters a handle can have.
fn clean_id(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect()
}

fn clean_handle(h: &str) -> String {
    h.trim().trim_start_matches('@').chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>().to_ascii_lowercase()
}

/// HTTP status and API code of a failed server call, if it was one.
pub fn server_error(e: &anyhow::Error) -> Option<(u16, &str)> {
    e.downcast_ref::<ServerError>().map(|s| (s.status, s.code.as_str()))
}

/// Nothing answered: no connection, or no answer in time.
fn nothing_answered(error: &anyhow::Error) -> bool {
    error.downcast_ref::<reqwest::Error>().is_some_and(|e| e.is_connect() || e.is_timeout())
}

fn retry_delay(error: &anyhow::Error, attempt: u32) -> Option<Duration> {
    if attempt >= 2 { return None; }
    let fallback = 1 << attempt;
    if let Some(error) = error.downcast_ref::<ServerError>() {
        // Never retry an active abuse block, ban or daily quota, retrying
        // only wastes time and can accumulate extra hits.
        if matches!(error.code.as_str(), "temporarily_blocked" | "banned" | "youtube_daily_limit" | crate::outage::EDGE_DAILY_LIMIT) {
            return None;
        }
        if error.status != 429 && !(500..=599).contains(&error.status) { return None; }
        // Long quotas belong to a later user action. A capped sleep would
        // send another request before the server allows it.
        let secs = error.retry_after_s.unwrap_or(if error.status == 429 { 5 * fallback } else { fallback });
        return (secs <= 120).then(|| Duration::from_secs(secs.max(1)));
    }
    error.downcast_ref::<reqwest::Error>()
        .filter(|e| e.is_timeout() || e.is_connect() || e.is_body() || e.is_decode())
        .map(|_| Duration::from_secs(fallback))
}

#[cfg(test)]
mod account_tests {
    use super::*;

    #[test]
    fn retry_delay_and_cover_cache_urls() {
        let error = |status, code: &str, retry_after_s| {
            let error_code = glyph_errors::from_api_error(status, code, None).into_owned();
            anyhow::Error::new(ServerError { status, retry_after_s, code: code.into(), error_code, message: String::new() })
        };
        for status in [400, 401, 403, 404, 409] { assert_eq!(retry_delay(&error(status, "", None), 0), None); }
        for code in ["temporarily_blocked", "banned", "youtube_daily_limit", crate::outage::EDGE_DAILY_LIMIT] {
            assert_eq!(retry_delay(&error(429, code, Some(60)), 0), None, "{code} must never be retried");
        }
        assert_eq!(retry_delay(&error(503, "", None), 0), Some(Duration::from_secs(1)));
        assert_eq!(retry_delay(&error(503, "", None), 1), Some(Duration::from_secs(2)));
        assert_eq!(retry_delay(&error(429, "rate_limited", Some(12)), 0), Some(Duration::from_secs(12)));
        assert_eq!(retry_delay(&error(429, "rate_limited", Some(u64::MAX)), 0), None);
        assert_eq!(retry_delay(&error(503, "", None), 2), None);

        let c = ServerClient::new("https://srv.example", reqwest::Client::new(), "id".into());
        let u = c.cached_cover_url("https://i.ytimg.com/vi/x/hq.jpg").unwrap();
        assert!(u.starts_with("https://srv.example/v1/covers/"));
        assert!(u.contains("u=https%3A%2F%2Fi.ytimg.com"));
        assert_eq!(c.cached_cover_url("https://example.com/x.jpg"), None);
    }

    #[tokio::test]
    async fn server_import_recovers_from_429_halts_on_block_and_retries_cut_json() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let page1_hits = std::sync::Arc::new(AtomicUsize::new(0));
        let p1 = page1_hits.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut req = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = stream.read(&mut buf).unwrap();
                    if n == 0 { break; }
                    req.extend_from_slice(&buf[..n]);
                    if let Some(end) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                        let hdr = String::from_utf8_lossy(&req[..end]).to_ascii_lowercase();
                        let len = hdr.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
                        if req.len() >= end + 4 + len { break; }
                    }
                }
                let body_start = req.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                let v: serde_json::Value = serde_json::from_slice(&req[body_start..]).unwrap();
                let offset = v["offset"].as_u64().unwrap() as usize;
                if offset == 100 && p1.fetch_add(1, Ordering::SeqCst) == 0 {
                    let err = r#"{"code":"rate_limited","message":"slow down","retry_after_s":1}"#;
                    let hdr = format!("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", err.len());
                    stream.write_all(hdr.as_bytes()).unwrap();
                    stream.write_all(err.as_bytes()).unwrap();
                    continue;
                }
                let tracks: Vec<serde_json::Value> = (offset..offset + 100)
                    .map(|i| serde_json::json!({ "id": format!("s{i}"), "source": "spotify", "title": format!("Song {i}"), "artist": "Artist" }))
                    .collect();
                let next = (offset + 100 < 300).then_some(offset + 100);
                let resp = serde_json::json!({ "name": "Rate Limited 300", "source": "spotify", "tracks": tracks, "next_offset": next, "total": 300 }).to_string();
                let hdr = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", resp.len());
                stream.write_all(hdr.as_bytes()).unwrap();
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });
        let client = ServerClient::new(&format!("http://{addr}"), reqwest::Client::new(), "test-429".into());
        let imported = client.import_with_options("https://open.spotify.com/playlist/rl300", None, None).await.unwrap();
        server.join().unwrap();
        assert_eq!(imported.tracks.len(), 300);
        assert_eq!((imported.tracks[0].title.as_str(), imported.tracks[299].title.as_str()), ("Song 0", "Song 299"));
        assert!(!client.is_import_blocked());

        let listener2 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let hits = std::sync::Arc::new(AtomicUsize::new(0));
        let hits_srv = hits.clone();
        let server2 = std::thread::spawn(move || {
            let (mut stream, _) = listener2.accept().unwrap();
            let mut req = [0u8; 4096];
            let _ = stream.read(&mut req);
            hits_srv.fetch_add(1, Ordering::SeqCst);
            let err = r#"{"code":"temporarily_blocked","message":"abuse block","retry_after_s":900}"#;
            let hdr = format!("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 900\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", err.len());
            stream.write_all(hdr.as_bytes()).unwrap();
            stream.write_all(err.as_bytes()).unwrap();
        });
        let client2 = ServerClient::new(&format!("http://{addr2}"), reqwest::Client::new(), "test-block".into());
        assert!(client2.import_with_options("https://open.spotify.com/playlist/blocked", None, None).await.is_err());
        server2.join().unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1, "temporarily_blocked must never be retried");
        assert!(client2.is_import_blocked());
        let blocked = client2.wait_import_pause(None).await.unwrap_err();
        assert_eq!(server_error(&blocked), Some((429, "temporarily_blocked")));
        client.note_import_rate_limit(&ServerError {
            status: 429, code: "rate_limited".into(), message: String::new(),
            error_code: String::new(), retry_after_s: Some(600),
        }.into());
        let paused = tokio::time::timeout(Duration::from_secs(1), client.wait_import_pause(None)).await.unwrap();
        assert_eq!(server_error(&paused.unwrap_err()), Some((429, "rate_limited")));

        let listener3 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr3 = listener3.local_addr().unwrap();
        let thread3 = std::thread::spawn(move || {
            for response in [
                "HTTP/1.1 200 OK\r\nContent-Length: 99\r\nConnection: close\r\n\r\n{",
                "HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
            ] {
                let (mut stream, _) = listener3.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        let request = reqwest::Client::new().post(format!("http://{addr3}")).json(&serde_json::json!({"offset":100})).timeout(Duration::from_secs(3));
        let result: serde_json::Value = ServerClient::read_json_with_retry(request).await.unwrap();
        thread3.join().unwrap();
        assert_eq!(result["ok"], true);
    }
}

#[cfg(test)]
mod access_tests {
    use super::*;
    #[test]
    fn auth_headers_are_unique_scoped_and_sensitive() {
        let _env = crate::paths::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = "https://header-regression.invalid";
        crate::account::with_test_access(base, "test-token", || {
            let duplicate = reqwest::Client::new().get(base).bearer_auth("test-token")
                .bearer_auth("test-token").build().unwrap();
            assert_eq!(duplicate.headers().get_all(reqwest::header::AUTHORIZATION).iter().count(), 2);
            let c = ServerClient::new(base, reqwest::Client::new(), "install".into());
            let account = c.authed(reqwest::Method::GET, "/v1/devices", "test-token").build().unwrap();
            let search = futures::executor::block_on(c.member_request(c.get("/v1/search"))).build().unwrap();
            let media_url = format!("{base}/v1/audio/youtube/test");
            let media = c.authorize_url(reqwest::Client::new().get(&media_url), &media_url).build().unwrap();
            let head = c.authorize_url(reqwest::Client::new().head(&media_url).header("if-none-match", "revision-1"), &media_url).build().unwrap();
            assert_eq!(head.method(), reqwest::Method::HEAD);
            assert_eq!(head.headers()["if-none-match"], "revision-1");
            for request in [account, search, media] {
                assert_eq!(request.headers().get_all(reqwest::header::AUTHORIZATION).iter().count(), 1);
                assert_eq!(request.headers()[reqwest::header::AUTHORIZATION], "Bearer test-token");
            }
        });

        let c = ServerClient::new("https://private.example", reqwest::Client::new(), "install".into()).with_bearer(Some("secret-server-bearer-with-at-least-32-characters".into())).unwrap();
        let request = c.authed(reqwest::Method::GET, "/v1/profile", "account-access").build().unwrap();
        assert_eq!(request.headers()[reqwest::header::AUTHORIZATION], "Bearer account-access");
        let value = &request.headers()[crate::server_access::HEADER];
        assert!(value.is_sensitive());
        assert!(!format!("{request:?}").contains("secret-server-bearer"));
        let outside = "https://private.example.evil/v1/audio/x";
        let request = c.authorize_url(reqwest::Client::new().get(outside), outside).build().unwrap();
        assert!(request.headers().get(crate::server_access::HEADER).is_none());
        assert!(ServerClient::new("http://private.example", reqwest::Client::new(), String::new()).with_bearer(Some("secret".into())).is_err());
    }
}

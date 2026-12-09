//! Shared Discord Rich Presence formatting, local-only token storage, and
//! Discord Gateway WebSocket client (used on mobile when Direct mode is chosen).
//!
//! Desktop uses local IPC pipes (`glyph-tauri/src/discord.rs`) with the same
//! activity formatting helpers. Mobile defaults to Desktop Relay (the running
//! Glyph Desktop app pushes mobile playback to local Discord IPC), and
//! optionally connects directly to Discord's Gateway using a token stored
//! strictly on the device (never in `config.toml`, never synced or exported).

use futures::{SinkExt, StreamExt};
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// Discord application whose name and assets the presence shows (created in
/// the Discord Developer Portal as "Glyph"). Users can override it under
/// Settings > Integrations, with `GLYPH_DISCORD_CLIENT_ID`, or via
/// `[integrations] discord_client_id` in the config.
pub const APP_ID: &str = "1561796441783935017";

/// Discord cuts "details" and "state" to 128 characters each.
const MAX_TEXT: usize = 128;
/// Discord accepts button URLs up to 512 bytes.
const MAX_URL: usize = 512;
const GATEWAY_URL: &str = "wss://gateway.discord.gg/?v=10&encoding=json";
const MAX_ASSET_CACHE: usize = 64;

fn download_url() -> String {
    glyph_protocol::service::url("/download")
}

fn web_url() -> String {
    glyph_protocol::service::url("/web/")
}

fn web_search_prefix() -> String {
    glyph_protocol::service::url("/web/search?q=")
}

/// The client ID to use: `GLYPH_DISCORD_CLIENT_ID`, else the settings, else
/// the ID built into this build. `None`: the presence cannot be shown.
pub fn client_id(config: &crate::Config) -> Option<String> {
    if let Ok(v) = std::env::var("GLYPH_DISCORD_CLIENT_ID") {
        let v = v.trim();
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    let from_config = config.integrations.discord_client_id.trim();
    if !from_config.is_empty() {
        return Some(from_config.to_string());
    }
    (!APP_ID.is_empty()).then(|| APP_ID.to_string())
}

/// Active Jam details for Discord Rich Presence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Party {
    pub id: String,
    pub members: usize,
    pub max: usize,
    /// Public join link (`https://...`), only set when the user opted in to
    /// sharing the Jam join button on Discord.
    pub join_url: Option<String>,
}

/// Builds the Discord activity JSON for local desktop IPC (`SET_ACTIVITY`).
/// Timestamps are Unix seconds; `large_image` uses the direct `https://` cover URL.
pub fn build_ipc_activity(
    track: &Track,
    playing: bool,
    position: Duration,
    party: Option<&Party>,
) -> Value {
    let state = state_text(track, party);
    let mut act = json!({
        "details": clip(&track.title),
        "state": clip(&state),
        // 2 = "Listening to", the fitting line for a music player.
        "type": 2,
    });
    if playing {
        let position = clamp_position(track, position);
        let start = unix_now_secs().saturating_sub(position.as_secs());
        let mut ts = json!({ "start": start });
        if let Some(ms) = track.duration_ms.filter(|ms| *ms > 0) {
            ts["end"] = json!(start + ms / 1000);
        }
        act["timestamps"] = ts;
    }
    // Discord desktop proxies https cover URLs; local cache paths never leave the device.
    if let Some(url) = track.cover_url.as_deref().filter(|u| u.starts_with("https://")) {
        let label = track.album.clone().unwrap_or_else(|| track.artist.clone());
        act["assets"] = json!({ "large_image": url, "large_text": clip(&label) });
    }
    if let Some(p) = party {
        act["party"] = json!({ "id": p.id, "size": [p.members, p.max] });
    }
    let (primary_label, primary_url) = primary_button(track, party);
    act["buttons"] = json!([
        { "label": primary_label, "url": primary_url },
        { "label": "Download Glyph", "url": download_url() },
    ]);
    act
}

/// Builds the Discord activity JSON for Gateway Opcode 3 (`Presence Update`).
/// Timestamps are Unix milliseconds; `large_image` should be a `mp:external/...`
/// proxy path resolved via Discord's external-assets endpoint.
pub fn build_gateway_activity(
    client_id: &str,
    track: &Track,
    playing: bool,
    position: Duration,
    party: Option<&Party>,
    large_image: Option<&str>,
) -> Value {
    let state = state_text(track, party);
    let mut act = json!({
        "name": "Glyph",
        "application_id": client_id,
        "type": 2,
        "details": clip(&track.title),
        "state": clip(&state),
    });
    if playing {
        let position = clamp_position(track, position);
        let start = unix_now_ms().saturating_sub(position.as_millis() as u64);
        let mut ts = json!({ "start": start });
        if let Some(ms) = track.duration_ms.filter(|ms| *ms > 0) {
            ts["end"] = json!(start + ms);
        }
        act["timestamps"] = ts;
    }
    if let Some(img) = large_image.filter(|s| !s.is_empty()) {
        let label = track.album.clone().unwrap_or_else(|| track.artist.clone());
        act["assets"] = json!({ "large_image": img, "large_text": clip(&label) });
    }
    if let Some(p) = party {
        act["party"] = json!({ "id": p.id, "size": [p.members, p.max] });
    }
    let (primary_label, primary_url) = primary_button(track, party);
    act["buttons"] = json!([primary_label, "Download Glyph"]);
    act["metadata"] = json!({ "button_urls": [primary_url, download_url()] });
    act
}

fn clamp_position(track: &Track, position: Duration) -> Duration {
    match track.duration_ms {
        Some(ms) if ms > 0 => position.min(Duration::from_millis(ms)),
        _ => position,
    }
}

fn state_text(track: &Track, party: Option<&Party>) -> String {
    if party.is_some() {
        let artist = track.artist.trim();
        if artist.is_empty() {
            "In a Jam".to_string()
        } else {
            format!("{artist} · In a Jam")
        }
    } else {
        match track.album.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
            Some(album) => format!("{} · {}", track.artist, album),
            None => track.artist.clone(),
        }
    }
}

fn primary_button(track: &Track, party: Option<&Party>) -> (&'static str, String) {
    match party.and_then(|p| p.join_url.as_deref()).and_then(valid_https_url) {
        Some(url) => ("Join Jam", url.to_string()),
        None => ("Listen on Glyph", listen_url(track)),
    }
}

fn valid_https_url(url: &str) -> Option<&str> {
    let u = url.trim();
    (u.starts_with("https://") && u.len() <= MAX_URL && !u.chars().any(char::is_control)).then_some(u)
}

fn listen_url(track: &Track) -> String {
    let artist = track.artist.trim();
    let title = track.title.trim();
    let query = match (artist.is_empty(), title.is_empty()) {
        (false, false) => format!("{artist} {title}"),
        (false, true) => artist.to_string(),
        (true, false) => title.to_string(),
        (true, true) => return web_url(),
    };
    let encoded = percent_encode(&query);
    let prefix = web_search_prefix();
    if prefix.len() + encoded.len() > MAX_URL {
        return web_url();
    }
    format!("{prefix}{encoded}")
}

fn percent_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

/// Discord shows at most [`MAX_TEXT`] characters per line.
pub fn clip(s: &str) -> String {
    if s.chars().count() <= MAX_TEXT {
        return s.to_string();
    }
    let mut out: String = s.chars().take(MAX_TEXT - 1).collect();
    out.push('…');
    out
}

fn unix_now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn unix_now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Local-only Discord token storage (never synced, never exported)
// ---------------------------------------------------------------------------

fn token_path() -> PathBuf {
    crate::paths::data_dir().join("discord_token")
}

/// Normalises a user-supplied Discord token (trims whitespace, strips
/// surrounding quotes from DevTools / localStorage copies, rejects newlines).
pub fn clean_token(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if s.is_empty() || s.len() > 512 || s.chars().any(char::is_control) {
        return None;
    }
    Some(s.to_string())
}

pub fn load_token() -> Option<String> {
    let raw = std::fs::read_to_string(token_path()).ok()?;
    clean_token(&raw)
}

pub fn has_token() -> bool {
    load_token().is_some()
}

pub fn save_token(raw: &str) -> anyhow::Result<()> {
    let tok = clean_token(raw).ok_or_else(|| anyhow::anyhow!("Invalid Discord token"))?;
    let path = token_path();
    crate::paths::write_atomic(&path, tok.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn clear_token() -> anyhow::Result<()> {
    let path = token_path();
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

// ---------------------------------------------------------------------------
// Discord Gateway WebSocket client (for Direct mode on mobile)
// ---------------------------------------------------------------------------

/// Live status of the direct Discord Gateway connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayStatus {
    /// `"disconnected"` | `"connecting"` | `"connected"` | `"auth_failed"`
    pub state: &'static str,
    pub username: Option<String>,
    pub error: Option<String>,
}

impl Default for GatewayStatus {
    fn default() -> Self {
        Self { state: "disconnected", username: None, error: None }
    }
}

enum GatewayMsg {
    Now { track: Option<Track>, playing: bool, position: Duration },
    Party(Option<Party>),
    Quit,
}

/// Handle to the background Discord Gateway task. Dropping it clears presence
/// and closes the WebSocket.
pub struct DiscordGateway {
    tx: mpsc::UnboundedSender<GatewayMsg>,
    status: Arc<Mutex<GatewayStatus>>,
}

impl DiscordGateway {
    pub fn new(rt: &tokio::runtime::Handle, client_id: String, token: String) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let status = Arc::new(Mutex::new(GatewayStatus {
            state: "connecting",
            username: None,
            error: None,
        }));
        let st = status.clone();
        rt.spawn(async move {
            gateway_worker(client_id, token, rx, st).await;
        });
        Self { tx, status }
    }

    pub fn set(&self, track: Option<&Track>, playing: bool, position: Duration) {
        let _ = self.tx.send(GatewayMsg::Now {
            track: track.cloned(),
            playing,
            position,
        });
    }

    pub fn set_party(&self, party: Option<Party>) {
        let _ = self.tx.send(GatewayMsg::Party(party));
    }

    pub fn status(&self) -> GatewayStatus {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for DiscordGateway {
    fn drop(&mut self) {
        let _ = self.tx.send(GatewayMsg::Quit);
    }
}

struct NowState {
    track: Option<Track>,
    playing: bool,
    position: Duration,
    captured: Instant,
}

fn set_status(status: &Arc<Mutex<GatewayStatus>>, state: &'static str, username: Option<String>, error: Option<String>) {
    let mut g = status.lock().unwrap_or_else(|e| e.into_inner());
    g.state = state;
    if username.is_some() {
        g.username = username;
    } else if state == "auth_failed" || state == "disconnected" {
        g.username = None;
    }
    g.error = error;
}

/// Resolves an `https://` cover URL to a Discord `mp:external/...` asset path
/// via Discord's external-assets proxy API, caching results in memory.
async fn resolve_external_asset(
    http: &reqwest::Client,
    client_id: &str,
    token: &str,
    cover_url: &str,
    cache: &mut HashMap<String, Option<String>>,
) -> Option<String> {
    if !cover_url.starts_with("https://") {
        return None;
    }
    if let Some(cached) = cache.get(cover_url) {
        return cached.clone();
    }
    let endpoint = format!("https://discord.com/api/v9/applications/{client_id}/external-assets");
    let resp = http
        .post(&endpoint)
        .header("Authorization", token)
        .json(&json!({ "urls": [cover_url] }))
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?;
    let resolved = if resp.status().is_success() {
        resp.json::<Value>()
            .await
            .ok()
            .and_then(|v| v.as_array().and_then(|arr| arr.first()).cloned())
            .and_then(|item| item.get("external_asset_path").and_then(Value::as_str).map(|p| format!("mp:{p}")))
    } else {
        None
    };
    if cache.len() >= MAX_ASSET_CACHE {
        cache.clear();
    }
    cache.insert(cover_url.to_string(), resolved.clone());
    resolved
}

async fn presence_payload(
    http: &reqwest::Client,
    client_id: &str,
    token: &str,
    now: Option<&NowState>,
    party: Option<&Party>,
    asset_cache: &mut HashMap<String, Option<String>>,
) -> Value {
    let activities = match now.and_then(|n| n.track.as_ref().map(|t| (t, n))) {
        Some((track, n)) => {
            let pos = if n.playing { n.position + n.captured.elapsed() } else { n.position };
            let large_image = match track.cover_url.as_deref() {
                Some(url) => resolve_external_asset(http, client_id, token, url, asset_cache).await,
                None => None,
            };
            vec![build_gateway_activity(
                client_id,
                track,
                n.playing,
                pos,
                party,
                large_image.as_deref(),
            )]
        }
        None => Vec::new(),
    };
    json!({
        "op": 3,
        "d": {
            "since": 0,
            "activities": activities,
            "status": "online",
            "afk": false
        }
    })
}

async fn gateway_worker(
    client_id: String,
    token: String,
    mut rx: mpsc::UnboundedReceiver<GatewayMsg>,
    status: Arc<Mutex<GatewayStatus>>,
) {
    let http = reqwest::Client::new();
    let mut now: Option<NowState> = None;
    let mut party: Option<Party> = None;
    let mut asset_cache: HashMap<String, Option<String>> = HashMap::new();
    let mut backoff_secs: u64 = 3;

    loop {
        set_status(&status, "connecting", None, None);

        let connect_res = tokio::time::timeout(
            Duration::from_secs(15),
            tokio_tungstenite::connect_async(GATEWAY_URL),
        )
        .await;

        let mut ws = match connect_res {
            Ok(Ok((ws, _))) => ws,
            Ok(Err(e)) => {
                tracing::debug!("discord gateway connect failed: {e}");
                set_status(&status, "disconnected", None, Some(e.to_string()));
                if !wait_or_drain(&mut rx, &mut now, &mut party, Duration::from_secs(backoff_secs)).await {
                    break;
                }
                backoff_secs = (backoff_secs * 2).min(30);
                continue;
            }
            Err(_) => {
                set_status(&status, "disconnected", None, Some("Connection timed out".into()));
                if !wait_or_drain(&mut rx, &mut now, &mut party, Duration::from_secs(backoff_secs)).await {
                    break;
                }
                backoff_secs = (backoff_secs * 2).min(30);
                continue;
            }
        };

        let mut seq: Option<u64> = None;
        let mut ready = false;
        let mut identified = false;
        let mut hb_interval = tokio::time::interval(Duration::from_secs(41));
        hb_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut hb_active = false;
        let mut auth_failed = false;
        let mut quit = false;

        loop {
            tokio::select! {
                msg = rx.recv() => {
                    match msg {
                        Some(GatewayMsg::Quit) | None => {
                            quit = true;
                            if ready {
                                let clear = json!({
                                    "op": 3,
                                    "d": { "since": 0, "activities": [], "status": "online", "afk": false }
                                });
                                let _ = ws.send(Message::Text(clear.to_string().into())).await;
                            }
                            let _ = ws.close(None).await;
                            break;
                        }
                        Some(GatewayMsg::Now { track, playing, position }) => {
                            now = Some(NowState { track, playing, position, captured: Instant::now() });
                            if ready {
                                let payload = presence_payload(&http, &client_id, &token, now.as_ref(), party.as_ref(), &mut asset_cache).await;
                                if ws.send(Message::Text(payload.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Some(GatewayMsg::Party(p)) => {
                            if party != p {
                                party = p;
                                if ready && now.as_ref().and_then(|n| n.track.as_ref()).is_some() {
                                    let payload = presence_payload(&http, &client_id, &token, now.as_ref(), party.as_ref(), &mut asset_cache).await;
                                    if ws.send(Message::Text(payload.to_string().into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                _ = hb_interval.tick(), if hb_active => {
                    let hb = json!({ "op": 1, "d": seq });
                    if ws.send(Message::Text(hb.to_string().into())).await.is_err() {
                        break;
                    }
                }
                frame = ws.next() => {
                    match frame {
                        Some(Ok(Message::Text(text))) => {
                            let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                            if let Some(s) = v.get("s").and_then(Value::as_u64) {
                                seq = Some(s);
                            }
                            let op = v.get("op").and_then(Value::as_u64).unwrap_or(u64::MAX);
                            match op {
                                // Hello
                                10 => {
                                    let ms = v
                                        .pointer("/d/heartbeat_interval")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(41_250)
                                        .clamp(5_000, 120_000);
                                    hb_interval = tokio::time::interval(Duration::from_millis(ms));
                                    hb_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                                    hb_interval.reset();
                                    hb_active = true;
                                    if !identified {
                                        identified = true;
                                        let identify = json!({
                                            "op": 2,
                                            "d": {
                                                "token": token,
                                                "intents": 0,
                                                "properties": {
                                                    "os": "Android",
                                                    "browser": "Discord Android",
                                                    "device": "Discord Android"
                                                },
                                                "presence": {
                                                    "status": "online",
                                                    "since": 0,
                                                    "activities": [],
                                                    "afk": false
                                                }
                                            }
                                        });
                                        if ws.send(Message::Text(identify.to_string().into())).await.is_err() {
                                            break;
                                        }
                                    }
                                }
                                // Heartbeat requested by server
                                1 => {
                                    let hb = json!({ "op": 1, "d": seq });
                                    if ws.send(Message::Text(hb.to_string().into())).await.is_err() {
                                        break;
                                    }
                                }
                                // Dispatch
                                0 => {
                                    if v.get("t").and_then(Value::as_str) == Some("READY") {
                                        ready = true;
                                        backoff_secs = 3;
                                        let user = v
                                            .pointer("/d/user/global_name")
                                            .and_then(Value::as_str)
                                            .filter(|s| !s.is_empty())
                                            .or_else(|| v.pointer("/d/user/username").and_then(Value::as_str))
                                            .map(str::to_string);
                                        set_status(&status, "connected", user, None);
                                        if now.as_ref().and_then(|n| n.track.as_ref()).is_some() {
                                            let payload = presence_payload(&http, &client_id, &token, now.as_ref(), party.as_ref(), &mut asset_cache).await;
                                            if ws.send(Message::Text(payload.to_string().into())).await.is_err() {
                                                break;
                                            }
                                        }
                                    }
                                }
                                // Reconnect / Invalid Session
                                7 | 9 => {
                                    let _ = ws.close(None).await;
                                    break;
                                }
                                _ => {}
                            }
                        }
                        Some(Ok(Message::Ping(p))) => {
                            let _ = ws.send(Message::Pong(p)).await;
                        }
                        Some(Ok(Message::Close(frame))) => {
                            if let Some(cf) = frame {
                                if u16::from(cf.code) == 4004 {
                                    auth_failed = true;
                                }
                            }
                            break;
                        }
                        Some(Err(_)) | None => break,
                        _ => {}
                    }
                }
            }
        }

        if quit {
            set_status(&status, "disconnected", None, None);
            break;
        }
        if auth_failed {
            set_status(&status, "auth_failed", None, Some("Authentication failed".into()));
            // Wait until dropped (user replaces or clears token).
            while let Some(msg) = rx.recv().await {
                if matches!(msg, GatewayMsg::Quit) {
                    break;
                }
            }
            break;
        }

        set_status(&status, "disconnected", None, None);
        if !wait_or_drain(&mut rx, &mut now, &mut party, Duration::from_secs(backoff_secs)).await {
            break;
        }
        backoff_secs = (backoff_secs * 2).min(30);
    }
}

/// Sleeps for `delay` while continuing to absorb latest track/party updates.
/// Returns `false` if `Quit` or channel close is received.
async fn wait_or_drain(
    rx: &mut mpsc::UnboundedReceiver<GatewayMsg>,
    now: &mut Option<NowState>,
    party: &mut Option<Party>,
    delay: Duration,
) -> bool {
    let deadline = tokio::time::sleep(delay);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return true,
            msg = rx.recv() => match msg {
                Some(GatewayMsg::Quit) | None => return false,
                Some(GatewayMsg::Now { track, playing, position }) => {
                    *now = Some(NowState { track, playing, position, captured: Instant::now() });
                }
                Some(GatewayMsg::Party(p)) => {
                    *party = p;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track(title: &str) -> Track {
        Track {
            id: "1".into(),
            source: glyph_protocol::ProviderId::Audius,
            title: title.into(),
            artist: "A".into(),
            album: Some("Album".into()),
            duration_ms: Some(180_000),
            cover_url: Some("https://covers.example/x.jpg".into()),
            isrc: None,
            permalink: None,
            external_ids: Default::default(),
            explicit: false,
            explicit_rating: None,
            popularity: None,
        }
    }

    #[test]
    fn clean_token_strips_quotes_and_rejects_invalid() {
        assert_eq!(clean_token("  \"abc.def.ghi\"  ").as_deref(), Some("abc.def.ghi"));
        assert_eq!(clean_token("   "), None);
        assert_eq!(clean_token("bad\ntoken"), None);
    }

    #[test]
    fn gateway_activity_uses_ms_timestamps_and_metadata_urls() {
        let track = sample_track("Song");
        let a = build_gateway_activity(
            APP_ID,
            &track,
            true,
            Duration::from_secs(30),
            None,
            Some("mp:external/abc/https/covers.example/x.jpg"),
        );
        assert_eq!(a["name"].as_str(), Some("Glyph"));
        assert_eq!(a["application_id"].as_str(), Some(APP_ID));
        assert_eq!(a["type"].as_u64(), Some(2));
        assert_eq!(a["details"].as_str(), Some("Song"));
        assert_eq!(a["state"].as_str(), Some("A · Album"));
        let start = a["timestamps"]["start"].as_u64().unwrap();
        let end = a["timestamps"]["end"].as_u64().unwrap();
        assert_eq!(end - start, 180_000);
        assert_eq!(a["assets"]["large_image"].as_str(), Some("mp:external/abc/https/covers.example/x.jpg"));
        assert_eq!(a["buttons"], json!(["Listen on Glyph", "Download Glyph"]));
        assert_eq!(a["metadata"]["button_urls"][0].as_str(), Some("https://glyph.my/web/search?q=A%20Song"));
    }

    #[test]
    fn ipc_activity_matches_desktop_format() {
        let track = sample_track("Song");
        let open_jam = Party {
            id: "jam-1".into(),
            members: 3,
            max: 20,
            join_url: Some("https://glyph.my/jam/K7P2QX".into()),
        };
        let a = build_ipc_activity(&track, true, Duration::from_secs(10), Some(&open_jam));
        assert_eq!(a["state"].as_str(), Some("A · In a Jam"));
        assert_eq!(a["party"], json!({"id": "jam-1", "size": [3, 20]}));
        assert_eq!(a["buttons"][0], json!({"label": "Join Jam", "url": "https://glyph.my/jam/K7P2QX"}));
    }
}

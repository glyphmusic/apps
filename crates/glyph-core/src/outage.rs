//! Automatic local fallback while the public Glyph server is down.
//!
//! Only the official server ([`config::DEFAULT_SERVER_URL`]) is covered: a
//! self-hosted server failing stays an error the user sees and fixes. When a
//! call fails because the server is offline, or Cloudflare has used up the
//! free plan's daily requests (Workers error 1027, reset at 00:00 UTC),
//! search and playback run locally until the outage ends.
//!
//! A connection that fails without any answer can also mean this device has
//! no internet. A few well-known sites are asked then: none answering means
//! no internet ([`Kind::NoInternet`]), which is announced but switches
//! nothing (local search needs the internet just as much).
//!
//! An HTTP 403 from the official server on a YouTube call (Companion blocked
//! or not allowed for now) moves YouTube to this device for
//! [`COMPANION_RETRY`]; then the server is asked again, so YouTube goes back
//! to the server by itself once it is allowed again.

use crate::config;
use crate::server_client::ServerError;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Code `check` gives Cloudflare's "daily request limit reached" page.
pub const EDGE_DAILY_LIMIT: &str = "edge_daily_limit";

/// After this long offline the server is asked again.
const OFFLINE_RETRY: Duration = Duration::from_secs(120);
/// Without internet: how long before the next failure probes again.
const NO_INTERNET_RETRY: Duration = Duration::from_secs(15);
/// "No internet" again within this time is still the same outage (one
/// announcement while the device stays offline).
const NO_INTERNET_SAME: Duration = Duration::from_secs(300);
/// After a 403 on a YouTube call: how long YouTube runs on this device
/// before the server is asked again.
pub const COMPANION_RETRY: Duration = Duration::from_secs(600);
/// The same without r-dlp and yt-dlp: the YouTube player is only a stopgap,
/// so the server is asked again sooner.
const PLAYER_RETRY: Duration = Duration::from_secs(120);
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
/// Independent operators, so one of them being down is no false alarm.
const PROBES: [&str; 3] = [
    "https://www.gstatic.com/generate_204",
    "https://www.msftconnecttest.com/connecttest.txt",
    "https://cloudflare.com/cdn-cgi/trace",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Not reachable (connection refused, timeout, 5xx from the edge) while
    /// the internet works.
    Offline,
    /// Cloudflare's daily limit is used up; resets at 00:00 UTC.
    DailyLimit,
    /// This device has no internet; the server may be fine.
    NoInternet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outage {
    pub kind: Kind,
    pub until: SystemTime,
    /// Counts outages, so the UI announces each one once.
    pub seq: u64,
}

/// Current outage, outage counter, and the last "no internet" one (kept past
/// its end so a device that stays offline is announced once).
static STATE: Mutex<(Option<Outage>, u64, Option<Outage>)> = Mutex::new((None, 0, None));

/// Parts status.glyph.my reports down right now: (server, companion). The app
/// sets this from the status page, so the switch to local happens before a
/// call fails, and ends as soon as the page reports the part up again.
static REPORTED: Mutex<(bool, bool)> = Mutex::new((false, false));

/// Called by the app with what the status page reports.
pub fn set_reported(server_down: bool, companion_down: bool) {
    let mut r = REPORTED.lock().unwrap_or_else(|e| e.into_inner());
    if *r != (server_down, companion_down) {
        tracing::info!(server_down, companion_down, "status page report");
    }
    *r = (server_down, companion_down);
}

/// The status page reports the official server down.
pub fn server_reported_down() -> bool {
    REPORTED.lock().unwrap_or_else(|e| e.into_inner()).0
}

/// The status page reports the Companion (YouTube through the server) down.
pub fn companion_reported_down() -> bool {
    REPORTED.lock().unwrap_or_else(|e| e.into_inner()).1
}

/// Until when YouTube runs on this device after a 403 from the official server.
static COMPANION_BLOCKED: Mutex<Option<SystemTime>> = Mutex::new(None);

/// Records `error` from a YouTube call to `base`: an HTTP 403 from the
/// official server moves YouTube to this device for [`COMPANION_RETRY`].
/// Returns `true` when it did.
pub fn note_companion(base: &str, error: &anyhow::Error) -> bool {
    if !is_forbidden(error) { return false; }
    move_youtube_here(base)
}

/// The official server could not stream a YouTube song (its Companion is
/// off or refused it): YouTube runs on this device for [`COMPANION_RETRY`].
/// Returns `true` when it did.
pub fn move_youtube_here(base: &str) -> bool {
    move_youtube(base, COMPANION_RETRY)
}

/// Like [`move_youtube_here`] on a device that has no extractor: YouTube
/// songs play in the YouTube player, as for guests.
pub fn move_youtube_to_player(base: &str) -> bool {
    move_youtube(base, PLAYER_RETRY)
}

fn move_youtube(base: &str, wait: Duration) -> bool {
    if !is_official(base) { return false; }
    let until = SystemTime::now() + wait;
    let mut b = COMPANION_BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
    if b.is_none_or(|t| SystemTime::now() >= t) {
        tracing::warn!("official server refused or could not stream YouTube, running YouTube here for now");
    }
    *b = Some(until);
    true
}

/// A 403 from the official server moved YouTube here and the wait is not over.
pub fn companion_blocked() -> bool {
    let mut b = COMPANION_BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
    if b.is_some_and(|t| SystemTime::now() >= t) {
        *b = None;
        tracing::info!("asking the official server for YouTube again");
    }
    b.is_some()
}

/// YouTube should run on this device: the status page reports the Companion
/// down, or the server refused YouTube with a 403 a short while ago.
pub fn companion_out() -> bool {
    companion_reported_down() || companion_blocked()
}

fn is_forbidden(error: &anyhow::Error) -> bool {
    error.chain().any(|c| {
        c.downcast_ref::<ServerError>().is_some_and(|e| e.status == 403)
            || c.downcast_ref::<reqwest::Error>().and_then(|r| r.status()).is_some_and(|s| s.as_u16() == 403)
            || matches!(c.downcast_ref::<crate::provider::ProviderError>(), Some(crate::provider::ProviderError::Http(403)))
    })
}

pub fn is_official(base: &str) -> bool {
    base.trim_end_matches('/').eq_ignore_ascii_case(config::DEFAULT_SERVER_URL)
}

/// The outage in effect right now, if any.
pub fn current() -> Option<Outage> {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.0.is_some_and(|o| SystemTime::now() >= o.until) {
        s.0 = None;
    }
    s.0
}

/// The official server is out and calls go local (not when only the
/// internet is gone), or the status page reports the server down.
pub fn switched() -> bool {
    server_reported_down() || current().is_some_and(|o| o.kind != Kind::NoInternet)
}

/// The official server answered again: back to normal.
pub fn clear() {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).0 = None;
}

/// Records `error` from a call to `base` if it means the official server is
/// out. Returns the outage kind when calls should go local now (never for
/// [`Kind::NoInternet`]).
pub async fn note(base: &str, error: &anyhow::Error) -> Option<Kind> {
    if !is_official(base) { return None; }
    let (mut kind, unanswered) = classify(error)?;
    if unanswered {
        // Already known: no new probe for every failing call.
        if let Some(o) = current() {
            return (o.kind != Kind::NoInternet).then_some(o.kind);
        }
        if !internet_up().await { kind = Kind::NoInternet; }
    }
    record(kind);
    (kind != Kind::NoInternet).then_some(kind)
}

fn record(kind: Kind) {
    let now = SystemTime::now();
    let until = match kind {
        Kind::Offline => now + OFFLINE_RETRY,
        Kind::DailyLimit => next_utc_midnight(now),
        Kind::NoInternet => now + NO_INTERNET_RETRY,
    };
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = &mut *guard;
    match &mut s.0 {
        // Still the same outage: a daily limit outranks "offline".
        Some(o) if o.kind == kind || (o.kind == Kind::DailyLimit && kind == Kind::Offline) => o.until = o.until.max(until),
        _ => {
            let still_offline = kind == Kind::NoInternet && s.2.is_some_and(|o| o.until + NO_INTERNET_SAME > now);
            if !still_offline { s.1 += 1; }
            let outage = Outage { kind, until, seq: s.1 };
            s.0 = Some(outage);
            if kind == Kind::NoInternet { s.2 = Some(outage); }
            tracing::warn!(?kind, "official server out");
        }
    }
}

/// Kind of failure and whether nothing answered at all (then it could be
/// this device's internet instead of the server).
fn classify(error: &anyhow::Error) -> Option<(Kind, bool)> {
    if let Some(e) = error.downcast_ref::<ServerError>() {
        // An HTTP answer came back, from the server or Cloudflare's edge:
        // the internet works.
        if e.code == EDGE_DAILY_LIMIT { return Some((Kind::DailyLimit, false)); }
        // D1 / KV free-plan limits also reset at 00:00 UTC.
        if e.status >= 500 && e.message.to_ascii_lowercase().contains("limit exceeded") { return Some((Kind::DailyLimit, false)); }
        return matches!(e.status, 502..=504 | 520..=527 | 530).then_some((Kind::Offline, false));
    }
    error.chain()
        .filter_map(|c| c.downcast_ref::<reqwest::Error>())
        .any(|e| e.is_connect() || e.is_timeout())
        .then_some((Kind::Offline, true))
}

/// Any of [`PROBES`] answering (any status) means the internet works.
pub(crate) async fn internet_up() -> bool {
    static PROBE_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let http = if let Some(c) = PROBE_CLIENT.get() {
        c
    } else {
        let Ok(built) = reqwest::Client::builder().timeout(PROBE_TIMEOUT).build() else { return true };
        PROBE_CLIENT.get_or_init(|| built)
    };
    let mut probes: futures::stream::FuturesUnordered<_> = PROBES.iter().map(|url| http.head(*url).send()).collect();
    use futures::StreamExt;
    while let Some(r) = probes.next().await {
        if r.is_ok() { return true; }
    }
    false
}

fn next_utc_midnight(now: SystemTime) -> SystemTime {
    let secs = now.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    UNIX_EPOCH + Duration::from_secs((secs / 86_400 + 1) * 86_400)
}

/// Whether a Cloudflare error page is the daily request limit (error 1027).
pub fn is_daily_limit_page(status: u16, body: &str) -> bool {
    status == 429 && (body.contains("1027") || body.to_ascii_lowercase().contains("temporarily rate limited"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_error(status: u16, code: &str, message: &str) -> anyhow::Error {
        let error_code = glyph_errors::from_api_error(status, code, None).into_owned();
        anyhow::Error::new(ServerError { status, code: code.into(), error_code, message: message.into(), retry_after_s: None })
    }

    #[test]
    fn classifies_edge_failures_and_daily_limit() {
        // An HTTP answer means the internet works: no probe needed.
        assert_eq!(classify(&server_error(429, EDGE_DAILY_LIMIT, "")), Some((Kind::DailyLimit, false)));
        assert_eq!(classify(&server_error(500, "internal", "D1 rows read limit exceeded")), Some((Kind::DailyLimit, false)));
        assert_eq!(classify(&server_error(503, "503", "")), Some((Kind::Offline, false)));
        assert_eq!(classify(&server_error(522, "522", "")), Some((Kind::Offline, false)));
        // The server's own per-minute limit and client errors are no outage.
        assert_eq!(classify(&server_error(429, "rate_limited", "")), None);
        assert_eq!(classify(&server_error(404, "not_found", "")), None);
        assert_eq!(classify(&anyhow::anyhow!("bad json")), None);

        let t = UNIX_EPOCH + Duration::from_secs(20_000 * 86_400 + 3_600);
        assert_eq!(next_utc_midnight(t), UNIX_EPOCH + Duration::from_secs(20_001 * 86_400));
        assert!(is_daily_limit_page(429, "<title>Error 1027</title>"));
        assert!(!is_daily_limit_page(503, "error code: 1027"));
    }

    #[tokio::test]
    async fn official_server_switching_and_companion_fallback() {
        assert_eq!(note("https://mine.example", &server_error(503, "503", "")).await, None);
        assert!(is_official("https://API.glyph.my/"));

        set_reported(true, true);
        assert!(switched() && companion_reported_down());
        set_reported(false, false);
        assert!(!server_reported_down() && !companion_reported_down());

        let official = config::DEFAULT_SERVER_URL;
        assert!(!note_companion("https://mine.example", &server_error(403, "forbidden", "")));
        assert!(!note_companion(official, &server_error(404, "not_found", "")));
        assert!(note_companion(official, &server_error(403, "403", "")));
        assert!(companion_blocked() && companion_out());
        *COMPANION_BLOCKED.lock().unwrap() = Some(SystemTime::now() - Duration::from_secs(1));
        assert!(!companion_blocked());
    }
}

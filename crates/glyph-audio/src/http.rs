//! Seekable HTTP reader for symphonia: Range-request chunking with a
//! sequential (non-seekable) fallback for servers that ignore `Range`.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[path = "range_cache.rs"]
mod range_cache;
pub use range_cache::{clear_cache, clear_cache_with, loaded_bytes, set_cache_dir, skip_cache, MAX_CACHED_LENGTH};

/// Shared bounded worker pool for audio prefetch and prewarm jobs so chunk
/// boundaries never pay OS thread creation/teardown overhead during playback.
fn spawn_bg(job: impl FnOnce() + Send + 'static) -> bool {
    static POOL: std::sync::OnceLock<flume::Sender<Box<dyn FnOnce() + Send>>> = std::sync::OnceLock::new();
    let tx = POOL.get_or_init(|| {
        let (tx, rx) = flume::bounded::<Box<dyn FnOnce() + Send>>(32);
        for i in 0..4 {
            let rx = rx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("glyph-audio-bg-{i}"))
                .spawn(move || {
                    while let Ok(task) = rx.recv() {
                        task();
                    }
                });
        }
        tx
    });
    tx.try_send(Box::new(job)).is_ok()
}

/// Separate low-priority pool for speculative `prewarm` downloads so they
/// never queue ahead of active playback `HttpSource::prefetch` chunk refills.
fn spawn_prewarm(job: impl FnOnce() + Send + 'static) -> bool {
    static POOL: std::sync::OnceLock<flume::Sender<Box<dyn FnOnce() + Send>>> = std::sync::OnceLock::new();
    let tx = POOL.get_or_init(|| {
        let (tx, rx) = flume::bounded::<Box<dyn FnOnce() + Send>>(8);
        for i in 0..2 {
            let rx = rx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("glyph-audio-warm-{i}"))
                .spawn(move || {
                    while let Ok(task) = rx.recv() {
                        task();
                    }
                });
        }
        tx
    });
    tx.try_send(Box::new(job)).is_ok()
}

/// Start of a song loaded ahead of time: about 15 s at high quality, enough
/// for it to start at once while the rest streams in.
const PREWARM_BYTES: u64 = 512 * 1024;
/// Songs whose start is loaded at the same time (the next few in the queue).
const PREWARM_AT_ONCE: usize = 2;

/// Speculation is bounded independently of playback: two at once, and only the
/// newest further request waits (the song the pointer just moved to).
/// The same persistent range cache serves the subsequent foreground open.
pub fn prewarm(url: String) {
    use std::collections::HashMap;
    use std::time::Instant;
    static ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static SEEN: std::sync::OnceLock<Mutex<HashMap<String, Instant>>> = std::sync::OnceLock::new();
    static WAITING: Mutex<Option<String>> = Mutex::new(None);
    if ACTIVE.try_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst,
        |n| (n < PREWARM_AT_ONCE).then_some(n + 1)).is_err() {
        *WAITING.lock().unwrap() = Some(url);
        return;
    }
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap();
    seen.retain(|_, at| at.elapsed() < Duration::from_secs(300));
    if seen.contains_key(&url) {
        ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        return;
    }
    if seen.len() >= 64 { seen.clear(); }
    seen.insert(url.clone(), Instant::now());
    drop(seen);
    WARMING.lock().unwrap().push(url.clone());
    let started = url.clone();
    if !spawn_prewarm(move || {
        struct Active(String);
        impl Drop for Active {
            fn drop(&mut self) {
                warming_done(&self.0);
                ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                let waiting = WAITING.lock().ok().and_then(|mut w| w.take());
                if let Some(url) = waiting { prewarm(url); }
            }
        }
        let _active = Active(url.clone());
        if completed_audio(&url).is_some() { return; }
        match HttpSource::open(&url) {
            Ok(mut source) => {
                // Encoded while it streams (no length): nothing would be kept.
                if source.cache.is_none() { return; }
                source.prefetch_enabled = false;
                let _ = io::copy(&mut source.take(PREWARM_BYTES), &mut io::sink());
            }
            // Try again the next time the song is prepared.
            Err(_) => { SEEN.get().map(|s| s.lock().unwrap().remove(&url)); }
        }
    }) {
        warming_done(&started);
        ACTIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Songs whose start is being loaded ahead of time right now.
static WARMING: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn warming_done(url: &str) {
    let mut warming = WARMING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = warming.iter().position(|u| u == url) { warming.swap_remove(i); }
}

/// Stored bytes a song needs to start from the cache alone (about 4 s).
const START_BYTES: u64 = 128 * 1024;

/// The song was clicked while its start is still being loaded ahead of time:
/// that request is further along than a second one would be, so wait for its
/// first bytes. Gives up when nothing arrives.
fn join_prewarm(url: &str, cancel: Option<&Arc<AtomicBool>>) {
    let since = std::time::Instant::now();
    loop {
        if is_cancelled(cancel) || !WARMING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|u| u == url) { return; }
        let loaded = loaded_bytes(url).map_or(0, |(bytes, _)| bytes);
        let limit = Duration::from_millis(if loaded == 0 { 2500 } else { 4000 });
        if loaded >= START_BYTES || since.elapsed() > limit { return; }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The last time the media connection to the Glyph server was in use.
static SERVER_USED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// Idle connections are closed after 90 s; older ones are opened again.
const SERVER_WARM: Duration = Duration::from_secs(75);

fn server_used() {
    *SERVER_USED.lock().unwrap() = Some(std::time::Instant::now());
}

/// Opens the media connection to the Glyph server (DNS, TCP, TLS) while the
/// song is still being looked up, so its audio request goes out at once.
/// Does nothing while the connection is in use.
pub fn preconnect(server: &str) {
    let Ok(url) = reqwest::Url::parse(&format!("{}/v1/health", server.trim_end_matches('/'))) else { return };
    {
        let mut used = SERVER_USED.lock().unwrap();
        if used.is_some_and(|at| at.elapsed() < SERVER_WARM) { return; }
        *used = Some(std::time::Instant::now());
    }
    // A thread of its own: the pools above belong to the playing song.
    let _ = std::thread::Builder::new().name("glyph-audio-connect".into()).spawn(move || {
        // The same client as the audio requests, or nothing would be reused.
        let Ok(client) = pooled_client(true) else { return };
        if let Err(e) = client.head(url).timeout(Duration::from_secs(5)).send() {
            *SERVER_USED.lock().unwrap() = None;
            tracing::debug!("media preconnect failed: {}", e.without_url());
        }
    });
}

static SERVER_ACCESS: std::sync::RwLock<Option<(String,String)>> = std::sync::RwLock::new(None);
pub fn set_server_access(value: Option<(String,String)>) { *SERVER_ACCESS.write().unwrap() = value; }
type AccountAccess = std::sync::Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;
static ACCOUNT_ACCESS: std::sync::RwLock<Option<AccountAccess>> = std::sync::RwLock::new(None);
pub fn set_account_access_provider(provider: AccountAccess) { *ACCOUNT_ACCESS.write().unwrap() = Some(provider); }
type LocalAccess = std::sync::Arc<dyn Fn(&str) -> Option<(Vec<(String,String)>, Option<std::path::PathBuf>)> + Send + Sync>;
static LOCAL_ACCESS: std::sync::RwLock<Option<LocalAccess>> = std::sync::RwLock::new(None);
pub fn set_local_access_provider(provider: LocalAccess) { *LOCAL_ACCESS.write().unwrap() = Some(provider); }
fn local_access(url: &str) -> Option<(Vec<(String,String)>, Option<std::path::PathBuf>)> {
    LOCAL_ACCESS.read().unwrap().as_ref()?(url)
}
/// Long songs load in blocks (app side): the file, offset and ready bytes
/// for a position. Zero ready bytes means the block is still loading.
type LocalPart = std::sync::Arc<dyn Fn(&str, u64) -> Option<(std::path::PathBuf, u64, u64)> + Send + Sync>;
static LOCAL_PART: std::sync::RwLock<Option<LocalPart>> = std::sync::RwLock::new(None);
pub fn set_local_part_provider(provider: LocalPart) { *LOCAL_PART.write().unwrap() = Some(provider); }
fn local_part(url: &str, at: u64) -> Option<(std::path::PathBuf, u64, u64)> {
    LOCAL_PART.read().unwrap().as_ref()?(url, at)
}
/// How long a read waits for a block of a long song before asking the network.
const PART_WAIT: Duration = Duration::from_secs(30);

// Only the app's local extractor can associate a signed URL with a file.
// Its background download may have finished between prefetch and playback.
fn completed_audio(url: &str) -> Option<std::fs::File> {
    let (_, path) = local_access(url)?;
    let file = std::fs::File::open(path?).ok()?;
    let metadata = file.metadata().ok()?;
    (metadata.is_file() && metadata.len() > 0).then_some(file)
}

fn local_headers(url: &str) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some((values, _)) = local_access(url) {
        for (name, value) in values {
            if !matches!(name.to_ascii_lowercase().as_str(), "user-agent" | "accept" | "accept-language" | "referer" | "origin") { continue; }
            if let (Ok(name), Ok(value)) = (name.parse::<reqwest::header::HeaderName>(), value.parse::<reqwest::header::HeaderValue>()) { headers.insert(name, value); }
        }
    }
    headers
}
fn account_credential(url: &str) -> Option<reqwest::header::HeaderValue> {
    let token = ACCOUNT_ACCESS.read().unwrap().as_ref()?(url)?;
    let mut value = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}")).ok()?;
    value.set_sensitive(true);
    Some(value)
}
fn credential(url: &str) -> Option<reqwest::header::HeaderValue> {
    let guard = SERVER_ACCESS.read().unwrap();
    let (base,token) = guard.as_ref()?;
    let (base,url) = (reqwest::Url::parse(base).ok()?,reqwest::Url::parse(url).ok()?);
    if base.origin() != url.origin() || !url.path().starts_with(&format!("{}/",base.path().trim_end_matches('/'))) { return None; }
    let mut value = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}")).ok()?;
    value.set_sensitive(true);
    Some(value)
}

/// Start of the error for audio the Glyph server itself turned down (YouTube
/// off on the server, account blocked, daily limit) or could not serve. That
/// is no expired link: fetching a new one does not help.
pub const SERVER_REFUSED: &str = "Glyph server could not stream this song";

pub fn server_refused(message: &str) -> bool {
    message.contains(SERVER_REFUSED)
}

/// The error for a failed audio response. On the Glyph server's media routes
/// a Glyph error (JSON with a code) or a server error is the server's own
/// answer; only a missing or expired sign-in stays a refused link. Plain 4xx
/// text is the source's answer passed through and keeps `HTTP <status>`.
fn status_error(resp: reqwest::blocking::Response, glyph_media: bool) -> io::Error {
    let status = resp.status();
    if glyph_media {
        let header_code = resp.headers().get("x-glyph-error-code")
            .and_then(|v| v.to_str().ok())
            .and_then(glyph_errors::normalize_code);
        let mut body = String::new();
        let _ = resp.take(4096).read_to_string(&mut body);
        let api = serde_json::from_str::<glyph_protocol::ApiError>(&body).ok();
        let code = header_code.or_else(|| {
            let a = api.as_ref()?;
            a.error_code.as_deref().and_then(glyph_errors::normalize_code)
                .or_else(|| glyph_errors::normalize_code(&a.code))
                .or_else(|| glyph_errors::from_legacy_api_code(&a.code).map(str::to_owned))
        });
        use glyph_errors::codes;
        if let Some(auth @ (codes::GX_AUTH_001 | codes::GX_AUTH_002 | codes::GX_AUTH_017)) = code.as_deref() {
            return io_err(glyph_errors::append_code(format!("HTTP {status}"), auth));
        }
        if code.is_some() || api.is_some() || status.is_server_error() {
            let code = code.as_deref().unwrap_or(codes::GX_SRV_021);
            return io_err(format!("{SERVER_REFUSED} (status {}) ({code})", status.as_u16()));
        }
    }
    io_err(format!("HTTP {status}"))
}

/// The server has no free slot for this song right now (a 429 in plain
/// text). That passes within seconds. A limit on the account comes as JSON
/// and is final: asking again would only prolong it.
fn busy(resp: &reqwest::blocking::Response, glyph_media: bool) -> bool {
    glyph_media && resp.status().as_u16() == 429
        && resp.headers().get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("text/plain"))
}

const CHUNK: u64 = 384 * 1024;
// About 12 seconds at 160 kbps: covers companion latency during the first refill.
const FIRST_CHUNK: u64 = 256 * 1024;
const RETRIES: usize = 3;
/// Pauses before each new try of a refill in the middle of a song. A phone
/// switching between Wi-Fi and mobile data (or waking from doze) needs a few
/// seconds; under one second of retries stopped playback there. The player
/// just waits (buffering) meanwhile. About 11 s in total.
const REFILL_BACKOFF_MS: [u64; 7] = [0, 300, 700, 1200, 2000, 3000, 4000];

/// Bound the whole retry sequence. Seven full request timeouts would keep
/// the decoder stuck in buffering for more than two minutes on one range.
fn request_timeout(since: std::time::Instant) -> io::Result<Duration> {
    let remaining = Duration::from_secs(30).saturating_sub(since.elapsed());
    if remaining.is_zero() {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "audio request timed out"));
    }
    Ok(remaining.min(Duration::from_secs(20)))
}

pub fn client() -> reqwest::Result<reqwest::blocking::Client> {
    pooled_client(false)
}

/// Dedicated DNS worker pool so blocking prefetch jobs in `spawn_bg` can never
/// starve their own DNS lookups.
fn spawn_dns(job: impl FnOnce() + Send + 'static) -> bool {
    static POOL: std::sync::OnceLock<flume::Sender<Box<dyn FnOnce() + Send>>> = std::sync::OnceLock::new();
    let tx = POOL.get_or_init(|| {
        let (tx, rx) = flume::bounded::<Box<dyn FnOnce() + Send>>(32);
        for i in 0..4 {
            let rx = rx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("glyph-audio-dns-{i}"))
                .spawn(move || {
                    while let Ok(task) = rx.recv() {
                        task();
                    }
                });
        }
        tx
    });
    tx.try_send(Box::new(job)).is_ok()
}

/// DNS resolver for direct media hosts that enforces public IPs on every lookup,
/// allowing one shared pooled client (reusing TLS sessions and HTTP/2 connections)
/// while keeping the exact same SSRF / DNS-rebinding protection.
struct PublicMediaResolver;

impl reqwest::dns::Resolve for PublicMediaResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let (tx, rx) = flume::bounded(1);
            let job = move || {
                // Skip lookups whose waiting HTTP request already timed out or cancelled.
                if tx.is_disconnected() {
                    return;
                }
                use std::net::ToSocketAddrs;
                let res = (host.as_str(), 443).to_socket_addrs().map(|it| it.collect::<Vec<_>>());
                let _ = tx.send(res);
            };
            if !spawn_dns(job) {
                return Err(Box::new(io::Error::other("dns resolver busy")) as Box<dyn std::error::Error + Send + Sync>);
            }
            let addrs = rx
                .into_recv_async()
                .await
                .map_err(|_| Box::new(io::Error::other("dns lookup aborted")) as Box<dyn std::error::Error + Send + Sync>)?
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            if addrs.is_empty() || addrs.iter().any(|a| !glyph_protocol::network::public_ip(a.ip())) {
                return Err(Box::new(io::Error::other("invalid media destination")));
            }
            let iter: reqwest::dns::Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

fn pooled_media_client() -> reqwest::Result<reqwest::blocking::Client> {
    use std::sync::OnceLock;
    static MEDIA: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    if let Some(client) = MEDIA.get() {
        return Ok(client.clone());
    }
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .no_gzip()
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .pool_max_idle_per_host(4)
        .dns_resolver(Arc::new(PublicMediaResolver))
        .build()?;
    Ok(MEDIA.get_or_init(|| client).clone())
}

/// Reuse the blocking runtime and connections across prefetch, playback and
/// seeking. Credentials stay on each request and never follow a redirect.
fn pooled_client(protected: bool) -> reqwest::Result<reqwest::blocking::Client> {
    use std::sync::OnceLock;
    static PUBLIC: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    static PROTECTED: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    let pool = if protected { &PROTECTED } else { &PUBLIC };
    if let Some(client) = pool.get() {
        return Ok(client.clone());
    }
    let builder = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .pool_max_idle_per_host(4);
    let client = if protected {
        builder.redirect(reqwest::redirect::Policy::none())
    } else {
        builder.no_gzip().user_agent(concat!("Glyph/", env!("CARGO_PKG_VERSION")))
    }.build()?;
    Ok(pool.get_or_init(|| client).clone())
}

/// Parse `Content-Range: bytes 0-99/1234` -> total length.
pub fn parse_content_range_total(v: &str) -> Option<u64> {
    let total = v.rsplit('/').next()?.trim();
    if total == "*" {
        None
    } else {
        total.parse().ok()
    }
}

fn range_bounds(v: &str) -> Option<(u64, u64, u64)> {
    let (bounds, total) = v.strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = bounds.split_once('-')?;
    let (start, end, total) = (start.parse().ok()?, end.parse().ok()?, total.parse().ok()?);
    (start <= end && end < total).then_some((start, end, total))
}

/// `Range` header value for `[start, start + len)` clipped to `total`.
pub fn range_header(start: u64, len: u64, total: Option<u64>) -> String {
    let mut end = start + len - 1;
    if let Some(t) = total {
        end = end.min(t.saturating_sub(1));
    }
    format!("bytes={start}-{end}")
}

enum Mode {
    Ranged { total: u64 },
    Sequential { body: Mutex<reqwest::blocking::Response>, total: Option<u64> },
}

pub struct HttpSource {
    client: reqwest::blocking::Client,
    url: String,
    pos: u64,
    buf: Vec<u8>,
    buf_start: u64,
    mode: Mode,
    bearer: Option<reqwest::header::HeaderValue>,
    account_media: bool,
    ahead: Option<(u64, flume::Receiver<io::Result<Vec<u8>>>)>,
    // Keep the first range open: decoding must not wait for its entire body.
    initial: Option<(reqwest::blocking::Response, u64)>,
    cache: Option<range_cache::Entry>,
    prefetch_enabled: bool,
    /// The first bytes were already stored: no request was needed to start.
    from_cache: bool,
    cancel: Option<Arc<AtomicBool>>,
}

/// Where the bytes of a song come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// A file on this device.
    File,
    /// Opened from Glyph's audio cache (missing parts still stream).
    Cache,
    Network,
}

fn is_cancelled(cancel: Option<&Arc<AtomicBool>>) -> bool {
    cancel.is_some_and(|c| c.load(Ordering::Relaxed))
}

fn cancelled_err() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "cancelled")
}

fn io_err(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

// reqwest's Display includes the signed media URL and omits the timeout cause.
// This string reaches the toast, local error history and remote players.
fn request_error(e: reqwest::Error) -> io::Error {
    if e.is_timeout() {
        io::Error::new(io::ErrorKind::TimedOut, "audio request timed out")
    } else {
        io_err(e.without_url())
    }
}

fn read_progress(reader: &mut impl Read, limit: u64, out: &mut Vec<u8>, transfer: &glyph_protocol::network::Transfer) -> io::Result<()> {
    let mut body=reader.take(limit);
    let mut block=[0u8;16*1024];
    loop {
        let n=body.read(&mut block)?;
        if n==0 {return Ok(());}
        transfer.progress();
        out.extend_from_slice(&block[..n]);
    }
}

impl HttpSource {
    pub fn open(url: &str) -> io::Result<Self> {
        Self::open_cancellable(url, None)
    }

    pub fn open_cancellable(url: &str, cancel: Option<Arc<AtomicBool>>) -> io::Result<Self> {
        if is_cancelled(cancel.as_ref()) {
            return Err(cancelled_err());
        }
        let bearer = credential(url);
        let account = account_credential(url);
        let parsed = reqwest::Url::parse(url).map_err(io_err)?;
        let account_media = account.is_some() || parsed.path().contains("/v1/audio/") || parsed.path().contains("/v1/video/");
        let client = if parsed.domain().is_some_and(glyph_protocol::network::media_host) {
            if parsed.scheme() != "https" {
                return Err(io::Error::other("invalid media destination"));
            }
            pooled_media_client().map_err(io_err)?
        } else {
            pooled_client(bearer.is_some() || account_media).map_err(io_err)?
        };
        if let Some(cache) = range_cache::Entry::open(url, None) {
            if let Some(buf) = cache.read(0, FIRST_CHUNK) {
                return Ok(Self { client, url: url.into(), pos: 0, buf, buf_start: 0,
                    mode: Mode::Ranged { total: cache.total }, bearer, account_media, ahead: None,
                    initial: None, cache: Some(cache), prefetch_enabled: true, from_cache: true, cancel });
            }
        }
        let started = std::time::Instant::now();
        let mut last = None;
        for attempt in 0..RETRIES {
            if is_cancelled(cancel.as_ref()) {
                return Err(cancelled_err());
            }
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(300 * attempt as u64));
                if is_cancelled(cancel.as_ref()) {
                    return Err(cancelled_err());
                }
            }
            let request = client.get(url).headers(local_headers(url));
            let request = if let Some(value) = &account { request.header(reqwest::header::AUTHORIZATION, value.clone()) } else { request };
            let request = if let Some(value) = &bearer { request.header("x-glyph-server-authorization",value.clone()) } else { request };
            match request
                .header(reqwest::header::RANGE, range_header(0, FIRST_CHUNK, None))
                .timeout(request_timeout(started)?)
                .send()
            {
                Ok(resp) if attempt + 1 < RETRIES
                    && !resp.headers().contains_key("x-glyph-error-code")
                    && (resp.status().as_u16() == 408 || resp.status().is_server_error() || busy(&resp, account_media)) =>
                {
                    // Retry gateway failures on open just as we do on a
                    // refill. Explicit refusals need a different source.
                    tracing::debug!(status = %resp.status(), "retrying audio open");
                    continue;
                }
                Ok(resp) => {
                    if account_media { server_used(); }
                    return Self::from_first_response(client, url, resp, account_media, cancel);
                }
                Err(e) => last = Some(e),
            }
        }
        Err(request_error(last.unwrap()))
    }

    fn from_first_response(
        client: reqwest::blocking::Client,
        url: &str,
        mut resp: reqwest::blocking::Response,
        account_media: bool,
        cancel: Option<Arc<AtomicBool>>,
    ) -> io::Result<Self> {
        let status = resp.status();
        #[cfg(test)]
        eprintln!("audio first response: {status}, range={:?}", resp.headers().get(reqwest::header::CONTENT_RANGE));
        if status.as_u16() == 206 {
            let (start, end, total) = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(range_bounds)
                .ok_or_else(|| io_err("invalid audio Content-Range"))?;
            if start != 0 || end >= FIRST_CHUNK { return Err(io_err("audio response returned the wrong byte range")); }
            let buf = Vec::new();
            Ok(Self {
                client,
                account_media, bearer: credential(url),
                url: url.into(),
                pos: 0,
                buf,
                buf_start: 0,
                mode: Mode::Ranged { total },
                ahead: None,
                initial: Some((resp, end + 1)),
                cache: range_cache::Entry::open(url, Some(total)),
                prefetch_enabled: true, from_cache: false,
                cancel,
            })
        } else if status.is_success() {
            let total = resp.content_length();
            // Small full responses (notably 30-second MP3 previews) fit in
            // memory. Keep them seekable so header probing and empty ID3 tags
            // behave exactly as they do on ranged or local audio.
            if let Some(size) = total.filter(|n| *n > 0 && *n <= 2 * 1024 * 1024) {
                let mut buf = Vec::with_capacity(size as usize);
                let result = (&mut resp).take(size + 1).read_to_end(&mut buf);
                // A disconnected full response may still contain a usable
                // prefix. The ranged reader will fetch the missing suffix.
                if buf.is_empty() || buf.len() as u64 > size {
                    result?;
                    return Err(io_err("incomplete full audio response"));
                }
                let cache = range_cache::Entry::open(url, Some(size));
                if let Some(cache) = &cache { cache.write(0, &buf); }
                return Ok(Self { client, account_media, bearer: credential(url), url: url.into(),
                    pos: 0, buf, buf_start: 0, ahead: None, initial: None, cache, prefetch_enabled: true, from_cache: false, cancel, mode: Mode::Ranged { total: size } });
            }
            Ok(Self {
                client,
                account_media, bearer: credential(url),
                url: url.into(),
                pos: 0,
                buf: Vec::new(),
                buf_start: 0,
                mode: Mode::Sequential { body: Mutex::new(resp), total },
                ahead: None,
                initial: None,
                cache: total.and_then(|size| range_cache::Entry::open(url, Some(size))),
                prefetch_enabled: true, from_cache: false,
                cancel,
            })
        } else {
            Err(status_error(resp, account_media))
        }
    }

    pub fn is_seekable(&self) -> bool {
        matches!(self.mode, Mode::Ranged { .. })
    }

    pub fn byte_len(&self) -> Option<u64> {
        match &self.mode {
            Mode::Ranged { total } => Some(*total),
            Mode::Sequential { total, .. } => *total,
        }
    }

    // One bounded block ahead, independent of the decoder. No waiting or
    // network work occurs on the audio callback. Seeking discards stale results.
    fn prefetch(&mut self) {
        if !self.prefetch_enabled { return; }
        let Mode::Ranged { total } = self.mode else { return };
        let at = self.initial.as_ref().map(|(_, end)| *end)
            .unwrap_or(self.buf_start + self.buf.len() as u64);
        if at >= total || self.ahead.is_some() { return; }
        // Only a few cached bytes to start from: they may not even hold one
        // packet. Stream on from there instead of waiting for a whole block.
        if self.from_cache && self.initial.is_none() && at < START_BYTES { return; }
        let mut worker = Self {
            client: self.client.clone(), url: self.url.clone(), pos: at,
            buf: Vec::new(), buf_start: at, mode: Mode::Ranged { total },
            bearer: self.bearer.clone(), account_media: self.account_media, ahead: None,
            initial: None,
            cache: self.cache.clone(),
            prefetch_enabled: true, from_cache: false,
            cancel: self.cancel.clone(),
        };
        let (tx, rx) = flume::bounded(1);
        if spawn_bg(move || {
            if tx.is_disconnected() { return; }
            let result = worker.fetch(at, false).map(|()| worker.buf);
            let _ = tx.send(result);
        }) { self.ahead = Some((at, rx)); }
    }

    fn read_initial(&mut self, requested: usize) -> io::Result<()> {
        let buf_end = self.buf_start + self.buf.len() as u64;
        if self.pos != buf_end { return Ok(()); }
        if let Some((body, end)) = &mut self.initial {
            let mut block = [0u8; 16 * 1024];
            let limit = (*end - buf_end).min(block.len() as u64).min(requested as u64) as usize;
            let started = std::time::Instant::now();
            let n = body.read(&mut block[..limit])?;
            if n == 0 { return Err(io_err("incomplete audio byte range")); }
            self.buf.extend_from_slice(&block[..n]);
            if let Some(cache) = &self.cache { cache.write(buf_end, &block[..n]); }
            glyph_protocol::network::observe(n as u64, started.elapsed());
            if self.buf_start + self.buf.len() as u64 == *end { self.initial = None; }
        }
        Ok(())
    }

    /// A long song is read from the blocks the app loads ahead; reading it
    /// from the network at playback pace would get the URL refused.
    fn read_part(&self, at: u64, total: u64) -> io::Result<Option<Vec<u8>>> {
        let started = std::time::Instant::now();
        loop {
            let Some((path, offset, ready)) = local_part(&self.url, at) else { return Ok(None) };
            if ready > 0 {
                let Ok(mut file) = std::fs::File::open(&path) else { return Ok(None) };
                file.seek(SeekFrom::Start(offset))?;
                let mut bytes = Vec::new();
                file.take(CHUNK.min(ready).min(total.saturating_sub(at))).read_to_end(&mut bytes)?;
                return Ok((!bytes.is_empty()).then_some(bytes));
            }
            if is_cancelled(self.cancel.as_ref()) { return Err(cancelled_err()); }
            if started.elapsed() > PART_WAIT { return Ok(None); }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn fetch(&mut self, at: u64, progressive: bool) -> io::Result<()> {
        self.initial = None;
        let Mode::Ranged { total } = self.mode else { unreachable!() };
        if let Some(bytes) = self.cache.as_ref().and_then(|cache| cache.read(at, CHUNK)) {
            self.buf = bytes;
            self.buf_start = at;
            return Ok(());
        }
        if let Some((_, Some(path))) = local_access(&self.url) {
            if let Ok(mut file) = std::fs::File::open(path) {
                if file.metadata().is_ok_and(|m| m.len() == total) {
                    file.seek(SeekFrom::Start(at))?;
                    let mut bytes = Vec::new();
                    file.take(CHUNK.min(total.saturating_sub(at))).read_to_end(&mut bytes)?;
                    self.buf = bytes;
                    self.buf_start = at;
                    return Ok(());
                }
            }
        }
        if let Some(bytes) = self.read_part(at, total)? {
            self.buf = bytes;
            self.buf_start = at;
            return Ok(());
        }
        let refill_started = std::time::Instant::now();
        let mut last = None;
        for (attempt, pause) in REFILL_BACKOFF_MS.iter().enumerate() {
            if is_cancelled(self.cancel.as_ref()) {
                return Err(cancelled_err());
            }
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(*pause));
                if is_cancelled(self.cancel.as_ref()) {
                    return Err(cancelled_err());
                }
            }
            let transfer = glyph_protocol::network::Transfer::start();
            let request = self.client.get(&self.url).headers(local_headers(&self.url));
            // Companion requests have a fixed extraction/tunnel latency. A
            // small measured first request must not shrink later refills to
            // 32 KiB and repeat that latency for every MP4 segment.
            let chunk_bytes = if self.url.contains("/v1/audio/youtube/") { 1024 * 1024 }
                else { CHUNK };
            #[cfg(test)]
            eprintln!("audio fetch: at={at}, chunk={chunk_bytes}, total={total}");
            let started = std::time::Instant::now();
            // The account session can rotate while the decoder is playing.
            // Recheck the origin and use the current token on every range.
            let request = if let Some(value) = self.account_media.then(|| account_credential(&self.url)).flatten() {
                request.header(reqwest::header::AUTHORIZATION, value)
            } else { request };
            let request = if let Some(value) = &self.bearer { request.header("x-glyph-server-authorization",value.clone()) } else { request };
            let r = request
                .header(reqwest::header::RANGE, range_header(at, chunk_bytes, Some(total)))
                .timeout(request_timeout(refill_started)?)
                .send();
            if self.account_media && r.is_ok() { server_used(); }
            match r {
                Ok(resp) if !resp.status().is_success() => {
                    // An expired or refused link (4xx) does not heal by
                    // waiting: hand it to the player at once. Server errors
                    // get the pauses above like a network error.
                    let passing = resp.status().as_u16() == 408 || busy(&resp, self.account_media);
                    let stop = (resp.status().is_client_error() && !passing)
                        || resp.headers().contains_key("x-glyph-error-code");
                    if resp.status().as_u16() == 416 {
                        skip_cache(&self.url);
                    }
                    last = Some(status_error(resp, self.account_media));
                    if stop {
                        break;
                    }
                }
                Ok(mut resp) => {
                    let mut limit = chunk_bytes.min(total.saturating_sub(at));
                    if resp.status().as_u16() == 200 {
                        // Some proxies serve a full cached object after an
                        // earlier ranged response. Keep our logical position:
                        // discard exactly the prefix, never decode it twice.
                        if resp.content_length().is_some_and(|n| n != total) {
                            // Never reopen the same cached header against a
                            // new representation with different byte offsets.
                            skip_cache(&self.url);
                            return Err(io_err("audio length changed during playback"));
                        }
                        let skipped = io::copy(&mut resp.by_ref().take(at), &mut io::sink())?;
                        if skipped != at { return Err(io_err("full audio response ended before requested position")); }
                    } else if resp.status().as_u16() != 206 {
                        return Err(io_err("unexpected audio response status"));
                    } else {
                        let bounds = resp.headers().get(reqwest::header::CONTENT_RANGE)
                            .and_then(|h| h.to_str().ok()).and_then(range_bounds);
                        let Some((start, end, size)) = bounds else { return Err(io_err("invalid audio Content-Range")); };
                        if size != total {
                            skip_cache(&self.url);
                            return Err(io_err("audio length changed during playback"));
                        }
                        if start != at || end - start + 1 > limit {
                            return Err(io_err("audio response returned the wrong byte range"));
                        }
                        limit = end - start + 1;
                    }
                    if progressive {
                        self.buf.clear();
                        self.buf_start = at;
                        self.initial = Some((resp, at + limit));
                        return Ok(());
                    }
                    let mut buf = Vec::with_capacity(limit as usize);
                    let result = read_progress(&mut resp, limit, &mut buf, &transfer);
                    if buf.is_empty() {
                        last = Some(result.err().unwrap_or_else(|| io_err("audio response ended before requested byte range")));
                        continue;
                    }
                    // A tunnel that repeatedly drops after the same number
                    // of bytes would otherwise keep requesting the same
                    // range. Publish only the validated prefix actually read.
                    glyph_protocol::network::observe(buf.len() as u64, started.elapsed());
                    if let Some(cache) = &self.cache { cache.write(at, &buf); }
                    self.buf = buf;
                    self.buf_start = at;
                    return Ok(());
                }
                Err(e) => last = Some(request_error(e)),
            }
        }
        Err(last.unwrap())
    }
}

impl Read for HttpSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        match &self.mode {
            Mode::Sequential { body, total } => {
                let result = body.lock().unwrap().read(out);
                if let Some(total) = total.filter(|&len| self.pos < len && matches!(result, Ok(0) | Err(_))) {
                    // A proxy can ignore the first Range and then disconnect.
                    // Fetch the missing suffix, validating the total length.
                    // fetch() also handles a second full-body response.
                    self.mode = Mode::Ranged { total };
                    return self.read(out);
                }
                let n = result?;
                if let Some(cache) = &self.cache { cache.write(self.pos, &out[..n]); }
                self.pos += n as u64;
                Ok(n)
            }
            Mode::Ranged { total } => {
                let total = *total;
                if self.pos >= total {
                    return Ok(0);
                }
                // A progressive response may end after a playable prefix.
                // Refill at the first unread byte, keeping the decoder alive.
                // The second read below propagates a repeated failure.
                if let Err(error) = self.read_initial(out.len()) {
                    tracing::warn!(at = self.pos, %error, "interrupted audio range, resuming");
                    self.initial = None;
                }
                let buf_end = self.buf_start + self.buf.len() as u64;
                if !(self.pos >= self.buf_start && self.pos < buf_end) {
                    let cached = self.ahead.take().and_then(|(at, rx)| {
                        (at == self.pos).then(|| rx.recv().ok()).flatten()
                    });
                    if let Some(bytes) = cached {
                        // The worker already exhausted its retry budget.
                        // Propagate its 401/403 instead of fetching the same
                        // refused URL a second time before asking for a new one.
                        self.buf = bytes?;
                        self.buf_start = self.pos;
                    } else { self.fetch(self.pos, true)?; }
                    self.read_initial(out.len())?;
                }
                self.prefetch();
                let off = (self.pos - self.buf_start) as usize;
                let n = out.len().min(self.buf.len().saturating_sub(off));
                if n == 0 {
                    return Err(io_err("stream error: interrupted audio byte range"));
                }
                out[..n].copy_from_slice(&self.buf[off..off + n]);
                self.pos += n as u64;
                Ok(n)
            }
        }
    }
}

impl Seek for HttpSource {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(p) => p as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
            SeekFrom::End(d) => match self.byte_len() {
                Some(t) => t as i128 + d as i128,
                None => return Err(io::Error::from(io::ErrorKind::Unsupported)),
            },
        };
        if target < 0 {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let target = target as u64;
        if !self.is_seekable() && target != self.pos {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        self.pos = target;
        Ok(target)
    }
}

/// Either an HTTP stream or a local file (`file://` URL or plain path).
pub enum AudioSource {
    Http(HttpSource),
    File(std::fs::File),
}

impl AudioSource {
    pub fn open(url: &str) -> io::Result<Self> {
        Self::open_cancellable(url, None)
    }

    pub fn open_cancellable(url: &str, cancel: Option<Arc<AtomicBool>>) -> io::Result<Self> {
        if url.starts_with("http://") || url.starts_with("https://") {
            if is_cancelled(cancel.as_ref()) { return Err(cancelled_err()); }
            if let Some(file) = completed_audio(url) {
                return Ok(Self::File(file));
            }
            join_prewarm(url, cancel.as_ref());
            HttpSource::open_cancellable(url, cancel).map(Self::Http)
        } else {
            let path = url.strip_prefix("file://").unwrap_or(url);
            // `file:///C:/x` -> `/C:/x` -> `C:/x` on Windows
            let b = path.as_bytes();
            let path = if cfg!(windows) && b.len() > 2 && b[0] == b'/' && b[2] == b':' {
                &path[1..]
            } else {
                path
            };
            std::fs::File::open(path).map(Self::File)
        }
    }
}

impl AudioSource {
    /// Asked right after opening: a cached start needed no request.
    pub fn delivery(&self, url: &str) -> Delivery {
        match self {
            Self::File(_) if url.starts_with("http") => Delivery::Cache,
            Self::File(_) => Delivery::File,
            Self::Http(h) if h.from_cache => Delivery::Cache,
            Self::Http(_) => Delivery::Network,
        }
    }
}

impl Read for AudioSource {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Http(h) => h.read(b),
            Self::File(f) => f.read(b),
        }
    }
}

impl Seek for AudioSource {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        match self {
            Self::Http(h) => h.seek(p),
            Self::File(f) => f.seek(p),
        }
    }
}

impl symphonia::core::io::MediaSource for AudioSource {
    fn is_seekable(&self) -> bool {
        match self {
            Self::Http(h) => h.is_seekable(),
            Self::File(_) => true,
        }
    }
    fn byte_len(&self) -> Option<u64> {
        match self {
            Self::Http(h) => h.byte_len(),
            Self::File(f) => f.metadata().ok().map(|m| m.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn media_errors_keep_companion_codes_and_distinguish_expired_sessions() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1/audio/youtube/id?sig=private", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (status, header, body) in [
                ("502 Bad Gateway", "x-glyph-error-code: GX-CMP-009\r\n", "private"),
                ("502 Bad Gateway", "", r#"{"code":"GX-CMP-010","message":"private"}"#),
                ("401 Unauthorized", "", r#"{"code":"token_expired","message":"private"}"#),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                stream.read(&mut request).unwrap();
                write!(stream, "HTTP/1.1 {status}\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let client = reqwest::blocking::Client::builder().no_proxy().build().unwrap();
        for (code, refresh_session) in [("GX-CMP-009", false), ("GX-CMP-010", false), ("GX-AUTH-002", true)] {
            let error = status_error(client.get(&url).send().unwrap(), true).to_string();
            assert_eq!(glyph_errors::extract_code(&error).as_deref(), Some(code));
            assert_eq!(server_refused(&error), !refresh_session);
            assert_eq!(crate::link_refused(&error), refresh_session);
            assert!(!error.contains("private"));
        }
        server.join().unwrap();
    }

    #[test]
    fn interrupted_range_resumes_without_replaying_prefix() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for (start, body) in [(0, ""), (0, "abcd"), (4, "efghij")] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = String::new();
                let mut reader = std::io::BufReader::new(&stream);
                while !request.ends_with("\r\n\r\n") {
                    assert_ne!(std::io::BufRead::read_line(&mut reader, &mut request).unwrap(), 0);
                }
                assert!(request.to_ascii_lowercase().contains(&format!("range: bytes={start}-")));
                if body.is_empty() {
                    write!(stream, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-9/10\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", 10 - start).unwrap();
            }
        });
        let mut source = HttpSource::open(&format!("http://{address}/song")).unwrap();
        let mut audio = Vec::new();
        source.read_to_end(&mut audio).unwrap();
        assert_eq!(audio, b"abcdefghij");
        server.join().unwrap();
    }

    #[test]
    fn interrupted_full_body_resumes_at_first_missing_byte() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut request = [0; 4096];
            let (mut stream, _) = listener.accept().unwrap();
            stream.read(&mut request).unwrap();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 3000000\r\nConnection: close\r\n\r\nabcd").unwrap();
            drop(stream);
            let (mut stream, _) = listener.accept().unwrap();
            let n = stream.read(&mut request).unwrap();
            assert!(String::from_utf8_lossy(&request[..n]).contains("bytes=4-"));
            write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 4-9/3000000\r\nContent-Length: 6\r\nConnection: close\r\n\r\nefghij").unwrap();
        });
        let mut source = HttpSource::open(&format!("http://{address}/song")).unwrap();
        source.prefetch_enabled = false;
        let mut audio = [0; 10];
        source.read_exact(&mut audio).unwrap();
        assert_eq!(&audio, b"abcdefghij");
        server.join().unwrap();
    }

    /// Tiny Range-capable server; verifies seeking + chunk refetch.
    #[test]
    fn continues_when_proxy_switches_from_range_to_full_body() {
        let data: Vec<u8> = (0..FIRST_CHUNK * 3 + 19).map(|i| (i % 251) as u8).collect();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let served = data.clone();
        let server = std::thread::spawn(move || {
            for (index, stream) in listener.incoming().take(2).enumerate() {
                let mut stream = stream.unwrap();
                let mut request = [0u8; 4096];
                stream.read(&mut request).unwrap();
                let (head, body) = if index == 0 {
                    (format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", FIRST_CHUNK - 1, served.len(), FIRST_CHUNK), &served[..FIRST_CHUNK as usize])
                } else {
                    (format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", served.len()), served.as_slice())
                };
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
            }
        });
        let mut source = HttpSource::open(&format!("http://{address}/song")).unwrap();
        source.seek(SeekFrom::End(-37)).unwrap();
        let mut tail = Vec::new();
        source.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, data[data.len() - 37..]);
        server.join().unwrap();
    }

    /// A busy server in the middle of a song is no reason to stop it.
    #[test]
    fn busy_server_is_asked_again_but_a_limit_is_final() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for reply in [
                "206 Partial Content\r\nContent-Range: bytes 0-9/30\r\nContent-Length: 10\r\n\r\n0123456789",
                "429 Too Many Requests\r\nContent-Type: text/plain;charset=UTF-8\r\nContent-Length: 17\r\n\r\nMedia unavailable",
                "206 Partial Content\r\nContent-Range: bytes 10-19/30\r\nContent-Length: 10\r\n\r\nabcdefghij",
                "429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                stream.read(&mut request).unwrap();
                stream.write_all(format!("HTTP/1.1 {}", reply.replacen("\r\n", "\r\nConnection: close\r\n", 1)).as_bytes()).unwrap();
            }
        });
        let mut source = HttpSource::open(&format!("http://{address}/v1/audio/youtube/busy")).unwrap();
        source.prefetch_enabled = false;
        let mut all = [0; 20];
        source.read_exact(&mut all).unwrap();
        assert_eq!(&all, b"0123456789abcdefghij");
        let limit = source.read(&mut all).unwrap_err().to_string();
        assert!(limit.contains("HTTP 429"), "{limit}");
        server.join().unwrap();
    }

    #[test]
    fn distant_seek_reads_before_its_range_finishes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (continue_tx, continue_rx) = std::sync::mpsc::channel();
        let (prefix_tx, prefix_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            stream.read(&mut request).unwrap();
            write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-9/100\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789").unwrap();
            drop(stream);
            let (mut stream, _) = listener.accept().unwrap();
            let n = stream.read(&mut request).unwrap();
            assert!(String::from_utf8_lossy(&request[..n]).contains("bytes=90-99"));
            write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 90-99/100\r\nContent-Length: 10\r\nConnection: close\r\n\r\nabc").unwrap();
            stream.flush().unwrap();
            let released = continue_rx.recv_timeout(Duration::from_secs(5)).is_ok();
            stream.write_all(b"defghij").unwrap();
            released
        });
        let client = std::thread::spawn(move || {
            let mut source = HttpSource::open(&format!("http://{address}/seek")).unwrap();
            source.seek(SeekFrom::Start(90)).unwrap();
            let mut prefix = [0; 3];
            source.read_exact(&mut prefix).unwrap();
            prefix_tx.send(prefix).unwrap();
            let mut tail = Vec::new();
            source.read_to_end(&mut tail).unwrap();
            tail
        });
        let prefix = prefix_rx.recv_timeout(Duration::from_secs(2));
        let _ = continue_tx.send(());
        assert_eq!(client.join().unwrap(), b"defghij");
        assert!(server.join().unwrap());
        assert_eq!(prefix.unwrap(), *b"abc");
    }

    #[test]
    fn first_range_decodes_before_download_finishes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (continue_tx, continue_rx) = std::sync::mpsc::channel();
        let (prefix_tx, prefix_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            stream.read(&mut request).unwrap();
            write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-9/10\r\nContent-Length: 10\r\nConnection: close\r\n\r\nabc").unwrap();
            stream.flush().unwrap();
            // A whole-range buffer would deadlock until this timeout.
            let released = continue_rx.recv_timeout(Duration::from_secs(5)).is_ok();
            stream.write_all(b"defghij").unwrap();
            released
        });
        let client = std::thread::spawn(move || {
            let mut source = HttpSource::open(&format!("http://{address}/slow-audio")).unwrap();
            let mut prefix = [0; 3];
            source.read_exact(&mut prefix).unwrap();
            prefix_tx.send(prefix).unwrap();
            // Already received bytes remain seekable during the download.
            source.seek(SeekFrom::Start(0)).unwrap();
            let mut all = Vec::new();
            source.read_to_end(&mut all).unwrap();
            all
        });
        let prefix = prefix_rx.recv_timeout(Duration::from_secs(2));
        let _ = continue_tx.send(());
        let all = client.join().unwrap();
        let released = server.join().unwrap();
        assert_eq!(prefix.unwrap(), *b"abc");
        assert!(released);
        assert_eq!(all, b"abcdefghij");
    }

    #[test]
    fn switches_later_ranges_to_completed_local_cache() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let url = format!("http://{address}/cached-audio");
        let data: Vec<u8> = (0..FIRST_CHUNK * 3 + 19).map(|i| (i % 251) as u8).collect();
        let path = std::env::temp_dir().join(format!("glyph-range-cache-{}-{}.bin", std::process::id(), address.port()));
        std::fs::write(&path, &data).unwrap();
        let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (lookup_url, lookup_path, lookup_ready) = (url.clone(), path.clone(), ready.clone());
        set_local_access_provider(std::sync::Arc::new(move |requested| (requested == lookup_url).then(|| (
            vec![("User-Agent".into(), "glyph-cache-test".into()), ("Authorization".into(), "must-not-forward".into())],
            lookup_ready.load(std::sync::atomic::Ordering::Relaxed).then(|| lookup_path.clone()),
        ))));
        let served = data.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let n = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..n]).to_ascii_lowercase();
            assert!(request.contains("user-agent: glyph-cache-test"));
            assert!(!request.contains("authorization:"));
            write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", FIRST_CHUNK - 1, served.len(), FIRST_CHUNK).unwrap();
            stream.write_all(&served[..FIRST_CHUNK as usize]).unwrap();
        });
        let mut source = HttpSource::open(&url).unwrap();
        server.join().unwrap();
        ready.store(true, std::sync::atomic::Ordering::Relaxed);
        source.seek(SeekFrom::End(-37)).unwrap();
        let mut tail = Vec::new();
        source.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, data[data.len() - 37..]);
        // The original server is now gone. Reopening must work from byte zero.
        let mut replay = AudioSource::open(&url).unwrap();
        assert!(matches!(replay, AudioSource::File(_)));
        let mut first = [0; 37];
        replay.read_exact(&mut first).unwrap();
        assert_eq!(first, data[..37]);
        drop(replay);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn prefetches_before_boundary_without_losing_or_repeating_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let url = format!("http://{address}/song");
        let account_url = url.clone();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        set_account_access_provider(Arc::new(move |u| (u == account_url).then(|| {
            format!("token{}", calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst))
        })));
        let data: Vec<u8> = (0..FIRST_CHUNK + CHUNK).map(|i| (i % 251) as u8).collect();
        let served = data.clone();
        let (requested, received) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let cut = FIRST_CHUNK as usize + 64 * 1024;
            for (index, start) in [0, FIRST_CHUNK as usize, cut].into_iter().enumerate() {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 4096];
                let n = stream.read(&mut request).unwrap();
                let headers = String::from_utf8_lossy(&request[..n]).to_ascii_lowercase();
                assert!(headers.contains(&format!("authorization: bearer token{index}")));
                assert!(headers.contains(&format!("range: bytes={start}-")));
                let end = if index == 0 { FIRST_CHUNK as usize } else { served.len() };
                if index == 1 {
                    requested.send(()).unwrap();
                    // Model a slow tunnel while the decoder still owns its first block.
                    std::thread::sleep(Duration::from_millis(150));
                }
                write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", start, end-1, served.len(), end-start).unwrap();
                // The first prefetch disconnects after 64 KiB. Only the
                // unread suffix should be requested again.
                let sent_end = if index == 1 { cut } else { end };
                stream.write_all(&served[start..sent_end]).unwrap();
            }
        });
        let mut source = HttpSource::open(&url).unwrap();
        let mut first = [0u8; 1];
        source.read_exact(&mut first).unwrap();
        // The refill starts before the first block is consumed.
        received.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut actual = first.to_vec();
        source.read_to_end(&mut actual).unwrap();
        assert_eq!(actual, data);
        server.join().unwrap();
    }
}

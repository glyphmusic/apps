//! Account, profile, privacy and the Glyph server: the commands of
//! Settings > Account / Profile / Server, library sync with the server
//! (src/app/account_library.rs, src/ui/account.rs) and the account's device
//! list with remote playback (src/app/account_devices.rs).
//!
//! `Acct` holds the account's own state. One background task (`run`) syncs the
//! library, switches the library on sign-in / sign-out and keeps the remote
//! playback line to the other devices of the account.

use crate::controller::Core;
use glyph_audio::Status;
use glyph_core::account::{is_signed_out, Stored};
use glyph_core::server_client::{server_error, PlaybackLive};
use glyph_core::{Backend, Config, Library};
use glyph_protocol::playback::{AudioFx, Command, Live, Output, Receipt, Send as PlaySend, State as PlayState};
use glyph_protocol::{AccountPatch, LoginPollResponse, LoginStartResponse, ProfileLink, ProfilePatch, ProfileSettings, Track};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

type Res<T = ()> = Result<T, String>;
type C<'a> = &'a Arc<Core>;

/// How often a signed-in app syncs on its own.
const SYNC_EVERY: Duration = Duration::from_secs(5 * 60);
/// Quiet time after a library change before it is pushed.
const SYNC_DEBOUNCE: Duration = Duration::from_secs(2);
/// Recent songs for the profile are sent this long after the last change.
const RECENT_DEBOUNCE: Duration = Duration::from_secs(5);
const RECENT_SHOWN: usize = 20;
/// Most played songs sent to the profile.
const TOP_SHOWN: usize = 10;
/// The song playing now is sent again this often (the server keeps it 10 min).
const NOW_REFRESH: Duration = Duration::from_secs(4 * 60);

/// The most played songs of all time (listening stats of every device).
/// Most listened artists (all time), for the profile.
fn top_artist_names(core: &Core) -> Vec<String> {
    use glyph_core::stats::{self, Range, When};
    let summary = core.st().library.stats.summary(Range::All, When::now());
    stats::top_artists(&summary, TOP_SHOWN).into_iter().map(|(name, _)| name).collect()
}

fn top_tracks(core: &Core) -> Vec<Track> {
    use glyph_core::stats::{self, Range, When};
    let summary = core.st().library.stats.summary(Range::All, When::now());
    stats::top_tracks(&summary, TOP_SHOWN).into_iter().map(|t| t.track).collect()
}
/// Last report older than this: waiting commands are refused.
const STALE_POLL: Duration = Duration::from_secs(25);
/// A received transfer is confirmed after this at the latest.
const TRANSFER_ACK_MAX: Duration = Duration::from_secs(18);
/// The controlled device may miss reports this long.
const OUTPUT_GRACE: Duration = Duration::from_secs(20);
/// Play / pause / seek / volume sent to the controlled device shows this long.
const OUTPUT_OPTIMISTIC: Duration = Duration::from_secs(6);
/// Rapid volume slider drags are coalesced to at most one send per window.
const VOLUME_COALESCE: Duration = Duration::from_millis(80);
/// Polls failing in a row before the device list is given up.
const POLL_FAILURES: u32 = 3;
/// Poll interval while device states arrive over the live line.
const LIVE_POLL: u64 = 30;
/// A controlled song's position runs on this long without news.
const POSITION_RUN_ON: Duration = Duration::from_secs(40);

// ------------------------------------------------------------------ state

struct LiveLine {
    reports: tokio::sync::mpsc::Sender<PlayState>,
    commands: tokio::sync::mpsc::Sender<(String, Command)>,
}

#[derive(Default)]
struct Inner {
    merge_pending: bool,
    signing_out: bool,
    syncing: bool,
    /// Bumped on every library change; a debounced sync only runs if unchanged.
    sync_gen: u64,
    sync_failures: u32,
    sync_pending: usize,
    /// Unix ms.
    last_sync: Option<u64>,
    sync_error: Option<String>,
    available: Option<(bool, Instant)>,
    /// Sign-ins that wait for approval (the UI only knows the id).
    logins: HashMap<String, LoginStartResponse>,
    /// Profile pictures as data URLs, by hash.
    images: HashMap<String, String>,
    /// Website icons as data URLs by host (`None`: the site has none).
    favicons: HashMap<String, Option<String>>,
    own_avatar: Option<String>,
    settings: Option<ProfileSettings>,
    recent_gen: u64,
    recent_sent: Vec<String>,
    /// Keys of the most played songs last sent to the profile.
    top_sent: Vec<String>,
    /// Top artist names last sent to the profile.
    artists_sent: Vec<String>,
    /// Song playing now last sent to the profile ("" = stopped) and when.
    now_sent: Option<(String, Instant)>,

    // remote playback
    outputs: Vec<Output>,
    target: Option<String>,
    live: Option<LiveLine>,
    live_inbox: Vec<Live>,
    live_closed: bool,
    live_since: Option<Instant>,
    live_states: bool,
    live_ready: bool,
    live_connecting: bool,
    live_checked: Option<Instant>,
    live_failures: u32,
    reported: Option<(PlayState, Instant)>,
    state_at: Option<Instant>,
    seen: BTreeMap<String, Option<String>>,
    transfer_ack: Option<String>,
    transfer_ack_at: Option<Instant>,
    transfer_to: Option<String>,
    error: Option<String>,
    error_at: Option<String>,
    playing_hint: Option<(bool, Instant)>,
    position_hint: Option<(u64, Instant)>,
    volume_hint: Option<(f32, Instant)>,
    pending_volume: Option<(String, f32)>,
    last_volume_sent: Option<Instant>,
    volume_timer_armed: bool,
    audio_fx_hint: Option<(Option<AudioFx>, Instant)>,
    pending_audio_fx: Option<(String, AudioFx)>,
    last_audio_fx_sent: Option<Instant>,
    audio_fx_timer_armed: bool,
    failures: u32,
    missing_since: Option<Instant>,
    checked: Option<Instant>,
    received: Option<Instant>,
    busy: bool,
    commands: Vec<std::sync::mpsc::Receiver<anyhow::Result<()>>>,
    /// Position and play state to restore once a moved song has loaded.
    resume: Option<(u64, bool, Instant)>,
}

pub struct Acct {
    core: Arc<Core>,
    m: Mutex<Inner>,
    sync_wake: tokio::sync::Notify,
    playback_wake: Arc<tokio::sync::Notify>,
}

static JAM_ACTIVE: AtomicBool = AtomicBool::new(false);
static DEVICES_OPEN: AtomicBool = AtomicBool::new(false);
static ON_DEVICES: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Called once at start-up from `glyph_app::setup`.
pub fn setup(core: &Arc<Core>) {
    glyph_audio::http::set_account_access_provider(Arc::new(glyph_core::account::media_access));
    let acc = Arc::new(Acct {
        core: core.clone(),
        m: Mutex::new(Inner::default()),
        sync_wake: tokio::sync::Notify::new(),
        playback_wake: Arc::new(tokio::sync::Notify::new()),
    });
    core.set_acct(acc.clone());
    crate::rt::spawn(acc.run());
}

/// Wakes account sync and remote playback after the server reconnects.
pub fn wake_reconnect(core: &Core) {
    if let Some(acc) = acct(core) {
        {
            let mut g = acc.g();
            g.sync_failures = 0;
            g.live_failures = 0;
            g.live_checked = None;
            g.checked = None;
        }
        acc.sync_wake.notify_one();
        acc.playback_wake.notify_one();
    }
    crate::mcp_tools::wake_reconnect();
}

fn acct(core: &Core) -> Option<Arc<Acct>> {
    core.acct()
}

fn need_acct(core: &Core) -> Res<Arc<Acct>> {
    core.acct().ok_or_else(|| "account not ready".to_string())
}

// ------------------------------------------------------------------ hooks for controller.rs / jam.rs / the device list

/// The signed-in account for `snapshot()` and the "account" event (`null` signed out).
pub fn account_json(core: &Core) -> Value {
    match acct(core) {
        Some(a) => a.account_value(),
        None => Value::Null,
    }
}

/// The library changed (call from `Core::library_changed`): syncs soon and
/// sends the recent songs to the profile.
pub fn library_changed(core: &Core) {
    if let Some(a) = acct(core) {
        a.schedule_sync();
        a.profile_recent_changed();
    }
}

/// Settings changed (call from `Core::config_changed`): syncs soon if a synced
/// setting actually differs from the last agreed state.
pub fn config_changed(core: &Core) {
    crate::mcp_tools::wake_reconnect();
    if let Some(a) = acct(core) {
        if let Some(b) = core.backend() {
            if b.account().is_some() {
                a.schedule_sync();
            }
        }
    }
}

/// A jam runs (this app takes no remote commands then). Call from jam.rs.
pub fn set_jam_active(on: bool) {
    JAM_ACTIVE.store(on, Ordering::Relaxed);
}

/// The Connect panel is open (devices are polled more often).
pub fn set_devices_open(on: bool) {
    DEVICES_OPEN.store(on, Ordering::Relaxed);
}

/// Local playback or queue state changed: wakes remote state reporting at once.
pub fn playback_state_changed(core: &Core) {
    if let Some(a) = acct(core) {
        a.playback_wake.notify_one();
    }
}

/// True when the live playback WebSocket is connected and ready for pushes.
pub fn is_live_ready(core: &Core) -> bool {
    acct(core).is_some_and(|a| {
        let g = a.g();
        g.live.is_some() && g.live_ready
    })
}

/// The Connect panel opened or closed (the UI calls this).
pub fn account_devices_open(core: C<'_>, open: bool) {
    set_devices_open(open);
    if open {
        // Look again at once.
        if let Some(acc) = core.acct() {
            acc.g().checked = None;
            acc.playback_wake.notify_one();
        }
    }
}

/// A song is about to start: while another Glyph app is controlled it is
/// sent there instead (`true` = handled, do not play here). Call at the top
/// of `Core::start_track`.
pub fn route_play(core: &Core, track: &Track) -> bool {
    control(core, Command::Transfer { tracks: vec![track.clone()], index: 0, position_ms: 0, playing: true })
}

/// The controlled Glyph app is let go and stopped (another output is chosen).
pub fn release_output(core: &Core) {
    if let Some(a) = acct(core) {
        let controlled = a.g().target.is_some();
        if controlled {
            a.control(Command::Stop);
            a.g().target = None;
            core.emit_queue();
        }
    }
}

/// A song moved here could not be found: the sender hears about it.
pub fn resolve_failed(core: &Core) {
    if let Some(a) = acct(core) {
        a.g().resume = None;
        a.finish_transfer(Some("No playable source on target device".to_string()));
    }
}

/// A song moved here is still starting.
pub fn transfer_pending(core: &Core) -> bool {
    acct(core).is_some_and(|a| {
        let g = a.g();
        g.transfer_ack.is_some() || g.resume.is_some()
    })
}

/// Registers what to do when the account's devices changed (re-emit "devices").
pub fn on_devices_changed(f: impl Fn() + Send + Sync + 'static) {
    let _ = ON_DEVICES.set(Box::new(f));
}

fn devices_changed() {
    if let Some(f) = ON_DEVICES.get() {
        f();
    }
}

/// Other Glyph apps of the account as `DeviceX` entries (kind "account").
pub fn devices_json(core: &Core) -> Vec<Value> {
    let Some(a) = acct(core) else { return Vec::new() };
    let g = a.g();
    g.outputs
        .iter()
        // Watches only control the others and never play: not a place to send music.
        .filter(|o| !o.device.current && !o.device.platform.eq_ignore_ascii_case("wearos"))
        .map(|o| {
            let track = o.state.track.as_ref().map(|t| format!("{} · {}", t.artist, t.title));
            json!({
                "id": o.device.id,
                "name": o.device.name,
                "kind": "account",
                "active": g.target.as_ref() == Some(&o.device.id),
                "offline": !o.online,
                "platform": o.device.platform.to_lowercase(),
                "playing": o.online && o.state.playing,
                "track": track,
                "busy": !o.state.available,
                "connecting": g.transfer_to.as_ref() == Some(&o.device.id),
                "error": if g.error_at.as_ref() == Some(&o.device.id) { g.error.clone() } else { None },
            })
        })
        .collect()
}

/// This app controls another device: what the player bar should show.
#[derive(Debug, Clone, Serialize)]
pub struct RemotePlayer {
    pub device: String,
    pub track: Option<Track>,
    pub playing: bool,
    /// Seconds.
    pub position: f64,
    pub duration: Option<f64>,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: String,
    pub error: Option<String>,
    pub audio_fx: Option<AudioFx>,
}

pub fn remote_player(core: &Core) -> Option<RemotePlayer> {
    let a = acct(core)?;
    let g = a.g();
    let id = g.target.as_ref()?;
    let o = g.outputs.iter().find(|o| &o.device.id == id)?;
    let playing = g.playing_hint.filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC).map_or(o.state.playing, |(p, _)| p);
    let volume = g.volume_hint.filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC).map_or(o.state.volume, |(v, _)| v);
    let audio_fx = g.audio_fx_hint.filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC).map_or(o.state.audio_fx, |(fx, _)| fx);
    Some(RemotePlayer {
        device: o.device.name.clone(),
        track: o.state.track.clone(),
        playing,
        position: a.output_position(&g, o).as_secs_f64(),
        duration: o.state.duration_ms.map(|d| d as f64 / 1000.0),
        volume,
        shuffle: o.state.shuffle,
        repeat: if o.state.repeat.is_empty() { "off".into() } else { o.state.repeat.clone() },
        error: g.error.clone(),
        audio_fx,
    })
}

/// Queue snapshot of the currently controlled remote device, shaped like `dto::queue`.
pub fn remote_queue(core: &Core) -> Option<Value> {
    let a = acct(core)?;
    let g = a.g();
    let id = g.target.as_ref()?;
    let o = g.outputs.iter().find(|o| &o.device.id == id)?;
    let current = o.state.track.clone();
    let index = current.as_ref().map(|_| 0usize);
    let mut items = Vec::with_capacity(usize::from(current.is_some()) + o.state.upcoming.len());
    if let Some(t) = current {
        items.push(t);
    }
    items.extend(o.state.upcoming.iter().cloned());
    let user = o.state.manual_len.min(o.state.upcoming.len());
    Some(json!({
        "items": items,
        "index": index,
        "user": user,
        "context": o.state.context,
    }))
}

/// Translates a UI queue index into a 0-based index into the remote device's `upcoming` list.
pub fn remote_upcoming_index(core: &Core, ui_index: usize) -> Option<usize> {
    let a = acct(core)?;
    let g = a.g();
    let id = g.target.as_ref()?;
    let o = g.outputs.iter().find(|o| &o.device.id == id)?;
    let first = usize::from(o.state.track.is_some());
    let i = ui_index.checked_sub(first)?;
    (i < o.state.upcoming.len()).then_some(i)
}

/// Another signed-in device of the account that is currently playing music,
/// for Desktop Discord Rich Presence relay. Prefers the controlled target
/// device if it is playing; otherwise picks the first online playing device.
pub fn remote_playing_for_discord(core: &Core) -> Option<(Track, bool, Duration, Option<glyph_protocol::playback::JamParty>)> {
    let a = acct(core)?;
    let g = a.g();
    let pick = g
        .target
        .as_ref()
        .and_then(|id| g.outputs.iter().find(|o| !o.device.current && o.online && &o.device.id == id && o.state.playing && o.state.track.is_some()))
        .or_else(|| g.outputs.iter().find(|o| !o.device.current && o.online && o.state.playing && o.state.track.is_some()))?;
    let track = pick.state.track.clone()?;
    let pos = a.output_position(&g, pick);
    Some((track, true, pos, pick.state.jam.clone()))
}

/// Name of an online desktop Glyph device in the same account (used by mobile
/// Discord settings to show whether Desktop Relay is currently reachable).
pub fn desktop_relay_online(core: &Core) -> Option<String> {
    let a = acct(core)?;
    let g = a.g();
    g.outputs
        .iter()
        .find(|o| {
            !o.device.current
                && o.online
                && matches!(
                    o.device.platform.to_ascii_lowercase().as_str(),
                    "windows" | "macos" | "linux"
                )
        })
        .map(|o| o.device.name.clone())
}

/// True while another device of the account is controlled.
pub fn controlling(core: &Core) -> bool {
    acct(core).is_some_and(|a| a.g().target.is_some())
}

/// Sends `command` to the controlled device; false when none is controlled
/// (then the caller acts on the local player).
pub fn control(core: &Core, command: Command) -> bool {
    acct(core).is_some_and(|a| a.control(command))
}

/// A click on a Glyph device of the account: moves playback there, or takes
/// over what plays there.
pub fn connect_output(core: &Core, id: String) {
    if let Some(a) = acct(core) {
        a.connect_output(id);
    }
}

/// Back to this computer. True when an account device was controlled.
pub fn use_local(core: &Core) -> bool {
    acct(core).is_some_and(|a| a.use_local())
}

/// Snapshot of known account devices (`outputs`) and the currently controlled device id.
pub fn outputs_snapshot(core: &Core) -> (Vec<Output>, Option<String>) {
    let Some(a) = acct(core) else { return (Vec::new(), None) };
    let g = a.g();
    (g.outputs.clone(), g.target.clone())
}

/// Switches this app into remote-control mode for account device `id`.
pub fn select_output_now(core: &Core, id: String) {
    if let Some(a) = acct(core) {
        a.select_output(id);
    }
}

/// The player failed (call from the player-event pump): a moved song that
/// could not start is reported to the sender.
pub fn player_error(core: &Core, error: &str) {
    if let Some(a) = acct(core) {
        a.finish_transfer(Some(error.to_string()));
    }
}

// ------------------------------------------------------------------ small helpers

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn track_key(t: &Track) -> String {
    glyph_core::dedupe::track_key(t)
}

/// Short code the UI maps to a text (`account-state.svelte.ts` CODES).
fn code(e: &anyhow::Error) -> String {
    if is_signed_out(e) {
        return "signed_out".into();
    }
    let m = e.to_string();
    if matches!(m.as_str(), "login_failed" | "password_too_short" | "password_too_long" | "wrong_password" | "no_password" | "bad_salt") {
        return m;
    }
    match server_error(e) {
        Some((404, _)) => "not_found".into(),
        Some((_, "account_full")) => "account_full".into(),
        Some((413, _)) => "too_big".into(),
        Some((_, c))
            if matches!(c, "login_failed" | "device_limit" | "handle_taken" | "handle_invalid" | "handle_reserved" | "handle_cooldown" | "too_many_devices" | "not_found" | "rate_limited") =>
        {
            c.to_string()
        }
        _ => "generic".into(),
    }
}

fn err(e: anyhow::Error) -> String {
    code(&e)
}

fn offline() -> String {
    "backend_offline".into()
}

// i18n for the few texts Rust sends as words (errors in the status); the UI
// translates everything else from keys.

const EN: &str = include_str!("../../../assets/i18n/en.toml");

fn table(lang: &str) -> &'static str {
    match lang {
        "de" => include_str!("../../../assets/i18n/de.toml"),
        "ru" => include_str!("../../../assets/i18n/ru.toml"),
        "es" => include_str!("../../../assets/i18n/es.toml"),
        "fr" => include_str!("../../../assets/i18n/fr.toml"),
        "pt" => include_str!("../../../assets/i18n/pt.toml"),
        "it" => include_str!("../../../assets/i18n/it.toml"),
        "pl" => include_str!("../../../assets/i18n/pl.toml"),
        "tr" => include_str!("../../../assets/i18n/tr.toml"),
        "uk" => include_str!("../../../assets/i18n/uk.toml"),
        "af" => include_str!("../../../assets/i18n/af.toml"),
        _ => EN,
    }
}

fn lookup(src: &str, key: &str) -> Option<String> {
    for line in src.lines() {
        let Some(rest) = line.strip_prefix('"') else { continue };
        let Some((k, v)) = rest.split_once("\" = \"") else { continue };
        if k != key {
            continue;
        }
        let v = v.trim_end().strip_suffix('"')?;
        let mut out = String::new();
        let mut it = v.chars();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            }
        }
        return Some(out);
    }
    None
}

fn tr(core: &Core, key: &str) -> String {
    let mut lang = core.st().config.language.trim().to_lowercase();
    if lang.is_empty() {
        lang = ["LC_ALL", "LANGUAGE", "LANG"].iter().find_map(|k| std::env::var(k).ok()).unwrap_or_default().chars().take(2).collect::<String>().to_lowercase();
    }
    lookup(table(&lang), key).or_else(|| lookup(EN, key)).unwrap_or_else(|| key.to_string())
}

fn trf(core: &Core, key: &str, vars: &[(&str, &str)]) -> String {
    let mut s = tr(core, key);
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// Text of an error for the status lines (account.rs err_text).
fn err_text(core: &Core, e: &anyhow::Error) -> String {
    let key = match code(e).as_str() {
        "login_failed" => "account.err.login",
        "password_too_short" => "account.err.pw_short",
        "password_too_long" => "account.err.pw_long",
        "wrong_password" => "account.err.wrong_password",
        "no_password" => "account.library.escrow.nopw_desc",
        "bad_salt" => "privacy.event.bad_salt",
        "signed_out" => "account.signed_out",
        "device_limit" => "account.err.device_limit",
        "handle_taken" => "account.err.taken",
        "handle_invalid" => "account.err.invalid",
        "handle_reserved" => "account.err.reserved",
        "handle_cooldown" => "account.err.cooldown",
        "too_many_devices" => "account.err.too_many",
        "not_found" => "account.err.code",
        "rate_limited" => "account.err.slow",
        "account_full" => "account.storage.full",
        _ => "account.err.generic",
    };
    let gx = glyph_core::errors::classify(e, glyph_errors::codes::GX_SYNC_001);
    glyph_errors::append_code(tr(core, key), &gx)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(d: &[u8]) -> String {
    let mut out = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn data_url(path: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let mime = match glyph_core::sync::image_ext(&bytes) {
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "image/jpeg",
    };
    Some(format!("data:{mime};base64,{}", b64_encode(&bytes)))
}

fn official(cfg: &Config) -> bool {
    cfg.effective_server_url().trim_end_matches('/').eq_ignore_ascii_case(glyph_core::config::DEFAULT_SERVER_URL)
}

/// The signed-in account; before the backend is up, read from disk.
fn stored(core: &Core) -> Option<Stored> {
    if let Some(b) = core.backend() {
        return b.account();
    }
    let s: Stored = serde_json::from_slice(&std::fs::read(glyph_core::paths::data_dir().join("account.json")).ok()?).ok()?;
    let server = core.st().config.effective_server_url().trim_end_matches('/').to_string();
    (s.server.trim_end_matches('/') == server).then_some(s)
}

// ------------------------------------------------------------------ the Acct

impl Acct {
    fn g(&self) -> MutexGuard<'_, Inner> {
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn account_value(&self) -> Value {
        match stored(&self.core) {
            Some(s) => {
                let g = self.g();
                json!({ "handle": s.account.handle, "name": null, "avatar": g.own_avatar.clone(), "merge_pending": g.merge_pending, "supporter_tier": g.settings.as_ref().and_then(|p| p.supporter_tier) })
            }
            None => Value::Null,
        }
    }

    fn emit_account(&self) {
        self.core.emit("account", self.account_value());
    }

    /// The background task: waits for the backend, then syncs, keeps the
    /// library of the signed-in account and the remote playback line.
    async fn run(self: Arc<Self>) {
        while self.core.backend().is_none() {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        self.emit_account();
        self.refresh_avatar();
        let me = self.clone();
        crate::rt::spawn(async move {
            loop {
                me.sync_now().await;
                let delay = {
                    let failures = me.g().sync_failures;
                    if failures > 0 {
                        Duration::from_secs((5u64 << failures.min(6)).min(300))
                    } else if me.core.st().config.storage.data_saver {
                        SYNC_EVERY * 4
                    } else {
                        SYNC_EVERY
                    }
                };
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = me.sync_wake.notified() => {}
                }
            }
        });
        loop {
            self.ensure_library().await;
            self.tick_outputs();
            self.tick_resume();
            self.tick_profile_now();
            let hidden = self.core.is_ui_hidden();
            let active = {
                let g = self.g();
                g.target.is_some() || g.transfer_to.is_some() || g.resume.is_some()
            };
            let delay = if hidden && !active {
                Duration::from_secs(2)
            } else {
                Duration::from_millis(500)
            };
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = self.core.wait_ui_change() => {}
                _ = self.playback_wake.notified() => {}
            }
        }
    }

    fn alarms(&self) {
        let server = self.core.st().config.effective_server_url().to_string();
        for e in glyph_core::privacy::take_unseen_alarms(&server) {
            let key = format!("privacy.event.{}", e.code);
            self.core.emit("toast", json!({ "text": key, "key": key, "vars": { "detail": e.detail }, "kind": "info" }));
        }
    }

    /// Own picture for the app's account badge.
    fn refresh_avatar(self: &Arc<Self>) {
        let me = self.clone();
        crate::rt::spawn(async move {
            let Some(b) = me.core.backend() else { return };
            let Some(acc) = b.account() else {
                me.g().own_avatar = None;
                return;
            };
            if let Ok(s) = b.profile_settings().await {
                let url = match &s.avatar {
                    Some(sha) => me.image_url(&b, &acc.account.handle, sha).await,
                    None => None,
                };
                let mut g = me.g();
                g.own_avatar = url;
                g.settings = Some(s);
            }
            me.emit_account();
        });
    }

    async fn image_url(&self, b: &Arc<Backend>, handle: &str, sha: &str) -> Option<String> {
        if let Some(u) = self.g().images.get(sha) {
            return Some(u.clone());
        }
        let path = b.profile_image(handle, sha).await.ok()?;
        let url = crate::rt::spawn_blocking(move || data_url(&path)).await.ok().flatten()?;
        let mut g = self.g();
        if g.images.len() > 128 {
            g.images.clear();
        }
        g.images.insert(sha.to_string(), url.clone());
        Some(url)
    }

    // ---- library of the account (account_library.rs) ----

    /// Sign-in writes the guest's settings and a marker, so the guest's data
    /// can be merged into the account afterwards.
    fn prepare_sign_in(&self) -> Result<(), String> {
        let (mut guest, server) = {
            let st = self.core.st();
            (st.config.clone(), st.config.effective_server_url().to_string())
        };
        guest.keys = guest.persisted_keys();
        glyph_core::paths::write_json(&glyph_core::paths::data_dir().join("guest-settings.json"), &guest).map_err(|e| e.to_string())?;
        glyph_core::paths::write_json(&glyph_core::account::guest_merge_marker(), &json!({ "server": server })).map_err(|e| e.to_string())
    }

    async fn ensure_library(self: &Arc<Self>) {
        let Some(b) = self.core.backend() else { return };
        let (merge_pending, signing_out) = {
            let g = self.g();
            (g.merge_pending, g.signing_out)
        };
        let acc = b.account();
        if merge_pending && !signing_out && acc.is_none() {
            self.leave().await;
            return;
        }
        if signing_out || merge_pending {
            return;
        }
        let accounts = glyph_core::paths::data_dir().join("accounts");
        let path = self.core.st().library.storage_path.0.clone();
        let in_accounts = path.as_ref().is_some_and(|p| p.starts_with(&accounts));
        match acc {
            Some(a) if glyph_core::account::guest_merge_pending(&a.server) => self.enter().await,
            None if in_accounts => self.leave().await,
            Some(a) if in_accounts && path.as_ref() != Some(&glyph_core::account::library_path_for(&a)) => {
                if let Err(e) = self.choose_merge(false).await {
                    tracing::warn!(error = %e, "account library switch");
                }
            }
            _ => {}
        }
    }

    /// Signed in: if no other account has been on this device before, local
    /// guest data is merged automatically; otherwise with local data the user
    /// chooses (merge or not), or the account's library is taken at once.
    async fn enter(self: &Arc<Self>) {
        self.g().merge_pending = true;
        let auto_merge = self
            .core
            .backend()
            .and_then(|b| b.account())
            .is_some_and(|a| !glyph_core::account::has_other_account_on_device(&a));
        let has_data = !glyph_core::sync::snapshot(&self.core.st().library, &[]).items.is_empty();
        if has_data && !auto_merge {
            self.emit_account();
            // The merge question opens by itself (Settings > Account).
            self.core.emit("account_merge", json!({ "needed": true }));
        } else if let Err(e) = self.choose_merge(auto_merge).await {
            tracing::warn!(error = %e, "account library switch");
        }
    }

    async fn choose_merge(self: &Arc<Self>, merge: bool) -> Result<(), String> {
        let core = &self.core;
        {
            let mut g = self.g();
            if g.signing_out {
                return Ok(());
            }
            g.merge_pending = true;
        }
        let fail = |e: String| {
            core.emit("account", self.account_value());
            e
        };
        let from_guest = {
            let st = core.st();
            let guest = st.library.storage_path.0.as_ref() == Some(&Library::guest_path());
            if guest {
                if let Err(e) = st.library.save() {
                    tracing::warn!(error = %e, "guest library: save failed");
                }
            }
            guest
        };
        if from_guest {
            core.save_playback_now();
        }
        let Some(b) = core.backend() else { return Err(offline()) };
        let Some(acc) = b.account() else { return Ok(()) };
        let path = glyph_core::account::library_path_for(&acc);
        let mut lib = Library::load_from(&path).map_err(|e| fail(e.to_string()))?;
        lib.load_local_playlists().map_err(|e| fail(e.to_string()))?;
        if merge {
            // Kept until a fresh account pull has completed.
            let st = core.st();
            st.library.save_to(&path.with_file_name("pending-guest.json")).map_err(|e| fail(e.to_string()))?;
        } else {
            let source = glyph_core::paths::read_json::<Config>(&path.with_file_name("settings.json")).unwrap_or_default();
            let mut cfg = core.st().config.clone();
            glyph_core::settings_sync::restore_local_preferences(&mut cfg, &source);
            cfg.save().map_err(|e| fail(e.to_string()))?;
            adopt_config(core, cfg, true).await;
        }
        lib.save_to(&path).map_err(|e| fail(e.to_string()))?;
        if let Err(e) = std::fs::remove_file(glyph_core::account::guest_merge_marker()) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(fail(e.to_string()));
            }
        }
        core.st().library = lib;
        if core.st().current.is_none() {
            let sess = glyph_core::PlaybackSession::load_for(&path);
            core.restore_playback_session(sess);
            crate::discover::reset_stats_pending(core);
            core.emit_queue();
            core.emit_player();
        } else {
            core.playback_changed();
        }
        {
            let mut g = self.g();
            g.merge_pending = false;
            g.last_sync = None;
        }
        b.reset_library_sync();
        core.library_changed();
        self.emit_account();
        self.refresh_avatar();
        self.spawn_sync();
        // Home and the other feeds are for the account now.
        core.emit("account_reset", json!({ "signed_in": true }));
        crate::commands::reload_feeds(&self.core);
        Ok(())
    }

    /// Signed out: the guest's library and settings come back, what plays stops.
    async fn leave(self: &Arc<Self>) {
        let core = &self.core;
        let _ = std::fs::remove_file(glyph_core::account::guest_merge_marker());
        crate::discover::flush_stats(core);
        core.save_playback_now();
        {
            let st = core.st();
            if let Err(e) = st.library.save() {
                tracing::warn!(error = %e, "library: save failed");
            }
            if let Some(path) = st.library.storage_path.0.as_ref().filter(|p| p.starts_with(glyph_core::paths::data_dir().join("accounts"))) {
                let mut cfg = st.config.clone();
                cfg.keys = cfg.persisted_keys();
                if let Err(e) = glyph_core::paths::write_json(&path.with_file_name("settings.json"), &cfg) {
                    tracing::warn!(error = %e, "account settings cache");
                }
            }
        }
        let source = glyph_core::paths::read_json::<Config>(&glyph_core::paths::data_dir().join("guest-settings.json")).unwrap_or_default();
        let mut cfg = core.st().config.clone();
        glyph_core::settings_sync::restore_local_preferences(&mut cfg, &source);
        if let Err(e) = cfg.save() {
            tracing::warn!(error = %e, "guest settings");
        }
        adopt_config(core, cfg, true).await;
        {
            let mut g = self.g();
            g.sync_gen += 1;
            g.signing_out = false;
            g.merge_pending = false;
            g.syncing = false;
            g.sync_failures = 0;
            g.sync_pending = 0;
            g.last_sync = None;
            g.own_avatar = None;
            g.settings = None;
            g.recent_sent.clear();
            g.top_sent.clear();
            g.now_sent = None;
            g.artists_sent.clear();
            g.logins.clear();
            self.reset_remote(&mut g);
        }
        // A jam is left with the account (the host ends it for everyone).
        crate::jam::leave_for_sign_out(core);
        if let Some(p) = &core.player {
            p.stop();
        }
        let guest_session = {
            let mut st = core.st();
            st.queue.clear();
            st.current = None;
            st.resolving = false;
            st.context = None;
            st.playing_from = None;
            st.recent_artist_ctx = None;
            st.listen_counted = false;
            st.restored_pos = None;
            st.restored_duration = None;
            st.resume_at = None;
            st.hold_play = false;
            st.loop_ab = None;
            st.error = None;
            st.preloaded = None;
            st.preload_attempt = None;
            let guest_path = Library::guest_path();
            let mut lib = match Library::load_from(&guest_path) {
                Ok(l) => l,
                Err(e) => {
                    tracing::warn!(error = %e, "guest library");
                    let mut l = Library::default();
                    l.storage_path.0 = Some(guest_path);
                    l
                }
            };
            if let Err(e) = lib.load_local_playlists() {
                tracing::warn!(error = %e, "local playlists");
            }
            st.library = lib;
            st.library.storage_path.0.as_deref().and_then(glyph_core::PlaybackSession::load_for)
        };
        core.restore_playback_session(guest_session);
        core.emit_library();
        core.emit_queue();
        core.emit_player();
        core.emit("account", Value::Null);
        crate::discover::reset_stats_pending(core);
        // The UI goes back to Home and loads the guest's feeds.
        core.emit("account_reset", json!({ "signed_in": false }));
        crate::commands::reload_feeds(&self.core);
        devices_changed();
    }

    // ---- sync (ui/account.rs) ----

    fn spawn_sync(self: &Arc<Self>) {
        let me = self.clone();
        crate::rt::spawn(async move { me.sync_now().await });
    }

    /// A sync after `delay`, if `check` still holds then.
    fn sync_later(self: &Arc<Self>, delay: Duration, check: Box<dyn Fn(&Acct) -> bool + Send>) {
        let me = self.clone();
        crate::rt::spawn(async move {
            tokio::time::sleep(delay).await;
            if check(&me) {
                me.sync_now().await;
            }
        });
    }

    fn sync_pending_count(&self, b: &Arc<Backend>) -> usize {
        let wanted = b.sync_wanted_downloads();
        let vault = b.settings_vault();
        let st = self.core.st();
        let snap = glyph_core::sync::snapshot(&st.library, &wanted).hold_taste_if(!st.config.taste.is_server_mode());
        let settings = glyph_core::settings_sync::items(&st.config, vault.as_ref());
        b.sync_pending(&snap, &settings)
    }

    /// A library or settings change: sync shortly after the last one.
    fn schedule_sync(self: &Arc<Self>) {
        let Some(b) = self.core.backend() else { return };
        if b.account().is_none() {
            return;
        }
        let generation = {
            let mut g = self.g();
            g.sync_gen += 1;
            g.sync_pending = g.sync_pending.max(1);
            g.sync_gen
        };
        let debounce = if self.core.transfer().is_some_and(|tr| tr.running()) {
            Duration::from_secs(15)
        } else {
            SYNC_DEBOUNCE
        };
        let me = self.clone();
        crate::rt::spawn(async move {
            tokio::time::sleep(debounce).await;
            if me.g().sync_gen != generation {
                return;
            }
            let pending = me.sync_pending_count(&b);
            me.g().sync_pending = pending;
            if pending > 0 && me.g().sync_gen == generation {
                me.sync_now().await;
            }
        });
    }

    /// One sync round: snapshot here, exchange on the backend, apply here.
    async fn sync_now(self: &Arc<Self>) {
        let core = &self.core;
        let Some(b) = core.backend() else { return };
        let owner = b.account();
        let Some(o) = owner.clone() else { return };
        if glyph_core::account::guest_merge_pending(&o.server) {
            return;
        }
        let generation = {
            let mut g = self.g();
            if g.syncing || g.signing_out || g.merge_pending {
                return;
            }
            g.syncing = true;
            g.sync_gen
        };
        let (snap, settings) = {
            let wanted = b.sync_wanted_downloads();
            let vault = b.settings_vault();
            let st = core.st();
            (
                glyph_core::sync::snapshot(&st.library, &wanted).hold_taste_if(!st.config.taste.is_server_mode()),
                glyph_core::settings_sync::items(&st.config, vault.as_ref()),
            )
        };
        let settings_before = settings.clone();
        let r = b.sync_exchange(snap, settings).await;
        let stale = {
            let mut g = self.g();
            g.syncing = false;
            g.signing_out || g.merge_pending
        };
        if stale || b.account() != owner {
            return;
        }
        match r {
            Ok(round) => {
                self.g().sync_failures = 0;
                let (applied, merge_error, auto_before) = {
                    let mut st = core.st();
                    // Songs of auto-download playlists before the round, to
                    // find the ones another device added.
                    let auto_before: Vec<(String, HashSet<String>)> = st
                        .library
                        .playlists
                        .iter()
                        .filter(|p| p.auto_download)
                        .map(|p| (p.id.clone(), p.tracks.iter().map(track_key).collect()))
                        .collect();
                    let mut applied = b.sync_apply(&mut st.library, &round);
                    let merge_error = match b.sync_merge_guest(&mut st.library) {
                        Ok(changed) => {
                            applied.library_changed |= changed;
                            None
                        }
                        Err(e) => Some(e.to_string()),
                    };
                    (applied, merge_error, auto_before)
                };
                let mut cfg = core.st().config.clone();
                // Do not let an in-flight sync round revert settings sections
                // the user edited locally while `sync_exchange` was running.
                let locally_edited: HashSet<glyph_core::sync::Key> = if round.bootstrap {
                    HashSet::new()
                } else {
                    let vault = b.settings_vault();
                    let now_items = glyph_core::settings_sync::items(&cfg, vault.as_ref());
                    let before_map: HashMap<_, _> = settings_before.into_iter().collect();
                    now_items
                        .into_iter()
                        .filter(|(k, v)| before_map.get(k) != Some(v))
                        .map(|(k, _)| k)
                        .collect()
                };
                let sa = b.sync_apply_settings_preserving(&mut cfg, &round, &locally_edited);
                if sa.changed {
                    adopt_config(core, cfg, sa.providers_changed).await;
                }
                if sa.discord_token_changed {
                    core.host.discord_token_changed();
                    core.emit("discord", discord_status(core));
                }
                self.alarms();
                if applied.library_changed {
                    // A version picked on another device plays here too.
                    crate::wrong_song::apply_synced(core);
                    core.library_changed();
                }
                if !applied.download.is_empty() {
                    download_silent(core, applied.download);
                }
                // Downloads another device asked this one for while it was away.
                crate::storage::take_device_downloads(core);
                let removed = applied.remove_downloads.iter().filter(|t| b.remove_download(t)).count();
                if removed > 0 {
                    core.emit_library();
                }
                for (id, before) in auto_before {
                    let added: Vec<Track> = {
                        let st = core.st();
                        st.library
                            .playlist(&id)
                            .filter(|p| p.auto_download)
                            .map(|p| p.tracks.iter().filter(|t| !before.contains(&track_key(t))).cloned().collect())
                            .unwrap_or_default()
                    };
                    if !added.is_empty() {
                        download_silent(core, added);
                    }
                }
                let pending = self.sync_pending_count(&b);
                let again = {
                    let mut g = self.g();
                    g.last_sync = Some(now_ms());
                    g.sync_error = merge_error.or_else(|| round.account_full.then(|| tr(core, "account.storage.full")));
                    g.sync_pending = pending;
                    round.bootstrap || g.sync_gen != generation || (pending > 0 && !b.library_locked())
                };
                if again {
                    self.schedule_sync();
                }
                if round.retry_soon {
                    // A pairing's key or a keyring write is on its way.
                    let (b2, owner) = (b.clone(), owner.clone());
                    self.sync_later(Duration::from_secs(5), Box::new(move |_| b2.account() == owner));
                }
                // Sync account-wide & device-targeted plugins in the background.
                let c_plug = core.clone();
                crate::rt::spawn(async move {
                    crate::plugins::sync_account_plugins(&c_plug).await;
                });
            }
            Err(e) => {
                let failures = {
                    let mut g = self.g();
                    g.sync_failures = g.sync_failures.saturating_add(1);
                    g.sync_failures
                };
                tracing::info!("sync: {e:#}");
                if is_signed_out(&e) && b.account().is_none() {
                    self.leave().await;
                }
                self.g().sync_error = Some(err_text(core, &e));
                let b2 = b.clone();
                self.sync_later(
                    Duration::from_secs((5u64 << failures.min(6)).min(300)),
                    Box::new(move |me| b2.account() == owner && me.g().sync_failures == failures),
                );
            }
        }
    }

    // ---- profile recent songs ----

    fn profile_recent_changed(self: &Arc<Self>) {
        let Some(b) = self.core.backend() else { return };
        let owner = b.account();
        let generation = {
            let mut g = self.g();
            if owner.is_none() || g.merge_pending || g.signing_out {
                return;
            }
            g.recent_gen += 1;
            g.recent_gen
        };
        let me = self.clone();
        crate::rt::spawn(async move {
            tokio::time::sleep(RECENT_DEBOUNCE).await;
            let ok = |g: &Inner| !g.merge_pending && !g.signing_out;
            if !ok(&me.g()) || b.account() != owner {
                return;
            }
            let known = me.g().settings.as_ref().map(|p| (p.show_recent, p.show_top, p.show_artists));
            let (on, top_on, artists_on) = match known {
                Some(v) => v,
                None => match b.profile_settings().await {
                    Ok(p) => {
                        let v = (p.show_recent, p.show_top, p.show_artists);
                        me.g().settings = Some(p);
                        v
                    }
                    Err(_) => return,
                },
            };
            if top_on {
                me.push_top(&b, generation).await;
            }
            if artists_on {
                me.push_artists(&b, generation).await;
            }
            let tracks: Vec<Track> = {
                let mut g = me.g();
                if !on || g.recent_gen != generation || !ok(&g) || b.account() != owner {
                    return;
                }
                let tracks: Vec<Track> = me.core.st().library.recent_tracks().take(RECENT_SHOWN).cloned().collect();
                let keys: Vec<String> = tracks.iter().map(track_key).collect();
                if keys == g.recent_sent {
                    return;
                }
                g.recent_sent = keys;
                tracks
            };
            if let Err(e) = b.profile_push_recent(tracks).await {
                tracing::info!("profile recent: {e:#}");
                me.g().recent_sent.clear();
            }
        });
    }

    /// Sends the song playing now to the profile when it changed, again every
    /// few minutes while it plays (the server forgets it after 10), and once
    /// "stopped" when playback ends. Only while recent songs are shown.
    fn tick_profile_now(self: &Arc<Self>) {
        let Some(b) = self.core.backend() else { return };
        let owner = b.account();
        let playing = self.core.player_state().is_some_and(|s| s.status == Status::Playing);
        let track = if playing && !JAM_ACTIVE.load(Ordering::Relaxed) { self.core.st().current.clone() } else { None };
        let key = track.as_ref().map(track_key).unwrap_or_default();
        {
            let mut g = self.g();
            if owner.is_none() || g.merge_pending || g.signing_out || !g.settings.as_ref().is_some_and(|s| s.show_now) {
                return;
            }
            let fresh = match &g.now_sent {
                Some((k, at)) => *k == key && (key.is_empty() || at.elapsed() < NOW_REFRESH),
                // Nothing sent yet: nothing to clear either.
                None => key.is_empty(),
            };
            if fresh {
                return;
            }
            g.now_sent = Some((key, Instant::now()));
        }
        let me = self.clone();
        crate::rt::spawn(async move {
            if let Err(e) = b.profile_push_now(track).await {
                tracing::info!("profile now playing: {e:#}");
                me.g().now_sent = None;
            }
        });
    }

    /// Sends the most listened artists to the profile when they changed.
    async fn push_artists(self: &Arc<Self>, b: &Arc<Backend>, generation: u64) {
        let names: Vec<String> = {
            let mut g = self.g();
            if g.recent_gen != generation || g.merge_pending || g.signing_out || b.account().is_none() {
                return;
            }
            let names = top_artist_names(&self.core);
            if names == g.artists_sent {
                return;
            }
            g.artists_sent = names.clone();
            names
        };
        if let Err(e) = b.profile_push_artists(names).await {
            tracing::info!("profile artists: {e:#}");
            self.g().artists_sent.clear();
        }
    }

    /// Sends the most played songs (all time, from the listening stats) to
    /// the profile when they changed since the last time.
    async fn push_top(self: &Arc<Self>, b: &Arc<Backend>, generation: u64) {
        let owner = b.account();
        let tracks: Vec<Track> = {
            let mut g = self.g();
            if g.recent_gen != generation || g.merge_pending || g.signing_out || owner.is_none() {
                return;
            }
            let tracks = top_tracks(&self.core);
            let keys: Vec<String> = tracks.iter().map(track_key).collect();
            if keys == g.top_sent {
                return;
            }
            g.top_sent = keys;
            tracks
        };
        if let Err(e) = b.profile_push_top(tracks).await {
            tracing::info!("profile top: {e:#}");
            self.g().top_sent.clear();
        }
    }

    // ---- remote playback (account_devices.rs) ----

    fn reset_remote(&self, g: &mut Inner) {
        g.outputs.clear();
        g.target = None;
        g.live = None;
        g.live_inbox.clear();
        g.live_closed = false;
        g.live_since = None;
        g.live_states = false;
        g.live_ready = false;
        g.live_connecting = false;
        g.live_checked = None;
        g.live_failures = 0;
        g.reported = None;
        g.state_at = None;
        g.seen.clear();
        g.transfer_ack = None;
        g.transfer_ack_at = None;
        g.transfer_to = None;
        g.error = None;
        g.error_at = None;
        g.playing_hint = None;
        g.position_hint = None;
        g.volume_hint = None;
        g.pending_volume = None;
        g.last_volume_sent = None;
        g.volume_timer_armed = false;
        g.audio_fx_hint = None;
        g.pending_audio_fx = None;
        g.last_audio_fx_sent = None;
        g.audio_fx_timer_armed = false;
        g.failures = 0;
        g.missing_since = None;
        g.checked = None;
        g.received = None;
        g.busy = false;
        g.commands.clear();
        g.resume = None;
    }

    fn drop_live(g: &mut Inner) {
        g.live = None;
        g.live_closed = false;
        g.live_since = None;
        g.live_states = false;
        g.live_ready = false;
        g.reported = None;
    }

    fn output_position(&self, g: &Inner, o: &Output) -> Duration {
        let is_target = g.target.as_ref() == Some(&o.device.id);
        let playing = if is_target {
            g.playing_hint.filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC).map_or(o.state.playing, |(p, _)| p)
        } else {
            o.state.playing
        };
        let cap = o.state.duration_ms.map(Duration::from_millis).unwrap_or(Duration::MAX);
        if is_target {
            if let Some((ms, at)) = g.position_hint.filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC) {
                let elapsed = if playing { at.elapsed().min(POSITION_RUN_ON) } else { Duration::ZERO };
                return (Duration::from_millis(ms) + elapsed).min(cap);
            }
        }
        let speed = g
            .audio_fx_hint
            .filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC)
            .map_or(o.state.audio_fx, |(fx, _)| fx)
            .map_or(1.0, |fx| fx.speed.clamp(0.5, 2.0));
        let elapsed = if playing {
            let raw = g.state_at.map(|at| at.elapsed().min(POSITION_RUN_ON)).unwrap_or_default();
            Duration::from_secs_f64(raw.as_secs_f64() * speed as f64)
        } else {
            Duration::ZERO
        };
        (Duration::from_millis(o.state.position_ms) + elapsed).min(cap)
    }

    /// This app's state as the other devices see it.
    fn own_state(&self, controlling: bool) -> PlayState {
        let ps = self.core.player_state();
        let (current, resolving, volume, upcoming, manual_len, context, shuffle, repeat) = {
            let st = self.core.st();
            if controlling {
                (None, false, st.config.player.volume, Vec::new(), 0, None, false, String::new())
            } else {
                let upcoming: Vec<Track> = st
                    .queue
                    .upcoming()
                    .into_iter()
                    .take(glyph_protocol::playback::MAX_SYNC_UPCOMING)
                    .cloned()
                    .collect();
                let manual_len = st.queue.manual_len().min(upcoming.len());
                (
                    st.current.clone(),
                    st.resolving,
                    st.config.player.volume,
                    upcoming,
                    manual_len,
                    st.context.clone(),
                    st.queue.shuffle(),
                    crate::dto::repeat_name(st.queue.repeat()).to_string(),
                )
            }
        };
        let playing = ps.as_ref().is_some_and(|s| s.status == Status::Playing);
        let audio_fx = if controlling {
            None
        } else {
            let fx = glyph_audio::fx::get();
            let w = AudioFx {
                speed: fx.speed,
                pitch_st: fx.pitch_st,
                link_speed_pitch: fx.link_speed_pitch,
                reverb_enabled: fx.reverb_enabled,
                reverb_mix: if fx.reverb_enabled { fx.reverb_mix } else { 0.0 },
            };
            (!w.is_neutral()).then_some(w)
        };
        PlayState {
            acknowledgements: true,
            live_commands: true,
            track: current,
            // A song being found counts as playing.
            playing: !controlling && (playing || (resolving && !crate::jam::hold_play())),
            position_ms: if controlling { 0 } else { ps.as_ref().map_or(0, |s| s.position.as_millis() as u64) },
            duration_ms: if controlling { None } else { ps.as_ref().and_then(|s| s.duration).map(|d| d.as_millis() as u64) },
            volume: ps.as_ref().map_or(volume, |s| s.volume),
            available: !JAM_ACTIVE.load(Ordering::Relaxed) && !controlling,
            upcoming,
            manual_len,
            context,
            shuffle,
            repeat,
            jam: self.own_jam(),
            audio_fx,
        }
    }

    /// This app's Jam for a desktop relaying it to Discord: only while Discord
    /// status is on here and goes through Desktop relay; the Join link only
    /// with "Share Jam join button" on.
    fn own_jam(&self) -> Option<glyph_protocol::playback::JamParty> {
        let (relay, invite) = {
            let st = self.core.st();
            let i = &st.config.integrations;
            (i.discord_presence && i.discord_mobile_mode != "direct", i.discord_jam_invite)
        };
        // Desktops talk to Discord themselves.
        if !relay || cfg!(any(target_os = "windows", target_os = "macos", target_os = "linux")) {
            return None;
        }
        crate::jam::discord_party().map(|(id, members, max, link)| glyph_protocol::playback::JamParty {
            id,
            members,
            max,
            join_url: invite.then_some(link),
        })
    }

    fn ack(self: &Arc<Self>, id: String, error: Option<String>) {
        let Some(b) = self.core.backend() else { return };
        crate::rt::spawn(async move {
            if let Err(e) = b.playback_ack(Receipt { id, done: true, error }).await {
                tracing::info!("playback acknowledgement: {e:#}");
            }
        });
    }

    fn finish_transfer(self: &Arc<Self>, error: Option<String>) {
        let id = {
            let mut g = self.g();
            g.transfer_ack_at = None;
            let id = g.transfer_ack.take();
            if let Some(id) = &id {
                g.seen.insert(id.clone(), error.clone());
            }
            id
        };
        if let Some(id) = id {
            self.ack(id, error);
        }
    }

    fn connect_live(self: &Arc<Self>) {
        {
            let mut g = self.g();
            let backoff = match g.live_failures {
                0 => Duration::from_secs(3),
                1 => Duration::from_secs(8),
                _ => Duration::from_secs(15),
            };
            if g.live.is_some() || g.live_connecting || g.live_checked.is_some_and(|at| at.elapsed() < backoff) {
                return;
            }
            g.live_connecting = true;
            g.live_checked = Some(Instant::now());
        }
        let Some(b) = self.core.backend() else { return };
        let owner = b.account();
        let me = self.clone();
        crate::rt::spawn(async move {
            let result = b.playback_live().await;
            let mut wake_now = false;
            {
                let mut g = me.g();
                g.live_connecting = false;
                if b.account() != owner {
                    return;
                }
                match result {
                    Ok(PlaybackLive { mut events, reports, commands }) => {
                        g.live = Some(LiveLine { reports, commands });
                        g.live_closed = false;
                        g.live_failures = 0;
                        g.live_since = Some(Instant::now());
                        g.live_states = false;
                        g.live_ready = false;
                        // The new line hears this app's state first thing; commands
                        // sent while it was down are fetched now.
                        g.reported = None;
                        g.checked = None;
                        wake_now = true;
                        let me2 = me.clone();
                        crate::rt::spawn(async move {
                            while let Some(ev) = events.recv().await {
                                me2.g().live_inbox.push(ev);
                                me2.playback_wake.notify_one();
                            }
                            me2.g().live_closed = true;
                            me2.playback_wake.notify_one();
                        });
                    }
                    Err(_) => {
                        g.live_failures = g.live_failures.saturating_add(1);
                    }
                }
            }
            if wake_now {
                me.playback_wake.notify_one();
            }
        });
    }

    fn send_control_locked(&self, g: &mut Inner, target: String, command: Command) {
        if g.signing_out {
            return;
        }
        // Fast path: send directly over WebSocket when both server and target support it.
        let ws_ok = !command.requires_confirm()
            && g.live_ready
            && g.outputs
                .iter()
                .any(|o| o.device.id == target && o.online && o.state.available && o.state.live_commands);
        if ws_ok {
            if let Some(live) = g.live.as_ref() {
                if live.commands.try_send((target.clone(), command.clone())).is_ok() {
                    return;
                }
            }
        }
        if let Some(b) = self.core.backend() {
            let rx = b.playback_send(PlaySend { target, command, request_id: None });
            g.commands.push(rx);
        }
    }

    fn control(self: &Arc<Self>, command: Command) -> bool {
        let mut g = self.g();
        let Some(target) = g.target.clone() else { return false };
        // The device reports back with its next live state: show the wish now.
        let mut deferred = false;
        match &command {
            Command::Play => g.playing_hint = Some((true, Instant::now())),
            Command::Pause | Command::Stop => g.playing_hint = Some((false, Instant::now())),
            Command::Seek { position_ms } => g.position_hint = Some((*position_ms, Instant::now())),
            Command::Volume { volume } => {
                g.volume_hint = Some((*volume, Instant::now()));
                if g.last_volume_sent.is_some_and(|at| at.elapsed() < VOLUME_COALESCE) {
                    g.pending_volume = Some((target.clone(), *volume));
                    if !g.volume_timer_armed {
                        g.volume_timer_armed = true;
                        let wake = self.playback_wake.clone();
                        crate::rt::spawn(async move {
                            tokio::time::sleep(VOLUME_COALESCE).await;
                            wake.notify_one();
                        });
                    }
                    deferred = true;
                } else {
                    g.pending_volume = None;
                    g.last_volume_sent = Some(Instant::now());
                }
            }
            Command::AudioFx { speed, pitch_st, link_speed_pitch, reverb_enabled, reverb_mix } => {
                let fx = AudioFx {
                    speed: *speed,
                    pitch_st: *pitch_st,
                    link_speed_pitch: *link_speed_pitch,
                    reverb_enabled: *reverb_enabled,
                    reverb_mix: *reverb_mix,
                };
                let opt = (!fx.is_neutral()).then_some(fx);
                g.audio_fx_hint = Some((opt, Instant::now()));
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    o.state.audio_fx = opt;
                }
                if g.last_audio_fx_sent.is_some_and(|at| at.elapsed() < VOLUME_COALESCE) {
                    g.pending_audio_fx = Some((target.clone(), fx));
                    if !g.audio_fx_timer_armed {
                        g.audio_fx_timer_armed = true;
                        let wake = self.playback_wake.clone();
                        crate::rt::spawn(async move {
                            tokio::time::sleep(VOLUME_COALESCE).await;
                            wake.notify_one();
                        });
                    }
                    deferred = true;
                } else {
                    g.pending_audio_fx = None;
                    g.last_audio_fx_sent = Some(Instant::now());
                }
            }
            Command::Next | Command::Previous | Command::QueueJump { .. } => {
                g.position_hint = None;
            }
            Command::Shuffle { on } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    o.state.shuffle = *on;
                }
            }
            Command::Repeat { mode } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    o.state.repeat = mode.clone();
                }
            }
            Command::QueueRemove { index } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    if *index < o.state.upcoming.len() {
                        o.state.upcoming.remove(*index);
                        if *index < o.state.manual_len {
                            o.state.manual_len = o.state.manual_len.saturating_sub(1);
                        }
                    }
                }
            }
            Command::QueueMove { from, to } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    if *from < o.state.upcoming.len() && *to < o.state.upcoming.len() && from != to {
                        let item = o.state.upcoming.remove(*from);
                        o.state.upcoming.insert(*to, item);
                    }
                }
            }
            Command::QueueClear => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    o.state.upcoming.clear();
                    o.state.manual_len = 0;
                }
            }
            Command::QueueAdd { tracks, next } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    if *next {
                        for t in tracks.iter().rev() {
                            o.state.upcoming.insert(0, t.clone());
                        }
                        o.state.manual_len = o.state.manual_len.saturating_add(tracks.len());
                    } else {
                        let pos = o.state.manual_len.min(o.state.upcoming.len());
                        for (offset, t) in tracks.iter().enumerate() {
                            o.state.upcoming.insert(pos + offset, t.clone());
                        }
                        o.state.manual_len = o.state.manual_len.saturating_add(tracks.len());
                    }
                    o.state.upcoming.truncate(glyph_protocol::playback::MAX_SYNC_UPCOMING);
                    o.state.manual_len = o.state.manual_len.min(o.state.upcoming.len());
                }
            }
            _ => {}
        }
        if !deferred {
            self.send_control_locked(&mut g, target, command);
        }
        drop(g);
        self.core.emit_player();
        self.core.emit_queue();
        true
    }

    fn select_output(self: &Arc<Self>, id: String) {
        let track = {
            let mut g = self.g();
            if !g.outputs.iter().any(|o| o.device.id == id && !o.device.current && o.online && o.state.available) {
                return;
            }
            g.target = Some(id.clone());
            g.error = None;
            g.error_at = None;
            g.missing_since = None;
            g.playing_hint = None;
            g.position_hint = None;
            g.volume_hint = None;
            g.pending_volume = None;
            g.audio_fx_hint = None;
            g.pending_audio_fx = None;
            g.outputs.iter().find(|o| o.device.id == id).and_then(|o| o.state.track.clone())
        };
        self.playback_wake.notify_one();
        crate::discover::flush_stats(&self.core);
        if let Some(p) = &self.core.player {
            p.pause();
        }
        // MPD and a network device stop: one output at a time.
        crate::jam::release_outputs(&self.core);
        self.core.st().current = track;
        self.core.emit_player();
        self.core.emit_queue();
        devices_changed();
    }

    fn connect_output(self: &Arc<Self>, id: String) {
        let (theirs, busy) = {
            let g = self.g();
            (
                g.outputs.iter().find(|o| o.device.id == id).is_some_and(|o| o.state.playing && o.state.track.is_some()),
                g.transfer_to.is_some() || g.target.as_ref() == Some(&id),
            )
        };
        if busy {
            return;
        }
        let playing = self.core.player_state().is_some_and(|s| s.status == Status::Playing);
        if self.core.st().current.is_none() || (theirs && !playing) {
            self.select_output(id);
        } else {
            self.transfer_output(id);
        }
    }

    /// Moves this queue and position to a signed-in app; stops here once accepted.
    fn transfer_output(self: &Arc<Self>, id: String) {
        let Some(b) = self.core.backend() else { return };
        let owner = b.account();
        let Some(track) = self.core.st().current.clone() else {
            self.select_output(id);
            return;
        };
        // Controlling another device: its song and upcoming queue move on, and
        // that device stops afterwards.
        let previous = self.g().target.clone();
        let mut tracks = vec![track];
        if let Some(prev_id) = &previous {
            let g = self.g();
            if let Some(o) = g.outputs.iter().find(|o| &o.device.id == prev_id) {
                tracks.extend(o.state.upcoming.iter().take(99).cloned());
            }
        } else {
            tracks.extend(self.core.st().queue.upcoming().into_iter().take(99).cloned());
        }
        let position_ms = match (&previous, self.remote_position()) {
            (Some(_), Some(p)) => p.as_millis() as u64,
            _ => self.core.player_state().map_or(0, |s| s.position.as_millis() as u64),
        };
        let playing = match (&previous, self.g().outputs.iter().find(|o| Some(&o.device.id) == previous.as_ref())) {
            (Some(_), Some(o)) => o.state.playing,
            _ => self.core.player_state().is_some_and(|s| s.status == Status::Playing),
        };
        let send = PlaySend {
            request_id: None,
            target: id.clone(),
            command: Command::Transfer { tracks, index: 0, position_ms, playing },
        };
        {
            let mut g = self.g();
            g.transfer_to = Some(id.clone());
            g.error = None;
            g.error_at = None;
        }
        devices_changed();
        let me = self.clone();
        crate::rt::spawn(async move {
            let r = b.playback_command(send).await;
            if b.account() != owner {
                return;
            }
            me.g().transfer_to = None;
            match r {
                Ok(()) => {
                    if let Some(old) = previous.filter(|old| *old != id) {
                        let rx = b.playback_send(PlaySend { target: old, command: Command::Stop, request_id: None });
                        me.g().commands.push(rx);
                    }
                    me.select_output(id);
                }
                Err(e) => {
                    let mut g = me.g();
                    g.error = Some(e.to_string());
                    g.error_at = Some(id);
                }
            }
            devices_changed();
        });
    }

    fn remote_position(&self) -> Option<Duration> {
        let g = self.g();
        let o = g.outputs.iter().find(|o| Some(&o.device.id) == g.target.as_ref())?;
        Some(self.output_position(&g, o))
    }

    /// Back to this computer: the controlled device stops, its song and queue go on here.
    fn use_local(self: &Arc<Self>) -> bool {
        if self.g().target.is_none() {
            return false;
        }
        let ms = self.remote_position().map_or(0, |p| p.as_millis() as u64);
        let (playing, upcoming, context) = {
            let g = self.g();
            g.outputs
                .iter()
                .find(|o| Some(&o.device.id) == g.target.as_ref())
                .map_or((false, Vec::new(), None), |o| {
                    (o.state.playing, o.state.upcoming.clone(), o.state.context.clone())
                })
        };
        self.control(Command::Stop);
        {
            let mut g = self.g();
            g.target = None;
            g.playing_hint = None;
            g.position_hint = None;
            g.volume_hint = None;
            g.pending_volume = None;
            g.audio_fx_hint = None;
            g.pending_audio_fx = None;
        }
        self.playback_wake.notify_one();
        let track = self.core.st().current.take();
        if let Some(t) = track {
            self.g().resume = Some((ms, playing, Instant::now()));
            if upcoming.is_empty() {
                self.core.start_track(t);
            } else {
                let mut tracks = Vec::with_capacity(1 + upcoming.len());
                tracks.push(t);
                tracks.extend(upcoming);
                self.core.play_list(tracks, 0, context);
            }
        } else {
            self.core.emit_player();
            self.core.emit_queue();
        }
        devices_changed();
        true
    }

    /// A moved song starts at the position it had; paused when it was paused.
    fn tick_resume(self: &Arc<Self>) {
        let Some((ms, playing, since)) = self.g().resume else { return };
        let (current, resolving) = {
            let st = self.core.st();
            (st.current.clone(), st.resolving)
        };
        if current.is_none() || since.elapsed() > Duration::from_secs(60) {
            self.g().resume = None;
            return;
        }
        if resolving {
            return;
        }
        let Some(ps) = self.core.player_state() else { return };
        if !matches!(ps.status, Status::Playing | Status::Paused) || !same_track(current.as_ref(), ps.track.as_ref()) {
            return;
        }
        self.g().resume = None;
        if ms > 0 {
            self.core.seek(ms as f64 / 1000.0);
        }
        if !playing {
            if let Some(p) = &self.core.player {
                p.pause();
            }
        }
        self.core.emit_player();
    }

    fn apply_command(self: &Arc<Self>, command: Command) {
        let core = &self.core;
        // A download sent from another device ("Download on another
        // device"): it never touches what plays here.
        if let Command::Download { tracks, from } = command {
            crate::storage::download_from_device(core, tracks, &from);
            return;
        }
        self.g().target = None;
        let is_playing = || core.player_state().is_some_and(|s| s.status == Status::Playing);
        match command {
            Command::Transfer { tracks, index, position_ms, playing } => {
                // The song plays on this computer, not on MPD / a device.
                crate::jam::use_local_output(core);
                self.g().resume = Some((position_ms, playing, Instant::now()));
                core.play_list(tracks, index, None);
            }
            // While a song is being found, set the wish directly.
            Command::Play => {
                if core.st().resolving {
                    crate::jam::set_hold(false);
                } else if !is_playing() {
                    core.toggle_play();
                }
            }
            Command::Pause => {
                if core.st().resolving {
                    crate::jam::set_hold(true);
                } else if is_playing() {
                    core.toggle_play();
                }
            }
            Command::Stop => {
                if !crate::jam::remote_stop() {
                    if let Some(p) = &core.player {
                        p.stop();
                    }
                }
                {
                    let mut st = core.st();
                    st.current = None;
                    st.restored_pos = None;
                    st.restored_duration = None;
                    st.resume_at = None;
                    st.hold_play = false;
                }
                core.playback_changed();
                core.emit_player();
            }
            Command::Next => core.next(false),
            Command::Previous => core.previous(),
            Command::Seek { position_ms } => core.seek(position_ms as f64 / 1000.0),
            Command::Volume { volume } => core.set_volume(volume),
            Command::Download { .. } => {}
            Command::QueueAdd { tracks, next } => core.queue_add(tracks, next),
            Command::QueueJump { index } => core.queue_jump_upcoming(index),
            Command::QueueRemove { index } => core.queue_remove_upcoming(index),
            Command::QueueMove { from, to } => core.queue_move_upcoming(from, to),
            Command::QueueClear => core.queue_clear(),
            Command::Shuffle { on } => core.set_shuffle(on),
            Command::Repeat { mode } => core.set_repeat(&mode),
            Command::AudioFx { speed, pitch_st, link_speed_pitch, reverb_enabled, reverb_mix } => {
                if let Some(p) = &core.player {
                    p.set_audio_fx(glyph_audio::fx::Params {
                        speed,
                        pitch_st,
                        link_speed_pitch,
                        reverb_enabled,
                        reverb_mix,
                    });
                }
                core.playback_changed();
                core.emit_player();
            }
        }
    }

    /// Something came over the live line.
    fn live_event(&self, g: &mut Inner, event: Live, incoming_cmds: &mut Vec<Command>) -> bool {
        match event {
            Live::Ready => {
                g.live_ready = true;
                false
            }
            Live::Command { command } => {
                if !JAM_ACTIVE.load(Ordering::Relaxed) && g.target.is_none() {
                    incoming_cmds.push(command);
                }
                false
            }
            Live::State { device, state } => {
                g.live_states = true;
                let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == device) else {
                    // A device not in the list yet: the poll brings its name.
                    g.checked = None;
                    return false;
                };
                if o.device.current {
                    return false;
                }
                let prev_track = o.state.track.as_ref().map(|t| (t.source, t.id.clone()));
                o.online = true;
                o.state = state;
                if g.target.as_ref() == Some(&device) {
                    let (playing, pos, vol, track) = (o.state.playing, o.state.position_ms, o.state.volume, o.state.track.clone());
                    let next_track = track.as_ref().map(|t| (t.source, t.id.clone()));
                    g.missing_since = None;
                    g.state_at = Some(Instant::now());
                    self.core.st().current = track;
                    if g.playing_hint.is_some_and(|(p, _)| p == playing) {
                        g.playing_hint = None;
                    }
                    if prev_track != next_track || g.position_hint.is_some_and(|(ms, _)| ms.abs_diff(pos) < 2_500) {
                        g.position_hint = None;
                    }
                    if g.volume_hint.is_some_and(|(v, _)| (v - vol).abs() < 0.02) {
                        g.volume_hint = None;
                    }
                    let fx = o.state.audio_fx;
                    if g.audio_fx_hint.is_some_and(|(h, _)| match (h, fx) {
                        (None, None) => true,
                        (Some(a), Some(b)) => !a.differs(&b),
                        _ => false,
                    }) {
                        g.audio_fx_hint = None;
                    }
                }
                true
            }
            Live::McpWake => {
                crate::mcp_tools::wake_reconnect();
                false
            }
            Live::Receipt { .. } => false,
            // A command waits, or a device left the line: ask now.
            Live::Wake | Live::Gone { .. } | Live::Report { .. } | Live::Send { .. } => {
                g.checked = None;
                false
            }
        }
    }

    /// Twice a second: the live line, own state reports and the poll.
    fn tick_outputs(self: &Arc<Self>) {
        let core = &self.core;
        let Some(b) = core.backend() else { return };
        // A moved song counts as received once it runs here.
        let ack_at = self.g().transfer_ack_at;
        if let Some(at) = ack_at {
            let (current, resolving) = {
                let st = core.st();
                (st.current.clone(), st.resolving)
            };
            let started = !resolving
                && self.g().resume.is_none()
                && core.player_state().is_some_and(|p| matches!(p.status, Status::Playing | Status::Paused) && same_track(current.as_ref(), p.track.as_ref()));
            if started || at.elapsed() > TRANSFER_ACK_MAX {
                self.finish_transfer(current.is_none().then(|| "Could not start playback on target device".to_string()));
            }
        }
        // Commands sent to the controlled device: errors show in its row.
        let errors: Vec<String> = {
            let mut g = self.g();
            let mut errors = Vec::new();
            g.commands.retain(|rx| match rx.try_recv() {
                Ok(Err(e)) => {
                    errors.push(e.to_string());
                    false
                }
                Ok(Ok(())) | Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
                Err(std::sync::mpsc::TryRecvError::Empty) => true,
            });
            if !errors.is_empty() {
                // Not carried out: the device's own report counts again.
                g.playing_hint = None;
                g.position_hint = None;
                g.volume_hint = None;
                g.audio_fx_hint = None;
                g.error = errors.last().cloned();
                g.error_at = g.target.clone();
            }
            // Flush any coalesced volume or audio FX drag once the throttle window elapses.
            if g.pending_volume.is_some() && g.last_volume_sent.is_none_or(|at| at.elapsed() >= VOLUME_COALESCE) {
                g.volume_timer_armed = false;
                if let Some((target, volume)) = g.pending_volume.take() {
                    g.last_volume_sent = Some(Instant::now());
                    self.send_control_locked(&mut g, target, Command::Volume { volume });
                }
            }
            if g.pending_audio_fx.is_some() && g.last_audio_fx_sent.is_none_or(|at| at.elapsed() >= VOLUME_COALESCE) {
                g.audio_fx_timer_armed = false;
                if let Some((target, fx)) = g.pending_audio_fx.take() {
                    g.last_audio_fx_sent = Some(Instant::now());
                    self.send_control_locked(
                        &mut g,
                        target,
                        Command::AudioFx {
                            speed: fx.speed,
                            pitch_st: fx.pitch_st,
                            link_speed_pitch: fx.link_speed_pitch,
                            reverb_enabled: fx.reverb_enabled,
                            reverb_mix: fx.reverb_mix,
                        },
                    );
                }
            }
            errors
        };
        if !errors.is_empty() {
            core.emit_player();
            devices_changed();
        }
        let (signed, blocked) = {
            let g = self.g();
            (b.account().is_some(), g.signing_out || g.merge_pending)
        };
        if !signed || blocked {
            let mut g = self.g();
            let had = !g.outputs.is_empty() || g.target.is_some();
            g.outputs.clear();
            g.target = None;
            Self::drop_live(&mut g);
            drop(g);
            if had {
                core.emit_queue();
                devices_changed();
            }
            return;
        }
        self.connect_live();
        // Events from the live line.
        let mut list_changed = false;
        let mut incoming_cmds = Vec::new();
        {
            let mut g = self.g();
            let events = std::mem::take(&mut g.live_inbox);
            if g.live_closed {
                Self::drop_live(&mut g);
            }
            for ev in events {
                list_changed |= self.live_event(&mut g, ev, &mut incoming_cmds);
            }
        }
        for cmd in incoming_cmds {
            self.apply_command(cmd);
        }
        if list_changed {
            core.emit_player();
            core.emit_queue();
            devices_changed();
        }
        self.report_state();
        // Poll interval: without the live line nothing wakes this app for a
        // command, so it asks more often. When the live line is healthy, rely
        // on push events and keep only a slow keepalive poll.
        let hidden = core.is_ui_hidden();
        let playing = core.player_state().is_some_and(|s| s.status == Status::Playing);
        let (skip, owner_state) = {
            let g = self.g();
            let controlling = g.target.is_some();
            let has_peers = g.outputs.iter().any(|o| !o.device.current);
            let live_ok = g.live.is_some() && (g.live_states || g.live_ready);
            let interval = if g.transfer_to.is_some() {
                2
            } else if (DEVICES_OPEN.load(Ordering::Relaxed) || controlling) && !live_ok {
                2
            } else if hidden {
                if g.live.is_some() {
                    90
                } else {
                    20
                }
            } else if live_ok || (g.live.is_some() && !has_peers) {
                LIVE_POLL
            } else if !has_peers && g.received.is_some() {
                30
            } else if playing {
                5
            } else if g.live.is_none() {
                6
            } else {
                15
            };
            (g.busy || g.checked.is_some_and(|at| at.elapsed() < Duration::from_secs(interval)), controlling)
        };
        if skip {
            return;
        }
        {
            let mut g = self.g();
            g.checked = Some(Instant::now());
            g.busy = true;
        }
        let owner = b.account();
        let state = self.own_state(owner_state);
        let me = self.clone();
        crate::rt::spawn(async move {
            let result = b.playback_poll(state).await;
            me.g().busy = false;
            if b.account() != owner || me.g().signing_out {
                return;
            }
            me.after_poll(result);
        });
    }

    /// Own state over the live line when it changed.
    fn report_state(&self) {
        let controlling = {
            let g = self.g();
            if g.live.is_none() || g.signing_out {
                return;
            }
            g.target.is_some()
        };
        let state = self.own_state(controlling);
        let mut g = self.g();
        if g.live.is_none() || g.signing_out {
            return;
        }
        let changed = g.reported.as_ref().is_none_or(|(old, at)| old.differs(&state, at.elapsed().as_millis() as u64));
        if !changed {
            return;
        }
        // Full (a report still on its way): the next tick tries again.
        if g.live.as_ref().is_some_and(|l| l.reports.try_send(state.clone()).is_ok()) {
            g.reported = Some((state, Instant::now()));
        }
    }

    fn after_poll(self: &Arc<Self>, result: anyhow::Result<glyph_protocol::playback::Poll>) {
        let core = &self.core;
        let had_target = self.g().target.is_some();
        let mut run: Vec<Command> = Vec::new();
        let mut deliveries = Vec::new();
        let stale;
        {
            let mut g = self.g();
            match result {
                Ok(poll) => {
                    // With the live line up since the last poll, a waiting
                    // command woke this app at once: it is fresh.
                    let live_through = g.live_since.zip(g.received).is_some_and(|(since, last)| since <= last);
                    stale = !live_through && g.received.is_none_or(|at| at.elapsed() > STALE_POLL);
                    if g.failures >= POLL_FAILURES {
                        g.error = None;
                    }
                    g.failures = 0;
                    let mut devices = poll.devices;
                    // The controlled device missed a report: keep what it said last.
                    if let Some(id) = g.target.clone() {
                        if let (Some(new), Some(old)) = (devices.iter_mut().find(|o| o.device.id == id && !o.online), g.outputs.iter().find(|o| o.device.id == id)) {
                            new.state = old.state.clone();
                        }
                    }
                    g.outputs = devices;
                    g.received = Some(Instant::now());
                    g.state_at = Some(Instant::now());
                    if let Some(id) = g.target.clone() {
                        let found = g.outputs.iter().find(|o| o.device.id == id).map(|o| (o.online, o.state.playing, o.state.position_ms, o.state.volume, o.state.track.clone(), o.state.audio_fx));
                        match found {
                            Some((true, playing, pos, vol, track, fx)) => {
                                g.missing_since = None;
                                core.st().current = track;
                                if g.playing_hint.is_some_and(|(p, _)| p == playing) {
                                    g.playing_hint = None;
                                }
                                if g.position_hint.is_some_and(|(ms, _)| ms.abs_diff(pos) < 2_500) {
                                    g.position_hint = None;
                                }
                                if g.volume_hint.is_some_and(|(v, _)| (v - vol).abs() < 0.02) {
                                    g.volume_hint = None;
                                }
                                if g.audio_fx_hint.is_some_and(|(h, _)| match (h, fx) {
                                    (None, None) => true,
                                    (Some(a), Some(b)) => !a.differs(&b),
                                    _ => false,
                                }) {
                                    g.audio_fx_hint = None;
                                }
                            }
                            found => {
                                let since = *g.missing_since.get_or_insert_with(Instant::now);
                                if found.is_none() || since.elapsed() > OUTPUT_GRACE {
                                    g.target = None;
                                    g.missing_since = None;
                                    g.playing_hint = None;
                                    g.position_hint = None;
                                    g.volume_hint = None;
                                    g.pending_volume = None;
                                    g.audio_fx_hint = None;
                                    g.pending_audio_fx = None;
                                    core.st().current = None;
                                    g.error = Some(tr(core, "connect.account.offline"));
                                    g.error_at = None;
                                }
                            }
                        }
                    }
                    if !JAM_ACTIVE.load(Ordering::Relaxed) && !stale {
                        run = poll.commands;
                    }
                    deliveries = poll.deliveries;
                }
                Err(e) => {
                    // Short outages keep the list; only repeated failures clear it.
                    stale = false;
                    g.failures += 1;
                    if g.failures >= POLL_FAILURES {
                        g.error = Some(e.to_string());
                        g.error_at = None;
                        g.outputs.clear();
                    }
                }
            }
        }
        for command in run {
            self.apply_command(command);
        }
        for d in deliveries {
            let (is_ack, seen) = {
                let g = self.g();
                (g.transfer_ack.as_ref() == Some(&d.id), g.seen.get(&d.id).cloned())
            };
            if is_ack {
                continue;
            }
            if let Some(error) = seen {
                self.ack(d.id, error);
                continue;
            }
            let download = matches!(d.command, Command::Download { .. });
            let error = if stale {
                Some("Command expired".to_string())
            } else if !download && (JAM_ACTIVE.load(Ordering::Relaxed) || self.g().target.is_some()) {
                Some("Device is busy".to_string())
            } else {
                None
            };
            let transfer = matches!(d.command, Command::Transfer { .. });
            if error.is_none() {
                self.apply_command(d.command);
            }
            if transfer && error.is_none() {
                // A newer transfer replaces one still starting: that one is done.
                let old = {
                    let mut g = self.g();
                    let old = g.transfer_ack.replace(d.id);
                    if let Some(o) = &old {
                        g.seen.insert(o.clone(), None);
                    }
                    g.transfer_ack_at = Some(Instant::now());
                    old
                };
                if let Some(o) = old {
                    self.ack(o, None);
                }
            } else {
                self.g().seen.insert(d.id.clone(), error.clone());
                self.ack(d.id, error);
            }
        }
        {
            let mut g = self.g();
            while g.seen.len() > 256 {
                let Some(k) = g.seen.keys().next().cloned() else { break };
                g.seen.remove(&k);
            }
        }
        core.emit_player();
        if had_target || self.g().target.is_some() {
            core.emit_queue();
        }
        devices_changed();
    }
}

fn same_track(a: Option<&Track>, b: Option<&Track>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => track_key(a) == track_key(b) || glyph_core::dedupe::same_song(a, b),
        _ => false,
    }
}

/// Settings that came from another device (or the account's cache): apply
/// them, save them quietly and rebuild the backend if keys / sources changed.
async fn adopt_config(core: &Arc<Core>, cfg: Config, providers_changed: bool) {
    let community_was = std::mem::replace(&mut core.st().config, cfg.clone()).sharing.community_charts;
    crate::commands::on_community_toggle(core, community_was, cfg.sharing.community_charts);
    crate::settings::apply_to_player(core, &cfg);
    core.config_changed();
    if let Some(b) = core.backend() {
        if let Err(e) = b.set_config(cfg).await {
            tracing::warn!(error = %e, "adopt config");
        }
    }
    if providers_changed {
        core.start_backend();
    }
}

/// Songs sync asks for offline use: fetched without a toast.
fn download_silent(core: &Arc<Core>, tracks: Vec<Track>) {
    crate::storage::download_silent(core, tracks);
}

fn need_backend(core: &Core) -> Res<Arc<Backend>> {
    core.backend().ok_or_else(offline)
}

// ------------------------------------------------------------------ commands: account

pub async fn account_status(core: C<'_>) -> Res<Value> {
    let acc = need_acct(core)?;
    let core = core.clone();
    let cfg = core.st().config.clone();
    let official = official(&cfg);
    let Some(b) = core.backend() else {
        return Ok(json!({
            "available": false, "official": official, "signed_in": false, "handle": "", "has_password": false,
            "device_limit": 5, "crypto": "guest", "merge_pending": false, "syncing": false, "sync_error": null,
            "last_sync": null, "sync_pending": 0, "devices": null, "devices_error": null,
        }));
    };
    let cached = acc.g().available.filter(|(ok, at)| *ok && at.elapsed() < Duration::from_secs(20)).map(|(ok, _)| ok);
    let available = match cached {
        Some(v) => v,
        None => {
            let v = tokio::time::timeout(Duration::from_secs(6), b.accounts_available()).await.unwrap_or(false);
            acc.g().available = Some((v, Instant::now()));
            v
        }
    };
    let signed = b.account();
    let mut devices: Option<Value> = None;
    let mut devices_error: Option<String> = None;
    let mut limit = signed.as_ref().map_or(5, |s| s.account.device_limit);
    if signed.is_some() {
        match tokio::time::timeout(Duration::from_secs(6), b.account_devices()).await {
            Ok(Ok(d)) => {
                limit = d.device_limit;
                devices = Some(Value::Array(
                    d.devices
                        .iter()
                        .map(|x| json!({ "id": x.id, "name": x.name, "platform": x.platform, "last_seen": x.last_seen, "current": x.current, "approximate_location": x.approximate_location, "service": x.service }))
                        .collect(),
                ));
            }
            Ok(Err(e)) => devices_error = Some(err_text(&core, &e)),
            Err(_) => devices_error = Some(tr(&core, "account.err.generic")),
        }
    }
    let crypto = match b.library_crypto() {
        glyph_core::privacy::Library::Guest => "guest",
        glyph_core::privacy::Library::Starting => "starting",
        glyph_core::privacy::Library::Escrow => "escrow",
        glyph_core::privacy::Library::Encrypted => "encrypted",
        glyph_core::privacy::Library::Locked => "locked",
    };
    // Older servers have no size limit (and no answer): null.
    let storage = match signed.is_some() {
        true => tokio::time::timeout(Duration::from_secs(6), b.account_storage()).await.ok().and_then(Result::ok),
        false => None,
    };
    let g = acc.g();
    Ok(json!({
        "available": available,
        "official": official,
        "signed_in": signed.is_some(),
        "handle": signed.as_ref().map(|s| s.account.handle.clone()).unwrap_or_default(),
        "has_password": signed.as_ref().is_some_and(|s| s.account.has_password),
        "device_limit": limit,
        "crypto": crypto,
        "merge_pending": g.merge_pending,
        "syncing": g.syncing,
        "sync_error": g.sync_error,
        "last_sync": g.last_sync,
        "sync_pending": g.sync_pending,
        "devices": devices,
        "devices_error": devices_error,
        "storage": storage,
    }))
}

pub async fn account_login_start(core: C<'_>) -> Res<Value> {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    acc.prepare_sign_in()?;
    let start = b.account_login_start().await.map_err(err)?;
    let out = json!({ "login_id": start.login_id, "user_code": start.user_code, "url": start.url, "expires_in_s": start.expires_in_s });
    acc.g().logins.insert(start.login_id.clone(), start);
    Ok(out)
}

pub async fn account_login_poll(core: C<'_>, login_id: String) -> Res<Value> {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    let start = acc.g().logins.get(&login_id).cloned().ok_or_else(|| "not_found".to_string())?;
    match b.account_login_poll(&start).await.map_err(err)? {
        LoginPollResponse::Pending => Ok(json!({ "state": "pending" })),
        LoginPollResponse::DeviceLimit => Ok(json!({ "state": "device_limit" })),
        LoginPollResponse::Expired => {
            acc.g().logins.remove(&login_id);
            Ok(json!({ "state": "expired" }))
        }
        LoginPollResponse::Done { session } => {
            acc.g().logins.remove(&login_id);
            acc.enter().await;
            acc.alarms();
            acc.emit_account();
            acc.refresh_avatar();
            Ok(json!({ "state": "done", "handle": session.account.handle }))
        }
    }
}

pub async fn account_password_submit(core: C<'_>, handle: String, password: String, register: bool) -> Res<Value> {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    acc.prepare_sign_in()?;
    let handle = handle.trim().to_string();
    let r = if register {
        b.account_password_signup(&handle, &password).await.map(Some)
    } else {
        b.account_password_login(&handle, &password).await.map(|_| None)
    };
    match r {
        Ok(recovery) => {
            let handle = b.account().map(|a| a.account.handle).unwrap_or(handle);
            acc.enter().await;
            acc.alarms();
            acc.emit_account();
            acc.refresh_avatar();
            Ok(json!({ "handle": handle, "recovery_code": recovery }))
        }
        Err(e) => {
            acc.alarms();
            Err(err(e))
        }
    }
}

pub async fn account_unlock_keys(core: C<'_>, password: String) -> Res {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    let r = b.account_unlock_keys(&password).await;
    acc.alarms();
    r.map_err(err)?;
    // The next round uses the key.
    acc.spawn_sync();
    Ok(())
}

pub async fn account_change_password(core: C<'_>, password: String) -> Res {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    b.account_set_password(&password).await.map_err(err)?;
    // Wraps the library's key with the new password right away.
    acc.spawn_sync();
    Ok(())
}

pub async fn account_link_passkey(core: C<'_>) -> Res<Value> {
    let b = need_backend(&core)?;
    let r = b.account_link_passkey().await.map_err(err)?;
    Ok(json!({ "url": r.url }))
}

pub async fn account_rename(core: C<'_>, handle: String) -> Res<Value> {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    let a = b.account_update(AccountPatch { handle: Some(handle.trim().to_string()), ..Default::default() }).await.map_err(err)?;
    acc.emit_account();
    Ok(json!({ "handle": a.handle }))
}

pub async fn account_approve(core: C<'_>, code: String) -> Res<Value> {
    let b = need_backend(&core)?;
    let r = b.account_approve(code.trim()).await.map_err(err)?;
    Ok(json!({ "device_name": r.device_name, "device_limit_reached": r.device_limit_reached }))
}

pub async fn account_redeem(core: C<'_>, code: String) -> Res<Value> {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    let r = b.account_redeem(code.trim()).await.map_err(err)?;
    if let Some(s) = acc.g().settings.as_mut() {
        s.supporter_tier = Some(r.tier);
    }
    acc.emit_account();
    Ok(json!({ "tier": r.tier, "total_cents": r.total_cents, "badges": r.badges }))
}

pub async fn account_recovery(core: C<'_>) -> Res<String> {
    let b = need_backend(&core)?;
    b.account_new_recovery_code().await.map_err(err)
}

/// Admin API paths the dashboard may call (`/admin/v1/<path>`).
fn admin_path_ok(path: &str) -> bool {
    const ROOTS: &[&str] = &["me", "stats", "history", "status", "limits", "accounts", "account-defaults", "bans", "blocks", "jams", "cache/stats", "cache/clear", "companion/status", "app-releases", "supporters"];
    let root = path.split('?').next().unwrap_or("");
    path.len() <= 200
        && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-./?=&@%".contains(&b))
        && !path.contains("..")
        && ROOTS.iter().any(|r| root == *r || root.strip_prefix(r).is_some_and(|rest| rest.starts_with('/')))
}

/// The server dashboard (admins only): `method` GET/POST/PUT, `path` under
/// `/admin/v1/`. Errors are the server's code (`not_admin`, `owner_only`,
/// `bad_request: <why>` ...).
pub async fn admin_call(core: C<'_>, method: String, path: String, body: Option<Value>) -> Res<Value> {
    let b = need_backend(&core)?;
    let path = path.trim_start_matches('/').to_string();
    if !admin_path_ok(&path) {
        return Err("bad_path".into());
    }
    let m = match method.to_ascii_uppercase().as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        _ => return Err("bad_method".into()),
    };
    let out = b.account_admin(m, path.clone(), body).await.map_err(|e| {
        if is_signed_out(&e) {
            return "signed_out".to_string();
        }
        match e.downcast_ref::<glyph_core::server_client::ServerError>() {
            Some(s) if s.status == 400 => format!("bad_request: {}", s.message),
            Some(s) => s.code.clone(),
            None => "offline".to_string(),
        }
    })?;
    if path.ends_with("/profile/reset") {
        if let Some(acc) = acct(core) {
            acc.refresh_avatar();
        }
    }
    Ok(out)
}

/// Renames a device of the account (Devices tab, `rename_device` tool).
pub async fn account_rename_device(core: C<'_>, id: String, name: String) -> Res<Value> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(64).collect();
    if name.is_empty() {
        return Err(tr(core, "dl_device.name_empty"));
    }
    let b = need_backend(&core)?;
    let d = b.account_rename_device(&id, &name).await.map_err(err)?;
    wake_reconnect(core);
    devices_changed();
    Ok(serde_json::to_value(d).unwrap_or_default())
}

pub async fn account_remove_device(core: C<'_>, id: String) -> Res {
    let b = need_backend(&core)?;
    b.account_remove_device(&id).await.map_err(err)
}

async fn sign_out_with(core: Arc<Core>, acc: Arc<Acct>, all: bool) -> Res {
    let b = need_backend(&core)?;
    {
        let mut g = acc.g();
        if g.signing_out {
            return Ok(());
        }
        g.signing_out = true;
    }
    let lib = core.st().library.clone();
    if let Err(e) = lib.save() {
        tracing::warn!(error = %e, "library: save failed");
    }
    let res = if all { b.account_sign_out_all().await } else { b.account_sign_out().await };
    match res {
        Ok(()) => {
            acc.leave().await;
            Ok(())
        }
        Err(e) => {
            acc.g().signing_out = false;
            if b.account().is_none() {
                acc.leave().await;
            }
            Err(err(e))
        }
    }
}

pub async fn account_sign_out(core: C<'_>) -> Res {
    let acc = need_acct(core)?;
    sign_out_with(core.clone(), acc, false).await
}

pub async fn account_sign_out_all(core: C<'_>) -> Res {
    let acc = need_acct(core)?;
    sign_out_with(core.clone(), acc, true).await
}

pub async fn account_delete(core: C<'_>, handle: String) -> Res {
    let acc = need_acct(core)?;
    let core = core.clone();
    let b = need_backend(&core)?;
    let typed = handle.trim().trim_start_matches('@').to_lowercase();
    let Some(me) = b.account() else { return Err("signed_out".into()) };
    if typed != me.account.handle {
        return Err("mismatch".into());
    }
    b.account_delete(&typed).await.map_err(err)?;
    acc.leave().await;
    Ok(())
}

pub async fn account_sync_now(core: C<'_>) -> Res {
    let acc = need_acct(core)?;
    acc.sync_now().await;
    Ok(())
}

pub async fn account_merge(core: C<'_>, yes: bool) -> Res {
    let acc = need_acct(core)?;
    acc.choose_merge(yes).await
}

// ------------------------------------------------------------------ commands: profile

/// Songs and picture links of a profile as the UI shows it.
async fn profile_value(core: &Arc<Core>, acc: &Arc<Acct>, handle: &str) -> Res<Value> {
    let b = need_backend(core)?;
    let h = handle.trim().trim_start_matches('@').to_ascii_lowercase();
    let p = b.profile(&h).await.map_err(err)?;
    let avatar = match &p.avatar {
        Some(sha) => acc.image_url(&b, &p.handle, sha).await,
        None => None,
    };
    let banner = match &p.banner {
        Some(sha) => acc.image_url(&b, &p.handle, sha).await,
        None => None,
    };
    let mut playlists = Vec::new();
    for pl in &p.playlists {
        // Own playlists come from the library; others show what the server sent.
        let local = p.own.then(|| core.st().library.playlist(&pl.id).map(|l| l.tracks.clone())).flatten();
        let mut tracks = local.unwrap_or_else(|| pl.preview.clone());
        if !p.own && (tracks.len() as u32) < pl.songs && playlists.len() < 8 {
            if let Ok(full) = b.profile_playlist(&p.handle, &pl.id).await {
                tracks = full.tracks;
            }
        }
        let cover = match &pl.cover {
            Some(sha) => acc.image_url(&b, &p.handle, sha).await,
            None => None,
        };
        playlists.push(json!({ "id": pl.id, "created_at": pl.created_at, "name": pl.name, "tracks": tracks, "cover": cover }));
    }
    let sections = if !p.sections.is_empty() {
        glyph_core::config::normalize_profile_sections(&p.sections)
    } else if p.own {
        glyph_core::config::normalize_profile_sections(&core.st().config.sharing.profile_sections)
    } else {
        glyph_core::config::default_profile_sections()
    };
    Ok(json!({
        "handle": p.handle,
        "name": p.handle,
        "avatar": avatar,
        "banner": banner,
        "bio": null,
        "created_at": p.created_at,
        "followers": p.followers,
        "following": p.following,
        "badges": p.badges,
        "supporter_tier": p.supporter_tier,
        "links": p.links,
        "color": p.color,
        "now": p.now,
        "playlists": playlists,
        "top_artists": p.artists,
        "top_tracks": p.top,
        "is_me": p.own,
        "follows": p.follows,
        "private": p.private,
        "recent": p.recent,
        "sections": sections,
    }))
}

pub async fn profile(core: C<'_>, handle: String) -> Res<Value> {
    let acc = need_acct(core)?;
    profile_value(core, &acc, &handle).await
}

/// Fetches a profile picture or banner (by handle + sha256) as a data URL
/// using the signed-in account's auth, cached on disk and in memory.
pub async fn profile_image(core: C<'_>, handle: String, sha: String) -> Res<Option<String>> {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    let h = handle.trim().trim_start_matches('@').to_ascii_lowercase();
    if h.is_empty() || sha.len() != 64 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Ok(None);
    }
    Ok(acc.image_url(&b, &h, &sha).await)
}

/// `{ tracks, avatar, members: [{ handle, avatar }], added_by: { songId: handle } }`: the songs of a shown
/// playlist, the owner's avatar and who edits it with the owner.
pub async fn profile_playlist(core: C<'_>, handle: String, id: String) -> Res<Value> {
    let b = need_backend(&core)?;
    let p = b.profile_playlist(handle.trim().trim_start_matches('@'), &id).await.map_err(err)?;
    Ok(json!({ "tracks": p.tracks, "avatar": p.avatar, "members": p.members, "added_by": p.added_by }))
}

/// A website's small icon as a data URL (the server fetches it, so the site
/// never sees who looks at a profile; kept on disk locally too). `None`: no
/// icon; the app shows its own.
pub async fn profile_favicon(core: C<'_>, host: String) -> Res<Option<String>> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Ok(None);
    }
    if let Ok(acc) = need_acct(core) {
        if let Some(v) = acc.g().favicons.get(&host) {
            return Ok(v.clone());
        }
    }
    let bytes = match need_backend(core) {
        Ok(b) => match b.favicon(&host).await {
            Ok(v) => v,
            Err(e) => match glyph_core::account::cached_favicon_bytes(&host) {
                Some(v) => Some(v),
                None => return Err(err(e)),
            },
        },
        Err(_) => glyph_core::account::cached_favicon_bytes(&host),
    };
    let url = bytes.map(|b| format!("data:image/webp;base64,{}", b64_encode(&b)));
    if let Ok(acc) = need_acct(core) {
        let mut g = acc.g();
        if g.favicons.len() > 256 {
            g.favicons.clear();
        }
        g.favicons.insert(host, url.clone());
    }
    Ok(url)
}

/// Follows a person (or stops); answers the new counts.
pub async fn profile_follow(core: C<'_>, handle: String, on: bool) -> Res<Value> {
    need_acct(core)?;
    let b = need_backend(core)?;
    let f = b.profile_follow(handle.trim().trim_start_matches('@'), on).await.map_err(err)?;
    Ok(json!(f))
}

// ------------------------------------------------------------------ commands: shared playlists

/// Owner handle and owner-side playlist id of library playlist `id` (my own
/// playlist when it has no `collab` link yet).
fn collab_target(core: &Core, id: &str) -> Res<(String, String, bool)> {
    let collab = {
        let st = core.st();
        st.library.playlist(id).ok_or_else(|| "no such playlist".to_string())?.collab.clone()
    };
    match collab {
        Some(c) => Ok((c.owner.clone(), c.id.clone(), c.is_member())),
        None => {
            let me = core.backend().and_then(|b| b.account()).ok_or_else(|| "account not ready".to_string())?;
            Ok((me.account.handle, id.to_string(), false))
        }
    }
}

/// Puts a shared-playlist fetch into the library and tells the UI.
fn collab_apply(core: &Core, m: &glyph_core::collab::CollabMirror) {
    let changed = glyph_core::collab::apply(&mut core.st().library, m);
    if changed {
        core.library_changed();
    }
}

/// Puts a fresh copy of one joined playlist into the library.
fn collab_apply_one(core: &Core, p: &glyph_core::server_client::CollabPlaylist) {
    if p.role != "member" || !p.ready {
        return;
    }
    let id = glyph_core::collab::mirror_id(&p.owner.id, &p.id);
    {
        let mut st = core.st();
        let Some(pos) = st.library.playlists.iter().position(|x| x.id == id) else { return };
        let pl = glyph_core::collab::to_playlist(p, Some(&st.library.playlists[pos]));
        if st.library.playlists[pos] == pl {
            return;
        }
        st.library.playlists[pos] = pl;
    }
    core.library_changed();
}

/// Reads the shared playlists again and updates the joined ones.
async fn collab_reload(core: &Arc<Core>) -> Res<glyph_core::collab::CollabMirror> {
    let b = need_backend(core)?;
    let m = b.collab_refresh().await.map_err(err)?;
    collab_apply(core, &m);
    Ok(m)
}

/// A song change on a joined playlist (already made locally): sends it to
/// the owner's playlist; on failure reloads it and says so.
pub(crate) fn collab_push_edit(core: &Arc<Core>, id: &str, add: Vec<Track>, remove: Vec<String>) {
    if add.is_empty() && remove.is_empty() {
        return;
    }
    collab_send(core, id, glyph_core::server_client::CollabEdit { add, remove, ..Default::default() });
}

/// A rename or reorder of a joined playlist (already made locally).
pub(crate) fn collab_push_details(core: &Arc<Core>, id: &str, name: Option<String>, order: Option<Vec<String>>) {
    if name.is_none() && order.is_none() {
        return;
    }
    collab_send(core, id, glyph_core::server_client::CollabEdit { name, order, ..Default::default() });
}

fn collab_send(core: &Arc<Core>, id: &str, edit: glyph_core::server_client::CollabEdit) {
    let Ok((owner, pid, true)) = collab_target(core, id) else { return };
    let Some(b) = core.backend() else { return };
    let core = core.clone();
    crate::rt::spawn(async move {
        match b.collab_edit(&owner, &pid, edit).await {
            Ok(p) => collab_apply_one(&core, &p),
            Err(e) => {
                tracing::info!("shared playlist edit: {e:#}");
                let _ = collab_reload(&core).await;
                core.toast_key("toast.collab_failed", "error");
            }
        }
    });
}

/// Leaves a joined playlist (deleting it from the library).
pub(crate) fn collab_leave(core: &Arc<Core>, id: &str) {
    let Ok((owner, pid, true)) = collab_target(core, id) else { return };
    let Some(b) = core.backend() else { return };
    let Some(me) = b.account() else { return };
    {
        let mut st = core.st();
        st.library.playlists.retain(|p| p.id != id);
    }
    core.library_changed();
    let core = core.clone();
    crate::rt::spawn(async move {
        if let Err(e) = b.collab_remove_member(&owner, &pid, &me.account.handle).await {
            tracing::info!("leave shared playlist: {e:#}");
            let _ = collab_reload(&core).await;
            core.toast_key("toast.collab_failed", "error");
        }
    });
}

/// `collab_refresh` {} -> CollabList
pub async fn collab_refresh(core: C<'_>) -> Res<glyph_core::server_client::CollabList> {
    need_acct(core)?;
    Ok(collab_reload(core).await?.list)
}

/// Whether the server copy of an owned collaborative playlist has changes
/// that the owner's local library does not have yet.
fn owner_playlist_differs(core: &Core, id: &str, p: &glyph_core::server_client::CollabPlaylist) -> bool {
    if p.role != "owner" || !p.ready {
        return false;
    }
    let st = core.st();
    let Some(pl) = st.library.playlist(id) else { return false };
    let local_ids: Vec<String> = pl.tracks.iter().map(glyph_core::sync::track_id).collect();
    let remote_ids: Vec<String> = p.tracks.iter().map(glyph_core::sync::track_id).collect();
    local_ids != remote_ids
        || (!p.name.trim().is_empty() && pl.name != glyph_core::library::clean_playlist_name(&p.name))
        || pl.description != glyph_core::library::clean_description(&p.description)
        || pl.track_added_by != p.added_by
}

/// `collab_get` { id } -> CollabPlaylist | null (id: library playlist id).
pub async fn collab_get(core: C<'_>, id: String) -> Res<Option<glyph_core::server_client::CollabPlaylist>> {
    let acc = need_acct(core)?;
    let b = need_backend(core)?;
    let (owner, pid, _) = collab_target(core, &id)?;
    match b.collab_get(&owner, &pid).await {
        Ok(p) => {
            collab_apply_one(core, &p);
            if p.role == "owner" && (!p.members.is_empty() || !p.pending.is_empty() || p.link.is_some()) {
                let marked = {
                    let mut st = core.st();
                    match st.library.playlist_mut(&id) {
                        Some(pl) if pl.collab.is_none() => {
                            pl.collab = Some(glyph_core::library::CollabRef {
                                owner: p.owner.handle.clone(),
                                owner_id: p.owner.id.clone(),
                                id: p.id.clone(),
                                role: "owner".into(),
                            });
                            true
                        }
                        _ => false,
                    }
                };
                if marked {
                    core.library_changed();
                }
            }
            if owner_playlist_differs(core, &id, &p) {
                let acc2 = acc.clone();
                crate::rt::spawn(async move { acc2.sync_now().await });
            }
            Ok(Some(p))
        }
        Err(e) if matches!(server_error(&e), Some((404, _))) => Ok(None),
        Err(e) => Err(err(e)),
    }
}

/// `collab_invite` { id, handle? } -> { code?, url? }
pub async fn collab_invite(core: C<'_>, id: String, handle: Option<String>) -> Res<glyph_core::server_client::CollabInviteLink> {
    let acc = need_acct(core)?;
    let b = need_backend(core)?;
    let (owner, pid, member) = collab_target(core, &id)?;
    if member {
        return Err("only the owner invites".into());
    }
    let name = core.st().library.playlist(&id).map(|p| p.name.clone());
    let handle = handle.map(|h| h.trim().trim_start_matches('@').to_string()).filter(|h| !h.is_empty());
    let link = b.collab_invite(&owner, &pid, handle.as_deref(), name.as_deref()).await.map_err(err)?;
    // Readable from now on, so the people invited can see it.
    b.sync_collab_playlist(&pid);
    {
        let changed = {
            let mut st = core.st();
            match st.library.playlist_mut(&id) {
                Some(p) if p.collab.is_none() => {
                    p.collab = Some(glyph_core::library::CollabRef { owner: owner.clone(), owner_id: b.account().map(|a| a.account.id).unwrap_or_default(), id: pid.clone(), role: "owner".into() });
                    true
                }
                _ => false,
            }
        };
        if changed {
            core.library_changed();
        }
    }
    glyph_core::collab::request_refresh();
    let acc2 = acc.clone();
    crate::rt::spawn(async move { acc2.sync_now().await });
    Ok(link)
}

/// `collab_revoke_link` { id }
pub async fn collab_revoke_link(core: C<'_>, id: String) -> Res {
    need_acct(core)?;
    let b = need_backend(core)?;
    let (owner, pid, _) = collab_target(core, &id)?;
    b.collab_revoke_link(&owner, &pid).await.map_err(err)?;
    let _ = collab_reload(core).await;
    Ok(())
}

/// `collab_remove_member` { id, member } (own handle: leave).
pub async fn collab_remove_member(core: C<'_>, id: String, member: String) -> Res {
    need_acct(core)?;
    let b = need_backend(core)?;
    let (owner, pid, _) = collab_target(core, &id)?;
    b.collab_remove_member(&owner, &pid, member.trim().trim_start_matches('@')).await.map_err(err)?;
    let _ = collab_reload(core).await;
    Ok(())
}

/// `collab_invite_info` { code } -> InviteInfo
pub async fn collab_invite_info(core: C<'_>, code: String) -> Res<glyph_core::server_client::InviteInfo> {
    need_acct(core)?;
    let b = need_backend(core)?;
    b.collab_invite_info(code.trim()).await.map_err(err)
}

/// `collab_accept` { code } -> CollabSummary
pub async fn collab_accept(core: C<'_>, code: String) -> Res<glyph_core::server_client::CollabSummary> {
    need_acct(core)?;
    let b = need_backend(core)?;
    let s = b.collab_accept(code.trim()).await.map_err(err)?;
    let _ = collab_reload(core).await;
    Ok(s)
}

/// `collab_decline` { code }
pub async fn collab_decline(core: C<'_>, code: String) -> Res {
    need_acct(core)?;
    let b = need_backend(core)?;
    b.collab_decline(code.trim()).await.map_err(err)?;
    Ok(())
}

/// `playlist_search` { q } -> PublicSearch
pub async fn playlist_search(core: C<'_>, q: String) -> Res<glyph_core::server_client::PublicSearch> {
    need_acct(core)?;
    let b = need_backend(core)?;
    let q = q.trim().to_string();
    if q.is_empty() {
        return Ok(Default::default());
    }
    b.playlist_search(&q).await.map_err(err)
}

fn effective_sections(core: &Core, remote: &[String]) -> Vec<String> {
    if !remote.is_empty() {
        glyph_core::config::normalize_profile_sections(remote)
    } else {
        glyph_core::config::normalize_profile_sections(&core.st().config.sharing.profile_sections)
    }
}

async fn settings_value(core: &Arc<Core>, acc: &Arc<Acct>, s: &ProfileSettings) -> Value {
    let (mut avatar_url, mut banner_url) = (None, None);
    if let (Some(b), Some(me)) = (core.backend(), stored(core)) {
        if let Some(sha) = &s.avatar {
            avatar_url = acc.image_url(&b, &me.account.handle, sha).await;
        }
        if let Some(sha) = &s.banner {
            banner_url = acc.image_url(&b, &me.account.handle, sha).await;
        }
    }
    json!({
        "avatar": s.avatar, "banner": s.banner, "public": s.public, "show_recent": s.show_recent, "show_top": s.show_top,
        "show_now": s.show_now, "show_artists": s.show_artists,
        "playlists": s.playlists, "sections": effective_sections(core, &s.sections),
        "links": s.links, "color": s.color, "supporter_tier": s.supporter_tier,
        "avatar_url": avatar_url, "banner_url": banner_url,
    })
}

pub async fn profile_settings(core: C<'_>) -> Res<Value> {
    let acc = need_acct(core)?;
    let core = core.clone();
    let b = need_backend(&core)?;
    let s = b.profile_settings().await.map_err(err)?;
    acc.g().settings = Some(s.clone());
    Ok(settings_value(&core, &acc, &s).await)
}

/// Sends a change and keeps the server's answer.
async fn patch_profile(core: &Arc<Core>, acc: &Arc<Acct>, mut patch: ProfilePatch) -> Res {
    let b = need_backend(core)?;
    let recent_on = patch.show_recent == Some(true) || patch.show_top == Some(true) || patch.show_artists == Some(true) || patch.show_now == Some(true);
    if let Some(sec) = patch.sections.take() {
        let norm = glyph_core::config::normalize_profile_sections(&sec);
        let cfg = {
            let mut st = core.st();
            st.config.sharing.profile_sections = norm.clone();
            st.config.clone()
        };
        adopt_config(core, cfg, false).await;
        patch.sections = Some(norm);
    }
    // Shown at once; the server's answer replaces it.
    if let Some(s) = acc.g().settings.as_mut() {
        if let Some(v) = patch.public {
            s.public = v;
        }
        if let Some(v) = patch.show_recent {
            s.show_recent = v;
        }
        if let Some(v) = patch.show_top {
            s.show_top = v;
        }
        if let Some(v) = patch.show_now {
            s.show_now = v;
        }
        if let Some(v) = patch.show_artists {
            s.show_artists = v;
        }
        if let Some(v) = patch.playlists.clone() {
            s.playlists = v;
        }
        if let Some(v) = patch.sections.clone() {
            s.sections = v;
        }
        if let Some(v) = patch.links.clone() {
            s.links = v;
        }
        if let Some(v) = patch.color.clone() {
            s.color = (!v.is_empty()).then_some(v);
        }
    }
    match b.profile_update(patch).await {
        Ok(p) => {
            acc.g().settings = Some(p);
            if recent_on {
                {
                    let mut g = acc.g();
                    g.recent_sent.clear();
                    g.top_sent.clear();
                    g.now_sent = None;
                    g.artists_sent.clear();
                }
                acc.profile_recent_changed();
            }
            Ok(())
        }
        Err(e) => {
            acc.g().settings = None;
            Err(err(e))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn profile_update(
    core: C<'_>,
    public: Option<bool>,
    show_recent: Option<bool>,
    show_top: Option<bool>,
    show_now: Option<bool>,
    show_artists: Option<bool>,
    playlists: Option<Vec<String>>,
    sections: Option<Vec<String>>,
    links: Option<Vec<ProfileLink>>,
    color: Option<String>,
) -> Res {
    let acc = need_acct(core)?;
    patch_profile(core, &acc, ProfilePatch { public, show_recent, show_top, show_now, show_artists, playlists, sections, links, color }).await
}

async fn current_settings(core: &Arc<Core>, acc: &Arc<Acct>) -> Res<ProfileSettings> {
    if let Some(s) = acc.g().settings.clone() {
        return Ok(s);
    }
    let s = need_backend(core)?.profile_settings().await.map_err(err)?;
    acc.g().settings = Some(s.clone());
    Ok(s)
}

pub async fn profile_reorder_playlist(core: C<'_>, order: Vec<String>, from: usize, to: usize) -> Res {
    let acc = need_acct(core)?;
    let core = core.clone();
    let s = current_settings(&core, &acc).await?;
    if from == to || from >= order.len() || to >= order.len() {
        return Ok(());
    }
    let mut order = order;
    let id = order.remove(from);
    order.insert(to, id);
    let ids: Vec<String> = order.into_iter().filter(|i| s.playlists.contains(i)).collect();
    if ids != s.playlists {
        patch_profile(&core, &acc, ProfilePatch { playlists: Some(ids), ..Default::default() }).await?;
    }
    Ok(())
}

pub async fn profile_toggle_playlist(core: C<'_>, id: String) -> Res {
    let acc = need_acct(core)?;
    let core = core.clone();
    if core.st().library.playlist(&id).is_none_or(|p| p.local_only) {
        return Ok(());
    }
    let s = current_settings(&core, &acc).await?;
    let mut ids = s.playlists.clone();
    match ids.iter().position(|x| *x == id) {
        Some(i) => {
            ids.remove(i);
        }
        None => ids.push(id),
    }
    // Playlists deleted meanwhile drop out.
    {
        let st = core.st();
        ids.retain(|i| st.library.playlist(i).is_some());
    }
    patch_profile(&core, &acc, ProfilePatch { playlists: Some(ids), ..Default::default() }).await
}

/// Cuts a picture from the UI (already cropped) down to the upload limit.
fn prepare_upload(bytes: &[u8], banner: bool) -> Result<Vec<u8>, String> {
    if bytes.len() as u64 > glyph_core::profile_images::MAX_SOURCE_BYTES {
        return Err("too_big".into());
    }
    let img = image::load_from_memory(bytes).map_err(|_| "generic".to_string())?;
    let img = if banner { img.thumbnail(1500, 500) } else { img.thumbnail(512, 512) };
    for quality in [82.0, 70.0, 58.0] {
        let out = glyph_core::profile_images::encode_webp(&img, quality).map_err(|_| "generic".to_string())?;
        if out.len() <= glyph_core::profile_images::MAX_UPLOAD_BYTES {
            return Ok(out);
        }
    }
    Err("too_big".into())
}

async fn set_image(core: &Arc<Core>, acc: &Arc<Acct>, banner: bool, bytes: Option<Vec<u8>>) -> Res {
    let b = need_backend(core)?;
    let p = b.profile_set_image(banner, bytes).await.map_err(err)?;
    acc.g().settings = Some(p);
    acc.refresh_avatar();
    Ok(())
}

/// `image`: the cropped picture as a data URL; `null` removes it.
pub async fn profile_set_image(core: C<'_>, banner: bool, image: Option<String>) -> Res {
    let acc = need_acct(core)?;
    let bytes = match image {
        None => None,
        Some(url) => {
            let raw = b64_decode(url.split_once(',').map_or(url.as_str(), |x| x.1)).ok_or_else(|| "generic".to_string())?;
            let out = crate::rt::spawn_blocking(move || prepare_upload(&raw, banner)).await.map_err(|e| e.to_string())??;
            Some(out)
        }
    };
    set_image(core, &acc, banner, bytes).await
}

pub async fn profile_remove_image(core: C<'_>, banner: bool) -> Res {
    let acc = need_acct(core)?;
    set_image(core, &acc, banner, None).await
}

/// File dialog, then the picture is centred, cut and uploaded.
pub async fn profile_pick_image(core: C<'_>, banner: bool) -> Res {
    let acc = need_acct(core)?;
    let core = core.clone();
    let Some(path) = core.host.pick_file(None, "Images", &["jpg", "jpeg", "png", "webp"]).await? else {
        return Ok(());
    };
    let bytes = crate::rt::spawn_blocking(move || glyph_core::profile_images::prepare(&path, banner).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())??;
    set_image(&core, &acc, banner, Some(bytes)).await
}

// ------------------------------------------------------------------ commands: privacy

pub fn privacy_report(core: C) -> Value {
    use glyph_core::privacy::{report, Inputs, Library as Crypto};
    let cfg = core.st().config.clone();
    let signed = stored(&core);
    let b = core.backend();
    let library = match (&b, &signed) {
        (Some(b), Some(_)) => b.library_crypto(),
        (None, Some(_)) => Crypto::Starting,
        _ => Crypto::Guest,
    };
    let mcp_relay = cfg.mcp.enabled && cfg.mcp.mode == glyph_core::config::McpMode::Server && signed.is_some();
    let lines = report(&Inputs {
        official: official(&cfg),
        library,
        profile_playlists: b.as_ref().is_some_and(|b| b.profile_shows_playlists()),
        mcp_relay,
    });
    let lines: Vec<Value> = lines.iter().map(|l| json!({ "area": l.area, "level": l.level.name(), "note": l.note })).collect();
    let events: Vec<Value> = glyph_core::privacy::events(cfg.effective_server_url())
        .into_iter()
        .take(20)
        .map(|e| json!({ "at": e.at, "code": e.code, "detail": e.detail, "alarm": e.alarm }))
        .collect();
    json!({ "lines": lines, "events": events, "has_password": signed.is_some_and(|s| s.account.has_password) })
}

pub fn privacy_clear(core: C) {
    let server = core.st().config.effective_server_url().to_string();
    glyph_core::privacy::clear(&server);
}

/// The user signed in on the server's own web page: a notice.
pub fn privacy_record_web_login(core: C) {
    let server = core.st().config.effective_server_url().to_string();
    glyph_core::privacy::record(&server, "", false, "web_login", "");
}

// ------------------------------------------------------------------ commands: server

pub fn server_info(core: C) -> Value {
    let cfg = core.st().config.clone();
    let discord_builtin = core.host.discord_builtin();
    let auth_required = core.backend().is_some_and(|b| b.server_auth_required());
    let state = core.backend_state.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut v = match core.backend().map(|b| b.mode()) {
        Some(glyph_core::BackendMode::Server { url, server_version }) => json!({ "kind": "server", "url": url, "version": server_version }),
        Some(glyph_core::BackendMode::Direct) => json!({ "kind": "direct" }),
        Some(glyph_core::BackendMode::Incompatible { url, protocol_version }) => json!({ "kind": "incompatible", "url": url, "protocol": protocol_version }),
        None => json!({ "kind": "offline", "reason": state["reason"].as_str().unwrap_or_default() }),
    };
    if v["url"].is_null() && v["kind"] == "offline" {
        v["url"] = json!(cfg.effective_server_url());
    }
    v["auth_required"] = json!(auth_required);
    v["discord_builtin"] = json!(discord_builtin);
    v
}

// ------------------------------------------------------------------ commands: discord

pub fn discord_status(core: C) -> Value {
    let mode = {
        let st = core.st();
        if cfg!(target_os = "android") {
            if st.config.integrations.discord_mobile_mode.trim() == "direct" { "direct" } else { "relay" }
        } else if st.config.integrations.discord_desktop_mode.trim() == "direct" {
            "direct"
        } else {
            "local"
        }
    };
    let signed_in = core.backend().is_some_and(|b| b.account().is_some());
    let desktop_name = desktop_relay_online(core);
    let gw = core.host.discord_gateway_status();
    json!({
        "mode": mode,
        "state": gw.state,
        "username": gw.username,
        "error": gw.error,
        "has_token": glyph_core::discord::has_token(),
        "desktop_name": desktop_name,
        "signed_in": signed_in,
        "can_login": core.host.discord_can_login(),
    })
}

pub fn discord_set_token(core: C, token: String) -> Res<Value> {
    glyph_core::discord::save_token(&token).map_err(|e| e.to_string())?;
    core.host.discord_token_changed();
    if core.st().config.integrations.discord_sync_token {
        core.library_changed();
    }
    let st = discord_status(core);
    core.emit("discord", st.clone());
    Ok(st)
}

pub fn discord_clear_token(core: C) -> Res<Value> {
    glyph_core::discord::clear_token().map_err(|e| e.to_string())?;
    core.host.discord_token_changed();
    if core.st().config.integrations.discord_sync_token {
        core.library_changed();
    }
    let st = discord_status(core);
    core.emit("discord", st.clone());
    Ok(st)
}

pub fn discord_login(core: C) -> Res<Value> {
    core.host.discord_login()?;
    Ok(Value::Null)
}

pub async fn server_test(core: C<'_>, url: String) -> Res<Value> {
    let core = core.clone();
    let mut cfg = core.st().config.clone();
    cfg.server_url = url.trim().to_string();
    let base = cfg.effective_server_url().to_string();
    if base.is_empty() {
        return Ok(json!({ "ok": true, "text": tr(&core, "settings.server.direct"), "auth_required": false }));
    }
    // A throw-away backend, built away from the async runtime (it owns one).
    let probe_base = base.clone();
    let r = crate::rt::spawn_blocking(move || {
        let probe = glyph_core::server_access::probe(&probe_base).ok();
        let r = futures::executor::block_on(crate::guard::guard_async(Backend::new(cfg)));
        let out = r.map(|b| (b.mode(), b.server_auth_required()));
        (out, probe)
    })
    .await
    .map_err(|e| e.to_string())?;
    let (out, probe) = r;
    let text = |k: &str, vars: &[(&str, &str)]| trf(&core, k, vars);
    let v = match out {
        Ok((glyph_core::BackendMode::Server { server_version, .. }, required)) => {
            if server_version == "offline" {
                let key = if required { "settings.server.bearer.required" } else { "settings.server.unreachable" };
                json!({ "ok": false, "text": text(key, &[]), "auth_required": required })
            } else {
                json!({ "ok": true, "text": text("settings.server.ok", &[("url", &base), ("v", &server_version)]), "auth_required": required })
            }
        }
        Ok((glyph_core::BackendMode::Incompatible { protocol_version, .. }, required)) => {
            json!({ "ok": false, "text": text("status.incompatible", &[("v", &protocol_version.to_string())]), "auth_required": required })
        }
        Ok((glyph_core::BackendMode::Direct, required)) => json!({ "ok": false, "text": text("settings.server.unreachable", &[("url", &base)]), "auth_required": required }),
        Err(e) => json!({ "ok": false, "text": e, "auth_required": probe.unwrap_or(false) }),
    };
    Ok(v)
}

/// Saves the server's access token in the OS keychain (never in settings).
pub async fn server_store_token(url: String, token: String) -> Res {
    let cfg = Config { server_url: url.trim().to_string(), ..Config::default() };
    let base = cfg.effective_server_url().to_string();
    let token = token.trim().to_string();
    crate::rt::spawn_blocking(move || glyph_core::server_access::store(&base, &token).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod admin_tests {
    use super::admin_path_ok;

    #[test]
    fn dashboard_only_reaches_its_own_admin_paths() {
        for ok in ["me", "stats", "history", "accounts?limit=100&offset=0&q=al", "accounts/alice", "accounts/alice/revoke", "accounts/alice/profile/reset", "bans/remove", "blocks", "blocks/clear", "jams", "limits", "cache/clear"] {
            assert!(admin_path_ok(ok), "{ok}");
        }
        for bad in ["keys", "update/apply", "login", "accounts/alice/admin/../../keys", "statsx", "", "logs", "companion/update/apply", "http://evil/x"] {
            assert!(!admin_path_ok(bad), "{bad}");
        }
    }
}

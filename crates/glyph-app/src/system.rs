//! Settings backup, equalizer sharing, autostart, MCP info, yt-dlp,
//! diagnostics, backend retry and updates (from `src/app/settings.rs`,
//! `src/ui/transfer.rs`, `src/ui/ytdlp.rs`, `src/app/boot.rs`).

use crate::controller::Core;
use crate::settings::{apply_to_player, eq_gains};
use glyph_core::eq::{self, EqPreset};
use glyph_core::settings_share;
use glyph_core::spatial::ServerFact;
use glyph_core::updater::{UpdateInfo, UpdateStatus};
use glyph_core::Config;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use glyph_protocol::{ProviderId, Track};

type Res<T = ()> = Result<T, String>;
type C<'a> = &'a Arc<Core>;

fn err(e: impl std::fmt::Display) -> String {
    let msg = format!("{e:#}");
    let code = glyph_core::errors::classify_message(&msg, glyph_errors::codes::GX_UPD_001);
    glyph_errors::append_code(&msg, code)
}

/// Called once at start-up from `glyph_app::setup`.
pub fn setup(core: &Arc<Core>) {
    crate::mcp_tools::start(core);
    crate::deck::sync(core);
    // Once the first backend is ready, run the startup update check if enabled
    // and exit the polling task instead of waking every 500 ms forever.
    let core = core.clone();
    crate::rt::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if core.backend().is_none() {
                continue;
            }
            if core.st().config.updates.check_on_start {
                let c = core.clone();
                crate::rt::spawn(async move {
                    let _ = run_check(&c, false).await;
                });
            }
            break;
        }
    });
}

// ------------------------------------------------------- backup & share

/// Settings before the last import ("Undo").
fn undo() -> MutexGuard<'static, Option<Config>> {
    static U: Mutex<Option<Config>> = Mutex::new(None);
    U.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes `cfg` as the new settings (save, apply to the player and backend).
/// Changed sources or keys rebuild the backend.
async fn adopt(core: &Arc<Core>, cfg: Config, providers_changed: bool) {
    core.st().config = cfg.clone();
    apply_to_player(core, &cfg);
    core.config_changed();
    crate::deck::sync(core);
    if providers_changed {
        core.set_backend_state(json!({ "kind": "connecting" }));
        core.start_backend();
    } else if let Some(b) = core.backend() {
        if let Err(e) = b.set_config(cfg).await {
            tracing::warn!(error = %e, "settings: backend refused");
        }
    }
}

pub fn settings_code(core: C) -> String {
    settings_share::encode(&core.st().config)
}

pub fn settings_file(core: C) -> Value {
    json!({ "name": settings_share::FILE_NAME, "text": settings_share::to_json(&core.st().config) })
}

/// Applies a settings code or file content; the old settings stay for undo.
pub async fn settings_import(core: C<'_>, text: String) -> Res<Value> {
    let shared = settings_share::decode(&text).map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_CFG_003))?;
    let before = core.st().config.clone();
    let mut cfg = before.clone();
    let r = shared.apply(&mut cfg);
    if r.changed {
        *undo() = Some(before);
        adopt(core, cfg, r.providers_changed).await;
    }
    Ok(json!({ "changed": r.changed }))
}

pub async fn settings_undo(core: C<'_>) -> Res {
    let Some(old) = undo().take() else { return Ok(()) };
    let providers_changed = old.providers != core.st().config.providers;
    adopt(core, old, providers_changed).await;
    Ok(())
}

// ----------------------------------------------------------- equalizer

fn preset(name: &str, gains: &[f32]) -> EqPreset {
    EqPreset::new(name, eq_gains(gains))
}

/// Applies at once, does not save.
pub fn set_eq_live(core: C, enabled: bool, gains: Vec<f32>) {
    if let Some(p) = &core.player {
        p.set_equalizer(enabled, eq_gains(&gains));
    }
}

/// Matches the Sound menu presets. The discriminants also select Android drawables.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum MediaSpeed {
    Normal = 0,
    Fast = 1,
    Slow = 2,
    Custom = 3,
}

impl MediaSpeed {
    pub fn from_fx(fx: glyph_protocol::playback::AudioFx) -> Self {
        let mix = if fx.reverb_enabled { fx.reverb_mix } else { 0.0 };
        if fx.is_neutral() {
            Self::Normal
        } else if fx.link_speed_pitch && (fx.speed - 1.25).abs() < 0.005 && mix < 0.005 {
            Self::Fast
        } else if fx.link_speed_pitch && (fx.speed - 0.85).abs() < 0.005 && (mix - 0.4).abs() < 0.005 {
            Self::Slow
        } else {
            Self::Custom
        }
    }
}

pub fn cycle_media_speed(core: C) {
    use glyph_protocol::playback::AudioFx;
    let player = core.player_dto();
    let next = match MediaSpeed::from_fx(player.audio_fx.unwrap_or_default()) {
        MediaSpeed::Normal => AudioFx { speed: 1.25, pitch_st: 3.9, ..AudioFx::default() },
        MediaSpeed::Fast => AudioFx {
            speed: 0.85, pitch_st: -2.8, reverb_enabled: true, reverb_mix: 0.4, ..AudioFx::default()
        },
        MediaSpeed::Slow => player.current.as_ref().and_then(|track| {
            let key = glyph_core::dedupe::ui_track_key(track);
            let st = core.st();
            let saved = st.config.audio.fx_tracks.get(&key)?;
            Some(AudioFx {
                speed: saved.speed,
                pitch_st: saved.pitch,
                link_speed_pitch: saved.link,
                reverb_enabled: saved.reverb > 0,
                reverb_mix: f32::from(saved.reverb) / 100.0,
            })
        }).filter(|fx| fx.is_valid() && MediaSpeed::from_fx(*fx) == MediaSpeed::Custom).unwrap_or_default(),
        MediaSpeed::Custom => AudioFx::default(),
    };
    set_audio_fx(core, next.speed, next.pitch_st, next.link_speed_pitch, next.reverb_enabled, next.reverb_mix);
}

/// Applies real-time playback effects (speed, pitch, reverb) live.
pub fn set_audio_fx(
    core: C,
    speed: f32,
    pitch_st: f32,
    link_speed_pitch: bool,
    reverb_enabled: bool,
    reverb_mix: f32,
) {
    let p = glyph_audio::fx::Params {
        speed,
        pitch_st,
        link_speed_pitch,
        reverb_enabled,
        reverb_mix,
    }
    .sanitized();
    if crate::account::control(
        core,
        glyph_protocol::playback::Command::AudioFx {
            speed: p.speed,
            pitch_st: p.pitch_st,
            link_speed_pitch: p.link_speed_pitch,
            reverb_enabled: p.reverb_enabled,
            reverb_mix: if p.reverb_enabled { p.reverb_mix } else { 0.0 },
        },
    ) {
        return;
    }
    if let Some(player) = &core.player {
        player.set_audio_fx(p);
    }
    core.playback_changed();
    core.emit_player();
}

/// Resolves official slowed / sped up versions via the shared server cache.
pub async fn resolve_versions(core: C<'_>, track: glyph_protocol::Track) -> Res<Value> {
    let Some(b) = core.backend() else {
        return Ok(json!({ "versions": [], "cached": false }));
    };
    b.resolve_versions(&track).await.map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_SRC_004))
}

/// Records a listener's chosen official version in the shared server cache.
pub async fn pick_version(
    core: C<'_>,
    base: glyph_protocol::Track,
    version: glyph_protocol::Track,
    label: String,
    kind: String,
) -> Res<Value> {
    let Some(b) = core.backend() else {
        return Ok(json!({ "ok": false, "versions": [] }));
    };
    b.pick_version(&base, &version, label, kind).await.map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_SRC_004))
}

pub fn eq_code(name: String, gains: Vec<f32>) -> String {
    eq::encode(&preset(&name, &gains))
}

pub fn eq_file(name: String, gains: Vec<f32>) -> Value {
    let p = preset(&name, &gains);
    let file = format!("{}.{}", p.name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-"), eq::FILE_EXT);
    json!({ "name": file, "text": eq::to_file(&p) })
}

/// A share code or `.glyph-eq` file text; `null` when it is neither.
pub fn eq_import(text: String) -> Res<Option<Value>> {
    if !eq::is_code(&text) && !text.trim().starts_with('{') {
        return Ok(None);
    }
    let p = eq::decode(&text).map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_CFG_004))?;
    Ok(Some(json!({ "name": p.name, "gains": p.gains() })))
}

/// Saves the current curve as an own preset (same name: replaced) and selects it.
pub fn eq_preset_save(core: C, name: String) {
    let cfg = {
        let mut st = core.st();
        let gains = eq_gains(&st.config.audio.eq_gains);
        let p = EqPreset::new(&name, gains);
        if p.name.is_empty() {
            return;
        }
        let a = &mut st.config.audio;
        match a.eq_user_presets.iter_mut().find(|e| e.name.eq_ignore_ascii_case(&p.name)) {
            Some(e) => *e = p.clone(),
            None => a.eq_user_presets.push(p.clone()),
        }
        a.eq_enabled = true;
        a.eq_preset = format!("user:{}", p.name);
        a.eq_gains = p.gains().to_vec();
        st.config.clone()
    };
    apply_to_player(&core, &cfg);
    core.config_changed();
}

// -------------------------------------------------------------- system

/// Start with the computer on / off. Rejects with the error text; the UI
/// writes the setting itself.
pub fn set_autostart(on: bool) -> Res {
    crate::host::get().set_autostart(on).map_err(|e| {
        tracing::warn!("autostart: {e}");
        e
    })
}

/// Version, OS and setup summary for bug reports (no keys, no personal data).
pub fn diagnostics(core: C) -> String {
    let backend = {
        let v = core.backend_state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match v["kind"].as_str() {
            Some("ready") => format!("ready ({})", v["mode"].as_str().unwrap_or("")),
            Some(k) => format!("{k} {}", v["reason"].as_str().unwrap_or("")).trim().to_string(),
            None => String::new(),
        }
    };
    let st = core.st();
    let lang = if st.config.language.is_empty() { "en" } else { st.config.language.as_str() };
    format!(
        "Glyph {}\nOS: {} {}\nTarget: {}\nProtocol: v{}\nBackend: {}\nProviders: {:?}\nLanguage: {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        glyph_core::updater::current_target(),
        glyph_protocol::PROTOCOL_VERSION,
        backend,
        st.config.providers.enabled,
        lang,
    )
}

/// Builds the backend again with the current settings.
pub fn retry_backend(core: C) {
    core.set_backend_state(json!({ "kind": "connecting" }));
    core.start_backend();
}

// ----------------------------------------------------------------- MCP

pub fn mcp_info(core: C) -> Value {
    crate::mcp_tools::info(core)
}

pub fn mcp_rotate_token(core: C) {
    crate::mcp_tools::rotate_token(core);
}

// -------------------------------------------------------------- yt-dlp

fn ytdlp_json(s: &glyph_core::ytdlp::YtDlpStatus) -> Value {
    json!({
        "path": s.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "version": s.version, "js_runtime": s.js_runtime, "can_install": s.can_install, "managed": s.managed,
        "update_available": s.update_available, "latest_version": s.latest_version, "update_error": s.update_error,
    })
}

/// The last yt-dlp status and when it was read (kept 15 minutes, like the
/// GPUI settings page; `force` reads again).
fn ytdlp_cache() -> MutexGuard<'static, Option<(Instant, Value)>> {
    static C: Mutex<Option<(Instant, Value)>> = Mutex::new(None);
    C.lock().unwrap_or_else(|e| e.into_inner())
}

pub async fn ytdlp_status(core: C<'_>, force: Option<bool>) -> Res<Value> {
    if !force.unwrap_or(false) {
        if let Some((at, v)) = &*ytdlp_cache() {
            if at.elapsed() < Duration::from_secs(900) {
                return Ok(v.clone());
            }
        }
    }
    let b = core.backend_or_err()?;
    let v = ytdlp_json(&b.ytdlp_status().await.map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_SRC_011))?);
    *ytdlp_cache() = Some((Instant::now(), v.clone()));
    Ok(v)
}

pub async fn ytdlp_install(core: C<'_>) -> Res<Value> {
    let b = core.backend_or_err()?;
    let v = ytdlp_json(&b.install_ytdlp().await.map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_SRC_011))?);
    *ytdlp_cache() = Some((Instant::now(), v.clone()));
    Ok(v)
}

fn rdlp_json(s: &glyph_core::ytnative::RdlpStatus) -> Value {
    json!({
        "path": s.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "version": s.version, "can_install": s.can_install, "managed": s.managed,
        "update_available": s.update_available, "latest_version": s.latest_version, "update_error": s.update_error,
    })
}

fn rdlp_cache() -> MutexGuard<'static, Option<(Instant, Value)>> {
    static C: Mutex<Option<(Instant, Value)>> = Mutex::new(None);
    C.lock().unwrap_or_else(|e| e.into_inner())
}

pub async fn rdlp_status(core: C<'_>, force: Option<bool>) -> Res<Value> {
    if !force.unwrap_or(false) {
        if let Some((at, v)) = &*rdlp_cache() {
            if at.elapsed() < Duration::from_secs(900) { return Ok(v.clone()); }
        }
    }
    let b = core.backend_or_err()?;
    let v = rdlp_json(&b.rdlp_status().await.map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_SRC_011))?);
    *rdlp_cache() = Some((Instant::now(), v.clone()));
    Ok(v)
}

pub async fn rdlp_install(core: C<'_>) -> Res<Value> {
    let b = core.backend_or_err()?;
    let v = rdlp_json(&b.install_rdlp().await.map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_SRC_011))?);
    *rdlp_cache() = Some((Instant::now(), v.clone()));
    Ok(v)
}

/// The pointer rested on a song row: look the song up now (YouTube songs
/// also get a local yt-dlp going), so a click plays at once
/// (`prefetch_on_hover` in `src/ui/ytdlp.rs`).
pub fn prefetch_hover(core: C, track: Track) {
    let Some(b) = core.backend() else { return };
    let key = glyph_core::dedupe::track_key(&track);
    if core.st().current.as_ref().is_some_and(|c| glyph_core::dedupe::track_key(c) == key) {
        return;
    }
    let youtube = track.source == ProviderId::YouTube || track.external_ids.contains_key(&ProviderId::YouTube);
    if youtube && b.local_youtube() {
        b.prefetch(vec![track]);
    } else {
        b.warm(vec![track]);
    }
}

/// The UI's key for a song in spatial answers: `"<source>:<id>"`.
fn spatial_ui_key(t: &Track) -> String {
    let source = serde_json::to_value(t.source).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    format!("{source}:{}", t.id)
}

fn spatial_json(info: &glyph_core::spatial::SpatialInfo) -> Value {
    json!({ "channels": info.channels, "alternative": info.alternative })
}

/// Songs waiting for a spatial check, and whether a worker runs.
static SPATIAL_QUEUE: Mutex<(std::collections::VecDeque<Track>, bool)> = Mutex::new((std::collections::VecDeque::new(), false));
/// Most songs waiting; the oldest requests give way to what is on screen now.
const SPATIAL_QUEUE_MAX: usize = 300;
/// Songs asked in one batch (matches the server's MAX_ITEMS = 8 so cached
/// rows come back in half the roundtrips).
const SPATIAL_BATCH: usize = 8;
/// How often a song the server has not finished is asked about again, and
/// the wait before each new ask.
const SPATIAL_MAX_TRIES: u8 = 8;
const SPATIAL_RETRY: Duration = Duration::from_secs(20);
/// Asks so far per song (by track key) that the server left unfinished.
static SPATIAL_TRIES: std::sync::LazyLock<Mutex<std::collections::HashMap<String, u8>>> =
    std::sync::LazyLock::new(Default::default);

fn spatial_payload(t: &Track, info: &glyph_core::spatial::SpatialInfo) -> Value {
    let mut payload = spatial_json(info);
    payload["key"] = json!(spatial_ui_key(t));
    payload
}

/// Spatial audio facts for songs on screen: the kept answers at once
/// (`{"<source>:<id>": {channels, alternative}}`). Songs not checked yet are
/// queued and checked in the background; each answer arrives as a
/// `glyph://spatial` event (`{key, channels, alternative}`).
///
/// The Glyph server does the search by default (it keeps the answer for every
/// listener); only in the "This device" mode does this computer search
/// itself. Spatial audio does not have to be on: the orbit icon shows either
/// way.
pub fn spatial_check(core: C, tracks: Vec<Track>) -> Value {
    let Some(b) = core.backend() else { return json!({}) };
    let mut known = serde_json::Map::new();
    let mut todo = Vec::new();
    for t in tracks.into_iter().take(200) {
        match b.spatial_cached(&t) {
            Some(info) => {
                known.insert(spatial_ui_key(&t), spatial_json(&info));
            }
            None => todo.push(t),
        }
    }
    if !todo.is_empty() {
        let start = {
            let mut q = SPATIAL_QUEUE.lock().unwrap();
            for t in todo {
                let k = spatial_ui_key(&t);
                if !q.0.iter().any(|x| spatial_ui_key(x) == k) {
                    q.0.push_back(t);
                }
            }
            while q.0.len() > SPATIAL_QUEUE_MAX {
                q.0.pop_front();
            }
            !std::mem::replace(&mut q.1, true)
        };
        if start {
            let core = core.clone();
            crate::rt::spawn(async move {
                loop {
                    let batch = {
                        let mut q = SPATIAL_QUEUE.lock().unwrap();
                        let mut batch = Vec::new();
                        while batch.len() < SPATIAL_BATCH {
                            match q.0.pop_front() {
                                Some(t) => batch.push(t),
                                None => {
                                    q.1 = false;
                                    break;
                                }
                            }
                        }
                        batch
                    };
                    if batch.is_empty() {
                        break;
                    }
                    let Some(b) = core.backend() else { continue };
                    // Answer any song that another source already cached while
                    // this batch waited, so its UI key still gets the event.
                    let mut uncached = Vec::with_capacity(batch.len());
                    for t in batch {
                        if let Some(info) = b.spatial_cached(&t) {
                            core.emit("spatial", spatial_payload(&t, &info));
                        } else {
                            uncached.push(t);
                        }
                    }
                    if uncached.is_empty() {
                        continue;
                    }
                    // "This device" searches here; otherwise the Glyph server
                    // checks and keeps the answer for every listener.
                    let local_mode = {
                        let c = core.st();
                        c.config.providers.local_search
                            || c.config.providers.youtube_mode == glyph_core::config::YouTubeMode::Local
                    };
                    // A local file's own channels are the truth (no network).
                    let (local, remote): (Vec<Track>, Vec<Track>) =
                        uncached.into_iter().partition(|t| b.local_file_path(t).is_some());
                    for t in local {
                        if let Some(info) = b.spatial_check(&t).await {
                            core.emit("spatial", spatial_payload(&t, &info));
                        }
                    }
                    if remote.is_empty() {
                        continue;
                    }
                    if local_mode {
                        for t in remote {
                            if let Some(info) = b.spatial_check(&t).await {
                                core.emit("spatial", spatial_payload(&t, &info));
                            }
                        }
                    } else {
                        let facts = b.spatial_server(&remote).await;
                        let mut again = Vec::new();
                        if facts.len() != remote.len() {
                            // Transient network / timeout / rate-limit failure:
                            // retry like pending instead of dropping the batch.
                            let mut tries = SPATIAL_TRIES.lock().unwrap();
                            for t in remote {
                                let n = tries.entry(glyph_core::dedupe::track_key(&t)).or_insert(0);
                                *n += 1;
                                if *n <= SPATIAL_MAX_TRIES {
                                    again.push(t);
                                }
                            }
                        } else {
                            for (t, fact) in remote.into_iter().zip(facts) {
                                match fact {
                                    ServerFact::Found(info) => {
                                        SPATIAL_TRIES.lock().unwrap().remove(&glyph_core::dedupe::track_key(&t));
                                        core.emit("spatial", spatial_payload(&t, &info));
                                    }
                                    ServerFact::None => {
                                        SPATIAL_TRIES.lock().unwrap().remove(&glyph_core::dedupe::track_key(&t));
                                    }
                                    ServerFact::Pending => {
                                        let mut tries = SPATIAL_TRIES.lock().unwrap();
                                        let n = tries.entry(glyph_core::dedupe::track_key(&t)).or_insert(0);
                                        *n += 1;
                                        if *n <= SPATIAL_MAX_TRIES {
                                            again.push(t);
                                        }
                                    }
                                }
                            }
                        }
                        // The server keeps what it already checked, so asking
                        // again a bit later picks up where it stopped.
                        if !again.is_empty() {
                            let core = core.clone();
                            crate::rt::spawn(async move {
                                tokio::time::sleep(SPATIAL_RETRY).await;
                                spatial_check(&core, again);
                            });
                        }
                    }
                }
            });
        }
    }
    Value::Object(known)
}

/// Checks one song for a spatial version now, the same way as
/// [`spatial_check`] (this device or the Glyph server, by mode), and tells
/// the UI. Used before a song is preloaded, so it starts as 5.1 at once.
pub async fn spatial_ensure(core: C<'_>, track: &Track) {
    let Some(b) = core.backend() else { return };
    if b.spatial_cached(track).is_some() {
        return;
    }
    let local_mode = {
        let c = core.st();
        c.config.providers.local_search || c.config.providers.youtube_mode == glyph_core::config::YouTubeMode::Local
    };
    if local_mode || b.local_file_path(track).is_some() {
        if let Some(info) = b.spatial_check(track).await {
            core.emit("spatial", spatial_payload(track, &info));
        }
        return;
    }
    let facts = b.spatial_server(std::slice::from_ref(track)).await;
    if let Some(ServerFact::Found(info)) = facts.into_iter().next() {
        core.emit("spatial", spatial_payload(track, &info));
    }
}

/// Resolves and prewarms one track ahead of playback (e.g. Taste Rate cards),
/// returning `true` when a playable source is ready.
pub async fn warm_track(core: C<'_>, track: Track) -> bool {
    let Some(b) = core.backend() else { return false };
    b.warm_one(&track).await
}

// ------------------------------------------------------------- updates

#[derive(Default)]
struct Upd {
    checking: bool,
    installing: Option<(u64, u64)>,
    installed: bool,
    error: Option<String>,
    status: Option<UpdateStatus>,
}

fn upd() -> MutexGuard<'static, Upd> {
    static U: std::sync::OnceLock<Mutex<Upd>> = std::sync::OnceLock::new();
    U.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn status_json(s: &Option<UpdateStatus>) -> Value {
    match s {
        None => json!({ "kind": "none" }),
        Some(UpdateStatus::UpToDate { current }) => json!({ "kind": "up_to_date", "current": current }),
        Some(UpdateStatus::Skipped) => json!({ "kind": "skipped" }),
        Some(UpdateStatus::Available(i)) => json!({
            "kind": "available", "version": i.version, "can_self_install": i.can_self_install,
            "html_url": i.html_url, "release_package": glyph_core::updater::is_release_package(),
            "downgrade": i.downgrade, "notes": i.notes,
        }),
    }
}

/// Checks for a newer version. `manual`: the "Check" button (never skipped,
/// never installs by itself); else the start-up check.
pub async fn run_check(core: &Arc<Core>, manual: bool) -> Res<Value> {
    let b = core.backend_or_err()?;
    {
        let mut u = upd();
        u.checking = true;
        u.error = None;
    }
    let r = if manual { b.check_for_update().await } else { b.check_for_update_auto().await };
    let mut auto_install = None;
    let out = {
        let mut u = upd();
        u.checking = false;
        match r {
            Ok(UpdateStatus::Skipped) if !manual => {}
            Ok(st) => {
                // Going back to stable is only offered in Settings > About:
                // no "update" event, never installed by itself.
                if let UpdateStatus::Available(i) = &st {
                    if !i.downgrade {
                        core.emit("update", update_json(&u, i));
                        if !manual && i.can_self_install && core.st().config.updates.auto_install {
                            auto_install = Some(i.clone());
                        }
                    }
                }
                u.status = Some(st);
            }
            Err(e) => u.error = Some(coded(&e)),
        }
        match &u.error {
            Some(e) if manual => Err(e.clone()),
            _ => Ok(status_json(&u.status)),
        }
    };
    if auto_install.is_some() {
        let c = core.clone();
        crate::rt::spawn(async move {
            let _ = install(&c).await;
        });
    }
    out
}

/// The update error with its `GX-UPD-...` (or network) code, so the UI does
/// not fall back to the generic GX-UPD-001.
fn coded(e: &anyhow::Error) -> String {
    glyph_core::errors::format_coded(e, glyph_errors::codes::GX_UPD_001)
}

/// Downloads, verifies and installs the update found by the last check.
/// One install at a time: the start-up auto install and a click on
/// "Update" used to run side by side and delete each other's download.
pub async fn install(core: &Arc<Core>) -> Res {
    static RUNNING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = RUNNING.lock().await;
    if upd().installed {
        return Ok(());
    }
    let b = core.backend_or_err()?;
    let info = match &upd().status {
        Some(UpdateStatus::Available(i)) => i.clone(),
        _ => return Err(err("no update available")),
    };
    upd().installing = Some((0, 0));
    core.emit("update_progress", json!([0, 0]));
    let (tx, mut rx) = glyph_core::flume_like::channel::<(u64, u64)>();
    // Joined, not spawned: a late progress value must not arrive after the end.
    let progress = async {
        let mut shown = 0;
        while let Some((done, total)) = rx.recv().await {
            upd().installing = Some((done, total));
            let percent = (done * 100).checked_div(total).unwrap_or(0);
            if percent != shown {
                shown = percent;
                core.emit("update_progress", json!([done, total]));
            }
        }
    };
    let (r, ()) = tokio::join!(b.install_update(info, tx), progress);
    let installed = {
        let mut u = upd();
        u.installing = None;
        match r {
            Ok(()) => {
                u.installed = true;
                match &u.status {
                    Some(UpdateStatus::Available(i)) if !i.downgrade => Some(update_json(&u, i)),
                    _ => None,
                }
            }
            Err(e) => {
                let msg = coded(&e);
                u.error = Some(msg.clone());
                drop(u);
                core.emit("update_progress", Value::Null);
                return Err(msg);
            }
        }
    };
    core.emit("update_progress", Value::Null);
    if let Some(update) = installed {
        core.emit("update", update);
    }
    Ok(())
}

/// The `update` event and snapshot value.
fn update_json(u: &Upd, i: &UpdateInfo) -> Value {
    json!({
        "version": i.version, "notes": i.notes, "installed": u.installed,
        "installing": u.installing, "can_self_install": i.can_self_install,
    })
}

/// Currently known non-downgrade update for the initial UI snapshot.
pub fn current_update() -> Value {
    let u = upd();
    match &u.status {
        Some(UpdateStatus::Available(i)) if !i.downgrade => {
            update_json(&u, i)
        }
        _ => Value::Null,
    }
}

/// Whether the server asked this app to update (`app_outdated` event too):
/// `{ outdated, min, current }`.
pub fn app_outdated() -> Value {
    let o = glyph_core::app_outdated::current();
    json!({ "outdated": o.is_some(), "min": o.and_then(|o| o.min), "current": glyph_core::app_outdated::APP_VERSION })
}

pub fn update_state() -> Value {
    let u = upd();
    json!({
        "checking": u.checking,
        "installing": u.installing,
        "installed": u.installed,
        "error": u.error,
        "status": status_json(&u.status),
        "suggested_variant": glyph_core::updater::suggested_android_variant(),
    })
}

pub async fn update_check(core: C<'_>, manual: Option<bool>) -> Res<Value> {
    run_check(core, manual.unwrap_or(true)).await
}

pub async fn update_install(core: C<'_>) -> Res {
    install(core).await
}

pub fn update_restart(core: C) {
    core.save_if_dirty();
    core.host.restart();
}

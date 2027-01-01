use glyph_app::controller::Core;
use glyph_app::host::Host;
use glyph_audio::{BackendKind, MediaKeyEvent, MediaKeys, Status};
use glyph_core::dedupe::track_key;
use glyph_protocol::Track;
use serde_json::Value;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub type EmitFn = extern "C" fn(*const c_char, *const c_char);
pub type CompleteFn = extern "C" fn(i64, bool, *const c_char);
pub type OpenUrlFn = extern "C" fn(*const c_char);
pub type ClipboardFn = extern "C" fn(*const c_char);
pub type ShareTextFn = extern "C" fn(*const c_char, *const c_char);
pub type ShareImageFn = extern "C" fn(*const u8, usize, *const c_char, bool);
pub type PickFn = extern "C" fn(bool, *const c_char);
pub type NotifyFn = extern "C" fn(*const c_char);
pub type NowPlayingFn = extern "C" fn(
    *const c_char,
    *const c_char,
    bool,
    bool,
    i64,
    i64,
    *const c_char,
    bool,
);
pub type ResetFn = extern "C" fn() -> bool;
pub type ActivateAudioFn = extern "C" fn();

#[derive(Clone, Copy, Default)]
struct Callbacks {
    emit: Option<EmitFn>,
    complete: Option<CompleteFn>,
    open_url: Option<OpenUrlFn>,
    clipboard: Option<ClipboardFn>,
    share_text: Option<ShareTextFn>,
    share_image: Option<ShareImageFn>,
    pick: Option<PickFn>,
    notify: Option<NotifyFn>,
    now_playing: Option<NowPlayingFn>,
    reset: Option<ResetFn>,
    activate_audio: Option<ActivateAudioFn>,
}

struct IosAppState {
    rt: tokio::runtime::Runtime,
    core: Arc<Core>,
}

static CALLBACKS: Mutex<Callbacks> = Mutex::new(Callbacks {
    emit: None,
    complete: None,
    open_url: None,
    clipboard: None,
    share_text: None,
    share_image: None,
    pick: None,
    notify: None,
    now_playing: None,
    reset: None,
    activate_audio: None,
});
static STATE: OnceLock<Arc<IosAppState>> = OnceLock::new();
static PICK: Mutex<Option<flume::Sender<Option<String>>>> = Mutex::new(None);
static PENDING_URL: Mutex<Option<String>> = Mutex::new(None);
/// Glyph paused for a call or another app and plays on when iOS says so.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
const NO_FOLDER_ACCESS: &str = "no_folder_access";

fn cstr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
}

fn with_c<R>(s: &str, f: impl FnOnce(*const c_char) -> R) -> R {
    let c = CString::new(s.replace('\0', "")).unwrap_or_else(|_| CString::new("").unwrap());
    f(c.as_ptr())
}

fn callbacks() -> Callbacks {
    *CALLBACKS.lock().unwrap_or_else(|e| e.into_inner())
}

fn encode_uri_component(s: &str) -> String {
    let mut enc = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            enc.push(b as char);
        } else {
            enc.push_str(&format!("%{b:02X}"));
        }
    }
    enc
}

#[derive(Default)]
struct MediaState {
    keys: Option<MediaKeys>,
    rx: Option<flume::Receiver<MediaKeyEvent>>,
    cover_cache: Arc<Mutex<(Option<String>, Option<PathBuf>, bool)>>,
}

struct IosHost {
    media: Mutex<MediaState>,
}

impl IosHost {
    fn new() -> Self {
        let (keys, rx) = match glyph_app::guard::guard_res(|| MediaKeys::new(None)) {
            Ok(mk) => {
                let rx = mk.events();
                (Some(mk), Some(rx))
            }
            Err(e) => {
                tracing::warn!("media keys init failed: {e}");
                (None, None)
            }
        };
        Self {
            media: Mutex::new(MediaState {
                keys,
                rx,
                cover_cache: Arc::new(Mutex::new((None, None, false))),
            }),
        }
    }
}

fn toggle_like_current(core: &Arc<Core>) {
    let cur = core.st().current.clone();
    if let Some(t) = cur {
        core.st().library.toggle_like(&t);
        core.library_changed();
    }
}

fn fetch_cover_if_needed(
    core: &Arc<Core>,
    track: &Track,
    cache: &Arc<Mutex<(Option<String>, Option<PathBuf>, bool)>>,
) -> Option<PathBuf> {
    let key = track_key(track);
    {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.0.as_deref() == Some(&key) {
            return c.1.clone();
        }
    }
    let b = core.backend()?;
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = (Some(key.clone()), None, true);
    let track = track.clone();
    let cache = cache.clone();
    glyph_app::rt::spawn(async move {
        for wait in [0, 5, 20] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            if cache.lock().unwrap_or_else(|e| e.into_inner()).0.as_deref() != Some(&key) {
                return;
            }
            let path = b.cover(&track).await.ok().flatten();
            let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
            if c.0.as_deref() != Some(&key) {
                return;
            }
            if path.is_some() {
                c.1 = path;
                c.2 = false;
                return;
            }
        }
    });
    None
}

impl Host for IosHost {
    fn reset_local_data(&self) -> Result<(), String> {
        match callbacks().reset {
            Some(f) if f() => Ok(()),
            _ => Err("iOS could not clear app data".into()),
        }
    }

    fn emit(&self, event: &str, payload: Value) {
        if matches!(
            event,
            "glyph://player" | "glyph://spectrum" | "glyph://queue" | "glyph://devices"
        ) && STATE.get().is_some_and(|s| s.core.is_ui_hidden())
        {
            return;
        }
        let json = serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string());
        if let Some(f) = callbacks().emit {
            with_c(event, |e| with_c(&json, |p| f(e, p)));
        }
    }

    fn asset_url(&self, path: &Path) -> String {
        let p = path.to_string_lossy();
        format!("glyph://localhost/__asset__?path={}", encode_uri_component(&p))
    }

    fn run_on_main_thread(&self, f: Box<dyn FnOnce() + Send>) {
        f();
    }

    fn on_tick(&self, core: &Arc<Core>) {
        if let Some(raw) = PENDING_URL.lock().unwrap_or_else(|e| e.into_inner()).take() {
            glyph_app::links::apply(core, &raw);
        }

        let events: Vec<MediaKeyEvent> = {
            let m = self.media.lock().unwrap_or_else(|e| e.into_inner());
            m.rx.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default()
        };
        for ev in events {
            match ev {
                MediaKeyEvent::Play => core.media_play(),
                MediaKeyEvent::Pause => core.media_pause(),
                MediaKeyEvent::Toggle => core.toggle_play(),
                MediaKeyEvent::Next => core.next(false),
                MediaKeyEvent::Previous => core.previous(),
                MediaKeyEvent::Stop => {
                    if let Some(p) = &core.player {
                        p.stop();
                    }
                }
                MediaKeyEvent::SeekForward => core.seek(core.player_dto().position + 5.0),
                MediaKeyEvent::SeekBackward => core.seek((core.player_dto().position - 5.0).max(0.0)),
                MediaKeyEvent::Like => toggle_like_current(core),
                MediaKeyEvent::Shuffle => core.set_shuffle(!core.player_dto().shuffle),
                MediaKeyEvent::Repeat => {
                    core.set_repeat(glyph_app::dto::next_repeat(core.player_dto().repeat))
                }
                MediaKeyEvent::Download => {
                    if let Some(track) = core.st().current.clone() {
                        glyph_app::storage::download_tracks(core, vec![track], false);
                    }
                }
                MediaKeyEvent::CycleSpeed => glyph_app::system::cycle_media_speed(core),
                MediaKeyEvent::SeekTo(ms) => core.seek(ms as f64 / 1000.0),
                MediaKeyEvent::Volume(v) => core.set_volume(f32::from(v) / 100.0),
            }
        }

        let _remote_on = glyph_app::jam::remote_on();
        let ps = core.player_state();
        let (current, liked, playing, buffering, position) = {
            let st = core.st();
            let active_ps = (!st.player_stale).then_some(ps.as_ref()).flatten();
            let current = st.current.clone().or_else(|| active_ps.and_then(|s| s.track.clone()));
            let liked = current.as_ref().is_some_and(|c| st.library.is_liked(c));
            let hold = glyph_app::jam::hold_play();
            let loading_src = active_ps.is_some_and(|s| s.status == Status::Loading);
            let ended = active_ps.is_some_and(|s| s.status == Status::Ended);
            let loading = st.resolving || st.radio_loading;
            let playing = (active_ps.is_some_and(|s| s.status == Status::Playing) && !loading)
                || (loading && !hold);
            let buffering = (loading || loading_src) && !hold;
            let pos = if loading || st.error.is_some() || ended {
                st.resume_at.unwrap_or(Duration::ZERO)
            } else if let Some(restored) = st.restored_pos {
                restored
            } else {
                active_ps.map_or(Duration::ZERO, |s| s.position)
            };
            (current, liked, playing, buffering, pos)
        };

        glyph_app::other_audio::tick(core);

        let m = self.media.lock().unwrap_or_else(|e| e.into_inner());
        let cover = current
            .as_ref()
            .and_then(|t| fetch_cover_if_needed(core, t, &m.cover_cache));
        if let Some(mk) = &m.keys {
            mk.set_playback_state(current.as_ref(), playing, buffering, position);
            mk.set_artwork(cover.as_deref(), liked);
        }
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        match callbacks().open_url {
            Some(f) => {
                with_c(url, |u| f(u));
                Ok(())
            }
            None => Err("iOS host unavailable (GX-MOB-003)".into()),
        }
    }

    fn can_notify(&self) -> bool {
        callbacks().notify.is_some()
    }

    fn notify(&self, notice: &glyph_app::notify::Notice) {
        if let Some(f) = callbacks().notify {
            let json = serde_json::to_string(notice).unwrap_or_default();
            with_c(&json, |j| f(j));
        }
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        match callbacks().clipboard {
            Some(f) => {
                with_c(text, |t| f(t));
                Ok(())
            }
            None => Err("iOS host unavailable (GX-MOB-003)".into()),
        }
    }

    fn pick_file(
        &self,
        _title: Option<&str>,
        _filter_name: &str,
        extensions: &'static [&'static str],
    ) -> glyph_app::host::BoxFuture<'static, Result<Option<PathBuf>, String>> {
        let (tx, rx) = flume::bounded(1);
        *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let images = !extensions.is_empty()
            && extensions
                .iter()
                .all(|e| matches!(*e, "png" | "jpg" | "jpeg" | "webp" | "gif"));
        let mimes = if images { "image/*" } else { "*/*" };
        let called = callbacks().pick.map(|f| with_c(mimes, |m| f(false, m)));
        Box::pin(async move {
            if called.is_none() {
                return Err("iOS host unavailable (GX-MOB-003)".into());
            }
            Ok(rx.recv_async().await.ok().flatten().map(PathBuf::from))
        })
    }

    fn pick_folders(
        &self,
        _prompt: Option<String>,
        _multiple: bool,
    ) -> glyph_app::host::BoxFuture<'static, Result<Option<Vec<PathBuf>>, String>> {
        let (tx, rx) = flume::bounded(1);
        *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let called = callbacks().pick.map(|f| with_c("*/*", |m| f(true, m)));
        Box::pin(async move {
            if called.is_none() {
                return Err("iOS host unavailable (GX-MOB-003)".into());
            }
            match rx.recv_async().await.ok().flatten() {
                None => Ok(None),
                Some(p) if p.is_empty() => Err(NO_FOLDER_ACCESS.into()),
                Some(p) => Ok(Some(vec![PathBuf::from(p)])),
            }
        })
    }

    fn share_text(&self, text: &str, title: Option<&str>) -> Result<(), String> {
        match callbacks().share_text {
            Some(f) => {
                with_c(text, |t| with_c(title.unwrap_or(""), |n| f(t, n)));
                Ok(())
            }
            None => Err("iOS host unavailable (GX-MOB-003)".into()),
        }
    }

    fn share_image(&self, png: &[u8], name: &str, save: bool) -> Result<(), String> {
        match callbacks().share_image {
            Some(f) => {
                with_c(name, |n| f(png.as_ptr(), png.len(), n, save));
                Ok(())
            }
            None => Err("iOS host unavailable (GX-MOB-003)".into()),
        }
    }
}

fn configure_dirs(data_dir: &str, cache_dir: &str) {
    let set = |key: &str, dir: PathBuf| {
        let _ = std::fs::create_dir_all(&dir);
        std::env::set_var(key, dir);
    };
    set("GLYPH_DATA_DIR", PathBuf::from(data_dir));
    set("GLYPH_CACHE_DIR", PathBuf::from(cache_dir));
    let config = PathBuf::from(data_dir).join("config.toml");
    std::env::set_var("GLYPH_CONFIG", config);
}

fn install_platform_hooks() {
    glyph_audio::media_keys::set_before_output(|| {
        if let Some(f) = callbacks().activate_audio {
            f();
        }
    });
    glyph_audio::media_keys::set_now_playing_sink(Box::new(|now: &glyph_audio::media_keys::NowPlaying<'_>| {
        let Some(f) = callbacks().now_playing else { return };
        let (title, artist, dur) = match now.track {
            Some(t) => (t.title.clone(), t.artist.clone(), t.duration_ms.unwrap_or(0) as i64),
            None => (String::new(), String::new(), 0),
        };
        let cover = now
            .cover
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        with_c(&title, |t| {
            with_c(&artist, |a| {
                with_c(&cover, |c| {
                    f(
                        t,
                        a,
                        now.playing,
                        now.buffering,
                        now.position.as_millis() as i64,
                        dur,
                        c,
                        now.liked,
                    )
                })
            })
        });
    }));
}

fn rodio_default_output() -> Result<String, String> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    let host = rodio::cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default output device".to_string())?;
    device
        .description()
        .map(|d| d.name().to_string())
        .map_err(|e| e.to_string())
}

fn apply_pending_url(core: &Arc<Core>) {
    if let Some(raw) = PENDING_URL.lock().unwrap_or_else(|e| e.into_inner()).take() {
        glyph_app::links::apply(core, &raw);
    }
}

#[no_mangle]
pub extern "C" fn glyph_ios_set_callbacks(
    emit: Option<EmitFn>,
    complete: Option<CompleteFn>,
    open_url: Option<OpenUrlFn>,
    clipboard: Option<ClipboardFn>,
    share_text: Option<ShareTextFn>,
    share_image: Option<ShareImageFn>,
    pick: Option<PickFn>,
    notify: Option<NotifyFn>,
    now_playing: Option<NowPlayingFn>,
    reset: Option<ResetFn>,
    activate_audio: Option<ActivateAudioFn>,
) {
    *CALLBACKS.lock().unwrap_or_else(|e| e.into_inner()) = Callbacks {
        emit,
        complete,
        open_url,
        clipboard,
        share_text,
        share_image,
        pick,
        notify,
        now_playing,
        reset,
        activate_audio,
    };
}

#[no_mangle]
pub extern "C" fn glyph_ios_init(
    data_dir: *const c_char,
    cache_dir: *const c_char,
    device_id: *const c_char,
) {
    let data_dir = cstr(data_dir);
    let cache_dir = cstr(cache_dir);
    let device_id = cstr(device_id);
    STATE.get_or_init(|| {
        std::panic::set_hook(Box::new(|info| tracing::error!("panic: {info}")));
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_writer(std::io::stderr)
            .try_init();
        configure_dirs(&data_dir, &cache_dir);
        tracing::info!(outputs = ?glyph_audio::PlayerController::output_devices(), "iOS audio outputs");
        match rodio_default_output() {
            Ok(name) => tracing::info!(device = %name, "iOS default audio output"),
            Err(e) => tracing::warn!("iOS default audio output unavailable: {e}"),
        }
        if !device_id.is_empty() {
            glyph_core::hardware::set_platform_id(&device_id);
        }
        install_platform_hooks();

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        glyph_app::rt::set_handle(rt.handle().clone());

        let host = Arc::new(IosHost::new());
        let core = Core::new(host);
        glyph_app::setup(&core);
        apply_pending_url(&core);
        Arc::new(IosAppState { rt, core })
    });
}

#[no_mangle]
pub extern "C" fn glyph_ios_invoke(id: i64, cmd: *const c_char, args_json: *const c_char) {
    let cmd = cstr(cmd);
    let args_json = cstr(args_json);
    if cmd.is_empty() {
        return;
    }
    let Some(state) = STATE.get().cloned() else {
        if let Some(f) = callbacks().complete {
            with_c("\"app not initialized (GX-MOB-001)\"", |p| f(id, false, p));
        }
        return;
    };
    let args: Value = if args_json.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(&args_json).unwrap_or_else(|_| Value::Object(Default::default()))
    };
    let core = Arc::clone(&state.core);
    state.rt.spawn(async move {
        use futures::FutureExt;
        let panic_res = std::panic::AssertUnwindSafe(async {
            glyph_app::dispatch::dispatch(&core, &cmd, args).await
        })
        .catch_unwind()
        .await;
        let (ok, json) = match panic_res {
            Ok(Ok(v)) => (true, serde_json::to_string(&v).unwrap_or_else(|_| "null".into())),
            Ok(Err(e)) => (false, serde_json::to_string(&e).unwrap_or_else(|_| "\"error\"".into())),
            Err(panic_err) => {
                let msg = if let Some(s) = panic_err.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_err.downcast_ref::<String>() {
                    s.clone()
                } else {
                    format!("panic in command `{cmd}`")
                };
                tracing::error!("command `{cmd}` panicked: {msg}");
                let tagged = glyph_errors::append_code(&msg, glyph_errors::codes::GX_MOB_002);
                (
                    false,
                    serde_json::to_string(&tagged).unwrap_or_else(|_| "\"panic (GX-MOB-002)\"".into()),
                )
            }
        };
        if let Some(f) = callbacks().complete {
            with_c(&json, |p| f(id, ok, p));
        }
    });
}

#[no_mangle]
pub extern "C" fn glyph_ios_media_event(kind: i32, value: i64) {
    let ev = match kind {
        1 => MediaKeyEvent::Play,
        2 => MediaKeyEvent::Pause,
        3 => MediaKeyEvent::Toggle,
        4 => MediaKeyEvent::Next,
        5 => MediaKeyEvent::Previous,
        6 => MediaKeyEvent::Stop,
        7 => MediaKeyEvent::SeekTo(value.max(0) as u64),
        8 => MediaKeyEvent::Like,
        _ => return,
    };
    glyph_audio::media_keys::push_event(ev);
}

/// The audio session changed: 0 = interrupted (a call, another app), 1 = over
/// and Glyph may play on, 2 = over, 3 = the output is gone (headphones pulled).
#[no_mangle]
pub extern "C" fn glyph_ios_audio_event(kind: i32) {
    let Some(st) = STATE.get() else { return };
    let core = st.core.clone();
    st.rt.spawn_blocking(move || {
        // Music on another device goes on.
        if glyph_app::account::controlling(&core) || glyph_app::jam::remote_on() {
            return;
        }
        match kind {
            0 => {
                // The embedded player has its own audio session: its start
                // interrupts ours, and the web view handles calls for it.
                let embed = core.player_state().is_some_and(|s| s.backend == Some(BackendKind::Embed));
                if !embed && matches!(core.playback_status_str(), "playing" | "loading") {
                    INTERRUPTED.store(true, Ordering::SeqCst);
                    core.media_pause();
                }
            }
            1 => {
                if INTERRUPTED.swap(false, Ordering::SeqCst) {
                    core.media_play();
                }
            }
            2 => INTERRUPTED.store(false, Ordering::SeqCst),
            3 => core.media_pause(),
            _ => {}
        }
    });
}

#[no_mangle]
pub extern "C" fn glyph_ios_set_online(online: bool) {
    glyph_core::connectivity::set_platform_online(online);
    let core = STATE.get().map(|st| &st.core);
    glyph_app::storage::set_offline_now(core, online);
    if online {
        glyph_core::outage::clear();
        if let Some(c) = core {
            if let Some(b) = c.backend() {
                b.clear_cooldowns();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn glyph_ios_set_hidden(hidden: bool) {
    if let Some(st) = STATE.get() {
        st.core.set_ui_hidden(hidden);
        if hidden {
            let core = st.core.clone();
            st.rt.spawn_blocking(move || core.save_all_now());
        } else {
            let core = st.core.clone();
            st.rt.spawn_blocking(move || {
                core.emit_player();
                core.emit_queue();
                core.emit("devices", glyph_app::jam::devices_json(&core));
            });
        }
    }
}

#[no_mangle]
pub extern "C" fn glyph_ios_handle_url(url: *const c_char) {
    let raw = cstr(url);
    if raw.is_empty() {
        return;
    }
    if let Some(st) = STATE.get() {
        glyph_app::links::apply(&st.core, &raw);
    } else {
        *PENDING_URL.lock().unwrap_or_else(|e| e.into_inner()) = Some(raw);
    }
}

#[no_mangle]
pub extern "C" fn glyph_ios_file_picked(path: *const c_char) {
    let value = if path.is_null() {
        None
    } else {
        let s = cstr(path);
        Some(s)
    };
    if let Some(tx) = PICK.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = tx.send(value);
    }
}

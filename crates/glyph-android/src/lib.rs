//! Android WebView shell entry point (`app.glyph.MainActivity` + `PlaybackService`).
//! Runs the shared `glyph-app` controller, Tokio async runtime, `glyph-core`,
//! and `glyph-audio` while delegating UI rendering to Svelte inside WebView.
#![cfg(target_os = "android")]

use glyph_app::controller::Core;
use glyph_app::host::Host;
use glyph_audio::{MediaKeyEvent, MediaKeys, Status};
use glyph_core::dedupe::track_key;
use glyph_protocol::Track;
use jni::errors::LogErrorAndDefault;
use jni::objects::{Global, JClass, JObject, JString};
use jni::sys::{jboolean, jint, jlong};
use jni::{jni_sig, jni_str, Env, EnvUnowned, JValue, JavaVM};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

struct AndroidAppState {
    rt: tokio::runtime::Runtime,
    core: Arc<Core>,
}

static JVM: OnceLock<JavaVM> = OnceLock::new();
static ACTIVITY: Mutex<Option<Global<JObject<'static>>>> = Mutex::new(None);
/// Share sheets (`ShareActivity`) open over other apps: each runs the UI in
/// a page of its own. They get every event; the main activity, when there
/// is one, does everything else.
static SHEETS: Mutex<Vec<Global<JObject<'static>>>> = Mutex::new(Vec::new());
static STATE: OnceLock<Arc<AndroidAppState>> = OnceLock::new();
static INIT_NDK: std::sync::Once = std::sync::Once::new();
static URL_WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAST_JAM_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A page got its start data while the app was in the background (its renderer
/// had died): Java hands it over on return, when that queue can be old.
static QUEUE_LOADED_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// "Pause when other apps play" as last handed to the playback service (0 unknown, 1 off, 2 on).
static LAST_PAUSE_FOR_OTHERS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Last media player buttons sent to Java (choice, shuffle, repeat, speed), 0 = none yet.
static LAST_MEDIA_BUTTONS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Waits for the file picker's answer (`nativeFilePicked`).
static PICK: Mutex<Option<flume::Sender<Option<String>>>> = Mutex::new(None);
/// Error of `pick_folders` the page turns into its own message.
const NO_FOLDER_ACCESS: &str = "no_folder_access";

fn with_activity<R>(
    label: &str,
    f: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<R>,
) -> Option<R> {
    let vm = JVM.get()?;
    let act_ref = {
        let guard = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
        let sheets = SHEETS.lock().unwrap_or_else(|e| e.into_inner());
        // Without the main activity (the app was started by a share sheet)
        // the sheet does its work.
        let g = guard.as_ref().or(sheets.first())?;
        vm.attach_current_thread(|env| env.new_global_ref(g.as_ref()))
            .ok()?
    };

    match vm.attach_current_thread(|env| f(env, act_ref.as_ref())) {
        Ok(val) => Some(val),
        Err(e) => {
            log::warn!("jni `{label}` failed: {e}");
            None
        }
    }
}

/// `Notifications` (found while a page starts: other threads can't look up
/// app classes) and the app context, for notices when no page is open.
static NOTIFY_WITHOUT_PAGE: OnceLock<(Global<JClass<'static>>, Global<JObject<'static>>)> = OnceLock::new();

/// `PlaybackService` and the app context: the media controls get the
/// playback state straight from here, also after Android closed the
/// activity while another app is in front (through the activity the
/// notification stopped following what played).
static PLAYBACK: OnceLock<(Global<JClass<'static>>, Global<JObject<'static>>)> = OnceLock::new();

/// Calls a static `PlaybackService.core*` method; it hands the call to the
/// main thread itself.
fn with_playback(label: &str, f: impl FnOnce(&mut Env<'_>, &JClass<'_>, &JObject<'_>) -> jni::errors::Result<()>) {
    let (Some(vm), Some((class, ctx))) = (JVM.get(), PLAYBACK.get()) else { return };
    if let Err(e) = vm.attach_current_thread(|env| f(env, class.as_ref(), ctx.as_ref())) {
        log::warn!("jni `{label}` failed: {e}");
    }
}

fn discord_clear_presence() {
    let called = with_activity("discord clear presence", |env, activity| {
        env.call_method(activity, jni_str!("gpuiDiscordClearPresence"), jni_sig!("()V"), &[])?;
        Ok(())
    });
    if called.is_none() && PLAYBACK.get().is_some() {
        with_playback("discord clear presence", |env, class, _| {
            env.call_static_method(class, jni_str!("gpuiDiscordClearPresence"), jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
}

fn discord_run_callbacks() {
    let called = with_activity("discord callbacks", |env, activity| {
        env.call_method(activity, jni_str!("gpuiDiscordRunCallbacks"), jni_sig!("()V"), &[])?;
        Ok(())
    });
    if called.is_none() && PLAYBACK.get().is_some() {
        with_playback("discord callbacks", |env, class, _| {
            env.call_static_method(class, jni_str!("gpuiDiscordRunCallbacks"), jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
}

fn discord_set_presence(
    client_id: &str,
    track: &Track,
    playing: bool,
    position: Duration,
    party: Option<&glyph_core::discord::Party>,
) {
    let position_ms = position.as_millis().min(i64::MAX as u128) as i64;
    let duration_ms = track.duration_ms.unwrap_or_default().min(i64::MAX as u64) as i64;
    let members = party.map_or(0, |p| p.members) as i32;
    let max = party.map_or(0, |p| p.max) as i32;
    macro_rules! invoke_presence {
        ($env:expr, $method:ident, $target:expr) => {{
            let app_id = $env.new_string(client_id)?;
            let title = $env.new_string(&track.title)?;
            let artist = $env.new_string(&track.artist)?;
            let album = $env.new_string(track.album.as_deref().unwrap_or_default())?;
            let cover = $env.new_string(
                track
                    .cover_url
                    .as_deref()
                    .filter(|u| u.starts_with("https://"))
                    .unwrap_or_default(),
            )?;
            let party_id = $env.new_string(party.map(|p| p.id.as_str()).unwrap_or_default())?;
            let join_url = $env.new_string(party.and_then(|p| p.join_url.as_deref()).unwrap_or_default())?;
            let args = [
                JValue::Object(&app_id), JValue::Object(&title), JValue::Object(&artist),
                JValue::Object(&album), JValue::Object(&cover), JValue::Bool(playing.into()),
                JValue::Long(position_ms), JValue::Long(duration_ms), JValue::Object(&party_id),
                JValue::Int(members), JValue::Int(max), JValue::Object(&join_url),
            ];
            $env.$method(
                $target,
                jni_str!("gpuiDiscordSetPresence"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZJJLjava/lang/String;IILjava/lang/String;)V"),
                &args,
            )?;
            Ok(())
        }};
    }
    let called = with_activity("discord presence", |env, activity| {
        invoke_presence!(env, call_method, activity)
    });
    if called.is_none() && PLAYBACK.get().is_some() {
        with_playback("discord presence", |env, class, _| {
            invoke_presence!(env, call_static_method, class)
        });
    }
}

fn notify_without_page(json: &str) {
    let (Some(vm), Some((class, ctx))) = (JVM.get(), NOTIFY_WITHOUT_PAGE.get()) else { return };
    let res = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let s = env.new_string(json)?;
        env.call_static_method(
            class,
            jni_str!("post"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(ctx.as_ref()), JValue::Object(&s)],
        )?;
        Ok(())
    });
    if let Err(e) = res {
        log::warn!("jni `Notifications.post` failed: {e}");
    }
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

#[derive(Default)]
struct DiscordState {
    sent: Option<(Option<String>, bool, u64, Option<glyph_core::discord::Party>)>,
}

struct AndroidHost {
    media: Mutex<MediaState>,
    discord: Mutex<DiscordState>,
}

impl AndroidHost {
    fn new() -> Self {
        // Remove tokens left by older Android WebView builds. The official
        // Social SDK RPC never uses a Discord user token on Android.
        let _ = glyph_core::discord::clear_token();
        let (keys, rx) = match glyph_app::guard::guard_res(|| MediaKeys::new(None)) {
            Ok(mk) => {
                let rx = mk.events();
                (Some(mk), Some(rx))
            }
            Err(e) => {
                log::warn!("media keys init failed: {e}");
                (None, None)
            }
        };
        Self {
            media: Mutex::new(MediaState {
                keys,
                rx,
                cover_cache: Arc::new(Mutex::new((None, None, false))),
            }),
            discord: Mutex::new(DiscordState::default()),
        }
    }
}

fn initialize_runtime(
    vm: JavaVM,
    app: Global<JObject<'static>>,
    files_dir: String,
    package_name: String,
    has_hyperos_rear: bool,
    has_originos: bool,
) {
    configure_android_variant(&package_name);
    configure_suggested_variant(&package_name, has_hyperos_rear, has_originos);
    let _ = JVM.set(vm.clone());

    INIT_NDK.call_once(|| unsafe {
        ndk_context::initialize_android_context(vm.get_raw().cast(), app.as_raw().cast());
        std::mem::forget(app);
    });

    STATE.get_or_init(|| {
        std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
        configure_dirs(&files_dir);
        install_platform_hooks();

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        glyph_app::rt::set_handle(rt.handle().clone());

        let host = Arc::new(AndroidHost::new());
        let core = Core::new(host);
        glyph_app::setup(&core);
        while let Some(raw) = take_open_url() {
            glyph_app::links::apply(&core, &raw);
        }
        Arc::new(AndroidAppState { rt, core })
    });
}

fn toggle_like_current(core: &Arc<Core>) {
    let cur = core.st().current.clone();
    if let Some(t) = cur {
        core.st().library.toggle_like(&t);
        core.library_changed();
    }
}

/// Answers a command in the page that sent it (the main activity or a share sheet).
fn call_complete_invoke(page: &Global<JObject<'static>>, id: i64, ok: bool, payload_json: &str) {
    let Some(vm) = JVM.get() else { return };
    let res = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let json = env.new_string(payload_json)?;
        env.call_method(
            page.as_ref(),
            jni_str!("gpuiCompleteInvoke"),
            jni_sig!("(JZLjava/lang/String;)V"),
            &[
                JValue::Long(id),
                JValue::Bool(ok.into()),
                JValue::Object(&json),
            ],
        )?;
        Ok(())
    });
    if let Err(e) = res {
        log::warn!("jni `gpuiCompleteInvoke` failed: {e}");
    }
}

/// Every page showing the UI: the main activity and open share sheets.
fn pages() -> Vec<Global<JObject<'static>>> {
    let Some(vm) = JVM.get() else { return Vec::new() };
    let main = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
    let sheets = SHEETS.lock().unwrap_or_else(|e| e.into_inner());
    main.iter()
        .chain(sheets.iter())
        .filter_map(|g| vm.attach_current_thread(|env| env.new_global_ref(g.as_ref())).ok())
        .collect()
}

fn call_emit_event(name: &str, payload_json: &str) {
    let Some(vm) = JVM.get() else { return };
    for page in pages() {
        let res = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
            let name = env.new_string(name)?;
            let json = env.new_string(payload_json)?;
            env.call_method(
                page.as_ref(),
                jni_str!("gpuiEmitEvent"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
                &[JValue::Object(&name), JValue::Object(&json)],
            )?;
            Ok(())
        });
        if let Err(e) = res {
            log::warn!("jni `gpuiEmitEvent` failed: {e}");
        }
    }
}

fn take_open_url() -> Option<String> {
    with_activity("gpuiTakeOpenUrl", |env, activity| {
        let value = env
            .call_method(activity, jni_str!("gpuiTakeOpenUrl"), jni_sig!("()Ljava/lang/String;"), &[])?
            .l()?;
        if value.is_null() {
            return Ok(None);
        }
        let s = env.cast_local::<JString>(value)?;
        Ok(Some(s.try_to_string(env)?))
    })
    .flatten()
}

fn fetch_cover_if_needed(core: &Arc<Core>, track: &Track, cache: &Arc<Mutex<(Option<String>, Option<PathBuf>, bool)>>) -> Option<PathBuf> {
    let key = track_key(track);
    {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.0.as_deref() == Some(&key) {
            return c.1.clone();
        }
    }
    // Right after the start there is no backend yet: the next tick asks again.
    let b = core.backend()?;
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = (Some(key.clone()), None, true);
    let track = track.clone();
    let cache = cache.clone();
    glyph_app::rt::spawn(async move {
        // A dead spot must not leave the song without its cover.
        for wait in [0, 5, 20] {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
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

impl Host for AndroidHost {
    fn reset_local_data(&self) -> Result<(), String> {
        match with_activity("reset", |env, activity| {
            env.call_method(activity, jni_str!("gpuiClearAppData"), jni_sig!("()Z"), &[])?.z()
        }) {
            Some(true) => Ok(()),
            _ => Err("Android could not clear app data".into()),
        }
    }

    fn emit(&self, event: &str, payload: Value) {
        // While the UI is backgrounded (and no share sheet is visible), drop
        // transient UI-only events instead of crossing JNI into a paused
        // WebView; on return `nativeResumed` pushes fresh ones and the page
        // asks `resume_state`.
        if matches!(
            event,
            "glyph://player" | "glyph://spectrum" | "glyph://queue" | "glyph://devices"
        ) && STATE.get().is_some_and(|s| s.core.is_ui_hidden())
            && SHEETS.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
        {
            return;
        }
        let json = serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string());
        call_emit_event(event, &json);
    }

    fn asset_url(&self, path: &Path) -> String {
        let p = path.to_string_lossy();
        format!("https://glyph.localhost/__asset__?path={}", encode_uri_component(&p))
    }

    fn run_on_main_thread(&self, f: Box<dyn FnOnce() + Send>) {
        f();
    }

    fn on_tick(&self, core: &Arc<Core>) {
        if URL_WAITING.swap(false, std::sync::atomic::Ordering::AcqRel) {
            while let Some(raw) = take_open_url() {
                glyph_app::links::apply(core, &raw);
            }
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
                MediaKeyEvent::Repeat => core.set_repeat(glyph_app::dto::next_repeat(core.player_dto().repeat)),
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

        // Asked before `core.st()` is taken: the jam locks come first
        // (jam -> out -> st). Asking it with `st` held deadlocked against
        // the jam tick, and the whole core stood still (artist pages and
        // lists never loaded, the app froze).
        let remote_on = glyph_app::jam::remote_on();
        let ps = core.player_state();
        let (current, liked, playing, buffering, position, remote_volume, pause_for_others, media_buttons, shuffle, repeat_str, discord_direct_id, discord_jam_invite) = {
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
            let remote_vol = if remote_on {
                ps.as_ref().map(|s| (s.volume.clamp(0.0, 1.0) * 100.0).round() as u8)
            } else {
                None
            };
            let pause_for_others = st.config.playback.pause_for_others;
            let media_buttons = st.config.playback.media_buttons.iter().fold(0u32, |mask, button| {
                mask | match button {
                    glyph_core::config::MediaButton::Like => 1,
                    glyph_core::config::MediaButton::Download => 2,
                    glyph_core::config::MediaButton::Shuffle => 4,
                    glyph_core::config::MediaButton::Repeat => 8,
                    glyph_core::config::MediaButton::Speed => 16,
                }
            });
            let shuffle: i32 = if !st.queue.shuffle() {
                0
            } else {
                match st.queue.shuffle_mode() {
                    glyph_core::queue::ShuffleMode::Random => 1,
                    glyph_core::queue::ShuffleMode::Smart => 2,
                }
            };
            let repeat_str = glyph_app::dto::repeat_name(st.queue.repeat());
            let discord_direct_id = (st.config.integrations.discord_presence
                && st.config.integrations.discord_mobile_mode.trim() == "direct")
                .then(|| glyph_core::discord::client_id(&st.config))
                .flatten();
            let discord_jam_invite = st.config.integrations.discord_jam_invite;
            (current, liked, playing, buffering, pos, remote_vol, pause_for_others, media_buttons, shuffle, repeat_str, discord_direct_id, discord_jam_invite)
        };

        glyph_app::other_audio::tick(core);
        let code = if pause_for_others { 2 } else { 1 };
        if LAST_PAUSE_FOR_OTHERS.swap(code, std::sync::atomic::Ordering::AcqRel) != code {
            with_playback("pause for others", |env, class, _| {
                env.call_static_method(class, jni_str!("corePauseForOthers"), jni_sig!("(Z)V"), &[JValue::Bool(pause_for_others.into())])?;
                Ok(())
            });
        }

        // Which extra buttons the phone's media player shows (Settings >
        // Playback), with shuffle / repeat lit when on.
        let repeat: i32 = match repeat_str {
            "all" => 1,
            "one" => 2,
            _ => 0,
        };
        let speed = if media_buttons & 16 != 0 {
            glyph_app::system::MediaSpeed::from_fx(core.player_dto().audio_fx.unwrap_or_default()) as i32
        } else {
            0
        };
        let code = 1 + media_buttons + ((shuffle as u32) << 8) + ((repeat as u32) << 10) + ((speed as u32) << 12);
        if LAST_MEDIA_BUTTONS.swap(code, std::sync::atomic::Ordering::AcqRel) != code {
            with_playback("media buttons", |env, class, _| {
                env.call_static_method(
                    class,
                    jni_str!("coreMediaButtons"),
                    jni_sig!("(IIII)V"),
                    &[JValue::Int(media_buttons as i32), JValue::Int(shuffle), JValue::Int(repeat), JValue::Int(speed)],
                )?;
                Ok(())
            });
        }

        let jam_active = glyph_app::jam::jam_active();
        if LAST_JAM_ACTIVE.swap(jam_active, std::sync::atomic::Ordering::AcqRel) != jam_active {
            with_playback("jam active", |env, class, ctx| {
                env.call_static_method(
                    class,
                    jni_str!("coreJamActive"),
                    jni_sig!("(Landroid/content/Context;Z)V"),
                    &[JValue::Object(ctx), JValue::Bool(jam_active.into())],
                )?;
                Ok(())
            });
        }

        let m = self.media.lock().unwrap_or_else(|e| e.into_inner());
        let cover = current.as_ref().and_then(|t| fetch_cover_if_needed(core, t, &m.cover_cache));
        if let Some(mk) = &m.keys {
            mk.set_playback_state(current.as_ref(), playing, buffering, position);
            mk.set_artwork(cover.as_deref(), liked);
            mk.set_remote_volume(remote_volume);
        }
        drop(m);

        // Official Discord Social SDK RPC on Android. Discord's app must be
        // installed and signed in. No user token or WebView login is used.
        let mut ds = self.discord.lock().unwrap_or_else(|e| e.into_inner());
        if discord_direct_id.is_none() {
            if ds.sent.is_some() {
                discord_clear_presence();
            }
            ds.sent = None;
        } else {
            discord_run_callbacks();
            let party = glyph_app::jam::discord_party().map(|(id, members, max, link)| glyph_core::discord::Party {
                id,
                members,
                max,
                join_url: discord_jam_invite.then_some(link),
            });
            let k = (current.as_ref().map(track_key), playing, position.as_secs() / 15, party.clone());
            if ds.sent.as_ref() != Some(&k) {
                if let Some(client_id) = discord_direct_id {
                    if let Some(track) = current.as_ref().filter(|_| playing) {
                        discord_set_presence(&client_id, track, playing, position, party.as_ref());
                    } else {
                        discord_clear_presence();
                    }
                }
                ds.sent = Some(k);
            }
        }
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        let called = with_activity("gpuiOpenUrl", |env, activity| {
            let u = env.new_string(url)?;
            env.call_method(activity, jni_str!("gpuiOpenUrl"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&u)])?;
            Ok(())
        });
        if called.is_some() {
            Ok(())
        } else {
            Err("activity unavailable (GX-MOB-003)".into())
        }
    }

    fn can_notify(&self) -> bool {
        true
    }

    /// Glyph's own notifications (`notify.rs`) through `MainActivity.gpuiNotify`.
    fn notify(&self, notice: &glyph_app::notify::Notice) {
        let json = serde_json::to_string(notice).unwrap_or_default();
        let shown = with_activity("gpuiNotify", |env, activity| {
            let s = env.new_string(&json)?;
            env.call_method(activity, jni_str!("gpuiNotify"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&s)])?;
            Ok(())
        });
        if shown.is_none() {
            // No page left (a share sheet finished its work after closing).
            notify_without_page(&json);
        }
    }

    fn write_clipboard(&self, text: &str) -> Result<(), String> {
        let called = with_activity("gpuiSetClipboard", |env, activity| {
            let s = env.new_string(text)?;
            env.call_method(activity, jni_str!("gpuiSetClipboard"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&s)])?;
            Ok(())
        });
        if called.is_some() {
            Ok(())
        } else {
            Err("activity unavailable (GX-MOB-003)".into())
        }
    }

    /// The system picker (`gpuiPickFile`); the answer comes back through
    /// `nativeFilePicked` as a copy of the file in the cache.
    fn pick_file(
        &self,
        _title: Option<&str>,
        _filter_name: &str,
        extensions: &'static [&'static str],
    ) -> glyph_app::host::BoxFuture<'static, Result<Option<PathBuf>, String>> {
        let (tx, rx) = flume::bounded(1);
        // A picker still waiting is answered with "nothing" (its sender drops).
        *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let images = !extensions.is_empty()
            && extensions.iter().all(|e| matches!(*e, "png" | "jpg" | "jpeg" | "webp" | "gif"));
        // Other files (playlists) carry odd types on phones: show everything.
        let mimes = if images { "image/*" } else { "*/*" };
        let called = with_activity("gpuiPickFile", |env, activity| {
            let m = env.new_string(mimes)?;
            env.call_method(activity, jni_str!("gpuiPickFile"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&m)])?;
            Ok(())
        });
        Box::pin(async move {
            if called.is_none() {
                return Err("activity unavailable (GX-MOB-003)".into());
            }
            Ok(rx.recv_async().await.ok().flatten().map(PathBuf::from))
        })
    }

    /// The system folder picker (`gpuiPickFolder`), one folder at a time.
    /// The answer comes back through `nativeFilePicked`: "" means reading
    /// music was not allowed or the folder has no path.
    fn pick_folders(
        &self,
        _prompt: Option<String>,
        _multiple: bool,
    ) -> glyph_app::host::BoxFuture<'static, Result<Option<Vec<PathBuf>>, String>> {
        let (tx, rx) = flume::bounded(1);
        *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let called = with_activity("gpuiPickFolder", |env, activity| {
            env.call_method(activity, jni_str!("gpuiPickFolder"), jni_sig!("()V"), &[])?;
            Ok(())
        });
        Box::pin(async move {
            if called.is_none() {
                return Err("activity unavailable (GX-MOB-003)".into());
            }
            match rx.recv_async().await.ok().flatten() {
                None => Ok(None),
                Some(p) if p.is_empty() => Err(NO_FOLDER_ACCESS.into()),
                Some(p) => Ok(Some(vec![PathBuf::from(p)])),
            }
        })
    }

    fn share_text(&self, text: &str, title: Option<&str>) -> Result<(), String> {
        let called = with_activity("gpuiShareText", |env, activity| {
            let s = env.new_string(text)?;
            let t = env.new_string(title.unwrap_or(""))?;
            env.call_method(activity, jni_str!("gpuiShareText"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &[JValue::Object(&s), JValue::Object(&t)])?;
            Ok(())
        });
        if called.is_some() {
            Ok(())
        } else {
            Err("activity unavailable (GX-MOB-003)".into())
        }
    }

    fn share_image(&self, png: &[u8], name: &str, save: bool) -> Result<(), String> {
        let done = with_activity("gpuiShareImage", |env, activity| {
            let b = JObject::from(env.byte_array_from_slice(png)?);
            let n = env.new_string(name)?;
            env.call_method(activity, jni_str!("gpuiShareImage"), jni_sig!("([BLjava/lang/String;Z)Z"), &[JValue::Object(&b), JValue::Object(&n), JValue::Bool(save)])?.z()
        });
        match done {
            Some(true) => Ok(()),
            Some(false) => Err("could not hand over the picture".into()),
            None => Err("activity unavailable (GX-MOB-003)".into()),
        }
    }

    fn can_pin_app_icon(&self) -> bool {
        true
    }

    fn pin_app_icon(&self, key: &str, png: &[u8]) -> Result<(), String> {
        let asked = with_activity("gpuiPinIcon", |env, activity| {
            let k = env.new_string(key)?;
            let b = JObject::from(env.byte_array_from_slice(png)?);
            env.call_method(activity, jni_str!("gpuiPinIcon"), jni_sig!("(Ljava/lang/String;[B)Z"), &[JValue::Object(&k), JValue::Object(&b)])?.z()
        });
        match asked {
            Some(true) => Ok(()),
            _ => Err("the home screen does not take shortcuts".into()),
        }
    }

    fn discord_builtin(&self) -> bool {
        !glyph_core::discord::APP_ID.is_empty()
    }

    fn discord_gateway_status(&self) -> glyph_core::discord::GatewayStatus {
        // Android direct mode uses unauthenticated Social SDK RPC, so there is
        // no Discord Gateway connection or user status to report here.
        glyph_core::discord::GatewayStatus::default()
    }

    fn discord_can_login(&self) -> bool {
        false
    }

    fn discord_login(&self) -> Result<(), String> {
        Err("Android Rich Presence uses the installed Discord app (GX-DIS-002)".into())
    }

    fn discord_token_changed(&self) {
        // Android no longer stores or uses Discord user tokens.
    }

    fn set_theme_icon(&self, theme_id: &str, accent: u32, icon: Option<&[u8]>) {
        with_activity("gpuiSetThemeIcon", |env, activity| {
            let t = env.new_string(theme_id)?;
            // A plugin look's app icon (.png) for Recents, or null.
            let png = match icon {
                Some(b) => JObject::from(env.byte_array_from_slice(b)?),
                None => JObject::null(),
            };
            env.call_method(
                activity,
                jni_str!("gpuiSetThemeIcon"),
                jni_sig!("(Ljava/lang/String;I[B)V"),
                &[JValue::Object(&t), JValue::Int(accent as i32), JValue::Object(&png)],
            )?;
            Ok(())
        });
    }
}

fn install_platform_hooks() {
    glyph_audio::media_keys::set_now_playing_sink(Box::new(|now: &glyph_audio::media_keys::NowPlaying<'_>| {
        let (title, artist, dur) = match now.track {
            Some(t) => (t.title.clone(), t.artist.clone(), t.duration_ms.unwrap_or(0)),
            None => (String::new(), String::new(), 0),
        };
        let cover = now.cover.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let remote_volume = now.remote_volume.map_or(-1, i32::from);
        with_playback("now playing", |env, class, ctx| {
            let title = env.new_string(&title)?;
            let artist = env.new_string(&artist)?;
            let cover = env.new_string(&cover)?;
            env.call_static_method(
                class,
                jni_str!("coreNowPlaying"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;ZZJJLjava/lang/String;ZI)V"),
                &[
                    JValue::Object(ctx),
                    JValue::Object(&title),
                    JValue::Object(&artist),
                    JValue::Bool(now.playing.into()),
                    JValue::Bool(now.buffering.into()),
                    JValue::Long(now.position.as_millis() as i64),
                    JValue::Long(dur as i64),
                    JValue::Object(&cover),
                    JValue::Bool(now.liked.into()),
                    JValue::Int(remote_volume),
                ],
            )?;
            Ok(())
        });
    }));

    glyph_core::updater::set_apk_installer(Box::new(|path| {
        let path = path.to_string_lossy().into_owned();
        with_activity("install update", |env, activity| {
            let path = env.new_string(&path)?;
            env.call_method(
                activity,
                jni_str!("gpuiInstallApk"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&path)],
            )?;
            Ok(())
        })
        .is_some()
    }));

    std::thread::spawn(|| {
        for _ in 0..100 {
            let id = with_activity("android id", |env, activity| {
                let value = env
                    .call_method(activity, jni_str!("gpuiAndroidId"), jni_sig!("()Ljava/lang/String;"), &[])?
                    .l()?;
                if value.is_null() {
                    return Ok(None);
                }
                let value = env.cast_local::<JString>(value)?;
                Ok(Some(value.try_to_string(env)?))
            });
            match id {
                Some(Some(id)) => {
                    glyph_core::hardware::set_platform_id(&id);
                    return;
                }
                Some(None) => return,
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    });
}

fn configure_dirs(files_dir: &str) {
    let base = PathBuf::from(files_dir);
    let set = |key: &str, dir: PathBuf| {
        let _ = std::fs::create_dir_all(&dir);
        std::env::set_var(key, dir);
    };
    set("GLYPH_DATA_DIR", base.join("data"));
    set("GLYPH_CACHE_DIR", base.join("cache"));
    let config = base.join("config");
    let _ = std::fs::create_dir_all(&config);
    std::env::set_var("GLYPH_CONFIG", config.join("config.toml"));
}

/// Called from `MainActivity.onCreate` once WebView is initialized; `sheet`
/// for a share sheet (`ShareActivity`) over another app.
fn configure_android_variant(package_name: &str) {
    if package_name == "com.luna.music" {
        glyph_core::updater::set_android_apk_variant("hyperos");
    } else if package_name == "com.apple.android.music" {
        glyph_core::updater::set_android_apk_variant("originos");
    }
}

fn configure_suggested_variant(package_name: &str, has_hyperos_rear: bool, has_originos: bool) {
    if package_name == "app.glyph" && has_hyperos_rear {
        glyph_core::updater::set_suggested_android_variant("hyperos");
    } else if package_name == "app.glyph" && has_originos {
        glyph_core::updater::set_suggested_android_variant("originos");
    } else if package_name == "com.luna.music" && !has_hyperos_rear {
        glyph_core::updater::set_suggested_android_variant("standard");
    } else if package_name == "com.apple.android.music" && !has_originos {
        glyph_core::updater::set_suggested_android_variant("standard");
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeInit<'local>(
    mut env: EnvUnowned<'local>,
    _this: JObject<'local>,
    activity: JObject<'local>,
    files_dir: JString<'local>,
    sheet: jboolean,
) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glyph"),
    );

    let init_info = env
        .with_env(|env| -> jni::errors::Result<Option<(JavaVM, Global<JObject<'static>>, Global<JObject<'static>>, String, String, bool, bool)>> {
            let vm = env.get_java_vm()?;
            let global = env.new_global_ref(&activity)?;
            let app_ctx = env
                .call_method(&activity, jni_str!("getApplicationContext"), jni_sig!("()Landroid/content/Context;"), &[])?
                .l()?;
            let pkg_obj = env
                .call_method(&activity, jni_str!("getPackageName"), jni_sig!("()Ljava/lang/String;"), &[])?
                .l()?;
            let pkg = if pkg_obj.is_null() {
                String::new()
            } else {
                env.cast_local::<JString>(pkg_obj)?.try_to_string(env)?
            };
            let has_hyperos_rear = env
                .call_method(&activity, jni_str!("gpuiHasHyperosRearScreen"), jni_sig!("()Z"), &[])
                .and_then(|v| v.z())
                .unwrap_or(false);
            let has_originos = env
                .call_method(&activity, jni_str!("gpuiHasOriginOs"), jni_sig!("()Z"), &[])
                .and_then(|v| v.z())
                .unwrap_or(false);
            let global_app = env.new_global_ref(&app_ctx)?;
            if NOTIFY_WITHOUT_PAGE.get().is_none() {
                let class = env.find_class(jni_str!("app/glyph/Notifications"))?;
                let _ = NOTIFY_WITHOUT_PAGE.set((env.new_global_ref(&class)?, env.new_global_ref(&app_ctx)?));
            }
            if PLAYBACK.get().is_none() {
                let class = env.find_class(jni_str!("app/glyph/PlaybackService"))?;
                let _ = PLAYBACK.set((env.new_global_ref(&class)?, env.new_global_ref(&app_ctx)?));
            }
            let dir = files_dir.try_to_string(env)?;
            Ok(Some((vm, global, global_app, dir, pkg, has_hyperos_rear, has_originos)))
        })
        .resolve::<LogErrorAndDefault>();

    let Some((vm, global_act, global_app, files_dir, package_name, has_hyperos_rear, has_originos)) = init_info else {
        return;
    };
    if sheet {
        SHEETS.lock().unwrap_or_else(|e| e.into_inner()).push(global_act);
    } else {
        *ACTIVITY.lock().unwrap_or_else(|e| e.into_inner()) = Some(global_act);
    }
    initialize_runtime(vm, global_app, files_dir, package_name, has_hyperos_rear, has_originos);
}

/// Initializes the shared core from the media service without creating an
/// Activity. Voice assistants can then start playback in the background.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_PlaybackService_nativeInitService<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    context: JObject<'local>,
    files_dir: JString<'local>,
) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glyph"),
    );
    let init = env
        .with_env(|env| -> jni::errors::Result<Option<(JavaVM, Global<JObject<'static>>, String, String)>> {
            let vm = env.get_java_vm()?;
            let app = env
                .call_method(&context, jni_str!("getApplicationContext"), jni_sig!("()Landroid/content/Context;"), &[])?
                .l()?;
            let package = env
                .call_method(&context, jni_str!("getPackageName"), jni_sig!("()Ljava/lang/String;"), &[])?
                .l()?;
            let package = env.cast_local::<JString>(package)?.try_to_string(env)?;
            if NOTIFY_WITHOUT_PAGE.get().is_none() {
                let class = env.find_class(jni_str!("app/glyph/Notifications"))?;
                let _ = NOTIFY_WITHOUT_PAGE.set((env.new_global_ref(&class)?, env.new_global_ref(&app)?));
            }
            if PLAYBACK.get().is_none() {
                let class = env.find_class(jni_str!("app/glyph/PlaybackService"))?;
                let _ = PLAYBACK.set((env.new_global_ref(&class)?, env.new_global_ref(&app)?));
            }
            Ok(Some((vm, env.new_global_ref(&app)?, files_dir.try_to_string(env)?, package)))
        })
        .resolve::<LogErrorAndDefault>();
    if let Some((vm, app, files_dir, package)) = init {
        initialize_runtime(vm, app, files_dir, package, false, false);
    }
}

/// Android schedules follow activity separately from releases, invites and updates.
/// Both jobs reuse the running app when possible and return a JSON array of notices.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_CheckJob_nativeCheck<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    files_dir: JString<'local>,
    package_name: JString<'local>,
    activity_only: jboolean,
) -> jni::sys::jstring {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glyph"),
    );
    let (dir, pkg) = env
        .with_env(|env| -> jni::errors::Result<(String, String)> {
            Ok((files_dir.try_to_string(env)?, package_name.try_to_string(env)?))
        })
        .resolve::<LogErrorAndDefault>();
    configure_android_variant(&pkg);
    let notices = if let Some(state) = STATE.get().cloned() {
        let core = state.core.clone();
        if activity_only {
            state.rt.block_on(glyph_app::notify::check_activity(Some(&core)))
        } else {
            state.rt.block_on(glyph_app::notify::check_core(&core))
        }
    } else if dir.is_empty() {
        Vec::new()
    } else {
        configure_dirs(&dir);
        match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) if activity_only => rt.block_on(glyph_app::notify::check_activity(None)),
            Ok(rt) => rt.block_on(glyph_app::notify::check_headless()),
            Err(e) => {
                log::warn!("check job: {e}");
                Vec::new()
            }
        }
    };
    log::info!("check job: {} notice(s)", notices.len());
    let json = serde_json::to_string(&notices).unwrap_or_else(|_| "[]".into());
    let raw = env
        .with_env(|env| -> jni::errors::Result<usize> { Ok(env.new_string(&json)?.into_raw() as usize) })
        .resolve::<LogErrorAndDefault>();
    raw as jni::sys::jstring
}

/// Clears the cached Activity reference when `activity` is destroyed, without
/// disturbing a newer instance if one was already created.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeDetach<'local>(
    mut env: EnvUnowned<'local>,
    _this: JObject<'local>,
    activity: JObject<'local>,
) {
    let removed = env
        .with_env(|env| -> jni::errors::Result<Vec<Global<JObject<'static>>>> {
            let mut guard = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
            let same = match guard.as_ref() {
                Some(g) => env.is_same_object(g.as_ref(), &activity)?,
                None => false,
            };
            if same {
                return Ok(guard.take().into_iter().collect());
            }
            let mut sheets = SHEETS.lock().unwrap_or_else(|e| e.into_inner());
            let mut gone = Vec::new();
            let mut i = 0;
            while i < sheets.len() {
                if env.is_same_object(sheets[i].as_ref(), &activity)? {
                    gone.push(sheets.remove(i));
                } else {
                    i += 1;
                }
            }
            Ok(gone)
        })
        .resolve::<LogErrorAndDefault>();
    drop(removed);
}

/// Asynchronous command bridge called from WebView `window.__GLYPH_ANDROID__.invoke`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeInvoke<'local>(
    mut env: EnvUnowned<'local>,
    this: JObject<'local>,
    id: jlong,
    cmd: JString<'local>,
    args_json: JString<'local>,
) {
    let parsed = env
        .with_env(|env| -> jni::errors::Result<Option<(String, String, Global<JObject<'static>>)>> {
            let cmd = cmd.try_to_string(env)?;
            let args = args_json.try_to_string(env)?;
            let page = env.new_global_ref(&this)?;
            Ok(Some((cmd, args, page)))
        })
        .resolve::<LogErrorAndDefault>();
    let Some((cmd, args_json, page)) = parsed else {
        return;
    };
    if cmd.is_empty() {
        return;
    }

    let Some(state) = STATE.get().cloned() else {
        let err_json = serde_json::to_string("app not initialized (GX-MOB-001)").unwrap_or_else(|_| "\"init error (GX-MOB-001)\"".into());
        call_complete_invoke(&page, id as i64, false, &err_json);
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
        if cmd == "snapshot" && core.is_ui_hidden() {
            QUEUE_LOADED_HIDDEN.store(true, std::sync::atomic::Ordering::Release);
        }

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
                log::error!("command `{cmd}` panicked: {msg}");
                let tagged = glyph_errors::append_code(&msg, glyph_errors::codes::GX_MOB_002);
                (false, serde_json::to_string(&tagged).unwrap_or_else(|_| "\"panic (GX-MOB-002)\"".into()))
            }
        };
        call_complete_invoke(&page, id as i64, ok, &json);
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeConnectivity(
    _env: EnvUnowned,
    _this: JObject,
    online: jboolean,
) {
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

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeResumed(
    _env: EnvUnowned,
    _this: JObject,
) {
    if let Some(st) = STATE.get() {
        // Off the UI thread: the parts of the library that changed while
        // away are serialized here.
        let core = st.core.clone();
        st.rt.spawn_blocking(move || {
            core.set_ui_hidden(false);
            core.emit_player();
            // The app's own page asks for the queue itself when it is visible
            // again (`resume_state`); sending it here too made a long queue
            // cross twice. A share sheet does not ask, and neither does a
            // page that was still loading in the background.
            let old_queue = QUEUE_LOADED_HIDDEN.swap(false, std::sync::atomic::Ordering::AcqRel);
            let sheet_open = !SHEETS.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
            if old_queue || sheet_open {
                core.emit_queue();
            }
            core.emit("devices", glyph_app::jam::devices_json(&core));
        });
    }
}

/// The app went to the background: the page is frozen, so library events
/// wait in Rust (one event with the changed parts on return) instead of
/// piling up, and pending stats/position are flushed cleanly to disk.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativePaused(
    _env: EnvUnowned,
    _this: JObject,
) {
    if let Some(st) = STATE.get() {
        st.core.set_ui_hidden(true);
        let core = st.core.clone();
        st.rt.spawn_blocking(move || core.save_all_now());
    }
}

/// Library patches waiting in Java were dropped: send the whole library.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeLibraryResend(
    _env: EnvUnowned,
    _this: JObject,
) {
    if let Some(st) = STATE.get() {
        let core = st.core.clone();
        st.rt.spawn_blocking(move || core.resend_library());
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeInsets<'local>(
    _env: EnvUnowned<'local>,
    _this: JObject<'local>,
    _top: jint,
    _right: jint,
    _bottom: jint,
    _left: jint,
    _ime_top: jint,
    _ime_right: jint,
    _ime_bottom: jint,
    _ime_left: jint,
) {
    // WebView applies system-bar and IME CSS custom properties (--safe-* / --ime-bottom).
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeUrlWaiting<'local>(
    _env: EnvUnowned<'local>,
    _this: JObject<'local>,
) {
    if let Some(state) = STATE.get().cloned() {
        while let Some(raw) = take_open_url() {
            glyph_app::links::apply(&state.core, &raw);
        }
    } else {
        URL_WAITING.store(true, std::sync::atomic::Ordering::Release);
    }
}

/// The file chosen in the system picker (a copy in the cache), or null.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_MainActivity_nativeFilePicked<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    path: JString<'local>,
) {
    let path = env
        .with_env(|env| -> jni::errors::Result<Option<String>> {
            if path.is_null() {
                return Ok(None);
            }
            Ok(Some(path.try_to_string(env)?))
        })
        .resolve::<LogErrorAndDefault>();
    if let Some(tx) = PICK.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = tx.send(path);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_PlaybackService_nativeMediaKey<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    code: jint,
) {
    let ev = match code {
        0 => MediaKeyEvent::Play,
        1 => MediaKeyEvent::Pause,
        2 => MediaKeyEvent::Toggle,
        3 => MediaKeyEvent::Next,
        4 => MediaKeyEvent::Previous,
        5 => MediaKeyEvent::Stop,
        6 => MediaKeyEvent::Like,
        7 => MediaKeyEvent::Shuffle,
        8 => MediaKeyEvent::Repeat,
        9 => MediaKeyEvent::Download,
        10..=12 => MediaKeyEvent::CycleSpeed,
        _ => return,
    };
    glyph_audio::media_keys::push_event(ev);
    if let Some(st) = STATE.get() {
        st.core.wake_pump();
    }
}

/// The seek bar of the phone's media player (notification, lock screen) was
/// dragged to `ms`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_PlaybackService_nativeSeekTo<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    ms: jlong,
) {
    glyph_audio::media_keys::push_event(MediaKeyEvent::SeekTo(ms.max(0) as u64));
    if let Some(st) = STATE.get() {
        st.core.wake_pump();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_PlaybackService_nativeVolume<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    volume: jint,
) {
    glyph_audio::media_keys::push_event(MediaKeyEvent::Volume(volume.clamp(0, 100) as u8));
    if let Some(st) = STATE.get() {
        st.core.wake_pump();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_PlaybackService_nativeOtherAudio<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    active: jboolean,
    music: jboolean,
    sure: jboolean,
) {
    glyph_app::other_audio::report(active, music, sure);
    if let Some(st) = STATE.get() {
        st.core.wake_pump();
    }
}

/// Glyph gave up the audio focus itself: forget the interruption.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_PlaybackService_nativeOtherAudioForget<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
) {
    glyph_app::other_audio::forget();
}

/// One request of the car's screen (`glyph_app::car`), answered as JSON.
/// Blocks while songs or covers load, so Java calls it on worker threads.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_PlaybackService_nativeCar<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    cmd: JString<'local>,
    arg: JString<'local>,
) -> JString<'local> {
    env.with_env(|env| -> jni::errors::Result<JString<'local>> {
        let (cmd, arg) = (cmd.try_to_string(env)?, arg.try_to_string(env)?);
        let answer = STATE.get().cloned().and_then(|state| {
            state.rt.block_on(async {
                let asked = glyph_app::car::call(&state.core, &cmd, &arg);
                tokio::time::timeout(std::time::Duration::from_secs(25), asked).await.ok()
            })
        });
        env.new_string(answer.unwrap_or(Value::Null).to_string())
    })
    .resolve::<LogErrorAndDefault>()
}

/// A voice assistant asked the media session to play something
/// (`onPlayFromSearch`): a `glyph-voice:` payload. False while Glyph's core
/// is not running yet (the assistant woke the service alone); Java then
/// opens the app with it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_glyph_PlaybackService_nativeVoice<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    payload: JString<'local>,
) -> jboolean {
    let Some(state) = STATE.get().cloned() else {
        return false;
    };
    let raw = env
        .with_env(|env| -> jni::errors::Result<Option<String>> {
            if payload.is_null() {
                return Ok(None);
            }
            Ok(Some(payload.try_to_string(env)?))
        })
        .resolve::<LogErrorAndDefault>();
    let Some(ask) = raw.as_deref().and_then(glyph_app::voice::parse) else {
        return true;
    };
    glyph_app::voice::apply(&state.core, ask);
    true
}

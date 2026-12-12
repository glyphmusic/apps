//! Remote playback, network device discovery and the shared polling thread.

use super::guest::remote_state;
use super::{
    is_playing, jam_tick, load_saved_jam, local_state, lock, position, rt, toast, toast_info,
    C, Res,
};
use crate::controller::Core;
use crate::devices::{Device, Discovery, Kind};
use crate::mpd::Cmd;
use glyph_audio::{BackendKind, PlayerState, Status};
use glyph_core::dedupe::same_song;
use glyph_protocol::{PlaybackSource, Track};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

static UI_HIDDEN: AtomicBool = AtomicBool::new(false);
static NET_WAKE: OnceLock<flume::Sender<()>> = OnceLock::new();

pub(super) fn wake_net() {
    if let Some(tx) = NET_WAKE.get() {
        let _ = tx.try_send(());
    }
}

/// Pauses LAN device discovery and relaxes `glyph-net` polling while the UI is
/// hidden in the background (when no Jam or remote output is active).
pub fn set_ui_hidden(hidden: bool) {
    UI_HIDDEN.store(hidden, Ordering::Release);
    if let Some(d) = &lock(&rt().out).discovery {
        d.set_paused(hidden);
    }
    wake_net();
}

// remote outputs

/// Where songs play when it is not this computer.
#[derive(Default)]
pub(super) struct Out {
    mpd: Option<crate::mpd::Output>,
    device: Option<crate::devices::Output>,
    discovery: Option<Discovery>,
    disc_gen: u64,
    /// The song cannot play on the output: it plays here.
    local_fallback: bool,
    device_failed: bool,
    mpd_was_playing: bool,
    /// The song loaded last, to move it to another output.
    last_load: Option<(Track, PlaybackSource)>,
}

impl Out {
    /// Songs play somewhere else, not here.
    fn remote_on(&self) -> bool {
        (self.mpd.is_some() || self.device.is_some()) && !self.local_fallback
    }

    /// A remote output is chosen (even while this song plays here).
    fn chosen(&self) -> bool {
        self.mpd.is_some() || self.device.is_some()
    }

    /// Sends a command to the remote output; `false` when playing here.
    fn send(&self, c: Cmd) -> bool {
        if self.local_fallback {
            return false;
        }
        if let Some(m) = &self.mpd {
            m.send(c);
            return true;
        }
        if let Some(d) = &self.device {
            d.send(c);
            return true;
        }
        false
    }

    fn status(&self) -> Option<crate::mpd::Status> {
        if self.local_fallback {
            return None;
        }
        if let Some(m) = &self.mpd {
            return m.status();
        }
        self.device.as_ref().and_then(|d| d.status())
    }

    /// Hands a found song to where it plays, `at` seconds in. `false`: it
    /// plays here (nothing chosen, or the output cannot play it).
    pub(super) fn load_at(&mut self, core: &Core, tr: Track, src: PlaybackSource, start: bool, at: f64) -> bool {
        self.last_load = Some((tr.clone(), src.clone()));
        self.device_failed = false;
        self.local_fallback = false;
        let dev = self.device.as_ref().map(|d| (d.load(&tr, &src, start, at), d.device.name.clone()));
        if let Some((ok, name)) = dev {
            if ok {
                self.mpd_was_playing = false;
                // Nothing plays here at the same time.
                if let Some(p) = &core.player {
                    p.stop();
                }
                return true;
            }
            self.local_fallback = true;
            toast(core, "toast.device_unsupported", json!({ "name": name }), None, "info");
        } else if let Some(m) = &self.mpd {
            let url = match &src {
                PlaybackSource::Stream { url, .. } | PlaybackSource::Preview { url, .. } => m.url_for(url),
                _ => None,
            };
            match url {
                Some(url) => {
                    m.send(Cmd::Play { url, start });
                    if at > 1.0 {
                        m.send(Cmd::Seek(at));
                    }
                    self.mpd_was_playing = false;
                    if let Some(p) = &core.player {
                        p.stop();
                    }
                    return true;
                }
                None => {
                    self.local_fallback = true;
                    toast_info(core, "toast.mpd_unsupported");
                }
            }
        }
        false
    }

    /// After the output changed: the current song goes on where it is now
    /// played, from the same position.
    fn continue_on_new_output(&mut self, core: &Core, pos: f64, playing: bool) {
        let (cur, resolving) = {
            let st = core.st();
            (st.current.clone(), st.resolving)
        };
        if resolving {
            return;
        }
        let (Some(cur), Some((tr, src))) = (cur, self.last_load.clone()) else { return };
        if !same_song(&cur, &tr) {
            return;
        }
        if self.load_at(core, tr.clone(), src.clone(), playing, pos) {
            return;
        }
        if let Some(p) = &core.player {
            p.load(tr, src);
            if playing {
                p.play();
            }
            if pos > 1.0 {
                p.seek(Duration::from_secs_f64(pos));
            }
        }
    }

    /// Stops the network device output (if any) without touching MPD.
    fn drop_device(&mut self) {
        if let Some(old) = self.device.take() {
            old.send(Cmd::Stop);
        }
        self.device_failed = false;
    }

    /// Starts / stops the MPD output as the settings say.
    fn sync_mpd(&mut self, core: &Core) {
        let want = {
            let st = core.st();
            st.config.mpd.enabled.then(|| crate::mpd::Address::parse(&st.config.mpd.address)).flatten()
        };
        if want.as_ref() == self.mpd.as_ref().map(|m| &m.address) {
            return;
        }
        if let Some(old) = self.mpd.take() {
            old.send(Cmd::Stop);
        }
        self.mpd_was_playing = false;
        if let Some(a) = want {
            // One remote at a time.
            self.drop_device();
            self.local_fallback = false;
            tracing::info!(host = %a.host, port = a.port, "MPD output on");
            if let Some(p) = &core.player {
                p.pause();
            }
            self.mpd = Some(crate::mpd::Output::start(a));
        }
    }

    /// Starts / stops the device search as the settings say.
    fn sync_discovery(&mut self, core: &Core) {
        let want = core.st().config.devices.discovery;
        if want == self.discovery.is_some() {
            return;
        }
        self.discovery = want.then(|| Discovery::start_paused(UI_HIDDEN.load(Ordering::Acquire)));
    }
}

pub(super) fn last_load() -> Option<(Track, PlaybackSource)> {
    lock(&rt().out).last_load.clone()
}

pub(super) fn remote_send(c: Cmd) -> bool {
    lock(&rt().out).send(c)
}

pub(super) fn remote_chosen() -> bool {
    lock(&rt().out).chosen()
}

fn ui_changed(a: &PlayerState, b: &PlayerState) -> bool {
    // The position bucket is 500 ms: the UI interpolates the exact position from
    // its own clock between reports, so a shown remote player's state only
    // needs to reach it twice a second. At 100 ms every tick while a jam or
    // remote output plays emitted a fresh player state (and woke the account
    // loop), which lagged scrolling and interactions in the whole app.
    a.status != b.status
        || a.track != b.track
        || a.provider != b.provider
        || a.backend != b.backend
        || a.is_preview != b.is_preview
        || a.duration != b.duration
        || a.volume != b.volume
        || a.position.as_millis() / 500 != b.position.as_millis() / 500
}

/// Songs play on MPD or a network device (media keys: volume, no preload).
pub fn remote_on() -> bool {
    lock(&rt().out).remote_on()
}

/// Stops MPD / the network device (the account's device list takes over).
pub fn remote_stop() -> bool {
    remote_send(Cmd::Stop)
}

/// Another Glyph app is chosen: MPD and the network device are let go.
pub fn release_outputs(core: &Core) {
    let mut out = lock(&rt().out);
    out.drop_device();
    let was_on = std::mem::replace(&mut core.st().config.mpd.enabled, false);
    if was_on {
        core.config_changed();
    }
    out.sync_mpd(core);
    out.local_fallback = false;
    out.mpd_was_playing = false;
}

/// A song moved here from another Glyph app plays on this computer.
pub fn use_local_output(core: &Core) {
    use_local(core);
}

/// Status for Settings > Playback (`playback_status`).
pub fn playback_status() -> Value {
    let out = lock(&rt().out);
    let mpd = match &out.mpd {
        Some(m) => json!({ "connected": m.status().map(|_| m.address.label()), "error": m.error() }),
        None => json!({ "connected": null, "error": null }),
    };
    let devices = out.discovery.as_ref().map(|d| {
        json!({
            "found": d.devices().len(),
            "searching": d.searching(),
            "playing": out.device.as_ref().map(|o| o.device.name.clone()),
            "error": out.device.as_ref().and_then(|o| o.error()),
        })
    });
    json!({ "mpd": mpd, "devices": devices })
}

// setup and the background thread

/// Called once at start-up from `glyph_app::setup`.
pub fn setup(core: &Arc<Core>) {
    {
        let mut out = lock(&rt().out);
        out.sync_discovery(core);
        out.sync_mpd(core);
    }
    if let Some(saved) = load_saved_jam() {
        lock(&rt().jam).resume = Some(saved);
    }
    let core = core.clone();
    let (wake_tx, wake_rx) = flume::bounded::<()>(1);
    let _ = NET_WAKE.set(wake_tx);
    let _ = std::thread::Builder::new().name("glyph-net".into()).spawn(move || loop {
        let active = {
            let j = lock(&rt().jam);
            let jam_busy = j.jam.is_some()
                || j.busy
                || j.waiting.is_some()
                || j.pending.is_some()
                || j.resume.is_some();
            drop(j);
            jam_busy || lock(&rt().out).chosen()
        };
        let delay = if active {
            Duration::from_millis(100)
        } else if UI_HIDDEN.load(Ordering::Acquire) {
            Duration::from_secs(2)
        } else {
            Duration::from_millis(500)
        };
        let _ = wake_rx.recv_timeout(delay);
        while wake_rx.try_recv().is_ok() {}
        tick(&core);
    });
}

/// Every 100 ms: settings, found devices, the jam, the remote output's state.
fn tick(core: &Arc<Core>) {
    let mut devices_changed = false;
    {
        let mut out = lock(&rt().out);
        out.sync_discovery(core);
        out.sync_mpd(core);
        let g = out.discovery.as_ref().map_or(0, |d| d.generation());
        if g != out.disc_gen {
            out.disc_gen = g;
            devices_changed = true;
        }
    }
    if devices_changed {
        core.emit("devices", devices_json(core));
    }
    jam_tick(core);

    let listen_remote = lock(&rt().jam).jam.as_ref().is_some_and(|j| !j.host && !j.listen_here);
    let mut ended = false;
    let new = if listen_remote {
        remote_state(core)
    } else {
        let remote = lock(&rt().out).remote_on();
        if remote {
            let (s, e) = poll_remote(core);
            ended = e;
            s.or_else(|| lock(&rt().shown).clone())
        } else {
            None
        }
    };
    let changed = {
        let mut sh = lock(&rt().shown);
        let changed = match (&*sh, &new) {
            (None, None) => false,
            (Some(a), Some(b)) => ui_changed(a, b),
            _ => true,
        };
        *sh = new;
        changed
    };
    if changed || ended {
        core.emit_player();
    }
    if ended {
        core.next(true);
    }
}

/// Player state from MPD's (or the network device's) status; its song
/// ending moves the queue on. `(state, ended)`.
fn poll_remote(core: &Core) -> (Option<PlayerState>, bool) {
    let mut out = lock(&rt().out);
    let Some(st) = out.status() else { return (None, false) };
    let (current, resolving, cfg_vol) = {
        let s = core.st();
        (s.current.clone(), s.resolving, s.config.player.volume)
    };
    if st.state == "error" && !out.device_failed && !resolving {
        out.device_failed = true;
        let name = match (&out.device, &out.mpd) {
            (Some(d), _) => Some(d.device.name.clone()),
            (None, Some(m)) => Some(m.address.label()),
            _ => None,
        };
        if let Some(name) = name {
            toast(core, "toast.device_failed", json!({ "name": name }), None, "info");
        }
    }
    let status = match st.state.as_str() {
        "play" => Status::Playing,
        "pause" => Status::Paused,
        "load" => Status::Loading,
        _ if resolving => Status::Loading,
        _ => Status::Idle,
    };
    let playing = status == Status::Playing;
    let preview = out.last_load.as_ref().is_some_and(|(_, s)| matches!(s, PlaybackSource::Preview { .. }));
    let volume = st.volume.map_or_else(|| local_state(core).map_or(cfg_vol, |s| s.volume), |v| v as f32 / 100.0);
    let state = PlayerState {
        status,
        provider: current.as_ref().map(|t| t.source),
        track: current,
        backend: Some(BackendKind::Native),
        is_preview: preview,
        position: Duration::from_secs_f64(st.elapsed.unwrap_or(0.0).max(0.0)),
        duration: st.duration.filter(|d| *d > 0.0).map(Duration::from_secs_f64),
        volume,
    };
    let ended = out.mpd_was_playing && st.state == "stop" && !resolving;
    out.mpd_was_playing = playing;
    (Some(state), ended)
}

// devices (commands)

fn kind_json(k: Kind) -> (&'static str, &'static str) {
    match k {
        Kind::Chromecast => ("cast", "Google Cast"),
        Kind::AirPlay => ("airplay", "AirPlay"),
        Kind::Sonos => ("upnp", "Sonos"),
        Kind::Upnp => ("upnp", "DLNA"),
        Kind::Mpd => ("upnp", "MPD"),
    }
}

/// The Connect panel's list (`DeviceX[]`): this computer, then what the
/// network search found.
pub fn devices_json(core: &Core) -> Value {
    let out = lock(&rt().out);
    let mpd_addr = out.mpd.as_ref().map(|m| m.address.clone());
    let selected = out.device.as_ref().map(|o| o.device.id.clone());
    let account = crate::account::devices_json(core);
    let controlling = crate::account::controlling(core);
    let mut list = vec![json!({ "id": "this", "name": "This computer", "kind": "this", "active": !out.chosen() && !controlling })];
    let found = out.discovery.as_ref().map(|d| d.devices()).unwrap_or_default();
    let mut mpd_seen = false;
    for d in &found {
        let (kind, protocol) = kind_json(d.kind);
        let is_mpd = d.kind == Kind::Mpd;
        let active = if is_mpd {
            mpd_addr.as_ref().is_some_and(|a| crate::mpd::Address::parse(&d.mpd_address()).is_some_and(|x| x.host == a.host && x.port == a.port))
        } else {
            selected.as_deref() == Some(d.id.as_str())
        };
        mpd_seen |= is_mpd && active;
        let mut v = json!({ "id": d.id, "name": d.name, "kind": kind, "protocol": protocol, "icon": d.icon, "active": active });
        if active {
            let (error, status) = if is_mpd {
                (out.mpd.as_ref().and_then(|m| m.error()), out.mpd.as_ref().and_then(|m| m.status()).is_some())
            } else {
                (out.device.as_ref().and_then(|o| o.error()), out.device.as_ref().and_then(|o| o.status()).is_some())
            };
            v["unreachable"] = json!(error.is_some());
            v["connecting"] = json!(error.is_none() && !status);
            v["error"] = json!(error);
        }
        list.push(v);
    }
    // The MPD of the settings, found or not.
    if let (Some(m), false) = (&out.mpd, mpd_seen) {
        let error = m.error();
        list.push(json!({
            "id": format!("mpd:{}:{}", m.address.host, m.address.port), "name": m.address.label(), "kind": "upnp", "protocol": "MPD",
            "icon": "radio", "active": true, "unreachable": error.is_some(), "connecting": error.is_none() && m.status().is_none(), "error": error,
        }));
    }
    // A device in use that the search does not list (any more).
    if let Some(o) = &out.device {
        if !found.iter().any(|d| d.id == o.device.id) {
            let (kind, protocol) = kind_json(o.device.kind);
            let error = o.error();
            list.push(json!({
                "id": o.device.id, "name": o.device.name, "kind": kind, "protocol": protocol, "icon": o.device.icon, "active": true,
                "unreachable": error.is_some(), "connecting": error.is_none() && o.status().is_none(), "error": error,
            }));
        }
    }
    // Other Glyph apps of the account.
    list.extend(account);
    Value::Array(list)
}

/// The id is one of the account's Glyph apps.
fn is_account_device(core: &Core, id: &str) -> bool {
    crate::account::devices_json(core).iter().any(|d| d["id"].as_str() == Some(id))
}

pub async fn devices_rescan(core: C<'_>, now: Option<bool>) -> Res {
    {
        let out = lock(&rt().out);
        if let Some(d) = &out.discovery {
            if now.unwrap_or(false) {
                d.rescan_now();
            } else {
                d.rescan();
            }
        }
    }
    // Resolves when the search is over.
    let t0 = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let searching = lock(&rt().out).discovery.as_ref().is_some_and(|d| d.searching());
        if (!searching && t0.elapsed() > Duration::from_millis(400)) || t0.elapsed() > Duration::from_secs(10) {
            break;
        }
    }
    let v = devices_json(&core);
    core.emit("devices", v.clone());
    Ok(v)
}

/// Plays on a found device; MPD servers go to the MPD output.
fn select_by_id(core: &Core, id: &str) -> Res {
    let dev = lock(&rt().out).discovery.as_ref().and_then(|d| d.find(id));
    let Some(dev) = dev else {
        // Already in use (an MPD from the settings, or a device gone from the list).
        if lock(&rt().out).chosen() {
            return Ok(devices_json(core));
        }
        return Err("not_found".into());
    };
    select_device_inner(core, dev);
    let v = devices_json(core);
    core.emit("devices", v.clone());
    Ok(v)
}

fn select_device_inner(core: &Core, dev: Device) {
    // A Glyph app of the account was controlled: it stops, this output takes over.
    crate::account::release_output(core);
    let (pos, playing) = (position(core).as_secs_f64(), is_playing(core));
    let mut out = lock(&rt().out);
    if out.device.as_ref().is_some_and(|d| d.device.id == dev.id) {
        return;
    }
    if dev.kind == Kind::Mpd && out.mpd.as_ref().is_some_and(|m| crate::mpd::Address::parse(&dev.mpd_address()).as_ref() == Some(&m.address)) {
        return;
    }
    if dev.kind == Kind::Mpd {
        out.drop_device();
        {
            let mut st = core.st();
            st.config.mpd.address = dev.mpd_address();
            st.config.mpd.enabled = true;
        }
        core.config_changed();
        out.local_fallback = false;
        out.sync_mpd(core);
    } else {
        let was_on = {
            let mut st = core.st();
            std::mem::replace(&mut st.config.mpd.enabled, false)
        };
        if was_on {
            core.config_changed();
            out.sync_mpd(core);
        }
        out.drop_device();
        tracing::info!(device = %dev.name, kind = ?dev.kind, "network output on");
        if let Some(p) = &core.player {
            p.pause();
        }
        out.local_fallback = false;
        out.mpd_was_playing = false;
        out.device = Some(crate::devices::Output::start(dev));
    }
    out.continue_on_new_output(core, pos, playing);
}

pub fn device_select(core: C<'_>, id: String) -> Res {
    select_output_id(&core, id)
}

/// Same as `device_select` (the compact UI uses this name).
pub fn select_device(core: C<'_>, id: String) -> Res {
    select_output_id(&core, id)
}

pub fn select_output_id(core: &Core, id: String) -> Res {
    wake_net();
    if is_account_device(core, &id) {
        crate::account::connect_output(core, id);
        let v = devices_json(core);
        core.emit("devices", v.clone());
        return Ok(v);
    }
    select_by_id(core, &id)
}

/// Controls / takes over another Glyph app of the account. Network devices
/// are the same as `device_select`; account devices are not ported (they
/// belong to the account's live connection).
pub fn device_connect(core: C<'_>, id: String) -> Res {
    select_output_id(&core, id)
}

/// Back to this computer.
pub fn device_use_local(core: C<'_>) -> Res {
    use_local_output_now(&core)
}

pub fn use_local_output_now(core: &Core) -> Res {
    crate::account::use_local(core);
    use_local(core);
    let v = devices_json(core);
    core.emit("devices", v.clone());
    Ok(v)
}

fn use_local(core: &Core) {
    wake_net();
    let (pos, playing) = (position(core).as_secs_f64(), is_playing(core));
    let mut out = lock(&rt().out);
    if !out.chosen() {
        return;
    }
    let was_remote = out.remote_on();
    let was_on = std::mem::replace(&mut core.st().config.mpd.enabled, false);
    if was_on {
        core.config_changed();
    }
    out.sync_mpd(core);
    out.drop_device();
    out.local_fallback = false;
    out.mpd_was_playing = false;
    if was_remote {
        out.continue_on_new_output(core, pos, playing);
    }
}

//! Downloads, storage, local music and playlist storage (from
//! `src/app/downloads.rs`, `offline.rs`, `local.rs`, `covers.rs`, `lists.rs`,
//! `library.rs` and the storage part of `settings.rs`).
//!
//! The download queue lives in glyph-core (`Backend::download`); here are the
//! batches, the progress events (`glyph://download`) and the automatic
//! downloads (Liked Songs and playlists that download new songs).

use crate::controller::Core;
use futures::StreamExt;
use glyph_core::local_library::LocalAlbum;
use glyph_core::storage::StorageKind;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

type Res<T = ()> = Result<T, String>;
type C<'a> = &'a Arc<Core>;

fn err(e: impl Into<anyhow::Error>) -> String {
    glyph_core::errors::format_coded(&e.into(), glyph_errors::codes::GX_FS_005)
}

/// A toast with values in it (`Core::toast_key` has none).
fn toast(core: &Core, key: &str, vars: Value, kind: &str) {
    core.toast_vars(key, vars, kind);
}

/// Called once at start-up from `glyph_app::setup`.
pub fn setup(core: &Arc<Core>) {
    spawn_auto_downloads(core);
    spawn_connectivity(core);
}

// ---------------------------------------------------------------- downloads

#[derive(Default)]
struct DownloadToken {
    started: AtomicBool,
    cancelled: AtomicBool,
    notify: tokio::sync::Notify,
}

impl DownloadToken {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    async fn cancelled(&self) {
        loop {
            let notified = self.notify.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }
}

struct ActiveDownload {
    track: Track,
    cancel: Arc<DownloadToken>,
}

/// Songs downloading now, by UI key.
fn active() -> &'static Mutex<HashMap<String, ActiveDownload>> {
    static A: OnceLock<Mutex<HashMap<String, ActiveDownload>>> = OnceLock::new();
    A.get_or_init(Default::default)
}

fn active_lock() -> std::sync::MutexGuard<'static, HashMap<String, ActiveDownload>> {
    active().lock().unwrap_or_else(|e| e.into_inner())
}

fn done_event(core: &Core, key: &str) {
    core.emit("download", json!({ "key": key, "progress": 1.0, "done": true }));
}

/// The song is on the device now: the UI can mark it as downloaded before the
/// next library event brings the new list of downloads.
fn saved_event(core: &Core, key: &str) {
    core.emit("download", json!({ "key": key, "progress": 1.0, "done": true, "saved": true }));
}

/// Sends the progress of the running downloads until none is left.
fn spawn_ticker(core: &Arc<Core>) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let core = core.clone();
    crate::rt::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(150)).await;
            // Only the jobs admitted by the batch can have progress. Avoid
            // copying and normalizing the entire queued playlist every tick.
            let list: Vec<_> = {
                let active = active_lock();
                if active.is_empty() {
                    break;
                }
                active.iter()
                    .filter(|(_, e)| e.cancel.started.load(Ordering::Relaxed) && !e.cancel.is_cancelled())
                    .map(|(k, e)| (k.clone(), e.track.clone(), e.cancel.clone()))
                    .collect()
            };
            if let Some(b) = core.backend() {
                for (k, t, token) in list {
                    if !active_lock().get(&k).is_some_and(|e| Arc::ptr_eq(&e.cancel, &token)) {
                        continue;
                    }
                    // Not started yet (waiting for its turn): nothing to say.
                    if let Some(p) = b.download_progress(&t) {
                        core.emit("download", json!({ "key": k, "progress": p, "done": false }));
                    }
                }
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
        if !active_lock().is_empty() {
            spawn_ticker(&core);
        }
    });
}

enum JobOutcome {
    Cancelled,
    Finished(anyhow::Result<Option<PathBuf>>),
}

/// Downloads songs through the backend's bounded queue; songs no source
/// offers for download are skipped and counted in the closing toast.
/// `auto`: started by a list that downloads new songs by itself; it starts
/// silently and only reports what was saved or failed.
/// `silent`: started by account sync; no toasts at all.
fn start_downloads(core: &Arc<Core>, tracks: Vec<Track>, auto: bool, silent: bool) {
    // Songs the UI marked as busy but that will not run: tell it they are done.
    let skip = |tr: &Track| done_event(core, &ui_key(tr));
    if is_offline() {
        if !auto && !silent {
            core.toast_key("offline.download_online", "info");
        }
        tracks.iter().for_each(skip);
        return;
    }
    let Some(b) = core.backend() else {
        if !auto && !silent {
            core.toast_key("toast.dl_unready", "info");
        }
        tracks.iter().for_each(skip);
        return;
    };
    if !b.can_download() {
        tracks.iter().for_each(skip);
        return;
    }
    let mut jobs: Vec<(Track, Arc<DownloadToken>)> = Vec::new();
    let mut skipped: Vec<Track> = Vec::new();
    {
        let mut a = active_lock();
        for tr in tracks {
            let key = ui_key(&tr);
            if b.is_downloaded(&tr) {
                skipped.push(tr);
            } else if a.contains_key(&key) {
                // Running already: its own events go on.
            } else {
                let cancel = Arc::new(DownloadToken::default());
                a.insert(key, ActiveDownload { track: tr.clone(), cancel: cancel.clone() });
                jobs.push((tr, cancel));
            }
        }
    }
    skipped.iter().for_each(skip);
    if jobs.is_empty() {
        if !auto && !silent {
            core.toast_key("toast.dl_already", "info");
        }
        return;
    }
    if auto || silent {
        for (tr, _) in &jobs {
            core.emit("download", json!({ "key": ui_key(tr), "progress": null, "done": false }));
        }
    }
    spawn_ticker(core);
    let total = jobs.len();
    let first_title = jobs[0].0.title.clone();
    if !auto && !silent {
        if total == 1 {
            toast(core, "toast.dl_started_one", json!({ "title": first_title }), "ok");
        } else {
            toast(core, "toast.dl_started", json!({ "n": total }), "ok");
        }
    }
    let core = core.clone();
    crate::rt::spawn(async move {
        let (mut ok, mut missing, mut failed) = (0usize, 0usize, 0usize);
        let mut failure_code = None;
        let mut saved_at: Option<PathBuf> = None;
        let mut pending = futures::stream::iter(jobs)
            .map(|(tr, cancel)| {
                let b = b.clone();
                async move {
                    if cancel.is_cancelled() {
                        return (tr, cancel, JobOutcome::Cancelled);
                    }
                    cancel.started.store(true, Ordering::Relaxed);
                    let r = tokio::select! {
                        biased;
                        _ = cancel.cancelled() => JobOutcome::Cancelled,
                        res = b.download(&tr) => JobOutcome::Finished(res),
                    };
                    (tr, cancel, r)
                }
            })
            .buffer_unordered(10);
        while let Some((tr, cancel, result)) = pending.next().await {
            let key = ui_key(&tr);
            let removed_ours = {
                let mut a = active_lock();
                if a.get(&key).is_some_and(|e| Arc::ptr_eq(&e.cancel, &cancel)) {
                    a.remove(&key);
                    true
                } else {
                    false
                }
            };
            let saved = match result {
                JobOutcome::Cancelled => false,
                JobOutcome::Finished(Ok(Some(path))) => {
                    ok += 1;
                    saved_at = Some(path);
                    true
                }
                JobOutcome::Finished(Ok(None)) => {
                    missing += 1;
                    false
                }
                JobOutcome::Finished(Err(e)) => {
                    let code = glyph_core::errors::classify(&e, glyph_errors::codes::GX_DL_001);
                    tracing::warn!(%code, "download failed");
                    // Prefer an actionable storage failure in a mixed batch.
                    if failure_code.is_none() || matches!(code.as_str(), glyph_errors::codes::GX_FS_007 | glyph_errors::codes::GX_FS_008) {
                        failure_code = Some(code);
                    }
                    failed += 1;
                    false
                }
            };
            if removed_ours {
                if saved {
                    saved_event(&core, &key);
                } else {
                    done_event(&core, &key);
                }
            }
            // The library event carries every downloaded song: in a batch one
            // every few seconds is enough, `saved` marks the song until then.
            if saved && total > 1 {
                core.emit_library_soon();
            }
        }
        // The batch is over, also when the rest was cancelled or failed.
        if ok > 0 {
            core.emit_library();
        }
        if silent {
            return;
        }
        // Every song in this batch was cancelled before finishing: the cancel
        // action already told the user.
        if ok == 0 && missing == 0 && failed == 0 {
            return;
        }
        // Songs no source offers for download are expected in an automatic
        // run; it says nothing unless something happened.
        if auto && ok + failed == 0 {
            return;
        }
        // "Show in folder" on the closing toast (desktop, when wanted).
        let reveal = saved_at
            .filter(|_| ok > 0 && !cfg!(any(target_os = "android", target_os = "ios")) && core.st().config.ui.reveal_downloads);
        let action = reveal.map(|p| json!({ "key": "toast.show_folder", "command": "reveal_path", "args": { "path": p.to_string_lossy() } }));
        let mut msg = json!({ "kind": "ok" });
        if ok + failed == 0 {
            msg["key"] = "toast.dl_none".into();
            msg["text"] = "toast.dl_none".into();
            msg["kind"] = "info".into();
        } else if total == 1 && ok == 1 {
            msg["key"] = "toast.dl_done_one".into();
            msg["text"] = "toast.dl_done_one".into();
            msg["vars"] = json!({ "title": first_title });
        } else {
            // One toast with the parts joined by a dot, like the GPUI app.
            let mut parts = Vec::new();
            if ok > 0 {
                parts.push(crate::i18n::trf(&core, "toast.dl_done", &[("n", &ok.to_string())]));
            }
            if missing > 0 {
                parts.push(crate::i18n::trf(&core, "toast.dl_unavailable", &[("n", &missing.to_string())]));
            }
            if failed > 0 {
                parts.push(crate::i18n::trf(&core, "toast.dl_failed", &[("n", &failed.to_string())]));
            }
            msg["text"] = parts.join(" · ").into();
        }
        if let Some(code) = failure_code {
            msg["kind"] = "warn".into();
            msg["code"] = code.into();
        }
        if let Some(a) = action {
            msg["action"] = a;
        }
        core.emit("toast", msg);
    });
}

pub fn download_tracks(core: &Arc<Core>, tracks: Vec<Track>, auto: bool) {
    start_downloads(core, tracks, auto, false);
}

/// Songs sync asks for offline use: fetched without toasts, still cancellable.
pub fn download_silent(core: &Arc<Core>, tracks: Vec<Track>) {
    start_downloads(core, tracks, true, true);
}

pub fn download(core: C, tracks: Vec<Track>) {
    // One or two songs saved by hand say "I want this"; a whole list says
    // nothing new about each song (the list itself already counts).
    if tracks.len() <= 2 && core.st().config.taste.enabled {
        let now_s = glyph_core::paths::now_unix();
        let mut st = core.st();
        for t in &tracks {
            st.library.taste.record_intent_action(
                t,
                glyph_core::taste::IntentAction::Saved,
                glyph_core::taste::SessionEventContext::Explicit,
                now_s,
            );
        }
        drop(st);
        core.library_changed();
    }
    download_tracks(core, tracks, false);
}

/// Songs another device of the account asked this one to download ("Download
/// on another device"): a short note says where it came from, then they
/// download like any download started here.
pub fn download_from_device(core: &Arc<Core>, tracks: Vec<Track>, from: &str) {
    if tracks.is_empty() {
        return;
    }
    let from = if from.trim().is_empty() { crate::i18n::tr(core, "dl_device.another") } else { from.trim().to_string() };
    let n = tracks.len().to_string();
    let text = crate::i18n::trf(core, "dl_device.received.text", &[("n", &n)]);
    core.emit_toast("dl_device.received", Some(json!({ "device": from, "n": tracks.len() })), Some(&text), "info");
    download_tracks(core, tracks, false);
}

/// Download requests that waited in the account for this device (it was
/// offline or busy when they were sent): downloads them and removes them,
/// so the other devices see them done. Called after every sync round.
pub fn take_device_downloads(core: &Arc<Core>) {
    let Some(me) = core.backend().and_then(|b| b.account()).map(|a| a.device_id) else { return };
    let mine: Vec<glyph_core::library::DeviceDownload> = {
        let mut st = core.st();
        if !st.library.device_downloads.iter().any(|d| d.target == me) {
            return;
        }
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut st.library.device_downloads).into_iter().partition(|d| d.target == me);
        st.library.device_downloads = rest;
        mine
    };
    core.library_changed();
    for d in mine {
        download_from_device(core, d.tracks, &d.from);
    }
}

/// Puts a download for another device of the account into the account: it
/// starts there the next time that device is online.
pub fn queue_device_download(core: &Arc<Core>, target: &str, tracks: Vec<Track>) {
    let from = crate::account::outputs_snapshot(core)
        .0
        .iter()
        .find(|o| o.device.current)
        .map(|o| o.device.name.clone())
        .unwrap_or_else(glyph_core::account::device_name);
    let id = {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        format!("{:x}{:x}", nanos, std::process::id())
    };
    let mut tracks = tracks;
    tracks.truncate(glyph_core::sync::DEVICE_DOWNLOAD_MAX);
    core.st().library.device_downloads.push(glyph_core::library::DeviceDownload {
        id,
        target: target.to_string(),
        from,
        tracks,
        at: glyph_core::paths::now_unix() * 1000,
    });
    core.library_changed();
}

/// How a download for another device went.
pub enum DeviceDownloadOutcome {
    /// It runs on that device now (or here, for this device).
    Started,
    /// That device is offline or busy: it starts there once it is online.
    Waiting,
}

/// "Download on another device": sends the songs to account device `id`
/// like remote playback sends a queue (`Command::Download`). When that
/// device is offline, busy or does not confirm, the songs wait in the
/// account (`queue_device_download`) and download there once it is online.
/// `toast`: tell the user here what happened (title and text).
pub async fn download_on_device(core: &Arc<Core>, id: &str, tracks: Vec<Track>, toast_here: bool) -> Res<(DeviceDownloadOutcome, String)> {
    use glyph_protocol::playback::{Command, Send as PlaySend};
    if tracks.is_empty() {
        return Err("no songs".into());
    }
    let b = core.backend_or_err()?;
    if b.account().is_none() {
        return Err(crate::i18n::tr(core, "dl_device.signed_out"));
    }
    let (outputs, _) = crate::account::outputs_snapshot(core);
    let Some(target) = outputs.iter().find(|o| o.device.id == id).cloned() else {
        return Err(crate::i18n::tr(core, "dl_device.unknown"));
    };
    let name = target.device.name.clone();
    if target.device.current {
        download(core, tracks);
        return Ok((DeviceDownloadOutcome::Started, name));
    }
    if !crate::account::can_download_device(&target.device) {
        return Err(format!("{name} cannot download songs."));
    }
    let n = tracks.len();
    let mut sent = false;
    if target.online && target.state.available {
        let from = outputs.iter().find(|o| o.device.current).map(|o| o.device.name.clone()).unwrap_or_else(glyph_core::account::device_name);
        let send = PlaySend { request_id: None, target: target.device.id.clone(), command: Command::Download { tracks: tracks.clone(), from } };
        sent = if target.state.acknowledgements {
            matches!(tokio::time::timeout(Duration::from_secs(18), b.playback_command(send)).await, Ok(Ok(())))
        } else {
            let rx = b.playback_send(send);
            matches!(crate::rt::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10))).await, Ok(Ok(Ok(()))))
        };
    }
    let outcome = if sent {
        DeviceDownloadOutcome::Started
    } else {
        queue_device_download(core, &target.device.id, tracks);
        DeviceDownloadOutcome::Waiting
    };
    if toast_here {
        let count = n.to_string();
        match outcome {
            DeviceDownloadOutcome::Started => {
                let text = crate::i18n::trf(core, "dl_device.started.text", &[("n", &count)]);
                core.emit_toast("dl_device.started", Some(json!({ "device": name, "n": n })), Some(&text), "ok");
            }
            DeviceDownloadOutcome::Waiting => {
                let text = crate::i18n::trf(core, "dl_device.offline.text", &[("device", &name)]);
                core.emit_toast("dl_device.offline", Some(json!({ "device": name, "n": n })), Some(&text), "info");
            }
        }
    }
    Ok((outcome, name))
}

/// Requests still waiting for other devices: `(device id, songs)`.
pub fn waiting_device_downloads(core: &Core) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for d in &core.st().library.device_downloads {
        match out.iter_mut().find(|(t, _)| *t == d.target) {
            Some((_, n)) => *n += d.tracks.len(),
            None => out.push((d.target.clone(), d.tracks.len())),
        }
    }
    out
}

/// Songs downloading or waiting for their turn, with their progress (0..1)
/// where it is known.
pub fn active_downloads(core: &Core) -> Vec<(Track, Option<f32>)> {
    let list: Vec<Track> = active_lock().values().filter(|e| !e.cancel.is_cancelled()).map(|e| e.track.clone()).collect();
    let b = core.backend();
    list.into_iter().map(|t| {
        let p = b.as_ref().and_then(|b| b.download_progress(&t)).flatten();
        (t, p)
    }).collect()
}

/// Cancels running or queued downloads for `tracks`.
pub fn download_cancel(core: C, tracks: Vec<Track>) {
    let mut cancelled: Vec<(String, String)> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    {
        let mut a = active_lock();
        for tr in &tracks {
            let key = ui_key(tr);
            if !seen.insert(key.clone()) {
                continue;
            }
            keys.push(key.clone());
            if let Some(entry) = a.remove(&key) {
                entry.cancel.cancel();
                cancelled.push((key, entry.track.title));
            }
        }
    }
    for key in &keys {
        done_event(core, key);
    }
    match cancelled.as_slice() {
        [] => {}
        [(_, title)] => toast(core, "toast.dl_cancelled_one", json!({ "title": title }), "info"),
        many => toast(core, "toast.dl_cancelled", json!({ "n": many.len() }), "info"),
    }
}

/// Deletes the downloaded file of one song (the UI says how many were removed).
pub fn download_remove(core: C, track: Track) {
    if core.backend().is_some_and(|b| b.remove_download(&track)) {
        core.emit_library();
    }
}

/// Shows a file in the file manager (the "Show in folder" button of the
/// download toast).
pub fn reveal_path(path: String) -> Res {
    crate::host::get().reveal_in_dir(Path::new(&path))
}

// ------------------------------------------------- automatic downloads

/// Liked Songs and playlists that download new songs: watches the lists and
/// downloads what was added (here or from another device). Driven by library
/// change notifications instead of polling every 2 s, and only scans lists
/// with `auto_download` enabled.
fn spawn_auto_downloads(core: &Arc<Core>) {
    let core = core.clone();
    crate::rt::spawn(async move {
        // Songs of each enabled list at the last look (by core key).
        let mut known: HashMap<String, HashSet<String>> = HashMap::new();
        let mut last_gen: Option<u64> = None;
        loop {
            let notified = core.library_notify().notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let gen = core.library_gen();
            if core.backend().is_none() || last_gen == Some(gen) {
                notified.await;
                continue;
            }
            last_gen = Some(gen);
            let mut fresh: Vec<Track> = Vec::new();
            {
                let st = core.st();
                let lib = &st.library;
                let mut now: HashMap<String, HashSet<String>> = HashMap::new();
                let mut scan = |id: &str, on: bool, tracks: &[Track]| {
                    if !on {
                        return;
                    }
                    let old = known.get(id);
                    let keys: HashSet<String> = tracks.iter().map(glyph_core::dedupe::track_key).collect();
                    if let Some(o) = old {
                        let mut seen = HashSet::new();
                        for t in tracks {
                            let k = glyph_core::dedupe::track_key(t);
                            if !o.contains(&k) && seen.insert(k) {
                                fresh.push(t.clone());
                            }
                        }
                    }
                    now.insert(id.to_string(), keys);
                };
                scan("liked", lib.liked_auto_download, &lib.liked);
                for p in &lib.playlists {
                    scan(&format!("pl:{}", p.id), p.auto_download, &p.tracks);
                }
                known = now;
            }
            if !fresh.is_empty() {
                download_tracks(&core, fresh, true);
            }
        }
    });
}

fn lib<R>(core: &Core, f: impl FnOnce(&mut glyph_core::Library) -> R) -> R {
    let r = f(&mut core.st().library);
    core.library_changed();
    r
}

fn signed_in(core: &Core) -> bool {
    core.backend().is_some_and(|b| b.account().is_some())
}

/// Where a playlist is kept: 0 this device only, 1 account, 2 account + offline.
pub fn playlist_storage(core: C, id: String, mode: u8) {
    if mode > 0 && !signed_in(&core) {
        return;
    }
    let tracks = {
        let mut st = core.st();
        st.library.checkpoint_playlists();
        let Some(p) = st.library.playlist_mut(&id) else { return };
        p.local_only = mode == 0;
        p.auto_download = mode == 2;
        p.tracks.clone()
    };
    core.library_changed();
    if mode == 2 {
        download_tracks(core, tracks, false);
    }
}

/// "Download new songs automatically" of a playlist. Songs already in it
/// stay as they are ("Download all" covers those).
pub fn playlist_auto_download(core: C, id: String, on: bool) {
    let found = {
        let mut st = core.st();
        match st.library.playlist_mut(&id) {
            Some(p) => {
                p.auto_download = on;
                true
            }
            None => false,
        }
    };
    if found {
        core.library_changed();
        core.toast_key(if on { "toast.auto_dl_on" } else { "toast.auto_dl_off" }, "info");
    }
}

/// Liked Songs keeps downloading new likes (on by downloading the list, off
/// by removing its downloads).
pub fn liked_auto_download(core: C, on: bool) {
    let changed = {
        let mut st = core.st();
        let c = st.library.liked_auto_download != on;
        st.library.liked_auto_download = on;
        c
    };
    if changed {
        core.library_changed();
    }
}

pub fn playlist_restore_version(core: C, revision: String) -> bool {
    lib(&core, |l| l.restore_playlist_version(&revision))
}

// ------------------------------------------------------ playlist covers

/// Sets the picture of playlist `id`: `data` is the data URL the UI made
/// (lib/picture.ts: 512 px, lossy WebP where the webview can write it). It is
/// checked, then kept in the data dir as it is: sync uploads these bytes.
pub fn playlist_set_cover(core: C, id: String, data: String) -> Res {
    if crate::commands::is_member_playlist(core, &id) {
        return Ok(());
    }
    let bytes = data
        .split_once(";base64,")
        .filter(|(head, _)| head.starts_with("data:image/"))
        .and_then(|(_, b64)| crate::account::b64_decode(b64))
        .ok_or_else(|| "not a picture".to_string())?;
    if bytes.len() > 512 * 1024 {
        toast(&core, "toast.cover_error", json!({ "e": "too big" }), "info");
        return Ok(());
    }
    // Only real pictures, and never larger than the UI makes them.
    match image::load_from_memory(&bytes) {
        Ok(img) if img.width() <= 1024 && img.height() <= 1024 => {}
        _ => {
            toast(&core, "toast.cover_error", json!({ "e": "unreadable image" }), "info");
            return Ok(());
        }
    }
    save_playlist_cover(core, &id, &bytes)
}

/// Keeps checked picture bytes as the cover of playlist `id`.
pub(crate) fn save_playlist_cover(core: &Core, id: &str, bytes: &[u8]) -> Res {
    let dir = glyph_core::paths::data_dir().join("playlist-covers");
    std::fs::create_dir_all(&dir).map_err(err)?;
    // New name per change: the webview caches pictures by address.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("{id}-{stamp}.{}", glyph_core::sync::image_ext(bytes)));
    std::fs::write(&path, bytes).map_err(err)?;
    let old = core.st().library.playlist(id).and_then(|p| p.cover.clone());
    lib(core, |l| l.set_playlist_cover(id, Some(path.display().to_string())));
    if let Some(old) = old {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

pub fn playlist_remove_cover(core: C, id: String) {
    let old = core.st().library.playlist(&id).and_then(|p| p.cover.clone());
    lib(&core, |l| l.set_playlist_cover(&id, None));
    if let Some(old) = old {
        let _ = std::fs::remove_file(old);
    }
}

/// Release year and type of an album (`null` when the catalog does not know it).
pub async fn album_meta(core: C<'_>, title: String, artist: String) -> Res<Value> {
    use glyph_core::catalog::AlbumKind;
    let b = core.backend_or_err()?;
    Ok(match b.album_meta(&title, &artist).await.map_err(err)? {
        Some(m) => {
            let kind = match m.kind {
                AlbumKind::Album => "album",
                AlbumKind::Ep => "ep",
                AlbumKind::Single => "single",
                AlbumKind::Compilation => "compilation",
            };
            json!({ "kind": kind, "year": m.year })
        }
        None => Value::Null,
    })
}

// ------------------------------------------------------------- storage

/// Sizes of the storage folders (off the UI thread).
pub async fn storage_stats(core: C<'_>) -> Res<Value> {
    let local_songs = core.backend().map_or(0, |b| b.local_library().len());
    let s = crate::rt::spawn_blocking(glyph_core::storage::stats).await.map_err(err)?;
    Ok(json!({
        "covers": s.covers, "downloads": s.downloads, "lyrics": s.lyrics, "catalog": s.catalog, "streams": s.audio_ranges,
        "data_dir": glyph_core::paths::data_dir().to_string_lossy(),
        "default_download_dir": glyph_core::storage::default_downloads_dir().to_string_lossy(),
        "local_songs": local_songs,
    }))
}

/// Free and total bytes for this user on the drive of `dir`.
#[cfg(windows)]
fn disk_space(dir: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, all_free: *mut u64) -> i32;
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let (mut free, mut total) = (0, 0);
    // SAFETY: `wide` ends with a zero, the numbers outlive the call and the
    // last pointer may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0).then_some((free, total))
}

#[cfg(unix)]
#[allow(clippy::unnecessary_cast)] // The field sizes differ between systems.
fn disk_space(dir: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: all zero is a valid `statvfs`, `path` ends with a zero and both
    // outlive the call.
    let s = unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut s) != 0 {
            return None;
        }
        s
    };
    let block = s.f_frsize as u64;
    Some((s.f_bavail as u64 * block, s.f_blocks as u64 * block))
}

/// Space on the drive Glyph and the system write to; the fuller one when
/// Glyph's data and the temporary files are on two. Null when unknown.
pub async fn disk_free() -> Res<Value> {
    crate::rt::spawn_blocking(|| {
        [glyph_core::paths::data_dir(), std::env::temp_dir()]
            .iter()
            .filter_map(|dir| {
                let dir = dir.ancestors().find(|d| d.is_dir())?;
                let (free, total) = disk_space(dir)?;
                let drive = match dir.components().next() {
                    Some(std::path::Component::Prefix(p)) => p.as_os_str().to_string_lossy().into_owned(),
                    _ => String::new(),
                };
                Some((free, total, drive))
            })
            .min_by_key(|s| s.0)
            .map_or(Value::Null, |(free, total, drive)| json!({ "free": free, "total": total, "drive": drive }))
    })
    .await
    .map_err(err)
}

pub async fn storage_clear(core: C<'_>, kind: String) -> Res {
    let k = match kind.as_str() {
        "covers" => StorageKind::Covers,
        "downloads" => StorageKind::Downloads,
        "lyrics" => StorageKind::Lyrics,
        "catalog" => StorageKind::Catalog,
        "streams" => StorageKind::AudioRanges,
        other => return Err(format!("unknown kind {other}")),
    };
    let backend = core.backend();
    let backend_for_clear = backend.clone();
    crate::rt::spawn_blocking(move || match k {
        StorageKind::AudioRanges => {
            glyph_audio::http::clear_cache_with(|| glyph_core::storage::clear(k))
        }
        StorageKind::Catalog => match backend_for_clear {
            Some(b) => b.clear_catalog_caches_with(|| glyph_core::storage::clear(k)),
            None => glyph_core::storage::clear(k),
        },
        _ => glyph_core::storage::clear(k),
    })
    .await
    .map_err(err)?
    .map_err(|e| glyph_core::errors::format_coded(&e, glyph_errors::codes::GX_FS_006))?;
    if matches!(k, StorageKind::Covers) {
        core.emit("covers_cleared", json!({}));
    }
    if let Some(b) = backend {
        if matches!(k, StorageKind::Downloads) {
            b.reload_downloads();
            core.emit_library();
        }
    }
    Ok(())
}

/// Moves the downloads to a folder the user picks (`pick`) or back to Glyph's
/// own folder (`dir: null`).
pub async fn storage_set_download_dir(core: C<'_>, pick: Option<bool>, dir: Option<String>) -> Res {
    let target: Option<PathBuf> = if pick.unwrap_or(false) {
        match core.host.pick_folders(None, false).await?.and_then(|mut v| v.pop()) {
            Some(p) => Some(p),
            None => return Ok(()),
        }
    } else {
        dir.map(PathBuf::from)
    };
    let b = core.backend_or_err()?;
    if !active_lock().is_empty() {
        core.toast_key("toast.dl_dir_busy", "info");
        return Ok(());
    }
    core.toast_key("toast.dl_dir_moving", "ok");
    match b.set_download_dir(target.clone()).await {
        Ok(r) => {
            core.st().config.storage.download_dir = target.map(|d| d.to_string_lossy().into_owned());
            core.config_changed();
            if r.failed > 0 {
                toast(&core, "toast.dl_dir_failed", json!({ "n": r.failed }), "info");
            } else {
                toast(&core, "toast.dl_dir_done", json!({ "n": r.moved }), "ok");
            }
            core.emit_library();
            Ok(())
        }
        Err(e) => {
            let code = glyph_core::errors::classify(&e, glyph_errors::codes::GX_DL_010);
            core.emit("toast", json!({ "key": "error.cause.move", "text": "", "code": code, "kind": "warn" }));
            Ok(())
        }
    }
}

// ----------------------------------------------------------- local music

/// Native folder dialog (several folders allowed); `null` when cancelled.
pub async fn pick_folders(core: C<'_>, prompt: Option<String>) -> Res<Option<Vec<String>>> {
    let picked = core.host.pick_folders(prompt, true).await?;
    Ok(picked.map(|v| v.into_iter().map(|p| p.to_string_lossy().into_owned()).collect()))
}

/// Reads the music folders again.
pub async fn local_scan(core: C<'_>, folders: Vec<String>) -> Res<Value> {
    let b = core.backend_or_err()?;
    let r = b.scan_local(folders.into_iter().map(PathBuf::from).collect()).await.map_err(err)?;
    Ok(json!({ "files": r.files, "read": r.read, "failed": r.failed, "code": r.error_code }))
}

pub(crate) fn matches_text(text: &str, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let text = text.to_lowercase();
    q.split_whitespace().all(|term| {
        text.contains(term) || text.split(|c: char| !c.is_alphanumeric()).any(|word| glyph_protocol::taste::fuzzy_word_eq(term, word, false))
    })
}

pub(crate) fn matches(t: &Track, q: &str) -> bool {
    q.is_empty() || matches_text(&format!("{} {} {}", t.title, t.artist, t.album.as_deref().unwrap_or("")), q)
}

fn dir_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

fn filtered(tracks: Vec<Track>, q: &str) -> Vec<Track> {
    tracks.into_iter().filter(|t| matches(t, q)).collect()
}

/// What the "Local files" page shows for the tab / folder / artist / album
/// and the filter (`query`, lower case).
pub async fn local_page(
    core: C<'_>,
    tab: u8,
    dir: Option<String>,
    artist: Option<String>,
    album: Option<(String, String)>,
    query: Option<String>,
) -> Res<Value> {
    let Some(b) = core.backend() else {
        return Ok(json!({ "total": 0, "progress": null, "dirs": [], "artists": [], "albums": [], "tracks": [] }));
    };
    let lib = b.local_library();
    let q = query.unwrap_or_default();
    let roots: Vec<PathBuf> = core.st().config.local.folders.iter().map(PathBuf::from).collect();
    let (mut dirs, mut artists, mut albums, mut tracks) = (Vec::<Value>::new(), Vec::<Value>::new(), Vec::<Value>::new(), Vec::<Track>::new());
    let dir_json = |p: &Path, n: usize| json!({ "path": p.to_string_lossy(), "name": dir_name(p), "count": n, "folders": lib.subfolders_in(p) });
    match tab {
        0 => match dir {
            // The music folders themselves, with their counts.
            None => dirs = roots.iter().map(|r| dir_json(r, lib.count_in(r))).collect(),
            Some(d) => {
                let d = PathBuf::from(d);
                if q.is_empty() {
                    let f = lib.folder(&d);
                    dirs = f.dirs.iter().map(|(p, n)| dir_json(p, *n)).collect();
                    tracks = f.tracks;
                } else {
                    // A filter searches everything below the folder.
                    tracks = filtered(lib.tracks_below(&d), &q);
                }
            }
        },
        1 => match artist {
            Some(a) => tracks = filtered(lib.by_artist(&a), &q),
            None => {
                artists = lib
                    .artists()
                    .into_iter()
                    .filter(|(a, _)| matches_text(a, &q))
                    .map(|(name, count)| json!({ "name": name, "count": count }))
                    .collect()
            }
        },
        2 => {
            let all = lib.albums();
            match album {
                Some((title, artist)) => {
                    let t = all.into_iter().find(|al| al.title == title && al.artist == artist).map(|al| al.tracks).unwrap_or_default();
                    tracks = filtered(t, &q);
                }
                None => {
                    albums = all
                        .into_iter()
                        .filter(|al| matches_text(&format!("{} {}", al.title, al.artist), &q))
                        .map(|al: LocalAlbum| json!({ "title": al.title, "artist": al.artist, "count": al.tracks.len(), "cover": al.tracks.first() }))
                        .collect()
                }
            }
        }
        _ => tracks = filtered(lib.tracks(), &q),
    }
    Ok(json!({
        "total": lib.len(),
        "progress": lib.scan_progress().map(|(a, b)| [a, b]),
        "dirs": dirs, "artists": artists, "albums": albums, "tracks": tracks,
    }))
}

/// Plays what the page lists (everything while it lists folders, artists
/// or albums).
pub async fn local_play(
    core: C<'_>,
    tab: u8,
    dir: Option<String>,
    artist: Option<String>,
    album: Option<(String, String)>,
    query: Option<String>,
    shuffle: Option<bool>,
    deep: Option<bool>,
) -> Res {
    let b = core.backend_or_err()?;
    let lib = b.local_library();
    let q = query.unwrap_or_default();
    let tracks: Vec<Track> = match tab {
        0 => match dir {
            // The songs right in the folder; with `deep`, a search, or a
            // folder that only holds subfolders: everything below it.
            Some(d) => {
                let direct = if deep.unwrap_or(false) || !q.is_empty() { Vec::new() } else { lib.folder(Path::new(&d)).tracks };
                if direct.is_empty() { filtered(lib.tracks_below(Path::new(&d)), &q) } else { direct }
            }
            None => filtered(lib.tracks(), &q),
        },
        1 => match artist {
            Some(a) => filtered(lib.by_artist(&a), &q),
            None => lib.tracks().into_iter().filter(|t| matches_text(&t.artist, &q)).collect(),
        },
        2 => match album {
            Some((title, artist)) => filtered(lib.albums().into_iter().find(|al| al.title == title && al.artist == artist).map(|al| al.tracks).unwrap_or_default(), &q),
            None => lib
                .albums()
                .into_iter()
                .filter(|al| matches_text(&format!("{} {}", al.title, al.artist), &q))
                .flat_map(|al| al.tracks)
                .collect(),
        },
        _ => filtered(lib.tracks(), &q),
    };
    if tracks.is_empty() {
        return Ok(());
    }
    let core = core;
    if shuffle.unwrap_or(false) {
        // The whole list dealt shuffled (smart or random, as set), as in GPUI.
        core.play_shuffled(tracks, None, crate::controller::PlayFrom::default());
    } else {
        core.play_list(tracks, 0, None);
    }
    Ok(())
}

// ------------------------------------------------------------- offline

static OFFLINE: AtomicBool = AtomicBool::new(false);
static OFFLINE_SONGS: AtomicUsize = AtomicUsize::new(0);

fn audio() -> &'static RwLock<glyph_core::OfflineAudio> {
    static A: OnceLock<RwLock<glyph_core::OfflineAudio>> = OnceLock::new();
    A.get_or_init(Default::default)
}

/// No internet (only ever true on phones, like the GPUI app).
pub fn is_offline() -> bool {
    match glyph_core::connectivity::platform_online() {
        Some(online) => !online,
        None => OFFLINE.load(Ordering::Relaxed),
    }
}

/// Offline for longer than a network switch takes. Songs are only refused
/// then: before, starting one waits for the network (`Core::load_current`).
pub fn is_offline_for_good() -> bool {
    is_offline() && !glyph_core::connectivity::just_lost()
}

/// Applies a platform connectivity transition right away instead of waiting
/// up to 15 s for `spawn_connectivity`.
pub fn set_offline_now(core: Option<&Arc<Core>>, online: bool) {
    let was = OFFLINE.swap(!online, Ordering::Relaxed);
    if was != !online {
        if let Some(c) = core {
            c.on_offline_changed(!online);
        }
        connectivity_wake().notify_waiters();
    }
}

fn connectivity_wake() -> &'static tokio::sync::Notify {
    static WAKE: OnceLock<tokio::sync::Notify> = OnceLock::new();
    WAKE.get_or_init(tokio::sync::Notify::new)
}

/// Saved (downloaded, imported, local) or cached for offline play (phones).
pub fn available_offline(core: &Core, t: &Track) -> bool {
    core.backend().is_some_and(|b| b.is_downloaded(t)) || audio().read().unwrap_or_else(|e| e.into_inner()).contains(t)
}

/// The key the UI uses for a song (`trackKey` in glyph-ui: `title|artist`,
/// trimmed and lower case).
fn ui_key(t: &Track) -> String {
    glyph_core::dedupe::ui_track_key(t)
}

/// Which of `tracks` can play without internet (saved on the device or still
/// in the play cache), as UI keys. The UI greys out the other rows while
/// offline. Only disk checks, no network.
pub async fn offline_playable(core: C<'_>, tracks: Vec<Track>) -> Vec<String> {
    // Desktops never ran the phone's 15 s scan: look at the play cache once.
    if OFFLINE_SONGS.load(Ordering::Relaxed) == 0 {
        if let Ok(a) = crate::rt::spawn_blocking(glyph_core::OfflineAudio::scan).await {
            *audio().write().unwrap_or_else(|e| e.into_inner()) = a;
            OFFLINE_SONGS.fetch_add(1, Ordering::Relaxed);
        }
    }
    let mut seen = HashSet::new();
    tracks
        .iter()
        .filter(|t| available_offline(core, t))
        .map(ui_key)
        .filter(|k| seen.insert(k.clone()))
        .collect()
}

/// Which of the local songs in `tracks` (music folders, opened or imported
/// files: ids `file:` / `local:`) have their file on this device, as ids.
/// The UI shows the others as local songs of another device. Disk lookups only.
pub fn local_here(core: C<'_>, tracks: Vec<Track>) -> Vec<String> {
    let Some(b) = core.backend() else { return Vec::new() };
    tracks
        .into_iter()
        .filter(|t| (t.id.starts_with("file:") || t.id.starts_with("local:")) && b.has_local_file(t))
        .map(|t| t.id)
        .collect()
}

/// Every 15 s on phones while visible (60 s in the background, skipping
/// cache-dir walks when Android already reports online): online or not, and
/// which cached songs can play offline.
fn spawn_connectivity(core: &Arc<Core>) {
    if !cfg!(any(target_os = "android", target_os = "ios")) {
        return;
    }
    let core = core.clone();
    crate::rt::spawn(async move {
        loop {
            let hidden = core.is_ui_hidden();
            let platform = glyph_core::connectivity::platform_online();
            let need_initial = OFFLINE_SONGS.load(Ordering::Relaxed) == 0;
            if !hidden || platform != Some(true) || need_initial {
                if let Some(b) = core.backend() {
                    let found = crate::rt::spawn_blocking(glyph_core::OfflineAudio::scan).await.ok();
                    if let Some(a) = found {
                        *audio().write().unwrap_or_else(|e| e.into_inner()) = a;
                        OFFLINE_SONGS.fetch_add(1, Ordering::Relaxed);
                    }
                    // The system says online: trust it. It says offline (or nothing):
                    // check for ourselves, since Android can stay stuck on "offline"
                    // while the internet works.
                    let online = platform == Some(true) || b.internet_available().await;
                    if online && platform == Some(false) {
                        glyph_core::connectivity::set_platform_online(true);
                        glyph_core::outage::clear();
                        b.clear_cooldowns();
                    }
                    let was = OFFLINE.swap(!online, Ordering::Relaxed);
                    if was != !online {
                        core.on_offline_changed(!online);
                    }
                }
            }
            let delay = if hidden { Duration::from_secs(60) } else { Duration::from_secs(15) };
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = core.wait_ui_change() => {}
                _ = connectivity_wake().notified() => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancel_token_resolves_immediately_and_wakes_waiters() {
        let token = DownloadToken::default();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled());
        tokio::time::timeout(Duration::from_millis(200), token.cancelled()).await.expect("should resolve immediately");

        let token = Arc::new(DownloadToken::default());
        let waiter = {
            let token = token.clone();
            tokio::spawn(async move {
                token.cancelled().await;
            })
        };
        tokio::task::yield_now().await;
        token.cancel();
        tokio::time::timeout(Duration::from_millis(200), waiter)
            .await
            .expect("waiter should wake")
            .expect("waiter should not panic");
    }
}

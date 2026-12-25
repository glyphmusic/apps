//! UI snapshots, event delivery and batched library updates.

use super::Core;
use crate::dto;
use glyph_audio::{PlayerController, PlayerState};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Listening activity waits this long at most, so a song start, its counted
/// listen and the listening time become one write.
const ACTIVITY_HOLD: Duration = Duration::from_secs(30);
/// Time between library events while a batch of downloads runs.
const DOWNLOAD_EVENT_EVERY: Duration = Duration::from_secs(4);

impl Core {
    pub fn emit<T: Serialize + Clone>(&self, ev: &str, payload: T) {
        match serde_json::to_value(payload) {
            Ok(v) => self.host.emit(&format!("glyph://{ev}"), v),
            Err(e) => tracing::warn!(event = ev, error = %e, "emit failed"),
        }
    }

    /// Emits a toast event and automatically attaches a `GX-AREA-NNN` code when
    /// the toast represents an error or problem.
    pub fn emit_toast(&self, key: &str, vars: Option<Value>, sub: Option<&str>, kind: &str) {
        let detail = vars
            .as_ref()
            .and_then(|v| v.get("e").or_else(|| v.get("detail")).and_then(|s| s.as_str()))
            .or(sub);
        let code = toast_code_for(key, detail);
        self.emit_coded_toast(key, vars, sub, kind, code);
    }

    fn emit_coded_toast(&self, key: &str, vars: Option<Value>, sub: Option<&str>, kind: &str, code: Option<String>) {
        let mut obj = serde_json::Map::new();
        obj.insert("key".into(), json!(key));
        obj.insert("text".into(), json!(key));
        obj.insert("kind".into(), json!(kind));
        if let Some(v) = vars {
            if !v.is_null() {
                obj.insert("vars".into(), v);
            }
        }
        if let Some(s) = sub {
            obj.insert("sub".into(), json!(s));
        }
        if let Some(c) = code {
            obj.insert("code".into(), json!(c));
        }
        self.emit("toast", Value::Object(obj));
    }

    /// A short message; `key` is an i18n key the UI translates.
    pub fn toast_key(&self, key: &str, kind: &str) {
        self.emit_toast(key, None, None, kind);
    }

    /// What plays: the network device's or the jam host's state when one
    /// is on, else this player's.
    pub fn player_state(&self) -> Option<PlayerState> {
        crate::jam::player_state(self)
    }

    /// Lightweight playback status check without cloning track metadata.
    pub fn playback_status_str(&self) -> &'static str {
        if let Some(r) = crate::account::remote_player(self) {
            return if r.playing { "playing" } else { "paused" };
        }
        let ps = self.player_state();
        let st = self.st();
        if st.resolving || st.radio_loading {
            return "loading";
        }
        if st.player_stale {
            return if st.current.is_some() { "paused" } else { "idle" };
        }
        match ps.as_ref().map(|s| s.status) {
            Some(glyph_audio::Status::Playing) => "playing",
            Some(glyph_audio::Status::Loading) => "loading",
            Some(glyph_audio::Status::Paused) => "paused",
            Some(glyph_audio::Status::Ended) => "ended",
            _ => if st.current.is_some() && st.restored_pos.is_some() { "paused" } else { "idle" },
        }
    }

    pub fn player_dto(&self) -> dto::Player {
        // Another Glyph app of the account plays: show that one.
        if let Some(r) = crate::account::remote_player(self) {
            let st = self.st();
            return dto::Player {
                status: if r.playing { "playing" } else { "paused" },
                current: r.track.or_else(|| st.current.clone()),
                position: r.position,
                duration: r.duration,
                volume: r.volume,
                muted: false,
                shuffle: r.shuffle,
                repeat: match r.repeat.as_str() {
                    "all" => "all",
                    "one" => "one",
                    _ => "off",
                },
                source: None,
                preview: false,
                error: r.error,
                loop_a: None,
                loop_b: None,
                audio_fx: r.audio_fx,
            };
        }
        let ps = self.player_state();
        let st = self.st();
        let volume = st.muted_volume.unwrap_or_else(|| ps.as_ref().map_or(st.config.player.volume, |s| s.volume));
        let active_ps = (!st.player_stale).then_some(ps.as_ref()).flatten();
        dto::player(dto::PlayerInput {
            state: active_ps,
            current: st.current.as_ref(),
            resolving: st.resolving,
            radio_loading: st.radio_loading,
            muted: st.muted_volume.is_some(),
            volume,
            queue: &st.queue,
            error: st.error.as_ref(),
            loop_marks: st.loop_marks,
            restored_pos: st.restored_pos,
            restored_duration: st.restored_duration,
            resume_at: st.resume_at,
        })
    }

    pub fn queue_dto(&self) -> Value {
        if let Some(q) = crate::account::remote_queue(self) {
            return q;
        }
        let st = self.st();
        dto::queue(&st.queue, st.context.as_ref())
    }

    pub fn library_dto(&self) -> Value {
        let downloads = self.backend().map(|b| b.downloaded_tracks()).unwrap_or_default();
        let mut st = self.st();
        // Albums found for songs before (also in an earlier run, or lost in
        // a sync) show at once instead of being looked up again.
        glyph_core::album_names::fill_library(&mut st.library);
        dto::library(&st.library, &downloads)
    }

    pub fn emit_player(&self) {
        self.emit("player", self.player_dto());
        crate::account::playback_state_changed(self);
    }
    pub fn emit_queue(&self) {
        self.emit("queue", self.queue_dto());
        crate::account::playback_state_changed(self);
    }
    /// Sends the library to the UI: only the parts that changed since the
    /// last event (`{"__patch": {..}}`), the whole library when the UI has none
    /// yet. Opening a list or an artist only moves the sidebar order; before,
    /// every such step sent the whole library (all liked songs and
    /// playlists), which made phones wait on every page.
    pub fn emit_library(&self) {
        self.bump_library_gen();
        // This event has every change so far, a batched one is not needed too.
        *self.library_emit_at.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if self.ui_hidden.load(Ordering::SeqCst) {
            // The page is frozen in the background: one event on return. What
            // it has already (`library_sent`) stays known, so that event only
            // brings the parts that changed while it was away.
            self.library_unsent.store(true, Ordering::SeqCst);
            // The UI may have come back just before the flag was set: then
            // `set_ui_hidden` did not see it and the event goes out here.
            if self.ui_hidden.load(Ordering::SeqCst) || !self.library_unsent.swap(false, Ordering::SeqCst) {
                return;
            }
        }
        let mut sent = self.library_sent.lock().unwrap_or_else(|e| e.into_inner());
        let downloads = self.backend().map(|b| b.downloaded_tracks()).unwrap_or_default();
        let (payload, hashes) = {
            let mut st = self.st();
            glyph_core::album_names::fill_library(&mut st.library);
            dto::library_diff(&st.library, &downloads, sent.as_ref())
        };
        let Some(payload) = payload else {
            *sent = Some(hashes);
            return;
        };
        *sent = Some(hashes);
        self.emit("library", payload);
    }

    /// The UI went to the background (`true`) or came back. While away,
    /// library events wait, periodic LAN discovery pauses, and background loops
    /// slow down to preserve battery.
    pub fn set_ui_hidden(&self, hidden: bool) {
        let prev = self.ui_hidden.swap(hidden, Ordering::SeqCst);
        if prev != hidden {
            crate::jam::set_ui_hidden(hidden);
            self.wake_pump();
            self.ui_notify.notify_waiters();
        }
        if !hidden && self.library_unsent.swap(false, Ordering::SeqCst) {
            self.emit_library();
        }
    }

    pub fn is_ui_hidden(&self) -> bool {
        self.ui_hidden.load(Ordering::Acquire)
    }

    pub fn library_gen(&self) -> u64 {
        self.library_gen.load(Ordering::Acquire)
    }

    pub fn library_notify(&self) -> &tokio::sync::Notify {
        &self.library_notify
    }

    pub async fn wait_library_change(&self) {
        self.library_notify.notified().await;
    }

    pub async fn wait_ui_change(&self) {
        self.ui_notify.notified().await;
    }

    pub fn wake_pump(&self) {
        let _ = self.pump_wake_tx.try_send(());
    }

    fn bump_library_gen(&self) {
        self.library_gen.fetch_add(1, Ordering::AcqRel);
        self.library_notify.notify_waiters();
    }

    /// Incremental activity / listening-time update: persisted via lightweight
    /// `library.activity.json` without rewriting playlists or triggering an
    /// immediate cloud sync round (synced on the next play or periodic sync).
    pub fn activity_changed(&self) {
        let mut due = self.activity_due.lock().unwrap_or_else(|e| e.into_inner());
        // One deadline: later changes join the write that already waits.
        if due.is_none() {
            *due = Some(Instant::now() + ACTIVITY_HOLD);
        }
    }

    /// Like `library_changed_soon`, when only listening changed (recently
    /// played, play and skip counts, statistics, taste signals, list use): it
    /// is saved in the small activity file. Only for changes to parts that
    /// `LibraryActivity` holds and that do not empty one of them.
    pub fn listening_changed_soon(&self) {
        self.bump_library_gen();
        crate::account::library_changed(self);
        self.activity_changed();
        self.emit_library_within(Duration::from_millis(1000));
    }

    /// The UI lost library events (Android, too many waited while away):
    /// send it the whole library.
    pub fn resend_library(&self) {
        self.library_resent();
        self.emit_library();
    }

    /// The UI reloads its whole state (`snapshot`): the next library event
    /// is whole again (a second window or a reloaded page has no parts yet).
    fn library_resent(&self) {
        *self.library_sent.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Library changed: tell the UI now, write the file soon (`pump`).
    pub fn library_changed(&self) {
        self.bump_library_gen();
        crate::account::library_changed(self);
        self.library_dirty.store(true, Ordering::Relaxed);
        self.emit_library();
    }

    /// Like `library_changed`, for small background fixes (album names and
    /// covers found while covers load): many of them in a row send the UI
    /// one library event a second later instead of one per cover.
    pub fn library_changed_soon(&self) {
        self.bump_library_gen();
        crate::account::library_changed(self);
        self.library_dirty.store(true, Ordering::Relaxed);
        self.emit_library_within(Duration::from_millis(1000));
    }

    /// A song of a running batch was saved: every event carries the whole
    /// list of downloads, so the UI gets one every few seconds instead of one
    /// per song. Nothing to write and nothing to sync.
    pub fn emit_library_soon(&self) {
        self.emit_library_within(DOWNLOAD_EVENT_EVERY);
    }

    /// One library event `wait` from now, or earlier if one is due before.
    fn emit_library_within(&self, wait: Duration) {
        let due = Instant::now() + wait;
        let mut at = self.library_emit_at.lock().unwrap_or_else(|e| e.into_inner());
        if at.is_none_or(|t| due < t) {
            *at = Some(due);
        }
    }

    /// Sends a batched library event once it is due (called by the pump).
    pub(super) fn flush_library_soon(&self) {
        let due = {
            let mut at = self.library_emit_at.lock().unwrap_or_else(|e| e.into_inner());
            match *at {
                Some(t) if Instant::now() >= t => { *at = None; true }
                _ => false,
            }
        };
        if due {
            self.emit_library();
        }
    }

    pub fn config_changed(&self) {
        self.config_dirty.store(true, Ordering::Relaxed);
        let cfg = serde_json::to_value(&self.st().config).unwrap_or(Value::Null);
        self.emit("config", cfg);
        crate::account::config_changed(self);
    }

    pub fn snapshot(&self) -> Value {
        self.library_resent();
        let (config, first_run) = {
            let st = self.st();
            (serde_json::to_value(&st.config).unwrap_or(Value::Null), st.first_run)
        };
        json!({
            "config": config,
            "library": self.library_dto(),
            "queue": self.queue_dto(),
            "player": self.player_dto(),
            "backend": self.backend_state.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            "account": crate::account::account_json(self),
            "version": env!("CARGO_PKG_VERSION"),
            "platform": std::env::consts::OS,
            "first_run": first_run,
            "output_devices": PlayerController::output_devices(),
            "update": crate::system::current_update(),
        })
    }

    /// What can be behind after the UI was in the background: the player
    /// and the queue (light, unlike `snapshot`).
    pub fn resume_state(&self) -> Value {
        json!({ "player": self.player_dto(), "queue": self.queue_dto() })
    }

    /// A toast with values in it.
    pub fn toast_vars(&self, key: &str, vars: Value, kind: &str) {
        self.emit_toast(key, Some(vars), None, kind);
    }

    /// A toast "Title · sub" (sub is shown as it is).
    pub fn toast_sub(&self, key: &str, sub: &str, kind: &str) {
        self.emit_toast(key, None, Some(sub), kind);
    }

    /// Keep the cause in the error history even when the queue advances.
    /// The song title is metadata and must never be classified as an error.
    pub(super) fn toast_skipped(&self, title: &str, detail: Option<&str>) {
        // A resolve with no candidate has no error string of its own.
        let code = toast_code_for("toast.skipped", Some(detail.unwrap_or(glyph_errors::codes::GX_SRC_001)));
        self.emit_coded_toast("toast.skipped", None, Some(title), "info", code);
    }
}

/// Maps an error toast i18n key + optional error detail to a canonical `GX-*` code.
/// If `detail` already carries a `GX-*` code (such as from a `ServerError`), that code wins.
fn toast_code_for(key: &str, detail: Option<&str>) -> Option<String> {
    use glyph_errors::codes;
    if let Some(d) = detail {
        if let Some(found) = glyph_errors::extract_code(d) {
            return Some(found);
        }
    }
    let fallback: &'static str = match key {
        "toast.player_error" => codes::GX_PLAY_012,
        "toast.player_not_ready" => codes::GX_PLAY_008,
        "toast.skipped" => codes::GX_PLAY_013,
        "toast.explicit_blocked" => codes::GX_PLAY_014,
        "offline.unavailable" => codes::GX_PLAY_015,
        "toast.queue_end" => codes::GX_PLAY_023,
        "toast.no_source" => codes::GX_SRC_001,
        "toast.not_on_youtube" => codes::GX_SRC_002,
        "toast.youtube_failed" => codes::GX_SRC_003,
        "toast.server_song_down" => codes::GX_SRV_009,
        "toast.resolve_error" => codes::GX_SRC_004,
        "toast.radio_error" => codes::GX_SRC_014,
        "toast.radio_empty" => codes::GX_SRC_015,
        "toast.voice_not_found" => codes::GX_SRC_020,
        "toast.playlist_limit" => codes::GX_LIB_003,
        "toast.cover_error" => codes::GX_LIB_007,
        "toast.share_link_failed" => codes::GX_LIB_008,
        "toast.share_empty" => codes::GX_LIB_009,
        "status.library_offline" => codes::GX_LIB_011,
        "import.busy" => codes::GX_IMP_006,
        "import.empty" => codes::GX_IMP_007,
        "import.failed" | "toast.import_error" | "toast.import_failed" => codes::GX_IMP_004,
        "toast.import_none" => codes::GX_IMP_011,
        "share_in.failed" => codes::GX_IMP_013,
        "migrate.error.resume" | "migrate.error.busy" | "migrate.error.choose" | "migrate.error.pick" => codes::GX_IMP_014,
        "privacy.event.bad_salt" => codes::GX_SYNC_008,
        "jam.err.ended" => codes::GX_JAM_003,
        "jam.err.full" => codes::GX_JAM_004,
        "jam.err.removed" => codes::GX_JAM_005,
        "jam.err.denied" => codes::GX_JAM_006,
        "jam.err.own" => codes::GX_JAM_008,
        "jam.err.server" => codes::GX_JAM_002,
        "jam.not_allowed" => codes::GX_JAM_014,
        "jam.sign_in" => codes::GX_AUTH_001,
        "toast.device_unsupported" => codes::GX_DEV_005,
        "toast.device_failed" => codes::GX_DEV_006,
        "toast.mpd_unsupported" => codes::GX_DEV_011,
        "toast.dl_failed" => codes::GX_DL_001,
        "offline.download_online" => codes::GX_DL_002,
        "toast.dl_unready" => codes::GX_DL_003,
        "toast.dl_already" => codes::GX_DL_004,
        "toast.dl_none" | "toast.dl_unavailable" => codes::GX_DL_005,
        "toast.dl_dir_busy" => codes::GX_DL_009,
        "toast.dl_dir_failed" => codes::GX_DL_010,
        "toast.dl_broken_retry" | "toast.dl_broken_removed" => codes::GX_DL_011,
        "plugins.err.offline" => codes::GX_PLG_001,
        "plugins.stopped_toast" => codes::GX_PLG_007,
        "plugins.setup.save_failed" => codes::GX_PLG_012,
        "plugins.pin_icon.failed" => codes::GX_PLG_013,
        "toast.no_internet" => codes::GX_NET_001,
        "toast.server_out.offline" | "status.backend_offline" => codes::GX_NET_002,
        "status.incompatible" => codes::GX_NET_006,
        "toast.server_out.limit" => codes::GX_NET_007,
        "toast.config_error" => codes::GX_CFG_002,
        "toast.eq_no_code" => codes::GX_CFG_004,
        "toast.no_link" => codes::GX_CFG_007,
        "open.file_unreadable" => codes::GX_FS_004,
        _ if key.starts_with("privacy.event.") => codes::GX_SYNC_007,
        _ => return None,
    };
    if let Some(d) = detail {
        return Some(glyph_core::errors::classify_message(d, fallback).to_string());
    }
    Some(fallback.to_string())
}

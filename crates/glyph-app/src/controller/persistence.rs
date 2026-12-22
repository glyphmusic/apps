//! Playback session restoration and coalesced writes of application state.

use super::Core;
use glyph_core::{Config, Library};
use glyph_errors::codes;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub(super) enum SaveJob {
    Library(Box<Library>),
    Activity(std::path::PathBuf, glyph_core::library::LibraryActivity),
    Config(Box<Config>),
    Playback(std::path::PathBuf, Box<glyph_core::PlaybackSession>),
    PlaybackPos(std::path::PathBuf, glyph_core::PlaybackPosition),
    Flush(flume::Sender<()>),
}

fn save_failed(host: &dyn crate::host::Host, err: anyhow::Error, fallback: &'static str) {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};

    let code = glyph_core::errors::classify(&err, fallback);
    tracing::warn!(%code, %fallback, error = %err, "save failed");
    // A full drive can affect every autosave at once, including position updates.
    static LAST: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.get(&code).is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
        return;
    }
    last.insert(code.clone(), Instant::now());
    drop(last);
    let key = glyph_errors::lookup(fallback).map(|spec| spec.i18n_key);
    host.emit("glyph://toast", serde_json::json!({ "kind": "warn", "text": "", "key": key, "code": code }));
}

pub(super) fn spawn_saver(host: std::sync::Arc<dyn crate::host::Host>) -> flume::Sender<SaveJob> {
    let (tx, rx) = flume::unbounded::<SaveJob>();
    let _ = std::thread::Builder::new().name("glyph-save".into()).spawn(move || {
        while let Ok(first) = rx.recv() {
            let mut library: Option<Box<Library>> = None;
            let mut activity: Option<(std::path::PathBuf, glyph_core::library::LibraryActivity)> = None;
            let mut config: Option<Box<Config>> = None;
            let mut playback: Option<(std::path::PathBuf, Box<glyph_core::PlaybackSession>)> = None;
            let mut playback_pos: Option<(std::path::PathBuf, glyph_core::PlaybackPosition)> = None;
            let mut flushes: Vec<flume::Sender<()>> = Vec::new();
            let mut absorb = |job: SaveJob| match job {
                SaveJob::Library(l) => {
                    // It holds what an earlier activity write of this library has.
                    let path = l.storage_path.0.clone().unwrap_or_else(Library::path);
                    if activity.as_ref().is_some_and(|(p, _)| *p == path) {
                        activity = None;
                    }
                    library = Some(l);
                }
                // Newer than a library that waits here too: written after it.
                SaveJob::Activity(p, a) => activity = Some((p, a)),
                SaveJob::Config(c) => config = Some(c),
                SaveJob::Playback(p, s) => {
                    playback = Some((p, s));
                    playback_pos = None;
                }
                SaveJob::PlaybackPos(p, pos) => {
                    if playback.is_none() {
                        playback_pos = Some((p, pos));
                    }
                }
                SaveJob::Flush(done) => flushes.push(done),
            };
            absorb(first);
            while let Ok(job) = rx.try_recv() {
                absorb(job);
            }
            if let Some(lib) = library {
                if let Err(e) = lib.save() {
                    save_failed(host.as_ref(), e, codes::GX_LIB_002);
                }
            }
            // After the library: a full save removes the activity file.
            if let Some((path, act)) = activity {
                if let Err(e) = act.save_to(&Library::activity_path_for(&path)) {
                    save_failed(host.as_ref(), e, codes::GX_LIB_002);
                }
            }
            if let Some(cfg) = config {
                if let Err(e) = cfg.save() {
                    save_failed(host.as_ref(), e, codes::GX_CFG_002);
                }
            }
            if let Some((path, snap)) = playback {
                if let Err(e) = snap.save_to(&path) {
                    save_failed(host.as_ref(), e, codes::GX_CFG_009);
                }
            } else if let Some((path, pos)) = playback_pos {
                if let Err(e) = pos.save_to(&path) {
                    save_failed(host.as_ref(), e, codes::GX_CFG_009);
                }
            }
            for done in flushes {
                let _ = done.send(());
            }
        }
    });
    tx
}

impl Core {
    fn can_persist_playback(&self) -> bool {
        !crate::account::controlling(self) && !crate::jam::is_guest()
    }

    pub fn playback_changed(&self) {
        if self.can_persist_playback() {
            self.playback_dirty.store(true, Ordering::Relaxed);
        }
        crate::account::playback_state_changed(self);
    }

    pub fn playback_pos_changed(&self) {
        if self.can_persist_playback() && self.st().current.is_some() {
            self.playback_pos_dirty.store(true, Ordering::Relaxed);
        }
    }

    fn playback_session_snapshot(&self) -> Option<(std::path::PathBuf, glyph_core::PlaybackSession)> {
        if !self.can_persist_playback() {
            return None;
        }
        let ps = self.player_state();
        let st = self.st();
        let ps = if st.player_stale { None } else { ps };
        let path = st.library.storage_path.0.clone().unwrap_or_else(Library::path);
        let current = st.current.clone();
        let (position_ms, duration_ms, activity_recorded) = if current.is_some() {
            let ended = ps.as_ref().is_some_and(|s| s.status == glyph_audio::Status::Ended);
            let mut pos_ms = if st.resolving {
                st.resume_at.map_or(0, |d| d.as_millis() as u64)
            } else if let Some(pos) = st.restored_pos {
                pos.as_millis() as u64
            } else {
                ps.as_ref().map_or(0, |s| s.position.as_millis() as u64)
            };
            let dur_ms = ps
                .as_ref()
                .and_then(|s| s.duration)
                .or(st.restored_duration)
                .map(|d| d.as_millis() as u64)
                .or_else(|| current.as_ref().and_then(|t| t.duration_ms));
            if ended || dur_ms.is_some_and(|d| d > 0 && pos_ms >= d.saturating_sub(2_000)) {
                pos_ms = 0;
            }
            (pos_ms, dur_ms, st.listen_counted)
        } else {
            (0, None, false)
        };
        let sess = glyph_core::PlaybackSession {
            current,
            position_ms,
            duration_ms,
            seq: st.playback_seq,
            activity_recorded,
            queue: st.queue.snapshot(),
            playing_from: st.playing_from.clone(),
            queue_from: st.context.clone(),
            recent_artist_ctx: st.recent_artist_ctx.clone(),
            saved_at: glyph_core::paths::now_unix(),
        };
        Some((path, sess))
    }

    fn playback_position_snapshot(&self) -> Option<(std::path::PathBuf, glyph_core::PlaybackPosition)> {
        if !self.can_persist_playback() {
            return None;
        }
        let ps = self.player_state();
        let st = self.st();
        let ps = if st.player_stale { None } else { ps };
        let track = st.current.as_ref()?;
        let path = st.library.storage_path.0.clone().unwrap_or_else(Library::path);
        let ended = ps.as_ref().is_some_and(|s| s.status == glyph_audio::Status::Ended);
        let mut pos_ms = if st.resolving {
            st.resume_at.map_or(0, |d| d.as_millis() as u64)
        } else if let Some(pos) = st.restored_pos {
            pos.as_millis() as u64
        } else {
            ps.as_ref().map_or(0, |s| s.position.as_millis() as u64)
        };
        let dur_ms = ps
            .as_ref()
            .and_then(|s| s.duration)
            .or(st.restored_duration)
            .map(|d| d.as_millis() as u64)
            .or(track.duration_ms);
        if ended || dur_ms.is_some_and(|d| d > 0 && pos_ms >= d.saturating_sub(2_000)) {
            pos_ms = 0;
        }
        Some((
            path,
            glyph_core::PlaybackPosition {
                track_key: glyph_core::dedupe::track_key(track),
                seq: st.playback_seq,
                position_ms: pos_ms,
                duration_ms: dur_ms,
                activity_recorded: st.listen_counted,
            },
        ))
    }

    pub fn restore_playback_session(&self, session: Option<glyph_core::PlaybackSession>) {
        let Some(sess) = session else { return };
        if sess.is_empty() {
            return;
        }
        let mut restored_queue = glyph_core::Queue::new();
        restored_queue.restore(sess.queue);
        let Some(track) = sess.current.or_else(|| restored_queue.current().cloned()) else {
            return;
        };
        let dur_ms = sess.duration_ms.or(track.duration_ms);
        let pos_ms = if dur_ms.is_some_and(|d| d > 0 && sess.position_ms >= d.saturating_sub(2_000)) {
            0
        } else {
            sess.position_ms
        };
        let seq = {
            let mut st = self.st();
            if st.current.is_some() {
                return;
            }
            let recent = Self::recent_keys(&st);
            st.queue = restored_queue;
            st.queue.set_recent(recent);
            st.playback_seq = sess.seq.max(1);
            st.current = Some(track);
            st.context = sess.queue_from;
            st.playing_from = sess.playing_from;
            st.recent_artist_ctx = sess.recent_artist_ctx;
            st.listen_counted = sess.activity_recorded;
            st.restored_pos = Some(Duration::from_millis(pos_ms));
            st.restored_duration = dur_ms.map(Duration::from_millis);
            st.resume_at = None;
            st.hold_play = false;
            st.resolving = false;
            st.playback_seq
        };
        *self.playback_pos_saved.lock().unwrap_or_else(|e| e.into_inner()) = Some((seq, pos_ms));
    }

    pub fn save_playback_now(&self) {
        self.playback_dirty.store(false, Ordering::Relaxed);
        self.playback_pos_dirty.store(false, Ordering::Relaxed);
        if let Some((path, snap)) = self.playback_session_snapshot() {
            if snap.current.is_some() {
                *self.playback_pos_saved.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((snap.seq, snap.position_ms));
            }
            if let Err(e) = snap.save_to(&path) {
                save_failed(self.host.as_ref(), e, codes::GX_CFG_009);
            }
        }
    }

    pub fn save_all_now(&self) {
        crate::discover::flush_stats(self);
        self.save_if_dirty();
        self.save_playback_now();
        let (tx, rx) = flume::bounded(1);
        if self.save_tx.send(SaveJob::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(5));
        }
    }

    /// Writes everything that changed, listening activity included.
    pub fn save_if_dirty(&self) {
        self.save_changes(true);
    }

    /// The regular save of the pump: like `save_if_dirty`, but while a song
    /// plays listening activity waits for its deadline, so several changes
    /// become one write. Once playback pauses or stops it is written at once.
    pub fn save_due(&self) {
        let due = *self.activity_due.lock().unwrap_or_else(|e| e.into_inner());
        let wait = due.is_some_and(|t| Instant::now() < t) && matches!(self.playback_status_str(), "playing" | "loading");
        self.save_changes(!wait);
    }

    fn save_changes(&self, activity: bool) {
        if self.library_dirty.swap(false, Ordering::Relaxed) {
            *self.activity_due.lock().unwrap_or_else(|e| e.into_inner()) = None;
            let lib = {
                let mut st = self.st();
                st.library.checkpoint_playlists();
                st.library.clone()
            };
            let _ = self.save_tx.send(SaveJob::Library(Box::new(lib)));
        } else if activity && self.activity_due.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
            let (path, act) = {
                let st = self.st();
                let path = st.library.storage_path.0.clone().unwrap_or_else(Library::path);
                (path, st.library.activity_snapshot())
            };
            let _ = self.save_tx.send(SaveJob::Activity(path, act));
        }
        if self.config_dirty.swap(false, Ordering::Relaxed) {
            let cfg = self.st().config.clone();
            let _ = self.save_tx.send(SaveJob::Config(Box::new(cfg)));
        }
        if self.playback_dirty.swap(false, Ordering::Relaxed) {
            self.playback_pos_dirty.store(false, Ordering::Relaxed);
            if let Some((path, snap)) = self.playback_session_snapshot() {
                if snap.current.is_some() {
                    *self.playback_pos_saved.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some((snap.seq, snap.position_ms));
                }
                let _ = self.save_tx.send(SaveJob::Playback(path, Box::new(snap)));
            }
        } else if self.playback_pos_dirty.swap(false, Ordering::Relaxed) {
            if let Some((path, pos)) = self.playback_position_snapshot() {
                *self.playback_pos_saved.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some((pos.seq, pos.position_ms));
                let _ = self.save_tx.send(SaveJob::PlaybackPos(path, pos));
            }
        }
    }
}

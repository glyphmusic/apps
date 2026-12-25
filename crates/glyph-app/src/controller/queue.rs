//! Queue edits and gapless preloading of the upcoming track.

use super::Core;
use crate::dto;
use glyph_protocol::Track;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Longest a preload waits for the next song's spatial check.
const SPATIAL_PRELOAD_WAIT: Duration = Duration::from_secs(10);

pub(super) struct Undo {
    token: u32,
    scope: Option<std::path::PathBuf>,
    playback_seq: u64,
    queue: glyph_core::Queue,
    context: Option<String>,
}

impl Core {
    pub fn queue_add(&self, tracks: Vec<Track>, next: bool) {
        if crate::account::controlling(self) {
            let tracks: Vec<Track> = tracks.into_iter().take(100).collect();
            if !tracks.is_empty() {
                crate::account::control(self, glyph_protocol::playback::Command::QueueAdd { tracks, next });
            }
            return;
        }
        // Offline: only saved songs; hidden explicit songs never join.
        let mut blocked = false;
        let tracks: Vec<Track> = tracks
            .into_iter()
            .filter(|t| {
                // In someone else's jam the songs are asked for, not queued here.
                if crate::jam::route_request(self, t, false) {
                    return false;
                }
                if self.playable(t) {
                    return true;
                }
                blocked = true;
                false
            })
            .collect();
        if blocked {
            let key = if crate::storage::is_offline_for_good() { "offline.unavailable" } else { "toast.explicit_blocked" };
            self.toast_key(key, "info");
        }
        if tracks.is_empty() {
            return;
        }
        {
            let mut st = self.st();
            if st.config.taste.enabled && !crate::private::active() {
                let now_s = glyph_core::paths::now_unix();
                for t in tracks.iter().take(5) {
                    st.library.taste.record_intent_action(
                        t,
                        glyph_core::taste::IntentAction::Queued,
                        glyph_core::taste::SessionEventContext::Explicit,
                        now_s,
                    );
                }
            }
            crate::discover::protect_manual(self, &tracks);
            if next {
                for t in tracks.into_iter().rev() {
                    st.queue.play_next(t);
                }
            } else {
                for t in tracks {
                    st.queue.push(t);
                }
            }
        }
        self.queue_changed();
        self.emit_queue();
    }

    pub fn queue_remove(&self, ui_index: usize) {
        if crate::account::controlling(self) {
            if let Some(index) = crate::account::remote_upcoming_index(self, ui_index) {
                crate::account::control(self, glyph_protocol::playback::Command::QueueRemove { index });
            }
            return;
        }
        if crate::jam::route_queue_edit(self, Some(ui_index)) {
            return;
        }
        let idx = {
            let st = self.st();
            dto::upcoming_index(&st.queue, ui_index)
        };
        if let Some(i) = idx {
            self.queue_remove_upcoming(i);
        }
    }

    pub fn queue_remove_upcoming(&self, index: usize) {
        let mut recorded = false;
        {
            let mut st = self.st();
            if st.config.taste.is_server_mode() && index >= st.queue.manual_len() {
                if let Some(place) = crate::taste::queue_place(&st) {
                    if let Some(track) = st.queue.upcoming().get(index).copied().cloned() {
                        recorded = true;
                        st.library.taste.record_misfit(&track, &place, glyph_protocol::taste::MisfitKind::Removed, glyph_core::paths::now_unix());
                    }
                }
            }
            st.queue.remove(index);
        }
        if recorded {
            self.library_changed_soon();
        }
        self.queue_changed();
        self.emit_queue();
    }

    pub fn queue_move(&self, from: usize, to: usize) {
        if crate::account::controlling(self) {
            if let (Some(f), Some(t)) = (
                crate::account::remote_upcoming_index(self, from),
                crate::account::remote_upcoming_index(self, to),
            ) {
                crate::account::control(self, glyph_protocol::playback::Command::QueueMove { from: f, to: t });
            }
            return;
        }
        if crate::jam::route_queue_edit(self, None) {
            return;
        }
        let pair = {
            let st = self.st();
            dto::upcoming_index(&st.queue, from).zip(dto::upcoming_index(&st.queue, to))
        };
        if let Some((f, t)) = pair {
            self.queue_move_upcoming(f, t);
        }
    }

    pub fn queue_move_upcoming(&self, from: usize, to: usize) {
        {
            let mut st = self.st();
            st.queue.move_item(from, to);
        }
        self.queue_changed();
        self.emit_queue();
    }

    pub fn queue_jump(self: &Arc<Self>, ui_index: usize) {
        if crate::account::controlling(self) {
            if let Some(index) = crate::account::remote_upcoming_index(self, ui_index) {
                crate::account::control(self, glyph_protocol::playback::Command::QueueJump { index });
            }
            return;
        }
        let upcoming = {
            let st = self.st();
            dto::upcoming_index(&st.queue, ui_index).and_then(|i| st.queue.upcoming().get(i).map(|t| (*t).clone()))
        };
        if let Some(t) = &upcoming {
            if self.blocked_offline(t) {
                return;
            }
        }
        if crate::jam::route_queue_jump(self, ui_index) {
            return;
        }
        let idx = {
            let st = self.st();
            dto::upcoming_index(&st.queue, ui_index)
        };
        if let Some(i) = idx {
            self.queue_jump_upcoming(i);
        }
    }

    pub fn queue_jump_upcoming(self: &Arc<Self>, index: usize) {
        let upcoming = {
            let st = self.st();
            st.queue.upcoming().get(index).map(|t| (*t).clone())
        };
        if let Some(t) = &upcoming {
            if self.blocked_offline(t) {
                return;
            }
        }
        let t = {
            let mut st = self.st();
            st.queue.jump_to_upcoming(index).cloned()
        };
        if let Some(t) = t {
            self.play_track(t);
        }
    }

    pub fn queue_clear(&self) {
        self.clear_upcoming(false);
    }

    pub fn clear_upcoming(&self, allow_undo: bool) -> Option<u32> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static TOKEN: AtomicU32 = AtomicU32::new(1);
        if crate::account::control(self, glyph_protocol::playback::Command::QueueClear) {
            return None;
        }
        if crate::jam::route_queue_edit(self, None) {
            return None;
        }
        let token = allow_undo.then(|| TOKEN.fetch_add(1, Ordering::Relaxed));
        {
            let mut st = self.st();
            if st.queue.upcoming_len() == 0 {
                return None;
            }
            st.queue_undo = token.map(|token| Undo {
                token,
                scope: st.library.storage_path.0.clone(),
                playback_seq: st.playback_seq,
                queue: st.queue.clone(),
                context: st.context.clone(),
            });
            st.queue.clear_upcoming();
        }
        crate::discover::cancel_drift_refill(self);
        if let Some(token) = token {
            let weak = self.this.clone();
            crate::rt::spawn(async move {
                tokio::time::sleep(Duration::from_secs(20)).await;
                if let Some(core) = weak.upgrade() {
                    let mut st = core.st();
                    if st.queue_undo.as_ref().is_some_and(|u| u.token == token) {
                        st.queue_undo = None;
                    }
                }
            });
        }
        self.queue_changed();
        self.emit_queue();
        token
    }

    pub fn queue_undo(&self, token: u32) -> bool {
        if crate::jam::is_guest() || crate::account::controlling(self) {
            return false;
        }
        {
            let mut st = self.st();
            let Some(u) = &st.queue_undo else { return false };
            if u.token != token || u.scope != st.library.storage_path.0
                || st.playback_seq != u.playback_seq || st.queue.upcoming_len() != 0
                || st.context != u.context || st.queue.current() != u.queue.current()
                || st.queue.shuffle() != u.queue.shuffle() || st.queue.repeat() != u.queue.repeat()
                || st.queue.shuffle_mode() != u.queue.shuffle_mode() {
                return false;
            }
            st.queue = st.queue_undo.take().unwrap().queue;
        }
        self.queue_changed();
        self.emit_queue();
        true
    }

    // ---- gapless ----

    /// Looks up the next song while this one plays and hands it to the
    /// player, so it starts without a gap (from `src/app/playback.rs`).
    pub fn preload_next(self: &Arc<Self>) {
        // Sleep timer "end of this song": the next one must not start on its own.
        // MPD and network devices get the next song when this one ends; at
        // another Glyph app of the account nothing plays here.
        if crate::discover::sleep_blocks_preload(self) || crate::jam::remote_on() || crate::account::controlling(self) {
            return;
        }
        let Some(backend) = self.backend() else { return };
        let (cur, next) = {
            let st = self.st();
            let Some(cur) = st.current.as_ref().map(glyph_core::dedupe::track_key) else { return };
            let Some(next) = st.queue.peek_next().cloned() else { return };
            if st.resolving {
                return;
            }
            (cur, next)
        };
        if !self.playable(&next) {
            return;
        }
        let want = glyph_core::dedupe::track_key(&next);
        let attempt = Instant::now();
        {
            let mut st = self.st();
            if st.preloaded.as_ref().is_some_and(|(k, _)| k == &want) {
                return;
            }
            if st.preload_attempt.as_ref().is_some_and(|(c, n, at)| c == &cur && n == &want && at.elapsed() < Duration::from_secs(10)) {
                return;
            }
            st.preload_attempt = Some((cur.clone(), want.clone(), attempt));
        }
        let core = self.clone();
        crate::rt::spawn(async move {
            // With spatial audio on, the preloaded source must already be the
            // 5.1 version when there is one: check the song first (briefly).
            if core.st().config.audio.channels == glyph_core::config::ChannelMode::Spatial {
                let _ = tokio::time::timeout(SPATIAL_PRELOAD_WAIT, crate::system::spatial_ensure(&core, &next)).await;
            }
            let Ok(Some(res)) = backend.resolve(&next).await else { return };
            let ok = core.playable(&next);
            let mut st = core.st();
            // Another song started or the queue changed meanwhile.
            let now_cur = st.current.as_ref().map(glyph_core::dedupe::track_key);
            let now_next = st.queue.peek_next().map(glyph_core::dedupe::track_key);
            if now_cur.as_deref() != Some(cur.as_str())
                || now_next.as_deref() != Some(want.as_str())
                || !ok
                || st.preload_attempt.as_ref().map(|(_, _, at)| *at) != Some(attempt)
            {
                return;
            }
            st.preloaded = Some((want, res.track.clone()));
            drop(st);
            if let Some(p) = &core.player {
                p.preload_next(res.track, res.source);
            }
        });
    }

    /// The audio engine dropped a preloaded track after an error: clear `preloaded` so it can retry.
    pub fn on_preload_failed(&self) {
        self.st().preloaded = None;
    }

    /// After a queue edit: a preloaded song that is no longer next must not
    /// start after the current one.
    pub fn queue_changed(&self) {
        let stale = {
            let mut st = self.st();
            let next = st.queue.peek_next().map(glyph_core::dedupe::track_key);
            let stale = st.preloaded.as_ref().is_some_and(|(k, _)| next.as_deref() != Some(k.as_str()));
            if stale {
                st.preloaded = None;
            }
            stale
        };
        if stale {
            if let Some(p) = &self.player {
                p.drop_next();
            }
        }
        self.playback_changed();
        if let Some(core) = self.this.upgrade() {
            core.schedule_queue_availability_check();
        }
    }
}

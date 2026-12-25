//! Track navigation, transport controls, volume and playback modes.

use super::{shuffle_mode, Core};
use crate::dto;
use glyph_protocol::Track;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

/// Played this long, "previous" restarts the song instead of going back.
const RESTART_AFTER: Duration = Duration::from_secs(3);

impl Core {
    pub fn next(self: &Arc<Self>, auto: bool) {
        if !auto && crate::account::control(self, glyph_protocol::playback::Command::Next) {
            return;
        }
        // Another Glyph app plays: only it advances its queue.
        if auto && crate::account::controlling(self) {
            return;
        }
        if crate::jam::route_next(self, auto) {
            return;
        }
        let ps_now = self.player_state();
        let playing_track = ps_now
            .as_ref()
            .filter(|s| !matches!(s.status, glyph_audio::Status::Ended | glyph_audio::Status::Idle))
            .and_then(|s| s.track.clone());
        let offline = crate::storage::is_offline();
        let relaxed = crate::account::controlling(self) || crate::jam::remote_on();
        let mut offline_blocked: Option<Track> = None;
        let did_skip;
        let did_manual_leave;
        let mut skipped: Option<Track> = None;
        // In a jam only the songs this person added count (jam -> st).
        let cur = self.st().current.clone();
        let counts = cur.as_ref().is_none_or(|t| crate::jam::picked_by_me(t) && crate::private::counts(t));
        let (next, preloaded) = {
            let mut st = self.st();
            let active_ps = (!st.player_stale).then_some(ps_now.as_ref()).flatten();
            let eff_pos_ms = active_ps
                .map(|s| s.position.as_millis() as u64)
                .or_else(|| st.restored_pos.map(|d| d.as_millis() as u64))
                .unwrap_or(0);
            let eff_dur_ms = active_ps
                .and_then(|s| s.duration)
                .or(st.restored_duration)
                .map(|d| d.as_millis() as u64);
            let has_active = active_ps.is_some() || (st.player_stale && st.resolving);
            did_skip = !auto && has_active && eff_pos_ms < 30_000;
            did_manual_leave = !auto && has_active;
            if did_skip {
                if let Some(cur) = st.current.clone() {
                    if counts {
                        st.library.record_skip(&cur);
                    }
                    skipped = Some(cur);
                }
            }
            if counts && did_manual_leave && st.config.taste.enabled && !st.outcome_recorded {
                if let Some(cur) = st.current.clone() {
                    let hour = glyph_core::taste::local_hour();
                    let is_weekend = glyph_core::taste::local_is_weekend();
                    let now_s = glyph_core::paths::now_unix();
                    let ctx = crate::taste::play_context_from_state(
                        st.playing_from.as_ref(),
                        st.context.as_deref(),
                        st.queue.current_is_manual(),
                    );
                    st.library.taste.record_playback_outcome_ctx(
                        &cur,
                        eff_pos_ms,
                        eff_dur_ms,
                        true,
                        false,
                        ctx,
                        hour,
                        is_weekend,
                        now_s,
                    );
                    // Skipped in its first seconds while playing from something
                    // Glyph made: maybe it does not fit there.
                    if let Some(place) = st.current_place.clone().filter(|_| st.config.taste.is_server_mode()) {
                        st.library.taste.record_misfit_skip(&cur, eff_pos_ms, eff_dur_ms, &place, now_s);
                    }
                    st.outcome_recorded = true;
                }
            }
            let preloaded = st.preloaded.take();
            let preloaded_playing = auto
                && preloaded.as_ref().is_some_and(|(k, r)| {
                    st.queue.peek_next().is_some_and(|n| glyph_core::dedupe::track_key(n) == *k)
                        && playing_track.as_ref().is_some_and(|p| p.id == r.id && p.source == r.source)
                });
            let mut next = None;
            if offline && !relaxed && !preloaded_playing {
                let hide = st.config.audio.hide_explicit;
                let ok = |t: &Track| !(t.maybe_explicit() && hide) && crate::storage::available_offline(self, t);
                let repeat = st.queue.repeat();
                let has_offline = if auto && repeat == glyph_core::RepeatMode::One {
                    st.queue.current().is_some_and(ok)
                } else {
                    st.queue.upcoming().into_iter().any(ok)
                        || (repeat == glyph_core::RepeatMode::All
                            && (st.queue.history().into_iter().any(ok) || st.queue.current().is_some_and(ok)))
                };
                if has_offline {
                    let mut cand = if auto { st.queue.next().cloned() } else { st.queue.skip_next().cloned() };
                    let limit = st.queue.upcoming().len() + 1;
                    for _ in 0..limit {
                        if !cand.as_ref().is_some_and(|t| !ok(t)) {
                            break;
                        }
                        cand = st.queue.skip_next().cloned();
                    }
                    if cand.as_ref().is_some_and(&ok) {
                        next = cand;
                    }
                } else if !crate::storage::is_offline_for_good() {
                    // Only a network switch so far: go on as usual, starting
                    // the song waits for the network.
                    next = if auto { st.queue.next().cloned() } else { st.queue.skip_next().cloned() };
                } else {
                    // Keep the rest of the queue intact instead of skipping over all online songs.
                    offline_blocked = if auto { st.queue.next().cloned() } else { st.queue.skip_next().cloned() };
                    if let Some(ref blocked) = offline_blocked {
                        st.preloaded = None;
                        st.preload_attempt = None;
                        st.resolving = false;
                        st.radio_loading = false;
                        st.player_stale = true;
                        st.error = Some("offline".into());
                        st.hold_play = false;
                        st.resume_at = None;
                        st.restored_pos = None;
                        st.restored_duration = None;
                        st.playback_seq += 1;
                        st.current = Some(blocked.clone());
                    }
                }
            } else {
                next = if auto { st.queue.next().cloned() } else { st.queue.skip_next().cloned() };
            }
            (next, preloaded)
        };
        if offline_blocked.is_some() {
            if did_skip {
                crate::discover::on_skip(self, skipped.as_ref());
                self.library_changed();
            }
            if let Some(p) = &self.player {
                p.stop();
            }
            *self.playback_pos_saved.lock().unwrap_or_else(|e| e.into_inner()) = None;
            self.playback_changed();
            self.toast_key("offline.unavailable", "info");
            self.emit_queue();
            self.emit_player();
            return;
        }
        if did_skip {
            crate::discover::on_skip(self, skipped.as_ref());
            self.listening_changed_soon();
        } else if did_manual_leave {
            self.listening_changed_soon();
        }
        match next {
            Some(t) => {
                // Ended on its own and the player already runs the preloaded
                // next song: follow it instead of loading it again. A player
                // that ended without taking the next song still names the old
                // one, which on repeat one is this very song: load it.
                let playing = self
                    .player_state()
                    .filter(|s| !matches!(s.status, glyph_audio::Status::Ended | glyph_audio::Status::Idle))
                    .and_then(|s| s.track);
                let adopted = preloaded
                    .filter(|(k, r)| {
                        auto && *k == glyph_core::dedupe::track_key(&t)
                            && playing.as_ref().is_some_and(|p| p.id == r.id && p.source == r.source)
                    })
                    .map(|(_, r)| r);
                self.start_track_with(t, adopted);
            }
            None => {
                // A single song may only have radio recommendations up next.
                let handled = crate::discover::on_queue_end(self, auto);
                if auto && !handled {
                    self.toast_key("toast.queue_end", "info");
                }
                self.emit_queue();
                self.emit_player();
            }
        }
    }

    pub fn previous(self: &Arc<Self>) {
        if crate::account::control(self, glyph_protocol::playback::Command::Previous) {
            return;
        }
        if crate::jam::route_previous(self) {
            return;
        }
        let pos_s = self.player_dto().position;
        if Duration::from_secs_f64(pos_s) > RESTART_AFTER {
            if pos_s >= 15.0 {
                let now_s = glyph_core::paths::now_unix();
                let mut st = self.st();
                if st.config.taste.enabled && now_s.saturating_sub(st.last_replay_s) >= 15 {
                    if let Some(cur) = st.current.clone() {
                        let ctx = crate::taste::play_context_from_state(
                            st.playing_from.as_ref(),
                            st.context.as_deref(),
                            st.queue.current_is_manual(),
                        );
                        st.library.taste.record_intent_action(
                            &cur,
                            glyph_core::taste::IntentAction::Replayed,
                            ctx,
                            now_s,
                        );
                        st.last_replay_s = now_s;
                        drop(st);
                        self.listening_changed_soon();
                    }
                }
            }
            self.seek(0.0);
            return;
        }
        let prev = self.st().queue.previous().cloned();
        if let Some(t) = prev {
            self.play_track(t);
        }
    }

    /// The song before this one, even when this one has played a while
    /// (swiping back on a phone's cover or mini bar). Remote and jam guest: as `previous`.
    pub fn previous_song(self: &Arc<Self>) {
        if crate::account::control(self, glyph_protocol::playback::Command::Previous) {
            return;
        }
        if crate::jam::route_previous(self) {
            return;
        }
        let prev = self.st().queue.previous().cloned();
        if let Some(t) = prev {
            self.play_track(t);
        }
    }

    pub fn toggle_play(self: &Arc<Self>) {
        // Another Glyph app of the account is controlled: send it there.
        if crate::account::controlling(self) {
            let playing = crate::account::remote_player(self).is_some_and(|r| r.playing);
            let c = if playing { glyph_protocol::playback::Command::Pause } else { glyph_protocol::playback::Command::Play };
            if crate::account::control(self, c) {
                return;
            }
        }
        if crate::jam::route_toggle_play(self) {
            return;
        }
        let has_current = self.st().current.is_some();
        if !has_current {
            self.play_recent();
            return;
        }
        let (resume, resolving) = {
            let mut st = self.st();
            if let Some(pos) = st.restored_pos.take() {
                st.resume_at = (pos > Duration::ZERO).then_some(pos);
                st.resolving = true;
                st.hold_play = false;
                st.error = None;
                (st.current.clone().map(|t| (t, st.playback_seq)), false)
            } else {
                if st.resolving {
                    st.hold_play = !st.hold_play;
                }
                (None, st.resolving)
            }
        };
        if let Some((t, seq)) = resume {
            self.emit_player();
            self.load_current(t, seq);
            return;
        }
        if resolving {
            self.emit_player();
            return;
        }
        let (stale, has_err) = {
            let st = self.st();
            (st.player_stale, st.error.is_some())
        };
        let was_playing = !stale && self.player_state().is_some_and(|s| s.status == glyph_audio::Status::Playing);
        if let Some(p) = &self.player {
            let idle = stale || has_err || self.player_state().map_or(true, |s| matches!(s.status, glyph_audio::Status::Idle | glyph_audio::Status::Ended));
            if idle {
                // Nothing loaded (after a failed song, or a restart): load it.
                let cur = self.st().current.clone();
                if let Some(t) = cur {
                    self.start_track(t);
                }
                return;
            }
            p.toggle();
            if was_playing {
                self.playback_pos_changed();
            }
            return;
        }
        self.emit_player();
    }

    /// Idempotently pauses playback (or holds a resolving song paused).
    pub fn pause(self: &Arc<Self>) {
        if crate::account::controlling(self) {
            if crate::account::control(self, glyph_protocol::playback::Command::Pause) {
                return;
            }
        }
        if crate::jam::route_pause(self) {
            return;
        }
        let resolving = {
            let mut st = self.st();
            if st.resolving {
                st.hold_play = true;
            }
            st.resolving
        };
        if resolving {
            if let Some(p) = &self.player {
                p.pause();
            }
            self.emit_player();
            return;
        }
        let stale = self.st().player_stale;
        let was_active = !stale
            && self
                .player_state()
                .is_some_and(|s| matches!(s.status, glyph_audio::Status::Playing | glyph_audio::Status::Loading));
        if let Some(p) = &self.player {
            p.pause();
            if was_active {
                self.playback_pos_changed();
                return;
            }
        }
        self.emit_player();
    }

    /// Idempotently resumes playback of the current song when paused.
    pub fn resume(self: &Arc<Self>) {
        if crate::account::controlling(self) {
            if crate::account::control(self, glyph_protocol::playback::Command::Play) {
                return;
            }
        }
        if crate::jam::route_resume(self) {
            return;
        }
        if self.st().current.is_none() {
            return;
        }
        let (resume, resolving) = {
            let mut st = self.st();
            if let Some(pos) = st.restored_pos.take() {
                st.resume_at = (pos > Duration::ZERO).then_some(pos);
                st.resolving = true;
                st.hold_play = false;
                st.error = None;
                (st.current.clone().map(|t| (t, st.playback_seq)), false)
            } else {
                if st.resolving {
                    st.hold_play = false;
                }
                (None, st.resolving)
            }
        };
        if let Some((t, seq)) = resume {
            self.emit_player();
            self.load_current(t, seq);
            return;
        }
        if resolving {
            self.emit_player();
            return;
        }
        let (stale, has_err) = {
            let st = self.st();
            (st.player_stale, st.error.is_some())
        };
        let was_playing = !stale && self.player_state().is_some_and(|s| s.status == glyph_audio::Status::Playing);
        if let Some(p) = &self.player {
            let idle = stale
                || has_err
                || self
                    .player_state()
                    .map_or(true, |s| matches!(s.status, glyph_audio::Status::Idle | glyph_audio::Status::Ended));
            if idle {
                let cur = self.st().current.clone();
                if let Some(t) = cur {
                    self.start_track(t);
                }
                return;
            }
            p.play();
            if !was_playing {
                return;
            }
        }
        self.emit_player();
    }

    /// "Play" from headphones, the lock screen or a media key. Never flips:
    /// a second press while the song still loads must not pause it again.
    pub fn media_play(self: &Arc<Self>) {
        let status = self.playback_status_str();
        if status == "playing" {
            return;
        }
        let nothing_loaded = self.st().current.is_none();
        if nothing_loaded && status != "loading" && !crate::account::controlling(self) {
            // Starts the songs played lately.
            self.toggle_play();
        } else {
            self.resume();
        }
    }

    /// "Pause" from headphones, the lock screen or a media key, also while
    /// the song still loads. Never starts anything.
    pub fn media_pause(self: &Arc<Self>) {
        if matches!(self.playback_status_str(), "playing" | "loading") {
            self.pause();
        }
    }

    /// Play button with nothing loaded: the songs played lately, from the last one.
    pub fn play_recent(self: &Arc<Self>) {
        let list: Vec<Track> = self.st().library.recent_tracks().cloned().collect();
        if !list.is_empty() {
            self.play_list(list, 0, None);
        }
    }

    /// Plays the `i`-th recently played song (jump list / dock menu).
    pub fn play_recent_at(self: &Arc<Self>, i: usize) {
        let list: Vec<Track> = self.st().library.recent_tracks().cloned().collect();
        if i < list.len() {
            self.play_list(list, i, None);
        }
    }

    pub fn seek(&self, secs: f64) {
        let secs = secs.max(0.0);
        let position_ms = (secs * 1000.0) as u64;
        if crate::account::control(self, glyph_protocol::playback::Command::Seek { position_ms }) {
            return;
        }
        if crate::jam::route_seek(self, secs) {
            self.emit_player();
            return;
        }
        let dto = self.player_dto();
        let prev_pos = dto.position;
        let dur = dto.duration;
        let handled = {
            let clamped = Duration::from_secs_f64(dur.map_or(secs, |d| secs.min(d.max(0.0))));
            let mut st = self.st();
            // Jumping backward by >= 20 s to re-hear a section is a strong replay intent signal.
            if prev_pos - secs >= 20.0 && st.config.taste.enabled {
                let now_s = glyph_core::paths::now_unix();
                if now_s.saturating_sub(st.last_replay_s) >= 15 {
                    if let Some(cur) = st.current.clone() {
                        let ctx = crate::taste::play_context_from_state(
                            st.playing_from.as_ref(),
                            st.context.as_deref(),
                            st.queue.current_is_manual(),
                        );
                        st.library.taste.record_intent_action(
                            &cur,
                            glyph_core::taste::IntentAction::Replayed,
                            ctx,
                            now_s,
                        );
                        st.last_replay_s = now_s;
                    }
                }
            }
            if st.restored_pos.is_some() {
                st.restored_pos = Some(clamped);
                true
            } else if st.resolving {
                st.resume_at = Some(clamped);
                true
            } else {
                false
            }
        };
        if !handled {
            if let Some(p) = &self.player {
                p.seek(Duration::from_secs_f64(secs));
            }
        }
        self.playback_pos_changed();
        self.emit_player();
    }

    pub fn set_volume(&self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        if crate::account::control(self, glyph_protocol::playback::Command::Volume { volume: v }) {
            return;
        }
        // A network device's own volume.
        if crate::jam::route_volume(self, v) {
            self.emit_player();
            return;
        }
        if let Some(p) = &self.player {
            p.set_volume(v);
        }
        {
            let mut st = self.st();
            st.muted_volume = None;
            st.config.player.volume = v;
        }
        self.config_dirty.store(true, Ordering::Relaxed);
        self.emit_player();
    }

    pub fn toggle_mute(&self) {
        let restore = {
            let mut st = self.st();
            match st.muted_volume.take() {
                Some(v) => Some(v),
                None => {
                    st.muted_volume = Some(self.player_state().map_or(st.config.player.volume, |s| s.volume));
                    None
                }
            }
        };
        let v = restore.unwrap_or(0.0);
        if crate::account::control(self, glyph_protocol::playback::Command::Volume { volume: v }) {
            return;
        }
        if !crate::jam::route_volume(self, v) {
            if let Some(p) = &self.player {
                p.set_volume(v);
            }
        }
        self.emit_player();
    }

    /// Shuffle on or off; the style (smart / random) is Settings > Playback.
    pub fn set_shuffle(&self, on: bool) {
        if crate::account::control(self, glyph_protocol::playback::Command::Shuffle { on }) {
            return;
        }
        {
            let mut st = self.st();
            let recent = Self::recent_keys(&st);
            st.queue.set_recent(recent);
            st.queue.set_shuffle(on);
            st.config.player.shuffle = on;
        }
        self.config_dirty.store(true, Ordering::Relaxed);
        self.queue_changed();
        self.emit_queue();
        self.emit_player();
    }

    /// Settings > Playback: smart or truly random shuffle.
    pub fn apply_shuffle_style(&self) {
        {
            let mut st = self.st();
            let recent = Self::recent_keys(&st);
            let mode = shuffle_mode(&st.config);
            st.queue.set_recent(recent);
            st.queue.set_shuffle_mode(mode);
        }
        self.queue_changed();
        self.emit_queue();
    }

    pub fn set_repeat(&self, mode: &str) {
        if crate::account::control(self, glyph_protocol::playback::Command::Repeat { mode: mode.to_string() }) {
            return;
        }
        {
            let mut st = self.st();
            st.queue.set_repeat(dto::repeat_from(mode));
            st.config.player.repeat = mode.to_string();
        }
        self.config_dirty.store(true, Ordering::Relaxed);
        self.queue_changed();
        self.emit_player();
    }

    pub fn set_loop(&self, a: Option<f64>, b: Option<f64>) {
        let ab = a.zip(b).filter(|(a, b)| b > a);
        {
            let mut st = self.st();
            st.loop_ab = ab;
            // Keep a lone A (or B) so the other end can be set next.
            st.loop_marks = match ab {
                Some((a, b)) => (Some(a), Some(b)),
                None if a.is_some() && b.is_some() => (None, None),
                None => (a, b),
            };
        }
        if let Some(p) = &self.player {
            // Embedded players cannot loop by themselves: the pump seeks them back.
            let embed = self.player_state().is_some_and(|s| s.backend == Some(glyph_audio::BackendKind::Embed));
            p.set_loop(if embed { None } else { ab.map(|(a, b)| (Duration::from_secs_f64(a), Duration::from_secs_f64(b))) });
        }
        self.emit_player();
    }
}

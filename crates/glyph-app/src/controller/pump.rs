//! Player event loop, periodic playback updates and outage notices.

use super::Core;
use glyph_audio::{PlayerEvent, PlayerState};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Periodic interval during active playback between position sidecar writes
/// (pauses, track changes, end-of-song and app backgrounding still write at once).
const PLAYBACK_POS_INTERVAL_MS: u64 = 15_000;
const PLAYBACK_POS_BG_INTERVAL_MS: u64 = 30_000;

impl Core {
    /// Player events, state changes and delayed saves. Runs at 10 Hz while
    /// visible (or during a sleep fade) and slows down in the background while
    /// waking immediately on player events or media-key input.
    pub fn spawn_pump(self: &Arc<Self>) {
        let core = self.clone();
        std::thread::Builder::new()
            .name("glyph-pump".into())
            .spawn(move || {
                let mut events = core.player.as_ref().map(|p| p.events());
                let mut last: Option<PlayerState> = None;
                // What the UI was last told, and when: it counts the time on
                // its own, so a moving position alone is not sent ten times a
                // second (each report redrew the player everywhere).
                let mut sent: Option<(PlayerState, Instant)> = None;
                let mut last_sec = Instant::now();
                let mut last_downloads = Instant::now();
                let mut outage_seen: u64 = 0;
                let mut outdated_seen: u64 = 0;
                let mut was_playing = false;
                loop {
                    let hidden = core.is_ui_hidden();
                    let delay = if !hidden || crate::discover::sleep_fading(&core) {
                        Duration::from_millis(100)
                    } else if last.as_ref().is_some_and(|s| {
                        matches!(s.status, glyph_audio::Status::Playing | glyph_audio::Status::Loading)
                    }) || core.st().resolving
                    {
                        Duration::from_millis(500)
                    } else {
                        Duration::from_millis(1000)
                    };
                    let mut first_ev: Option<PlayerEvent> = None;
                    if let Some(rx) = &events {
                        enum Wake {
                            Ev(PlayerEvent),
                            EvClosed,
                            Woken,
                        }
                        match flume::Selector::new()
                            .recv(rx, |r| match r {
                                Ok(ev) => Wake::Ev(ev),
                                Err(_) => Wake::EvClosed,
                            })
                            .recv(&core.pump_wake_rx, |_| Wake::Woken)
                            .wait_timeout(delay)
                        {
                            Ok(Wake::Ev(ev)) => first_ev = Some(ev),
                            Ok(Wake::EvClosed) => events = None,
                            Ok(Wake::Woken) | Err(_) => {}
                        }
                    } else {
                        let _ = core.pump_wake_rx.recv_timeout(delay);
                    }
                    while core.pump_wake_rx.try_recv().is_ok() {}

                    core.flush_library_soon();
                    let handle_ev = |ev: PlayerEvent| match ev {
                        PlayerEvent::Ended => {
                            let stale = {
                                let st = core.st();
                                st.resolving || st.player_stale
                            };
                            if stale {
                                return;
                            }
                            core.playback_pos_changed();
                            crate::discover::on_song_ended(&core);
                            core.next(true);
                        }
                        PlayerEvent::Error(e) => core.on_player_error(e),
                        PlayerEvent::StatusChanged(_) => core.emit_player(),
                        PlayerEvent::NearEnd => core.preload_next(),
                        PlayerEvent::PreloadFailed => core.on_preload_failed(),
                        PlayerEvent::OutputReset => {
                            core.st().config.audio.output_device = None;
                            core.config_changed();
                        }
                    };
                    if let Some(ev) = first_ev {
                        handle_ev(ev);
                    }
                    if let Some(rx) = &events {
                        while let Ok(ev) = rx.try_recv() {
                            handle_ev(ev);
                        }
                    }
                    if let Some(p) = &core.player {
                        if let Some(s) = p.state_if_changed(last.as_ref()) {
                            if player_report_due(sent.as_ref(), &s) {
                                sent = Some((s.clone(), Instant::now()));
                                if !core.is_ui_hidden() {
                                    core.emit_player();
                                }
                                crate::account::playback_state_changed(&core);
                            }
                            last = Some(s);
                        }
                        // Open the next audio stream near the end (~30 s left) so mobile links/TCP do not stall while locked.
                        if last.as_ref().is_some_and(|s| {
                            s.status == glyph_audio::Status::Playing
                                && s.duration.is_some_and(|d| d.saturating_sub(s.position) <= Duration::from_secs(30))
                        }) {
                            core.preload_next();
                        }
                    }
                    core.tick_playback(last.as_ref(), &mut was_playing);
                    let now = Instant::now();
                    // Every minute: songs deleted or added outside Glyph.
                    if now.duration_since(last_downloads) >= Duration::from_secs(60) {
                        last_downloads = now;
                        if let Some(b) = core.backend() {
                            b.refresh_downloads();
                            // An expired session would make the next song wait.
                            if was_playing || !core.is_ui_hidden() {
                                b.keep_media_access();
                            }
                        }
                    }
                    let sec_due = now.duration_since(last_sec) >= Duration::from_secs(1);
                    if sec_due {
                        last_sec = now;
                        core.announce_outage(&mut outage_seen);
                        let seq = glyph_core::app_outdated::seq();
                        if seq != outdated_seen {
                            outdated_seen = seq;
                            core.emit("app_outdated", crate::system::app_outdated());
                        }
                    }
                    // The embed player and the OS parts run on the main thread.
                    let c = core.clone();
                    core.host.run_on_main_thread(Box::new(move || {
                        if let Some(p) = &c.player {
                            p.pump_embed();
                        }
                        c.host.on_tick(&c);
                    }));
                    crate::discover::on_tick(&core);
                    // Remote commands from the account wait while a jam runs.
                    crate::account::set_jam_active(crate::jam::jam_active());
                    // Writes wait a moment so a burst of changes is one save.
                    if sec_due {
                        core.save_due();
                    }
                }
            })
            .expect("spawn pump thread");
    }

    /// Per tick: the skip streak ends, playback position sidecar is marked
    /// dirty on transitions/intervals, and an A-B loop runs in embedded
    /// players (native ones loop in the player itself).
    fn tick_playback(self: &Arc<Self>, ps: Option<&PlayerState>, was_playing: &mut bool) {
        let Some(ps) = ps else {
            *was_playing = false;
            return;
        };
        let playing = ps.status == glyph_audio::Status::Playing;
        let ended = ps.status == glyph_audio::Status::Ended;
        // A song that plays ends the skip streak (the listen itself and
        // the list it came from are counted in `discover::on_tick`).
        let (has_current, resolving, seq, cur_track, need_prefetch, duration_matches) = {
            let mut st = self.st();
            let mut need_prefetch = false;
            if playing && !st.resolving {
                st.skip_streak = 0;
                if !st.upcoming_prefetched {
                    st.upcoming_prefetched = true;
                    need_prefetch = true;
                }
            }
            let duration_matches = !st.player_stale && !ps.is_preview && ps.track.as_ref().is_some_and(|t| {
                st.current.as_ref().is_some_and(|c| c.source == t.source && c.id == t.id)
                    || st.loaded_track.as_ref().is_some_and(|(seq, source, id)| {
                        *seq == st.playback_seq && *source == t.source && *id == t.id
                    })
            });
            (st.current.is_some(), st.resolving, st.playback_seq, st.current.clone(), need_prefetch, duration_matches)
        };
        if playing && !resolving {
            if let Some(cur) = cur_track.as_ref() {
                self.clear_unavailable(cur, true, Some("playing"));
                if duration_matches && cur.duration_ms.is_none_or(|d| d < 1_000) {
                    if let Some(d) = ps.duration.filter(|d| *d >= Duration::from_secs(1)) {
                        self.backfill_duration(cur, d.as_millis() as u64);
                    }
                }
            }
            if need_prefetch {
                if let Some(b) = self.backend() {
                    self.prefetch_upcoming(&b);
                }
            }
            // A section saved for this song: once the player has it, loop
            // that part and jump into it.
            let same = cur_track.as_ref().zip(ps.track.as_ref()).is_some_and(|(c, t)| t.id == c.id && t.source == c.source);
            let saved = if same { self.st().pending_saved_loop.take() } else { None };
            if let Some((a, b)) = saved {
                self.set_loop(Some(a), Some(b));
                let p = ps.position.as_secs_f64();
                if p < a || p >= b {
                    self.seek(a);
                }
            }
        }
        if !resolving && has_current {
            if (*was_playing && !playing) || ended {
                self.playback_pos_changed();
            } else if playing {
                let pos_ms = ps.position.as_millis() as u64;
                let saved = *self.playback_pos_saved.lock().unwrap_or_else(|e| e.into_inner());
                let interval = if self.is_ui_hidden() {
                    PLAYBACK_POS_BG_INTERVAL_MS
                } else {
                    PLAYBACK_POS_INTERVAL_MS
                };
                let due = match saved {
                    Some((s, saved_ms)) if s == seq => pos_ms.abs_diff(saved_ms) >= interval,
                    _ => pos_ms >= interval,
                };
                if due {
                    self.playback_pos_dirty.store(true, Ordering::Relaxed);
                }
            }
        }
        *was_playing = playing;
        if ps.backend == Some(glyph_audio::BackendKind::Embed) {
            let ab = self.st().loop_ab;
            if let Some((a, b)) = ab {
                if ps.position.as_secs_f64() >= b {
                    self.seek(a);
                }
            }
        }
    }

    /// The official Glyph server went out (or this device has no internet):
    /// says once that search and playback run locally in the meantime.
    fn announce_outage(&self, seen: &mut u64) {
        use glyph_core::outage::{self, Kind};
        let Some(o) = outage::current() else { return };
        let official = outage::is_official(self.st().config.effective_server_url());
        if o.seq == *seen || !official {
            return;
        }
        *seen = o.seq;
        let (key, sub) = match o.kind {
            Kind::Offline => ("toast.server_out.offline", "toast.server_out.local"),
            Kind::DailyLimit => ("toast.server_out.limit", "toast.server_out.local"),
            Kind::NoInternet => ("toast.no_internet", "toast.no_internet.sub"),
        };
        self.emit_toast(key, None, Some(&crate::i18n::tr(self, sub)), "info");
    }
}

/// The player changed in a way the UI cannot work out itself: another song,
/// status, volume..., or the position is off from where the UI's own clock
/// has it (a seek, buffering) by more than 0.75 s. Every 5 s it is sent
/// anyway, to keep the UI's clock in step.
fn player_report_due(sent: Option<&(PlayerState, Instant)>, now: &PlayerState) -> bool {
    let Some((old, at)) = sent else { return true };
    if !now.same_but_position(old) {
        return true;
    }
    let elapsed = at.elapsed();
    if elapsed >= Duration::from_secs(5) {
        return true;
    }
    let expected = if old.status == glyph_audio::Status::Playing { old.position + elapsed } else { old.position };
    let off = if now.position > expected { now.position - expected } else { expected - now.position };
    off > Duration::from_millis(750)
}

#[cfg(test)]
mod player_report_tests {
    use super::*;

    fn state(status: glyph_audio::Status, pos_ms: u64) -> PlayerState {
        PlayerState {
            status,
            track: None,
            provider: None,
            backend: None,
            is_preview: false,
            position: Duration::from_millis(pos_ms),
            duration: Some(Duration::from_secs(200)),
            volume: 1.0,
        }
    }

    #[test]
    fn player_report_due_skips_ticks_and_sends_changes() {
        assert!(player_report_due(None, &state(glyph_audio::Status::Playing, 0)));
        let sent = (state(glyph_audio::Status::Playing, 10_000), Instant::now());
        // 100 ms later the song is 100 ms further: the UI knows that already.
        assert!(!player_report_due(Some(&sent), &state(glyph_audio::Status::Playing, 10_100)));
        assert!(player_report_due(Some(&sent), &state(glyph_audio::Status::Paused, 10_000)));
        // Jumped 30 s ahead (a seek).
        assert!(player_report_due(Some(&sent), &state(glyph_audio::Status::Playing, 40_000)));
    }
}

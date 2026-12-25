//! Starting tracks, resolving sources and recovering from playback failures.

use super::{shuffle_mode, transient_net_error, Core, PlayFrom};
use glyph_core::Backend;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Unplayable songs skipped in a row before Glyph stops and says so.
const MAX_SKIPS: u32 = 5;

impl Core {
    /// Replace the queue with `tracks` and start at `index`.
    pub fn play_list(self: &Arc<Self>, tracks: Vec<Track>, index: usize, context: Option<String>) {
        self.play_list_from(tracks, index, context, PlayFrom::default());
    }

    /// [`Core::play_list`] started from a page: `from` says which one (the
    /// open list, artist page or search results).
    pub fn play_list_from(self: &Arc<Self>, tracks: Vec<Track>, index: usize, context: Option<String>, from: PlayFrom) {
        let Some(track) = tracks.get(index).cloned() else { return };
        // Another Glyph app of the account plays: send it the songs.
        if crate::account::controlling(self) {
            crate::account::control(
                self,
                glyph_protocol::playback::Command::Transfer {
                    tracks: tracks[index..].iter().take(100).cloned().collect(),
                    index: 0,
                    position_ms: 0,
                    playing: true,
                },
            );
            return;
        }
        if self.blocked_offline(&track) {
            return;
        }
        self.st().skip_streak = 0;
        // In someone else's jam: ask the host instead.
        if crate::jam::route_request(self, &track, true) {
            return;
        }
        if self.blocked_explicit(&track) {
            return;
        }
        let hide_explicit = self.st().config.audio.hide_explicit;
        let offline = crate::storage::is_offline_for_good();
        let relaxed = crate::account::controlling(self) || crate::jam::remote_on();
        let keep: Vec<bool> = tracks
            .iter()
            .map(|t| !(t.maybe_explicit() && hide_explicit) && (!offline || relaxed || crate::storage::available_offline(self, t)))
            .collect();
        let index = keep[..index].iter().filter(|k| **k).count();
        let tracks: Vec<Track> = tracks.into_iter().zip(keep).filter(|(_, k)| *k).map(|(t, _)| t).collect();
        let mut library_touched = false;
        {
            let mut st = self.st();
            let recent = Self::recent_keys(&st);
            st.queue.set_recent(recent);
            st.queue.set(tracks, index);
            st.context = context;
            // Picked from the search results: remembered for the search dropdown.
            if from.search {
                st.library.push_search(track.clone());
                library_touched = true;
            }
            // The open list's use for the sidebar is counted by
            // `discover::set_playing_from` (the UI calls it from `play`).
            let now = glyph_core::paths::now_unix();
            // Played from an artist's page: it counts towards the artist's
            // sidebar place (and gives the entry a picture).
            if let Some(a) = from.artist.as_ref() {
                st.library.push_recent_artist_page(a, Some(track.clone()));
                st.library.record_use(&glyph_core::Library::artist_id(a), 1.0, now);
                library_touched = true;
            }
            st.radio_artist = from.radio_artist;
            st.playing_from = from.list;
            st.recent_artist_ctx = from.artist.clone();
            st.pending_recent_artist = from.artist.map(|a| (a, Some(track.clone())));
        }
        if library_touched {
            self.library_changed_soon();
        }
        self.playback_changed();
        self.start_track(track);
    }

    /// One song started on its own (previous, a queue row): the same
    /// checks as `play_list`.
    pub fn play_track(self: &Arc<Self>, track: Track) {
        if crate::account::controlling(self) {
            crate::account::control(
                self,
                glyph_protocol::playback::Command::Transfer { tracks: vec![track], index: 0, position_ms: 0, playing: true },
            );
            return;
        }
        if crate::jam::route_request(self, &track, true) {
            return;
        }
        if self.blocked_offline(&track) || self.blocked_explicit(&track) {
            return;
        }
        self.st().skip_streak = 0;
        self.start_track(track);
    }

    /// Plays `tracks` from a random song with shuffle on: the whole list is
    /// dealt, the first song included.
    pub fn play_shuffled(self: &Arc<Self>, tracks: Vec<Track>, context: Option<String>, from: PlayFrom) {
        let hide_explicit = self.st().config.audio.hide_explicit;
        let offline = crate::storage::is_offline_for_good();
        let relaxed = crate::account::controlling(self) || crate::jam::remote_on();
        let tracks: Vec<Track> = tracks
            .into_iter()
            .filter(|t| !(t.maybe_explicit() && hide_explicit) && (!offline || relaxed || crate::storage::available_offline(self, t)))
            .collect();
        if tracks.is_empty() {
            return;
        }
        let first = {
            let mut st = self.st();
            let recent = Self::recent_keys(&st);
            let mode = shuffle_mode(&st.config);
            st.queue.set_recent(recent);
            st.queue.set_shuffle_mode(mode);
            let first = st.queue.set_shuffled(tracks).cloned();
            st.config.player.shuffle = true;
            st.context = context;
            st.radio_artist = None;
            st.playing_from = from.list;
            st.recent_artist_ctx = from.artist.clone();
            st.pending_recent_artist = from.artist.zip(first.clone()).map(|(a, t)| (a, Some(t)));
            first
        };
        self.config_dirty.store(true, Ordering::Relaxed);
        let Some(first) = first else { return };
        self.play_track(first);
    }

    /// Plays `track`: shows it at once, looks up its source, then loads it.
    pub fn start_track(self: &Arc<Self>, track: Track) {
        self.start_track_with(track, None);
    }

    /// `adopted`: the player already runs this song (gapless preload), so it
    /// is only shown, not looked up and loaded again.
    pub(super) fn start_track_with(self: &Arc<Self>, track: Track, adopted: Option<Track>) {
        // Playing while another account device is controlled: it plays there.
        if adopted.is_none() && crate::account::route_play(self, &track) {
            return;
        }
        let ps_prev = if adopted.is_none() { self.player_state() } else { None };
        // In a jam only the songs this person added shape their taste and
        // play counts (lock order jam -> st: asked before `st`).
        let prev = self.st().current.clone();
        // Private listening: the song counts nowhere (asked before and after
        // the switch, so the outgoing private song stays private).
        let prev_mine = prev.as_ref().is_none_or(|t| crate::jam::picked_by_me(t) && crate::private::counts(t));
        crate::private::on_track_start(self, &track);
        let private = !crate::private::counts(&track);
        let mine = crate::jam::picked_by_me(&track) && !private;
        let seq = {
            let mut st = self.st();
            // Record the outgoing track's playback outcome when the user manually
            // switches to a different song (instead of pressing Next or letting it end).
            if prev_mine && adopted.is_none() && !st.outcome_recorded && st.config.taste.enabled {
                if let Some(prev) = st.current.clone() {
                    let same_song = glyph_core::dedupe::track_key(&prev) == glyph_core::dedupe::track_key(&track);
                    let active_ps = (!st.player_stale).then_some(ps_prev.as_ref()).flatten();
                    let pos_ms = active_ps
                        .map(|s| s.position.as_millis() as u64)
                        .unwrap_or(0);
                    let dur_ms = active_ps
                        .and_then(|s| s.duration)
                        .map(|d| d.as_millis() as u64)
                        .or(prev.duration_ms);
                    let now_s = glyph_core::paths::now_unix();
                    let ctx = crate::taste::play_context_from_state(
                        st.playing_from.as_ref(),
                        st.context.as_deref(),
                        st.queue.current_is_manual(),
                    );
                    if same_song && pos_ms >= 15_000 {
                        st.library.taste.record_intent_action(
                            &prev,
                            glyph_core::taste::IntentAction::Replayed,
                            ctx,
                            now_s,
                        );
                    } else if !same_song && pos_ms >= 1_500 {
                        if let Some(place) = st.current_place.clone().filter(|_| st.config.taste.is_server_mode()) {
                            st.library.taste.record_misfit_skip(&prev, pos_ms, dur_ms, &place, now_s);
                        }
                        st.library.taste.record_playback_outcome_ctx(
                            &prev,
                            pos_ms,
                            dur_ms,
                            true,
                            false,
                            ctx,
                            glyph_core::taste::local_hour(),
                            glyph_core::taste::local_is_weekend(),
                            now_s,
                        );
                    }
                }
            }
            if adopted.is_none() {
                st.preloaded = None;
            }
            st.preload_attempt = None;
            st.restored_pos = None;
            st.restored_duration = None;
            st.resume_at = None;
            st.hold_play = false;
            st.playback_seq += 1;
            let seq = st.playback_seq;
            st.loaded_track = adopted.as_ref().map(|t| (seq, t.source, t.id.clone()));
            st.current = Some(track.clone());
            st.resolving = adopted.is_none();
            st.radio_loading = false;
            st.player_stale = adopted.is_none();
            st.upcoming_prefetched = adopted.is_some();
            st.error = None;
            st.loop_ab = None;
            st.loop_marks = (None, None);
            st.pending_saved_loop = st.config.player.saved_loop(&track.title, &track.artist);
            st.listen_counted = false;
            // The queue may already point at the next list when a user changes songs.
            st.current_place = crate::taste::misfit_place(&st);
            st.outcome_recorded = false;
            st.last_replay_s = 0;
            st.stream_refresh_at = None;
            st.repaired_file = None;
            st.pending_start = false;
            if adopted.is_none() {
                if let Some(p) = &self.player {
                    // Ordered with `playback_seq` under `st` so an older in-flight
                    // `output_load` can never land after `prepare_switch`.
                    p.prepare_switch();
                }
            }
            let artist_ctx = st.pending_recent_artist.take();
            // Played from an artist's page: the artist entry in "recently
            // played" stands for their songs (no row per song on top of it).
            let from_artist = st.recent_artist_ctx.as_ref().is_some_and(|a| glyph_core::dedupe::by_artist(&track.artist, a))
                && !st.queue.current_is_manual();
            if mine && adopted.is_none() && st.config.taste.enabled && (st.queue.current_is_manual() || from_artist) {
                let ctx = crate::taste::play_context_from_state(
                    st.playing_from.as_ref(),
                    st.context.as_deref(),
                    st.queue.current_is_manual(),
                );
                st.library.taste.record_intent_action(
                    &track,
                    glyph_core::taste::IntentAction::DeliberatePick,
                    ctx,
                    glyph_core::paths::now_unix(),
                );
            }
            if !from_artist && !private {
                let from_list = (!st.queue.current_is_manual())
                    .then(|| st.playing_from.clone())
                    .flatten()
                    .filter(|l| !matches!(l, glyph_core::ListKey::Recent));
                st.library.push_recent_from(track.clone(), from_list);
            }
            if mine {
                st.library.record_play(&track);
            }
            if let Some((name, art)) = artist_ctx.filter(|_| !private) {
                st.library.push_recent_artist(&name, art);
            }
            seq
        };
        crate::jam::on_track_changed(self);
        crate::discover::on_track_started(self, &track);
        if let Some(b) = self.backend() { b.note_played(&track); }
        // Report listen to the Glyph server for anonymous community charts.
        if mine && !track.id.starts_with("local:") && !track.id.starts_with("file:") && self.st().config.sharing.community_charts {
            if let Some(b) = self.backend() {
                let tr = track.clone();
                crate::rt::spawn(async move {
                    b.record_community_play(tr).await;
                });
            }
        }
        // Only "recently played" and play counts changed: the whole library
        // goes to the UI a moment later (one event), not before the song starts.
        if adopted.is_some() {
            *self.playback_pos_saved.lock().unwrap_or_else(|e| e.into_inner()) = None;
            self.playback_changed();
            self.listening_changed_soon();
            self.emit_queue();
            self.emit_player();
            if let Some(b) = self.backend() {
                self.prefetch_upcoming(&b);
            }
            return;
        }
        *self.playback_pos_saved.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.playback_changed();
        self.emit_player();
        // Look up the source first; the rest of the UI updates meanwhile.
        self.load_current(track, seq);
        self.emit_queue();
        self.listening_changed_soon();
    }

    /// Finds the source of the current song, then plays it. Before the
    /// backend is up the song waits (`pending_start`) instead of failing:
    /// a click right after the start used to do nothing.
    pub(super) fn load_current(self: &Arc<Self>, track: Track, seq: u64) {
        let Some(backend) = self.backend() else {
            let connecting = self.backend_state.lock().unwrap_or_else(|e| e.into_inner())["kind"] == "connecting";
            if connecting {
                self.st().pending_start = true;
                return;
            }
            self.playback_offline(seq);
            return;
        };
        if let Some(server) = backend.media_server() {
            glyph_audio::http::preconnect(&server);
        }
        let core = self.clone();
        crate::rt::spawn(async move {
            let key = glyph_core::dedupe::track_key(&track);
            let started = Instant::now();
            let mut r = backend.resolve(&track).await;
            // A short network gap (Wi-Fi to mobile data, a phone waking up)
            // used to skip song after song within a second and then stop.
            // Wait a little and ask again for the same song first.
            for wait in [2u64, 4, 6] {
                // resolve() returns Ok(None) when the OS reports a network
                // switch. It says nothing about availability of this song.
                let transient = matches!(&r, Err(e) if transient_net_error(&e.to_string()))
                    || (!matches!(&r, Ok(Some(_))) && glyph_core::connectivity::platform_online() == Some(false));
                if !transient {
                    break;
                }
                tracing::info!(wait_s = wait, "playback: network gap while resolving, retrying");
                tokio::time::sleep(Duration::from_secs(wait)).await;
                if core.st().playback_seq != seq {
                    return; // another song was started meanwhile
                }
                r = backend.resolve(&track).await;
            }
            tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, success = r.is_ok(), "playback: source resolved");
            // While the server or its Companion is out, "nothing found" says
            // nothing about the song.
            let outage = glyph_core::outage::companion_out() || glyph_core::outage::switched();
            if outage && matches!(r, Ok(None)) {
                r = Err(anyhow::anyhow!(glyph_core::ERR_YOUTUBE_FAILED));
            }
            {
                let mut st = core.st();
                if st.playback_seq != seq {
                    return; // another song was started meanwhile
                }
                st.resolving = false;
            }
            match r {
                Ok(Some(res)) => {
                    core.clear_unavailable(&track, true, Some("resolved"));
                    if track.duration_ms.is_none_or(|d| d < 1_000) {
                        if let Some(ms) = res.track.duration_ms.filter(|&d| d >= 1_000) {
                            core.backfill_duration(&track, ms);
                        }
                    }
                    if core.output_load(seq, res) {
                        core.schedule_queue_availability_check();
                    } else {
                        return;
                    }
                }
                _ if glyph_core::connectivity::platform_online() == Some(false) => {
                    core.playback_offline(seq);
                    return;
                }
                Ok(None) => {
                    let report_server = core.st().config.providers.youtube_mode == glyph_core::config::YouTubeMode::Local;
                    core.mark_unavailable(&track, report_server, Some("no_source"));
                    {
                        let mut st = core.st();
                        if st.playback_seq != seq {
                            return;
                        }
                        st.resume_at = None;
                        st.hold_play = false;
                        st.player_stale = true;
                    }
                    crate::jam::no_source(&core, &key);
                    if !core.skip_unplayable(None) {
                        let mut st = core.st();
                        if st.playback_seq != seq {
                            return;
                        }
                        st.error = Some("no_source".into());
                        if let Some(p) = &core.player {
                            p.stop();
                        }
                        drop(st);
                        core.toast_key("toast.no_source", "info");
                    }
                }
                Err(e) => {
                    let e = e.to_string();
                    // In an outage the next songs would fail too: stop here
                    // instead of graying out and skipping the whole queue.
                    let passing = outage || transient_net_error(&e);
                    if !passing && glyph_core::connectivity::platform_online() != Some(false) {
                        let yt_only = core.st().config.providers.youtube_only;
                        let report_server = !yt_only && e == glyph_core::ERR_YOUTUBE_FAILED;
                        core.mark_unavailable(&track, report_server, Some("resolve_failed"));
                    }
                    {
                        let mut st = core.st();
                        if st.playback_seq != seq {
                            return;
                        }
                        st.resume_at = None;
                        st.hold_play = false;
                        st.player_stale = true;
                    }
                    if passing || !core.skip_unplayable(Some(&e)) {
                        let mut st = core.st();
                        if st.playback_seq != seq {
                            return;
                        }
                        st.error = Some(e.clone());
                        if let Some(p) = &core.player {
                            p.stop();
                        }
                        drop(st);
                        let (key, vars) = if outage { ("toast.server_song_down", json!({ "e": e })) } else { resolve_error(&e) };
                        core.toast_vars(key, vars, "info");
                    } else {
                        tracing::warn!(error = %e, "playback: resolve failed, skipped");
                    }
                }
            }
            core.emit_player();
        });
    }

    fn playback_offline(&self, seq: u64) {
        {
            let mut st = self.st();
            if st.playback_seq != seq { return; }
            st.resolving = false;
            st.resume_at = None;
            st.hold_play = false;
            st.player_stale = true;
            st.error = Some("offline".into());
            if let Some(p) = &self.player { p.stop(); }
        }
        self.toast_key("status.backend_offline", "info");
        self.emit_player();
    }

    /// Hands a found source to MPD / a network device, or this player.
    /// Returns `false` if a newer song superseded `seq` meanwhile.
    fn output_load(&self, seq: u64, res: glyph_core::Resolved) -> bool {
        if self.st().playback_seq != seq {
            return false;
        }
        let loaded = (seq, res.track.source, res.track.id.clone());
        if crate::jam::route_load(self, &res.track, &res.source) {
            let mut st = self.st();
            if st.playback_seq != seq {
                return false;
            }
            st.loaded_track = Some(loaded);
            st.player_stale = false;
            st.resume_at = None;
            st.hold_play = false;
            return true;
        }
        let mut st = self.st();
        if st.playback_seq != seq {
            return false;
        }
        st.loaded_track = Some(loaded);
        st.player_stale = false;
        let resume_at = st.resume_at.take();
        let hold = std::mem::take(&mut st.hold_play);
        if let Some(p) = &self.player {
            // Sent under `st` so this is strictly ordered against `start_track_with`
            // bumping `playback_seq` and calling `prepare_switch()`.
            p.load(res.track, res.source);
            if crate::jam::start_paused() || hold {
                p.pause();
            } else {
                p.play();
            }
            if let Some(at) = resume_at {
                if at > Duration::ZERO {
                    p.seek(at);
                }
            }
        }
        true
    }

    /// The next songs of the queue: their sources are looked up in one batch
    /// (local yt-dlp only), instead of one wait per song.
    /// Prepares the next songs so they start at once. Not under Data Saver
    /// (it costs data for songs that may never play).
    pub(super) fn prefetch_upcoming(self: &Arc<Self>, backend: &Arc<Backend>) {
        let (upcoming, data_saver): (Vec<Track>, bool) = {
            let st = self.st();
            let next = st.queue.upcoming().into_iter().take(glyph_core::UPCOMING_WARM).cloned().collect();
            (next, st.config.storage.data_saver)
        };
        // The spatial check of the next songs runs ahead too, so a preloaded
        // song already knows its 5.1 version (and the queue shows the icon).
        crate::system::spatial_check(self, upcoming.clone());
        if data_saver {
            return;
        }
        backend.prefetch(upcoming);
    }

    /// Called once the backend is up: a song clicked meanwhile plays now.
    pub fn on_backend_ready(self: &Arc<Self>) {
        // Feeds and everything that failed while it started load now.
        crate::commands::reload_feeds(self);
        // Versions picked on other devices (kept in the synced library).
        crate::wrong_song::apply_synced(self);
        let pending = {
            let mut st = self.st();
            if std::mem::take(&mut st.pending_start) {
                st.current.clone().map(|t| (t, st.playback_seq))
            } else {
                None
            }
        };
        if let Some((t, seq)) = pending {
            self.load_current(t, seq);
        }
        self.schedule_queue_availability_check();
        self.backfill_local_durations();
    }

    /// Persists a discovered duration for `track` across the current playback
    /// state, the library, and the download index (only filling missing/zero values).
    pub fn backfill_duration(&self, track: &Track, duration_ms: u64) {
        if duration_ms < 1_000 {
            return;
        }
        let (cur_changed, lib_changed) = {
            let mut st = self.st();
            let cur_changed = if let Some(cur) = st.current.as_mut() {
                if cur.duration_ms.is_none_or(|d| d < 1_000)
                    && glyph_core::dedupe::track_key(cur) == glyph_core::dedupe::track_key(track)
                {
                    cur.duration_ms = Some(duration_ms);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            let lib_changed = st.library.backfill_duration(track, duration_ms);
            (cur_changed, lib_changed)
        };
        let dl_changed = self
            .backend()
            .is_some_and(|b| b.backfill_download_duration(track, duration_ms));
        if cur_changed {
            self.emit_player();
        }
        if lib_changed || dl_changed {
            self.library_changed_soon();
        }
    }

    /// Probes already-downloaded local audio files whose library entries are
    /// missing `duration_ms` so rows stop showing `-:--`.
    fn backfill_local_durations(self: &Arc<Self>) {
        let Some(backend) = self.backend() else { return };
        let missing: Vec<Track> = {
            let st = self.st();
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            let mut consider = |t: &Track| {
                if t.duration_ms.is_none_or(|d| d < 1_000) && seen.insert(glyph_core::dedupe::track_key(t)) {
                    out.push(t.clone());
                }
            };
            for t in &st.library.liked {
                consider(t);
            }
            for pl in &st.library.playlists {
                for t in &pl.tracks {
                    consider(t);
                }
            }
            for t in st.library.recent_tracks() {
                consider(t);
            }
            out
        };
        if missing.is_empty() {
            return;
        }
        let core = self.clone();
        crate::rt::spawn(async move {
            let pairs: Vec<(Track, std::path::PathBuf)> = missing
                .into_iter()
                .filter_map(|t| backend.local_file_path(&t).map(|p| (t, p)))
                .collect();
            if pairs.is_empty() {
                return;
            }
            let probed = tokio::task::spawn_blocking(move || {
                pairs
                    .into_iter()
                    .filter_map(|(t, p)| {
                        let dur = glyph_audio::probe_file_duration(&p)?;
                        let ms = dur.as_millis() as u64;
                        (ms >= 1_000).then_some((t, ms))
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            for (t, ms) in probed {
                core.backfill_duration(&t, ms);
            }
        });
    }

    /// The backend could not start: a waiting song gives up.
    pub fn on_backend_failed(&self) {
        let waiting = std::mem::take(&mut self.st().pending_start);
        if waiting {
            {
                let mut st = self.st();
                st.resolving = false;
                st.player_stale = true;
                st.error = Some("offline".into());
            }
            if let Some(p) = &self.player {
                p.stop();
            }
            self.toast_key("status.backend_offline", "info");
            self.emit_player();
        }
    }

    /// The current song cannot play (no source, or the player refused it):
    /// go on with the next one instead of stopping. Not where someone else
    /// decides what plays (jam guest, another device), not after
    /// `MAX_SKIPS` failures in a row and not when switched off in
    /// Settings > Playback. `true` if the next song was started.
    fn skip_unplayable(self: &Arc<Self>, detail: Option<&str>) -> bool {
        let (on, streak) = {
            let st = self.st();
            (st.config.playback.skip_unplayable, st.skip_streak)
        };
        if !on || crate::account::controlling(self) || crate::jam::skip_blocked(self) || streak >= MAX_SKIPS {
            return false;
        }
        let (failed, next) = {
            let mut st = self.st();
            let Some(failed) = st.current.clone() else { return false };
            let Some(next) = st.queue.skip_next().cloned() else { return false };
            // Repeat one, or a list of just this song: nothing else to go to.
            if glyph_core::dedupe::track_key(&next) == glyph_core::dedupe::track_key(&failed) {
                return false;
            }
            st.skip_streak += 1;
            (failed, next)
        };
        self.toast_skipped(&failed.title, detail);
        self.start_track(next);
        true
    }

    /// Where the current song stands while the player still plays it, so a
    /// fresh source goes on from there instead of starting it over. Not
    /// under `st` (lock order jam -> out -> st).
    fn playing_position(&self) -> Option<Duration> {
        let ps = self.player_state()?;
        let cur = self.st().current.clone()?;
        let same = ps.track.as_ref().is_some_and(|t| t.id == cur.id && t.source == cur.source);
        let live = !matches!(ps.status, glyph_audio::Status::Ended | glyph_audio::Status::Idle);
        (same && live && ps.position >= Duration::from_secs(2)).then_some(ps.position)
    }

    /// The local player holds no song right now (it refused to start one).
    fn player_idle(&self) -> bool {
        self.player.as_ref().map(|p| p.state().status) == Some(glyph_audio::Status::Idle)
    }

    /// The player reported an error (src/app/poll.rs).
    pub(super) fn on_player_error(self: &Arc<Self>, e: String) {
        use glyph_errors::codes;
        tracing::warn!(error = %e, "player error");
        let refused = glyph_audio::link_refused(&e);
        let server_refused = glyph_audio::http::server_refused(&e);
        let fallback = if server_refused { codes::GX_SRV_021 } else { codes::GX_PLAY_012 };
        let err_code = glyph_core::errors::classify_message(&e, fallback);
        let interrupted = transient_net_error(&e) || matches!(err_code,
            codes::GX_PLAY_011 | codes::GX_PLAY_028 | codes::GX_PLAY_029 | codes::GX_PLAY_030 |
            codes::GX_PLAY_031 | codes::GX_PLAY_032 | codes::GX_PLAY_033 | codes::GX_PLAY_034
        );
        let renew_access = matches!(err_code, codes::GX_AUTH_001 | codes::GX_AUTH_002 | codes::GX_AUTH_017);
        if (refused || server_refused || interrupted) && err_code != codes::GX_PLAY_028
            && self.retry_stream(renew_access, server_refused)
        {
            tracing::info!("audio stream failed, resolving a fresh source");
            return;
        }
        crate::account::player_error(self, &e);
        // The server itself turned the song down or is out (YouTube off,
        // account blocked, limit): the song is fine and the next one would
        // fail the same way, so neither mark it nor skip ahead.
        if server_refused {
            let tagged = glyph_errors::append_code(&e, err_code);
            let ended = self.player_state().is_some_and(|s| s.status == glyph_audio::Status::Ended);
            {
                let mut st = self.st();
                st.error = Some(tagged.clone());
                st.player_stale |= ended;
            }
            // The server or its Companion is out: say that, not "HTTP 502".
            let down = matches!(err_code, codes::GX_SRV_009 | codes::GX_SRV_021 | codes::GX_CMP_005 | codes::GX_CMP_007);
            let key = if down { "toast.server_song_down" } else { "toast.player_error" };
            self.toast_vars(key, json!({ "e": tagged }), "info");
            self.emit_player();
            return;
        }
        if !refused && !interrupted && !output_error(&e) && self.repair_broken_file(&e) {
            tracing::info!("broken local file dropped, playing online: {e}");
            return;
        }
        let resolving = self.st().resolving;
        if !refused && !output_error(&e)
            && !resolving
            && !interrupted
            && glyph_core::connectivity::platform_online() != Some(false)
        {
            if let Some(cur) = self.st().current.clone() {
                if self.backend().is_none_or(|b| !b.has_local_file(&cur)) {
                    self.mark_unavailable(&cur, true, Some("stream_failed"));
                }
            }
        }
        // A temporary source failure can affect every song in the queue.
        // Only skip a genuinely unplayable song that never started.
        if !refused && !interrupted && !output_error(&e) && !resolving && self.player_idle()
            && glyph_core::connectivity::platform_online() != Some(false) && self.skip_unplayable(Some(&e))
        {
            tracing::warn!("playback error, skipped: {e}");
            return;
        }
        let ended = self.player_state().is_some_and(|s| s.status == glyph_audio::Status::Ended);
        let tagged = glyph_errors::append_code(&e, err_code);
        if output_error(&e) || self.player_idle() || ended {
            let mut st = self.st();
            st.error = Some(tagged.clone());
            if ended {
                st.player_stale = true;
            }
        }
        self.toast_vars("toast.player_error", json!({ "e": tagged }), "info");
        self.emit_player();
    }

    /// Refresh once per interruption. A long song can outlive several
    /// signed links, but a broken source must not loop on the same bytes.
    fn retry_stream(self: &Arc<Self>, renew_access: bool, server_refused: bool) -> bool {
        let Some(backend) = self.backend() else { return false };
        let Some(failed) = self.player.as_ref().map(|p| p.state()) else { return false };
        let Some(failed_track) = failed.track else { return false };
        let (current, key, seq) = {
            let mut st = self.st();
            let Some(cur) = st.current.clone() else { return false };
            let key = glyph_core::dedupe::track_key(&cur);
            if st.resolving || st.player_stale || st.loaded_track.as_ref().is_none_or(|(seq, source, id)| {
                *seq != st.playback_seq || *source != failed_track.source || *id != failed_track.id
            }) {
                return false;
            }
            // If the server refuses a refreshed YouTube link too, switch
            // once to the device's extractor. The backend only allows this
            // on the official server and when local playback is available.
            // A link prepared before the Companion went out: YouTube already
            // runs here, so this song only needs a new source (once).
            let old_link = server_refused && st.stream_refresh_at.is_none() && glyph_core::outage::companion_out();
            let repeated = st.stream_refresh_at.is_some_and(|at| failed.position.saturating_sub(at) < Duration::from_secs(30));
            if server_refused || repeated {
                if failed.is_preview || failed_track.source != glyph_protocol::ProviderId::YouTube
                    || !(old_link || backend.youtube_here_instead())
                {
                    return false;
                }
            }
            st.stream_refresh_at = Some(failed.position);
            (cur, key, st.playback_seq)
        };
        let core = self.clone();
        crate::rt::spawn(async move {
            // The catalog track and the resolved stream can have different
            // providers. Only a real preview should retry as a preview.
            let r = if !failed.is_preview {
                backend.refresh_source(&current, renew_access).await.map(|r| r.filter(|res| {
                    !matches!(res.source, glyph_protocol::PlaybackSource::Preview { .. })
                }))
            } else {
                match backend.refresh_preview(&current).await {
                    Ok(Some(r)) => Ok(Some(r)),
                    _ => backend.resolve(&current).await,
                }
            };
            match r {
                Ok(Some(res)) => {
                    // Ordered with prepare_switch under the same lock. The
                    // decoder also checks for a gapless promotion.
                    let mut st = core.st();
                    if st.playback_seq == seq && !st.player_stale {
                        if let Some(player) = &core.player {
                            st.loaded_track = Some((seq, res.track.source, res.track.id.clone()));
                            player.refresh_stream(failed_track, res.track, res.source);
                        }
                    }
                }
                other => core.reload_after_repair(seq, &key, other),
            }
        });
        true
    }

    /// `true` if the current song played from a local file that cannot be
    /// decoded (truncated or damaged download / cached stream): the file is
    /// dropped, the song plays online instead and a damaged download is
    /// fetched again (once; a second broken copy is only removed).
    fn repair_broken_file(self: &Arc<Self>, error: &str) -> bool {
        // Only file problems; a missing audio device must not cost a download.
        const FILE_ERRORS: [&str; 6] =
            ["cannot open stream", "unsupported audio format", "unsupported codec", "read error", "stream error", "decode error"];
        if !FILE_ERRORS.iter().any(|p| error.starts_with(p)) {
            return false;
        }
        let Some(backend) = self.backend() else { return false };
        let (current, key, seq) = {
            let st = self.st();
            let Some(cur) = st.current.clone() else { return false };
            let key = glyph_core::dedupe::track_key(&cur);
            if st.repaired_file.as_deref() == Some(key.as_str()) {
                return false;
            }
            (cur, key, st.playback_seq)
        };
        let at = self.playing_position();
        let Some(kind) = backend.forget_broken_file(&current) else { return false };
        let again = {
            let mut st = self.st();
            st.repaired_file = Some(key.clone());
            // Broken midway: online it goes on from here.
            st.resume_at = at;
            kind == glyph_core::BrokenFile::Download && st.redownloaded_broken.insert(key.clone())
        };
        tracing::warn!(track = %key, ?kind, "playback: local file broken, dropped it");
        if kind == glyph_core::BrokenFile::Download {
            if again {
                self.toast_key("toast.dl_broken_retry", "info");
                crate::storage::download_tracks(self, vec![current.clone()], true);
            } else {
                self.toast_key("toast.dl_broken_removed", "info");
            }
            self.emit_library();
        }
        let core = self.clone();
        crate::rt::spawn(async move {
            let r = backend.resolve(&current).await;
            core.reload_after_repair(seq, &key, r);
        });
        true
    }

    /// A fresh source for the current song after a repair: load it.
    fn reload_after_repair(self: &Arc<Self>, seq: u64, key: &str, r: anyhow::Result<Option<glyph_core::Resolved>>) {
        {
            let st = self.st();
            if st.playback_seq != seq
                || st.current.as_ref().map(glyph_core::dedupe::track_key).as_deref() != Some(key)
            {
                return;
            }
        }
        match r {
            Ok(Some(res)) => {
                if !self.output_load(seq, res) {
                    return;
                }
            }
            Ok(None) => self.toast_key("toast.no_source", "info"),
            Err(e) => self.toast_vars("toast.resolve_error", json!({ "e": e.to_string() }), "info"),
        }
        self.emit_player();
    }
}

/// A problem of the audio output itself: every song would fail the same
/// way, so skipping to the next one does not help.
fn output_error(e: &str) -> bool {
    ["no audio output device", "audio output not available", "The selected audio output", "stream error: cannot start decoder"]
        .iter().any(|p| e.starts_with(p))
}

/// A failed resolve as a toast key with values: the known YouTube cases get
/// their own sentence instead of the raw (English) error.
fn resolve_error(e: &str) -> (&'static str, Value) {
    if e.contains(glyph_core::ERR_NOT_ON_YOUTUBE) {
        ("toast.not_on_youtube", Value::Null)
    } else if e.contains(glyph_core::ERR_YOUTUBE_FAILED) {
        ("toast.youtube_failed", Value::Null)
    } else {
        ("toast.resolve_error", json!({ "e": e }))
    }
}

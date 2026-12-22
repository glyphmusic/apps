//! Playback on other devices signed into the same account.

use super::*;

impl Acct {
    pub(super) fn reset_remote(&self, g: &mut Inner) {
        g.outputs.clear();
        g.target = None;
        g.live = None;
        g.live_inbox.clear();
        g.live_closed = false;
        g.live_since = None;
        g.live_states = false;
        g.live_ready = false;
        g.live_connecting = false;
        g.live_checked = None;
        g.live_failures = 0;
        g.reported = None;
        g.state_at = None;
        g.seen.clear();
        g.transfer_ack = None;
        g.transfer_ack_at = None;
        g.transfer_to = None;
        g.error = None;
        g.error_at = None;
        g.playing_hint = None;
        g.position_hint = None;
        g.volume_hint = None;
        g.pending_volume = None;
        g.last_volume_sent = None;
        g.volume_timer_armed = false;
        g.audio_fx_hint = None;
        g.pending_audio_fx = None;
        g.last_audio_fx_sent = None;
        g.audio_fx_timer_armed = false;
        g.failures = 0;
        g.missing_since = None;
        g.checked = None;
        g.received = None;
        g.busy = false;
        g.commands.clear();
        g.resume = None;
    }

    fn drop_live(g: &mut Inner) {
        g.live = None;
        g.live_closed = false;
        g.live_since = None;
        g.live_states = false;
        g.live_ready = false;
        g.reported = None;
    }

    pub(super) fn output_position(&self, g: &Inner, o: &Output) -> Duration {
        let is_target = g.target.as_ref() == Some(&o.device.id);
        let playing = if is_target {
            g.playing_hint.filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC).map_or(o.state.playing, |(p, _)| p)
        } else {
            o.state.playing
        };
        let cap = o.state.duration_ms.map(Duration::from_millis).unwrap_or(Duration::MAX);
        if is_target {
            if let Some((ms, at)) = g.position_hint.filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC) {
                let elapsed = if playing { at.elapsed().min(POSITION_RUN_ON) } else { Duration::ZERO };
                return (Duration::from_millis(ms) + elapsed).min(cap);
            }
        }
        let speed = g
            .audio_fx_hint
            .filter(|(_, at)| at.elapsed() < OUTPUT_OPTIMISTIC)
            .map_or(o.state.audio_fx, |(fx, _)| fx)
            .map_or(1.0, |fx| fx.speed.clamp(0.5, 2.0));
        let elapsed = if playing {
            let raw = g.state_at.map(|at| at.elapsed().min(POSITION_RUN_ON)).unwrap_or_default();
            Duration::from_secs_f64(raw.as_secs_f64() * speed as f64)
        } else {
            Duration::ZERO
        };
        (Duration::from_millis(o.state.position_ms) + elapsed).min(cap)
    }

    /// This app's state as the other devices see it.
    fn own_state(&self, controlling: bool) -> PlayState {
        let ps = self.core.player_state();
        let (current, resolving, volume, upcoming, manual_len, context, shuffle, repeat) = {
            let st = self.core.st();
            if controlling {
                (None, false, st.config.player.volume, Vec::new(), 0, None, false, String::new())
            } else {
                let upcoming: Vec<Track> = st
                    .queue
                    .upcoming()
                    .into_iter()
                    .take(glyph_protocol::playback::MAX_SYNC_UPCOMING)
                    .cloned()
                    .collect();
                let manual_len = st.queue.manual_len().min(upcoming.len());
                (
                    st.current.clone(),
                    st.resolving,
                    st.config.player.volume,
                    upcoming,
                    manual_len,
                    st.context.clone(),
                    st.queue.shuffle(),
                    crate::dto::repeat_name(st.queue.repeat()).to_string(),
                )
            }
        };
        let playing = ps.as_ref().is_some_and(|s| s.status == Status::Playing);
        let audio_fx = if controlling {
            None
        } else {
            let fx = glyph_audio::fx::get();
            let w = AudioFx {
                speed: fx.speed,
                pitch_st: fx.pitch_st,
                link_speed_pitch: fx.link_speed_pitch,
                reverb_enabled: fx.reverb_enabled,
                reverb_mix: if fx.reverb_enabled { fx.reverb_mix } else { 0.0 },
            };
            (!w.is_neutral()).then_some(w)
        };
        PlayState {
            acknowledgements: true,
            live_commands: true,
            track: current,
            // A song being found counts as playing.
            playing: !controlling && (playing || (resolving && !crate::jam::hold_play())),
            position_ms: if controlling { 0 } else { ps.as_ref().map_or(0, |s| s.position.as_millis() as u64) },
            duration_ms: if controlling { None } else { ps.as_ref().and_then(|s| s.duration).map(|d| d.as_millis() as u64) },
            volume: ps.as_ref().map_or(volume, |s| s.volume),
            available: !JAM_ACTIVE.load(Ordering::Relaxed) && !controlling,
            upcoming,
            manual_len,
            context,
            shuffle,
            repeat,
            jam: self.own_jam(),
            audio_fx,
        }
    }

    /// This app's Jam for a desktop relaying it to Discord: only while Discord
    /// status is on here and goes through Desktop relay; the Join link only
    /// with "Share Jam join button" on.
    fn own_jam(&self) -> Option<glyph_protocol::playback::JamParty> {
        let (relay, invite) = {
            let st = self.core.st();
            let i = &st.config.integrations;
            (i.discord_presence && i.discord_mobile_mode != "direct", i.discord_jam_invite)
        };
        // Desktops talk to Discord themselves.
        if !relay || cfg!(any(target_os = "windows", target_os = "macos", target_os = "linux")) {
            return None;
        }
        crate::jam::discord_party().map(|(id, members, max, link)| glyph_protocol::playback::JamParty {
            id,
            members,
            max,
            join_url: invite.then_some(link),
        })
    }

    fn ack(self: &Arc<Self>, id: String, error: Option<String>) {
        let Some(b) = self.core.backend() else { return };
        crate::rt::spawn(async move {
            if let Err(e) = b.playback_ack(Receipt { id, done: true, error }).await {
                tracing::info!("playback acknowledgement: {e:#}");
            }
        });
    }

    pub(super) fn finish_transfer(self: &Arc<Self>, error: Option<String>) {
        let id = {
            let mut g = self.g();
            g.transfer_ack_at = None;
            let id = g.transfer_ack.take();
            if let Some(id) = &id {
                g.seen.insert(id.clone(), error.clone());
            }
            id
        };
        if let Some(id) = id {
            self.ack(id, error);
        }
    }

    fn connect_live(self: &Arc<Self>) {
        {
            let mut g = self.g();
            let backoff = match g.live_failures {
                0 => Duration::from_secs(3),
                1 => Duration::from_secs(8),
                _ => Duration::from_secs(15),
            };
            if g.live.is_some() || g.live_connecting || g.live_checked.is_some_and(|at| at.elapsed() < backoff) {
                return;
            }
            g.live_connecting = true;
            g.live_checked = Some(Instant::now());
        }
        let Some(b) = self.core.backend() else { return };
        let owner = b.account();
        let me = self.clone();
        crate::rt::spawn(async move {
            let result = b.playback_live().await;
            let mut wake_now = false;
            {
                let mut g = me.g();
                g.live_connecting = false;
                if b.account() != owner {
                    return;
                }
                match result {
                    Ok(PlaybackLive { mut events, reports, commands }) => {
                        g.live = Some(LiveLine { reports, commands });
                        g.live_closed = false;
                        g.live_failures = 0;
                        g.live_since = Some(Instant::now());
                        g.live_states = false;
                        g.live_ready = false;
                        // The new line hears this app's state first thing; commands
                        // sent while it was down are fetched now.
                        g.reported = None;
                        g.checked = None;
                        wake_now = true;
                        let me2 = me.clone();
                        crate::rt::spawn(async move {
                            while let Some(ev) = events.recv().await {
                                me2.g().live_inbox.push(ev);
                                me2.playback_wake.notify_one();
                            }
                            me2.g().live_closed = true;
                            me2.playback_wake.notify_one();
                        });
                    }
                    Err(_) => {
                        g.live_failures = g.live_failures.saturating_add(1);
                    }
                }
            }
            if wake_now {
                me.playback_wake.notify_one();
            }
        });
    }

    fn send_control_locked(&self, g: &mut Inner, target: String, command: Command) {
        if g.signing_out {
            return;
        }
        // Fast path: send directly over WebSocket when both server and target support it.
        let ws_ok = !command.requires_confirm()
            && g.live_ready
            && g.outputs
                .iter()
                .any(|o| o.device.id == target && o.online && o.state.available && o.state.live_commands);
        if ws_ok {
            if let Some(live) = g.live.as_ref() {
                if live.commands.try_send((target.clone(), command.clone())).is_ok() {
                    return;
                }
            }
        }
        if let Some(b) = self.core.backend() {
            let rx = b.playback_send(PlaySend { target, command, request_id: None });
            g.commands.push(rx);
        }
    }

    pub(super) fn control(self: &Arc<Self>, command: Command) -> bool {
        let mut g = self.g();
        let Some(target) = g.target.clone() else { return false };
        // The device reports back with its next live state: show the wish now.
        let mut deferred = false;
        match &command {
            Command::Play => g.playing_hint = Some((true, Instant::now())),
            Command::Pause | Command::Stop => g.playing_hint = Some((false, Instant::now())),
            Command::Seek { position_ms } => g.position_hint = Some((*position_ms, Instant::now())),
            Command::Volume { volume } => {
                g.volume_hint = Some((*volume, Instant::now()));
                if g.last_volume_sent.is_some_and(|at| at.elapsed() < VOLUME_COALESCE) {
                    g.pending_volume = Some((target.clone(), *volume));
                    if !g.volume_timer_armed {
                        g.volume_timer_armed = true;
                        let wake = self.playback_wake.clone();
                        crate::rt::spawn(async move {
                            tokio::time::sleep(VOLUME_COALESCE).await;
                            wake.notify_one();
                        });
                    }
                    deferred = true;
                } else {
                    g.pending_volume = None;
                    g.last_volume_sent = Some(Instant::now());
                }
            }
            Command::AudioFx { speed, pitch_st, link_speed_pitch, reverb_enabled, reverb_mix } => {
                let fx = AudioFx {
                    speed: *speed,
                    pitch_st: *pitch_st,
                    link_speed_pitch: *link_speed_pitch,
                    reverb_enabled: *reverb_enabled,
                    reverb_mix: *reverb_mix,
                };
                let opt = (!fx.is_neutral()).then_some(fx);
                g.audio_fx_hint = Some((opt, Instant::now()));
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    o.state.audio_fx = opt;
                }
                if g.last_audio_fx_sent.is_some_and(|at| at.elapsed() < VOLUME_COALESCE) {
                    g.pending_audio_fx = Some((target.clone(), fx));
                    if !g.audio_fx_timer_armed {
                        g.audio_fx_timer_armed = true;
                        let wake = self.playback_wake.clone();
                        crate::rt::spawn(async move {
                            tokio::time::sleep(VOLUME_COALESCE).await;
                            wake.notify_one();
                        });
                    }
                    deferred = true;
                } else {
                    g.pending_audio_fx = None;
                    g.last_audio_fx_sent = Some(Instant::now());
                }
            }
            Command::Next | Command::Previous | Command::QueueJump { .. } => {
                g.position_hint = None;
            }
            Command::Shuffle { on } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    o.state.shuffle = *on;
                }
            }
            Command::Repeat { mode } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    o.state.repeat = mode.clone();
                }
            }
            Command::QueueRemove { index } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    if *index < o.state.upcoming.len() {
                        o.state.upcoming.remove(*index);
                        if *index < o.state.manual_len {
                            o.state.manual_len = o.state.manual_len.saturating_sub(1);
                        }
                    }
                }
            }
            Command::QueueMove { from, to } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    if *from < o.state.upcoming.len() && *to < o.state.upcoming.len() && from != to {
                        let item = o.state.upcoming.remove(*from);
                        o.state.upcoming.insert(*to, item);
                    }
                }
            }
            Command::QueueClear => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    o.state.upcoming.clear();
                    o.state.manual_len = 0;
                }
            }
            Command::QueueAdd { tracks, next } => {
                if let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == target) {
                    if *next {
                        for t in tracks.iter().rev() {
                            o.state.upcoming.insert(0, t.clone());
                        }
                        o.state.manual_len = o.state.manual_len.saturating_add(tracks.len());
                    } else {
                        let pos = o.state.manual_len.min(o.state.upcoming.len());
                        for (offset, t) in tracks.iter().enumerate() {
                            o.state.upcoming.insert(pos + offset, t.clone());
                        }
                        o.state.manual_len = o.state.manual_len.saturating_add(tracks.len());
                    }
                    o.state.upcoming.truncate(glyph_protocol::playback::MAX_SYNC_UPCOMING);
                    o.state.manual_len = o.state.manual_len.min(o.state.upcoming.len());
                }
            }
            _ => {}
        }
        if !deferred {
            self.send_control_locked(&mut g, target, command);
        }
        drop(g);
        self.core.emit_player();
        self.core.emit_queue();
        true
    }

    pub(super) fn select_output(self: &Arc<Self>, id: String) {
        let track = {
            let mut g = self.g();
            if !g.outputs.iter().any(|o| o.device.id == id && !o.device.current && o.online && o.state.available) {
                return;
            }
            g.target = Some(id.clone());
            g.error = None;
            g.error_at = None;
            g.missing_since = None;
            g.playing_hint = None;
            g.position_hint = None;
            g.volume_hint = None;
            g.pending_volume = None;
            g.audio_fx_hint = None;
            g.pending_audio_fx = None;
            g.outputs.iter().find(|o| o.device.id == id).and_then(|o| o.state.track.clone())
        };
        self.playback_wake.notify_one();
        crate::discover::flush_stats(&self.core);
        if let Some(p) = &self.core.player {
            p.pause();
        }
        // MPD and a network device stop: one output at a time.
        crate::jam::release_outputs(&self.core);
        self.core.st().current = track;
        self.core.emit_player();
        self.core.emit_queue();
        devices_changed();
    }

    pub(super) fn connect_output(self: &Arc<Self>, id: String) {
        let (theirs, busy) = {
            let g = self.g();
            (
                g.outputs.iter().find(|o| o.device.id == id).is_some_and(|o| o.state.playing && o.state.track.is_some()),
                g.transfer_to.is_some() || g.target.as_ref() == Some(&id),
            )
        };
        if busy {
            return;
        }
        let playing = self.core.player_state().is_some_and(|s| s.status == Status::Playing);
        if self.core.st().current.is_none() || (theirs && !playing) {
            self.select_output(id);
        } else {
            self.transfer_output(id);
        }
    }

    /// Moves this queue and position to a signed-in app; stops here once accepted.
    fn transfer_output(self: &Arc<Self>, id: String) {
        let Some(b) = self.core.backend() else { return };
        let owner = b.account();
        let Some(track) = self.core.st().current.clone() else {
            self.select_output(id);
            return;
        };
        // Controlling another device: its song and upcoming queue move on, and
        // that device stops afterwards.
        let previous = self.g().target.clone();
        let mut tracks = vec![track];
        if let Some(prev_id) = &previous {
            let g = self.g();
            if let Some(o) = g.outputs.iter().find(|o| &o.device.id == prev_id) {
                tracks.extend(o.state.upcoming.iter().take(99).cloned());
            }
        } else {
            tracks.extend(self.core.st().queue.upcoming().into_iter().take(99).cloned());
        }
        let position_ms = match (&previous, self.remote_position()) {
            (Some(_), Some(p)) => p.as_millis() as u64,
            _ => self.core.player_state().map_or(0, |s| s.position.as_millis() as u64),
        };
        let playing = match (&previous, self.g().outputs.iter().find(|o| Some(&o.device.id) == previous.as_ref())) {
            (Some(_), Some(o)) => o.state.playing,
            _ => self.core.player_state().is_some_and(|s| s.status == Status::Playing),
        };
        let send = PlaySend {
            request_id: None,
            target: id.clone(),
            command: Command::Transfer { tracks, index: 0, position_ms, playing },
        };
        {
            let mut g = self.g();
            g.transfer_to = Some(id.clone());
            g.error = None;
            g.error_at = None;
        }
        devices_changed();
        let me = self.clone();
        crate::rt::spawn(async move {
            let r = b.playback_command(send).await;
            if b.account() != owner {
                return;
            }
            me.g().transfer_to = None;
            match r {
                Ok(()) => {
                    if let Some(old) = previous.filter(|old| *old != id) {
                        let rx = b.playback_send(PlaySend { target: old, command: Command::Stop, request_id: None });
                        me.g().commands.push(rx);
                    }
                    me.select_output(id);
                }
                Err(e) => {
                    let mut g = me.g();
                    g.error = Some(e.to_string());
                    g.error_at = Some(id);
                }
            }
            devices_changed();
        });
    }

    fn remote_position(&self) -> Option<Duration> {
        let g = self.g();
        let o = g.outputs.iter().find(|o| Some(&o.device.id) == g.target.as_ref())?;
        Some(self.output_position(&g, o))
    }

    /// Back to this computer: the controlled device stops, its song and queue go on here.
    pub(super) fn use_local(self: &Arc<Self>) -> bool {
        if self.g().target.is_none() {
            return false;
        }
        let ms = self.remote_position().map_or(0, |p| p.as_millis() as u64);
        let (playing, upcoming, context) = {
            let g = self.g();
            g.outputs
                .iter()
                .find(|o| Some(&o.device.id) == g.target.as_ref())
                .map_or((false, Vec::new(), None), |o| {
                    (o.state.playing, o.state.upcoming.clone(), o.state.context.clone())
                })
        };
        self.control(Command::Stop);
        {
            let mut g = self.g();
            g.target = None;
            g.playing_hint = None;
            g.position_hint = None;
            g.volume_hint = None;
            g.pending_volume = None;
            g.audio_fx_hint = None;
            g.pending_audio_fx = None;
        }
        self.playback_wake.notify_one();
        let track = self.core.st().current.take();
        if let Some(t) = track {
            self.g().resume = Some((ms, playing, Instant::now()));
            if upcoming.is_empty() {
                self.core.start_track(t);
            } else {
                let mut tracks = Vec::with_capacity(1 + upcoming.len());
                tracks.push(t);
                tracks.extend(upcoming);
                self.core.play_list(tracks, 0, context);
            }
        } else {
            self.core.emit_player();
            self.core.emit_queue();
        }
        devices_changed();
        true
    }

    /// A moved song starts at the position it had; paused when it was paused.
    pub(super) fn tick_resume(self: &Arc<Self>) {
        let Some((ms, playing, since)) = self.g().resume else { return };
        let (current, resolving) = {
            let st = self.core.st();
            (st.current.clone(), st.resolving)
        };
        if current.is_none() || since.elapsed() > Duration::from_secs(60) {
            self.g().resume = None;
            return;
        }
        if resolving {
            return;
        }
        let Some(ps) = self.core.player_state() else { return };
        if !matches!(ps.status, Status::Playing | Status::Paused) || !same_track(current.as_ref(), ps.track.as_ref()) {
            return;
        }
        self.g().resume = None;
        if ms > 0 {
            self.core.seek(ms as f64 / 1000.0);
        }
        if !playing {
            if let Some(p) = &self.core.player {
                p.pause();
            }
        }
        self.core.emit_player();
    }

    fn apply_command(self: &Arc<Self>, command: Command) {
        let core = &self.core;
        // A download sent from another device ("Download on another
        // device"): it never touches what plays here.
        if let Command::Download { tracks, from } = command {
            crate::storage::download_from_device(core, tracks, &from);
            return;
        }
        self.g().target = None;
        let is_playing = || core.player_state().is_some_and(|s| s.status == Status::Playing);
        match command {
            Command::Transfer { tracks, index, position_ms, playing } => {
                // The song plays on this computer, not on MPD / a device.
                crate::jam::use_local_output(core);
                self.g().resume = Some((position_ms, playing, Instant::now()));
                core.play_list(tracks, index, None);
            }
            // While a song is being found, set the wish directly.
            Command::Play => {
                if core.st().resolving {
                    crate::jam::set_hold(false);
                } else if !is_playing() {
                    core.toggle_play();
                }
            }
            Command::Pause => {
                if core.st().resolving {
                    crate::jam::set_hold(true);
                } else if is_playing() {
                    core.toggle_play();
                }
            }
            Command::Stop => {
                if !crate::jam::remote_stop() {
                    if let Some(p) = &core.player {
                        p.stop();
                    }
                }
                {
                    let mut st = core.st();
                    st.current = None;
                    st.restored_pos = None;
                    st.restored_duration = None;
                    st.resume_at = None;
                    st.hold_play = false;
                }
                core.playback_changed();
                core.emit_player();
            }
            Command::Next => core.next(false),
            Command::Previous => core.previous(),
            Command::Seek { position_ms } => core.seek(position_ms as f64 / 1000.0),
            Command::Volume { volume } => core.set_volume(volume),
            Command::Download { .. } => {}
            Command::QueueAdd { tracks, next } => core.queue_add(tracks, next),
            Command::QueueJump { index } => core.queue_jump_upcoming(index),
            Command::QueueRemove { index } => core.queue_remove_upcoming(index),
            Command::QueueMove { from, to } => core.queue_move_upcoming(from, to),
            Command::QueueClear => core.queue_clear(),
            Command::Shuffle { on } => core.set_shuffle(on),
            Command::Repeat { mode } => core.set_repeat(&mode),
            Command::AudioFx { speed, pitch_st, link_speed_pitch, reverb_enabled, reverb_mix } => {
                if let Some(p) = &core.player {
                    p.set_audio_fx(glyph_audio::fx::Params {
                        speed,
                        pitch_st,
                        link_speed_pitch,
                        reverb_enabled,
                        reverb_mix,
                    });
                }
                core.playback_changed();
                core.emit_player();
            }
        }
    }

    /// Something came over the live line.
    fn live_event(&self, g: &mut Inner, event: Live, incoming_cmds: &mut Vec<Command>) -> bool {
        match event {
            Live::Ready => {
                g.live_ready = true;
                false
            }
            Live::Command { command } => {
                if !JAM_ACTIVE.load(Ordering::Relaxed) && g.target.is_none() {
                    incoming_cmds.push(command);
                }
                false
            }
            Live::State { device, state } => {
                g.live_states = true;
                let Some(o) = g.outputs.iter_mut().find(|o| o.device.id == device) else {
                    // A device not in the list yet: the poll brings its name.
                    g.checked = None;
                    return false;
                };
                if o.device.current {
                    return false;
                }
                let prev_track = o.state.track.as_ref().map(|t| (t.source, t.id.clone()));
                o.online = true;
                o.state = state;
                if g.target.as_ref() == Some(&device) {
                    let (playing, pos, vol, track) = (o.state.playing, o.state.position_ms, o.state.volume, o.state.track.clone());
                    let next_track = track.as_ref().map(|t| (t.source, t.id.clone()));
                    g.missing_since = None;
                    g.state_at = Some(Instant::now());
                    self.core.st().current = track;
                    if g.playing_hint.is_some_and(|(p, _)| p == playing) {
                        g.playing_hint = None;
                    }
                    if prev_track != next_track || g.position_hint.is_some_and(|(ms, _)| ms.abs_diff(pos) < 2_500) {
                        g.position_hint = None;
                    }
                    if g.volume_hint.is_some_and(|(v, _)| (v - vol).abs() < 0.02) {
                        g.volume_hint = None;
                    }
                    let fx = o.state.audio_fx;
                    if g.audio_fx_hint.is_some_and(|(h, _)| match (h, fx) {
                        (None, None) => true,
                        (Some(a), Some(b)) => !a.differs(&b),
                        _ => false,
                    }) {
                        g.audio_fx_hint = None;
                    }
                }
                true
            }
            Live::McpWake => {
                crate::mcp_tools::wake_reconnect();
                false
            }
            Live::Receipt { .. } => false,
            // A command waits, or a device left the line: ask now.
            Live::Wake | Live::Gone { .. } | Live::Report { .. } | Live::Send { .. } => {
                g.checked = None;
                false
            }
        }
    }

    /// Twice a second: the live line, own state reports and the poll.
    pub(super) fn tick_outputs(self: &Arc<Self>) {
        let core = &self.core;
        let Some(b) = core.backend() else { return };
        // A moved song counts as received once it runs here.
        let ack_at = self.g().transfer_ack_at;
        if let Some(at) = ack_at {
            let (current, resolving) = {
                let st = core.st();
                (st.current.clone(), st.resolving)
            };
            let started = !resolving
                && self.g().resume.is_none()
                && core.player_state().is_some_and(|p| matches!(p.status, Status::Playing | Status::Paused) && same_track(current.as_ref(), p.track.as_ref()));
            if started || at.elapsed() > TRANSFER_ACK_MAX {
                self.finish_transfer(current.is_none().then(|| "Could not start playback on target device".to_string()));
            }
        }
        // Commands sent to the controlled device: errors show in its row.
        let errors: Vec<String> = {
            let mut g = self.g();
            let mut errors = Vec::new();
            g.commands.retain(|rx| match rx.try_recv() {
                Ok(Err(e)) => {
                    errors.push(e.to_string());
                    false
                }
                Ok(Ok(())) | Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
                Err(std::sync::mpsc::TryRecvError::Empty) => true,
            });
            if !errors.is_empty() {
                // Not carried out: the device's own report counts again.
                g.playing_hint = None;
                g.position_hint = None;
                g.volume_hint = None;
                g.audio_fx_hint = None;
                g.error = errors.last().cloned();
                g.error_at = g.target.clone();
            }
            // Flush any coalesced volume or audio FX drag once the throttle window elapses.
            if g.pending_volume.is_some() && g.last_volume_sent.is_none_or(|at| at.elapsed() >= VOLUME_COALESCE) {
                g.volume_timer_armed = false;
                if let Some((target, volume)) = g.pending_volume.take() {
                    g.last_volume_sent = Some(Instant::now());
                    self.send_control_locked(&mut g, target, Command::Volume { volume });
                }
            }
            if g.pending_audio_fx.is_some() && g.last_audio_fx_sent.is_none_or(|at| at.elapsed() >= VOLUME_COALESCE) {
                g.audio_fx_timer_armed = false;
                if let Some((target, fx)) = g.pending_audio_fx.take() {
                    g.last_audio_fx_sent = Some(Instant::now());
                    self.send_control_locked(
                        &mut g,
                        target,
                        Command::AudioFx {
                            speed: fx.speed,
                            pitch_st: fx.pitch_st,
                            link_speed_pitch: fx.link_speed_pitch,
                            reverb_enabled: fx.reverb_enabled,
                            reverb_mix: fx.reverb_mix,
                        },
                    );
                }
            }
            errors
        };
        if !errors.is_empty() {
            core.emit_player();
            devices_changed();
        }
        let (signed, blocked) = {
            let g = self.g();
            (b.account().is_some(), g.signing_out || g.merge_pending)
        };
        if !signed || blocked {
            let mut g = self.g();
            let had = !g.outputs.is_empty() || g.target.is_some();
            g.outputs.clear();
            g.target = None;
            Self::drop_live(&mut g);
            drop(g);
            if had {
                core.emit_queue();
                devices_changed();
            }
            return;
        }
        self.connect_live();
        // Events from the live line.
        let mut list_changed = false;
        let mut incoming_cmds = Vec::new();
        {
            let mut g = self.g();
            let events = std::mem::take(&mut g.live_inbox);
            if g.live_closed {
                Self::drop_live(&mut g);
            }
            for ev in events {
                list_changed |= self.live_event(&mut g, ev, &mut incoming_cmds);
            }
        }
        for cmd in incoming_cmds {
            self.apply_command(cmd);
        }
        if list_changed {
            core.emit_player();
            core.emit_queue();
            devices_changed();
        }
        self.report_state();
        // Poll interval: without the live line nothing wakes this app for a
        // command, so it asks more often. When the live line is healthy, rely
        // on push events and keep only a slow keepalive poll. In the
        // background each poll wakes the phone's radio, and the server counts
        // a device with an open line as online without them.
        let hidden = core.is_ui_hidden();
        let playing = core.player_state().is_some_and(|s| s.status == Status::Playing);
        let (skip, owner_state) = {
            let g = self.g();
            let controlling = g.target.is_some();
            let has_peers = g.outputs.iter().any(|o| !o.device.current);
            let live_ok = g.live.is_some() && (g.live_states || g.live_ready);
            let interval = if g.transfer_to.is_some() {
                2
            } else if (DEVICES_OPEN.load(Ordering::Relaxed) || controlling) && !live_ok {
                2
            } else if hidden {
                if live_ok {
                    600
                } else if g.live.is_some() {
                    90
                } else {
                    // Below the server's COMMAND_TTL (30 s) and PRESENCE_TTL
                    // (45 s), or commands expire before they are fetched.
                    20
                }
            } else if live_ok || (g.live.is_some() && !has_peers) {
                LIVE_POLL
            } else if !has_peers && g.received.is_some() {
                30
            } else if playing {
                5
            } else if g.live.is_none() {
                6
            } else {
                15
            };
            (g.busy || g.checked.is_some_and(|at| at.elapsed() < Duration::from_secs(interval)), controlling)
        };
        if skip {
            return;
        }
        {
            let mut g = self.g();
            g.checked = Some(Instant::now());
            g.busy = true;
        }
        let owner = b.account();
        let state = self.own_state(owner_state);
        let me = self.clone();
        crate::rt::spawn(async move {
            let result = b.playback_poll(state).await;
            me.g().busy = false;
            if b.account() != owner || me.g().signing_out {
                return;
            }
            me.after_poll(result);
        });
    }

    /// Own state over the live line when it changed.
    fn report_state(&self) {
        let controlling = {
            let g = self.g();
            if g.live.is_none() || g.signing_out {
                return;
            }
            g.target.is_some()
        };
        let state = self.own_state(controlling);
        let mut g = self.g();
        if g.live.is_none() || g.signing_out {
            return;
        }
        let changed = g.reported.as_ref().is_none_or(|(old, at)| old.differs(&state, at.elapsed().as_millis() as u64));
        if !changed {
            return;
        }
        // Full (a report still on its way): the next tick tries again.
        if g.live.as_ref().is_some_and(|l| l.reports.try_send(state.clone()).is_ok()) {
            g.reported = Some((state, Instant::now()));
        }
    }

    fn after_poll(self: &Arc<Self>, result: anyhow::Result<glyph_protocol::playback::Poll>) {
        let core = &self.core;
        let had_target = self.g().target.is_some();
        let mut run: Vec<Command> = Vec::new();
        let mut deliveries = Vec::new();
        let stale;
        {
            let mut g = self.g();
            match result {
                Ok(poll) => {
                    // With the live line up since the last poll, a waiting
                    // command woke this app at once: it is fresh.
                    let live_through = g.live_since.zip(g.received).is_some_and(|(since, last)| since <= last);
                    stale = !live_through && g.received.is_none_or(|at| at.elapsed() > STALE_POLL);
                    if g.failures >= POLL_FAILURES {
                        g.error = None;
                    }
                    g.failures = 0;
                    let mut devices = poll.devices;
                    // The controlled device missed a report: keep what it said last.
                    if let Some(id) = g.target.clone() {
                        if let (Some(new), Some(old)) = (devices.iter_mut().find(|o| o.device.id == id && !o.online), g.outputs.iter().find(|o| o.device.id == id)) {
                            new.state = old.state.clone();
                        }
                    }
                    g.outputs = devices;
                    g.received = Some(Instant::now());
                    g.state_at = Some(Instant::now());
                    if let Some(id) = g.target.clone() {
                        let found = g.outputs.iter().find(|o| o.device.id == id).map(|o| (o.online, o.state.playing, o.state.position_ms, o.state.volume, o.state.track.clone(), o.state.audio_fx));
                        match found {
                            Some((true, playing, pos, vol, track, fx)) => {
                                g.missing_since = None;
                                core.st().current = track;
                                if g.playing_hint.is_some_and(|(p, _)| p == playing) {
                                    g.playing_hint = None;
                                }
                                if g.position_hint.is_some_and(|(ms, _)| ms.abs_diff(pos) < 2_500) {
                                    g.position_hint = None;
                                }
                                if g.volume_hint.is_some_and(|(v, _)| (v - vol).abs() < 0.02) {
                                    g.volume_hint = None;
                                }
                                if g.audio_fx_hint.is_some_and(|(h, _)| match (h, fx) {
                                    (None, None) => true,
                                    (Some(a), Some(b)) => !a.differs(&b),
                                    _ => false,
                                }) {
                                    g.audio_fx_hint = None;
                                }
                            }
                            found => {
                                let since = *g.missing_since.get_or_insert_with(Instant::now);
                                if found.is_none() || since.elapsed() > OUTPUT_GRACE {
                                    g.target = None;
                                    g.missing_since = None;
                                    g.playing_hint = None;
                                    g.position_hint = None;
                                    g.volume_hint = None;
                                    g.pending_volume = None;
                                    g.audio_fx_hint = None;
                                    g.pending_audio_fx = None;
                                    core.st().current = None;
                                    g.error = Some(tr(core, "connect.account.offline"));
                                    g.error_at = None;
                                }
                            }
                        }
                    }
                    if !JAM_ACTIVE.load(Ordering::Relaxed) && !stale {
                        run = poll.commands;
                    }
                    deliveries = poll.deliveries;
                }
                Err(e) => {
                    // Short outages keep the list; only repeated failures clear it.
                    stale = false;
                    g.failures += 1;
                    if g.failures >= POLL_FAILURES {
                        g.error = Some(e.to_string());
                        g.error_at = None;
                        g.outputs.clear();
                    }
                }
            }
        }
        for command in run {
            self.apply_command(command);
        }
        for d in deliveries {
            let (is_ack, seen) = {
                let g = self.g();
                (g.transfer_ack.as_ref() == Some(&d.id), g.seen.get(&d.id).cloned())
            };
            if is_ack {
                continue;
            }
            if let Some(error) = seen {
                self.ack(d.id, error);
                continue;
            }
            let download = matches!(d.command, Command::Download { .. });
            let error = if stale {
                Some("Command expired".to_string())
            } else if !download && (JAM_ACTIVE.load(Ordering::Relaxed) || self.g().target.is_some()) {
                Some("Device is busy".to_string())
            } else {
                None
            };
            let transfer = matches!(d.command, Command::Transfer { .. });
            if error.is_none() {
                self.apply_command(d.command);
            }
            if transfer && error.is_none() {
                // A newer transfer replaces one still starting: that one is done.
                let old = {
                    let mut g = self.g();
                    let old = g.transfer_ack.replace(d.id);
                    if let Some(o) = &old {
                        g.seen.insert(o.clone(), None);
                    }
                    g.transfer_ack_at = Some(Instant::now());
                    old
                };
                if let Some(o) = old {
                    self.ack(o, None);
                }
            } else {
                self.g().seen.insert(d.id.clone(), error.clone());
                self.ack(d.id, error);
            }
        }
        {
            let mut g = self.g();
            while g.seen.len() > 256 {
                let Some(k) = g.seen.keys().next().cloned() else { break };
                g.seen.remove(&k);
            }
        }
        core.emit_player();
        if had_target || self.g().target.is_some() {
            core.emit_queue();
        }
        devices_changed();
    }
}

fn same_track(a: Option<&Track>, b: Option<&Track>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => track_key(a) == track_key(b) || glyph_core::dedupe::same_song(a, b),
        _ => false,
    }
}

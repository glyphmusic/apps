//! Follow the Jam host, synchronize playback and handle a host handover.

use super::host::host_loop;
use super::outputs::{remote_chosen, remote_send, wake_net};
use super::{
    bump, call, clear_remote, cur_gen, emit_jam, gone, is_playing, local_state, lock, lost,
    position, problem, reaction_key, rt, save_jam, set_live, toast, toast_info, unix_ms, Asked,
    Jam, LiveEnd, LIVE_RETRY,
};
use crate::controller::Core;
use crate::guard::guard;
use crate::mpd::Cmd;
use futures::future::{select, Either};
use glyph_audio::{BackendKind, PlayerState, Status};
use glyph_core::dedupe::{same_song, track_key};
use glyph_core::jam::Step;
use glyph_core::server_client::{JamLive, LiveEvent};
use glyph_core::Backend;
use glyph_protocol::jam::{Control, Live, Now, Op, Reaction, State, What};
use glyph_protocol::Track;
use serde_json::Value;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Guest: after starting a song or a jump, give the stream this long.
const SETTLE: Duration = Duration::from_secs(3);

/// Guest: follows the published state until the jam ends, pushed where the
/// server can, else by long polling.
pub(super) fn guest_loop(core: &Arc<Core>) {
    let Some(b) = core.backend() else { return };
    let Some((code, mut rev)) = lock(&rt().jam).jam.as_ref().map(|j| (j.code.clone(), j.state.rev)) else { return };
    let (core, gen) = (core.clone(), cur_gen());
    crate::rt::spawn(async move {
        let mut failures = 0u32;
        let mut live_at = Some(Instant::now());
        loop {
            if cur_gen() != gen {
                break;
            }
            if live_at.is_some_and(|t| t <= Instant::now()) {
                match guest_live(&core, &b, gen, &code, &mut rev).await {
                    LiveEnd::Stop => break,
                    LiveEnd::Again => continue,
                    LiveEnd::Later => live_at = Some(Instant::now() + LIVE_RETRY),
                    LiveEnd::Never => live_at = None,
                }
            }
            let r = call(b.jam_state(&code, rev)).await;
            match guest_got(&core, gen, r, &mut rev) {
                Asked::Done => failures = 0,
                Asked::Over => break,
                Asked::Failed => {
                    failures += 1;
                    tokio::time::sleep(Duration::from_secs((1u64 << failures.min(5)).min(30))).await;
                }
            }
        }
    });
}

/// Guest on push. While the host is not on push too (an older app, or
/// gone), it also long polls: that is how it learns that the host is
/// offline and when to take over.
async fn guest_live(core: &Arc<Core>, b: &Backend, gen: u64, code: &str, rev: &mut u64) -> LiveEnd {
    let JamLive { events: mut rx, outgoing } = match call(b.jam_live(code)).await {
        Ok(live) => live,
        Err((c, msg)) => {
            tracing::info!("jam live: {msg}");
            return LiveEnd::refused(c.as_deref());
        }
    };
    set_live(gen, Some(outgoing));
    // What was published before the socket was open.
    let r = call(b.jam_state(code, 0)).await;
    if guest_got(core, gen, r, rev) == Asked::Over {
        set_live(gen, None);
        return LiveEnd::Stop;
    }
    let mut host_live = false;
    let end = loop {
        let ev = if host_live {
            rx.recv().await
        } else {
            match select(Box::pin(rx.recv()), Box::pin(call(b.jam_state(code, *rev)))).await {
                Either::Left((ev, _)) => ev,
                Either::Right((r, _)) => {
                    match guest_got(core, gen, r, rev) {
                        Asked::Over => break LiveEnd::Stop,
                        Asked::Failed => tokio::time::sleep(Duration::from_secs(5)).await,
                        Asked::Done => {}
                    }
                    continue;
                }
            }
        };
        match ev {
            None => break LiveEnd::Later,
            Some(LiveEvent::Closed(c)) => break LiveEnd::closed(c),
            Some(LiveEvent::Msg(Live::Fallback)) => break LiveEnd::Never,
            Some(LiveEvent::Msg(Live::Ready)) => {
                if cur_gen() == gen {
                    if let Some(j) = lock(&rt().jam).jam.as_mut() {
                        j.live_ready = true;
                    }
                }
            }
            Some(LiveEvent::Msg(Live::State { state })) => {
                if guest_got(core, gen, Ok(*state), rev) == Asked::Over {
                    break LiveEnd::Stop;
                }
            }
            Some(LiveEvent::Msg(Live::Host { online })) => {
                host_live = online;
                if cur_gen() == gen {
                    if let Some(j) = lock(&rt().jam).jam.as_mut() {
                        j.host_live = online;
                        if online {
                            j.state.host_online = true;
                            j.host_gone = None;
                        }
                    }
                }
            }
            Some(LiveEvent::Msg(Live::Now { rev: r, now, server_ms })) => {
                if guest_now(core, gen, r, now, server_ms, rev) == Asked::Over {
                    break LiveEnd::Stop;
                }
            }
            Some(LiveEvent::Msg(Live::Ops | Live::Op { .. } | Live::SendOp { .. } | Live::PushNow { .. })) => {}
        }
    };
    set_live(gen, None);
    end
}

/// Pushed: only the host's position moved (revision `r`, or `0` for ephemeral WS seek).
fn guest_now(core: &Arc<Core>, gen: u64, r: u64, now: Now, server_ms: u64, rev: &mut u64) -> Asked {
    if cur_gen() != gen {
        return Asked::Over;
    }
    {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut() else { return Asked::Over };
        if r != 0 && r <= *rev {
            return Asked::Done;
        }
        if r > 0 {
            *rev = r;
            j.state.rev = r;
        }
        j.offset_ms = server_ms as i64 - unix_ms() as i64;
        if j.state.now.as_ref().map(|n| track_key(&n.track)) != Some(track_key(&now.track)) {
            j.unavailable = None;
        }
        j.state.now = Some(now);
        j.state.host_online = true;
        j.host_gone = None;
        j.synced_at = None;
    }
    sync(core);
    emit_jam(core);
    Asked::Done
}

/// A guest's answer about the state: shows it.
fn guest_got(core: &Arc<Core>, gen: u64, r: Result<State, (Option<String>, String)>, rev: &mut u64) -> Asked {
    if cur_gen() != gen {
        return Asked::Over;
    }
    match r {
        Ok(state) => {
            // An older state than the one shown (a slow answer) changes nothing.
            if state.rev >= *rev {
                *rev = state.rev;
                apply_state(core, state);
                emit_jam(core);
            }
            Asked::Done
        }
        Err((c, msg)) if gone(c.as_deref()) => {
            lost(core, problem(c.as_deref(), &msg));
            Asked::Over
        }
        Err((_, msg)) => {
            tracing::info!("jam: {msg}");
            Asked::Failed
        }
    }
}

fn apply_state(core: &Arc<Core>, state: State) {
    let fresh: Vec<(String, Reaction)>;
    {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut() else { return };
        j.offset_ms = state.server_ms as i64 - unix_ms() as i64;
        // Reactions of others since the last state pop up.
        fresh = state
            .feed
            .iter()
            .filter(|e| e.at_ms > j.feed_seen && e.who != j.me)
            .filter_map(|e| match e.what {
                What::React { reaction } => Some((e.who.clone(), reaction)),
                _ => None,
            })
            .collect();
        j.feed_seen = state.feed.iter().map(|e| e.at_ms).max().unwrap_or(j.feed_seen);
        if state.host_online {
            j.host_gone = None;
        } else if j.host_gone.is_none() {
            j.host_gone = Some(Instant::now());
        }
        let new_song = j.state.now.as_ref().map(|n| track_key(&n.track)) != state.now.as_ref().map(|n| track_key(&n.track));
        if new_song {
            j.unavailable = None;
        }
        j.state = state;
        j.synced_at = None;
    }
    for (who, r) in fresh {
        toast(core, reaction_key(r), Value::Null, Some(format!("@{who}")), "info");
    }
    mirror_queue(core);
    sync(core);
}

/// Intercepts a playback control of a guest: it goes to the host when
/// allowed, never plays here. `true` = handled.
pub(super) fn control(core: &Core, c: Control) -> bool {
    let allowed = {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut().filter(|j| !j.host) else { return false };
        let ok = j.state.perms.allows(&c);
        if ok {
            j.outbox.push(Op::Control { control: c });
            wake_net();
        }
        ok
    };
    if !allowed {
        toast_info(core, "jam.not_allowed");
    }
    true
}

/// The guest's queue shows the host's: the jam's songs, then the host's own
/// list.
pub(super) fn mirror_queue(core: &Core) {
    let (manual, after) = {
        let u = lock(&rt().jam);
        let Some(j) = u.jam.as_ref().filter(|j| !j.host) else { return };
        (j.state.queue.iter().map(|i| i.track.clone()).collect::<Vec<Track>>(), j.state.after.clone())
    };
    {
        let mut st = core.st();
        let same = {
            let have: Vec<String> = st.queue.upcoming().into_iter().map(track_key).collect();
            let want: Vec<String> = manual.iter().chain(after.iter()).map(track_key).collect();
            have == want && st.queue.manual_len() == manual.len()
        };
        if same {
            return;
        }
        guard(|| st.queue.mirror(manual, after));
    }
    core.emit_queue();
}

/// Listening at the host: the player shows the host's song and where it is,
/// nothing plays here. Returns the state to show.
pub(super) fn remote_state(core: &Core) -> Option<PlayerState> {
    let (track, source, playing, pos) = {
        let u = lock(&rt().jam);
        let j = u.jam.as_ref().filter(|j| !j.host && !j.listen_here)?;
        let now = j.state.now.as_ref()?;
        (now.track.clone(), now.resolved.as_ref().unwrap_or(&now.track).source, now.playing, Duration::from_millis(j.host_position().unwrap_or(0)))
    };
    let volume = {
        let mut st = core.st();
        if !st.current.as_ref().is_some_and(|c| same_song(c, &track)) {
            st.current = Some(track.clone());
            st.resolving = false;
            drop(st);
            core.emit_queue();
        }
        core.st().config.player.volume
    };
    Some(PlayerState {
        status: if playing { Status::Playing } else { Status::Paused },
        duration: track.duration_ms.map(Duration::from_millis),
        track: Some(track),
        provider: Some(source),
        backend: Some(BackendKind::Native),
        is_preview: false,
        position: pos,
        volume,
    })
}

/// Plays the host's song here (from the host's source when it can), at the
/// host's moment, playing or paused like the host.
pub(super) fn sync(core: &Core) {
    let (now, settling, host_pos, speed) = {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut().filter(|j| !j.host) else { return };
        j.synced_at = Some(Instant::now());
        if !j.listen_here {
            return;
        }
        let Some(now) = j.state.now.clone() else { return };
        (now, j.settle_until.is_some_and(|t| Instant::now() < t), j.host_position().unwrap_or(0), j.speed)
    };
    let (cur, resolving, restored) = {
        let st = core.st();
        (st.current.clone(), st.resolving, st.restored_pos.is_some())
    };
    let here = cur.as_ref().is_some_and(|c| same_song(c, &now.track)) && !restored;
    if !here {
        // The host's song is about to end and this app already went on to
        // the next one: the host follows in a moment.
        let ending = now.track.duration_ms.is_some_and(|d| host_pos + 4000 >= d);
        // Already playing the copy started for this host song: it just does
        // not match same_song (other provider / title form), so starting it
        // again every settle would restart the song (and the UI) endlessly.
        // A resolve still running for it counts too.
        let started = now.resolved.clone().unwrap_or_else(|| now.track.clone());
        let ours = {
            let u = lock(&rt().jam);
            let key = track_key(&started);
            u.jam.as_ref().and_then(|j| j.started_key.as_ref()).is_some_and(|k| *k == key)
                && cur.as_ref().is_some_and(|c| track_key(c) == key)
        };
        if ours || resolving {
            return;
        }
        // Also when something else was started here meanwhile.
        if !settling && !ending {
            if let Some(j) = lock(&rt().jam).jam.as_mut() {
                j.settle_until = Some(Instant::now() + SETTLE);
                j.speed = 1.0;
                j.started_key = Some(track_key(&started));
            }
            if let Some(arc) = core.arc() {
                arc.start_track(started);
            }
            // Load it paused when the host is paused.
            rt().hold.store(!now.playing, Ordering::Relaxed);
        }
        return;
    }
    if resolving || settling {
        return;
    }
    let playing = is_playing(core);
    if now.playing != playing && !remote_send(Cmd::Pause(!now.playing)) {
        if let Some(p) = &core.player {
            if now.playing {
                p.play();
            } else {
                p.pause();
            }
        }
    }
    if !now.playing {
        return;
    }
    let have = position(core).as_millis() as u64;
    let embed = local_state(core).is_some_and(|s| s.backend == Some(BackendKind::Embed));
    let can_nudge = !remote_chosen() && !embed;
    let (speed_to, seek) = match glyph_core::jam::step(have, host_pos, can_nudge) {
        Step::Keep => (1.0, None),
        Step::Nudge(r) => (r, None),
        Step::Seek(ms) => (1.0, Some(ms)),
    };
    if (speed_to - speed).abs() > 0.002 && can_nudge {
        if let Some(p) = &core.player {
            p.set_speed(speed_to);
        }
    }
    if let Some(j) = lock(&rt().jam).jam.as_mut() {
        j.speed = speed_to;
        if seek.is_some() {
            j.settle_until = Some(Instant::now() + SETTLE);
        }
    }
    if let Some(ms) = seek {
        let to = Duration::from_millis(ms);
        if !remote_send(Cmd::Seek(to.as_secs_f64())) {
            if let Some(p) = &core.player {
                p.seek(to);
            }
        }
    }
}

pub(super) fn flush_outbox(core: &Arc<Core>) {
    let Some(b) = core.backend() else { return };
    let (ops, code) = {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut() else { return };
        let pending = std::mem::take(&mut j.outbox);
        let mut fallback = Vec::new();
        // Fast path: send guest ops directly over WS when both server and host are live.
        if j.live_ready && j.host_live {
            if let Some(tx) = j.live_tx.as_ref() {
                for op in pending {
                    if matches!(op, Op::Join | Op::Leave | Op::Knock) || tx.try_send(Live::SendOp { op: op.clone() }).is_err() {
                        fallback.push(op);
                    }
                }
            } else {
                fallback = pending;
            }
        } else {
            fallback = pending;
        }
        if fallback.is_empty() {
            return;
        }
        j.sending = true;
        (fallback, j.code.clone())
    };
    let (core, gen) = (core.clone(), cur_gen());
    crate::rt::spawn(async move {
        let mut err = None;
        for op in ops {
            if let Err(e) = call(b.jam_op(&code, op)).await {
                err = Some(e);
                break;
            }
        }
        if cur_gen() != gen {
            return;
        }
        if let Some(j) = lock(&rt().jam).jam.as_mut() {
            j.sending = false;
        }
        match err {
            Some((c, msg)) if gone(c.as_deref()) => lost(&core, problem(c.as_deref(), &msg)),
            Some((_, msg)) => toast(&core, &msg, Value::Null, None, "info"),
            None => {}
        }
    });
}

/// The host is gone: carry on as the host.
pub(super) fn take_over_host(core: &Arc<Core>) {
    let Some(b) = core.backend() else { return };
    let code = {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut() else { return };
        j.claiming = true;
        j.code.clone()
    };
    let (core, gen) = (core.clone(), cur_gen());
    crate::rt::spawn(async move {
        let r = call(b.jam_claim(&code)).await;
        if cur_gen() != gen {
            return;
        }
        match r {
            Ok(state) => become_host(&core, state),
            Err((c, msg)) if gone(c.as_deref()) => lost(&core, problem(c.as_deref(), &msg)),
            Err((_, msg)) => {
                // The host is back, or someone else was faster.
                tracing::info!("jam take over: {msg}");
                if let Some(j) = lock(&rt().jam).jam.as_mut() {
                    j.claiming = false;
                    j.host_gone = None;
                }
            }
        }
    });
}

/// Took over: the jam's queue (already this app's queue) and the song go on
/// from here.
fn become_host(core: &Arc<Core>, state: State) {
    let Some(old) = lock(&rt().jam).jam.take() else { return };
    let remote = !old.listen_here;
    let mut j = Jam::new(state.code.clone(), true, old.me.clone(), state.clone());
    j.clock = old.clock;
    j.guests = state.members.iter().filter(|m| !m.host && m.handle != j.me).map(|m| m.handle.clone()).collect();
    for item in &state.queue {
        j.by.insert(item.id.clone(), item.by.clone());
        if !item.votes.is_empty() {
            j.votes.insert(item.id.clone(), item.votes.iter().cloned().collect());
        }
    }
    let me = j.me.clone();
    j.event(&me, What::Host);
    if (old.speed - 1.0).abs() > f32::EPSILON {
        if let Some(p) = &core.player {
            p.set_speed(1.0);
        }
    }
    // Not listening here so far: start the song where the old host was.
    let mut start = None;
    if remote {
        if let Some(n) = state.now.clone() {
            j.resume_at = state.position_at(j.server_now());
            start = Some((n.resolved.unwrap_or(n.track), !n.playing));
        }
    }
    let code = j.code.clone();
    j.saved_queue = old.saved_queue;
    save_jam(&code, &me, true, j.saved_queue.as_ref());
    lock(&rt().jam).jam = Some(j);
    bump();
    if let Some((track, paused)) = start {
        clear_remote(core);
        core.start_track(track);
        rt().hold.store(paused, Ordering::Relaxed);
    }
    host_loop(core);
    emit_jam(core);
    toast(core, "jam.you_host", Value::Null, None, "ok");
}

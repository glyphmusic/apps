//! Publish the host state and process requests from Jam members.

use super::outputs::{last_load, wake_net};
use super::{
    call, cur_gen, demote, emit_jam, gone, host_items, host_now, is_playing, lock, lost,
    player_state, position, problem, reaction_key, rt, set_live, toast, Asked, Jam, LiveEnd,
    LIVE_RETRY, REACT_GAP,
};
use crate::controller::Core;
use crate::guard::guard;
use futures::future::{select, Either};
use glyph_audio::Status;
use glyph_core::dedupe::{same_song, track_key};
use glyph_core::server_client::{JamLive, LiveEvent};
use glyph_core::Backend;
use glyph_protocol::jam::{
    Control, Live, Op, OpFrom, OpsResponse, State, What, LIVE_HOST_EVERY_MS, MAX_AFTER,
    MAX_MEMBERS, MAX_QUEUE,
};
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Host: publish at least this often while a song plays.
const HEARTBEAT: Duration = Duration::from_secs(15);
/// The same with pushes.
const HEARTBEAT_LIVE: Duration = Duration::from_secs(60);
/// Host: a position this far from the published one was a seek.
const SEEK_JUMP_MS: i64 = 2000;
/// Host: how often to look for something to publish.
const PUBLISH_CHECK: Duration = Duration::from_millis(100);

/// Host: picks up the friends' requests until the jam ends, pushed where
/// the server can, else by long polling.
pub(super) fn host_loop(core: &Arc<Core>) {
    let Some(b) = core.backend() else { return };
    let Some(code) = lock(&rt().jam).jam.as_ref().map(|j| j.code.clone()) else { return };
    let (core, gen) = (core.clone(), cur_gen());
    crate::rt::spawn(async move {
        let mut failures = 0u32;
        let mut live_at = Some(Instant::now());
        loop {
            if cur_gen() != gen {
                break;
            }
            if live_at.is_some_and(|t| t <= Instant::now()) {
                match host_live(&core, &b, gen, &code).await {
                    LiveEnd::Stop => break,
                    LiveEnd::Again => continue,
                    LiveEnd::Later => live_at = Some(Instant::now() + LIVE_RETRY),
                    LiveEnd::Never => live_at = None,
                }
            }
            let r = call(b.jam_ops(&code, false)).await;
            match host_ops(&core, gen, r) {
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

/// Host on push: receives guest ops directly over WS when supported, asks for
/// queued requests when the server rings, and refreshes every [`LIVE_HOST_EVERY_MS`].
async fn host_live(core: &Arc<Core>, b: &Backend, gen: u64, code: &str) -> LiveEnd {
    let JamLive { events: mut rx, outgoing } = match call(b.jam_live(code)).await {
        Ok(live) => live,
        Err((c, msg)) => {
            tracing::info!("jam live: {msg}");
            return LiveEnd::refused(c.as_deref());
        }
    };
    set_live(gen, Some(outgoing));
    let end = loop {
        let tick = tokio::time::sleep(Duration::from_millis(LIVE_HOST_EVERY_MS));
        let ev = match select(Box::pin(rx.recv()), Box::pin(tick)).await {
            Either::Left((ev, _)) => ev,
            Either::Right(_) => Some(LiveEvent::Msg(Live::Ops)),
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
            Some(LiveEvent::Msg(Live::Op { op })) => {
                if cur_gen() != gen {
                    break LiveEnd::Stop;
                }
                apply_ops(core, vec![op]);
                emit_jam(core);
                if let Some(j) = lock(&rt().jam).jam.as_mut() {
                    j.checked = None;
                }
                wake_net();
            }
            Some(LiveEvent::Msg(Live::Ops)) => {
                let r = call(b.jam_ops(code, true)).await;
                if host_ops(core, gen, r) == Asked::Over {
                    break LiveEnd::Stop;
                }
            }
            Some(LiveEvent::Msg(_)) => {}
        }
    };
    set_live(gen, None);
    end
}

/// The host's answer to asking for requests: runs them.
fn host_ops(core: &Arc<Core>, gen: u64, r: Result<OpsResponse, (Option<String>, String)>) -> Asked {
    if cur_gen() != gen {
        return Asked::Over;
    }
    match r {
        Ok(r) => {
            if !r.ops.is_empty() {
                apply_ops(core, r.ops);
                emit_jam(core);
            }
            Asked::Done
        }
        Err((c, _)) if c.as_deref() == Some("not_jam_host") => {
            demote(core);
            Asked::Over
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

/// Fingerprint of what the host would publish (without the position): what
/// plays and from where, the queue with its votes, what comes after, who is
/// in, the feed and the settings.
fn host_sig(core: &Core, j: &Jam) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    fn song(t: &Track, h: &mut impl Hasher) {
        t.source.hash(h);
        t.id.hash(h);
    }
    // Order-free sum over a map's entries.
    fn map_sum<K: Hash, V: Hash>(m: &HashMap<K, V>) -> u64 {
        let b = std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default();
        m.iter().map(|e| b.hash_one(e)).fold(0u64, u64::wrapping_add)
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let load = last_load();
    let playing = is_playing(core);
    let hold = rt().hold.load(Ordering::Relaxed);
    let st = core.st();
    if let Some(c) = &st.current {
        song(c, &mut h);
        (playing || (st.resolving && !hold)).hash(&mut h);
        if let Some((tr, _)) = load.as_ref().filter(|(tr, _)| same_song(c, tr)) {
            song(tr, &mut h);
        }
    }
    let n = st.queue.manual_len().min(MAX_QUEUE);
    for t in st.queue.upcoming().into_iter().take(n) {
        song(t, &mut h);
    }
    map_sum(&j.votes).hash(&mut h);
    for t in st.queue.upcoming_context().into_iter().take(MAX_AFTER) {
        song(t, &mut h);
    }
    j.guests.hash(&mut h);
    map_sum(&j.avatars).hash(&mut h);
    j.feed.last().map(|e| e.at_ms).hash(&mut h);
    j.feed.len().hash(&mut h);
    (j.perms.add, j.perms.play_now, j.perms.skip, j.perms.seek, j.perms.pause, j.approve).hash(&mut h);
    h.finish()
}

fn host_state(core: &Core, j: &Jam) -> State {
    let now = host_now(core, j);
    let st = core.st();
    State {
        code: j.code.clone(),
        rev: j.state.rev,
        host: j.me.clone(),
        members: j.members(),
        perms: j.perms,
        approve_joins: j.approve,
        now,
        queue: host_items(&st.queue, j, MAX_QUEUE),
        after: st.queue.upcoming_context().into_iter().take(MAX_AFTER).cloned().collect(),
        feed: j.feed.clone(),
        host_online: true,
        server_ms: 0,
        link: j.state.link.clone(),
    }
}

/// After a takeover: the song continues where the old host was.
pub(super) fn resume(core: &Core) {
    let Some(at) = lock(&rt().jam).jam.as_ref().and_then(|j| j.resume_at) else { return };
    let (resolving, has) = {
        let st = core.st();
        (st.resolving, st.current.is_some())
    };
    if resolving || !has || player_state(core).is_none_or(|s| s.status == Status::Loading) {
        return;
    }
    if let Some(j) = lock(&rt().jam).jam.as_mut() {
        j.resume_at = None;
    }
    core.seek(at as f64 / 1000.0);
}

/// Publishes when something changed, after a seek, or as a heartbeat.
/// Looks every [`PUBLISH_CHECK`]; the state itself is only built when it
/// goes out.
pub(super) fn maybe_publish(core: &Arc<Core>) {
    let Some(b) = core.backend() else { return };
    let gen = cur_gen();
    let (playing, pos, has) = {
        let (resolving, has, restored_pos) = {
            let st = core.st();
            (st.resolving, st.current.is_some(), st.restored_pos)
        };
        let hold = rt().hold.load(Ordering::Relaxed);
        let playing = has && (is_playing(core) || (resolving && !hold));
        let p = if has {
            if !playing && !resolving {
                restored_pos.unwrap_or_else(|| position(core)).as_millis() as u64
            } else {
                position(core).as_millis() as u64
            }
        } else {
            0
        };
        (playing, p, has)
    };
    let _ = has;
    let mut u = lock(&rt().jam);
    let Some(j) = u.jam.as_mut().filter(|j| j.host) else { return };
    if j.publishing || j.checked.is_some_and(|t| t.elapsed() < PUBLISH_CHECK) {
        return;
    }
    j.checked = Some(Instant::now());
    let sig = host_sig(core, j);
    let (due, heartbeat) = match j.published {
        None => (true, false),
        Some((s, _, _)) if s != sig => (true, false),
        Some((_, p, at)) => {
            let expected = p as i64 + if playing { at.elapsed().as_millis() as i64 } else { 0 };
            let seek_jump = (pos as i64 - expected).abs() > SEEK_JUMP_MS;
            let hb = at.elapsed() >= if j.live { HEARTBEAT_LIVE } else { HEARTBEAT };
            (seek_jump || hb, hb)
        }
    };
    if !due {
        return;
    }
    // Only the position moved (a seek, or the heartbeat): send just that.
    let light = j.light && j.published.is_some_and(|(s, _, _)| s == sig);
    if light {
        let now = host_now(core, j);
        j.published = Some((sig, pos, Instant::now()));
        // Nothing plays: nothing moves.
        let Some(now) = now else { return };
        j.state.now = Some(now.clone());
        // Fast path: seeks go straight over WS to guests (zero D1 writes).
        // Heartbeats still hit `/now` once a minute so D1 stays fresh for joiners.
        if !heartbeat && j.live_ready {
            if let Some(tx) = j.live_tx.as_ref() {
                if tx.try_send(Live::PushNow { now: now.clone() }).is_ok() {
                    return;
                }
            }
        }
        j.publishing = true;
        let code = j.code.clone();
        drop(u);
        let core = core.clone();
        crate::rt::spawn(async move {
            let r = call(b.jam_now(&code, now)).await;
            published(&core, gen, r);
        });
        return;
    }
    let state = host_state(core, j);
    j.publishing = true;
    j.published = Some((sig, pos, Instant::now()));
    j.state = state.clone();
    drop(u);
    let core = core.clone();
    crate::rt::spawn(async move {
        let r = call(b.jam_publish(state)).await;
        published(&core, gen, r);
    });
}

/// A publish came back.
fn published(core: &Arc<Core>, gen: u64, r: Result<(), (Option<String>, String)>) {
    if cur_gen() != gen {
        return;
    }
    if let Some(j) = lock(&rt().jam).jam.as_mut() {
        j.publishing = false;
        if let Err((c, _)) = &r {
            // An older server without `/now`: whole states from now on.
            if matches!(c.as_deref(), Some("not_found" | "method_not_allowed")) {
                j.light = false;
            }
            // Try again on a later check.
            j.published = None;
        }
    }
    match r {
        Err((c, _)) if c.as_deref() == Some("not_jam_host") => demote(core),
        Err((c, msg)) if gone(c.as_deref()) => lost(core, problem(c.as_deref(), &msg)),
        Err((_, msg)) => tracing::info!("jam publish: {msg}"),
        Ok(()) => {}
    }
}

/// What a friend's request makes the host do (after the jam state changed).
enum Act {
    None,
    Add(Track),
    PlayNow(Track),
    Vote(String, bool),
    Remove(String),
    Control(Control),
}

/// Runs the friends' requests, as far as the host allows them.
fn apply_ops(core: &Arc<Core>, ops: Vec<OpFrom>) {
    for OpFrom { from, op, avatar } in ops {
        let act = {
            let mut u = lock(&rt().jam);
            let Some(j) = u.jam.as_mut().filter(|j| j.host) else { return };
            let member = j.guests.contains(&from);
            let from_server = matches!(op, Op::Join | Op::Leave | Op::Knock);
            if (!member && !from_server) || !j.perms.allows_op(&op) {
                continue;
            }
            match op {
                Op::Join => {
                    if let Some(a) = avatar {
                        j.avatars.insert(from.clone(), a);
                    }
                    j.knocks.retain(|(h, _)| *h != from);
                    if !member && j.guests.len() + 1 < MAX_MEMBERS && from != j.me {
                        j.guests.push(from.clone());
                        j.event(&from, What::Joined);
                        toast(core, "jam.joined", Value::Null, Some(format!("@{from}")), "info");
                    }
                    Act::None
                }
                Op::Leave => {
                    if member {
                        j.guests.retain(|g| *g != from);
                        j.event(&from, What::Left);
                        toast(core, "jam.left_them", Value::Null, Some(format!("@{from}")), "info");
                    }
                    Act::None
                }
                Op::Knock => {
                    if !j.knocks.iter().any(|(h, _)| *h == from) {
                        j.knocks.push((from.clone(), avatar));
                        toast(core, "jam.knock", Value::Null, Some(format!("@{from}")), "info");
                    }
                    Act::None
                }
                Op::Add { track } => Act::Add(track),
                Op::PlayNow { track } => Act::PlayNow(track),
                Op::Vote { item, up } => Act::Vote(item, up),
                Op::Remove { item } => {
                    if j.by.get(&item) == Some(&from) {
                        Act::Remove(item)
                    } else {
                        Act::None
                    }
                }
                Op::Control { control } => Act::Control(control),
                Op::React { reaction } => {
                    if j.reacted.get(&from).is_none_or(|at| at.elapsed() >= REACT_GAP) {
                        j.reacted.insert(from.clone(), Instant::now());
                        j.event(&from, What::React { reaction });
                        toast(core, reaction_key(reaction), Value::Null, Some(format!("@{from}")), "info");
                    }
                    Act::None
                }
            }
        };
        match act {
            Act::None => {}
            Act::Add(track) => host_add(core, track, &from),
            Act::PlayNow(track) => host_play_now(core, track, &from),
            Act::Vote(item, up) => host_vote(core, &item, &from, up),
            Act::Remove(item) => host_remove(core, &item),
            Act::Control(c) => run_control(core, c),
        }
    }
}

fn allowed(core: &Core, t: &Track) -> bool {
    // The same rule as every other way into the queue (explicit, offline).
    core.allowed(t)
}

/// A friend's song goes to the end of the jam queue (a song already queued
/// gets their vote instead).
fn host_add(core: &Core, track: Track, from: &str) {
    if !allowed(core, &track) {
        return;
    }
    let id = track_key(&track);
    let queued: Vec<String> = {
        let st = core.st();
        st.queue.upcoming().into_iter().take(st.queue.manual_len()).map(track_key).collect()
    };
    if queued.contains(&id) {
        host_vote(core, &id, from, true);
        return;
    }
    if queued.len() >= MAX_QUEUE {
        return;
    }
    let title = track.title.clone();
    if guard(|| core.st().queue.push(track)).is_none() {
        return;
    }
    core.queue_changed();
    core.emit_queue();
    if let Some(j) = lock(&rt().jam).jam.as_mut() {
        j.by.insert(id, from.to_string());
        j.event(from, What::Added { title: title.clone() });
    }
    toast(core, "jam.added", json!({ "who": format!("@{from}") }), Some(title), "info");
}

/// A friend's song plays right away.
fn host_play_now(core: &Core, track: Track, from: &str) {
    if !allowed(core, &track) {
        return;
    }
    let title = track.title.clone();
    if let Some(j) = lock(&rt().jam).jam.as_mut() {
        j.by.insert(track_key(&track), from.to_string());
        j.event(from, What::Played { title: title.clone() });
    }
    if guard(|| core.st().queue.play_next(track)).is_none() {
        return;
    }
    core.queue_changed();
    core.emit_queue();
    next_song(core);
    toast(core, "jam.played", json!({ "who": format!("@{from}") }), Some(title), "info");
}

/// `Core::next` needs the `Arc`: `Core::arc()` upgrades its weak self-reference.
fn next_song(core: &Core) {
    if let Some(c) = core.arc() {
        c.next(false);
    }
}

/// A vote moves the song up among the jam's songs.
pub(super) fn host_vote(core: &Core, item: &str, from: &str, up: bool) {
    let votes: HashMap<String, usize> = {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut() else { return };
        let v = j.votes.entry(item.to_string()).or_default();
        if up {
            v.insert(from.to_string());
        } else {
            v.remove(from);
        }
        j.votes.iter().map(|(k, v)| (k.clone(), v.len())).collect()
    };
    {
        let mut st = core.st();
        let keys: Vec<String> = st.queue.upcoming().into_iter().take(st.queue.manual_len()).map(track_key).collect();
        let want = glyph_core::jam::vote_order(&keys, &votes);
        if want == keys {
            return;
        }
        let mut cur = keys;
        for (i, k) in want.iter().enumerate() {
            if let Some(from_i) = cur.iter().position(|c| c == k) {
                if from_i != i {
                    guard(|| st.queue.move_item(from_i, i));
                    let moved = cur.remove(from_i);
                    cur.insert(i, moved);
                }
            }
        }
    }
    core.queue_changed();
    core.emit_queue();
}

pub(super) fn host_remove(core: &Core, item: &str) {
    let removed = {
        let mut st = core.st();
        let n = st.queue.manual_len();
        let pos = st.queue.upcoming().into_iter().take(n).position(|tr| track_key(tr) == item);
        if let Some(i) = pos {
            guard(|| st.queue.remove(i));
        }
        pos.is_some()
    };
    if removed {
        core.queue_changed();
        core.emit_queue();
    }
    if let Some(j) = lock(&rt().jam).jam.as_mut() {
        j.by.remove(item);
        j.votes.remove(item);
    }
}

fn run_control(core: &Core, c: Control) {
    let Some(core) = core.arc() else { return };
    let playing = is_playing(&core);
    match c {
        Control::Play if !playing => core.toggle_play(),
        Control::Pause if playing => core.toggle_play(),
        Control::Play | Control::Pause => {}
        Control::Next => core.next(false),
        Control::Previous => core.previous(),
        Control::Seek { ms } => core.seek(ms as f64 / 1000.0),
    }
}

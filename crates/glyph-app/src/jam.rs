//! Jam (listening together) and the playback devices (Google Cast, AirPlay,
//! UPnP / DLNA / Sonos, MPD). From `src/app/jam.rs` and `src/app/net_devices.rs`
//! (plus the device parts of `playback.rs` / `poll.rs`) without GPUI.
//!
//! The host's app owns the jam: its hand-queued songs ("Up next") are the
//! jam's queue; it publishes what plays, what is next and what happened, and
//! runs the friends' requests as far as the host allows. A guest follows the
//! host's song and moment (or only shows it, when listening at the host).
//!
//! The controller does not know about any of this except through the
//! `route_*` hooks below; each returns `true` when it handled the thing and
//! the controller must not do it locally. Everything that runs on its own
//! (clock, publishing, device polling) is driven by a thread started in
//! `setup`.
//!
//! Lock order: the controller must never hold `core.st()` while calling a
//! hook here. Inside: jam -> out -> core.st().

mod guest;
mod host;
mod outputs;

pub use outputs::{
    device_connect, device_select, device_use_local, devices_json, devices_rescan, playback_status,
    release_outputs, remote_on, remote_stop, select_device, select_output_id, set_ui_hidden, setup,
    use_local_output, use_local_output_now,
};

use guest::{control, flush_outbox, guest_loop, mirror_queue, sync, take_over_host};
use host::{host_loop, host_remove, host_vote, maybe_publish, resume};
use outputs::{last_load, remote_send, wake_net, Out};

use crate::controller::Core;
use crate::guard::guard;
use crate::mpd::Cmd;
use glyph_audio::{PlayerState, Status};
use glyph_core::dedupe::{same_song, track_key};
use glyph_core::jam::ClockSync;
use glyph_core::{Backend, Queue};
use glyph_protocol::jam::{
    push_feed, Control, Event, Item, Live, Member, Now, Op, State, What, HOST_TIMEOUT_MS,
    LIVE_CLOSE_AGAIN, MAX_MEMBERS, MAX_QUEUE,
};
use glyph_protocol::{PlaybackSource, Track};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub use glyph_protocol::jam::{Perms, Reaction};

type C<'a> = &'a Arc<Core>;
type Res<T = Value> = Result<T, String>;

/// After the push socket closed or failed, long poll this long first.
const LIVE_RETRY: Duration = Duration::from_secs(15);
/// Guest: how often the position is checked against the host.
const SYNC_EVERY: Duration = Duration::from_millis(500);
/// Clock samples: a few quick ones at the start, then one a minute.
const CLOCK_FIRST: usize = 4;
const CLOCK_QUICK: Duration = Duration::from_millis(700);
const CLOCK_EVERY: Duration = Duration::from_secs(60);
/// Asking again while waiting to be let in.
const KNOCK_EVERY: Duration = Duration::from_secs(3);
/// One reaction per person this often (host side).
const REACT_GAP: Duration = Duration::from_millis(1500);

// shared state

#[derive(Default)]
struct Rt {
    out: Mutex<Out>,
    jam: Mutex<JamUi>,
    /// Bumped to stop the running jam loops.
    gen: AtomicU64,
    /// The song being found should load paused.
    hold: AtomicBool,
    /// Player state of a remote output / the jam host, shown instead of the
    /// local player's.
    shown: Mutex<Option<PlayerState>>,
    /// Profile pictures by hash: local file once fetched.
    images: Mutex<HashMap<String, Option<PathBuf>>>,
}

static RT: OnceLock<Rt> = OnceLock::new();

fn rt() -> &'static Rt {
    RT.get_or_init(Rt::default)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn cur_gen() -> u64 {
    rt().gen.load(Ordering::Relaxed)
}

fn bump() -> u64 {
    rt().gen.fetch_add(1, Ordering::Relaxed) + 1
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A toast with an i18n key, optional `{vars}` and a second line.
fn toast(core: &Core, key: &str, vars: Value, sub: Option<String>, kind: &str) {
    core.emit("toast", json!({ "key": key, "text": key, "vars": vars, "sub": sub, "kind": kind }));
}

fn toast_info(core: &Core, key: &str) {
    toast(core, key, Value::Null, None, "info");
}

fn local_state(core: &Core) -> Option<PlayerState> {
    core.player.as_ref().map(|p| p.state())
}

/// The player's state as shown: a remote output's or the jam host's when
/// one is on, else the local player's. `Core::player_state` should return this.
pub fn player_state(core: &Core) -> Option<PlayerState> {
    lock(&rt().shown).clone().or_else(|| local_state(core))
}

fn is_playing(core: &Core) -> bool {
    player_state(core).is_some_and(|s| s.status == Status::Playing)
}

fn position(core: &Core) -> Duration {
    player_state(core).map_or(Duration::ZERO, |s| s.position)
}

// hooks for the controller

/// `start_track`, at the top: a new song starts, not paused.
pub fn on_track_changed(_core: &Core) {
    rt().hold.store(false, Ordering::Relaxed);
}

/// `start_track`, where the source is found (before `p.load`): hands the
/// song to the MPD / network device. `true` = handled, do not play here.
/// When `false`, play here and use [`start_paused`] to decide `p.play()`.
pub fn route_load(core: &Core, track: &Track, src: &PlaybackSource) -> bool {
    let start = !rt().hold.load(Ordering::Relaxed);
    let handled = lock(&rt().out).load_at(core, track.clone(), src.clone(), start, 0.0);
    if handled {
        rt().hold.store(false, Ordering::Relaxed);
    }
    handled
}

/// After a local `p.load(..)`: `true` = do not call `p.play()` (a paused
/// host song, or pause pressed while it was being found). Clears the wish.
pub fn start_paused() -> bool {
    rt().hold.swap(false, Ordering::Relaxed)
}

/// `toggle_play`, first thing. `true` = handled.
pub fn route_toggle_play(core: &Core) -> bool {
    let playing = is_playing(core);
    if control(core, if playing { Control::Pause } else { Control::Play }) {
        return true;
    }
    // The new song is still being found: remember the wish instead.
    let resolving = {
        let mut st = core.st();
        if st.resolving {
            // `route_pause` sets both wishes: flip them together, or the song
            // stays paused after pause and play while it is being found.
            st.hold_play = !rt().hold.fetch_xor(true, Ordering::Relaxed);
        }
        st.resolving
    };
    if resolving {
        core.emit_player();
        return true;
    }
    remote_send(Cmd::Pause(playing))
}

/// `pause`, first thing. `true` = handled.
pub fn route_pause(core: &Core) -> bool {
    if control(core, Control::Pause) {
        return true;
    }
    let (resolving, changed) = {
        let mut st = core.st();
        let was = st.hold_play;
        if st.resolving {
            st.hold_play = true;
        }
        (st.resolving, !was)
    };
    if resolving {
        let was_rt = rt().hold.swap(true, Ordering::Relaxed);
        if changed || !was_rt {
            core.emit_player();
        }
        return true;
    }
    remote_send(Cmd::Pause(true))
}

/// `resume`, first thing. `true` = handled.
pub fn route_resume(core: &Core) -> bool {
    if control(core, Control::Play) {
        return true;
    }
    let resolving = {
        let mut st = core.st();
        if st.resolving {
            st.hold_play = false;
        }
        st.resolving
    };
    if resolving {
        rt().hold.store(false, Ordering::Relaxed);
        core.emit_player();
        return true;
    }
    remote_send(Cmd::Pause(false))
}

/// `seek`, first thing. `true` = handled.
pub fn route_seek(core: &Core, secs: f64) -> bool {
    let secs = secs.max(0.0);
    if control(core, Control::Seek { ms: (secs * 1000.0) as u64 }) {
        return true;
    }
    remote_send(Cmd::Seek(secs))
}

/// `next(auto)`, first thing. `true` = handled (a guest: the host decides).
pub fn route_next(core: &Core, auto: bool) -> bool {
    let (guest, remote) = {
        let u = lock(&rt().jam);
        (u.jam.as_ref().is_some_and(|j| !j.host), u.jam.as_ref().is_some_and(|j| !j.host && !j.listen_here))
    };
    // A guest's own player still moves on when a song ends (its queue is
    // the host's); the host's next state corrects it if not.
    if guest && (!auto || remote) {
        if !auto {
            control(core, Control::Next);
        }
        return true;
    }
    false
}

/// `previous`, first thing. `true` = handled.
pub fn route_previous(core: &Core) -> bool {
    control(core, Control::Previous)
}

/// Volume set (`set_volume`, and `toggle_mute` with 0 / the old level).
/// `true` = sent to the remote output; skip the local player and the config.
pub fn route_volume(_core: &Core, v: f32) -> bool {
    remote_send(Cmd::Volume((v.clamp(0.0, 1.0) * 100.0).round() as u8))
}

/// A song picked (`play`, `play = true`) or queued (`play = false`): a guest
/// asks the host instead. `true` = handled. Call it with the song at `index`.
pub fn route_request(core: &Core, track: &Track, play: bool) -> bool {
    let key;
    {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut().filter(|j| !j.host) else { return false };
        // The host's song itself: nothing to ask for.
        if j.state.now.as_ref().is_some_and(|n| same_song(&n.track, track)) {
            return true;
        }
        let perms = j.state.perms;
        if play && perms.play_now {
            j.outbox.push(Op::PlayNow { track: track.clone() });
            wake_net();
            key = "jam.play_requested";
        } else if perms.add {
            j.outbox.push(Op::Add { track: track.clone() });
            wake_net();
            key = "jam.requested";
        } else {
            drop(u);
            toast_info(core, "jam.not_allowed");
            return true;
        }
    }
    toast(core, key, Value::Null, Some(track.title.clone()), "info");
    true
}

/// `queue_jump(ui_index)`. `true` = handled (a guest asks the host).
pub fn route_queue_jump(core: &Core, ui_index: usize) -> bool {
    if !is_guest() {
        return false;
    }
    let t = {
        let st = core.st();
        crate::dto::upcoming_index(&st.queue, ui_index).and_then(|i| st.queue.upcoming().get(i).map(|t| (*t).clone()))
    };
    if let Some(t) = t {
        route_request(core, &t, true);
    }
    true
}

/// `queue_remove(ui_index)` (`Some`) or `queue_move` / `queue_clear` (`None`).
/// `true` = handled: a guest may only remove its own songs.
pub fn route_queue_edit(core: &Core, remove: Option<usize>) -> bool {
    if !is_guest() {
        return false;
    }
    let item = remove.and_then(|ui| {
        let st = core.st();
        let i = crate::dto::upcoming_index(&st.queue, ui)?;
        drop(st);
        lock(&rt().jam).jam.as_ref().and_then(|j| j.state.queue.get(i).cloned())
    });
    match item {
        Some(item) => remove_item(core, &item.id),
        None => toast_info(core, "jam.not_allowed"),
    }
    true
}

/// `start_track`: the song has no source here (`track_key`). For a guest
/// the jam page then says the host's song is unavailable.
pub fn no_source(core: &Core, key: &str) {
    // A song moved here from another Glyph app: tell the sender it failed.
    crate::account::resolve_failed(core);
    if let Some(j) = lock(&rt().jam).jam.as_mut().filter(|j| !j.host) {
        j.unavailable = Some(key.to_string());
    }
}

/// In someone else's jam: skipping unplayable songs is up to the host.
pub fn is_guest() -> bool {
    lock(&rt().jam).jam.as_ref().is_some_and(|j| !j.host)
}

/// A jam is on (sleep timer, "available" for account devices).
pub fn jam_active() -> bool {
    lock(&rt().jam).jam.is_some()
}

/// `track` was picked by this person, so it may shape their recommendations
/// and play counts. In a jam only the songs they added themselves do; the
/// host's own list counts for the host. Take it before the `st` lock
/// (jam -> st).
pub fn picked_by_me(track: &Track) -> bool {
    let u = lock(&rt().jam);
    let Some(j) = u.jam.as_ref() else { return true };
    let key = j
        .state
        .now
        .as_ref()
        .filter(|n| same_song(&n.track, track))
        .map(|n| track_key(&n.track))
        .unwrap_or_else(|| track_key(track));
    let by = j
        .state
        .queue
        .iter()
        .find(|i| i.id == key)
        .map(|i| &i.by)
        .or_else(|| j.by.get(&key))
        .or_else(|| j.picked.get(&key));
    match by {
        Some(h) => *h == j.me,
        None => j.host,
    }
}

/// Remembers who added each song and counts the time in the jam (while
/// music plays, with someone else in it) for the statistics.
fn tick_stats(core: &Core) {
    let flush = {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut() else { return };
        if j.picked.len() > 2_000 {
            j.picked.clear();
        }
        for i in &j.state.queue {
            j.picked.insert(i.id.clone(), i.by.clone());
        }
        for (k, by) in &j.by {
            j.picked.insert(k.clone(), by.clone());
        }
        let now = Instant::now();
        let last = j.stats_at.replace(now);
        let playing = j.state.now.as_ref().is_some_and(|n| n.playing) && (j.host || j.state.host_online);
        if let (true, Some(last)) = (playing, last) {
            // Long gaps (sleep, a stalled app) are not time together.
            j.stats_ms += now.duration_since(last).min(Duration::from_secs(5)).as_millis() as u64;
        }
        (j.stats_ms >= 60_000).then(|| take_stats(j))
    };
    if let Some((ms, people)) = flush {
        write_stats(core, ms, &people);
    }
}

fn take_stats(j: &mut Jam) -> (u64, Vec<(String, Option<String>)>) {
    let ms = std::mem::take(&mut j.stats_ms);
    let people = j.state.members.iter().filter(|m| m.handle != j.me).map(|m| (m.handle.clone(), m.avatar.clone())).collect();
    (ms, people)
}

fn write_stats(core: &Core, ms: u64, people: &[(String, Option<String>)]) {
    if ms == 0 || people.is_empty() {
        return;
    }
    {
        let mut st = core.st();
        if !st.config.stats.enabled {
            return;
        }
        st.library.stats.add_jam_time(ms, people, glyph_core::stats::When::now());
    }
    core.library_changed_soon();
}

/// Writes the jam time counted so far (opening the statistics).
pub fn flush_stats(core: &Core) {
    let taken = lock(&rt().jam).jam.as_mut().map(take_stats);
    if let Some((ms, people)) = taken {
        write_stats(core, ms, &people);
    }
}

/// A person's picture for the statistics (fetched when not here yet).
pub fn person_avatar_url(core: &Core, handle: &str, sha: Option<String>) -> Option<String> {
    avatar_url(core, handle, sha)
}

/// Discord: the jam as `(party_id, people, max, join_link)`.
pub fn discord_party() -> Option<(String, usize, usize, String)> {
    use std::hash::{Hash, Hasher};
    let u = lock(&rt().jam);
    let j = u.jam.as_ref()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    j.code.hash(&mut h);
    Some((format!("jam-{:x}", h.finish()), j.member_count(), MAX_MEMBERS, j.link()))
}

/// Plugins may start / stop / seek playback only when no one else decides
/// what plays (a jam guest follows the host).
pub fn allows_control() -> bool {
    !is_guest()
}

/// Skipping an unplayable song is not up to this app: a jam guest, another
/// Glyph app being controlled, or a song moved here that failed.
pub fn skip_blocked(core: &Core) -> bool {
    is_guest() || crate::account::controlling(core) || crate::account::transfer_pending(core)
}

/// The song being found should load paused (pause pressed meanwhile).
pub fn hold_play() -> bool {
    rt().hold.load(Ordering::Relaxed)
}

pub fn set_hold(on: bool) {
    rt().hold.store(on, Ordering::Relaxed);
}

/// Signing out: the jam is left (the host ends it).
pub fn leave_for_sign_out(core: &Core) {
    if jam_active() {
        leave(core);
    }
    {
        let mut u = lock(&rt().jam);
        u.waiting = None;
        u.resume = None;
        u.resume_at = None;
        u.resume_tries = 0;
    }
    clear_saved_jam();
    bump();
    emit_jam(core);
}

/// Tells the UI the jam changed (it fetches the snapshot itself).
fn emit_jam(core: &Core) {
    core.emit("jam", snapshot(core, false));
}

/// A `glyph://jam/...` link or jam code reached the app (deep link, second
/// instance, pasted into the search bar). Opens the Jam panel and asks
/// whether to join once the backend is up.
pub fn open_link(core: &Arc<Core>, link: &str) {
    let Some(code) = glyph_protocol::jam::normalize_code(link) else {
        return;
    };
    {
        let mut u = lock(&rt().jam);
        u.resume = None;
        u.resume_at = None;
        u.resume_tries = 0;
    }
    if core.backend().is_none() {
        lock(&rt().jam).pending = Some(code);
        wake_net();
        return;
    }
    wake_net();
    core.emit("jam_open", json!({ "code": code }));
}

// jam: state

/// Persisted so restarting the app automatically rejoins an active Jam.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct SavedJam {
    code: String,
    handle: String,
    #[serde(default = "default_true")]
    listen_here: bool,
    /// Pre-jam queue, so leaving after an app restart does not keep the jam queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved_queue: Option<glyph_core::QueueSnapshot>,
}

fn default_true() -> bool {
    true
}

fn saved_jam_path() -> PathBuf {
    glyph_core::paths::data_dir().join("jam.json")
}

fn load_saved_jam() -> Option<SavedJam> {
    let s: SavedJam = glyph_core::paths::read_json(&saved_jam_path())?;
    let code = glyph_protocol::jam::normalize_code(&s.code)?;
    if s.handle.trim().is_empty() {
        return None;
    }
    Some(SavedJam { code, handle: s.handle, listen_here: s.listen_here, saved_queue: s.saved_queue })
}

fn save_jam(code: &str, handle: &str, listen_here: bool, saved_queue: Option<&Queue>) {
    let saved = SavedJam {
        code: code.to_string(),
        handle: handle.to_string(),
        listen_here,
        saved_queue: saved_queue.map(Queue::snapshot),
    };
    if let Err(e) = glyph_core::paths::write_json(&saved_jam_path(), &saved) {
        tracing::info!("jam: save failed: {e}");
    }
}

fn queue_from_snapshot(snap: Option<glyph_core::QueueSnapshot>) -> Option<Queue> {
    snap.map(|s| {
        let mut q = Queue::new();
        q.restore(s);
        q
    })
}

fn clear_saved_jam() {
    let _ = std::fs::remove_file(saved_jam_path());
}

/// Jam state of the app.
#[derive(Default)]
struct JamUi {
    jam: Option<Jam>,
    /// Starting or joining right now.
    busy: bool,
    /// Waiting for the host to let us in (code).
    waiting: Option<String>,
    /// A jam link that arrived before the backend was ready.
    pending: Option<String>,
    /// Saved jam from the previous run, waiting for backend + account to resume.
    resume: Option<SavedJam>,
    /// Startup resume request is currently in flight.
    resuming: bool,
    /// Next retry time when resuming failed transiently (e.g. offline at launch).
    resume_at: Option<Instant>,
    resume_tries: u32,
}

struct Jam {
    code: String,
    host: bool,
    /// Own handle.
    me: String,
    /// Last state seen (guest) or published (host).
    state: State,
    /// Guest: the music plays here (else only at the host's device).
    listen_here: bool,
    /// Guest: the host's song has no source for this app (song key).
    unavailable: Option<String>,
    /// Host: people waiting to be let in (handle, picture).
    knocks: Vec<(String, Option<String>)>,
    clock: ClockSync,
    /// Rough server minus local clock until `clock` has samples (ms).
    offset_ms: i64,
    clock_at: Option<Instant>,
    clock_busy: bool,
    // host
    by: HashMap<String, String>,
    votes: HashMap<String, BTreeSet<String>>,
    guests: Vec<String>,
    avatars: HashMap<String, String>,
    perms: Perms,
    approve: bool,
    feed: Vec<Event>,
    reacted: HashMap<String, Instant>,
    /// After a takeover: continue the song from here (ms) once it is loaded.
    resume_at: Option<u64>,
    /// What was published last: signature, position (ms), when.
    published: Option<(u64, u64, Instant)>,
    publishing: bool,
    /// The push socket is open (fewer heartbeats).
    live: bool,
    live_tx: Option<tokio::sync::mpsc::Sender<Live>>,
    /// The server advertised `Live::Ready` (supports direct `SendOp`/`Op`/`PushNow`).
    live_ready: bool,
    /// Guest: the host is connected to the live room too.
    host_live: bool,
    checked: Option<Instant>,
    /// The server takes position-only updates (`/now`).
    light: bool,
    // guest
    outbox: Vec<Op>,
    sending: bool,
    synced_at: Option<Instant>,
    settle_until: Option<Instant>,
    /// Guest: track key of the host-song copy sync started here. A local copy
    /// that `same_song` does not recognise (other provider, other title form)
    /// must not be started again every settle window.
    started_key: Option<String>,
    /// Tempo set for catching up (1.0 = normal).
    speed: f32,
    /// The own queue, back when leaving.
    saved_queue: Option<Queue>,
    host_gone: Option<Instant>,
    claiming: bool,
    /// Newest feed entry already shown (server ms).
    feed_seen: u64,
    /// Song key -> handle of who added it, kept after the song left the
    /// queue (so it is still known once it plays).
    picked: HashMap<String, String>,
    /// Jam time not yet written to the statistics.
    stats_at: Option<Instant>,
    stats_ms: u64,
}

impl Jam {
    fn new(code: String, host: bool, me: String, state: State) -> Self {
        let avatars = state.members.iter().filter_map(|m| Some((m.handle.clone(), m.avatar.clone()?))).collect();
        let feed_seen = state.feed.iter().map(|e| e.at_ms).max().unwrap_or(0);
        Self {
            code,
            host,
            me,
            offset_ms: state.server_ms as i64 - unix_ms() as i64,
            perms: state.perms,
            approve: state.approve_joins,
            feed: state.feed.clone(),
            state,
            listen_here: true,
            unavailable: None,
            knocks: Vec::new(),
            clock: ClockSync::default(),
            clock_at: None,
            clock_busy: false,
            by: HashMap::new(),
            votes: HashMap::new(),
            guests: Vec::new(),
            avatars,
            reacted: HashMap::new(),
            resume_at: None,
            published: None,
            publishing: false,
            live: false,
            live_tx: None,
            live_ready: false,
            host_live: false,
            checked: None,
            light: true,
            outbox: Vec::new(),
            sending: false,
            synced_at: None,
            settle_until: None,
            started_key: None,
            speed: 1.0,
            saved_queue: None,
            host_gone: None,
            claiming: false,
            feed_seen,
            picked: HashMap::new(),
            stats_at: None,
            stats_ms: 0,
        }
    }

    /// The server clock now (ms).
    fn server_now(&self) -> u64 {
        (unix_ms() as i64 + self.clock.offset().unwrap_or(self.offset_ms)).max(0) as u64
    }

    fn perms(&self) -> Perms {
        if self.host {
            self.perms
        } else {
            self.state.perms
        }
    }

    fn approve_joins(&self) -> bool {
        if self.host {
            self.approve
        } else {
            self.state.approve_joins
        }
    }

    fn member_count(&self) -> usize {
        if self.host {
            1 + self.guests.len()
        } else {
            self.state.members.len()
        }
    }

    /// The current member list (host first).
    fn members(&self) -> Vec<Member> {
        if !self.host {
            return self.state.members.clone();
        }
        std::iter::once(Member { handle: self.me.clone(), host: true, avatar: self.avatars.get(&self.me).cloned() })
            .chain(self.guests.iter().map(|g| Member { handle: g.clone(), host: false, avatar: self.avatars.get(g).cloned() }))
            .collect()
    }

    fn avatar_of(&self, handle: &str) -> Option<String> {
        if self.host {
            self.avatars.get(handle).cloned()
        } else {
            self.state.members.iter().find(|m| m.handle == handle).and_then(|m| m.avatar.clone())
        }
    }

    fn feed(&self) -> &[Event] {
        if self.host {
            &self.feed
        } else {
            &self.state.feed
        }
    }

    fn host_online(&self) -> bool {
        self.host || self.state.host_online
    }

    /// Link that invites to this jam (the QR code is drawn by the UI).
    fn link(&self) -> String {
        self.state.link.clone().unwrap_or_else(|| glyph_protocol::jam::share_text(&self.code))
    }

    /// Position of the host's song now (ms).
    fn host_position(&self) -> Option<u64> {
        self.state.position_at(self.server_now())
    }

    fn event(&mut self, who: &str, what: What) {
        let at_ms = self.server_now();
        push_feed(&mut self.feed, Event { at_ms, who: who.to_string(), what });
    }
}

/// A server answer with its error code kept (`jam_ended`, `not_in_jam`, ...).
async fn call<T>(fut: impl std::future::Future<Output = anyhow::Result<T>>) -> Result<T, (Option<String>, String)> {
    use futures::FutureExt;
    match std::panic::AssertUnwindSafe(fut).catch_unwind().await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) if glyph_core::account::is_signed_out(&e) => Err((Some("signed_out".into()), format!("{e:#}"))),
        Ok(Err(e)) => Err((glyph_core::server_client::server_error(&e).map(|(_, c)| c.to_string()), format!("{e:#}"))),
        Err(_) => Err((None, "not implemented".into())),
    }
}

/// The error text a command returns: the known codes are kept as they are
/// (the UI turns them into words), anything else is the message.
fn problem(code: Option<&str>, msg: &str) -> String {
    match code {
        Some(c @ ("jam_ended" | "not_in_jam" | "jam_removed" | "jam_denied" | "jam_full" | "not_found" | "signed_out")) => c.to_string(),
        _ => msg.to_string(),
    }
}

/// The i18n key for a problem text (or the text itself when it is none).
fn problem_key(p: &str) -> String {
    match p {
        "jam_ended" => "jam.err.ended",
        "not_in_jam" | "jam_removed" => "jam.err.removed",
        "jam_denied" => "jam.err.denied",
        "jam_full" => "jam.err.full",
        "not_found" => "jam.err.server",
        "signed_out" => "jam.sign_in",
        other => other,
    }
    .to_string()
}

/// The call failed because the jam is gone for this app.
fn gone(code: Option<&str>) -> bool {
    matches!(code, Some("jam_ended" | "not_in_jam" | "jam_removed" | "signed_out"))
}

fn reaction_key(r: Reaction) -> &'static str {
    match r {
        Reaction::Heart => "jam.r.heart",
        Reaction::Fire => "jam.r.fire",
        Reaction::Sparkles => "jam.r.sparkles",
        Reaction::ThumbsUp => "jam.r.thumbs_up",
    }
}

/// How a push session ended.
enum LiveEnd {
    /// The loop is over (jam left, ended, or handed over).
    Stop,
    /// Connect again right away (someone took over as host).
    Again,
    /// Long poll for [`LIVE_RETRY`], then try again.
    Later,
    /// No pushes for this jam.
    Never,
}

impl LiveEnd {
    fn closed(code: Option<u16>) -> Self {
        if code == Some(LIVE_CLOSE_AGAIN) {
            LiveEnd::Again
        } else {
            LiveEnd::Later
        }
    }

    fn refused(code: Option<&str>) -> Self {
        match code {
            Some("jam_push_off" | "jam_push_busy" | "websocket_required" | "not_found") => LiveEnd::Never,
            _ => LiveEnd::Later,
        }
    }
}

/// What came of asking the server.
#[derive(PartialEq)]
enum Asked {
    Done,
    /// Try again after a pause.
    Failed,
    /// The loop is over.
    Over,
}

// jam: commands

fn account_handle(core: &Core) -> Result<String, String> {
    core.backend_or_err()?.account().map(|a| a.account.handle).ok_or_else(|| "signed_out".to_string())
}

/// The picture of a member: the local file when fetched (else fetched now).
fn avatar_url(core: &Core, handle: &str, sha: Option<String>) -> Option<String> {
    let sha = sha?;
    {
        let mut imgs = lock(&rt().images);
        match imgs.get(&sha) {
            Some(Some(p)) => return Some(crate::host::asset_url(p)),
            Some(None) => return None,
            None => {
                imgs.insert(sha.clone(), None);
            }
        }
    }
    let b = core.backend()?;
    let h = handle.to_string();
    crate::rt::spawn(async move {
        let r = b.profile_image(&h, &sha).await;
        if let Err(e) = &r {
            tracing::info!("jam: profile image: {e:#}");
        }
        lock(&rt().images).insert(sha.clone(), r.ok());
    });
    None
}

/// The first `limit` songs of the host's jam queue (its hand-queued songs).
fn host_items(q: &Queue, j: &Jam, limit: usize) -> Vec<Item> {
    q.upcoming()
        .into_iter()
        .take(q.manual_len().min(MAX_QUEUE).min(limit))
        .map(|tr| {
            let id = track_key(tr);
            Item {
                by: j.by.get(&id).cloned().unwrap_or_else(|| j.me.clone()),
                votes: j.votes.get(&id).map(|v| v.iter().cloned().collect()).unwrap_or_default(),
                id,
                track: tr.clone(),
            }
        })
        .collect()
}

/// What plays now, as published.
fn host_now(core: &Core, j: &Jam) -> Option<Now> {
    let (cur, resolving, restored_pos) = {
        let st = core.st();
        (st.current.clone(), st.resolving, st.restored_pos)
    };
    let resolved = match (&cur, last_load()) {
        (Some(c), Some((tr, _))) if same_song(c, &tr) => Some(tr),
        _ => None,
    };
    let hold = rt().hold.load(Ordering::Relaxed);
    let playing = is_playing(core);
    let pos = if !playing && !resolving {
        restored_pos.unwrap_or_else(|| position(core))
    } else {
        position(core)
    };
    cur.map(|track| Now {
        track,
        position_ms: pos.as_millis() as u64,
        playing: playing || (resolving && !hold),
        // The server fills it in while the clock is not synced yet.
        at_ms: if j.clock.is_empty() { 0 } else { j.server_now() },
        resolved,
    })
}

fn feed_json(e: &Event) -> Value {
    let (what, title, reaction) = match &e.what {
        What::Joined => ("joined", None, None),
        What::Left => ("left", None, None),
        What::Added { title } => ("added", Some(title.clone()), None),
        What::Played { title } => ("played", Some(title.clone()), None),
        What::React { reaction } => ("react", None, Some(*reaction)),
        What::Host => ("host", None, None),
    };
    json!({ "at_ms": e.at_ms, "who": e.who, "what": what, "title": title, "reaction": reaction })
}

/// `{ jam, waiting }` as the Jam page wants it.
fn snapshot(core: &Core, queue_all: bool) -> Value {
    let u = lock(&rt().jam);
    let waiting = u.waiting.clone();
    let Some(j) = u.jam.as_ref() else { return json!({ "jam": null, "waiting": waiting }) };
    let limit = if queue_all { usize::MAX } else { 20 };
    let (items, queue_len, now) = if j.host {
        let st = core.st();
        (host_items(&st.queue, j, limit), st.queue.manual_len().min(MAX_QUEUE), None)
    } else {
        let now = j.state.now.as_ref().map(|n| {
            json!({ "track": n.track, "playing": n.playing, "position_ms": j.host_position().unwrap_or(n.position_ms) })
        });
        (j.state.queue.iter().take(limit).cloned().collect(), j.state.queue.len(), now)
    };
    let now = if j.host {
        host_now(core, j).map(|n| json!({ "track": n.track, "playing": n.playing, "position_ms": n.position_ms }))
    } else {
        now
    };
    let host_handle = if j.host { j.me.clone() } else { j.state.host.clone() };
    let members: Vec<Value> = j
        .members()
        .into_iter()
        .map(|m| json!({ "handle": m.handle, "host": m.host, "avatar": avatar_url(core, &m.handle, m.avatar.clone()) }))
        .collect();
    let queue: Vec<Value> = items
        .iter()
        .map(|i| json!({ "id": i.id, "track": i.track, "by": i.by, "votes": i.votes, "voted": i.votes.iter().any(|v| *v == j.me) }))
        .collect();
    let knocks: Vec<Value> = j.knocks.iter().map(|(h, a)| json!({ "handle": h, "avatar": avatar_url(core, h, a.clone()) })).collect();
    let feed: Vec<Value> = j.feed().iter().map(feed_json).collect();
    let _ = j.avatar_of("");
    json!({
        "jam": {
            "code": j.code, "host": j.host, "me": j.me, "host_handle": host_handle, "link": j.link(),
            "members": members, "perms": j.perms(), "approve_joins": j.approve_joins(),
            "listen_here": j.listen_here, "unavailable": j.unavailable.is_some(), "host_online": j.host_online(),
            "now": now, "queue": queue, "queue_len": queue_len, "knocks": knocks, "feed": feed, "server_ms": j.server_now(),
        },
        "waiting": waiting,
    })
}

pub fn jam_state(core: C<'_>, queue_all: Option<bool>) -> Value {
    snapshot(&core, queue_all.unwrap_or(false))
}

pub async fn jam_start(core: C<'_>) -> Res {
    let core = core.clone();
    let b = core.backend_or_err()?;
    let me = account_handle(&core)?;
    {
        let mut u = lock(&rt().jam);
        if u.busy {
            drop(u);
            return Ok(snapshot(&core, false));
        }
        u.resume = None;
        u.resume_at = None;
        u.resume_tries = 0;
    }
    if jam_active() {
        leave(&core);
    }
    lock(&rt().jam).busy = true;
    let r = call(b.jam_start()).await;
    lock(&rt().jam).busy = false;
    match r {
        Ok(state) => {
            let code = state.code.clone();
            let mut j = Jam::new(code.clone(), true, me.clone(), state);
            // Always start a new jam with all guest controls enabled by default
            // (even against older servers that return restrictive defaults).
            j.perms = Perms::default();
            // Save the host's own queue and start the jam with an empty jam queue.
            let (saved_q, cleared) = {
                let mut st = core.st();
                let saved = st.queue.clone();
                let had_manual = st.queue.manual_len() > 0;
                if had_manual {
                    st.queue.clear_manual();
                }
                (saved, had_manual)
            };
            if cleared {
                core.queue_changed();
                core.emit_queue();
            }
            save_jam(&code, &me, true, Some(&saved_q));
            j.saved_queue = Some(saved_q);
            lock(&rt().jam).jam = Some(j);
            bump();
            host_loop(&core);
            Ok(snapshot(&core, false))
        }
        Err((c, msg)) => Err(problem(c.as_deref(), &msg)),
    }
}

/// Joins the jam with this code. When the host lets people in by hand, this
/// returns `waiting` and keeps asking until they do.
async fn join(core: &Arc<Core>, text: &str) -> Result<(), String> {
    let Some(code) = glyph_protocol::jam::normalize_code(text) else { return Err("That is not a Jam code.".into()) };
    if lock(&rt().jam).jam.as_ref().is_some_and(|j| j.code == code) {
        return Ok(());
    }
    let b = core.backend_or_err()?;
    let me = account_handle(core)?;
    {
        let mut u = lock(&rt().jam);
        if u.busy {
            return Ok(());
        }
        u.busy = true;
        u.waiting = None;
        u.resume = None;
        u.resume_at = None;
        u.resume_tries = 0;
    }
    if jam_active() {
        leave(core);
    }
    let gen = bump();
    let r = call(b.jam_join(&code)).await;
    lock(&rt().jam).busy = false;
    match r {
        Ok(res) if res.waiting => {
            lock(&rt().jam).waiting = Some(code.clone());
            knock_loop(core.clone(), code, me, gen);
            Ok(())
        }
        Ok(res) => match res.state {
            // Own jam (another device of this account): not as a guest.
            Some(state) if state.host == me => Err("That is your own Jam.".into()),
            Some(state) => {
                enter_guest(core, code, me, state, true, None, false);
                Ok(())
            }
            None => Err("not_found".into()),
        },
        Err((c, msg)) => Err(problem(c.as_deref(), &msg)),
    }
}

/// Asks again every few seconds until the host lets us in (or says no).
fn knock_loop(core: Arc<Core>, code: String, me: String, gen: u64) {
    crate::rt::spawn(async move {
        loop {
            tokio::time::sleep(KNOCK_EVERY).await;
            if cur_gen() != gen {
                return;
            }
            let Some(b) = core.backend() else { return };
            let r = call(b.jam_join(&code)).await;
            if cur_gen() != gen {
                return;
            }
            match r {
                Ok(res) if res.waiting => continue,
                Ok(res) => {
                    lock(&rt().jam).waiting = None;
                    match res.state {
                        Some(state) if state.host == me => toast_info(&core, "jam.err.own"),
                        Some(state) => enter_guest(&core, code.clone(), me.clone(), state, true, None, true),
                        None => toast_info(&core, "jam.err.server"),
                    }
                    return;
                }
                Err((c, msg)) => {
                    lock(&rt().jam).waiting = None;
                    toast(&core, &problem_key(&problem(c.as_deref(), &msg)), Value::Null, None, "info");
                    return;
                }
            }
        }
    });
}

pub async fn jam_join(core: C<'_>, code: String) -> Res {
    let core = core.clone();
    join(&core, &code).await?;
    Ok(snapshot(&core, false))
}

/// In as a guest: the queue shows the host's (the own one comes back when
/// leaving), playback follows the host.
fn enter_guest(core: &Arc<Core>, code: String, me: String, state: State, listen_here: bool, saved_queue: Option<Queue>, say: bool) {
    let host = state.host.clone();
    let mut j = Jam::new(code.clone(), false, me.clone(), state);
    j.listen_here = listen_here;
    let saved_q = saved_queue.unwrap_or_else(|| core.st().queue.clone());
    save_jam(&code, &me, listen_here, Some(&saved_q));
    j.saved_queue = Some(saved_q);
    {
        let mut u = lock(&rt().jam);
        u.jam = Some(j);
        u.waiting = None;
        u.resume = None;
        u.resume_at = None;
        u.resume_tries = 0;
    }
    bump();
    mirror_queue(core);
    guest_loop(core);
    sync(core);
    emit_jam(core);
    if say {
        toast(core, "jam.joined_you", Value::Null, Some(format!("@{host}")), "ok");
    }
}

/// Resumes an active jam as its host after the app restarted.
fn resume_host(core: &Arc<Core>, me: String, state: State, saved_queue: Option<Queue>) {
    let code = state.code.clone();
    let mut j = Jam::new(code.clone(), true, me.clone(), state.clone());
    j.guests = state.members.iter().filter(|m| !m.host && m.handle != j.me).map(|m| m.handle.clone()).collect();
    for item in &state.queue {
        j.by.insert(item.id.clone(), item.by.clone());
        if !item.votes.is_empty() {
            j.votes.insert(item.id.clone(), item.votes.iter().cloned().collect());
        }
    }
    let restore_queue = {
        let mut st = core.st();
        if st.queue.manual_len() == 0 && !state.queue.is_empty() {
            let manual: Vec<Track> = state.queue.iter().map(|i| i.track.clone()).collect();
            let after: Vec<Track> = if st.queue.upcoming().is_empty() {
                state.after.clone()
            } else {
                st.queue.upcoming_context().into_iter().cloned().collect()
            };
            guard(|| st.queue.mirror(manual, after));
            true
        } else {
            for tr in st.queue.upcoming().into_iter().take(st.queue.manual_len()) {
                j.by.entry(track_key(tr)).or_insert_with(|| j.me.clone());
            }
            false
        }
    };
    if restore_queue {
        core.queue_changed();
        core.emit_queue();
    }
    let restore_now = {
        let st = core.st();
        st.current.is_none().then(|| state.now.clone()).flatten()
    };
    save_jam(&code, &me, true, saved_queue.as_ref());
    j.saved_queue = saved_queue;
    if let Some(n) = restore_now {
        j.resume_at = state.position_at(j.server_now());
        let track = n.resolved.unwrap_or(n.track);
        lock(&rt().jam).jam = Some(j);
        bump();
        core.start_track(track);
        rt().hold.store(true, Ordering::Relaxed);
    } else {
        lock(&rt().jam).jam = Some(j);
        bump();
    }
    host_loop(core);
    emit_jam(core);
}

/// Checks if the saved jam from the previous session is still live and rejoins it.
fn resume_saved(core: &Arc<Core>, b: Arc<Backend>, saved: SavedJam, gen: u64) {
    let core = core.clone();
    crate::rt::spawn(async move {
        let r = call(b.jam_state(&saved.code, 0)).await;
        enum Action {
            Host(State),
            Guest(State),
            Clear,
            None,
        }
        let act = {
            let mut u = lock(&rt().jam);
            u.resuming = false;
            if cur_gen() != gen
                || u.jam.is_some()
                || u.waiting.is_some()
                || u.resume.as_ref().map(|s| &s.code) != Some(&saved.code)
            {
                Action::None
            } else {
                match r {
                    Ok(state) => {
                        u.resume = None;
                        u.resume_at = None;
                        u.resume_tries = 0;
                        if state.host == saved.handle {
                            Action::Host(state)
                        } else {
                            Action::Guest(state)
                        }
                    }
                    Err((c, _)) if gone(c.as_deref()) => {
                        u.resume = None;
                        u.resume_at = None;
                        u.resume_tries = 0;
                        Action::Clear
                    }
                    Err((_, msg)) => {
                        tracing::info!("jam resume: {msg}");
                        u.resume_tries = u.resume_tries.saturating_add(1);
                        let delay = (1u64 << u.resume_tries.min(5)).min(30);
                        u.resume_at = Some(Instant::now() + Duration::from_secs(delay));
                        Action::None
                    }
                }
            }
        };
        let saved_q = queue_from_snapshot(saved.saved_queue);
        match act {
            Action::Host(state) => resume_host(&core, saved.handle, state, saved_q),
            Action::Guest(state) => enter_guest(&core, state.code.clone(), saved.handle, state, saved.listen_here, saved_q, false),
            Action::Clear => {
                clear_saved_jam();
                // The jam ended while closed: restore pre-jam queue so any
                // host-persisted jam queue does not linger.
                if let Some(q) = saved_q {
                    let should_restore = core.st().queue.manual_len() > 0;
                    if should_restore {
                        core.st().queue = q;
                        core.queue_changed();
                        core.emit_queue();
                    }
                }
            }
            Action::None => {}
        }
    });
}

pub fn jam_leave(core: C<'_>, code: Option<String>) {
    let waiting = lock(&rt().jam).waiting.clone();
    if waiting.is_some() && (code.is_none() || code == waiting) && !jam_active() {
        // Stops waiting to be let in.
        lock(&rt().jam).waiting = None;
        bump();
        if let (Some(b), Some(code)) = (core.backend(), waiting) {
            crate::rt::spawn(async move {
                let _ = call(b.jam_leave(&code)).await;
            });
        }
        return;
    }
    leave(core);
}

/// Leaves the jam; the host ends it for everyone.
fn leave(core: &Core) {
    let Some(j) = lock(&rt().jam).jam.take() else { return };
    bump();
    clear_saved_jam();
    let (code, host) = (j.code.clone(), j.host);
    after(core, j);
    if let Some(b) = core.backend() {
        crate::rt::spawn(async move {
            let _ = call(b.jam_leave(&code)).await;
        });
    }
    toast_info(core, if host { "jam.ended_you" } else { "jam.left" });
    emit_jam(core);
}

/// The jam is gone for this app (ended, removed): say why.
fn lost(core: &Core, why: String) {
    let Some(j) = lock(&rt().jam).jam.take() else { return };
    bump();
    clear_saved_jam();
    after(core, j);
    toast(core, &problem_key(&why), Value::Null, None, "info");
    emit_jam(core);
}

/// Someone else took over this app's jam: back in as a guest.
fn demote(core: &Arc<Core>) {
    let Some(j) = lock(&rt().jam).jam.take() else { return };
    bump();
    let code = j.code.clone();
    after(core, j);
    toast_info(core, "jam.taken_over");
    emit_jam(core);
    let core = core.clone();
    crate::rt::spawn(async move {
        if let Err(e) = join(&core, &code).await {
            if gone(Some(e.as_str())) {
                clear_saved_jam();
            }
            toast(&core, &problem_key(&e), Value::Null, None, "info");
        }
    });
}

/// Back to normal after a jam: tempo, the own queue (never keeping the jam
/// queue), nothing shown that is not loaded here.
fn after(core: &Core, mut j: Jam) {
    let (ms, people) = take_stats(&mut j);
    write_stats(core, ms, &people);
    if !j.host {
        if (j.speed - 1.0).abs() > f32::EPSILON {
            if let Some(p) = &core.player {
                p.set_speed(1.0);
            }
        }
        if !j.listen_here {
            clear_remote(core);
        }
    }
    if let Some(q) = j.saved_queue {
        core.st().queue = q;
        core.queue_changed();
        core.emit_queue();
    } else if core.st().queue.manual_len() > 0 {
        core.st().queue.clear_manual();
        core.queue_changed();
        core.emit_queue();
    }
}

/// The host's song shown while listening at the host is not loaded here:
/// forget it.
fn clear_remote(core: &Core) {
    {
        let mut st = core.st();
        st.current = None;
        st.restored_pos = None;
        st.restored_duration = None;
    }
    *lock(&rt().shown) = None;
    core.emit_player();
}

// jam: host settings and members

pub fn jam_set_perms(core: C<'_>, perms: Perms) -> Value {
    if let Some(j) = lock(&rt().jam).jam.as_mut().filter(|j| j.host) {
        j.perms = perms;
    }
    snapshot(&core, false)
}

pub fn jam_set_approve(core: C<'_>, on: bool) -> Value {
    if let Some(j) = lock(&rt().jam).jam.as_mut().filter(|j| j.host) {
        j.approve = on;
    }
    snapshot(&core, false)
}

/// Host: lets someone in who knocked, or not.
pub fn jam_admit(core: C<'_>, handle: String, allow: bool) -> Value {
    let code = {
        let mut u = lock(&rt().jam);
        u.jam.as_mut().filter(|j| j.host).map(|j| {
            j.knocks.retain(|(h, _)| *h != handle);
            j.code.clone()
        })
    };
    if let (Some(code), Some(b)) = (code, core.backend()) {
        // Let in: the server sends the usual `Join`.
        let h = handle.clone();
        crate::rt::spawn(async move {
            if let Err((_, e)) = call(b.jam_admit(&code, &h, allow)).await {
                tracing::info!("jam admit: {e}");
            }
        });
    }
    snapshot(&core, false)
}

/// Host: removes someone from the jam (they cannot join again).
pub fn jam_kick(core: C<'_>, handle: String) -> Value {
    let code = {
        let mut u = lock(&rt().jam);
        u.jam.as_mut().filter(|j| j.host).map(|j| {
            j.guests.retain(|g| *g != handle);
            j.code.clone()
        })
    };
    if let (Some(code), Some(b)) = (code, core.backend()) {
        let h = handle.clone();
        crate::rt::spawn(async move {
            if let Err((_, e)) = call(b.jam_kick(&code, &h)).await {
                tracing::info!("jam kick: {e}");
            }
        });
    }
    snapshot(&core, false)
}

/// Votes for (or takes the vote back from) a queued song.
pub fn jam_vote(core: C<'_>, id: String) -> Value {
    enum Do {
        Host(String, bool),
        Nothing,
        NotAllowed,
    }
    let act = {
        let mut u = lock(&rt().jam);
        match u.jam.as_mut() {
            None => Do::Nothing,
            Some(j) if j.host => {
                let up = !j.votes.get(&id).is_some_and(|v| v.contains(&j.me));
                Do::Host(j.me.clone(), up)
            }
            Some(j) if j.state.perms.add => {
                // Show it at once; the host's next state confirms it.
                let me = j.me.clone();
                let mut up = true;
                if let Some(i) = j.state.queue.iter_mut().find(|i| i.id == id) {
                    up = !i.votes.contains(&me);
                    if up {
                        i.votes.push(me);
                    } else {
                        i.votes.retain(|v| *v != me);
                    }
                }
                j.outbox.push(Op::Vote { item: id.clone(), up });
                wake_net();
                Do::Nothing
            }
            Some(_) => Do::NotAllowed,
        }
    };
    match act {
        Do::Host(me, up) => host_vote(&core, &id, &me, up),
        Do::NotAllowed => toast_info(&core, "jam.not_allowed"),
        Do::Nothing => {}
    }
    snapshot(&core, false)
}

/// Takes a song out of the jam queue (host: any, guest: own).
pub fn jam_remove(core: C<'_>, id: String) -> Value {
    remove_item(&core, &id);
    snapshot(&core, false)
}

fn remove_item(core: &Core, id: &str) {
    enum Do {
        Host,
        Guest,
        NotAllowed,
        Nothing,
    }
    let act = {
        let mut u = lock(&rt().jam);
        match u.jam.as_mut() {
            None => Do::Nothing,
            Some(j) if j.host => Do::Host,
            Some(j) if j.state.queue.iter().any(|i| i.id == id && i.by == j.me) => {
                j.state.queue.retain(|i| i.id != id);
                j.outbox.push(Op::Remove { item: id.to_string() });
                Do::Guest
            }
            Some(_) => Do::NotAllowed,
        }
    };
    match act {
        Do::Host => host_remove(core, id),
        Do::Guest => mirror_queue(core),
        Do::NotAllowed => toast_info(core, "jam.not_allowed"),
        Do::Nothing => {}
    }
}

/// A reaction to the song playing.
pub fn jam_react(core: C<'_>, reaction: Reaction) -> Value {
    if let Some(j) = lock(&rt().jam).jam.as_mut() {
        if !j.reacted.get(&j.me).is_some_and(|at| at.elapsed() < REACT_GAP) {
            j.reacted.insert(j.me.clone(), Instant::now());
            if j.host {
                let me = j.me.clone();
                j.event(&me, What::React { reaction });
            } else {
                j.outbox.push(Op::React { reaction });
                wake_net();
            }
        }
    }
    snapshot(&core, false)
}

/// Guest: the music plays here, or only at the host's device.
pub fn jam_set_listen_here(core: C<'_>, here: bool) -> Value {
    let core = core;
    let changed = {
        let mut u = lock(&rt().jam);
        match u.jam.as_mut().filter(|j| !j.host && j.listen_here != here) {
            Some(j) => {
                j.listen_here = here;
                j.synced_at = None;
                j.settle_until = None;
                j.speed = 1.0;
                Some((j.code.clone(), j.me.clone(), j.saved_queue.clone()))
            }
            None => None,
        }
    };
    if let Some((code, me, saved_q)) = changed {
        save_jam(&code, &me, here, saved_q.as_ref());
        if here {
            // `sync` starts the host's song here.
            clear_remote(core);
        } else if !remote_send(Cmd::Pause(true)) {
            if let Some(p) = &core.player {
                p.set_speed(1.0);
                p.stop();
            }
        }
        sync(core);
    }
    snapshot(core, false)
}

fn set_live(gen: u64, tx: Option<tokio::sync::mpsc::Sender<Live>>) {
    if cur_gen() != gen {
        return;
    }
    if let Some(j) = lock(&rt().jam).jam.as_mut() {
        j.live = tx.is_some();
        j.live_tx = tx;
        if !j.live {
            j.live_ready = false;
            j.host_live = false;
        }
    }
}

// jam: every 100 ms

fn jam_tick(core: &Arc<Core>) {
    let pending = {
        let mut u = lock(&rt().jam);
        if u.pending.is_some() && core.backend().is_some() && !u.busy {
            u.resume = None;
            u.resume_at = None;
            u.resume_tries = 0;
            u.pending.take()
        } else {
            None
        }
    };
    if let Some(link) = pending {
        open_link(core, &link);
    }
    let to_resume = {
        let mut u = lock(&rt().jam);
        if u.jam.is_none()
            && u.waiting.is_none()
            && !u.busy
            && !u.resuming
            && u.resume.is_some()
            && u.resume_at.is_none_or(|t| Instant::now() >= t)
        {
            if let Some(b) = core.backend() {
                if let Some(acc) = b.account() {
                    let saved = u.resume.clone().unwrap();
                    if acc.account.handle != saved.handle {
                        u.resume = None;
                        u.resume_at = None;
                        u.resume_tries = 0;
                        Some(Err(()))
                    } else {
                        u.resuming = true;
                        Some(Ok((b, saved, cur_gen())))
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    };
    match to_resume {
        Some(Ok((b, saved, gen))) => resume_saved(core, b, saved, gen),
        Some(Err(())) => clear_saved_jam(),
        None => {}
    }
    let (host, clock_due) = {
        let u = lock(&rt().jam);
        let Some(j) = u.jam.as_ref() else { return };
        let due = !j.clock_busy && j.clock_at.is_none_or(|t| t.elapsed() >= if j.clock.len() < CLOCK_FIRST { CLOCK_QUICK } else { CLOCK_EVERY });
        (j.host, due)
    };
    if clock_due {
        clock_sample(core);
    }
    tick_stats(core);
    if host {
        resume(core);
        maybe_publish(core);
        return;
    }
    let (flush, do_sync, take_over) = {
        let u = lock(&rt().jam);
        let Some(j) = u.jam.as_ref() else { return };
        (
            !j.sending && !j.outbox.is_empty(),
            j.synced_at.is_none_or(|t| t.elapsed() >= SYNC_EVERY),
            !j.claiming
                && j.host_gone.is_some_and(|since| {
                    let offline = HOST_TIMEOUT_MS + since.elapsed().as_millis() as u64;
                    glyph_core::jam::should_take_over(&j.state.members, &j.me, offline)
                }),
        )
    };
    if flush {
        flush_outbox(core);
    }
    if do_sync {
        sync(core);
    }
    if take_over {
        take_over_host(core);
    }
}

/// One timed request for the clock sync.
fn clock_sample(core: &Arc<Core>) {
    let Some(b) = core.backend() else { return };
    let code = {
        let mut u = lock(&rt().jam);
        let Some(j) = u.jam.as_mut() else { return };
        j.clock_busy = true;
        j.clock_at = Some(Instant::now());
        j.code.clone()
    };
    let (core, gen) = (core.clone(), cur_gen());
    crate::rt::spawn(async move {
        let r = call(b.jam_time(&code)).await;
        if cur_gen() != gen {
            return;
        }
        match r {
            Ok((sent, server, recv)) => {
                if let Some(j) = lock(&rt().jam).jam.as_mut() {
                    j.clock_busy = false;
                    j.clock.add(sent, server, recv);
                }
            }
            Err((c, msg)) if gone(c.as_deref()) => {
                lost(&core, problem(c.as_deref(), &msg));
            }
            Err(_) => {
                if let Some(j) = lock(&rt().jam).jam.as_mut() {
                    j.clock_busy = false;
                }
            }
        }
    });
}

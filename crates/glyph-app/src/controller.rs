//! The app's state and logic without GPUI: what `src/app` does for the GPUI
//! window, here for the Svelte UI. Ported step by step; `docs/TAURI.md`
//! lists what is done.
//!
//! One `Core` lives for the whole app. UI commands (`commands.rs`) call its
//! methods; it tells the UI about changes with events named `glyph://<name>`
//! (`player`, `queue`, `library`, `config`, `backend`, `toast`, ...).

mod availability;
mod controls;
mod events;
mod persistence;
mod playback;
mod pump;
mod queue;

use self::persistence::{spawn_saver, SaveJob};
use crate::dto;
use crate::host::Host;
use glyph_audio::PlayerController;
use glyph_core::{Backend, Config, Library, ListKey, Queue};
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock, Weak};
use std::time::{Duration, Instant};

/// Where a song was started from (the open page); the UI says it with `play`.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct PlayFrom {
    /// The open list: its listening counts for the sidebar.
    pub list: Option<ListKey>,
    /// The open artist page: the artist joins "recently played".
    pub artist: Option<String>,
    /// Picked from the search results: remembered in the search dropdown.
    pub search: bool,
    #[serde(skip)]
    pub radio_artist: Option<String>,
}

/// The last search of the UI: what `search_more` adds to (src/app/search.rs).
#[derive(Default)]
pub struct SearchCache {
    pub query: String,
    pub tracks: Vec<Track>,
    pub scores: Vec<f32>,
    pub seen: HashSet<String>,
    /// Where each source listed the results: catalogs send what most people
    /// mean first.
    pub places: glyph_core::taste::Places,
    /// The first rows on screen: they stay there once people read them.
    pub first_rows: Vec<String>,
    pub page: usize,
    pub exhausted: bool,
    /// Counts searches: an older one stops when a newer one started.
    pub seq: u64,
    pub lyric_hits: Vec<(Track, String)>,
    /// Mixes made for the user that fit the query (Daily Mixes, a theme mix).
    pub mixes: Vec<glyph_core::taste::DailyMix>,
    /// The theme mix is done (cached, or built with everything): not rebuilt.
    pub mixes_final: bool,
    /// The server's songs for the query's theme, once they came (Server Taste).
    pub theme_server: Option<glyph_protocol::TasteThemeResponse>,
    /// The server was asked for the theme and has not answered yet.
    pub theme_waiting: bool,
    /// All sources answered: the search hits can go into the theme mix.
    pub results_in: bool,
    pub errors: Vec<Value>,
    pub loading: bool,
    pub loading_more: bool,
    /// When the first results came in: later better hits no longer push
    /// the first rows around.
    pub shown_at: Option<Instant>,
}

/// One cached theme mix of a search (saved next to the library, per account).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ThemeMixEntry {
    pub date_key: String,
    pub built_at_s: u64,
    /// `None`: not enough songs for this theme (also remembered).
    pub mix: Option<glyph_core::taste::DailyMix>,
}

/// Home feeds as last loaded (recommended, popular, new from followed artists).
#[derive(Default)]
pub struct Feeds {
    /// Last recommendation explanations. Never saved to disk.
    pub reasons: std::collections::VecDeque<(String, serde_json::Value)>,
    pub recs: Vec<Track>,
    pub trending: Vec<Track>,
    pub community_liked: Vec<Track>,
    pub community_played: Vec<Track>,
    pub community_hot: Vec<Track>,
    pub chart_stats: Option<glyph_core::server_client::ChartStats>,
    pub new_releases: Vec<glyph_core::providers::deezer::Release>,
    pub mixes: Vec<glyph_core::taste::DailyMix>,
    /// Theme mixes made for searches ("Hip-Hop Mix"), by theme key: reused
    /// for the rest of the day, so searching again is instant.
    pub theme_mixes: HashMap<String, ThemeMixEntry>,
    /// Whose saved theme mixes `theme_mixes` holds (the library file).
    pub theme_mixes_scope: Option<std::path::PathBuf>,
    pub loading: bool,
    /// Counts reloads: a load started before the last reload drops its result.
    pub epoch: u64,
}

pub struct State {
    pub config: Config,
    pub library: Library,
    pub queue: Queue,
    queue_undo: Option<queue::Undo>,
    pub current: Option<Track>,
    /// "Playing from ..." label of the queue.
    pub context: Option<String>,
    /// The current song's source is being looked up.
    pub resolving: bool,
    /// Volume before muting.
    pub muted_volume: Option<f32>,
    pub loop_ab: Option<(f64, f64)>,
    /// The A and B marks as set, also while only one is there yet.
    pub loop_marks: (Option<f64>, Option<f64>),
    /// The section saved for the song that is loading: set once it plays.
    pub pending_saved_loop: Option<(f64, f64)>,
    pub error: Option<String>,
    pub first_run: bool,
    /// Gapless: the next song, already handed to the player (key, resolved).
    pub preloaded: Option<(String, Track)>,
    /// Last try to preload (current key, next key, when), so a slow source
    /// is not asked again every tick.
    pub preload_attempt: Option<(String, String, Instant)>,
    /// A song was clicked while the backend still started: it loads when ready.
    pub pending_start: bool,
    /// Unplayable songs skipped in a row.
    pub skip_streak: u32,
    /// Where this play last needed a new stream. Reset on a track switch.
    pub stream_refresh_at: Option<Duration>,
    /// The track whose broken local file was already dropped.
    pub repaired_file: Option<String>,
    pub redownloaded_broken: HashSet<String>,
    /// The list the queue was started from (its listening counts).
    pub playing_from: Option<ListKey>,
    /// The artist page the queue was started from.
    pub recent_artist_ctx: Option<String>,
    /// The artist entry for "recently played" of the song being started.
    pub pending_recent_artist: Option<(String, Option<Track>)>,
    /// The listen of the current song was counted for `playing_from`.
    pub listen_counted: bool,
    /// The playback outcome (completion or skip) of `current` was already recorded for Taste.
    pub outcome_recorded: bool,
    pub current_place: Option<glyph_core::taste::MisfitPlace>,
    pub radio_artist: Option<String>,
    /// Last unix timestamp a replay/rewind intent was logged for `current` (debounce).
    pub last_replay_s: u64,
    /// Incremented whenever the active track changes (guards position sidecar merges).
    pub playback_seq: u64,
    /// The audio provider may use a different ID from the selected library song.
    pub loaded_track: Option<(u64, glyph_protocol::ProviderId, String)>,
    /// Position restored from disk while playback is still paused and unresolved.
    pub restored_pos: Option<Duration>,
    /// Duration restored from disk as a fallback before the audio engine opens.
    pub restored_duration: Option<Duration>,
    /// Target seek offset applied once the restored track finishes resolving.
    pub resume_at: Option<Duration>,
    /// User asked to pause while the restored/new song was resolving.
    pub hold_play: bool,
    /// `player_state()` still holds a previous track (fade-out or failure) rather than `current`.
    pub player_stale: bool,
    /// Radio tracks are being fetched asynchronously after the queue ended.
    pub radio_loading: bool,
    /// Whether `prefetch_upcoming` has already been triggered for the current track
    /// (deferred until the current song is audibly playing so prewarming never
    /// competes with first-packet startup).
    pub upcoming_prefetched: bool,
    pub search: SearchCache,
    pub feeds: Feeds,
}

pub struct Core {
    this: Weak<Self>,
    pub host: Arc<dyn Host>,
    pub backend: RwLock<Option<Arc<Backend>>>,
    pub backend_state: Mutex<Value>,
    pub player: Option<PlayerController>,
    pub st: Mutex<State>,
    acct: OnceLock<Arc<crate::account::Acct>>,
    discover: OnceLock<crate::discover::Discover>,
    transfer: OnceLock<Arc<crate::transfer::Transfer>>,
    plugins: OnceLock<Arc<crate::plugins::PluginState>>,
    library_dirty: AtomicBool,
    /// Listening activity changed (`None`: nothing to write): persisted via
    /// lightweight `library.activity.json` without rewriting playlists, at
    /// this time at the latest (`save_due`).
    activity_due: Mutex<Option<Instant>>,
    /// Bumped whenever the library changes so watchers (auto-downloads) wake
    /// on demand instead of polling every 2 seconds.
    library_gen: AtomicU64,
    library_notify: tokio::sync::Notify,
    /// A batched library event is due at this time (`library_changed_soon`,
    /// `emit_library_soon`).
    library_emit_at: Mutex<Option<Instant>>,
    /// Hash of each part of the library the UI was last sent (`None`: it
    /// has nothing yet, the next event is whole). Held while sending, so
    /// events never overtake each other.
    library_sent: Mutex<Option<HashMap<String, u64>>>,
    /// The UI is in the background (Android): library events wait and
    /// background timers slow down.
    ui_hidden: AtomicBool,
    ui_notify: tokio::sync::Notify,
    /// Wakes `glyph-pump` immediately on media keys, UI resume, or state events.
    pump_wake_tx: flume::Sender<()>,
    pump_wake_rx: flume::Receiver<()>,
    /// A library event waited while the UI was in the background.
    library_unsent: AtomicBool,
    config_dirty: AtomicBool,
    playback_dirty: AtomicBool,
    playback_pos_dirty: AtomicBool,
    playback_pos_saved: Mutex<Option<(u64, u64)>>,
    /// `track_key`s currently known to be unavailable (from server or failed checks/playback).
    unavailable: Mutex<HashSet<String>>,
    /// `track_key` -> the UI's own keys (`title|artist`, trimmed + lowercased)
    /// seen for it, so updates reach the screen, which keys songs differently.
    ui_keys: Mutex<HashMap<String, HashSet<String>>>,
    /// Generation counter cancelling superseded debounced queue pre-checks.
    queue_check_gen: AtomicU64,
    /// Recently verified playable queue tracks (`track_key` -> when verified).
    queue_checked_ok: Mutex<HashMap<String, Instant>>,
    /// `track_key`s currently being pre-checked in the background.
    queue_checking: Mutex<HashSet<String>>,
    /// Coalescing background persistence channel so disk writes never stall `glyph-pump`.
    save_tx: flume::Sender<SaveJob>,
}

impl Core {
    pub fn new(host: Arc<dyn Host>) -> Arc<Self> {
        crate::host::set(host.clone());
        let first_run = !Config::path().exists();
        let mut config = Config::load().unwrap_or_else(|e| {
            tracing::warn!(error = %e, "config: load failed, using defaults");
            Config::default()
        });
        // A phone picks its output (speaker / Bluetooth) for now only: a new
        // start follows Android again, so yesterday's "phone speaker" does
        // not keep music off the Bluetooth box connected today.
        if cfg!(any(target_os = "android", target_os = "ios")) {
            config.audio.output_device = None;
        }
        let library = Library::load().unwrap_or_else(|e| {
            tracing::warn!(error = %e, "library: load failed, starting empty");
            Library::default()
        });
        let compacted_on_load = library.compacted_on_load.0;
        let session = library
            .storage_path
            .0
            .as_deref()
            .and_then(glyph_core::PlaybackSession::load_for);
        let player = match PlayerController::new() {
            Ok(p) => Some(p),
            Err(e) => {
                tracing::error!(error = %e, "player: could not start");
                None
            }
        };
        let mut queue = Queue::new();
        queue.set_shuffle_mode(shuffle_mode(&config));
        queue.set_shuffle(config.player.shuffle);
        queue.set_repeat(dto::repeat_from(&config.player.repeat));
        if let Some(p) = &player {
            p.set_volume(config.player.volume);
        }
        let (pump_wake_tx, pump_wake_rx) = flume::bounded(4);
        let save_tx = spawn_saver(host.clone());
        let core = Arc::new_cyclic(|this| Self {
            this: this.clone(),
            host,
            backend: RwLock::new(None),
            backend_state: Mutex::new(json!({ "kind": "connecting" })),
            player,
            st: Mutex::new(State {
                config,
                library,
                queue,
                queue_undo: None,
                current: None,
                context: None,
                resolving: false,
                muted_volume: None,
                loop_ab: None,
                loop_marks: (None, None),
                pending_saved_loop: None,
                error: None,
                first_run,
                preloaded: None,
                preload_attempt: None,
                pending_start: false,
                skip_streak: 0,
                stream_refresh_at: None,
                repaired_file: None,
                redownloaded_broken: HashSet::new(),
                playing_from: None,
                recent_artist_ctx: None,
                pending_recent_artist: None,
                listen_counted: false,
                outcome_recorded: false,
                current_place: None,
                radio_artist: None,
                last_replay_s: 0,
                playback_seq: 0,
                loaded_track: None,
                restored_pos: None,
                restored_duration: None,
                resume_at: None,
                hold_play: false,
                player_stale: false,
                radio_loading: false,
                upcoming_prefetched: false,
                search: SearchCache::default(),
                feeds: Feeds::default(),
            }),
            acct: OnceLock::new(),
            discover: OnceLock::new(),
            transfer: OnceLock::new(),
            plugins: OnceLock::new(),
            library_dirty: AtomicBool::new(compacted_on_load),
            activity_due: Mutex::new(None),
            library_gen: AtomicU64::new(1),
            library_notify: tokio::sync::Notify::new(),
            library_emit_at: Mutex::new(None),
            library_sent: Mutex::new(None),
            ui_hidden: AtomicBool::new(false),
            ui_notify: tokio::sync::Notify::new(),
            pump_wake_tx,
            pump_wake_rx,
            library_unsent: AtomicBool::new(false),
            config_dirty: AtomicBool::new(false),
            playback_dirty: AtomicBool::new(false),
            playback_pos_dirty: AtomicBool::new(false),
            playback_pos_saved: Mutex::new(None),
            unavailable: Mutex::new(HashSet::new()),
            ui_keys: Mutex::new(HashMap::new()),
            queue_check_gen: AtomicU64::new(0),
            queue_checked_ok: Mutex::new(HashMap::new()),
            queue_checking: Mutex::new(HashSet::new()),
            save_tx,
        });
        core.restore_playback_session(session);
        core
    }

    pub fn st(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn backend(&self) -> Option<Arc<Backend>> {
        self.backend.read().ok().and_then(|b| b.clone())
    }

    pub fn backend_or_err(&self) -> Result<Arc<Backend>, String> {
        self.backend().ok_or_else(|| "backend_offline".to_string())
    }

    /// Starts glyph-core in the background; the UI shows "connecting" until then.
    pub fn start_backend(self: &Arc<Self>) {
        self.ensure_reconnect_monitor();
        let core = self.clone();
        let config = self.st().config.clone();
        crate::rt::spawn(async move {
            match Backend::new(config).await {
                Ok(b) => {
                    let mode = match b.mode() {
                        glyph_core::BackendMode::Direct => "direct".to_string(),
                        m => format!("{m:?}").split([' ', '{']).next().unwrap_or("server").to_lowercase(),
                    };
                    // How the player reaches the server, the account's
                    // media and yt-dlp streams (src/app/boot.rs backend_ready).
                    glyph_audio::http::set_server_access(b.server_media_credentials());
                    glyph_audio::http::set_account_access_provider(Arc::new(glyph_core::account::media_access));
                    glyph_audio::http::set_local_access_provider(Arc::new(glyph_core::ytdlp::local_stream_access));
                    glyph_audio::http::set_local_part_provider(Arc::new(glyph_core::ytdlp::local_stream_part));
                    glyph_audio::http::set_cache_dir(glyph_core::paths::cache_dir().join("audio-ranges"));
                    glyph_audio::loudness::set_store(glyph_core::paths::cache_dir().join("loudness-v1.tsv"));
                    glyph_core::set_stream_warmer(Arc::new(glyph_audio::http::prewarm));
                    glyph_core::cover::set_data_saver(core.st().config.storage.data_saver);
                    *core.backend.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(b));
                    core.set_backend_state(json!({ "kind": "ready", "mode": mode }));
                    core.on_backend_ready();
                    core.library_notify.notify_waiters();
                    crate::account::wake_reconnect(&core);
                }
                Err(e) => {
                    tracing::error!(error = %e, "backend: could not start");
                    core.set_backend_state(json!({ "kind": "offline", "reason": e.to_string() }));
                    core.on_backend_failed();
                }
            }
        });
    }

    /// Automatically reconnects when backend startup failed or a configured server
    /// was temporarily offline (e.g. during a server update), so the user does
    /// not have to open Server settings and click Apply manually.
    fn ensure_reconnect_monitor(self: &Arc<Self>) {
        static STARTED: AtomicBool = AtomicBool::new(false);
        if STARTED.swap(true, Ordering::AcqRel) {
            return;
        }
        let core = self.clone();
        crate::rt::spawn(async move {
            let mut backoff_secs = 5u64;
            loop {
                let connecting = core.backend_state.lock().unwrap_or_else(|e| e.into_inner())["kind"] == "connecting";
                if connecting {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
                let Some(b) = core.backend() else {
                    if core.st().config.effective_server_url().trim().is_empty() {
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        continue;
                    }
                    tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                    let still_missing = core.backend().is_none()
                        && core.backend_state.lock().unwrap_or_else(|e| e.into_inner())["kind"] != "connecting";
                    if still_missing {
                        backoff_secs = (backoff_secs * 2).min(30);
                        core.set_backend_state(json!({ "kind": "connecting" }));
                        core.start_backend();
                    }
                    continue;
                };
                let server_offline = matches!(
                    b.mode(),
                    glyph_core::BackendMode::Server { ref server_version, .. } if server_version == "offline"
                );
                let outage_offline = glyph_core::outage::current()
                    .is_some_and(|o| o.kind == glyph_core::outage::Kind::Offline);
                if !server_offline && !outage_offline {
                    backoff_secs = 5;
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                match b.refresh_server().await {
                    Ok(true) => {
                        backoff_secs = 5;
                        glyph_audio::http::set_server_access(b.server_media_credentials());
                        core.set_backend_state(json!({ "kind": "ready", "mode": "server" }));
                        core.on_backend_ready();
                        crate::account::wake_reconnect(&core);
                    }
                    Ok(false) => {
                        backoff_secs = (backoff_secs * 2).min(30);
                    }
                    Err(e) => {
                        backoff_secs = 30;
                        core.set_backend_state(json!({ "kind": "offline", "reason": e.to_string() }));
                    }
                }
            }
        });
    }

    pub fn set_backend_state(&self, v: Value) {
        *self.backend_state.lock().unwrap_or_else(|e| e.into_inner()) = v.clone();
        self.emit("backend", v);
    }

    pub fn arc(&self) -> Option<Arc<Self>> {
        self.this.upgrade()
    }

    pub fn acct(&self) -> Option<Arc<crate::account::Acct>> {
        self.acct.get().cloned()
    }

    pub fn set_acct(&self, v: Arc<crate::account::Acct>) {
        let _ = self.acct.set(v);
    }

    pub fn discover(&self) -> Option<&crate::discover::Discover> {
        self.discover.get()
    }

    pub fn set_discover(&self, v: crate::discover::Discover) {
        let _ = self.discover.set(v);
    }

    pub fn transfer(&self) -> Option<Arc<crate::transfer::Transfer>> {
        self.transfer.get().cloned()
    }

    pub fn set_transfer(&self, v: Arc<crate::transfer::Transfer>) {
        let _ = self.transfer.set(v);
    }

    pub fn plugins(&self) -> Option<Arc<crate::plugins::PluginState>> {
        self.plugins.get().cloned()
    }

    pub fn set_plugins(&self, v: Arc<crate::plugins::PluginState>) {
        let _ = self.plugins.set(v);
    }

    // ---- rules shared by everything that starts or queues songs ----

    /// Not filtered out by "Hide explicit songs" (explicit, or an unrated
    /// YouTube song). Everything that puts songs into the queue must ask.
    pub fn allowed(&self, t: &Track) -> bool {
        !(t.maybe_explicit() && self.st().config.audio.hide_explicit)
    }

    /// Allowed, and while offline only what is saved on the device (unless
    /// another device or an MPD / network output plays it).
    pub fn playable(&self, t: &Track) -> bool {
        if !self.allowed(t) {
            return false;
        }
        !crate::storage::is_offline_for_good()
            || crate::account::controlling(self)
            || crate::jam::remote_on()
            || crate::storage::available_offline(self, t)
    }

    /// Offline and `t` is not saved: say so (it does not play).
    fn blocked_offline(&self, t: &Track) -> bool {
        if crate::storage::is_offline_for_good() && !self.playable(t) && self.allowed(t) {
            self.toast_key("offline.unavailable", "info");
            return true;
        }
        false
    }

    /// "Hide explicit songs" is on and `t` is explicit: say so (it does not play).
    fn blocked_explicit(&self, t: &Track) -> bool {
        if self.allowed(t) {
            return false;
        }
        self.st().pending_recent_artist = None;
        self.toast_key("toast.explicit_blocked", "info");
        true
    }

    /// Songs played lately (smart shuffle deals them last).
    fn recent_keys(st: &State) -> Vec<String> {
        st.library.recent_tracks().take(30).map(glyph_core::dedupe::track_key).collect()
    }

    /// Shrinks transient Rust caches and signals the UI to trim image/page
    /// caches when the process tree approaches the RAM limit.
    pub fn trim_memory(&self, aggressive: bool) {
        if let Some(b) = self.backend() {
            b.trim_caches(aggressive);
        }
        crate::commands::trim_verified_cache(aggressive);
        if aggressive {
            crate::commands::trim_artist_cache();
        }
        if aggressive {
            let mut st = self.st();
            st.preload_attempt = None;
            st.search.seen.shrink_to_fit();
            st.search.tracks.shrink_to_fit();
            st.search.scores.shrink_to_fit();
            st.feeds.recs.shrink_to_fit();
            st.feeds.trending.shrink_to_fit();
            st.feeds.community_liked.shrink_to_fit();
            st.feeds.community_played.shrink_to_fit();
            st.feeds.community_hot.shrink_to_fit();
            st.feeds.new_releases.shrink_to_fit();
        }
        self.emit(
            "memory_pressure",
            json!({ "level": if aggressive { "hard" } else { "soft" } }),
        );
    }

    /// Drops cached search results and bumps `seq` so in-flight responses are ignored.
    pub fn clear_search_state(&self) {
        {
            let mut st = self.st();
            let seq = st.search.seq.wrapping_add(1);
            st.search = SearchCache::default();
            st.search.seq = seq;
        }
        crate::mcp_tools::remember_search(&[]);
    }
}

/// Settings > Playback: smart or truly random shuffle.
pub fn shuffle_mode(cfg: &Config) -> glyph_core::queue::ShuffleMode {
    match cfg.playback.shuffle {
        glyph_core::config::ShuffleStyle::Smart => glyph_core::queue::ShuffleMode::Smart,
        glyph_core::config::ShuffleStyle::Random => glyph_core::queue::ShuffleMode::Random,
    }
}

/// A resolve error from the network itself (no connection, DNS, timeout),
/// which usually heals within seconds, not from the song or the source.
fn transient_net_error(e: &str) -> bool {
    let e = e.to_ascii_lowercase();
    ["error sending request", "connection", "timed out", "timeout", "dns", "network is unreachable", "no route to host", "temporary failure", "backend_offline"]
        .iter()
        .any(|p| e.contains(p))
}

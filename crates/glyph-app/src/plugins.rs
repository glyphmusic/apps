//! Plugins: catalog from GitHub (never through glyph-server), install,
//! enable, the settings rows they add, and their code at work. From
//! `src/app/plugins.rs`, `src/app/plugin_api.rs` and `src/ui/settings/plugin_ui.rs`.
//! The UI (plugins-state.svelte.ts) keeps the lists; this file keeps what
//! is on disk and what runs.

use crate::controller::Core;
use glyph_core::plugin_host::{self, HostCall, Running};
use glyph_core::plugins::{self, Catalog, Installed, Invalid, Listing, SettingItem, VersionRef};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

type Res<T = ()> = Result<T, String>;
type C<'a> = &'a Arc<Core>;

/// Answers the plugin functions that map to an MCP tool (`player.*`,
/// `queue.*`, `search`, `library.*`, `lyrics.get`, `stats.get`). Gets the
/// tool name and arguments, returns the MCP result (`content`, `isError`,
/// `structuredContent`). Set it with [`set_mcp_handler`].
pub type McpHandler = fn(&Arc<Core>, &str, &Value) -> Option<Value>;
static MCP: OnceLock<McpHandler> = OnceLock::new();

/// For `mcp_tools.rs`: lets plugins use the same tools as AI assistants.
pub fn set_mcp_handler(f: McpHandler) {
    let _ = MCP.set(f);
}

/// Plugin functions answered by an MCP tool of the same meaning.
const MCP_FUNCS: &[(&str, &str)] = &[
    ("player.state", "now_playing"),
    ("player.play", "play"),
    ("player.pause", "pause"),
    ("player.toggle", "toggle_play"),
    ("player.next", "next"),
    ("player.previous", "previous"),
    ("player.seek", "seek"),
    ("player.volume", "set_volume"),
    ("player.shuffle", "set_shuffle"),
    ("player.repeat", "set_repeat"),
    ("player.play_song", "play_song"),
    ("player.play_artist", "play_artist"),
    ("queue.get", "get_queue"),
    ("queue.add", "queue_add"),
    ("search", "search"),
    ("library.playlists", "list_playlists"),
    ("library.playlist", "get_playlist"),
    ("library.play_playlist", "play_playlist"),
    ("library.create_playlist", "create_playlist"),
    ("library.rename_playlist", "rename_playlist"),
    ("library.delete_playlist", "delete_playlist"),
    ("library.add_to_playlist", "add_to_playlist"),
    ("library.remove_from_playlist", "remove_from_playlist"),
    ("library.like", "like"),
    ("library.unlike", "unlike"),
    ("lyrics.get", "get_lyrics"),
    ("stats.get", "listening_stats"),
];

struct Rt {
    installed: Vec<Installed>,
    /// Installed but paused: this Glyph's version does not fit them.
    unfit: Vec<(Installed, Invalid)>,
    catalog: Option<Catalog>,
    /// Running plugins with the version and install time they started at
    /// (a change restarts them).
    running: HashMap<String, (Running, String, u64)>,
    values: HashMap<String, Map<String, Value>>,
    /// Changes plugins made to their rows (`ui.update`), per plugin and item.
    patches: HashMap<String, HashMap<String, Map<String, Value>>>,
    stopped: HashMap<String, String>,
    missing_credentials: HashMap<String, Vec<String>>,
    configured: HashSet<(String, String)>,
    server_url: String,
    budget: glyph_core::plugin_policy::CallBudget,
    last_track: Option<String>,
    last_playing: bool,
    /// Lyrics plugins published: plugin id -> (song key as the UI writes it, lyrics).
    lyrics: HashMap<String, (String, glyph_core::lyrics::Lyrics)>,
    /// Songs plugins want skipped (`player.skip`), per plugin.
    skip: HashMap<String, SkipRules>,
    /// When plugins last skipped a song (stops a loop when every song matches).
    auto_skips: std::collections::VecDeque<Instant>,
    /// The song that plays (as plugins see it), its last position and
    /// length in seconds: for `track_end` when it changes.
    last_song: Option<Value>,
    last_pos: (u64, Option<u64>),
    /// Upcoming songs: how many and the first few keys (for `queue`).
    last_queue: Option<(usize, Vec<String>)>,
    /// Liked songs: how many and the newest key, then all keys (for `like`).
    liked_sig: Option<(usize, String)>,
    liked_keys: HashSet<String>,
    /// What plugin pages show (`ui.page`), per plugin.
    views: HashMap<String, Value>,
    /// How plugins change song rows (`songs.mark` / `songs.rules`), per plugin.
    decos: HashMap<String, Decos>,
    /// Songs plugins may ask about (`songs.info`): shown in lists or played
    /// lately, by ref, oldest first in `seen_order`.
    seen: HashMap<String, glyph_protocol::Track>,
    seen_order: std::collections::VecDeque<String>,
    /// Refs of the songs the UI showed last (`songs.shown`).
    shown: Vec<String>,
    /// The decorations changed: the UI hears it on the next poll.
    decos_dirty: bool,
    /// What plugins show beside their title bar button (`ui.status`).
    status: HashMap<String, Value>,
    /// HTML in plugin slots (`ui.slot`), by plugin and slot id.
    slots: HashMap<(String, String), String>,
}

/// One plugin's song decorations, checked (see `plugins::decor`).
#[derive(Default)]
struct Decos {
    rules: Vec<Value>,
    /// ref -> decoration.
    marks: HashMap<String, Value>,
}

/// Songs kept for `songs.info`.
const MAX_SEEN: usize = 3000;
/// Marked songs and rules per plugin.
const MAX_MARKS: usize = 5000;
const MAX_RULES: usize = 50;

impl Rt {
    /// Keeps `t` for `songs.info`.
    fn remember(&mut self, r: String, t: &glyph_protocol::Track) {
        if self.seen.insert(r.clone(), t.clone()).is_none() {
            self.seen_order.push_back(r);
            while self.seen_order.len() > MAX_SEEN {
                if let Some(old) = self.seen_order.pop_front() {
                    self.seen.remove(&old);
                }
            }
        }
    }
}

/// Songs one plugin wants skipped. Matching is case-insensitive.
#[derive(Clone, Default, Debug, PartialEq)]
struct SkipRules {
    /// Artists, by name (any of a song's artists).
    artists: Vec<String>,
    /// Words or phrases in the title (`live`, `remix`).
    words: Vec<String>,
    /// Songs by their `ref`.
    refs: HashSet<String>,
    /// Shorter / longer songs than this many seconds.
    min_s: Option<u64>,
    max_s: Option<u64>,
    /// Songs marked explicit.
    explicit: bool,
}

impl SkipRules {
    /// The rules in `v` (`player.skip`); `None` clears them.
    fn parse(v: &Value) -> Result<Option<SkipRules>, String> {
        if v.is_null() {
            return Ok(None);
        }
        let o = v.as_object().ok_or("rules must be an object (or null to clear them)")?;
        if let Some(k) = o.keys().find(|k| !matches!(k.as_str(), "artists" | "words" | "refs" | "min_s" | "max_s" | "explicit")) {
            return Err(format!("unknown skip rule \"{k}\" (artists, words, refs, min_s, max_s, explicit)"));
        }
        let list = |k: &str, max: usize| -> Result<Vec<String>, String> {
            let Some(v) = o.get(k) else { return Ok(Vec::new()) };
            let a = v.as_array().ok_or(format!("{k} must be a list of texts"))?;
            if a.len() > max {
                return Err(format!("{k}: at most {max}"));
            }
            Ok(a.iter().filter_map(Value::as_str).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty() && s.chars().count() <= 200).collect())
        };
        let secs = |k: &str| o.get(k).and_then(Value::as_u64).filter(|s| *s <= 24 * 3600);
        let r = SkipRules {
            artists: list("artists", 500)?,
            words: list("words", 100)?,
            refs: list("refs", 2000)?.into_iter().collect(),
            min_s: secs("min_s"),
            max_s: secs("max_s"),
            explicit: o.get("explicit").and_then(Value::as_bool).unwrap_or(false),
        };
        Ok((r != SkipRules::default()).then_some(r))
    }

    /// Why `t` is skipped, if it is.
    fn matches(&self, t: &glyph_protocol::Track) -> Option<&'static str> {
        let artist = t.artist.to_lowercase();
        let names: Vec<&str> = artist.split([',', '&', ';', '/']).flat_map(|a| a.split(" feat").next()).map(|a| a.trim().trim_end_matches('.')).collect();
        if self.artists.iter().any(|a| artist == *a || names.contains(&a.as_str())) {
            return Some("artist");
        }
        let title = t.title.to_lowercase();
        if self.words.iter().any(|w| title.contains(w.as_str())) {
            return Some("word");
        }
        if !self.refs.is_empty() && self.refs.contains(&glyph_core::dedupe::track_key(t).to_lowercase()) {
            return Some("ref");
        }
        let secs = t.duration_ms.map(|ms| ms / 1000);
        if secs.is_some_and(|s| self.min_s.is_some_and(|m| s < m) || self.max_s.is_some_and(|m| s > m)) {
            return Some("length");
        }
        if self.explicit && t.explicit {
            return Some("explicit");
        }
        None
    }
}

/// Most songs plugins may skip in [`SKIP_WINDOW`]; past it Glyph plays on.
const MAX_SKIPS: usize = 12;
const SKIP_WINDOW: Duration = Duration::from_secs(20);

pub struct PluginState {
    rt: Mutex<Rt>,
    tx: flume::Sender<HostCall>,
    rx: flume::Receiver<HostCall>,
}

impl PluginState {
    fn lock(&self) -> MutexGuard<'_, Rt> {
        self.rt.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Returns the accent colour declared by an installed plugin manifest, if any.
pub(crate) fn theme_accent(st: &PluginState, plugin_id: &str) -> Option<u32> {
    st.lock()
        .installed
        .iter()
        .find(|p| p.manifest.id == plugin_id)
        .and_then(|p| p.manifest.theme_colors().map(|c| c.accent))
}

/// Returns `plugin:<id>` theme IDs provided by installed theme plugins.
pub(crate) fn installed_theme_ids(st: &PluginState) -> Vec<String> {
    st.lock()
        .installed
        .iter()
        .filter(|p| p.manifest.theme_colors().is_some())
        .map(|p| format!("plugin:{}", p.manifest.id))
        .collect()
}

/// Called once at start-up from `glyph_app::setup`.
pub fn setup(core: &Arc<Core>) {
    let (tx, rx) = flume::bounded(128);
    let st = Arc::new(PluginState {
        rt: Mutex::new(Rt {
            installed: Vec::new(),
            unfit: Vec::new(),
            catalog: None,
            running: HashMap::new(),
            values: HashMap::new(),
            patches: HashMap::new(),
            stopped: HashMap::new(),
            missing_credentials: HashMap::new(),
            configured: HashSet::new(),
            server_url: String::new(),
            budget: Default::default(),
            last_track: None,
            last_playing: false,
            lyrics: HashMap::new(),
            skip: HashMap::new(),
            auto_skips: Default::default(),
            last_song: None,
            last_pos: (0, None),
            last_queue: None,
            liked_sig: None,
            liked_keys: HashSet::new(),
            views: HashMap::new(),
            decos: HashMap::new(),
            seen: HashMap::new(),
            seen_order: Default::default(),
            shown: Vec::new(),
            decos_dirty: false,
            status: HashMap::new(),
            slots: HashMap::new(),
        }),
        tx,
        rx,
    });
    core.set_plugins(st.clone());
    let core = core.clone();
    std::thread::Builder::new()
        .name("glyph-plugins".into())
        .spawn(move || {
            load(&core, &st);
            sync_code(&core, &st);
            crate::theme_icon::sync_host_icon(&core);
            let mut last_zip = Instant::now();
            loop {
                let has_running = !st.lock().running.is_empty();
                let hidden = core.is_ui_hidden();
                let delay = match (has_running, hidden) {
                    (true, false) => Duration::from_millis(250),
                    (true, true) => Duration::from_millis(1000),
                    (false, false) => Duration::from_secs(2),
                    (false, true) => Duration::from_secs(5),
                };
                let first = st.rx.recv_timeout(delay).ok();
                poll(&core, &st, first);
                if !hidden && last_zip.elapsed() >= Duration::from_secs(2) {
                    last_zip = Instant::now();
                    watch_zips(&core);
                }
            }
        })
        .expect("spawn plugins thread");
}

// ---- state on disk ----

fn disabled(core: &Core) -> Vec<String> {
    core.st().config.plugins.disabled.clone()
}

fn may_run(p: &Installed, disabled: &[String]) -> bool {
    p.manifest.main.is_some() && !disabled.contains(&p.manifest.id) && (p.origin.checked || p.origin.is_local())
}

/// Reads the installed plugins (and the cached catalog) from disk, in the
/// user's order (the first wins a conflict).
fn load(core: &Core, st: &PluginState) {
    let order = core.st().config.plugins.order.clone();
    let mut rt = st.lock();
    rt.installed = plugins::installed();
    plugins::sort_by_order(&mut rt.installed, &order);
    rt.unfit = plugins::installed_unfit();
    if rt.catalog.is_none() {
        rt.catalog = plugins::cached_catalog();
    }
}

/// Starts plugins that should run and stops the others; an updated plugin
/// restarts. Also loads every plugin's settings values.
fn sync_code(core: &Arc<Core>, st: &PluginState) {
    // Which plugins run may have changed: lyrics of a stopped one go away.
    core.emit("plugin_lyrics_reset", ());
    let (server_url, dis, lang) = {
        let s = core.st();
        (s.config.effective_server_url().to_string(), s.config.plugins.disabled.clone(), s.config.resolved_language())
    };
    let song = core.st().current.clone();
    let song = song.map(|t| track_json(core, &t));
    let playing = core.player_state().is_some_and(|s| s.status == glyph_audio::Status::Playing);
    let mut rt = st.lock();
    if rt.server_url != server_url {
        rt.running.clear();
        rt.server_url = server_url.clone();
    }
    rt.missing_credentials.clear();
    rt.configured.clear();
    let installed = rt.installed.clone();
    rt.values.clear();
    for p in &installed {
        let mut values = plugins::load_values(&p.manifest.id);
        let mut changed = false;
        let mut missing = Vec::new();
        for item in p.manifest.settings.iter().flat_map(|s| &s.items).filter(|i| i.secret) {
            // Old plaintext keys have no trusted destination: removed.
            if values.remove(&item.id).is_some() {
                changed = true;
            }
            if glyph_core::plugin_credentials::load(&p.manifest.id, item).is_some() {
                rt.configured.insert((p.manifest.id.clone(), item.id.clone()));
            } else if item.required && !missing.contains(&item.id) {
                missing.push(item.id.clone());
            }
        }
        if changed && plugins::save_values(&p.manifest.id, &values).is_err() {
            missing.push("secure-storage".into());
        }
        if !missing.is_empty() {
            rt.missing_credentials.insert(p.manifest.id.clone(), missing);
        }
        values.retain(|id, _| p.manifest.item(id).is_some_and(|i| !i.secret));
        rt.values.insert(p.manifest.id.clone(), values);
    }
    let want: Vec<&Installed> = installed.iter().filter(|p| may_run(p, &dis) && !rt.missing_credentials.contains_key(&p.manifest.id)).collect();
    rt.running.retain(|id, (_, version, at)| want.iter().any(|p| &p.manifest.id == id && &p.manifest.version == version && p.origin.installed_at == *at));
    // A new listener starts with the current state, without replaying
    // changes that happened while no plugin had permission to see them.
    let listening = |permission| want.iter().any(|p| rt.running.contains_key(&p.manifest.id) && p.manifest.grants(permission));
    let (playback, library) = (listening("playback"), listening("library"));
    if !playback {
        rt.last_queue = None;
    }
    if !library {
        rt.liked_sig = None;
        rt.liked_keys.clear();
    }
    let mut started = Vec::new();
    for p in want {
        let id = p.manifest.id.clone();
        if rt.running.contains_key(&id) {
            continue;
        }
        if rt.running.len() >= 16 {
            rt.stopped.insert(id, "at most 16 code plugins may run at once".into());
            continue;
        }
        match plugin_host::start(p, st.tx.clone(), &server_url) {
            Ok(r) => {
                rt.stopped.remove(&id);
                rt.patches.remove(&id);
                rt.running.insert(id.clone(), (r, p.manifest.version.clone(), p.origin.installed_at));
                started.push(id);
            }
            Err(e) => {
                tracing::warn!(plugin = %id, error = %format!("{e:#}"), "plugin did not start");
                rt.stopped.insert(id, format!("{e:#}"));
            }
        }
    }
    // First event: the plugin's settings and (with `playback`) what plays now.
    for id in started {
        let values = rt.values.get(&id).cloned().unwrap_or_default();
        let sees = rt.installed.iter().any(|p| p.manifest.id == id && p.manifest.grants("playback"));
        send(&rt, &id, json!({
            "type": "ready", "settings": values,
            "song": song.clone().filter(|_| sees), "playing": sees && playing, "lang": lang,
        }));
    }
}

fn send(rt: &Rt, id: &str, event: Value) {
    if let Some((r, _, _)) = rt.running.get(id) {
        r.event(event);
    }
}

/// The song as plugins see it.
fn track_json(core: &Core, t: &glyph_protocol::Track) -> Value {
    let liked = core.st().library.is_liked(t);
    let b = core.backend();
    json!({
        "ref": glyph_core::dedupe::track_key(t),
        "title": t.title, "artist": t.artist, "album": t.album,
        "duration_s": t.duration_ms.map(|ms| ms / 1000),
        "explicit": t.explicit, "liked": liked,
        "downloaded": b.as_ref().is_some_and(|b| b.is_downloaded(t)),
        // 0..1 while it downloads (null while its size is unknown); absent otherwise.
        "downloading": b.as_ref().and_then(|b| b.download_progress(t)),
        "cover": t.cover_url, "source": t.source, "isrc": t.isrc, "link": t.permalink,
    })
}

/// Decorations of running plugins for the UI: rules, and marks by the
/// song key the UI uses (marks of songs not seen yet wait for them).
fn songs_json(rt: &Rt, dis: &[String]) -> Value {
    let mut rules = Vec::new();
    let mut marks: Map<String, Value> = Map::new();
    for p in running_with(rt, dis).filter(|p| p.manifest.grants("songs")) {
        let Some(d) = rt.decos.get(&p.manifest.id) else { continue };
        for r in &d.rules {
            let mut when = r["when"].clone();
            // Refs as the UI keys songs (once a song with that ref was seen).
            if let Some(refs) = when.get_mut("refs").and_then(Value::as_array_mut) {
                for v in refs.iter_mut() {
                    if let Some(t) = v.as_str().and_then(|r| rt.seen.get(r)) {
                        *v = json!(ui_key(t));
                    }
                }
            }
            rules.push(json!({ "plugin": p.manifest.id, "when": when, "deco": r["deco"] }));
        }
        for (r, deco) in &d.marks {
            let Some(t) = rt.seen.get(r) else { continue };
            if let Value::Array(a) = marks.entry(ui_key(t)).or_insert_with(|| json!([])) {
                a.push(json!({ "plugin": p.manifest.id, "deco": deco }));
            }
        }
    }
    json!({ "rules": rules, "marks": marks })
}

/// The refs a `songs.*` call names (`ref` or `refs`), lowercased.
fn refs_of(args: &Value, max: usize) -> Result<Vec<String>, String> {
    let list: Vec<&Value> = match (args.get("ref"), args.get("refs")) {
        (Some(r), None) => vec![r],
        (None, Some(Value::Array(a))) if a.len() <= max => a.iter().collect(),
        (None, Some(Value::Array(_))) => return Err(format!("refs: at most {max}")),
        _ => return Err("needs a \"ref\" or a list \"refs\"".into()),
    };
    list.into_iter().map(|r| r.as_str().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty() && s.len() <= 500).ok_or_else(|| "a ref is a text (a song's \"ref\")".to_string())).collect()
}

// ---- JSON for the UI ----

fn theme_json(m: &plugins::Manifest) -> Value {
    match m.theme_colors() {
        Some(c) => json!({ "accent": c.accent, "glow": c.glow, "base": c.base }),
        None => Value::Null,
    }
}

fn permission_list(m: &plugins::Manifest) -> Vec<String> {
    let mut out = m.permissions.clone();
    out.extend(m.network.iter().map(|h| format!("network:{h}")));
    out
}

/// A catalog entry as the UI's PluginListing.
fn listing_json(core: &Core, l: &Listing, installable: &str) -> Value {
    let m = &l.manifest;
    let lang = core.st().config.resolved_language();
    let sections: Vec<String> = m
        .settings
        .iter()
        .map(|s| {
            let page = if s.page == "own" { "own page".to_string() } else { s.page.clone() };
            let title = s.title.get(lang);
            if title.is_empty() { page } else { format!("{title} ({page})") }
        })
        .collect();
    let menus: Vec<String> = m.menus.iter().map(|e| e.label.get(lang).to_string()).collect();
    let setup: Vec<String> = m
        .settings
        .iter()
        .flat_map(|s| &s.items)
        .filter(|i| i.required)
        .map(|i| match &i.credential {
            Some(c) => format!("{} (https://{}{}, {}: {})", i.label.get(lang), c.host, c.path, c.location, c.name),
            None => i.label.get(lang).to_string(),
        })
        .collect();
    json!({
        "id": m.id, "name": m.name, "author": m.author, "description": m.description, "version": m.version,
        "license": m.license, "min_app": m.min_app, "max_app": m.max_app, "changes": m.changes, "kind": m.kind,
        "repo": l.repo, "path": l.path, "rev": l.rev, "checked": l.checked, "official": l.official(),
        "stars": l.stars, "updated": l.updated,
        "installable": installable, "code": !m.data_only(),
        "permissions": permission_list(m), "theme": theme_json(m),
        "icon_name": m.icon,
        "sections": sections, "menus": menus,
        "commands": m.commands.iter().map(|c| c.label.get(lang).to_string()).collect::<Vec<_>>(),
        "page": m.page.as_ref().map(|p| p.title.get(lang).to_string()),
        "topbar": m.page.as_ref().is_some_and(|p| p.topbar),
        "slots": m.slots.iter().map(|s| json!({ "place": s.place, "title": s.title.get(lang) })).collect::<Vec<_>>(),
        "script": m.main.as_deref().is_some_and(plugins::is_script),
        "strings": m.strings.values().map(|s| s.len()).max().unwrap_or(0),
        "hide": m.hide, "setup": setup, "look": look_json(m, raw_base(&l.repo, &l.rev, &l.path).as_deref()),
        "replaces": replaced_texts(m),
        "versions": l.versions.iter().map(version_json).collect::<Vec<_>>(),
        "fitting": l.fitting_version().map(|v| v.version.clone()),
        "icon": m.icon.as_ref().and_then(|f| raw_base(&l.repo, &l.rev, &l.path).map(|b| format!("{b}{f}"))),
        "bundle": bundle_json(m),
    })
}

/// A bundle's plugins as the catalog knows them (for its card and the
/// install warning, which covers their code and permissions), or null.
fn bundle_json(m: &plugins::Manifest) -> Value {
    if m.kind != "bundle" {
        return Value::Null;
    }
    let catalog = plugins::cached_catalog();
    let have: HashSet<String> = plugins::installed().into_iter().map(|p| p.manifest.id).collect();
    let members: Vec<Value> = m.bundle.iter().map(|b| {
        let l = catalog.as_ref().and_then(|c| member_listing(c, b));
        json!({
            "id": b.id, "repo": l.map(|l| l.repo.clone()).unwrap_or_else(|| b.repo.clone()),
            "name": l.map(|l| l.manifest.name.clone()), "kind": l.map(|l| l.manifest.kind.clone()),
            "found": l.is_some(), "installed": have.contains(&b.id),
            "installable": l.map(installable_of),
            "code": l.is_some_and(|l| !l.manifest.data_only()), "checked": l.is_some_and(|l| l.checked),
            "official": l.is_some_and(|l| l.official()),
            "permissions": l.map(|l| permission_list(&l.manifest)).unwrap_or_default(),
        })
    }).collect();
    json!(members)
}

fn version_json(v: &VersionRef) -> Value {
    json!({
        "version": v.version, "rev": v.rev, "min_app": v.min_app, "max_app": v.max_app,
        "changes": v.changes, "code": v.code, "permissions": v.permissions, "fits": v.fits(),
    })
}

/// `l` as its earlier version `v` would look (for the update button; the
/// install reads the real manifest at that commit).
fn version_listing_json(core: &Core, l: &Listing, v: &VersionRef) -> Value {
    let mut out = listing_json(core, l, "ok");
    let o = out.as_object_mut().expect("object");
    for (k, val) in [
        ("version", json!(v.version)),
        ("rev", json!(v.rev)),
        ("min_app", json!(v.min_app)),
        ("max_app", json!(v.max_app)),
        ("changes", json!(v.changes)),
        ("code", json!(v.code)),
        ("permissions", json!(v.permissions)),
    ] {
        o.insert(k.into(), val);
    }
    out
}

/// What a plugin's look changes (for its card), or null.
fn look_json(m: &plugins::Manifest, base: Option<&str>) -> Value {
    let Some(l) = &m.look else { return Value::Null };
    // Where the look's files can be seen (the commit on GitHub), for its preview.
    let url = |f: &str| base.map(|b| format!("{b}{f}"));
    let preview = base.map(|_| {
        json!({
            "app_icon": l.app_icon.as_deref().and_then(url),
            "icons": l.icons.iter().filter_map(|(n, f)| Some((n.clone(), Value::String(url(f)?)))).collect::<Map<String, Value>>(),
            "backgrounds": l.backgrounds.iter().filter_map(|f| url(f)).collect::<Vec<_>>(),
        })
    });
    json!({
        "font": font_kind(&l.font), "mono": font_kind(&l.mono), "app_icon": l.app_icon.is_some(),
        "layout": l.home.is_some() || l.sidebar.is_some() || l.tabs.is_some() || l.shell.is_some() || !l.sidebar_position.is_empty(),
        "shell": l.shell.is_some(),
        "home": l.home.is_some(), "sidebar": l.sidebar.is_some(), "tabs": l.tabs.is_some(), "sidebar_position": l.sidebar_position,
        "splash": l.splash.is_some(), "splash_art": l.splash.as_ref().map(|s| s.art.clone()),
        "radius": l.radius, "radii": l.radii, "spacing": l.spacing, "spacings": l.spacings, "backgrounds": l.backgrounds.len(), "css": l.css.is_some(), "assets": l.assets.len(), "icons": l.icons.len(),
        "icon_names": l.icons.keys().collect::<Vec<_>>(),
        "preview": preview,
    })
}

/// Raw files of `repo` at `rev` (with the plugin's folder), or `None` for
/// plugins put in the folder by hand.
fn raw_base(repo: &str, rev: &str, path: &str) -> Option<String> {
    if repo == plugins::LOCAL_REPO || !plugins::valid_repo(repo) || rev.is_empty() || !rev.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let dir = if path.is_empty() { String::new() } else { format!("{path}/") };
    Some(format!("https://raw.githubusercontent.com/{repo}/{rev}/{dir}"))
}

/// Glyph's texts the plugin replaces (keys not of its own), each once.
fn replaced_texts(m: &plugins::Manifest) -> Vec<String> {
    let own = format!("{}.", m.id);
    let mut keys: Vec<String> = m.strings.values().flat_map(|t| t.keys()).filter(|k| !k.starts_with(&own)).cloned().collect();
    keys.sort();
    keys.dedup();
    keys
}

/// A look's font for the UI: Glyph's font name, or "" for a font file (sent
/// as `font_data` / `mono_data`).
fn font_name(font: &str) -> &str {
    if plugins::is_font_file(font) {
        ""
    } else {
        font
    }
}

/// A look's font for its card: Glyph's font name, `"file"` for its own, or "".
fn font_kind(font: &str) -> &str {
    if plugins::is_font_file(font) {
        "file"
    } else {
        font
    }
}

/// The app icon of the looks in use (.png): a theme's while its theme is
/// picked, an extension's while it is on; the first plugin wins (the
/// user's order, else by name), like the UI's font and corners.
pub(crate) fn active_app_icon(st: &PluginState, dis: &[String], theme: &str) -> Option<Vec<u8>> {
    let rt = st.lock();
    rt.installed
        .iter()
        .filter(|p| !dis.contains(&p.manifest.id))
        .filter(|p| p.manifest.look.as_ref().is_some_and(|l| l.app_icon.is_some()))
        .filter(|p| p.manifest.kind != "theme" || theme == format!("plugin:{}", p.manifest.id))
        .find_map(|p| p.look_app_icon())
}

/// Background pictures of the enabled plugins' looks: (id for
/// `visuals.bg_image`, file, plugin name).
pub fn look_backgrounds(core: &Core) -> Vec<(String, std::path::PathBuf, String)> {
    let Some(st) = core.plugins() else { return Vec::new() };
    let dis = core.st().config.plugins.disabled.clone();
    let rt = st.lock();
    rt.installed
        .iter()
        .filter(|p| !dis.contains(&p.manifest.id))
        .flat_map(|p| p.look_backgrounds().into_iter().map(move |(i, f)| (format!("plugin:{}/{i}", p.manifest.id), f, p.manifest.name.clone())))
        .collect()
}

fn installable_of(l: &Listing) -> &'static str {
    match l.installable() {
        Ok(()) => "ok",
        Err(e) => invalid_str(&e),
    }
}

fn invalid_str(e: &Invalid) -> &'static str {
    match e {
        Invalid::NeedsNewerApp => "needs_newer_app",
        Invalid::NeedsOlderApp => "needs_older_app",
        Invalid::Bad(_) => "broken",
    }
}

fn catalog_json(core: &Core, c: &Catalog) -> Value {
    let f = |v: &[Listing]| v.iter().map(|l| listing_json(core, l, installable_of(l))).collect::<Vec<_>>();
    json!({ "checked": f(&c.checked), "community": f(&c.community), "partial": c.partial })
}

/// An installed plugin as a listing, with its update (newest, or the
/// newest earlier version that fits this Glyph) or null.
fn installed_base(core: &Core, rt: &Rt, p: &Installed) -> Value {
    let m = &p.manifest;
    let cat = rt.catalog.as_ref();
    let from_cat = cat.and_then(|c| c.find(&m.id)).filter(|l| l.repo.eq_ignore_ascii_case(&p.origin.repo));
    let listing = Listing {
        repo: p.origin.repo.clone(),
        path: p.origin.path.clone(),
        rev: p.origin.rev.clone(),
        checked: p.origin.checked,
        stars: from_cat.and_then(|l| l.stars),
        updated: from_cat.and_then(|l| l.updated.clone()),
        manifest: m.clone(),
        versions: from_cat.map(|l| l.versions.clone()).unwrap_or_default(),
    };
    let installable = match m.validate(plugins::app_version()) {
        Ok(()) => "ok",
        Err(e) => invalid_str(&e),
    };
    let mut v = listing_json(core, &listing, installable);
    let update = match cat.and_then(|c| p.update_in(c)) {
        Some(l) => listing_json(core, l, installable_of(l)),
        None => cat.and_then(|c| p.fitting_update_in(c)).map(|(l, ver)| version_listing_json(core, l, ver)).unwrap_or(Value::Null),
    };
    let o = v.as_object_mut().expect("object");
    o.insert("update".into(), update);
    // The newest listed version (for the versions list in the detail view).
    o.insert("latest".into(), json!(from_cat.map(|l| l.manifest.version.clone())));
    // The preview from the files on disk (also for plugins put in the
    // folder by hand, and offline); background pictures stay links.
    if let (Some(look), Some(l)) = (o.get_mut("look").and_then(Value::as_object_mut), &m.look) {
        let icons: Map<String, Value> = l.icons.iter().filter_map(|(n, f)| Some((n.clone(), Value::String(p.look_data_url(f)?)))).collect();
        let app_icon = l.app_icon.as_deref().and_then(|f| p.look_data_url(f));
        let backgrounds = look.get("preview").and_then(|v| v.get("backgrounds")).cloned().unwrap_or_else(|| json!([]));
        look.insert("preview".into(), json!({ "app_icon": app_icon, "icons": icons, "backgrounds": backgrounds }));
    }
    o.insert("look_problems".into(), json!(p.look_problems()));
    if let Some(icon) = p.icon_data_url() {
        o.insert("icon".into(), json!(icon));
    }
    o.insert("local".into(), json!(p.origin.is_local()));
    // Made by Glyph: from the org on GitHub, never a local plugin.
    o.insert("official".into(), json!(p.origin.official()));
    o.insert("installed_at".into(), json!(p.origin.installed_at));
    v
}

/// Installed plugins this Glyph's version does not fit (paused).
fn unfit_json(core: &Core, rt: &Rt) -> Vec<Value> {
    rt.unfit.iter().map(|(p, _)| installed_base(core, rt, p)).collect()
}

fn installed_json(core: &Core, rt: &Rt, dis: &[String], local_only: &[String], signed_in: bool) -> Vec<Value> {
    rt.installed
        .iter()
        .map(|p| {
            let m = &p.manifest;
            let mut v = installed_base(core, rt, p);
            let has_page = ((m.main.is_some() && (p.origin.checked || p.origin.is_local())) || m.look.is_some()) && !dis.contains(&m.id) && m.has_own_page();
            let is_local_only = local_only.contains(&m.id);
            let o = v.as_object_mut().expect("object");
            o.insert("enabled".into(), json!(!dis.contains(&m.id)));
            o.insert("local_only".into(), json!(is_local_only));
            o.insert("synced".into(), json!(signed_in && !is_local_only));
            o.insert("has_page".into(), json!(has_page));
            o.insert("missing_credentials".into(), json!(rt.missing_credentials.contains_key(&m.id)));
            o.insert("stopped".into(), json!(rt.stopped.get(&m.id)));
            o.insert("log".into(), json!(rt.running.get(&m.id).map(|(r, _, _)| r.log_lines()).unwrap_or_default()));
            v
        })
        .collect()
}

/// One settings row of a plugin; `None` while the plugin hides it.
fn item_json(rt: &Rt, pid: &str, item: &SettingItem, lang: &str) -> Option<Value> {
    let patch = rt.patches.get(pid).and_then(|m| m.get(&item.id)).cloned().unwrap_or_default();
    if patch.get("hidden").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let text = |k: &str, base: &plugins::Text| -> String { patch.get(k).and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| base.get(lang).to_string()) };
    let label = text("label", &item.label);
    let caption = if item.caption.is_empty() { label.clone() } else { item.caption.get(lang).to_string() };
    let desc = match &item.credential {
        Some(c) => format!("{} · https://{}{} · {}: {}", text("desc", &item.desc), c.host, c.path, c.location, c.name),
        None => text("desc", &item.desc),
    };
    let options: Vec<Value> = match patch.get("options").and_then(Value::as_array) {
        Some(o) => o.clone(),
        None => item.options.iter().map(|o| json!({ "value": o.value, "label": o.label.get(lang) })).collect(),
    };
    let value = if item.secret {
        json!("")
    } else if item.kind == "progress" {
        json!(patch.get("value").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 1.0))
    } else {
        plugins::item_value(item, rt.values.get(pid).unwrap_or(&Map::new()))
    };
    Some(json!({
        "id": item.id, "kind": item.kind, "label": label, "desc": desc, "caption": caption,
        "url": item.url, "unit": item.unit, "min": item.min, "max": item.max, "step": item.step,
        "options": options, "value": value,
        "status": patch.get("status").and_then(Value::as_str).filter(|s| !s.is_empty()),
        "disabled": patch.get("disabled").and_then(Value::as_bool).unwrap_or(false),
        "secret": item.secret,
        "configured": rt.configured.contains(&(pid.to_string(), item.id.clone())),
    }))
}

fn ui_json(rt: &Rt, dis: &[String], lang: &str) -> Value {
    let enabled: Vec<&Installed> = rt.installed.iter().filter(|p| !dis.contains(&p.manifest.id)).collect();
    let manifests: Vec<&plugins::Manifest> = enabled.iter().map(|p| &p.manifest).collect();
    // Texts of the enabled plugins, by language.
    let mut strings: HashMap<String, HashMap<String, String>> = HashMap::new();
    for m in &manifests {
        for (l, map) in &m.strings {
            let t = strings.entry(l.clone()).or_default();
            // Like everything else of a look: the first plugin wins (the user's order, else by name).
            for (k, v) in map {
                t.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    let pages: Vec<Value> = enabled
        .iter()
        .filter(|p| ((p.manifest.main.is_some() && (p.origin.checked || p.origin.is_local())) || p.manifest.look.is_some()) && p.manifest.has_own_page())
        .map(|p| json!({ "id": p.manifest.id, "name": p.manifest.name }))
        .collect();
    // Rows of plugins whose code runs, plus look plugins with declarative settings.
    let mut sections = Vec::new();
    for p in rt.installed.iter().filter(|p| rt.running.contains_key(&p.manifest.id) || (p.manifest.main.is_none() && p.manifest.look.is_some() && !dis.contains(&p.manifest.id))) {
        for s in &p.manifest.settings {
            let items: Vec<Value> = s.items.iter().filter_map(|i| item_json(rt, &p.manifest.id, i, lang)).collect();
            sections.push(json!({
                "plugin": p.manifest.id, "plugin_name": p.manifest.name, "page": s.page,
                "title": s.title.get(lang), "after": s.after, "items": items,
            }));
        }
    }
    // Looks of the enabled plugins (font, corners, icons, style sheet for the whole interface).
    let looks: Vec<Value> = enabled
        .iter()
        .filter_map(|p| {
            let l = p.manifest.look.as_ref()?;
            // A theme's look goes with its colours (the UI shows it while the theme is picked).
            Some(json!({
                "plugin": p.manifest.id, "theme": p.manifest.kind == "theme", "font": font_name(&l.font), "radius": l.radius, "radii": l.radii,
                "font_data": p.look_font_data(&l.font), "mono": font_name(&l.mono), "mono_data": p.look_font_data(&l.mono),
                "home": l.home, "sidebar": l.sidebar, "tabs": l.tabs, "shell": l.shell,
                "sidebar_position": l.sidebar_position, "splash": l.splash,
                "spacing": l.spacing, "spacings": l.spacings,
                "css": p.look_css().unwrap_or_default(), "icons": p.look_icons(), "icons_hover": p.look_icons_hover(), "icon_hover": l.icon_hover,
            }))
        })
        .collect();
    let extras = extras_json(rt, dis, lang);
    // Own pictures of the enabled plugins (sidebar pages, menus).
    let icons: Map<String, Value> = enabled.iter().filter_map(|p| Some((p.manifest.id.clone(), Value::String(p.icon_data_url()?)))).collect();
    json!({
        "hidden": plugins::hidden_rows(&manifests), "sections": sections, "pages": pages, "strings": strings, "looks": looks,
        "menus": extras["menus"], "commands": extras["commands"], "views": extras["views"], "slots": extras["slots"],
        "songs": songs_json(rt, dis), "icons": icons,
        // A running plugin hears which songs show (the UI reports them only then).
        "songs_listen": running_with(rt, dis).any(|p| p.manifest.grants("songs")),
    })
}

// ---- commands ----

fn need_plugins(core: &Core) -> Res<Arc<PluginState>> {
    core.plugins().ok_or_else(|| "plugins not ready".to_string())
}

pub fn plugins_state(core: C<'_>) -> Value {
    let Some(st) = core.plugins() else {
        return json!({ "installed": [], "unfit": [], "ui": {} });
    };
    let (dis, local_only, lang) = {
        let s = core.st();
        (s.config.plugins.disabled.clone(), s.config.plugins.local_only.clone(), s.config.resolved_language())
    };
    let signed_in = core.backend().is_some_and(|b| b.account().is_some());
    let rt = st.lock();
    json!({
        "installed": installed_json(&core, &rt, &dis, &local_only, signed_in),
        "unfit": unfit_json(&core, &rt),
        "ui": ui_json(&rt, &dis, lang),
        "can_pin_icon": core.host.can_pin_app_icon(),
    })
}

pub async fn plugins_catalog(core: C<'_>, force: Option<bool>) -> Res<Value> {
    let st = need_plugins(core)?;
    let b = core.backend_or_err().map_err(|_| crate::i18n::tr(&core, "plugins.err.offline"))?;
    let c = crate::guard::guard_async(b.plugin_catalog(force.unwrap_or(false))).await?;
    let out = catalog_json(&core, &c);
    st.lock().catalog = Some(c);
    Ok(out)
}

pub async fn plugin_install(core: C<'_>, id: String, repo: String, path: Option<String>, rev: Option<String>) -> Res {
    let st = need_plugins(core)?;
    let core = core.clone();
    let b = core.backend_or_err().map_err(|_| crate::i18n::tr(&core, "plugins.err.offline"))?;
    // Only what the catalog lists can be installed.
    let known = st.lock().catalog.clone();
    let find = |c: &Catalog| c.all().find(|l| l.manifest.id == id && l.repo.eq_ignore_ascii_case(&repo) && path.as_ref().is_none_or(|p| *p == l.path) && rev.as_ref().is_none_or(|r| *r == l.rev)).cloned();
    // Or one of its earlier versions (checked by the index too).
    let earlier = |c: &Catalog| {
        let r = rev.as_ref()?;
        let l = c.all().find(|l| l.manifest.id == id && l.repo.eq_ignore_ascii_case(&repo) && path.as_ref().is_none_or(|p| *p == l.path))?;
        Some((l.clone(), l.version_at(r)?.clone()))
    };
    let pick = |c: &Catalog| find(c).map(Ok).or_else(|| earlier(c).map(Err));
    let picked = match known.as_ref().and_then(pick) {
        Some(p) => p,
        None => {
            let c = crate::guard::guard_async(b.plugin_catalog(true)).await?;
            let p = pick(&c);
            st.lock().catalog = Some(c);
            p.ok_or_else(|| crate::i18n::tr(&core, "plugins.err.not_found"))?
        }
    };
    let listing = match picked {
        Ok(l) => l,
        Err((l, v)) => crate::guard::guard_async(b.plugin_listing_at(l, v)).await?,
    };
    install_listing(&b, &listing).await?;
    // A bundle brings its plugins along (each checked like on its own).
    let failed = if listing.manifest.kind == "bundle" { install_bundle_members(&core, &st, &b, &listing).await } else { Vec::new() };
    load(&core, &st);
    sync_code(&core, &st);
    crate::theme_icon::sync_host_icon(&core);
    let c2 = core.clone();
    let id2 = id.clone();
    crate::rt::spawn(async move {
        push_plugin_to_account(&c2, &id2, false, None).await;
    });
    if !failed.is_empty() {
        return Err(failed.join("; "));
    }
    Ok(())
}

/// Fetches the code and files of `listing` from GitHub (the same commit as
/// the manifest) and installs it.
async fn install_listing(b: &Arc<glyph_core::Backend>, listing: &Listing) -> Res {
    let code = crate::guard::guard_async(b.plugin_code(listing.clone())).await?;
    let look = crate::guard::guard_async(b.plugin_look(listing.clone())).await?;
    let l2 = listing.clone();
    tokio::task::spawn_blocking(move || plugins::install_with_look(&l2, code.as_deref(), &look).map(|_| ()).map_err(plugin_error))
        .await
        .map_err(|e| e.to_string())?
}

/// Where a bundle notes the plugins it installed (removed with it).
const BUNDLE_FILE: &str = "bundle.json";

/// The catalog listing of a bundle's member: by id, from `repo` when the
/// bundle names one (checked listings first).
fn member_listing<'a>(c: &'a Catalog, m: &plugins::BundleMember) -> Option<&'a Listing> {
    c.all().find(|l| l.manifest.id == m.id && (m.repo.is_empty() || l.repo.eq_ignore_ascii_case(&m.repo)))
}

/// Installs the plugins of `bundle` that are not installed yet; returns
/// what could not be installed, one line each.
async fn install_bundle_members(core: &Arc<Core>, st: &Arc<PluginState>, b: &Arc<glyph_core::Backend>, bundle: &Listing) -> Vec<String> {
    let (catalog, have): (Option<Catalog>, HashSet<String>) = {
        let rt = st.lock();
        (rt.catalog.clone(), rt.installed.iter().map(|p| p.manifest.id.clone()).collect())
    };
    let mut added = Vec::new();
    let mut failed = Vec::new();
    for m in &bundle.manifest.bundle {
        if have.contains(&m.id) {
            continue;
        }
        let Some(l) = catalog.as_ref().and_then(|c| member_listing(c, m)) else {
            failed.push(format!("{}: {}", m.id, crate::i18n::tr(core, "plugins.err.not_found")));
            continue;
        };
        if l.manifest.kind == "bundle" {
            failed.push(format!("{}: a bundle in a bundle is not installed", m.id));
            continue;
        }
        if let Err(e) = l.installable() {
            failed.push(format!("{}: {e}", m.id));
            continue;
        }
        match install_listing(b, l).await {
            Ok(()) => added.push(m.id.clone()),
            Err(e) => failed.push(format!("{}: {e}", m.id)),
        }
    }
    if let Some(dir) = plugins::plugin_dir(&bundle.manifest.id) {
        let mut all: Vec<String> = glyph_core::paths::read_json(&dir.join(BUNDLE_FILE)).unwrap_or_default();
        all.extend(added);
        all.sort();
        all.dedup();
        let _ = glyph_core::paths::write_json(&dir.join(BUNDLE_FILE), &all);
    }
    for id in bundle.manifest.bundle.iter().map(|m| m.id.clone()) {
        let c2 = core.clone();
        crate::rt::spawn(async move { push_plugin_to_account(&c2, &id, false, None).await });
    }
    failed
}

pub async fn plugin_uninstall(core: C<'_>, id: String) -> Res {
    plugin_uninstall_inner(core, id, true).await
}

async fn plugin_uninstall_inner(core: C<'_>, id: String, sync_remote: bool) -> Res {
    let st = need_plugins(core)?;
    let core = core.clone();
    let is_local_only = core.st().config.plugins.local_only.contains(&id);
    // A bundle takes the plugins it installed along.
    let members: Vec<String> = plugins::plugin_dir(&id).and_then(|d| glyph_core::paths::read_json(&d.join(BUNDLE_FILE))).unwrap_or_default();
    for m in members.iter().filter(|m| **m != id) {
        if st.lock().installed.iter().any(|p| p.manifest.id == *m) {
            Box::pin(plugin_uninstall_inner(&core, m.clone(), sync_remote)).await?;
        }
    }
    // Stopped before its folder goes.
    st.lock().running.remove(&id);
    let gone = id.clone();
    tokio::task::spawn_blocking(move || plugins::uninstall(&gone).map_err(plugin_error)).await.map_err(|e| e.to_string())??;
    {
        let mut s = core.st();
        s.config.plugins.disabled.retain(|d| *d != id);
        s.config.plugins.local_only.retain(|d| *d != id);
    }
    core.config_changed();
    load(&core, &st);
    sync_code(&core, &st);
    crate::theme_icon::sync_host_icon(&core);
    if sync_remote && !is_local_only {
        let c2 = core.clone();
        let id2 = id.clone();
        crate::rt::spawn(async move {
            delete_plugin_from_account(&c2, &id2).await;
        });
    }
    Ok(())
}

pub fn plugin_enable(core: C<'_>, id: String, on: bool) {
    plugin_enable_inner(core, id, on, true);
}

fn plugin_enable_inner(core: C<'_>, id: String, on: bool, sync_remote: bool) {
    let Some(st) = core.plugins() else { return };
    let is_local_only = {
        let mut s = core.st();
        s.config.plugins.disabled.retain(|d| *d != id);
        if !on {
            s.config.plugins.disabled.push(id.clone());
        }
        s.config.plugins.local_only.contains(&id)
    };
    core.config_changed();
    load(&core, &st);
    sync_code(&core, &st);
    crate::theme_icon::sync_host_icon(core);
    if sync_remote && !is_local_only {
        let c2 = core.clone();
        let id2 = id.clone();
        crate::rt::spawn(async move {
            push_plugin_to_account(&c2, &id2, false, None).await;
        });
    }
}

/// Toggle whether a plugin stays strictly on this device (`local_only = true`)
/// or syncs across all signed-in devices (`local_only = false`).
pub async fn plugin_set_local_only(core: C<'_>, id: String, local_only: bool) -> Res {
    let Some(_) = core.plugins() else { return Err("plugins not ready".into()) };
    {
        let mut s = core.st();
        s.config.plugins.local_only.retain(|d| *d != id);
        if local_only {
            s.config.plugins.local_only.push(id.clone());
        }
    }
    core.config_changed();
    if !local_only {
        push_plugin_to_account(core, &id, false, None).await;
    }
    core.emit("plugin_ui", json!({ "kind": "changed", "what": "sync", "name": id }));
    Ok(())
}

/// The user picked `id` to win its conflict with `over` (both change the
/// same thing): `id` now comes first.
pub fn plugin_prefer(core: C<'_>, id: String, over: String) {
    let Some(st) = core.plugins() else { return };
    let current: Vec<String> = st.lock().installed.iter().map(|p| p.manifest.id.clone()).collect();
    if !current.contains(&id) || !current.contains(&over) {
        return;
    }
    core.st().config.plugins.order = plugins::prefer(&current, &id, &over);
    core.config_changed();
    load(&core, &st);
    sync_code(&core, &st);
    crate::theme_icon::sync_host_icon(core);
}

/// Puts a Glyph shortcut with the plugin's app icon on the home screen
/// (Android: the launcher icon itself can't take another picture).
pub fn plugin_pin_icon(core: C<'_>, id: String) -> Res {
    let st = need_plugins(core)?;
    let png = {
        let rt = st.lock();
        let p = rt.installed.iter().find(|p| p.manifest.id == id).ok_or_else(|| crate::i18n::tr(core, "plugins.err.not_found"))?;
        p.look_app_icon().ok_or_else(|| crate::i18n::tr(core, "plugins.pin_icon.none"))?
    };
    core.host.pin_app_icon(&id, &png).map_err(|_| crate::i18n::tr(core, "plugins.pin_icon.failed"))
}

/// "Reload" for plugin makers: reads the plugins folder again.
pub fn plugins_reload(core: C<'_>) {
    let Some(st) = core.plugins() else { return };
    {
        let mut rt = st.lock();
        let local: Vec<String> = rt.installed.iter().filter(|p| p.origin.is_local()).map(|p| p.manifest.id.clone()).collect();
        rt.running.retain(|id, _| !local.contains(id));
    }
    // Reload also re-reads what is installed (an edited manifest).
    load(&core, &st);
    sync_code(&core, &st);
    crate::theme_icon::sync_host_icon(core);
}

// ---- own plugins (.zip) ----

/// A packed plugin from base64 text (the UI and AI assistants send it so).
fn zip_from_base64(data: &str) -> Res<plugins::Package> {
    plugins::read_zip_base64(data).map_err(plugin_error)
}

/// What Glyph tells about a checked package (for the UI and assistants).
pub fn report_json(r: &plugins::Report) -> Value {
    serde_json::to_value(r).unwrap_or(Value::Null)
}

/// Checks a packed plugin without installing it.
pub fn plugin_check_zip(data: String) -> Res<Value> {
    let pkg = zip_from_base64(&data)?;
    pkg.check().map(|r| report_json(&r)).map_err(plugin_error)
}

/// Installs a packed plugin the user picked or dropped in Settings > Plugins.
pub async fn plugin_install_zip(core: C<'_>, data: String) -> Res<Value> {
    let pkg = crate::rt::spawn_blocking(move || zip_from_base64(&data)).await.map_err(|e| e.to_string())??;
    install_package(core, pkg, true).await
}

/// Installs an own plugin (from a .zip or loose files) and turns it on,
/// except code when `code_on` is false: then it waits, off, for the user.
pub async fn install_package(core: C<'_>, pkg: plugins::Package, code_on: bool) -> Res<Value> {
    install_package_opts(core, pkg, code_on, true, None).await
}

/// Like [`install_package`], controlling whether the installed plugin syncs
/// to the signed-in account (and optional target devices).
pub async fn install_package_opts(
    core: C<'_>,
    pkg: plugins::Package,
    code_on: bool,
    sync_remote: bool,
    target_devices: Option<Vec<String>>,
) -> Res<Value> {
    let st = need_plugins(core)?;
    let id = pkg.manifest.id.clone();
    let is_theme = pkg.manifest.theme.is_some();
    // A running copy stops before its folder is replaced.
    st.lock().running.remove(&id);
    let report = crate::rt::spawn_blocking(move || pkg.install().map(|(_, r)| r).map_err(plugin_error))
        .await
        .map_err(|e| e.to_string())??;
    let on = !report.code || code_on;
    let is_local_only = {
        let mut s = core.st();
        s.config.plugins.disabled.retain(|d| *d != id);
        if !on {
            s.config.plugins.disabled.push(id.clone());
        }
        if !sync_remote {
            // Keep explicit local-only flag if caller requested local_only, unless
            // this install came from remote sync itself (handled by sync_account_plugins).
        }
        s.config.plugins.local_only.contains(&id)
    };
    core.config_changed();
    let c_load = core.clone();
    let st_load = st.clone();
    let _ = crate::rt::spawn_blocking(move || {
        load(&c_load, &st_load);
        sync_code(&c_load, &st_load);
    })
    .await;
    crate::theme_icon::sync_host_icon(core);
    if sync_remote && !is_local_only {
        let c2 = core.clone();
        let id2 = id.clone();
        crate::rt::spawn(async move {
            push_plugin_to_account(&c2, &id2, is_theme, target_devices).await;
        });
    }
    let mut v = report_json(&report);
    v["enabled"] = json!(on);
    v["local_only"] = json!(is_local_only);
    Ok(v)
}

// ---- cross-device plugin sync ----

fn synced_revs() -> MutexGuard<'static, HashMap<String, u64>> {
    static S: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn plugin_sync_lock() -> &'static tokio::sync::Mutex<()> {
    static L: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    L.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    plugins::sha256_hex(bytes)
}

fn synced_own_blob_matches(expected_sha256: &str, bytes: &[u8]) -> bool {
    sha256_hex(bytes) == expected_sha256
}

/// Uses the package identity and code status, never synced metadata, to decide
/// whether an own plugin may be enabled without a local user action.
fn synced_own_desired_on(
    expected_id: &str,
    package_id: &str,
    package_has_code: bool,
    remote_enabled: bool,
) -> Option<bool> {
    (package_id == expected_id).then_some(remote_enabled && !package_has_code)
}

/// Uploads an installed plugin's metadata (and packed `.zip` blob for own plugins)
/// to the user's account so other signed-in devices install/update it.
pub async fn push_plugin_to_account(core: &Arc<Core>, id: &str, apply_theme: bool, target_devices: Option<Vec<String>>) {
    let Some(b) = core.backend() else { return };
    if b.account().is_none() {
        return;
    }
    if core.st().config.plugins.local_only.iter().any(|x| x == id) {
        return;
    }
    let Some(st) = core.plugins() else { return };
    let inst = { st.lock().installed.iter().find(|p| p.manifest.id == id).cloned() };
    let Some(inst) = inst else { return };
    let enabled = !core.st().config.plugins.disabled.iter().any(|d| d == id);
    let m = &inst.manifest;
    let is_own = inst.origin.is_local();
    let blob_sha256 = if is_own {
        let dir = inst.dir();
        let Ok(Ok(zip_bytes)) = crate::rt::spawn_blocking(move || plugins::pack_installed_dir(&dir)).await else {
            tracing::debug!(id, "plugin sync: could not pack own plugin dir");
            return;
        };
        if zip_bytes.len() > glyph_protocol::plugin_sync::MAX_PLUGIN_BLOB {
            tracing::info!(id, bytes = zip_bytes.len(), "plugin sync: own plugin exceeds 8 MB sync cap; staying local");
            return;
        }
        let sha = sha256_hex(&zip_bytes);
        if let Err(e) = b.plugin_blob_put(sha.clone(), zip_bytes).await {
            tracing::debug!(id, "plugin sync blob upload failed: {e:#}");
            return;
        }
        Some(sha)
    } else {
        None
    };
    let entry = glyph_protocol::plugin_sync::SyncedPlugin {
        id: m.id.clone(),
        name: m.name.clone(),
        version: m.version.clone(),
        author: m.author.clone(),
        description: m.description.clone(),
        kind: m.kind.clone(),
        code: m.main.is_some(),
        source: if is_own { "own".into() } else { "marketplace".into() },
        blob_sha256,
        repo: (!is_own).then(|| inst.origin.repo.clone()),
        path: (!is_own && !inst.origin.path.is_empty()).then(|| inst.origin.path.clone()),
        rev: (!is_own && !inst.origin.rev.is_empty()).then(|| inst.origin.rev.clone()),
        checked: inst.origin.checked,
        enabled,
        apply_theme,
        target_devices,
        delivered_devices: Vec::new(),
        deleted: false,
        updated_at: 0,
        source_device: None,
    };
    match b.plugins_sync_put(entry).await {
        Ok(saved) => {
            synced_revs().insert(saved.id, saved.updated_at);
        }
        Err(e) => tracing::debug!(id, "plugin sync put failed: {e:#}"),
    }
}

pub async fn delete_plugin_from_account(core: &Arc<Core>, id: &str) {
    let Some(b) = core.backend() else { return };
    if b.account().is_none() {
        return;
    }
    if let Err(e) = b.plugins_sync_delete(id.to_string()).await {
        tracing::debug!(id, "plugin sync delete failed: {e:#}");
    } else {
        synced_revs().remove(id);
    }
}

/// Pulls account-synced and device-targeted plugins from the server and applies
/// any pending installs, updates, or removals on this device. Also pushes any
/// local non-`local_only` plugins not yet registered on the server.
pub async fn sync_account_plugins(core: &Arc<Core>) {
    let _guard = plugin_sync_lock().lock().await;
    let Some(b) = core.backend() else { return };
    let Some(acct) = b.account() else { return };
    let my_device_id = acct.device_id;
    let Some(st) = core.plugins() else { return };
    let remote = match b.plugins_sync_list().await {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!("plugin sync list: {e:#}");
            return;
        }
    };
    let local_only = core.st().config.plugins.local_only.clone();
    let mut remote_ids = std::collections::HashSet::new();
    let mut changed_any = false;

    for p in &remote {
        remote_ids.insert(p.id.clone());
        if local_only.contains(&p.id) || !p.applies_to(&my_device_id) {
            continue;
        }
        let already_acked = p.delivered_devices.iter().any(|d| d == &my_device_id);
        let last_seen = synced_revs().get(&p.id).copied().unwrap_or(0);
        let is_installed = st.lock().installed.iter().any(|inst| inst.manifest.id == p.id);

        if p.deleted {
            if is_installed && p.updated_at > last_seen {
                if plugin_uninstall_inner(core, p.id.clone(), false).await.is_ok() {
                    synced_revs().insert(p.id.clone(), p.updated_at);
                    let _ = b.plugins_sync_ack(p.id.clone(), p.updated_at).await;
                    changed_any = true;
                }
            } else if !already_acked {
                synced_revs().insert(p.id.clone(), p.updated_at);
                let _ = b.plugins_sync_ack(p.id.clone(), p.updated_at).await;
            }
            continue;
        }

        if is_installed && already_acked && p.updated_at <= last_seen {
            continue;
        }

        let need_install = !is_installed || p.updated_at > last_seen;
        if need_install {
            // The value is the state to apply after a successful install.
            let installed_on = if p.source == "own" {
                if let Some(sha) = p.blob_sha256.as_deref() {
                    match b.plugin_blob_get(sha.to_string()).await {
                        Ok(bytes) => {
                            if !synced_own_blob_matches(sha, &bytes) {
                                tracing::warn!(id = %p.id, "synced own plugin blob digest mismatch");
                                None
                            } else {
                                let pkg_res = crate::rt::spawn_blocking(move || plugins::read_zip(&bytes).map_err(plugin_error))
                                    .await
                                    .map_err(|e| e.to_string())
                                    .and_then(|r| r);
                                match pkg_res {
                                    Ok(pkg) => {
                                        let desired_on =
                                            synced_own_desired_on(&p.id, &pkg.manifest.id, pkg.manifest.main.is_some(), p.enabled);
                                        if let Some(desired_on) = desired_on {
                                            // Installation also keeps code off before load and sync_code run.
                                            install_package_opts(core, pkg, false, false, None)
                                                .await
                                                .ok()
                                                .map(|_| desired_on)
                                        } else {
                                            tracing::warn!(id = %p.id, package_id = %pkg.manifest.id, "synced own plugin id mismatch");
                                            None
                                        }
                                    }
                                    Err(e) => {
                                        tracing::warn!(id = %p.id, "synced own plugin invalid: {e}");
                                        None
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            tracing::debug!(id = %p.id, "synced plugin blob fetch failed: {e:#}");
                            None
                        }
                    }
                } else {
                    None
                }
            } else if let Some(repo) = p.repo.clone() {
                // Marketplace plugin: install from GitHub.
                let st2 = st.clone();
                let c2 = core.clone();
                let res = async {
                    let known = st2.lock().catalog.clone();
                    let find = |c: &Catalog| {
                        c.all()
                            .find(|l| {
                                l.manifest.id == p.id
                                    && l.repo.eq_ignore_ascii_case(&repo)
                                    && p.path.as_ref().is_none_or(|x| *x == l.path)
                            })
                            .cloned()
                    };
                    let listing = match known.as_ref().and_then(find) {
                        Some(l) => l,
                        None => {
                            let c = crate::guard::guard_async(b.plugin_catalog(false)).await?;
                            let l = find(&c).ok_or_else(|| "not in catalog".to_string())?;
                            st2.lock().catalog = Some(c);
                            l
                        }
                    };
                    // Sync cannot approve clipboard access on this device.
                    if listing.manifest.grants("clipboard") {
                        return Err("clipboard permission needs a local install".to_string());
                    }
                    let code = crate::guard::guard_async(b.plugin_code(listing.clone())).await?;
                    let look = crate::guard::guard_async(b.plugin_look(listing.clone())).await?;
                    let l2 = listing.clone();
                    tokio::task::spawn_blocking(move || plugins::install_with_look(&l2, code.as_deref(), &look).map(|_| ()).map_err(plugin_error))
                        .await
                        .map_err(|e| e.to_string())??;
                    load(&c2, &st2);
                    sync_code(&c2, &st2);
                    crate::theme_icon::sync_host_icon(&c2);
                    Ok::<(), String>(())
                }
                .await;
                res.ok().map(|_| p.enabled)
            } else {
                None
            };

            if let Some(desired_on) = installed_on {
                plugin_enable_inner(core, p.id.clone(), desired_on, false);
                if p.apply_theme && p.kind == "theme" {
                    let mut cfg = core.st().config.clone();
                    cfg.visuals.theme = format!("plugin:{}", p.id);
                    let _ = crate::commands::commit_config(core, cfg, false).await;
                }
                synced_revs().insert(p.id.clone(), p.updated_at);
                let _ = b.plugins_sync_ack(p.id.clone(), p.updated_at).await;
                changed_any = true;
            }
        }
    }

    // Push locally installed plugins that are NOT local_only and not yet on the server.
    let local_to_push: Vec<String> = {
        st.lock()
            .installed
            .iter()
            .map(|p| p.manifest.id.clone())
            .filter(|id| !local_only.contains(id) && !remote_ids.contains(id))
            .collect()
    };
    for id in local_to_push {
        push_plugin_to_account(core, &id, false, None).await;
    }

    if changed_any {
        core.emit("plugin_ui", json!({ "kind": "changed", "what": "sync", "name": "" }));
    }
}

/// .zip files seen in the plugins folder: size when last looked, and
/// whether installing it failed (then it waits until the file changes).
fn zip_seen() -> MutexGuard<'static, HashMap<std::path::PathBuf, (u64, std::time::SystemTime, bool)>> {
    static S: OnceLock<Mutex<HashMap<std::path::PathBuf, (u64, std::time::SystemTime, bool)>>> = OnceLock::new();
    S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// A .zip put into the plugins folder is installed (once it stopped
/// growing), then removed. One that fails stays and is said once.
fn watch_zips(core: &Arc<Core>) {
    let zips = plugins::dropped_zips();
    let mut seen = zip_seen();
    seen.retain(|p, _| zips.contains(p));
    let mut ready = Vec::new();
    for p in zips {
        let Ok(meta) = std::fs::metadata(&p) else { continue };
        let stamp = (meta.len(), meta.modified().unwrap_or(std::time::UNIX_EPOCH));
        match seen.get(&p) {
            // Same as last look: still copying stopped. Not again after a failure.
            Some(&(len, at, failed)) if (len, at) == stamp => {
                if !failed {
                    ready.push(p.clone());
                }
            }
            _ => {
                seen.insert(p.clone(), (stamp.0, stamp.1, false));
            }
        }
    }
    drop(seen);
    for p in ready {
        let file = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let res = std::fs::read(&p)
            .map_err(|e| e.to_string())
            .and_then(|b| plugins::read_zip(&b).map_err(plugin_error))
            .and_then(|pkg| crate::rt::block_on(install_package(core, pkg, true)));
        match res {
            Ok(r) => {
                let _ = std::fs::remove_file(&p);
                zip_seen().remove(&p);
                let name = r["name"].as_str().unwrap_or(&file).to_string();
                tracing::info!(file = %file, "installed a plugin from the plugins folder");
                core.emit("plugin_ui", json!({ "kind": "changed", "what": "own", "name": name }));
            }
            Err(e) => {
                tracing::warn!(file = %file, "plugin .zip in the plugins folder: {e}");
                if let Some(s) = zip_seen().get_mut(&p) {
                    s.2 = true;
                }
                core.emit("plugin_ui", json!({ "kind": "zip_failed", "name": file, "error": e }));
            }
        }
    }
}

/// Creates the plugins folder and shows it.
pub fn plugins_folder() -> Res {
    let dir = plugins::plugins_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    crate::host::get().open_path(&dir)
}

/// The user changed a plugin's settings row.
pub fn plugin_set_value(core: C<'_>, plugin: String, item: String, value: Value) -> Value {
    let Some(st) = core.plugins() else { return Value::Null };
    let setting = st.lock().installed.iter().find(|p| p.manifest.id == plugin).and_then(|p| p.manifest.item(&item)).cloned();
    let Some(setting) = setting else { return Value::Null };
    if setting.secret {
        match glyph_core::plugin_credentials::store(&plugin, &setting, value.as_str().unwrap_or("")) {
            Ok(()) => {
                sync_code(&core, &st);
                send(&st.lock(), &plugin, json!({ "type": "credential", "id": item, "configured": !value.as_str().unwrap_or("").is_empty() }));
            }
            Err(e) => {
                let code = glyph_core::errors::classify(&e, glyph_errors::codes::GX_PLG_012);
                core.emit("toast", json!({ "key": "plugins.setup.save_failed", "text": "", "kind": "warn", "code": code }));
            }
        }
        return Value::Null;
    }
    let Some(v) = plugins::coerce_value(&setting, &value) else { return Value::Null };
    if let Err(e) = store_value(&st, &plugin, &item, v.clone()) {
        let code = glyph_core::errors::classify(&e, glyph_errors::codes::GX_PLG_012);
        core.emit("toast", json!({ "key": "error.cause.plugin_save", "text": "", "kind": "warn", "code": code }));
        return Value::Null;
    }
    send(&st.lock(), &plugin, json!({ "type": "setting", "id": item, "value": v }));
    // Ordinary settings only need the normalized value back. Secrets and
    // changes to the running plugin set require a fresh state snapshot.
    v
}

fn store_value(st: &PluginState, id: &str, item: &str, value: Value) -> anyhow::Result<()> {
    let mut rt = st.lock();
    let mut values = rt.values.get(id).cloned().unwrap_or_default();
    values.insert(item.to_string(), value);
    plugins::save_values(id, &values)?;
    rt.values.insert(id.to_string(), values);
    Ok(())
}

/// A plugin's button was pressed.
pub fn plugin_action(core: C<'_>, plugin: String, item: String) {
    let Some(st) = core.plugins() else { return };
    send(&st.lock(), &plugin, json!({ "type": "action", "id": item }));
}

/// A plugin page / search / artist / install prompt for the UI to open
/// (event `plugin_ui`, see `settings/plugin-events.svelte.ts`).
fn ui_event(core: &Core, event: Value) {
    core.emit("plugin_ui", event);
}

/// A `glyph://plugin/<id>` link: Settings > Plugins on that plugin, with the
/// install prompt when it is not installed (GPUI `open_plugin`).
pub fn open_plugin(core: &Arc<Core>, id: &str) {
    ui_event(core, json!({ "kind": "install", "id": id }));
}

/// The UI showed these songs (a list, search results, an album): plugins
/// with the `songs` permission hear it (`songs_shown`) and may mark them.
pub fn plugin_songs_shown(core: C<'_>, tracks: Vec<glyph_protocol::Track>) {
    let Some(st) = core.plugins() else { return };
    let tracks: Vec<glyph_protocol::Track> = tracks.into_iter().take(200).collect();
    let listening = {
        let mut rt = st.lock();
        let shown: Vec<_> = tracks.iter().map(glyph_core::dedupe::track_key).collect();
        // Check the incoming batch before eviction, without copying the seen cache.
        if shown.iter().any(|r| !rt.seen.contains_key(r) && rt.decos.values().any(|d| d.marks.contains_key(r))) {
            rt.decos_dirty = true;
        }
        for (r, t) in shown.iter().zip(&tracks) {
            rt.remember(r.clone(), t);
        }
        rt.shown = shown;
        rt.running.keys().any(|id| rt.installed.iter().any(|p| &p.manifest.id == id && p.manifest.grants("songs")))
    };
    if listening && !tracks.is_empty() {
        let songs: Vec<Value> = tracks.iter().map(|t| track_json(core, t)).collect();
        broadcast_to(&st, "songs", json!({ "type": "songs_shown", "songs": songs }));
    }
}

/// A picture among the plugin's look assets as a `data:` address (for
/// `<img>` in its song HTML).
fn look_asset(p: &Installed, name: &str) -> Option<String> {
    p.manifest.look.as_ref()?.assets.iter().any(|a| a == name).then(|| p.look_data_url(name)).flatten()
}

/// The song key the UI uses (`trackKey` in types.ts).
fn ui_key(t: &glyph_protocol::Track) -> String {
    format!("{}|{}", t.title.trim().to_lowercase(), t.artist.trim().to_lowercase())
}

/// Lyrics of running plugins for the song with this key.
fn plugin_lyrics_of(st: &PluginState, key: &str) -> Vec<glyph_core::lyrics::Lyrics> {
    let rt = st.lock();
    let mut v: Vec<_> = rt.lyrics.iter().filter(|(id, (k, _))| rt.running.contains_key(*id) && k == key).map(|(id, (_, l))| (id.clone(), l.clone())).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter().map(|x| x.1).collect()
}

/// The saved timing offset of the playing song when `key` is its key.
fn offset_for(core: &Core, key: &str) -> i64 {
    let st = core.st();
    st.current.as_ref().filter(|t| ui_key(t) == key).map_or(0, |t| st.library.lyrics_offset(t))
}

/// Lyrics plugins gave for the song with this key (the UI shows them when
/// nothing else has lyrics, and as choices).
pub fn plugin_lyrics(core: C<'_>, key: String) -> Vec<Value> {
    let Some(st) = core.plugins() else { return Vec::new() };
    let off = offset_for(&core, &key);
    plugin_lyrics_of(&st, &key).iter().map(|l| crate::dto::lyrics(l, off)).collect()
}

/// For the MCP tool `get_lyrics`: the first plugin lyrics of the playing song.
pub fn first_lyrics(core: &Core) -> Option<glyph_core::lyrics::Lyrics> {
    let key = core.st().current.as_ref().map(ui_key)?;
    let st = core.plugins()?;
    plugin_lyrics_of(&st, &key).into_iter().next()
}

fn plugin_lyrics_parse(id: &str, name: &str, args: &Value) -> Result<glyph_core::lyrics::Lyrics, String> {
    let plain = args["plain"].as_str().map(str::to_string);
    let lrc = args["lrc"].as_str().unwrap_or("");
    if plain.as_ref().map_or(0, |s| s.len()) + lrc.len() > 128 * 1024 {
        return Err("lyrics exceed 128 KiB".into());
    }
    // LRC permits several timestamps per line; bound expansion before parsing.
    if lrc.matches('[').count() > 2000 || lrc.lines().any(|l| l.len() > 4000) {
        return Err("too many timestamps or an oversized lyrics line".into());
    }
    let synced = glyph_core::lyrics::Lyrics::parse_lrc(lrc);
    if synced.len() > 2000 || synced.iter().any(|l| l.time_ms > 24 * 3600 * 1000) {
        return Err("invalid lyrics timing or too many lines".into());
    }
    if plain.as_ref().is_none_or(|s| s.trim().is_empty()) && synced.is_empty() {
        return Err("lyrics need plain text or timed LRC".into());
    }
    Ok(glyph_core::lyrics::Lyrics { provider: format!("Plugin: {name}"), match_score: 1.0, synced, plain, instrumental: false, source_id: format!("plugin:{id}") })
}

/// While a jam runs, plugins may not steer playback. The rule belongs to
/// the jam (`crate::jam::allows_control` once it is there); a guest never controls.
fn control_allowed(_core: &Arc<Core>) -> bool {
    crate::jam::allows_control()
}

// ---- plugin code at work ----

fn ok(v: Value) -> Value {
    json!({ "ok": v })
}

fn plugin_error(error: anyhow::Error) -> String {
    glyph_core::errors::format_coded(&error, glyph_errors::codes::GX_PLG_004)
}

fn err(msg: impl Into<String>) -> Value {
    json!({ "error": msg.into() })
}

/// An MCP tool result as a plugin answer.
fn from_mcp(r: Value) -> Value {
    let text = r["content"][0]["text"].as_str().unwrap_or("").to_string();
    if r["isError"].as_bool().unwrap_or(false) {
        return err(text);
    }
    match r.get("structuredContent") {
        Some(v) => ok(v.clone()),
        None => ok(Value::String(text)),
    }
}

/// Shallow merge: `patch`'s fields replace `base`'s (both objects), else `patch` wins.
fn merge(base: &Value, patch: &Value) -> Value {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            let mut out = b.clone();
            for (k, v) in p {
                out.insert(k.clone(), v.clone());
            }
            Value::Object(out)
        }
        _ => patch.clone(),
    }
}

/// Answers calls that arrived and tells plugins what changed.
fn poll(core: &Arc<Core>, st: &Arc<PluginState>, first: Option<HostCall>) {
    let url = core.st().config.effective_server_url().to_string();
    if st.lock().server_url != url {
        sync_code(core, st);
    }
    let mut calls: Vec<HostCall> = Vec::new();
    if let Some(c) = first {
        calls.push(c);
    }
    calls.extend(st.rx.try_iter().take(32 - calls.len()));
    for c in calls {
        call(core, st, c);
    }
    if std::mem::take(&mut st.lock().decos_dirty) {
        let dis = disabled(core);
        let songs = songs_json(&st.lock(), &dis);
        core.emit("plugin_songs", songs);
    }
    if st.lock().running.is_empty() {
        return;
    }
    let cur = core.st().current.clone();
    let key = cur.as_ref().map(glyph_core::dedupe::track_key);
    let ps = core.player_state();
    let playing = ps.as_ref().is_some_and(|s| s.status == glyph_audio::Status::Playing);
    let pos = ps.as_ref().map_or((0, None), |s| (s.position.as_secs(), s.duration.map(|d| d.as_secs())));
    // Only the poll thread advances last_track. Download and library
    // lookups for the event payload must run outside the plugin lock.
    let track_changed = st.lock().last_track != key;
    let song = if track_changed { cur.as_ref().map(|t| track_json(core, t)) } else { None };
    let (play_changed, ended) = {
        let mut rt = st.lock();
        if track_changed {
            rt.last_track = key.clone();
        }
        let p = rt.last_playing != playing;
        rt.last_playing = playing;
        let ended = if track_changed { rt.last_song.take().map(|s| (s, rt.last_pos)) } else { None };
        if track_changed {
            rt.last_song = song.clone();
            rt.last_pos = (0, None);
        } else if cur.is_some() && ps.is_some() {
            rt.last_pos = pos;
        }
        (p, ended)
    };
    if let Some((old, (played, length))) = ended {
        // Finished: played to (nearly) the end; otherwise left early.
        let finished = length.is_some_and(|d| played + 5 >= d || played * 10 >= d * 9);
        broadcast(st, json!({
            "type": "track_end", "song": old, "reason": if finished { "finished" } else { "skipped" },
            "played_s": played, "duration_s": length,
        }));
    }
    if track_changed {
        if let (Some(t), Some(r)) = (&cur, key) {
            st.lock().remember(r, t);
        }
        broadcast(st, json!({ "type": "track", "song": song }));
        if let Some(t) = &cur {
            apply_skip_rules(core, st, t);
        }
    }
    if play_changed {
        broadcast(st, json!({ "type": "playback", "playing": playing }));
    }
    queue_and_likes(core, st);
}

/// A song a plugin's skip rules match: on to the next one, and the plugin
/// and the user learn why.
fn apply_skip_rules(core: &Arc<Core>, st: &PluginState, t: &glyph_protocol::Track) {
    let hit = {
        let mut rt = st.lock();
        let hit = rt.skip.iter().filter(|(id, _)| rt.running.contains_key(*id)).find_map(|(id, r)| r.matches(t).map(|why| (id.clone(), why)));
        let now = Instant::now();
        while rt.auto_skips.front().is_some_and(|at| now.duration_since(*at) > SKIP_WINDOW) {
            rt.auto_skips.pop_front();
        }
        if hit.is_some() && rt.auto_skips.len() >= MAX_SKIPS {
            tracing::warn!("plugins skipped {MAX_SKIPS} songs in a row; playing on");
            return;
        }
        if hit.is_some() {
            rt.auto_skips.push_back(now);
        }
        hit
    };
    let Some((plugin, why)) = hit else { return };
    if !control_allowed(core) {
        return;
    }
    let name = st.lock().installed.iter().find(|p| p.manifest.id == plugin).map(|p| p.manifest.name.clone()).unwrap_or_default();
    core.next(true);
    let song = track_json(core, t);
    send(&st.lock(), &plugin, json!({ "type": "skipped", "song": song, "rule": why }));
    core.toast_vars("plugins.skipped_toast", json!({ "name": name, "title": t.title }), "info");
}

/// `queue` when the upcoming songs change, `like` when liked songs do.
fn queue_and_likes(core: &Core, st: &PluginState) {
    let (playback, library) = {
        let rt = st.lock();
        let listens = |permission| rt.installed.iter().any(|p| rt.running.contains_key(&p.manifest.id) && p.manifest.grants(permission));
        (listens("playback"), listens("library"))
    };
    if playback {
        let queue = {
            let s = core.st();
            (s.queue.upcoming_len(), s.queue.upcoming_iter().take(5).map(glyph_core::dedupe::track_key).collect::<Vec<_>>())
        };
        let total = queue.0;
        let changed = {
            let mut rt = st.lock();
            let changed = rt.last_queue.as_ref().is_some_and(|old| *old != queue);
            if changed || rt.last_queue.is_none() {
                rt.last_queue = Some(queue);
            }
            changed
        };
        if changed {
            broadcast(st, json!({ "type": "queue", "total": total }));
        }
    }
    if !library {
        return;
    }
    let liked = {
        let s = core.st();
        (s.library.liked.len(), s.library.liked.last().map(glyph_core::dedupe::track_key).unwrap_or_default())
    };
    {
        let mut rt = st.lock();
        if rt.liked_sig.as_ref() == Some(&liked) {
            return;
        }
        rt.liked_sig = Some(liked);
    }
    let (now, tracks): (HashSet<String>, Vec<glyph_protocol::Track>) = {
        let s = core.st();
        (s.library.liked.iter().map(glyph_core::dedupe::track_key).collect(), s.library.liked.iter().rev().take(50).cloned().collect())
    };
    let before = std::mem::take(&mut st.lock().liked_keys);
    let removed: Vec<_> = before.difference(&now).take(20).cloned().collect();
    st.lock().liked_keys = now;
    if before.is_empty() {
        return; // the first look: nothing changed yet
    }
    let mut events = Vec::new();
    for t in tracks.iter().filter(|t| !before.contains(&glyph_core::dedupe::track_key(t))).take(20) {
        events.push(json!({ "type": "like", "song": track_json(core, t), "liked": true }));
    }
    for r in removed {
        events.push(json!({ "type": "like", "song": { "ref": r }, "liked": false }));
    }
    for e in events {
        broadcast_to(st, "library", e);
    }
}

/// Sends a playback event to the plugins allowed to see it.
fn broadcast(st: &PluginState, event: Value) {
    broadcast_to(st, "playback", event);
}

/// Sends `event` to the running plugins with `permission`.
fn broadcast_to(st: &PluginState, permission: &str, event: Value) {
    let rt = st.lock();
    for (id, (r, _, _)) in &rt.running {
        if rt.installed.iter().any(|p| &p.manifest.id == id && p.manifest.grants(permission)) {
            r.event(event.clone());
        }
    }
}

fn call(core: &Arc<Core>, st: &Arc<PluginState>, c: HostCall) {
    let HostCall { plugin: id, generation, func, args, reply } = c;
    let dis = disabled(core);
    let p = {
        let rt = st.lock();
        if !rt.running.get(&id).is_some_and(|(r, _, _)| r.generation == generation) {
            let _ = reply.send(err("the plugin invocation is no longer active"));
            return;
        }
        rt.installed.iter().find(|p| p.manifest.id == id).cloned()
    };
    let Some(p) = p else {
        let _ = reply.send(err("the plugin is not installed"));
        return;
    };
    if func == plugin_host::STOPPED {
        {
            let mut rt = st.lock();
            rt.running.remove(&id);
            rt.stopped.insert(id.clone(), args["error"].as_str().unwrap_or("").to_string());
        }
        core.emit("toast", json!({ "key": "plugins.stopped_toast", "text": "plugins.stopped_toast", "vars": { "name": p.manifest.name }, "kind": "info" }));
        return;
    }
    if !may_run(&p, &dis) || !glyph_core::plugin_policy::known_function(&func) {
        let _ = reply.send(err("plugin function is disabled or unavailable"));
        return;
    }
    if let Some(perm) = plugin_host::permission_for(&func) {
        if !p.manifest.grants(perm) {
            let _ = reply.send(err(format!("{func} needs the \"{perm}\" permission")));
            return;
        }
    }
    // Skip rules may be set any time; they only act outside a Jam.
    if (func.starts_with("player.") && func != "player.state" && func != "player.skip" || func.starts_with("queue.") && func != "queue.get" || func == "library.play_playlist") && !control_allowed(core) {
        let _ = reply.send(err("plugin playback control is unavailable during a Jam"));
        return;
    }
    if !st.lock().budget.admit(&func) {
        let _ = reply.send(err("combined plugin call limit reached; try again later"));
        return;
    }
    // Several songs at once: answered here, not by the MCP tool.
    let many = func == "library.remove_from_playlist" && args.get("indexes").is_some();
    if let Some((_, tool)) = MCP_FUNCS.iter().find(|(f, _)| *f == func).filter(|_| !many) {
        // A tool may search (seconds): its own thread, the plugin loop goes on.
        let (core, tool, func) = (core.clone(), tool.to_string(), func.clone());
        crate::rt::spawn_blocking(move || {
            let answer = match MCP.get().and_then(|h| h(&core, &tool, &args)) {
                Some(v) => from_mcp(v),
                None => basic_player(&core, &func),
            };
            let _ = reply.send(answer);
        });
        return;
    }
    let _ = reply.send(other_call(core, st, &p, &func, &args));
}

/// Player functions without an MCP handler: the simple ones.
fn basic_player(core: &Arc<Core>, func: &str) -> Value {
    let status = core.player_state().map(|s| s.status);
    match func {
        "player.state" => {
            let cur = core.st().current.clone().map(|t| track_json(core, &t));
            let ps = core.player_state();
            let (shuffle, repeat) = {
                let s = core.st();
                (s.config.player.shuffle, s.config.player.repeat.clone())
            };
            ok(json!({
                "song": cur,
                "playing": status == Some(glyph_audio::Status::Playing),
                "position_s": ps.as_ref().map(|s| s.position.as_secs()),
                "duration_s": ps.as_ref().and_then(|s| s.duration).map(|d| d.as_secs()),
                "volume": ps.as_ref().map(|s| (s.volume * 100.0).round()),
                "shuffle": shuffle, "repeat": repeat,
            }))
        }
        "player.play" => {
            if status != Some(glyph_audio::Status::Playing) {
                core.toggle_play();
            }
            ok(Value::Null)
        }
        "player.pause" => {
            if status == Some(glyph_audio::Status::Playing) {
                core.toggle_play();
            }
            ok(Value::Null)
        }
        "player.toggle" => {
            core.toggle_play();
            ok(Value::Null)
        }
        "player.next" => {
            core.next(false);
            ok(Value::Null)
        }
        "player.previous" => {
            core.previous();
            ok(Value::Null)
        }
        _ => err(format!("{func} is not available yet")),
    }
}

fn other_call(core: &Arc<Core>, st: &Arc<PluginState>, p: &Installed, func: &str, args: &Value) -> Value {
    let id = &p.manifest.id;
    match func {
        "app.info" => ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "platform": std::env::consts::OS,
            "lang": core.st().config.resolved_language(),
            "theme": core.st().config.visuals.theme,
            "plugin": { "id": id, "version": p.manifest.version },
        })),
        "app.text" => match args["key"].as_str().filter(|k| !k.is_empty() && k.len() <= 100) {
            // The plugin's own texts first (its language, else English), then Glyph's.
            Some(k) => {
                let lang = core.st().config.resolved_language().to_string();
                let own = |l: &str| p.manifest.strings.get(l).and_then(|t| t.get(k)).cloned();
                ok(Value::String(own(&lang).or_else(|| own("en")).unwrap_or_else(|| crate::i18n::tr_in(&lang, k))))
            }
            None => err("app.text needs a key"),
        },
        "ui.toast" => {
            let text: String = args["text"].as_str().unwrap_or("").trim().chars().take(200).collect();
            if text.is_empty() {
                err("ui.toast needs a text")
            } else {
                // Named, so nobody mistakes a plugin's message for Glyph's.
                let kind = if args["error"].as_bool().unwrap_or(false) { "info" } else { "ok" };
                core.emit("toast", json!({ "text": format!("{}: {text}", p.manifest.name), "kind": kind }));
                ok(Value::Null)
            }
        }
        "ui.get" => match args["id"].as_str().and_then(|i| p.manifest.item(i)) {
            Some(item) if item.secret => {
                ok(json!({ "configured": st.lock().configured.contains(&(id.clone(), item.id.clone())) }))
            }
            Some(item) => ok(plugins::item_value(item, st.lock().values.get(id).unwrap_or(&Map::new()))),
            None => err("no settings item with this id"),
        },
        "ui.values" => {
            let rt = st.lock();
            let values = rt.values.get(id).cloned().unwrap_or_default();
            let all: Map<String, Value> = p
                .manifest
                .settings
                .iter()
                .flat_map(|s| s.items.iter())
                .filter(|i| !i.secret && !matches!(i.kind.as_str(), "button" | "note" | "link" | "progress"))
                .map(|i| (i.id.clone(), plugins::item_value(i, &values)))
                .collect();
            ok(Value::Object(all))
        }
        "ui.set" => match args["id"].as_str().and_then(|i| p.manifest.item(i)).filter(|i| !i.secret).and_then(|item| plugins::coerce_value(item, &args["value"]).map(|v| (item.id.clone(), v))) {
            Some((item, v)) => {
                match store_value(st, id, &item, v) {
                    Ok(()) => ok(Value::Null),
                    Err(e) => err(glyph_core::errors::classify(&e, glyph_errors::codes::GX_PLG_012)),
                }
            }
            None => err("no settings item with this id, or the value does not fit it"),
        },
        "ui.update" => match args["id"].as_str().filter(|i| p.manifest.item(i).is_some()) {
            Some(item) => {
                if p.manifest.item(item).is_some_and(|i| i.secret) {
                    return err("credential controls are managed by Glyph");
                }
                let mut patch = Map::new();
                if let Some(v) = args["value"].as_f64().filter(|v| v.is_finite()) {
                    patch.insert("value".into(), json!(v.clamp(0.0, 1.0)));
                }
                for k in ["label", "desc", "status"] {
                    if let Some(v) = args.get(k) {
                        patch.insert(k.into(), Value::String(v.as_str().unwrap_or("").chars().take(300).collect()));
                    }
                }
                for k in ["hidden", "disabled"] {
                    if let Some(v) = args[k].as_bool() {
                        patch.insert(k.into(), Value::Bool(v));
                    }
                }
                if let Some(opts) = args["options"].as_array() {
                    let opts: Vec<Value> = opts
                        .iter()
                        .filter_map(|o| {
                            let v = o["value"].as_str()?;
                            Some(json!({ "value": v.chars().take(60).collect::<String>(), "label": o["label"].as_str().unwrap_or(v).chars().take(60).collect::<String>() }))
                        })
                        .take(50)
                        .collect();
                    patch.insert("options".into(), Value::Array(opts));
                }
                let mut rt = st.lock();
                let entry = rt.patches.entry(id.clone()).or_default().entry(item.to_string()).or_default();
                for (k, v) in patch {
                    entry.insert(k, v);
                }
                ok(Value::Null)
            }
            None => err("no settings item with this id"),
        },
        "ui.open_url" => match args["url"].as_str().map(str::trim).filter(|u| u.len() <= 2000).and_then(|u| reqwest::Url::parse(u).ok()) {
            // Never opened by itself: the UI asks the user first, naming the plugin.
            Some(u) if u.scheme() == "https" && u.username().is_empty() && u.password().is_none() => {
                ui_event(core, json!({ "kind": "open_url", "url": u.as_str(), "plugin": id, "name": p.manifest.name }));
                ok(Value::Null)
            }
            _ => err("ui.open_url needs an https address"),
        },
        "ui.copy" => {
            let text: String = args["text"].as_str().unwrap_or("").chars().take(10_000).collect();
            if text.is_empty() {
                return err("ui.copy needs a text");
            }
            match crate::host::get().write_clipboard(&text) {
                Ok(()) => {
                    core.toast_vars("plugins.copied_toast", json!({ "name": p.manifest.name }), "ok");
                    ok(Value::Null)
                }
                Err(e) => err(format!("could not copy: {e}")),
            }
        }
        "ui.page" => {
            if p.manifest.page.is_none() {
                return err("ui.page needs a \"page\" in glyph-plugin.json");
            }
            match view_of(args, &|a| look_asset(p, a)) {
                Ok(view) => {
                    st.lock().views.insert(id.clone(), view.clone());
                    core.emit("plugin_view", json!({ "plugin": id, "view": view }));
                    ok(Value::Null)
                }
                Err(e) => err(e),
            }
        }
        "songs.info" => match refs_of(args, 500) {
            Ok(refs) => {
                let tracks: Vec<Option<glyph_protocol::Track>> = {
                    let rt = st.lock();
                    refs.iter().map(|r| rt.seen.get(r).cloned()).collect()
                };
                let cur = core.st().current.clone();
                let songs: Vec<Value> = refs.iter().zip(tracks).map(|(r, t)| {
                    let t = t.or_else(|| cur.clone().filter(|c| glyph_core::dedupe::track_key(c) == *r));
                    t.map(|t| track_json(core, &t)).unwrap_or(Value::Null)
                }).collect();
                if args.get("ref").is_some() { ok(songs.into_iter().next().unwrap_or(Value::Null)) } else { ok(json!({ "songs": songs })) }
            }
            Err(e) => err(format!("songs.info {e}")),
        },
        "songs.shown" => {
            let tracks: Vec<glyph_protocol::Track> = {
                let rt = st.lock();
                rt.shown.iter().filter_map(|r| rt.seen.get(r).cloned()).collect()
            };
            ok(json!({ "songs": tracks.iter().map(|t| track_json(core, t)).collect::<Vec<_>>() }))
        }
        "songs.mark" => {
            let refs = match refs_of(args, MAX_MARKS) {
                Ok(r) => r,
                Err(e) => return err(format!("songs.mark {e}")),
            };
            let deco = match args.get("deco") {
                None | Some(Value::Null) => None,
                Some(d) => match plugins::decor::check_deco(d, &|a| look_asset(p, a)) {
                    Ok(d) => Some(d),
                    Err(e) => return err(format!("songs.mark: {e}")),
                },
            };
            let mut rt = st.lock();
            let d = rt.decos.entry(id.clone()).or_default();
            match deco {
                Some(deco) => {
                    if d.marks.len() + refs.iter().filter(|r| !d.marks.contains_key(*r)).count() > MAX_MARKS {
                        return err(format!("songs.mark: at most {MAX_MARKS} marked songs (unmark some with deco: null)"));
                    }
                    for r in refs {
                        d.marks.insert(r, deco.clone());
                    }
                }
                None => {
                    for r in &refs {
                        d.marks.remove(r);
                    }
                }
            }
            rt.decos_dirty = true;
            ok(Value::Null)
        }
        "songs.rules" => {
            let rules = match args.get("rules") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(a)) if a.len() <= MAX_RULES => {
                    match a.iter().enumerate().map(|(i, r)| plugins::decor::check_rule(r, &|f| look_asset(p, f)).map_err(|e| format!("songs.rules[{i}]: {e}"))).collect::<Result<Vec<_>, _>>() {
                        Ok(r) => r,
                        Err(e) => return err(e),
                    }
                }
                Some(_) => return err(format!("songs.rules: rules must be a list of up to {MAX_RULES} (or null to clear them)")),
            };
            let mut rt = st.lock();
            rt.decos.entry(id.clone()).or_default().rules = rules;
            rt.decos_dirty = true;
            ok(Value::Null)
        }
        "songs.clear" => {
            let mut rt = st.lock();
            rt.decos.remove(id);
            rt.decos_dirty = true;
            ok(Value::Null)
        }
        "ui.status" => {
            if !p.manifest.page.as_ref().is_some_and(|pg| pg.topbar) {
                return err("ui.status needs \"page\": { \"topbar\": true } in glyph-plugin.json");
            }
            let v = args.get("status").unwrap_or(args);
            let blank = |k: &str| v.get(k).is_none_or(|x| x.is_null() || x.as_str().is_some_and(|s| s.trim().is_empty()));
            let status = if v.is_null() || (blank("text") && blank("icon")) {
                None
            } else {
                let o = match v.as_object() {
                    Some(o) => o,
                    None => return err("ui.status takes { text, icon, color, tip } (or null to clear it)"),
                };
                if let Some(k) = o.keys().find(|k| !matches!(k.as_str(), "text" | "icon" | "color" | "tip" | "status")) {
                    return err(format!("ui.status: unknown \"{k}\" (text, icon, color, tip)"));
                }
                // Checked like a song tag: short text, an icon name, a colour.
                let chip = json!({ "text": o.get("text"), "icon": o.get("icon"), "color": o.get("color") });
                let chip = match plugins::decor::check_deco(&json!({ "tag": chip }), &|_| None) {
                    Ok(d) => d["tag"].clone(),
                    Err(e) => return err(format!("ui.status: {}", e.trim_start_matches("tag"))),
                };
                let mut c = chip.as_object().cloned().unwrap_or_default();
                c.insert("tip".into(), json!(clip(o.get("tip").unwrap_or(&Value::Null), 200)));
                Some(Value::Object(c))
            };
            let mut rt = st.lock();
            match &status {
                Some(v) => {
                    rt.status.insert(id.clone(), v.clone());
                }
                None => {
                    rt.status.remove(id);
                }
            }
            drop(rt);
            core.emit("plugin_status", json!({ "plugin": id, "status": status }));
            ok(Value::Null)
        }
        "ui.open_page" => {
            if p.manifest.page.is_some() {
                ui_event(core, json!({ "kind": "view", "id": id }));
                ok(Value::Null)
            } else {
                err("ui.open_page needs a \"page\" in glyph-plugin.json")
            }
        }
        "player.skip" => match SkipRules::parse(args.get("rules").unwrap_or(&Value::Null)) {
            Ok(Some(r)) => {
                st.lock().skip.insert(id.clone(), r);
                ok(Value::Null)
            }
            Ok(None) => {
                st.lock().skip.remove(id);
                ok(Value::Null)
            }
            Err(e) => err(e),
        },
        "library.move_in_playlist" | "library.sort_playlist" | "library.dedupe_playlist" | "library.remove_from_playlist" => playlist_tool(core, func, args),
        "ui.open" => {
            if !disabled(core).contains(id) && p.manifest.has_own_page() {
                ui_event(core, json!({ "kind": "page", "id": id }));
                ok(Value::Null)
            } else {
                err("the plugin has no settings page")
            }
        }
        "ui.search" => {
            let filter = args["filter"].as_str().unwrap_or("all");
            if !matches!(filter, "all" | "tracks" | "albums" | "artists") {
                return err("ui.search: filter must be all, tracks, albums or artists");
            }
            // run: false only fills the search field (and picks the filter).
            let run = args["run"].as_bool().unwrap_or(true);
            match args["query"].as_str().map(str::trim).filter(|q| !q.is_empty() && q.len() <= 200) {
                Some(q) => {
                    ui_event(core, json!({ "kind": "search", "query": q, "filter": filter, "run": run }));
                    ok(Value::Null)
                }
                None => err("ui.search needs a query"),
            }
        }
        "ui.slot" => {
            let Some(slot) = args["id"].as_str().and_then(|s| p.manifest.slots.iter().find(|x| x.id == s)) else {
                return err("ui.slot needs the id of one of the plugin's \"slots\" in glyph-plugin.json");
            };
            let html = match args.get("html") {
                None | Some(Value::Null) => None,
                Some(Value::String(h)) if h.trim().is_empty() => None,
                Some(Value::String(h)) => match plugins::check_slot_html(h) {
                    Ok(()) => Some(h.clone()),
                    Err(e) => return err(format!("ui.slot: {e}")),
                },
                Some(_) => return err("ui.slot: html must be a text (or null to empty the slot)"),
            };
            {
                let key = (id.clone(), slot.id.clone());
                let mut rt = st.lock();
                match &html {
                    Some(h) => rt.slots.insert(key, h.clone()),
                    None => rt.slots.remove(&key),
                };
            }
            core.emit("plugin_slot", json!({ "plugin": id, "id": slot.id, "html": html }));
            ok(Value::Null)
        }
        "ui.navigate" => {
            let to = args["to"].as_str().unwrap_or("");
            if !NAV_PAGES.contains(&to) {
                return err(format!("ui.navigate: to must be one of {}", NAV_PAGES.join(", ")));
            }
            if to == "playlist" {
                let pid = args["id"].as_str().unwrap_or("");
                if core.st().library.playlist(pid).is_none() {
                    return err("ui.navigate: no own playlist with this id");
                }
                ui_event(core, json!({ "kind": "navigate", "to": to, "id": pid }));
            } else {
                ui_event(core, json!({ "kind": "navigate", "to": to }));
            }
            ok(Value::Null)
        }
        "queue.play_next" => match tracks_of(core, st, args, 100) {
            Ok(tracks) => {
                let n = tracks.len();
                core.queue_add(tracks, true);
                ok(json!({ "added": n }))
            }
            Err(e) => err(format!("queue.play_next: {e}")),
        },
        "player.radio" => {
            if let Some(a) = args["artist"].as_str().map(str::trim).filter(|a| !a.is_empty() && a.len() <= 200) {
                crate::discover::artist_radio(core, a.to_string(), None);
            } else if let Some(pid) = args["playlist"].as_str() {
                if core.st().library.playlist(pid).is_none() {
                    return err("player.radio: no own playlist with this id");
                }
                crate::discover::start_list_radio(core, &glyph_core::ListKey::Playlist { id: pid.to_string() });
            } else {
                match tracks_of(core, st, args, 1) {
                    Ok(t) => {
                        let t = t.into_iter().next().expect("one song");
                        let title = t.title.clone();
                        crate::discover::song_radio(core, t, title);
                    }
                    Err(e) => return err(format!("player.radio: {e}")),
                }
            }
            ok(Value::Null)
        }
        "library.download" => {
            let tracks = if let Some(pid) = args["playlist"].as_str() {
                match core.st().library.playlist(pid) {
                    Some(pl) => pl.tracks.clone(),
                    None => return err("library.download: no own playlist with this id"),
                }
            } else {
                match tracks_of(core, st, args, 500) {
                    Ok(t) => t,
                    Err(e) => return err(format!("library.download: {e}")),
                }
            };
            let b = core.backend();
            let todo: Vec<_> = tracks.into_iter().filter(|t| !b.as_ref().is_some_and(|b| b.is_downloaded(t))).collect();
            let n = todo.len();
            if n > 0 {
                crate::storage::download_tracks(core, todo, false);
            }
            ok(json!({ "started": n }))
        }
        "ui.open_artist" => match args["name"].as_str().map(str::trim).filter(|n| !n.is_empty() && n.len() <= 200) {
            Some(n) => {
                ui_event(core, json!({ "kind": "artist", "name": n }));
                ok(Value::Null)
            }
            None => err("ui.open_artist needs a name"),
        },
        "lyrics.publish" => {
            let cur = core.st().current.clone();
            match cur.filter(|t| args["ref"].as_str() == Some(glyph_core::dedupe::track_key(t).as_str())) {
                Some(t) => match plugin_lyrics_parse(id, &p.manifest.name, args) {
                    Ok(l) => {
                        let key = ui_key(&t);
                        st.lock().lyrics.insert(id.clone(), (key.clone(), l.clone()));
                        let off = core.st().library.lyrics_offset(&t);
                        core.emit("plugin_lyrics", json!({ "key": key, "lyrics": crate::dto::lyrics(&l, off) }));
                        ok(Value::Null)
                    }
                    Err(e) => err(e),
                },
                None => err("lyrics belong to a different song"),
            }
        }
        "audio.spectrum" => {
            let bands = core.player.as_ref().map(|p| p.spectrum().to_vec()).unwrap_or_else(|| vec![0.0; glyph_audio::SPECTRUM_BANDS]);
            let playing = core.player_state().is_some_and(|s| s.status == glyph_audio::Status::Playing);
            ok(json!({ "bands": bands, "playing": playing }))
        }
        "audio.equalizer" => {
            let s = core.st();
            ok(json!({ "enabled": s.config.audio.eq_enabled, "gains": s.config.audio.eq_gains }))
        }
        "audio.set_equalizer" => {
            let gains = args["gains"]
                .as_array()
                .filter(|v| v.len() == 10)
                .and_then(|v| v.iter().map(|x| x.as_f64().filter(|x| x.is_finite() && (-12.0..=12.0).contains(x)).map(|x| x as f32)).collect::<Option<Vec<_>>>())
                .and_then(|v| <[f32; 10]>::try_from(v).ok());
            match (gains, args["enabled"].as_bool()) {
                (Some(gains), Some(enabled)) => {
                    {
                        let mut s = core.st();
                        s.config.audio.eq_enabled = enabled;
                        s.config.audio.eq_preset = "custom".into();
                        s.config.audio.eq_gains = gains.to_vec();
                    }
                    if let Some(pl) = &core.player {
                        pl.set_equalizer(enabled, gains);
                    }
                    core.config_changed();
                    ok(Value::Null)
                }
                _ => err("expected enabled and ten finite gains between -12 and 12 dB"),
            }
        }
        "queue.remove" | "queue.move" => {
            if crate::jam::jam_active() {
                return err("plugins cannot edit a Jam queue");
            }
            let n = core.st().queue.upcoming().len() as u64;
            match (args["index"].as_u64(), args["from"].as_u64(), args["to"].as_u64()) {
                (Some(i), _, _) if func == "queue.remove" && i < n => {
                    core.queue_remove(i as usize);
                    ok(Value::Null)
                }
                (_, Some(a), Some(b)) if func == "queue.move" && a < n && b < n => {
                    core.queue_move(a as usize, b as usize);
                    ok(Value::Null)
                }
                _ => err("queue index is out of bounds"),
            }
        }
        "settings.get" => {
            let all = glyph_core::settings_share::sections(&core.st().config);
            match args["section"].as_str() {
                Some(s) => all.get(s).cloned().map(ok).unwrap_or_else(|| err(format!("no settings section {s}"))),
                None => ok(Value::Object(all)),
            }
        }
        "settings.set" => {
            let (Some(section), Some(value)) = (args["section"].as_str(), args.get("value")) else {
                return err("settings.set needs a section and a value");
            };
            if !matches!(section, "general" | "visuals" | "audio" | "playback" | "player" | "lists" | "eq_presets") {
                return err("plugins cannot change server, provider, integration, privacy or update policy");
            }
            let mut cfg = core.st().config.clone();
            let all = glyph_core::settings_share::sections(&cfg);
            let Some(cur) = all.get(section) else { return err(format!("no settings section {section}")) };
            let merged = merge(cur, value);
            let mut one = Map::new();
            one.insert(section.to_string(), merged);
            let r = glyph_core::settings_share::apply_sections(&mut cfg, one);
            if r.changed {
                crate::settings::apply_to_player(core, &cfg);
                let (shuffle, repeat) = (cfg.player.shuffle, cfg.player.repeat.clone());
                let before = {
                    let s = core.st();
                    (s.config.player.shuffle, s.config.player.repeat.clone())
                };
                core.st().config = cfg;
                if before.0 != shuffle {
                    core.set_shuffle(shuffle);
                }
                if before.1 != repeat {
                    core.set_repeat(&repeat);
                }
                core.config_changed();
            }
            ok(json!({ "changed": r.changed }))
        }
        other => err(format!("unknown function {other}")),
    }
}

// ---- plugin pages, commands and menus ----

/// Most rows a plugin page shows, and buttons per row.
const MAX_VIEW_ROWS: usize = 500;
const MAX_ROW_ACTIONS: usize = 4;

fn clip(v: &Value, max: usize) -> String {
    v.as_str().unwrap_or("").trim().chars().take(max).collect()
}

/// What a plugin page shows, from `ui.page`: an optional title and text,
/// rows (title, second line, a value on the right, buttons) and a text for
/// when there are none, all plain text; and `html` for free content,
/// rewritten into safe tags (`plugins::decor::sanitize_page_html`).
fn view_of(args: &Value, asset: &dyn Fn(&str) -> Option<String>) -> Result<Value, String> {
    let rows = match args.get("rows") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err("rows must be a list".into()),
    };
    if rows.len() > MAX_VIEW_ROWS {
        return Err(format!("a page shows at most {MAX_VIEW_ROWS} rows"));
    }
    let mut out = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let o = r.as_object().ok_or("each row is an object with at least a title")?;
        let title = clip(&r["title"], 120);
        if title.is_empty() {
            return Err(format!("row {i} needs a title"));
        }
        let rid = match o.get("id") {
            Some(v) => clip(v, 60),
            None => i.to_string(),
        };
        let actions: Vec<Value> = r["actions"]
            .as_array()
            .map(|a| a.iter().take(MAX_ROW_ACTIONS).filter_map(|b| {
                let label = clip(&b["label"], 30);
                let id = clip(&b["id"], 40);
                (!label.is_empty() && !id.is_empty()).then(|| json!({ "id": id, "label": label }))
            }).collect())
            .unwrap_or_default();
        out.push(json!({
            "id": rid, "title": title, "subtitle": clip(&r["subtitle"], 200), "value": clip(&r["value"], 40),
            "song": r.get("song").filter(|s| s.is_object()).map(|s| json!({ "title": clip(&s["title"], 200), "artist": clip(&s["artist"], 200) })),
            "actions": actions,
        }));
    }
    // Free content of the page: HTML rewritten into safe tags (plugins/decor.rs).
    let html = match args.get("html") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(h)) => plugins::decor::sanitize_page_html(h, asset).map_err(|e| format!("html: {e}"))?,
        Some(_) => return Err("html must be a text".into()),
    };
    Ok(json!({ "title": clip(&args["title"], 60), "text": clip(&args["text"], 500), "empty": clip(&args["empty"], 200), "rows": out, "html": html }))
}

/// Running, enabled plugins, in the user's order.
fn running_with<'a>(rt: &'a Rt, dis: &'a [String]) -> impl Iterator<Item = &'a Installed> + 'a {
    rt.installed.iter().filter(move |p| rt.running.contains_key(&p.manifest.id) && !dis.contains(&p.manifest.id))
}

/// Menu entries, commands and pages of running plugins, for the UI.
fn extras_json(rt: &Rt, dis: &[String], lang: &str) -> Value {
    let mut menus = Vec::new();
    let mut commands = Vec::new();
    let mut views = Vec::new();
    let mut slots = Vec::new();
    for p in running_with(rt, dis) {
        let m = &p.manifest;
        for e in &m.menus {
            menus.push(json!({ "plugin": m.id, "plugin_name": m.name, "id": e.id, "label": e.label.get(lang), "menu": e.menu }));
        }
        for c in &m.commands {
            commands.push(json!({
                "plugin": m.id, "plugin_name": m.name, "id": c.id, "label": c.label.get(lang),
                "shortcut": plugins::parse_shortcut(&c.shortcut),
            }));
        }
        if let Some(page) = &m.page {
            views.push(json!({
                "id": m.id, "title": page.title.get(lang), "topbar": page.topbar,
                "icon": (!page.icon.is_empty()).then(|| page.icon.clone()),
                "status": rt.status.get(&m.id),
            }));
        }
        for s in &m.slots {
            slots.push(json!({
                "plugin": m.id, "plugin_name": m.name, "id": s.id, "place": s.place,
                "title": s.title.get(lang), "max_height": plugins::slot_max_height(&s.place),
                "html": rt.slots.get(&(m.id.clone(), s.id.clone())),
            }));
        }
    }
    json!({ "menus": menus, "commands": commands, "views": views, "slots": slots })
}

fn running_plugin(st: &PluginState, plugin: &str) -> Option<Installed> {
    let rt = st.lock();
    rt.running.contains_key(plugin).then(|| rt.installed.iter().find(|p| p.manifest.id == plugin).cloned()).flatten()
}

/// The user picked a plugin's menu entry. `target` is what the menu is
/// for: `{ "song": Track }`, `{ "playlist": { id, name } }`,
/// `{ "artist": name }` or `{ "album": { title, artist } }`.
pub fn plugin_menu(core: C<'_>, plugin: String, id: String, target: Value) -> Res {
    let st = need_plugins(core)?;
    let p = running_plugin(&st, &plugin).ok_or("the plugin is not running")?;
    let entry = p.manifest.menus.iter().find(|e| e.id == id).ok_or("no such menu entry")?;
    let mut event = json!({ "type": "menu", "id": id, "menu": entry.menu });
    match entry.menu.as_str() {
        "song" => {
            let t: glyph_protocol::Track = serde_json::from_value(target["song"].clone()).map_err(|_| "the menu is not for a song")?;
            event["song"] = track_json(core, &t);
        }
        "playlist" => event["playlist"] = json!({ "id": clip(&target["playlist"]["id"], 100), "name": clip(&target["playlist"]["name"], 200) }),
        "artist" => event["artist"] = json!({ "name": clip(&target["artist"], 200) }),
        "album" => event["album"] = json!({ "title": clip(&target["album"]["title"], 200), "artist": clip(&target["album"]["artist"], 200) }),
        _ => return Err("unknown menu".into()),
    }
    send(&st.lock(), &plugin, event);
    Ok(())
}

/// The user ran a plugin's command (quick search or its shortcut).
pub fn plugin_command(core: C<'_>, plugin: String, id: String) -> Res {
    let st = need_plugins(core)?;
    let p = running_plugin(&st, &plugin).ok_or("the plugin is not running")?;
    if !p.manifest.commands.iter().any(|c| c.id == id) {
        return Err("no such command".into());
    }
    send(&st.lock(), &plugin, json!({ "type": "command", "id": id }));
    Ok(())
}

/// A plugin page was opened: what it shows now (the plugin gets `page`
/// with `action: "open"` and may update it).
pub fn plugin_view(core: C<'_>, plugin: String) -> Res<Value> {
    let st = need_plugins(core)?;
    let p = running_plugin(&st, &plugin).ok_or("the plugin is not running")?;
    let page = p.manifest.page.as_ref().ok_or("the plugin has no page")?;
    let lang = core.st().config.resolved_language();
    let rt = st.lock();
    send(&rt, &plugin, json!({ "type": "page", "action": "open" }));
    Ok(json!({
        "plugin": plugin, "name": p.manifest.name, "title": page.title.get(&lang),
        "view": rt.views.get(&plugin).cloned().unwrap_or(Value::Null),
    }))
}

/// A press in a plugin's slot (an element with `data-action`, see
/// `plugins::slots`): the plugin gets a `slot` event with the action, the
/// pressed element's `data-value` and the values of the slot's named fields.
pub fn plugin_slot_action(core: C<'_>, plugin: String, slot: String, action: String, value: Option<String>, values: Option<Value>) -> Res {
    let st = need_plugins(core)?;
    let p = running_plugin(&st, &plugin).ok_or("the plugin is not running")?;
    if !p.manifest.slots.iter().any(|s| s.id == slot) {
        return Err("no such slot".into());
    }
    let action = clip(&json!(action), 40);
    if action.is_empty() {
        return Err("the press has no action".into());
    }
    send(&st.lock(), &plugin, json!({
        "type": "slot", "id": slot, "action": action,
        "value": clip(&json!(value.unwrap_or_default()), 500),
        "values": slot_values(values.as_ref()),
    }));
    Ok(())
}

/// The named fields of a slot as the plugin gets them: up to 50, names of
/// 40 characters, texts of 500, or true/false.
fn slot_values(v: Option<&Value>) -> Value {
    let Some(o) = v.and_then(Value::as_object) else { return json!({}) };
    let out: Map<String, Value> = o
        .iter()
        .filter(|(k, _)| !k.is_empty() && k.chars().count() <= 40)
        .filter_map(|(k, v)| match v {
            Value::Bool(b) => Some((k.clone(), Value::Bool(*b))),
            Value::String(_) | Value::Number(_) => Some((k.clone(), Value::String(clip(&json!(v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())), 500)))),
            _ => None,
        })
        .take(50)
        .collect();
    Value::Object(out)
}

/// The songs a call names (`ref` or `refs`, songs plugins saw), or the
/// playing song when it names none.
fn tracks_of(core: &Core, st: &PluginState, args: &Value, max: usize) -> Result<Vec<glyph_protocol::Track>, String> {
    let cur = core.st().current.clone();
    if args.get("ref").is_none() && args.get("refs").is_none() {
        return cur.map(|t| vec![t]).ok_or_else(|| "no song is playing (or give a \"ref\")".into());
    }
    let refs = refs_of(args, max)?;
    let rt = st.lock();
    refs.iter()
        .map(|r| {
            rt.seen.get(r).cloned().or_else(|| cur.clone().filter(|c| glyph_core::dedupe::track_key(c) == *r))
                .ok_or_else(|| format!("unknown song {r} (use a ref from player.state, songs or events)"))
        })
        .collect()
}

/// Pages `ui.navigate` can open.
const NAV_PAGES: &[&str] = &["home", "search", "library", "now_playing", "queue", "lyrics", "stats", "releases", "liked", "recent", "downloads", "playlist"];

/// A button on a plugin page was pressed (`row`: the row's id).
pub fn plugin_view_action(core: C<'_>, plugin: String, row: String, action: String) -> Res {
    let st = need_plugins(core)?;
    running_plugin(&st, &plugin).ok_or("the plugin is not running")?;
    send(&st.lock(), &plugin, json!({ "type": "page", "action": clip(&json!(action), 40), "row": clip(&json!(row), 60) }));
    Ok(())
}

// ---- playlist tools ----

/// `library.move_in_playlist`, `sort_playlist`, `dedupe_playlist` and
/// `remove_from_playlist` with several `indexes`: the user's own playlists only.
fn playlist_tool(core: &Arc<Core>, func: &str, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("").to_string();
    let answer = {
        let mut st = core.st();
        let lib = &mut st.library;
        let Some(n) = lib.playlist(&id).map(|p| p.tracks.len()) else {
            return err("no playlist with this id (liked and recent songs can't be changed this way)");
        };
        match func {
            "library.move_in_playlist" => match (args["from"].as_u64(), args["to"].as_u64()) {
                (Some(a), Some(b)) if (a as usize) < n && (b as usize) < n => {
                    lib.move_in_playlist(&id, a as usize, b as usize);
                    ok(Value::Null)
                }
                _ => err("from and to must be song positions in the playlist (from 0)"),
            },
            "library.remove_from_playlist" => {
                let Some(list) = args["indexes"].as_array() else { return err("indexes must be a list of positions") };
                let mut idx: Vec<usize> = list.iter().filter_map(Value::as_u64).map(|i| i as usize).filter(|i| *i < n).collect();
                idx.sort_unstable();
                idx.dedup();
                for i in idx.iter().rev() {
                    lib.remove_from_playlist(&id, *i);
                }
                ok(json!({ "removed": idx.len() }))
            }
            "library.dedupe_playlist" => {
                let tracks = lib.playlist(&id).map(|p| p.tracks.clone()).unwrap_or_default();
                let mut seen = HashSet::new();
                let doubles: Vec<usize> = tracks.iter().enumerate().filter(|(_, t)| !seen.insert(glyph_core::dedupe::track_key(t))).map(|(i, _)| i).collect();
                for i in doubles.iter().rev() {
                    lib.remove_from_playlist(&id, *i);
                }
                ok(json!({ "removed": doubles.len() }))
            }
            "library.sort_playlist" => {
                let by = args["by"].as_str().unwrap_or("title");
                let desc = args["desc"].as_bool().unwrap_or(false);
                let Some(p) = lib.playlist_mut(&id) else { return err("no playlist with this id") };
                let added = p.track_added_at.clone();
                let text = |s: &str| s.trim().to_lowercase();
                match by {
                    "title" => p.tracks.sort_by_key(|t| text(&t.title)),
                    "artist" => p.tracks.sort_by_key(|t| (text(&t.artist), text(&t.title))),
                    "album" => p.tracks.sort_by_key(|t| (text(t.album.as_deref().unwrap_or("")), text(&t.title))),
                    "duration" => p.tracks.sort_by_key(|t| t.duration_ms.unwrap_or(0)),
                    "added" => p.tracks.sort_by_key(|t| added.get(&glyph_core::sync::track_id(t)).copied().unwrap_or(0)),
                    _ => return err("by must be title, artist, album, duration or added"),
                }
                if desc {
                    p.tracks.reverse();
                }
                ok(Value::Null)
            }
            _ => err("unknown playlist tool"),
        }
    };
    if answer.get("ok").is_some() {
        core.library_changed();
    }
    answer
}

#[cfg(test)]
mod plugin_extra_tests {
    use super::*;

    #[test]
    fn synced_own_plugins_verify_blob_identity_and_code() {
        let bytes = b"plugin archive";
        let digest = sha256_hex(bytes);
        assert!(synced_own_blob_matches(&digest, bytes));
        assert!(!synced_own_blob_matches(&"0".repeat(64), bytes));

        assert_eq!(synced_own_desired_on("notes", "notes", true, true), Some(false));
        assert_eq!(synced_own_desired_on("theme", "theme", false, true), Some(true));
        assert_eq!(synced_own_desired_on("theme", "theme", false, false), Some(false));
        assert_eq!(synced_own_desired_on("expected", "other", false, true), None);
    }

    fn track(title: &str, artist: &str, secs: u64, explicit: bool) -> glyph_protocol::Track {
        glyph_protocol::Track {
            id: title.into(),
            source: glyph_protocol::ProviderId::Deezer,
            title: title.into(),
            artist: artist.into(),
            album: None,
            duration_ms: Some(secs * 1000),
            cover_url: None,
            isrc: None,
            permalink: None,
            external_ids: Default::default(),
            explicit, explicit_rating: None,
            popularity: None,
        }
    }

    #[test]
    fn skip_rules_match_artists_words_length_and_explicit() {
        let r = SkipRules::parse(&json!({ "artists": ["Nickelback"], "words": ["live"], "min_s": 60, "explicit": true })).unwrap().unwrap();
        assert_eq!(r.matches(&track("Photograph", "Nickelback", 200, false)), Some("artist"));
        assert_eq!(r.matches(&track("Song", "Someone, nickelback", 200, false)), Some("artist"));
        assert_eq!(r.matches(&track("Song (Live at Wembley)", "Band", 200, false)), Some("word"));
        assert_eq!(r.matches(&track("Intro", "Band", 30, false)), Some("length"));
        assert_eq!(r.matches(&track("Song", "Band", 200, true)), Some("explicit"));
        assert_eq!(r.matches(&track("Song", "Band", 200, false)), None);
        assert_eq!(SkipRules::parse(&Value::Null), Ok(None));
        assert_eq!(SkipRules::parse(&json!({})), Ok(None));
        assert!(SkipRules::parse(&json!({ "genre": ["x"] })).is_err());
    }

    #[test]
    fn pages_are_plain_and_bounded() {
        let v = view_of(&json!({ "title": "Mine", "rows": [
            { "id": "a", "title": "First", "subtitle": "x", "actions": [{ "id": "play", "label": "Play" }, { "id": "", "label": "no id" }] },
            { "title": "Second" },
        ] }), &|_| None).unwrap();
        assert_eq!(v["rows"][0]["actions"].as_array().unwrap().len(), 1);
        assert_eq!(v["rows"][1]["id"], "1");
        assert!(view_of(&json!({ "rows": [{ "subtitle": "no title" }] }), &|_| None).is_err());
        assert!(view_of(&json!({ "rows": "nope" }), &|_| None).is_err());
        let h = view_of(&json!({ "html": "<h2>Now</h2><button data-action=\"refresh\">Refresh</button>" }), &|_| None).unwrap();
        assert!(h["html"].as_str().unwrap().contains("data-action=\"refresh\""));
        assert!(view_of(&json!({ "html": "<script>x</script>" }), &|_| None).is_err());
        let many: Vec<Value> = (0..=MAX_VIEW_ROWS).map(|i| json!({ "title": i.to_string() })).collect();
        assert!(view_of(&json!({ "rows": many }), &|_| None).is_err());
    }
}

//! What a car's screen shows of Glyph (Android Auto).
//!
//! The car draws the page itself; it asks for what is on it. Both of the
//! phone's car surfaces ask here (Java: `CarLibrary` for the media browser,
//! `CarScreens` for the templates), so they show the same as the phone app:
//! Home with its shelves, the library, a list with its songs, search and the
//! queue.
//!
//! An entry's id is a [`Node`] as JSON. It says where the entry comes from,
//! never where it stands: a list that changed meanwhile still plays the song
//! that was tapped.

use crate::controller::{Core, PlayFrom};
use glyph_core::library::{ListKey, SearchItem};
use glyph_protocol::{ProviderId, Track};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Songs per shelf on Home: two rows, the first shelves one, so the mixes are
/// in sight without scrolling.
const SHELF: usize = 8;
const ROW: usize = 4;
/// Songs per list (a car shows far fewer at once).
const MAX_SONGS: usize = 300;
const MAX_QUEUE: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
enum Node {
    Home,
    Library,
    Liked,
    Recent,
    Downloads,
    Recs,
    Trending,
    Playlist { id: String },
    Album { title: String, artist: String },
    Mix { id: String },
    Search { q: String },
    /// What was searched for lately: the search page before a search.
    Searches,
    /// A whole list, from the top or shuffled.
    All { list: Box<Node>, shuffle: bool },
    Song { list: Box<Node>, src: ProviderId, id: String },
}

/// Songs of lists that take a request (albums, searches), newest last.
static FETCHED: Mutex<VecDeque<(String, Vec<Track>)>> = Mutex::new(VecDeque::new());
const MAX_FETCHED: usize = 12;

fn fetched(key: &str) -> Option<Vec<Track>> {
    let kept = FETCHED.lock().unwrap_or_else(|e| e.into_inner());
    kept.iter().find(|(k, _)| k == key).map(|(_, t)| t.clone())
}

fn keep(key: String, tracks: &[Track]) {
    if tracks.is_empty() {
        return;
    }
    let mut kept = FETCHED.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|(k, _)| *k != key);
    kept.push_back((key, tracks.to_vec()));
    while kept.len() > MAX_FETCHED {
        kept.pop_front();
    }
}

/// What a voice request came to when nothing plays now. The phone shows it as
/// a toast; a car asks for it, as nobody looks at the phone there.
static NOTICE: Mutex<Option<(Instant, String)>> = Mutex::new(None);

fn no_internet() -> bool {
    crate::storage::is_offline() || glyph_core::outage::current().is_some_and(|o| o.kind == glyph_core::outage::Kind::NoInternet)
}

/// `text`, or that there is no connection when that is why.
pub(crate) fn notice(core: &Core, text: String) {
    let text = if no_internet() { crate::i18n::tr(core, "toast.no_internet") } else { text };
    *NOTICE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), text));
}

fn take_notice() -> Option<String> {
    let kept = NOTICE.lock().unwrap_or_else(|e| e.into_inner()).take();
    kept.filter(|(at, _)| at.elapsed() < Duration::from_secs(20)).map(|(_, text)| text)
}

fn id_of(n: &Node) -> String {
    serde_json::to_string(n).unwrap_or_default()
}

/// One request of the car. `browse` and `art` take an entry's id, `search`
/// the words, `queue` nothing, `jump` a place in the queue and the song the
/// car shows there (its list can be older than the queue).
pub async fn call(core: &Arc<Core>, cmd: &str, arg: &str) -> Value {
    let node = || serde_json::from_str::<Node>(arg).ok();
    match cmd {
        "browse" => match node() {
            Some(n) => browse(core, n).await,
            None => Value::Null,
        },
        "search" => browse(core, Node::Search { q: arg.trim().to_string() }).await,
        "art" => match node() {
            Some(n) => art(core, n).await,
            None => Value::Null,
        },
        "play" => {
            if let Some(n) = node() {
                play(core, n).await;
            }
            Value::Null
        }
        "queue" => queue(core),
        "notice" => json!({ "text": take_notice() }),
        "jump" => {
            let (place, song) = arg.split_once(' ').unwrap_or((arg, ""));
            let place = place.parse::<usize>().ok().and_then(|i| {
                let st = core.st();
                let is_song = |t: &Track| song.is_empty() || queue_key(t) == song;
                if st.queue.upcoming_iter().nth(i).is_some_and(is_song) { Some(i) } else { st.queue.upcoming_iter().position(is_song) }
            });
            if let Some(i) = place {
                core.queue_jump_upcoming(i);
            }
            Value::Null
        }
        "labels" => {
            let t = |k| crate::i18n::tr(core, k);
            // Without an account most songs need the app's own page (the YouTube player).
            let guest = !core.backend().is_some_and(|b| b.account().is_some());
            let failed = if guest { t("car.sign_in") } else { t("toast.resolve_error").replace("{e}", "") };
            json!({
                "failed": failed.trim_end_matches([' ', '\u{a0}', ':']),
                "home": t("nav.home"), "library": t("nav.library"), "search": t("nav.search"),
                "queue": t("queue.title"), "shuffle": t("ctx.shuffle"),
            })
        }
        _ => Value::Null,
    }
}

/// After a cold start (the car woke Glyph) the backend may still be coming.
async fn backend(core: &Core) -> bool {
    let until = Instant::now() + Duration::from_secs(12);
    while core.backend().is_none() {
        if Instant::now() > until {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    true
}

fn n_songs(core: &Core, n: usize) -> String {
    if n == 0 { String::new() } else { crate::i18n::tr(core, "common.n_songs").replace("{n}", &n.to_string()) }
}

/// Changes with the pictures, so the car asks again for a cover that changed.
fn version(parts: impl Hash) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    parts.hash(&mut h);
    format!("{:x}", h.finish())
}

fn covers_key(tracks: &[Track]) -> Vec<(&str, Option<&str>)> {
    tracks.iter().take(8).map(|t| (t.id.as_str(), t.cover_url.as_deref())).collect()
}

fn list_item(n: Node, title: &str, sub: String, group: &str, v: String) -> Value {
    json!({ "id": id_of(&n), "kind": "list", "title": title, "sub": sub, "group": group, "v": v })
}

fn song_items(list: &Node, tracks: &[Track], max: usize, group: &str) -> Vec<Value> {
    tracks
        .iter()
        .take(max)
        .map(|t| {
            let n = Node::Song { list: Box::new(list.clone()), src: t.source, id: t.id.clone() };
            json!({ "id": id_of(&n), "kind": "song", "title": t.title, "sub": t.artist, "group": group, "v": version(&t.cover_url) })
        })
        .collect()
}

async fn browse(core: &Arc<Core>, n: Node) -> Value {
    match n {
        Node::Home => home(core).await,
        Node::Library => library(core).await,
        Node::Searches => searches(core),
        Node::Song { .. } | Node::All { .. } => Value::Null,
        list => {
            let (tracks, title) = songs(core, &list).await;
            let mut items = Vec::new();
            let search = matches!(list, Node::Search { .. });
            // The two buttons above a list in the app.
            if tracks.len() > 1 && !search {
                for (shuffle, key) in [(false, "common.play"), (true, "ctx.shuffle")] {
                    let id = id_of(&Node::All { list: Box::new(list.clone()), shuffle });
                    let kind = if shuffle { "shuffle" } else { "play" };
                    items.push(json!({ "id": id, "kind": kind, "title": crate::i18n::tr(core, key), "sub": "", "group": "", "v": "1" }));
                }
            }
            items.extend(song_items(&list, &tracks, MAX_SONGS, ""));
            let empty = if no_internet() { "toast.no_internet" } else if search { "search.none.title" } else { "add.empty" };
            json!({ "title": title, "sub": n_songs(core, tracks.len()), "empty": crate::i18n::tr(core, empty), "items": items })
        }
    }
}

async fn home(core: &Arc<Core>) -> Value {
    let ready = backend(core).await;
    let nothing = {
        let st = core.st();
        st.feeds.mixes.is_empty() && st.feeds.recs.is_empty() && st.feeds.trending.is_empty()
    };
    if ready && nothing {
        // Shows what is there if the feeds take long; they keep loading.
        let loading = core.clone();
        let feeds = crate::rt::spawn(async move {
            let _ = crate::commands::home(&loading).await;
        });
        let _ = tokio::time::timeout(Duration::from_secs(9), feeds).await;
    }
    let t = |k| crate::i18n::tr(core, k);
    let (recent_t, releases_t, mixes_t, recs_t, trending_t) =
        (t("home.recent"), t("home.new_releases"), t("taste.home.mixes"), t("home.recs"), t("home.trending"));
    let empty = t(if no_internet() { "toast.no_internet" } else { "home.empty.title" });
    let st = core.st();
    let mut items = Vec::new();
    // The order of the app's Home.
    let recent: Vec<Track> = st.library.recent_tracks().take(ROW).cloned().collect();
    items.extend(song_items(&Node::Recent, &recent, SHELF, &recent_t));
    for r in st.feeds.new_releases.iter().take(ROW) {
        let n = Node::Album { title: r.title.clone(), artist: r.artist.clone() };
        items.push(list_item(n, &r.title, r.artist.clone(), &releases_t, version(&r.cover_url)));
    }
    for m in st.feeds.mixes.iter().take(SHELF) {
        let n = Node::Mix { id: m.id.clone() };
        items.push(list_item(n, &m.title, m.subtitle.clone(), &mixes_t, version((m.accent_hue, mix_label(m)))));
    }
    items.extend(song_items(&Node::Recs, &st.feeds.recs, SHELF, &recs_t));
    items.extend(song_items(&Node::Trending, &st.feeds.trending, SHELF, &trending_t));
    json!({ "title": "Glyph", "sub": "", "empty": empty, "items": items })
}

/// One tap instead of typing: songs, artists and words searched lately.
fn searches(core: &Core) -> Value {
    let (title, empty) = (crate::i18n::tr(core, "search.history"), crate::i18n::tr(core, "add.empty"));
    let st = core.st();
    let mut items = Vec::new();
    for s in st.library.search_items.iter().take(SHELF * 2) {
        match s {
            SearchItem::Song { track } => items.extend(song_items(&Node::Searches, std::slice::from_ref(track), 1, "")),
            SearchItem::Artist { name, .. } => items.push(list_item(Node::Search { q: name.clone() }, name, String::new(), "", "1".into())),
            SearchItem::Query { text } => items.push(list_item(Node::Search { q: text.clone() }, text, String::new(), "", "1".into())),
        }
    }
    json!({ "title": title, "sub": "", "empty": empty, "items": items })
}

async fn library(core: &Arc<Core>) -> Value {
    let ready = backend(core).await;
    let downloads = if ready { core.backend().map(|b| b.downloaded_tracks()).unwrap_or_default() } else { Vec::new() };
    let t = |k| crate::i18n::tr(core, k);
    let (title, liked_t, recent_t, downloads_t, playlists_t, albums_t, empty) = (
        t("nav.library"), t("library.liked"), t("library.recent"), t("library.downloads"),
        t("library.filter.playlists"), t("search.filter.albums"), t("add.empty"),
    );
    let (liked, playlists, albums) = {
        let st = core.st();
        let playlists: Vec<(String, String, usize, String)> = st
            .library
            .playlists
            .iter()
            .map(|p| (p.id.clone(), p.name.clone(), p.tracks.len(), version((&p.cover, covers_key(&p.tracks)))))
            .collect();
        let albums: Vec<(String, String, String)> = st
            .library
            .saved_albums
            .iter()
            .filter_map(|a| match a {
                ListKey::Album { title, artist, tracks, .. } => Some((title.clone(), artist.clone(), version(covers_key(tracks)))),
                _ => None,
            })
            .collect();
        (st.library.liked.len(), playlists, albums)
    };
    let mut items = vec![
        list_item(Node::Liked, &liked_t, n_songs(core, liked), "", "1".into()),
        list_item(Node::Recent, &recent_t, String::new(), "", "1".into()),
    ];
    if !downloads.is_empty() {
        items.push(list_item(Node::Downloads, &downloads_t, n_songs(core, downloads.len()), "", "1".into()));
    }
    for (id, name, n, v) in playlists {
        items.push(list_item(Node::Playlist { id }, &name, n_songs(core, n), &playlists_t, v));
    }
    for (title, artist, v) in albums {
        items.push(list_item(Node::Album { title: title.clone(), artist: artist.clone() }, &title, artist, &albums_t, v));
    }
    json!({ "title": title, "sub": "", "empty": empty, "items": items })
}

/// The songs of a list and its name.
async fn songs(core: &Arc<Core>, n: &Node) -> (Vec<Track>, String) {
    // The name first: `tr` takes the state's lock itself.
    let t = |k| crate::i18n::tr(core, k);
    match n {
        Node::Liked => {
            let name = t("library.liked");
            (core.st().library.liked.clone(), name)
        }
        Node::Recent => {
            let name = t("library.recent");
            (core.st().library.recent_tracks().cloned().collect(), name)
        }
        Node::Recs => {
            let name = t("home.recs");
            (core.st().feeds.recs.clone(), name)
        }
        Node::Trending => {
            let name = t("home.trending");
            (core.st().feeds.trending.clone(), name)
        }
        Node::Downloads => {
            backend(core).await;
            (core.backend().map(|b| b.downloaded_tracks()).unwrap_or_default(), t("library.downloads"))
        }
        Node::Playlist { id } => {
            core.st().library.playlist(id).map(|p| (p.tracks.clone(), p.name.clone())).unwrap_or_default()
        }
        Node::Mix { id } => {
            let st = core.st();
            let title = st.feeds.mixes.iter().find(|m| m.id == *id).map(|m| m.title.clone()).unwrap_or_default();
            (crate::commands::mix_tracks(&st, id), title)
        }
        Node::Album { title, artist } => {
            let saved = core.st().library.saved_albums.iter().find_map(|a| match a {
                ListKey::Album { title: x, artist: y, tracks, .. } if x == title && y == artist && !tracks.is_empty() => Some(tracks.clone()),
                _ => None,
            });
            if let Some(tracks) = saved.or_else(|| fetched(&id_of(n))) {
                return (tracks, title.clone());
            }
            backend(core).await;
            let tracks = crate::commands::album(core, title.clone(), artist.clone()).await.unwrap_or_default();
            keep(id_of(n), &tracks);
            (tracks, title.clone())
        }
        Node::Search { q } => {
            if q.is_empty() {
                return (Vec::new(), String::new());
            }
            if let Some(tracks) = fetched(&id_of(n)) {
                return (tracks, q.clone());
            }
            backend(core).await;
            let mut tracks = Vec::new();
            // A tunnel, a dead spot: "nothing found" would be wrong, so try again.
            for wait in [0, 700, 1500] {
                tokio::time::sleep(Duration::from_millis(wait)).await;
                tracks = crate::mcp_tools::search_settled(core, q, 30, Some(Duration::from_millis(1200))).await;
                if !tracks.is_empty() || !no_internet() {
                    break;
                }
            }
            keep(id_of(n), &tracks);
            (tracks, q.clone())
        }
        Node::Searches => {
            let st = core.st();
            let songs = st.library.search_items.iter().filter_map(|s| match s {
                SearchItem::Song { track } => Some(track.clone()),
                _ => None,
            });
            (songs.collect(), String::new())
        }
        Node::Home | Node::Library | Node::All { .. } | Node::Song { .. } => Default::default(),
    }
}

fn list_key(core: &Core, n: &Node, title: &str) -> Option<ListKey> {
    Some(match n {
        Node::Liked => ListKey::Liked,
        Node::Recent => ListKey::Recent,
        Node::Downloads => ListKey::Downloads,
        Node::Playlist { id } => ListKey::Playlist { id: id.clone() },
        Node::Mix { id } => {
            let st = core.st();
            let m = st.feeds.mixes.iter().find(|m| m.id == *id)?;
            ListKey::Mix { id: id.clone(), title: title.to_string(), hue: m.accent_hue, label: mix_label(m) }
        }
        _ => return None,
    })
}

async fn play(core: &Arc<Core>, n: Node) {
    let (list, song, shuffle) = match n {
        Node::Song { list, src, id } => (*list, Some((src, id)), false),
        Node::All { list, shuffle } => (*list, None, shuffle),
        list => (list, None, false),
    };
    let (tracks, title) = songs(core, &list).await;
    if tracks.is_empty() {
        return;
    }
    backend(core).await;
    let index = match &song {
        Some((src, id)) => match tracks.iter().position(|t| t.source == *src && t.id == *id) {
            Some(i) => i,
            None => return,
        },
        None => 0,
    };
    let key = list_key(core, &list, &title);
    if shuffle {
        crate::mcp_tools::play_all(core, tracks, true, Some(title));
    } else {
        let from = PlayFrom { list: key.clone(), search: matches!(list, Node::Search { .. }), ..Default::default() };
        core.play_list_from(tracks, index, Some(title), from);
    }
    crate::discover::set_playing_from(core, key);
}

fn queue_key(t: &Track) -> String {
    format!("{:?}:{}", t.source, t.id)
}

/// The song playing now (place 0) and what comes next.
fn queue(core: &Arc<Core>) -> Value {
    let st = core.st();
    let row = |i: usize, t: &Track| json!({ "i": i, "key": queue_key(t), "title": t.title, "sub": t.artist });
    let mut rows: Vec<Value> = st.current.iter().map(|t| row(0, t)).collect();
    rows.extend(st.queue.upcoming_iter().take(MAX_QUEUE).enumerate().map(|(i, t)| row(i + 1, t)));
    Value::Array(rows)
}

/// A mix cover's label, as `mixLabel` in glyph-ui/src/lib/brand/mix-cover.ts.
fn mix_label(m: &glyph_core::taste::DailyMix) -> String {
    if let Some(tag) = m.tags.iter().find(|t| !t.is_empty() && !t.eq_ignore_ascii_case("fresh")) {
        return tag.to_lowercase();
    }
    let name: Vec<&str> = m
        .title
        .split_whitespace()
        .filter(|w| !w.eq_ignore_ascii_case("mix") && !w.eq_ignore_ascii_case("daily") && w.parse::<u32>().is_err())
        .collect();
    if !name.is_empty() {
        return name.join(" ").to_lowercase();
    }
    let artist = m.tracks.first().map_or("mix", |t| t.artist.split([',', '&']).next().unwrap_or("mix").trim());
    artist.to_lowercase()
}

/// What an entry's cover is made of; Java draws it (`CarArt`): files (one, or
/// four for a mosaic), a mix's colour and label, or one of Glyph's own tiles.
async fn art(core: &Arc<Core>, n: Node) -> Value {
    let one = |t: Track| async move {
        match picture(core, t, true).await {
            Some(p) => json!({ "files": [p] }),
            None => json!({ "tile": "track" }),
        }
    };
    match n {
        Node::Liked => json!({ "tile": "liked" }),
        Node::Recent => json!({ "tile": "recent" }),
        Node::Downloads => json!({ "tile": "downloads" }),
        Node::All { shuffle, .. } => json!({ "tile": if shuffle { "shuffle" } else { "play" } }),
        Node::Mix { id } => {
            let st = core.st();
            match st.feeds.mixes.iter().find(|m| m.id == id) {
                Some(m) => json!({ "mix": { "hue": m.accent_hue, "label": mix_label(m), "seed": m.id } }),
                None => json!({ "tile": "playlist" }),
            }
        }
        Node::Song { list, src, id } => {
            let (tracks, _) = songs(core, &list).await;
            match tracks.into_iter().find(|t| t.source == src && t.id == id) {
                Some(t) => one(t).await,
                None => json!({ "tile": "track" }),
            }
        }
        Node::Album { ref title, ref artist } => {
            // A new release knows its picture before its songs are loaded.
            let url = {
                let st = core.st();
                st.feeds.new_releases.iter().find(|r| r.title == *title && r.artist == *artist).and_then(|r| r.cover_url.clone())
            };
            let known = url.map(|u| Track { cover_url: Some(u), title: title.clone(), artist: artist.clone(), album: Some(title.clone()), ..blank(title) });
            match known {
                Some(t) => one(t).await,
                None => match songs(core, &n).await.0.into_iter().next() {
                    Some(t) => one(t).await,
                    None => json!({ "tile": "album" }),
                },
            }
        }
        Node::Playlist { ref id } => {
            let own = core.st().library.playlist(id).and_then(|p| p.cover.clone()).filter(|c| !c.starts_with("http"));
            if let Some(file) = own.filter(|c| std::path::Path::new(c).is_file()) {
                return json!({ "files": [file] });
            }
            // As ListCover.svelte: the covers of its first songs, each once.
            let (tracks, _) = songs(core, &n).await;
            let found = futures::future::join_all(tracks.into_iter().take(6).map(|t| picture(core, t, false))).await;
            let mut files: Vec<String> = Vec::new();
            for f in found.into_iter().flatten() {
                if files.len() < 4 && !files.contains(&f) {
                    files.push(f);
                }
            }
            if files.is_empty() { json!({ "tile": "playlist" }) } else { json!({ "files": files }) }
        }
        Node::Search { .. } | Node::Searches => json!({ "tile": "search" }),
        Node::Home | Node::Library | Node::Recs | Node::Trending => json!({ "tile": "playlist" }),
    }
}

fn blank(id: &str) -> Track {
    serde_json::from_value(json!({ "id": id, "source": "deezer", "title": "", "artist": "" })).expect("a track of four fields")
}

/// A song's cover as a file. A car's tile is small: medium is plenty.
async fn picture(core: &Arc<Core>, t: Track, medium: bool) -> Option<String> {
    if !backend(core).await {
        return None;
    }
    let load = async {
        if medium {
            if let Ok(Some(p)) = crate::commands::cover_medium_path(core, t.clone()).await {
                return Some(p);
            }
        }
        crate::commands::cover_low_path(core, t).await.ok().flatten()
    };
    tokio::time::timeout(Duration::from_secs(8), load).await.ok().flatten()
}

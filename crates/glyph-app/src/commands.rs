//! The commands the Svelte UI calls (`backend().call(name, args)`).
//! Arguments arrive in snake_case, as the UI writes them. The full list the
//! UI uses is in `glyph-ui/src/lib/api/demo*.ts`; `docs/TAURI.md` says
//! which ones are here yet.

use crate::controller::{Core, PlayFrom, SearchCache};
use crate::dto;
use futures::StreamExt;
use glyph_core::{Config, ListKey, SearchItem};
use glyph_protocol::{SearchEvent, Track};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Res<T = ()> = Result<T, String>;
type C<'a> = &'a Arc<Core>;

fn err(e: impl std::fmt::Display) -> String {
    let msg = e.to_string();
    let code = glyph_core::errors::classify_message(&msg, glyph_errors::codes::GX_CFG_002);
    glyph_errors::append_code(&msg, code)
}

// ---- start ----

pub fn snapshot(core: C) -> Value {
    core.snapshot()
}

// ---- playback ----

pub fn play(core: C, tracks: Vec<Track>, index: usize, context: Option<String>, from: Option<PlayFrom>) {
    core.play_list_from(tracks, index, context, from.unwrap_or_default());
}

pub fn play_shuffled(core: C, tracks: Vec<Track>, context: Option<String>, from: Option<PlayFrom>) {
    core.play_shuffled(tracks, context, from.unwrap_or_default());
}

pub fn previous_song(core: C) {
    core.previous_song();
}

pub fn play_recent(core: C) {
    core.play_recent();
}

pub fn toggle_play(core: C) {
    core.toggle_play();
}

pub fn pause(core: C) {
    core.pause();
}

pub fn resume(core: C) {
    core.resume();
}

pub fn next(core: C) {
    core.next(false);
}

pub fn previous(core: C) {
    core.previous();
}

pub fn seek(core: C, position: f64) {
    core.seek(position);
}

pub fn set_volume(core: C, volume: f32) {
    core.set_volume(volume);
}

pub fn toggle_mute(core: C) {
    core.toggle_mute();
}

pub fn set_shuffle(core: C, on: bool) {
    core.set_shuffle(on);
}

pub fn set_repeat(core: C, mode: String) {
    core.set_repeat(&mode);
}

pub fn set_loop(core: C, a: Option<f64>, b: Option<f64>) {
    core.set_loop(a, b);
}

// ---- queue ----

pub fn queue_add(core: C, tracks: Vec<Track>, next: bool) {
    core.queue_add(tracks, next);
}

pub fn queue_remove(core: C, index: usize) {
    core.queue_remove(index);
}

pub fn queue_move(core: C, from: usize, to: usize) {
    core.queue_move(from, to);
}

pub fn queue_jump(core: C, index: usize) {
    core.queue_jump(index);
}

pub fn queue_clear(core: C) {
    core.queue_clear();
}

// ---- library (src/app/library.rs, lists.rs) ----

/// Runs `f` on the library, then saves and tells the UI.
fn lib<R>(core: &Core, f: impl FnOnce(&mut glyph_core::Library) -> R) -> R {
    let r = f(&mut core.st().library);
    core.library_changed();
    r
}

pub fn like(core: C, track: Track, on: bool) {
    let taste_on = core.st().config.taste.enabled;
    let changed = lib(&core, |l| {
        if l.is_liked(&track) != on {
            let now_s = glyph_core::paths::now_unix();
            // Liking counts a little for the Liked Songs place in the sidebar.
            if on {
                l.record_list_use(&ListKey::Liked, 0.3, now_s);
            }
            l.toggle_like(&track);
            if taste_on {
                l.taste.record_intent_action(
                    &track,
                    if on {
                        glyph_core::taste::IntentAction::Liked
                    } else {
                        glyph_core::taste::IntentAction::Unliked
                    },
                    glyph_core::taste::SessionEventContext::Explicit,
                    now_s,
                );
            }
            true
        } else {
            false
        }
    });
    if changed && !track.id.starts_with("local:") && core.st().config.sharing.community_charts {
        if let Some(b) = core.backend() {
            crate::rt::spawn(async move {
                b.set_community_like(track, on).await;
            });
        }
    }
}

static LAST_SYNCED_LIKES: std::sync::LazyLock<std::sync::Mutex<Option<Vec<String>>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(None));

fn reset_synced_glyph_likes() {
    *LAST_SYNCED_LIKES.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Syncs the user's current liked songs to the server (at most once per distinct list)
/// so existing likes are included in community charts (signed-in or anonymous).
fn sync_glyph_likes(core: &Arc<Core>) {
    let tracks: Vec<Track> = {
        let st = core.st();
        if !st.config.sharing.community_charts {
            return;
        }
        st.library
            .liked
            .iter()
            .filter(|t| !t.id.starts_with("local:"))
            .take(300)
            .cloned()
            .collect()
    };
    let mut keys: Vec<String> = tracks.iter().map(glyph_core::dedupe::track_key).collect();
    keys.sort();
    keys.dedup();
    let Some(b) = core.backend() else { return };
    {
        let mut last = LAST_SYNCED_LIKES.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&keys) {
            return;
        }
        *last = Some(keys);
    }
    crate::rt::spawn(async move {
        b.sync_community_likes(tracks).await;
    });
}

/// "Count toward Glyph charts" went on or off, here or on another device
/// (the setting syncs with the account): off removes the counts, on sends
/// this device's liked songs.
pub(crate) fn on_community_toggle(core: &Arc<Core>, was: bool, now: bool) {
    if was && !now {
        reset_synced_glyph_likes();
        if let Some(b) = core.backend() {
            crate::rt::spawn(async move {
                b.clear_community_data().await;
            });
        }
    } else if !was && now {
        sync_glyph_likes(core);
    }
}

/// Likes or unlikes many songs in one go (clearing Liked Songs, removing a
/// selection, or many hearts tapped quickly): one save, one library update
/// for the UI and one sync, however many songs. One update per song made the
/// UI redraw the whole library again and again (a black screen on phones).
pub fn like_many(core: C, tracks: Vec<Track>, on: bool) {
    if tracks.is_empty() {
        return;
    }
    lib(&core, |l| {
        if on {
            l.record_list_use(&ListKey::Liked, 0.3, glyph_core::paths::now_unix());
            // Insert oldest-last so `toggle_like`'s `insert(0)` preserves `tracks` order.
            for t in tracks.iter().rev() {
                if !l.is_liked(t) {
                    l.toggle_like(t);
                }
            }
        } else {
            for t in &tracks {
                if l.is_liked(t) {
                    l.toggle_like(t);
                }
            }
        }
    });
    sync_glyph_likes(core);
}

/// Clears all Liked Songs at once so sync sends a single `liked_clear` signal
/// instead of one deletion per song.
pub fn clear_liked(core: C) {
    lib(&core, |l| {
        if !l.liked.is_empty() {
            l.clear_liked(glyph_core::paths::now_ms());
        }
    });
    sync_glyph_likes(core);
}

pub fn playlist_create(core: C, name: String, tracks: Vec<Track>) -> String {
    let limit = glyph_core::library::playlist_track_limit();
    let over = tracks.len() > limit;
    let id = lib(&core, |l| {
        let id = l.create_playlist(&name).id.clone();
        for t in tracks.into_iter().take(limit) {
            l.add_to_playlist(&id, t);
        }
        id
    });
    if over {
        core.toast_vars("toast.playlist_limit", json!({ "n": limit }), "info");
    }
    id
}

/// Playlist of someone else I joined (songs, name and order; the picture
/// stays the owner's).
pub(crate) fn is_member_playlist(core: &Core, id: &str) -> bool {
    core.st().library.playlist(id).is_some_and(|p| p.is_collab_member())
}

pub fn playlist_rename(core: C, id: String, name: String) {
    let member = is_member_playlist(core, &id);
    lib(&core, |l| {
        l.record_list_use(&ListKey::Playlist { id: id.clone() }, 0.3, glyph_core::paths::now_unix());
        l.rename_playlist(&id, &name)
    });
    if member {
        let name = core.st().library.playlist(&id).map(|p| p.name.clone());
        crate::account::collab_push_details(core, &id, name, None);
    }
}

pub fn playlist_delete(core: C, id: String) {
    if is_member_playlist(core, &id) {
        // Deleting a joined playlist leaves it.
        crate::account::collab_leave(core, &id);
        return;
    }
    lib(&core, |l| l.delete_playlist(&id));
}

pub fn playlist_restore(core: C, id: String) -> bool {
    lib(&core, |l| l.restore_playlist(&id))
}

pub fn playlist_purge(core: C, id: String) -> bool {
    lib(&core, |l| l.purge_playlist(&id))
}

pub fn playlist_add(core: C, id: String, tracks: Vec<Track>) -> usize {
    // A server may limit the songs of a playlist.
    let limit = glyph_core::library::playlist_track_limit();
    let full = {
        let st = core.st();
        st.library.playlist(&id).is_some_and(|p| {
            let mut seen = HashSet::new();
            let new = tracks
                .iter()
                .filter(|t| !p.tracks.iter().any(|x| x.id == t.id && x.source == t.source))
                .filter(|t| seen.insert(format!("{:?}:{}", t.source, t.id)))
                .count();
            p.tracks.len().saturating_add(new) > limit
        })
    };
    if full {
        core.toast_vars("toast.playlist_limit", json!({ "n": limit }), "info");
        return 0;
    }
    let taste_on = core.st().config.taste.enabled;
    let member = is_member_playlist(core, &id);
    let me = if member { core.backend().and_then(|b| b.account()).map(|a| a.account.id) } else { None };
    let mut sent = Vec::new();
    let added = lib(&core, |l| {
        let now_s = glyph_core::paths::now_unix();
        l.record_list_use(&ListKey::Playlist { id: id.clone() }, 0.5, now_s);
        let mut added = 0usize;
        for t in tracks {
            if l.add_to_playlist(&id, t.clone()) {
                if member {
                    if let (Some(me), Some(p)) = (&me, l.playlist_mut(&id)) {
                        p.track_added_by.insert(glyph_core::sync::track_id(&t), me.clone());
                    }
                    sent.push(t.clone());
                }
                if taste_on && added < 5 {
                    l.taste.record_intent_action(
                        &t,
                        glyph_core::taste::IntentAction::PlaylistAdd,
                        glyph_core::taste::SessionEventContext::Explicit,
                        now_s,
                    );
                }
                added += 1;
            }
        }
        added
    });
    if member {
        crate::account::collab_push_edit(core, &id, sent, Vec::new());
    }
    added
}

/// Track ids at `indices` of a joined playlist (empty for other playlists).
fn member_track_ids(core: &Core, id: &str, indices: &[usize]) -> Vec<String> {
    let st = core.st();
    match st.library.playlist(id).filter(|p| p.is_collab_member()) {
        Some(p) => indices.iter().filter_map(|&i| p.tracks.get(i)).map(glyph_core::sync::track_id).collect(),
        None => Vec::new(),
    }
}

pub fn playlist_remove(core: C, id: String, index: usize) {
    let removed = member_track_ids(core, &id, &[index]);
    lib(&core, |l| l.remove_from_playlist(&id, index));
    crate::account::collab_push_edit(core, &id, Vec::new(), removed);
}

/// Removes several songs of a playlist (a selection) with one save and one
/// library update. `indices` are positions in the playlist as it is now.
pub fn playlist_remove_many(core: C, id: String, mut indices: Vec<usize>) {
    if indices.is_empty() {
        return;
    }
    // From the back, so the positions still to remove stay where they are.
    indices.sort_unstable_by(|a, b| b.cmp(a));
    indices.dedup();
    let removed = member_track_ids(core, &id, &indices);
    lib(&core, |l| {
        for i in indices {
            l.remove_from_playlist(&id, i);
        }
    });
    crate::account::collab_push_edit(core, &id, Vec::new(), removed);
}

pub fn playlist_move(core: C, id: String, from: usize, to: usize) {
    if from == to {
        return;
    }
    lib(&core, |l| {
        l.record_list_use(&ListKey::Playlist { id: id.clone() }, 0.3, glyph_core::paths::now_unix());
        l.move_in_playlist(&id, from, to)
    });
    if is_member_playlist(core, &id) {
        let order = core.st().library.playlist(&id).map(|p| p.tracks.iter().map(glyph_core::sync::track_id).collect());
        crate::account::collab_push_details(core, &id, None, order);
    }
}

pub fn list_insert(core: C, list: ListKey, index: usize, track: Track) {
    lib(&core, |l| match list {
        ListKey::Liked => l.insert_liked(index, track),
        ListKey::Playlist { id } => {
            l.insert_into_playlist(&id, index, track);
        }
        ListKey::Recent => l.insert_recent_song(index, track),
        _ => {}
    });
}

pub fn pin(core: C, list: ListKey, on: bool) {
    lib(&core, |l| {
        l.pinned.retain(|k| !k.same(&list));
        if on {
            l.pinned.insert(0, list);
        }
    });
}

/// New library folder with `playlists` moved into it; returns its id.
pub fn folder_create(core: C, name: String, playlists: Vec<String>) -> String {
    lib(&core, |l| l.create_folder(&name, &playlists))
}

pub fn folder_rename(core: C, id: String, name: String) {
    lib(&core, |l| l.rename_folder(&id, &name));
}

/// Deletes the folder only; its playlists move back to the library.
pub fn folder_delete(core: C, id: String) {
    lib(&core, |l| l.delete_folder(&id));
}

/// Puts a playlist into a folder, or takes it out with `None`.
pub fn folder_set(core: C, playlist: String, folder: Option<String>) {
    lib(&core, |l| l.set_playlist_folder(&playlist, folder.as_deref()));
}

pub fn save_album(core: C, list: ListKey, on: bool) {
    lib(&core, |l| {
        if l.is_saved(&list) != on {
            l.toggle_saved(list);
        }
    });
}

pub fn set_follow(core: &Arc<Core>, artist: String, on: bool) {
    let changed = lib(core, |l| {
        let c = l.is_following(&artist) != on;
        if c {
            l.toggle_follow(&artist, None);
        }
        c
    });
    if changed {
        // Update locally cached artist page fans count right away.
        let lang = core.st().config.resolved_language().to_string();
        let cache_key = format!("v4|{}|{lang}", glyph_core::dedupe::primary_artist(&artist).to_lowercase());
        if let Some((_, mut cached)) = artist_pages().get(&cache_key) {
            if let Some(info) = cached.get_mut("info").and_then(Value::as_object_mut) {
                let cur = info.get("fans").and_then(Value::as_u64).unwrap_or(0);
                let next = if on { cur.saturating_add(1) } else { cur.saturating_sub(1) };
                info.insert("fans".into(), if next > 0 { json!(next) } else { Value::Null });
                artist_pages().put(&cache_key, &cached);
            }
        }
        // Report follow/unfollow to the Glyph server so Glyph followers count toward fans.
        if let Some(b) = core.backend() {
            let who = glyph_core::dedupe::primary_artist(&artist);
            if !who.is_empty() {
                crate::rt::spawn(async move {
                    let _ = b.set_artist_follow(&who, on).await;
                });
            }
        }
        follow_changed(core, artist, on);
    }
}

/// Syncs the user's current followed artist list to the server (at most once per distinct list)
/// so existing Glyph followers are included in artist fan counts.
fn sync_glyph_follows(core: &Arc<Core>) {
    static LAST_SYNCED: std::sync::LazyLock<std::sync::Mutex<Option<Vec<String>>>> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(None));
    let mut names: Vec<String> = core
        .st()
        .library
        .followed
        .iter()
        .map(|a| a.name.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    names.sort_by_key(|a| a.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    if names.is_empty() {
        return;
    }
    let Some(b) = core.backend() else { return };
    {
        let mut last = LAST_SYNCED.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&names) {
            return;
        }
        *last = Some(names.clone());
    }
    crate::rt::spawn(async move {
        b.sync_artist_follows(names).await;
    });
}

pub fn follow(core: C, artist: String, on: bool) {
    set_follow(core, artist, on);
}

pub fn hide_artist(core: C, artist: String, on: bool) {
    lib(&core, |l| {
        if l.is_hidden(&artist) != on {
            l.toggle_hidden(&artist);
        }
    });
    // Their songs leave the results on screen at once.
    if on {
        let mut st = core.st();
        let keep: Vec<bool> = st.search.tracks.iter().map(|t| !glyph_core::dedupe::by_artist(&t.artist, &artist)).collect();
        let mut k = keep.iter();
        st.search.tracks.retain(|_| *k.next().unwrap_or(&true));
        let mut k = keep.iter();
        st.search.scores.retain(|_| *k.next().unwrap_or(&true));
    }
}

pub fn hide_sidebar(core: C, id: String) {
    lib(&core, |l| {
        l.toggle_sidebar_hidden(&id);
    });
}

pub fn recent_remove(core: C, index: usize) {
    lib(&core, |l| {
        if index < l.recent.len() {
            l.recent.remove(index);
        }
    });
}

pub fn recent_remove_track(core: C, track: Track) {
    lib(&core, |l| l.remove_recent_song(&track));
}

pub fn list_opened(core: C, list: ListKey) {
    // The first songs get their sources looked up now, so Play starts at once.
    if let Some(b) = core.backend() {
        let first: Vec<Track> = {
            let st = core.st();
            match &list {
                ListKey::Liked => st.library.liked.iter().take(2).cloned().collect(),
                ListKey::Recent => st.library.recent_tracks().take(2).cloned().collect(),
                ListKey::Playlist { id } => st.library.playlist(id).map(|p| p.tracks.iter().take(2).cloned().collect()).unwrap_or_default(),
                ListKey::Album { tracks, .. } => tracks.iter().take(2).cloned().collect(),
                _ => Vec::new(),
            }
        };
        if !first.is_empty() {
            b.warm(first);
        }
    }
    lib(&core, |l| {
        l.push_recent_list(list.clone());
        // Opening a list counts a little for its place in the sidebar.
        l.record_list_use(&list, 0.25, glyph_core::paths::now_unix());
    });
}

pub fn search_history_add(core: C, item: SearchItem) {
    lib(&core, |l| match item {
        SearchItem::Song { track } => l.push_search(track),
        SearchItem::Artist { name, track } => l.push_search_artist(&name, track),
        SearchItem::Query { text } => l.push_search_query(&text),
    });
}

pub fn search_history_remove(core: C, index: usize) {
    lib(&core, |l| l.remove_search(index));
}

/// Sends anonymous satisfied-listen / early-skip feedback for a search result
/// (only when Server Taste is enabled and not offline).
pub fn search_pick_feedback(
    core: C,
    query: String,
    track: Track,
    listened_ms: u64,
    duration_ms: Option<u64>,
    skipped: bool,
) {
    if crate::storage::is_offline() || query.trim().len() < 2 || track.id.starts_with("local:") {
        return;
    }
    let allowed = {
        let st = core.st();
        st.config.taste.enabled && st.config.taste.is_server_mode()
    };
    if !allowed {
        return;
    }
    let Some(b) = core.backend() else { return };
    let req = glyph_protocol::SearchPickRequest { query, track, listened_ms, duration_ms, skipped };
    crate::rt::spawn(async move {
        b.record_search_pick(req).await;
    });
}

pub fn lyrics_offset(core: C, track: Track, offset_ms: i64) {
    lib(&core, |l| l.set_lyrics_offset(&track, offset_ms));
}

// ---- search, pages (src/app/search.rs, artist.rs, lists.rs) ----

const SEARCH_SETTLE: Duration = Duration::from_millis(800);
const SEARCH_PINNED: usize = 3;

/// Same song from the same source (what the results are deduplicated by).
fn src_key(t: &Track) -> String {
    format!("{:?}:{}", t.source, t.id)
}

fn hidden_artist(lib: &glyph_core::Library, credit: &str) -> bool {
    !lib.hidden_artists.is_empty() && lib.hidden_artists.iter().any(|h| glyph_core::dedupe::by_artist(credit, h))
}

impl SearchCache {
    fn clear_results(&mut self) {
        self.tracks.clear();
        self.scores.clear();
        self.shown_at = None;
    }

    /// Rows that keep their place.
    fn pinned(&self) -> usize {
        match self.shown_at {
            Some(at) if at.elapsed() >= SEARCH_SETTLE => SEARCH_PINNED.min(self.tracks.len()),
            _ => 0,
        }
    }

    /// Inserts `t` (score `sc`) below everything that scores at least as well.
    fn insert_ranked(&mut self, t: Track, sc: f32) {
        let at = self.scores.iter().position(|&x| x < sc).unwrap_or(self.scores.len()).max(self.pinned());
        self.tracks.insert(at, t);
        self.scores.insert(at, sc);
        self.shown_at.get_or_insert_with(Instant::now);
    }

    /// `t` came again (another provider, better data): it replaces its row
    /// and moves to where its new score puts it (a pinned row stays).
    fn replace_ranked(&mut self, t: Track, sc: f32) {
        let Some(i) = self.tracks.iter().position(|x| x.source == t.source && x.id == t.id) else { return };
        if i < self.pinned() {
            self.tracks[i] = t;
            self.scores[i] = sc;
            return;
        }
        self.tracks.remove(i);
        self.scores.remove(i);
        self.insert_ranked(t, sc);
    }

    fn remove_track(&mut self, source: glyph_protocol::ProviderId, id: &str) -> bool {
        let Some(i) = self.tracks.iter().position(|x| x.source == source && x.id == id) else {
            return false;
        };
        self.tracks.remove(i);
        self.scores.remove(i);
        true
    }

    /// A later page: below everything already shown.
    fn push_unranked(&mut self, t: Track) {
        self.tracks.push(t);
        self.scores.push(f32::NEG_INFINITY);
    }
}

/// The text a search runs with (operators like `artist:` removed).
fn plain_query(q: &str) -> String {
    glyph_core::taste::parse_query(&glyph_core::search_ops::SearchOps::parse(q.trim()).query()).0
}

fn norm_amp(s: &str) -> String {
    s.replace('&', " and ")
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Artists in the results, best matches for the query first.
fn search_artists(tracks: &[Track], query: &str, lib: &glyph_core::Library, max: usize) -> Vec<Value> {
    let q = norm_amp(&plain_query(query));
    let split_artist = glyph_protocol::taste::split_artist_query(&q).map(|s| norm_amp(&s.artist));
    let mut found: Vec<(String, &Track, usize)> = Vec::new();
    let mut positions = std::collections::HashMap::new();
    for tr in tracks {
        let name = glyph_core::dedupe::primary_artist(&tr.artist);
        if name.is_empty() {
            continue;
        }
        let index = *positions.entry(name.to_ascii_lowercase()).or_insert_with(|| {
            found.push((name, tr, 0));
            found.len() - 1
        });
        found[index].2 += 1;
    }
    let score = |n: &str| -> i32 {
        let l = norm_amp(n);
        if l == q || split_artist.as_deref() == Some(l.as_str()) {
            1000
        } else if l.starts_with(&q) || split_artist.as_deref().is_some_and(|a| l.starts_with(a)) {
            500
        } else if l.contains(&q)
            || (!l.is_empty() && q.contains(&l))
            || split_artist.as_deref().is_some_and(|a| l.contains(a) || a.contains(&l))
        {
            200
        } else if !q.is_empty() && crate::storage::matches_text(&l, split_artist.as_deref().unwrap_or(&q)) {
            100
        } else {
            0
        }
    };
    // Score each artist once and keep the first appearance as the tie breaker.
    let mut found: Vec<_> = found.into_iter().filter_map(|(name, track, count)| {
        let relevance = score(&name);
        ((relevance > 0 || count >= 3) && !lib.is_hidden(&name))
            .then_some((name, track, relevance + count as i32))
    }).collect();
    found.sort_by_key(|(_, _, score)| -*score);
    found.into_iter().take(max).map(|(n, t, _)| json!({ "name": n, "track": t })).collect()
}

/// How many top songs (0..=3) should appear above the artist rows because a
/// song is a stronger or hotter match than the top artist.
fn lead_tracks_count(tracks: &[Track], scores: &[f32], artists: &[Value], query: &str) -> usize {
    if tracks.is_empty() || artists.is_empty() {
        return 0;
    }
    let q = norm_amp(&plain_query(query));
    if q.is_empty() {
        return 0;
    }
    let top_artist = artists
        .first()
        .and_then(|v| v.get("name").and_then(Value::as_str))
        .map(norm_amp)
        .unwrap_or_default();
    let artist_exact = !top_artist.is_empty() && (top_artist == q || top_artist.starts_with(&q) && q.len() >= 4 && !q.contains(' '));
    let top = &tracks[0];
    let top_score = scores.first().copied().unwrap_or(0.0);
    let top_title = norm_amp(&top.title);
    let title_exact = top_title == q || top_title.starts_with(&format!("{q} (")) || top_title.starts_with(&format!("{q} ["));
    let pop = top.popularity.unwrap_or(0);

    // Song outranks artists when:
    // 1. Exact song title match (even if an artist shares a similar name, when popular), OR
    // 2. Query isn't an exact artist name and top track is a strong or popular/hot hit.
    let song_wins = (title_exact && (!artist_exact || pop >= 65))
        || (!artist_exact && (top_score >= 4.2 || (pop >= 72 && top_score >= 2.2)));
    if !song_wins {
        return 0;
    }
    // Show up to 3 leading hit songs that are close to the top hit.
    let mut n = 1usize;
    for i in 1..tracks.len().min(3) {
        let sc = scores.get(i).copied().unwrap_or(0.0);
        if sc >= 3.5 && top_score - sc <= 1.2 {
            n += 1;
        } else {
            break;
        }
    }
    n
}

/// Query completions taken from the results (titles and artists that
/// contain what was typed).
fn search_completions(tracks: &[Track], query: &str, max: usize) -> Vec<String> {
    let q = norm_amp(&plain_query(query));
    if q.len() < 2 {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for tr in tracks {
        for cand in [tr.title.as_str(), glyph_core::dedupe::primary_artist(&tr.artist).as_str()] {
            // Drop bracketed extras ("(Radio Edit)", "[Official]") for a clean suggestion.
            let clean = cand.split(['(', '[']).next().unwrap_or(cand).trim().to_string();
            let l = norm_amp(&clean);
            if l.len() <= q.len() || !l.contains(&q) || clean.chars().count() > 40 {
                continue;
            }
            if !out.iter().any(|o| norm_amp(o) == l) {
                out.push(clean);
            }
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

/// The search as the UI shows it.
fn results(core: &Core, loading: bool) -> Value {
    let st = core.st();
    let c = &st.search;
    // Albums: the songs' albums, grouped.
    let mut albums: Vec<Value> = Vec::new();
    let mut seen_albums = HashSet::new();
    for t in &c.tracks {
        let Some(al) = &t.album else { continue };
        let key = (al.to_lowercase(), t.artist.to_lowercase());
        if !seen_albums.insert(key) {
            continue;
        }
        albums.push(json!({
            "id": format!("album:{al}|{}", t.artist), "title": al, "artist": t.artist, "kind": "album",
            "year": Value::Null, "date": Value::Null, "cover_url": t.cover_url,
        }));
    }
    let artists = search_artists(&c.tracks, &c.query, &st.library, 6);
    let lead_tracks = lead_tracks_count(&c.tracks, &c.scores, &artists, &c.query);
    json!({
        "query": c.query, "tracks": c.tracks,
        "artists": artists,
        "lead_tracks": lead_tracks,
        "albums": albums, "suggestions": search_completions(&c.tracks, &c.query, 6),
        "lyric_hits": c.lyric_hits.iter().map(|(t, l)| json!({ "track": t, "line": l })).collect::<Vec<_>>(),
        "mixes": c.mixes,
        "loading": loading, "more": !c.exhausted && c.page < 20 && !c.tracks.is_empty() && !loading,
        "error": Value::Null, "errors": c.errors,
    })
}

/// At most this many theme mixes are kept (each one for the day it was made).
const THEME_MIX_CACHE: usize = 32;
/// A theme mix made here with this many songs is shown and kept at once,
/// without waiting for the server or the search.
const THEME_MIX_ENOUGH: usize = 15;

fn theme_mixes_path(scope: &std::path::Path) -> std::path::PathBuf {
    scope.with_extension("theme-mixes-v3.json")
}

fn theme_entry_fresh(e: &crate::controller::ThemeMixEntry, today: &str, _now: u64) -> bool {
    e.date_key == today
}

/// The taste changed: theme mixes are made again (memory and the saved file).
pub(crate) fn forget_theme_mixes(feeds: &mut crate::controller::Feeds) {
    feeds.theme_mixes.clear();
    if let Some(scope) = &feeds.theme_mixes_scope {
        let path = theme_mixes_path(scope);
        std::thread::spawn(move || {
            let _ = std::fs::remove_file(path);
        });
    }
}

/// Loads this account's saved theme mixes (once, and again after an account switch).
fn ensure_theme_mixes(core: &Core) {
    let scope = scope_of(core);
    if core.st().feeds.theme_mixes_scope.as_deref() == Some(scope.as_path()) {
        return;
    }
    let (today, now) = (crate::taste::today_key(), now_s());
    let mut map: std::collections::HashMap<String, crate::controller::ThemeMixEntry> =
        glyph_core::paths::read_json(&theme_mixes_path(&scope)).unwrap_or_default();
    map.retain(|_, e| theme_entry_fresh(e, &today, now));
    let mut st = core.st();
    st.feeds.theme_mixes = map;
    st.feeds.theme_mixes_scope = Some(scope);
}

/// Songs of the mix `id`: today's version (Daily Mixes, theme mixes, the
/// search's mixes), else the songs played from it lately.
pub(crate) fn mix_tracks(st: &crate::controller::State, id: &str) -> Vec<Track> {
    let today = st
        .feeds
        .mixes
        .iter()
        .chain(st.search.mixes.iter())
        .chain(st.feeds.theme_mixes.values().filter_map(|e| e.mix.as_ref()))
        .find(|m| m.id == id);
    if let Some(m) = today {
        return m.tracks.clone();
    }
    st.library
        .recent
        .iter()
        .filter_map(|r| match r {
            glyph_core::library::RecentItem::Song { track, from: Some(ListKey::Mix { id: f, .. }) } if f == id => Some(track.clone()),
            _ => None,
        })
        .collect()
}

/// Mixes made for the user that fit `query`: the Daily Mixes it names
/// ("Today's Mix", "made for you", "morning", a tag) and, for a theme
/// ("hip hop", "chill"), a theme mix. The theme mix comes from the cache
/// (always kept here, per account, for the day), else from the server
/// (Server Taste: shared songs cached there for everyone, and a personal mix
/// cached there for this user), else it is built here from the library, the
/// feeds, the server's songs and the search hits. Cached once everything is in.
fn search_mixes(core: &Core, seq: u64, query: &str) {
    use glyph_core::taste::{build_theme_mix, keep_theme_fits, local_hour, mixes_for_query, MixTheme, Taste};
    ensure_theme_mixes(core);
    let scope = scope_of(core);
    let can_fetch_theme = !crate::storage::is_offline() && core.backend().is_some();
    let mut save = None;
    {
        let mut st = core.st();
        if st.search.seq != seq || st.search.mixes_final {
            return;
        }
        if !st.config.taste.enabled {
            st.search.mixes.clear();
            st.search.mixes_final = true;
            return;
        }
        let plain = plain_query(query);
        let theme = MixTheme::from_query(&plain);
        let mut out = mixes_for_query(&st.feeds.mixes, &plain, theme.as_ref());
        let mut done = true;
        if let Some(th) = &theme {
            let key = th.key();
            let (today, now) = (crate::taste::today_key(), now_s());
            let cached = st
                .feeds
                .theme_mixes
                .get(&key)
                .filter(|e| theme_entry_fresh(e, &today, now))
                .map(|e| e.mix.clone());
            let hide = st.config.audio.hide_explicit;
            let mix = match cached {
                // Hidden artists and (when hidden) explicit songs stay out of saved mixes too.
                Some(m) => m.map(|mut m| {
                    m.tracks.retain(|t| !hidden_artist(&st.library, &t.artist) && !(hide && t.maybe_explicit()));
                    m
                }),
                None => {
                    let taste = Taste::from_library(&st.library);
                    // Songs known here to be of another genre stay out of the server's mix too.
                    let server_mix = st.search.theme_server.as_ref().and_then(|r| r.mix.clone()).map(|mut m| {
                        m.tracks.retain(|t| !hidden_artist(&st.library, &t.artist) && !(hide && t.maybe_explicit()));
                        keep_theme_fits(&taste, &mut m, th);
                        m
                    });
                    let from_server = server_mix.as_ref().is_some_and(|m| m.tracks.len() >= 5);
                    let m = match server_mix {
                        Some(m) if m.tracks.len() >= 5 => Some(m),
                        _ => {
                            let pool: Vec<Track> = st
                                .feeds
                                .recs
                                .iter()
                                .chain(st.feeds.trending.iter())
                                .chain(st.feeds.mixes.iter().flat_map(|m| m.tracks.iter()))
                                .cloned()
                                .collect();
                            let trusted: &[Track] =
                                st.search.theme_server.as_ref().map(|r| r.tracks.as_slice()).unwrap_or(&[]);
                            let hits: Vec<Track> = if st.search.results_in {
                                st.search.tracks.iter().take(40).cloned().collect()
                            } else {
                                Vec::new()
                            };
                            build_theme_mix(&st.library, &taste, &pool, trusted, &hits, th, &today, local_hour(), hide)
                        }
                    };
                    // Only finalize locally without waiting when offline (no theme fetch can run).
                    let enough = !from_server
                        && !can_fetch_theme
                        && m.as_ref().is_some_and(|m| m.tracks.len() >= THEME_MIX_ENOUGH);
                    let wait_for_theme = can_fetch_theme
                        && st.search.theme_server.is_none()
                        && (st.search.theme_waiting || !st.search.results_in);
                    if from_server || enough || (st.search.results_in && !wait_for_theme && !st.search.theme_waiting) {
                        let cache = &mut st.feeds.theme_mixes;
                        cache.retain(|_, e| theme_entry_fresh(e, &today, now));
                        if cache.len() >= THEME_MIX_CACHE {
                            if let Some(old) = cache.iter().min_by_key(|(_, e)| e.built_at_s).map(|(k, _)| k.clone()) {
                                cache.remove(&old);
                            }
                        }
                        cache.insert(
                            key,
                            crate::controller::ThemeMixEntry { date_key: today, built_at_s: now, mix: m.clone() },
                        );
                        save = Some(cache.clone());
                    } else {
                        done = false;
                    }
                    m
                }
            };
            if let Some(m) = mix {
                out.retain(|x| x.id != m.id);
                out.insert(0, m);
            }
        }
        out.truncate(4);
        st.search.mixes = out;
        st.search.mixes_final = done;
    }
    if let Some(map) = save {
        let path = theme_mixes_path(&scope);
        std::thread::spawn(move || {
            let _ = glyph_core::paths::write_json(&path, &map);
        });
    }
}

/// Fetches fresh songs for the query's theme: via Server Taste when enabled
/// and available (falling back to local Deezer editorial playlists, mood radio
/// and taste-matched artists if the server fails or is off).
fn ask_server_theme(core: &Arc<Core>, seq: u64, query: &str) {
    use glyph_core::taste::{local_hour, local_is_weekend, MixTheme, Taste, TastePurpose};
    if crate::storage::is_offline() {
        return;
    }
    let Some(b) = core.backend() else { return };
    let server_avail = b.server_taste_theme_available();
    let (theme, seeds, server_req) = {
        let mut st = core.st();
        if st.search.seq != seq || st.search.mixes_final || !st.config.taste.enabled {
            return;
        }
        let Some(theme) = MixTheme::from_query(&plain_query(query)) else { return };
        let theme = theme.cleaned();
        let (now, hour, weekend) = (now_s(), local_hour(), local_is_weekend());
        let hide = st.config.audio.hide_explicit;
        let taste = Taste::from_library_context(&st.library, now, hour, weekend);
        let seeds = taste.theme_seed_artists(&theme, 4);
        let server_req = if server_avail && st.config.taste.is_server_mode() {
            let personal = (!taste.is_empty()).then(|| {
                taste.build_recommend_request(
                    &st.library,
                    TastePurpose::Discovery,
                    Vec::new(),
                    &[],
                    crate::taste::today_key(),
                    hour,
                    weekend,
                    hide,
                    now,
                    Some(25),
                )
            });
            Some(glyph_protocol::TasteThemeRequest {
                theme: theme.clone(),
                query: None,
                hide_explicit: hide,
                taste: personal,
            })
        } else {
            None
        };
        st.search.theme_waiting = true;
        (theme, seeds, server_req)
    };
    let (core, query) = (core.clone(), query.to_string());
    crate::rt::spawn(async move {
        let mut resp = if let Some(req) = server_req {
            tokio::time::timeout(Duration::from_secs(8), b.taste_theme(req))
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
        } else {
            None
        };
        let has_enough = resp
            .as_ref()
            .is_some_and(|r| r.mix.is_some() || r.tracks.len() >= 5);
        if !has_enough {
            let tracks = tokio::time::timeout(Duration::from_secs(8), b.local_theme_tracks(theme, seeds))
                .await
                .unwrap_or_default();
            if !tracks.is_empty() {
                resp = Some(glyph_protocol::TasteThemeResponse { tracks, ..Default::default() });
            }
        }
        let (loading, tags_changed) = {
            let mut st = core.st();
            if st.search.seq != seq {
                return;
            }
            st.search.theme_waiting = false;
            let mut changed = false;
            if let Some(r) = &resp {
                if st.config.taste.is_server_mode() && !r.artist_tags.is_empty() {
                    st.library.taste.merge_artist_tags(&r.artist_tags, now_s());
                    changed = true;
                }
            }
            st.search.theme_server = resp;
            (st.search.loading, changed)
        };
        if tags_changed {
            core.library_changed_soon();
        }
        search_mixes(&core, seq, &query);
        emit_results(&core, loading);
    });
}

fn emit_results(core: &Core, loading: bool) {
    let v = results(core, loading);
    core.emit("search", v);
}

/// Offline: only saved songs from the results, library and downloads.
fn search_offline(core: &Core, query: &str) {
    let downloads = core.backend().map(|b| b.downloaded_snapshot()).unwrap_or_default();
    let q = query.to_lowercase();
    let candidates: Vec<Track> = {
        let st = core.st();
        st.search
            .tracks
            .iter()
            .chain(st.library.liked.iter())
            .chain(st.library.recent_tracks())
            .chain(st.library.playlists.iter().flat_map(|p| p.tracks.iter()))
            .chain(downloads.iter())
            .cloned()
            .collect()
    };
    let mut seen = HashSet::new();
    let found: Vec<Track> = candidates
        .into_iter()
        .filter(|t| core.playable(t) && crate::storage::available_offline(core, t))
        .filter(|t| crate::storage::matches(t, &q) && seen.insert(glyph_core::dedupe::track_key(t)))
        .collect();
    let mut st = core.st();
    st.search.clear_results();
    for t in found {
        st.search.push_unranked(t);
    }
    st.search.errors.clear();
    st.search.lyric_hits.clear();
    st.search.exhausted = true;
}

/// A pasted code or link instead of a search (settings code, equalizer
/// code, jam invite, playlist code / link, links of other services):
/// `Some(kind)` where "import" means the UI calls `import_text`.
pub fn paste_kind(q: &str) -> Option<&'static str> {
    let q = q.trim();
    if q.is_empty() {
        return None;
    }
    if glyph_core::settings_share::is_code(q) {
        return Some("settings");
    }
    if glyph_core::eq::is_code(q) {
        return Some("eq");
    }
    if glyph_protocol::jam::is_jam_text(q) || glyph_core::share::is_code(q) || glyph_core::share::link_id(q).is_some() {
        return Some("import");
    }
    if q.split_whitespace().count() > 1 {
        let (songs, lists) = glyph_core::Backend::pasted_links(q);
        if songs + lists > 1 {
            return Some("import");
        }
    }
    if glyph_core::Backend::is_song_link(q) {
        return Some("import");
    }
    use glyph_core::import::RemoteSource as R;
    if glyph_core::import::parse_url(q).is_some_and(|s| !matches!(s, R::SpotifyTrack(_) | R::DeezerTrack(_))) {
        return Some("import");
    }
    None
}

pub fn search_paste_kind(query: String) -> Option<&'static str> {
    paste_kind(&query)
}

/// Runs one search (page 0 starts a new one, later pages add to it); partial
/// results go to the UI as `search` events. Hidden artists, hidden explicit
/// songs and `artist:` / `"phrase"` filters apply; hits are ranked by how
/// well they match the query and the user's taste.
async fn run_search(core: &Arc<Core>, query: &str, page: usize) -> Res<Value> {
    if page > 0 {
        return search_page_more(core, query, page).await;
    }
    let seq = {
        let mut st = core.st();
        let seq = st.search.seq + 1;
        st.search = Default::default();
        st.search.seq = seq;
        st.search.query = query.to_string();
        st.search.loading = true;
        seq
    };
    if crate::storage::is_offline() {
        search_offline(core, query);
        core.st().search.loading = false;
        let v = results(core, false);
        return Ok(v);
    }
    let ops = glyph_core::search_ops::SearchOps::parse(query);
    let (plain, phrases) = glyph_core::taste::parse_query(&ops.query());
    // The backend starts the stream on its runtime while we build local mixes and taste.
    let search = core.backend_or_err().map(|b| {
        let stream = b.search(&plain);
        (b, stream)
    });
    search_mixes(core, seq, query);
    ask_server_theme(core, seq, query);
    if !core.st().search.mixes.is_empty() {
        emit_results(core, true);
    }
    let (b, mut stream) = search?;
    let taste = {
        let st = core.st();
        if st.config.taste.enabled {
            glyph_core::taste::Taste::from_library(&st.library)
        } else {
            glyph_core::taste::Taste::default()
        }
    };
    // Lines of lyrics also find songs (a separate section, its own request).
    let lq = ops.text.clone();
    if glyph_core::lyricsearch::looks_like_lyrics(&lq) {
        let (core, b) = (core.clone(), b.clone());
        crate::rt::spawn(async move {
            let hits = b.search_lyrics(&lq).await.unwrap_or_default();
            {
                let mut st = core.st();
                if st.search.seq != seq {
                    return;
                }
                let lib = &st.library;
                let hide = st.config.audio.hide_explicit;
                let kept: Vec<(Track, String)> = hits
                    .into_iter()
                    .filter(|h| !(h.track.maybe_explicit() && hide) && !hidden_artist(lib, &h.track.artist))
                    .map(|h| (h.track, h.snippet))
                    .collect();
                st.search.lyric_hits = kept;
            }
            let loading = core.st().search.loading;
            emit_results(&core, loading);
        });
    }
    let deadline = Instant::now() + Duration::from_secs(6);
    const EMIT_COALESCE: Duration = Duration::from_millis(35);
    let mut last_emit = Instant::now() - EMIT_COALESCE;
    let mut dirty = false;
    let mut warmed_early = false;
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let flush_at = last_emit + EMIT_COALESCE;
        let ev = if dirty && now < flush_at {
            tokio::select! {
                res = tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), stream.next()) => {
                    match res {
                        Ok(Some(ev)) => Some(ev),
                        _ => None,
                    }
                }
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(flush_at)) => {
                    dirty = false;
                    last_emit = Instant::now();
                    emit_results(core, true);
                    continue;
                }
            }
        } else {
            tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), stream.next())
                .await
                .ok()
                .flatten()
        };
        let Some(ev) = ev else { break };
        let mut done = false;
        let mut changed = false;
        {
            let mut st = core.st();
            if st.search.seq != seq {
                return Ok(Value::Null);
            }
            match ev {
                SearchEvent::Results { tracks, .. } => {
                    let hide = st.config.audio.hide_explicit;
                    for t in tracks {
                        if hidden_artist(&st.library, &t.artist)
                            || (t.maybe_explicit() && hide)
                            || !glyph_core::taste::matches_phrases(&t, &phrases)
                            || !ops.matches(&t)
                        {
                            // If a later rating upgrade (e.g. lyrics/iTunes) flagged a
                            // previously shown track explicit while hide_explicit is on, drop it.
                            if st.search.remove_track(t.source, &t.id) {
                                changed = true;
                            }
                            continue;
                        }
                        // Ranked by text match, odd versions and the user's
                        // taste; each song is scored once.
                        let sc = glyph_core::taste::score(&t, &plain, &taste);
                        if st.search.seen.insert(src_key(&t)) {
                            st.search.insert_ranked(t, sc);
                        } else {
                            st.search.replace_ranked(t, sc);
                        }
                        changed = true;
                    }
                }
                SearchEvent::ProviderError { provider, message } => {
                    st.search.errors.push(json!({ "source": provider, "message": message }));
                    changed = true;
                }
                SearchEvent::Done => done = true,
            }
        }
        if done {
            break;
        }
        if changed {
            if last_emit.elapsed() >= EMIT_COALESCE {
                dirty = false;
                last_emit = Instant::now();
                emit_results(core, true);
            } else {
                dirty = true;
            }
            // The first hit is the likely click: find its source now, not
            // only once every source has answered (that can take seconds).
            if !warmed_early {
                let first = {
                    let st = core.st();
                    (st.search.seq == seq).then(|| st.search.tracks.first().cloned()).flatten()
                };
                if let Some(t) = first {
                    warmed_early = true;
                    b.warm(vec![t]);
                }
            }
        }
    }
    // The top hits are the likely clicks: find their sources now so they start at once.
    let top: Vec<Track> = {
        let mut st = core.st();
        if st.search.seq != seq {
            return Ok(Value::Null);
        }
        st.search.loading = false;
        st.search.results_in = true;
        st.search.tracks.iter().take(2).cloned().collect()
    };
    b.warm(top);
    // The theme mix again, now with the search hits that fit, and cached.
    search_mixes(core, seq, query);
    let v = results(core, false);
    // AI apps (MCP) find songs from the last search.
    crate::mcp_tools::remember_search(&core.st().search.tracks);
    Ok(v)
}

/// Scrolled near the end of the results: the next page is added below
/// (sources that can page; stops when a page brings nothing new).
async fn search_page_more(core: &Arc<Core>, query: &str, _hint: usize) -> Res<Value> {
    let b = core.backend_or_err()?;
    let (seq, page, plain, ops) = {
        let mut st = core.st();
        let c = &mut st.search;
        if c.query != query || c.loading || c.loading_more || c.exhausted || c.tracks.is_empty() || c.page >= 20 {
            drop(st);
            return Ok(results(core, false));
        }
        c.page += 1;
        c.loading_more = true;
        (c.seq, c.page, plain_query(query), glyph_core::search_ops::SearchOps::parse(query))
    };
    let (_, phrases) = glyph_core::taste::parse_query(&ops.query());
    let mut stream = b.search_page(&plain, page);
    let mut added = 0usize;
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok(Some(ev)) = tokio::time::timeout(left, stream.next()).await else { break };
        match ev {
            SearchEvent::Results { tracks, .. } => {
                let mut st = core.st();
                if st.search.seq != seq {
                    return Ok(Value::Null);
                }
                let hide = st.config.audio.hide_explicit;
                for t in tracks {
                    if hidden_artist(&st.library, &t.artist)
                        || (t.maybe_explicit() && hide)
                        || !glyph_core::taste::matches_phrases(&t, &phrases)
                        || !ops.matches(&t)
                    {
                        continue;
                    }
                    // Later pages go below what is already shown.
                    if st.search.seen.insert(src_key(&t)) {
                        st.search.push_unranked(t);
                        added += 1;
                    }
                }
            }
            SearchEvent::ProviderError { .. } => {}
            SearchEvent::Done => break,
        }
    }
    {
        let mut st = core.st();
        if st.search.seq == seq {
            st.search.loading_more = false;
            st.search.exhausted = added == 0;
        }
    }
    crate::mcp_tools::remember_search(&core.st().search.tracks);
    // Like the explicit mark, the 5.1 mark comes with the results: their
    // spatial check starts now, not only once each row is drawn.
    let found: Vec<Track> = core.st().search.tracks.iter().take(SEARCH_SPATIAL_N).cloned().collect();
    crate::system::spatial_check(core, found);
    Ok(results(core, false))
}

/// Search results whose spatial check starts with the search.
const SEARCH_SPATIAL_N: usize = 24;

pub async fn deezer_playlists(core: C<'_>, query: String, id: Option<String>) -> Res<Value> {
    let backend = core.backend().ok_or_else(|| "offline".to_string())?;
    backend.deezer_playlists(query, id).await.map_err(|e| e.to_string())
}

pub async fn search(core: C<'_>, query: String, page: Option<usize>) -> Res<Value> {
    let core = core.clone();
    // A pasted code or link is imported instead of searched.
    if let Some(kind) = paste_kind(&query) {
        return Ok(json!({ "paste": kind, "text": query.trim(), "query": query }));
    }
    run_search(&core, &query, page.unwrap_or(0)).await
}

pub async fn search_more(core: C<'_>, query: String, page: Option<usize>) -> Res<Value> {
    run_search(core, &query, page.unwrap_or(1).max(1)).await
}

/// Drops retained Rust-side search buffers when leaving the Search view.
pub fn release_search(core: C) {
    core.clear_search_state();
}

// ---- home feeds (src/app/lists.rs load_feeds, load_new_releases) ----

/// Feeds and releases up to this old are shown while fresh ones load.
const STALE_FEEDS_S: u64 = 7 * 24 * 3600;

fn now_s() -> u64 {
    glyph_core::paths::now_unix()
}

fn scope_of(core: &Core) -> std::path::PathBuf {
    core.st().library.storage_path.0.clone().unwrap_or_else(glyph_core::Library::guest_path)
}

/// The mixes made for the user, kept on disk: the Daily Mixes for the day
/// (the time-of-day mix follows the hour) and the Weekly Mix for the week.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SavedMixes {
    #[serde(default)]
    day: String,
    #[serde(default)]
    week: String,
    #[serde(default)]
    daily: Vec<glyph_core::taste::DailyMix>,
    #[serde(default)]
    weekly: Option<glyph_core::taste::DailyMix>,
}

fn saved_mixes_path(scope: &std::path::Path) -> std::path::PathBuf {
    scope.with_extension("mixes.json")
}

/// Which saved mixes are made again next time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ForgetMixes {
    /// The Daily Mixes (taste feedback, a refresh): the Weekly Mix stays.
    Daily,
    /// Every mix (taste reset, import, taste turned off).
    All,
}

/// Forgets saved mixes. Runs before the feeds reload, so the file is changed
/// right here (it is small).
pub(crate) fn forget_saved_mixes(scope: &std::path::Path, what: ForgetMixes) {
    let path = saved_mixes_path(scope);
    if what == ForgetMixes::All {
        let _ = std::fs::remove_file(&path);
        return;
    }
    if let Some(mut saved) = glyph_core::paths::read_json::<SavedMixes>(&path) {
        saved.day.clear();
        saved.daily.clear();
        let _ = glyph_core::paths::write_json(&path, &saved);
    }
}

/// Sets the Home mixes: today's saved Daily Mixes when there are some (else
/// `fresh`, which are then saved), and this week's Weekly Mix (made from the
/// user's songs and `candidates` once a week). Songs hidden since stay out.
pub(crate) fn settle_mixes(
    scope: &std::path::Path,
    st: &mut crate::controller::State,
    fresh: Vec<glyph_core::taste::DailyMix>,
    candidates: &[Track],
) {
    use glyph_core::taste::{build_weekly_mix, local_week_key, Taste};
    let (day, week) = (crate::taste::today_key(), local_week_key());
    let path = saved_mixes_path(scope);
    let mut saved: SavedMixes = glyph_core::paths::read_json(&path).unwrap_or_default();
    let mut changed = false;
    if saved.day != day || saved.daily.is_empty() {
        if !fresh.is_empty() {
            saved.day = day;
            saved.daily = fresh.clone();
            changed = true;
        }
    } else if let Some(now_time) = fresh.iter().find(|m| m.kind == "time") {
        // Morning, afternoon, evening, night: only this mix changes in a day.
        match saved.daily.iter_mut().find(|m| m.kind == "time") {
            Some(slot) if slot.id != now_time.id => {
                *slot = now_time.clone();
                changed = true;
            }
            None => {
                saved.daily.push(now_time.clone());
                changed = true;
            }
            _ => {}
        }
    }
    if saved.week != week || saved.weekly.is_none() {
        let taste = Taste::from_library(&st.library);
        let pool: Vec<Track> = candidates.iter().chain(fresh.iter().flat_map(|m| m.tracks.iter())).cloned().collect();
        if let Some(m) = build_weekly_mix(&st.library, &taste, &pool, &week, st.config.audio.hide_explicit) {
            saved.week = week;
            saved.weekly = Some(m);
            changed = true;
        }
    }
    let hide = st.config.audio.hide_explicit;
    let lib = &st.library;
    let keep = |t: &Track| !hidden_artist(lib, &t.artist) && !lib.taste.is_disliked_track(t) && !(hide && t.maybe_explicit());
    let mut out: Vec<glyph_core::taste::DailyMix> = if saved.daily.is_empty() { fresh } else { saved.daily.clone() };
    out.retain(|m| m.kind != "weekly");
    if let Some(w) = &saved.weekly {
        out.push(w.clone());
    }
    for m in &mut out {
        m.tracks.retain(|t| keep(t));
    }
    out.retain(|m| m.tracks.len() >= 2);
    st.feeds.mixes = out;
    if changed {
        std::thread::spawn(move || {
            let _ = glyph_core::paths::write_json(&path, &saved);
        });
    }
}

fn feeds_cache_path(scope: &std::path::Path) -> std::path::PathBuf {
    scope.with_extension("feeds.json")
}

fn save_feeds_cache(scope: &std::path::Path, trending: &[Track], recs: &[Track]) {
    if let Ok(bytes) = serde_json::to_vec(&(now_s(), trending, recs)) {
        let _ = glyph_core::paths::write_atomic(&feeds_cache_path(scope), &bytes);
    }
}

/// The cached feeds when younger than `max_age_s` and not empty.
fn load_feeds_cache(scope: &std::path::Path, max_age_s: u64) -> Option<(Vec<Track>, Vec<Track>)> {
    let (at, trending, recs): (u64, Vec<Track>, Vec<Track>) = serde_json::from_slice(&std::fs::read(feeds_cache_path(scope)).ok()?).ok()?;
    (now_s().saturating_sub(at) < max_age_s && !(trending.is_empty() && recs.is_empty())).then_some((trending, recs))
}

fn releases_cache_path(scope: &std::path::Path) -> std::path::PathBuf {
    // v2: entries are checked against the album's main artist.
    scope.with_extension("releases-v2.json")
}

type Release = glyph_core::providers::deezer::Release;

fn save_releases_cache(scope: &std::path::Path, artists: &[String], releases: &[Release]) {
    if let Ok(bytes) = serde_json::to_vec(&(now_s(), artists, releases)) {
        let _ = glyph_core::paths::write_atomic(&releases_cache_path(scope), &bytes);
    }
}

fn load_releases_cache(scope: &std::path::Path, artists: &[String], max_age_s: u64) -> Option<Vec<Release>> {
    let (at, names, releases): (u64, Vec<String>, Vec<Release>) = serde_json::from_slice(&std::fs::read(releases_cache_path(scope)).ok()?).ok()?;
    (now_s().saturating_sub(at) < max_age_s && names == artists).then_some(releases)
}

fn feeds_json(core: &Core) -> Value {
    let st = core.st();
    json!({
        "recs": st.feeds.recs, "trending": st.feeds.trending,
        "community_liked": st.feeds.community_liked,
        "community_played": st.feeds.community_played,
        "new_releases": st.feeds.new_releases.iter().map(dto::release).collect::<Vec<_>>(),
        "mixes": st.feeds.mixes,
        "loading": st.feeds.loading,
    })
}

fn emit_feeds(core: &Core) {
    let v = feeds_json(core);
    core.emit("home", v);
}

/// Keeps what Home may show: no hidden explicit songs, no hidden artists.
fn feed_ok(st: &crate::controller::State, t: &Track) -> bool {
    !(t.maybe_explicit() && st.config.audio.hide_explicit) && !hidden_artist(&st.library, &t.artist)
}

/// "New from artists you follow": releases of the last eight weeks, cached
/// for 12 hours per follow list.
async fn load_new_releases(core: &Arc<Core>) {
    const ARTISTS: usize = 40;
    const DAYS: u32 = 56;
    sync_glyph_follows(core);
    let scope = scope_of(core);
    let artists: Vec<String> = core.st().library.followed.iter().take(ARTISTS).map(|a| a.name.clone()).collect();
    if artists.is_empty() {
        core.st().feeds.new_releases.clear();
        return;
    }
    if let Some(cached) = load_releases_cache(&scope, &artists, 12 * 3600) {
        core.st().feeds.new_releases = cached;
        return;
    }
    // An older list for the same artists is shown while the fresh one loads.
    if core.st().feeds.new_releases.is_empty() {
        if let Some(stale) = load_releases_cache(&scope, &artists, STALE_FEEDS_S) {
            let mut st = core.st();
            let list: Vec<Release> = stale.into_iter().filter(|r| !hidden_artist(&st.library, &r.artist)).take(20).collect();
            st.feeds.new_releases = list;
            drop(st);
            emit_feeds(core);
        }
    }
    let Some(b) = core.backend() else { return };
    if let Ok(list) = b.new_releases(artists.clone(), DAYS).await {
        save_releases_cache(&scope, &artists, &list);
        let mut st = core.st();
        let shown: Vec<Release> = list.into_iter().filter(|r| !hidden_artist(&st.library, &r.artist)).take(20).collect();
        st.feeds.new_releases = shown;
    }
}

/// Follow / unfollow: only that artist's releases join or leave the row.
pub fn follow_changed(core: &Arc<Core>, name: String, now: bool) {
    const DAYS: u32 = 56;
    if !now {
        let scope = scope_of(core);
        let artists: Vec<String> = core.st().library.followed.iter().take(40).map(|a| a.name.clone()).collect();
        let left = {
            let mut st = core.st();
            st.feeds.new_releases.retain(|r| !r.artist.eq_ignore_ascii_case(&name));
            st.feeds.new_releases.clone()
        };
        save_releases_cache(&scope, &artists, &left);
        emit_feeds(core);
        return;
    }
    let Some(b) = core.backend() else { return };
    let core = core.clone();
    crate::rt::spawn(async move {
        let Ok(found) = b.new_releases(vec![name], DAYS).await else { return };
        let scope = scope_of(&core);
        let artists: Vec<String> = core.st().library.followed.iter().take(40).map(|a| a.name.clone()).collect();
        let list = {
            let mut st = core.st();
            for r in found {
                if !st.feeds.new_releases.iter().any(|x| x.id == r.id) {
                    st.feeds.new_releases.push(r);
                }
            }
            st.feeds.new_releases.sort_by(|a, b| b.released.cmp(&a.released));
            st.feeds.new_releases.truncate(20);
            st.feeds.new_releases.clone()
        };
        save_releases_cache(&scope, &artists, &list);
        emit_feeds(&core);
    });
}

/// Loads "Recommended for you", "Popular right now" and the new releases;
/// every stage that is ready goes to the UI as a `home` event.
pub async fn load_feeds(core: &Arc<Core>) -> Value {
    let scope = scope_of(core);
    // Last session's feeds on screen at once (also before the backend is
    // up); the fresh ones replace them as they arrive.
    {
        let mut st = core.st();
        if st.feeds.trending.is_empty() && st.feeds.recs.is_empty() {
            if let Some((trending, recs)) = load_feeds_cache(&scope, STALE_FEEDS_S) {
                let t: Vec<Track> = trending.into_iter().filter(|t| feed_ok(&st, t)).collect();
                let r: Vec<Track> = recs.into_iter().filter(|t| feed_ok(&st, t)).collect();
                st.feeds.trending = t;
                st.feeds.recs = r;
            }
        }
        if st.feeds.loading {
            drop(st);
            return feeds_json(core);
        }
        st.feeds.loading = true;
    }
    let epoch = core.st().feeds.epoch;
    // A reload (sign-in, sign-out, feedback) came after this load started.
    let stale = |core: &Arc<Core>| core.st().feeds.epoch != epoch;
    emit_feeds(core);
    load_new_releases(core).await;
    sync_glyph_likes(core);
    let Some(b) = core.backend() else {
        core.st().feeds.loading = false;
        return feeds_json(core);
    };
    emit_feeds(core);
    // Data saver: reuse the last feeds for up to 12 hours.
    if core.st().config.storage.data_saver {
        if let Some((trending, recs)) = load_feeds_cache(&scope, 12 * 3600) {
            {
                let mut st = core.st();
                st.feeds.trending = trending;
                st.feeds.recs = recs;
                st.feeds.loading = false;
            }
            emit_feeds(core);
            return feeds_json(core);
        }
    }
    // Server-first Home Taste Engine (default ON): runs multi-channel discovery,
    // hub-demoted collaborative filtering, real-time intent inference, MMR diversity
    // re-ranking, tag enrichment, and Daily Mix generation on the server in ONE call!
    let try_server_engine = {
        let st = core.st();
        st.config.taste.is_server_mode() && b.server_taste_engine_available()
    };
    if try_server_engine {
        let seed_reqs: Vec<glyph_core::taste::TasteSeedTrack> = {
            let st = core.st();
            let taste = glyph_core::taste::Taste::from_library(&st.library);
            let mut out = Vec::new();
            let mut seen_k = HashSet::new();
            // Prioritize recent completed/replayed session tracks as active seeds.
            for ev in st.library.taste.session_events.iter().take(6) {
                if matches!(
                    ev.outcome,
                    glyph_core::taste::SessionEventOutcome::Completed
                        | glyph_core::taste::SessionEventOutcome::Replayed
                        | glyph_core::taste::SessionEventOutcome::Liked
                ) {
                    let k = format!("{}|{}", ev.title.to_lowercase(), ev.artist.to_lowercase());
                    if seen_k.insert(k) {
                        out.push(glyph_core::taste::TasteSeedTrack {
                            title: ev.title.clone(),
                            artist: ev.artist.clone(),
                            album: ev.album.clone(),
                            weight: 1.15,
                            is_session: true,
                        });
                        if out.len() >= 3 {
                            break;
                        }
                    }
                }
            }
            let pool: Vec<Track> = st
                .library
                .liked
                .iter()
                .chain(st.library.taste.onboarding_tracks.iter())
                .chain(st.library.recent_tracks())
                .cloned()
                .collect();
            for a in taste.top_artists(4) {
                if let Some(t) = pool.iter().find(|t| glyph_core::taste::credited(&t.artist).contains(&a)) {
                    let k = format!("{}|{}", t.title.to_lowercase(), t.artist.to_lowercase());
                    if seen_k.insert(k) {
                        out.push(glyph_core::taste::TasteSeedTrack {
                            title: t.title.clone(),
                            artist: t.artist.clone(),
                            album: t.album.clone(),
                            weight: 1.0,
                            is_session: false,
                        });
                    }
                }
            }
            out.truncate(6);
            out
        };
        let (trending, community, server_resp) = futures::join!(
            b.trending(30),
            b.community_charts(20),
            crate::taste::run_server_recommend(
                core,
                glyph_core::taste::TastePurpose::Home,
                seed_reqs,
                &[],
                Some(20),
            ),
        );
        let trending = trending.unwrap_or_default();
        if stale(core) {
            return feeds_json(core);
        }
        {
            let mut st = core.st();
            if !community.most_liked.is_empty() || st.feeds.community_liked.is_empty() {
                st.feeds.community_liked =
                    community.most_liked.iter().filter(|t| feed_ok(&st, t)).take(20).cloned().collect();
            }
            if !community.most_played.is_empty() || st.feeds.community_played.is_empty() {
                st.feeds.community_played =
                    community.most_played.iter().filter(|t| feed_ok(&st, t)).take(20).cloned().collect();
            }
        }
        if let Some(resp) = server_resp {
            if !resp.recommendations.is_empty() || !resp.mixes.is_empty() {
                let hour = glyph_core::taste::local_hour();
                let date_key = crate::taste::today_key();
                {
                    let mut st = core.st();
                    if !trending.is_empty() || st.feeds.trending.is_empty() {
                        st.feeds.trending = trending.iter().filter(|t| feed_ok(&st, t)).take(20).cloned().collect();
                    }
                    let recs: Vec<Track> = resp
                        .recommendations
                        .into_iter()
                        .map(|r| r.track)
                        .filter(|t| {
                            feed_ok(&st, t)
                                && !st.library.is_hidden(&t.artist)
                                && !st.library.taste.is_disliked_track(t)
                        })
                        .take(16)
                        .collect();
                    if !(recs.is_empty() && !st.feeds.recs.is_empty()) {
                        st.feeds.recs = recs;
                        save_feeds_cache(&scope, &st.feeds.trending, &st.feeds.recs);
                    }
                    let cand: Vec<Track> = st.feeds.recs.iter().chain(trending.iter()).cloned().collect();
                    let fresh = if !resp.mixes.is_empty() {
                        resp.mixes
                    } else {
                        let taste = glyph_core::taste::Taste::from_library(&st.library);
                        let hide = st.config.audio.hide_explicit;
                        glyph_core::taste::build_daily_mixes(&st.library, &taste, &cand, &date_key, hour, hide)
                    };
                    settle_mixes(&scope, &mut st, fresh, &cand);
                    st.feeds.loading = false;
                }
                emit_feeds(core);
                return feeds_json(core);
            }
        }
    }

    // Local fallback (local-only opt-out, older server without TASTE_ENGINE, or server miss).
    crate::taste::enrich_and_sync(core, false).await;
    if stale(core) {
        return feeds_json(core);
    }
    // Seeds: one song for each of the user's top artists, onboarding picks, then liked songs.
    let (seeds, taste, taste_on, recent, feedback, collab_artists) = {
        let st = core.st();
        let taste_on = st.config.taste.enabled;
        let taste = if taste_on {
            glyph_core::taste::Taste::from_library(&st.library)
        } else {
            glyph_core::taste::Taste::default()
        };
        let mut seeds: Vec<Track> = Vec::new();
        let pool: Vec<Track> = st
            .library
            .liked
            .iter()
            .chain(st.library.taste.onboarding_tracks.iter())
            .chain(st.library.recent_tracks())
            .cloned()
            .collect();
        for a in taste.top_artists(4) {
            if let Some(t) = pool.iter().find(|t| glyph_core::taste::credited(&t.artist).contains(&a)) {
                if !seeds.iter().any(|s| s.id == t.id && s.source == t.source) {
                    seeds.push(t.clone());
                }
            }
        }
        for t in st.library.taste.onboarding_tracks.iter().take(2).chain(st.library.liked.iter().take(2)) {
            if !seeds.iter().any(|s| s.id == t.id && s.source == t.source) {
                seeds.push(t.clone());
            }
        }
        seeds.truncate(6);
        let recent: HashSet<String> = st.library.recent_tracks().take(30).map(glyph_core::dedupe::track_key).collect();
        let collab_artists: Vec<(String, f32)> = if taste_on && st.config.taste.server_collab {
            st.library
                .taste
                .collab_cache
                .as_ref()
                .map(|c| {
                    c.recommendations
                        .iter()
                        .take(5)
                        .map(|r| (r.artist.clone(), r.score.clamp(0.0, 2.5)))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        (seeds, taste, taste_on, recent, st.library.recommendation_feedback.clone(), collab_artists)
    };
    // Also fetch top tracks for top onboarding/collaborative artists that lack local seed tracks.
    let mut extra_artists: Vec<String> = collab_artists.iter().take(3).map(|(a, _)| a.clone()).collect();
    if seeds.len() < 3 && taste_on {
        let st = core.st();
        for a in &st.library.taste.onboarding_artists {
            if !extra_artists.iter().any(|x| x.eq_ignore_ascii_case(a)) {
                extra_artists.push(a.clone());
            }
            if extra_artists.len() >= 5 {
                break;
            }
        }
    }
    let lang_str = core.st().config.resolved_language().to_string();
    let extra_fut = futures::future::join_all(extra_artists.iter().map(|a| {
        let b = b.clone();
        let a = a.clone();
        let lang = lang_str.clone();
        async move {
            tokio::time::timeout(Duration::from_secs(4), b.artist_server(&a, &lang))
                .await
                .ok()
                .flatten()
                .map(|s| s.top.into_iter().take(5).collect::<Vec<Track>>())
                .unwrap_or_default()
        }
    }));
    // Popular songs, community charts, similar songs of every seed, and collaborative/onboarding artist tracks side by side.
    let (trending, community, similar, extra_tracks) = futures::join!(
        b.trending(30),
        b.community_charts(20),
        futures::future::join_all(seeds.iter().map(|s| b.similar(s))),
        extra_fut
    );
    let trending = trending.unwrap_or_default();
    if stale(core) {
        return feeds_json(core);
    }
    {
        let mut st = core.st();
        // Offline: keep what is on screen instead of an empty row.
        if !trending.is_empty() || st.feeds.trending.is_empty() {
            let list: Vec<Track> = trending.iter().filter(|t| feed_ok(&st, t)).take(20).cloned().collect();
            st.feeds.trending = list;
        }
        if !community.most_liked.is_empty() || st.feeds.community_liked.is_empty() {
            st.feeds.community_liked =
                community.most_liked.iter().filter(|t| feed_ok(&st, t)).take(20).cloned().collect();
        }
        if !community.most_played.is_empty() || st.feeds.community_played.is_empty() {
            st.feeds.community_played =
                community.most_played.iter().filter(|t| feed_ok(&st, t)).take(20).cloned().collect();
        }
    }
    emit_feeds(core);
    // Songs suggested by several seeds, onboarding picks, and collaborative artists.
    let mut found: Vec<(Track, f32)> = Vec::new();
    for sim in similar {
        for (i, t) in sim.unwrap_or_default().into_iter().take(25).enumerate() {
            let w = 1.0 - i as f32 / 30.0;
            let key = glyph_core::dedupe::track_key(&t);
            match found.iter_mut().find(|(x, _)| glyph_core::dedupe::track_key(x) == key) {
                Some(f) => f.1 += w,
                None => found.push((t, w)),
            }
        }
    }
    for tracks in extra_tracks {
        for (i, t) in tracks.into_iter().enumerate() {
            let w = 0.9 - i as f32 * 0.12;
            let key = glyph_core::dedupe::track_key(&t);
            match found.iter_mut().find(|(x, _)| glyph_core::dedupe::track_key(x) == key) {
                Some(f) => f.1 += w,
                None => found.push((t, w)),
            }
        }
    }
    if stale(core) {
        return feeds_json(core);
    }
    let collab_map: std::collections::HashMap<String, f32> = collab_artists
        .into_iter()
        .map(|(a, s)| (glyph_core::dedupe::normalize_artist(&a), s))
        .collect();
    let bucket = glyph_core::taste::TimeBucket::now();
    let hour = glyph_core::taste::local_hour();
    let date_key = crate::taste::today_key();
    {
        let mut st = core.st();
        let all_candidates: Vec<Track> = found
            .iter()
            .map(|(t, _)| t.clone())
            .chain(trending.iter().cloned())
            .collect();
        let mut v: Vec<(Track, f32)> = found
            .into_iter()
            .filter(|(t, _)| {
                feed_ok(&st, t)
                    && !taste.is_hidden(&t.artist)
                    && !taste.is_disliked_track(t)
                    && !taste.is_liked(t)
                    && !recent.contains(&glyph_core::dedupe::track_key(t))
            })
            .map(|(t, w)| {
                let sc = if taste_on {
                    let cb = glyph_core::taste::credited(&t.artist)
                        .iter()
                        .filter_map(|a| collab_map.get(a))
                        .cloned()
                        .fold(0.0f32, f32::max);
                    taste.score_recommendation(&t, w + cb * 0.65, bucket, false)
                } else {
                    let preference = feedback.get(&t.artist.trim().to_lowercase()).copied().unwrap_or(0);
                    w + preference as f32 * 2.0
                };
                (t, sc)
            })
            .filter(|(_, sc)| sc.is_finite())
            .collect();
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        if !(v.is_empty() && !st.feeds.recs.is_empty()) {
            let list: Vec<Track> = if taste_on {
                taste.mmr_rank_tracks(&v, 16, 2)
            } else {
                let mut per: std::collections::HashMap<String, usize> = Default::default();
                v.into_iter()
                    .filter(|(t, _)| {
                        let n = per.entry(glyph_core::dedupe::normalize_artist(&t.artist)).or_default();
                        *n += 1;
                        *n <= 2
                    })
                    .map(|(t, _)| t)
                    .take(16)
                    .collect()
            };
            st.feeds.recs = list;
            save_feeds_cache(&scope, &st.feeds.trending, &st.feeds.recs);
        }
        if taste_on {
            let hide = st.config.audio.hide_explicit;
            let fresh = glyph_core::taste::build_daily_mixes(
                &st.library,
                &taste,
                &all_candidates,
                &date_key,
                hour,
                hide,
            );
            settle_mixes(&scope, &mut st, fresh, &all_candidates);
        } else {
            st.feeds.mixes.clear();
        }
        st.feeds.loading = false;
    }
    emit_feeds(core);
    feeds_json(core)
}

/// Starts loading the feeds again (the backend came up, someone signed in or
/// out, recommendation feedback changed).
pub fn reload_feeds(core: &Arc<Core>) {
    {
        let mut st = core.st();
        st.feeds.recs.clear();
        st.feeds.trending.clear();
        st.feeds.community_liked.clear();
        st.feeds.community_played.clear();
        st.feeds.new_releases.clear();
        st.feeds.mixes.clear();
        // A load still running belongs to the old state: let this one start.
        st.feeds.epoch += 1;
        st.feeds.loading = false;
    }
    let core = core.clone();
    crate::rt::spawn(async move {
        load_feeds(&core).await;
    });
}

pub async fn home(core: C<'_>) -> Res<Value> {
    Ok(load_feeds(core).await)
}

// ---- artist pages, albums ----

/// The page as the UI shows it; `info` stays null until the lookup answers.
struct ArtistBuild {
    name: String,
    tracks: Vec<Track>,
    loading: bool,
    songs_done: bool,
    info_loading: bool,
    info: Option<Value>,
    stats: Option<glyph_core::catalog::ArtistStats>,
    similar: Vec<String>,
    similar_artists: Vec<glyph_protocol::ArtistMetaItem>,
    releases: Vec<Release>,
    tags: Vec<String>,
    links: Vec<glyph_core::server_client::ServerArtistLink>,
    total_songs: Option<u32>,
    total_releases: Option<u32>,
}

impl ArtistBuild {
    fn json(&self) -> Value {
        let has_meta = self.info.is_some()
            || self.stats.is_some()
            || !self.tags.is_empty()
            || !self.links.is_empty()
            || self.total_songs.is_some()
            || self.total_releases.is_some();
        let info = if !has_meta {
            Value::Null
        } else {
            let mut v = self.info.clone().unwrap_or_else(|| json!({ "name": self.name, "bio": Value::Null, "photo": Value::Null, "links": [] }));
            let fans = self.stats.as_ref().map(|s| s.fans).filter(|f| *f > 0);
            v["fans"] = json!(fans);
            v["verified"] = json!(self.stats.as_ref().is_some_and(|s| s.verified));
            if !self.tags.is_empty() {
                v["tags"] = json!(self.tags);
            }
            if !self.links.is_empty() {
                v["links"] = json!(self.links);
            }
            if let Some(n) = self.total_songs {
                v["total_songs"] = json!(n);
            }
            if let Some(n) = self.total_releases {
                v["total_releases"] = json!(n);
            }
            v
        };
        json!({
            "name": self.name, "tracks": self.tracks, "loading": self.loading, "info_loading": self.info_loading, "info": info,
            "similar": self.similar, "similar_artists": self.similar_artists,
            "releases": self.releases.iter().map(dto::release).collect::<Vec<_>>(),
        })
    }
}

/// Artist pages loaded lately, in memory and on disk (`page_cache`).
/// Opening one again shows it at once instead of asking six services again.
fn artist_pages() -> &'static crate::page_cache::PageCache {
    static PAGES: std::sync::LazyLock<crate::page_cache::PageCache> =
        std::sync::LazyLock::new(|| crate::page_cache::PageCache::new("artists", 32));
    &PAGES
}

/// Album track lists loaded lately (title + artist).
fn album_pages() -> &'static crate::page_cache::PageCache {
    static PAGES: std::sync::LazyLock<crate::page_cache::PageCache> =
        std::sync::LazyLock::new(|| crate::page_cache::PageCache::new("albums", 64));
    &PAGES
}

/// An artist page this young is shown without asking again.
const ARTIST_FRESH_S: u64 = 30 * 60;
/// Older ones still show first while the page loads again behind them.
const ARTIST_KEEP_S: u64 = 14 * 24 * 3600;
/// Album track lists rarely change.
const ALBUM_FRESH_S: u64 = 7 * 24 * 3600;

/// Drops the remembered pages from memory under memory pressure.
pub(crate) fn trim_artist_cache() {
    artist_pages().trim();
    album_pages().trim();
}

/// A release from the server's artist page in the app's own shape.
fn server_release(r: glyph_core::server_client::ServerRelease, artist: &str) -> Release {
    let year = r.released.as_deref().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()).filter(|y| *y > 1900);
    Release {
        id: r.id,
        title: r.title,
        artist: artist.to_string(),
        cover_url: r.cover_url,
        year,
        released: r.released,
        kind: r.record_type.as_deref().and_then(glyph_core::catalog::AlbumKind::parse).unwrap_or(glyph_core::catalog::AlbumKind::Album),
        tracks: r.tracks,
    }
}

/// `quiet`: an older copy of the page shows already; only the finished page
/// replaces it (half-loaded steps would make it jump).
fn artist_event(core: &Core, page: &std::sync::Mutex<ArtistBuild>, quiet: bool) {
    if quiet {
        return;
    }
    let v = page.lock().unwrap_or_else(|e| e.into_inner()).json();
    core.emit("artist", v);
}

/// Preserves already-cached artist media and metadata when a background refresh
/// transiently fails to re-fetch them, so a banner, portrait, or fan count never
/// disappears after already being displayed.
fn preserve_cached_artist_info(fresh: &mut Value, cached: &Value) {
    let Some(old_info) = cached.get("info").and_then(Value::as_object) else {
        return;
    };
    if fresh.get("info").is_none_or(Value::is_null) {
        fresh["info"] = Value::Object(old_info.clone());
        return;
    }
    let Some(new_info) = fresh.get_mut("info").and_then(Value::as_object_mut) else {
        return;
    };
    let is_empty_str = |v: Option<&Value>| match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        _ => false,
    };
    for key in ["photo", "photo_medium", "photo_low", "banner", "banner_medium", "banner_low", "bio"] {
        if is_empty_str(new_info.get(key)) && !is_empty_str(old_info.get(key)) {
            if let Some(old_v) = old_info.get(key) {
                new_info.insert(key.into(), old_v.clone());
            }
        }
    }
    if new_info.get("fans").and_then(Value::as_u64).unwrap_or(0) == 0 {
        if let Some(old_fans) = old_info.get("fans").and_then(Value::as_u64).filter(|n| *n > 0) {
            new_info.insert("fans".into(), json!(old_fans));
        }
    }
    for key in ["links", "tags"] {
        let new_empty = new_info.get(key).and_then(Value::as_array).is_none_or(Vec::is_empty);
        if new_empty {
            if let Some(old_arr) = old_info.get(key).and_then(Value::as_array).filter(|a| !a.is_empty()) {
                new_info.insert(key.into(), Value::Array(old_arr.clone()));
            }
        }
    }
    for key in ["total_songs", "total_releases"] {
        if new_info.get(key).is_none_or(Value::is_null) {
            if let Some(old_v) = old_info.get(key).filter(|v| !v.is_null()) {
                new_info.insert(key.into(), old_v.clone());
            }
        }
    }
}

/// Opens the artist profile: the songs, the facts and the discography load
/// side by side; every part that is ready goes to the UI as an `artist` event.
/// `quiet`: not remembered in the sidebar (restoring a page or background preload).
pub async fn artist(core: C<'_>, name: String, quiet: Option<bool>) -> Res<Value> {
    let core = core.clone();
    let backend = core.backend_or_err();
    let name = glyph_core::dedupe::primary_artist(&name);
    if name.is_empty() {
        return Err("no artist".into());
    }
    let is_quiet = quiet.unwrap_or(false);
    // Artist pages show in the sidebar next to the lists.
    if !is_quiet {
        {
            let mut st = core.st();
            st.library.push_recent_artist_page(&name, None);
            st.library.record_use(&glyph_core::Library::artist_id(&name), 0.25, now_s());
        }
        core.library_changed_soon();
    }
    let lang = core.st().config.resolved_language().to_string();
    let data_saver = core.st().config.storage.data_saver;
    let cache_key = format!("v6|{}|{lang}|ds={}", name.to_lowercase(), u8::from(data_saver));
    let cached = artist_pages().get(&cache_key).filter(|(age, _)| *age < ARTIST_KEEP_S);
    if let Some((age, v)) = &cached {
        if *age < ARTIST_FRESH_S {
            return Ok(v.clone());
        }
        core.emit("artist", v.clone());
    }
    let refresh = cached.is_some();
    let suppress_partial = refresh || is_quiet;
    // Offline or still starting: the older copy is better than nothing.
    let b = match (backend, &cached) {
        (Ok(b), _) => b,
        (Err(_), Some((_, v))) => return Ok(v.clone()),
        (Err(e), None) => return Err(e),
    };
    let page = std::sync::Mutex::new(ArtistBuild {
        name: name.clone(),
        tracks: vec![],
        loading: true,
        songs_done: false,
        info_loading: true,
        info: None,
        stats: None,
        similar: vec![],
        similar_artists: vec![],
        releases: vec![],
        tags: vec![],
        links: vec![],
        total_songs: None,
        total_releases: None,
    });
    let lock = || page.lock().unwrap_or_else(|e| e.into_inner());
    // The server owns the complete artist catalog (popular + album tracks,
    // discography, related artists, service-based verification, total song
    // count) and caches/incrementally updates it for every app.
    let from_server = tokio::time::timeout(Duration::from_secs(10), b.artist_server(&name, &lang)).await.ok().flatten();
    let server_info = from_server.as_ref().map(|s| glyph_core::artist::ServerArtistInfo {
        bio: s.bio.clone(),
        url: s.url.clone(),
        photo: s.photo.clone(),
        photo_low: s.photo_low.clone(),
        photo_medium: s.photo_medium.clone(),
        banner: s.banner.clone(),
        banner_low: s.banner_low.clone(),
        banner_medium: s.banner_medium.clone(),
    });
    let (mut have_songs, mut have_stats, mut have_similar, mut have_releases) = (false, false, false, false);
    // The server's own picture links show at once (straight from the CDN)
    // while the sharp copies download into the cache.
    let mut shown_remote = false;
    if let Some(mut s) = from_server {
        // Seed persistent local verified cache (both true and false) from server.
        {
            let mut entries = Vec::with_capacity(2 + s.similar_artists.len());
            entries.push((name.to_lowercase(), s.verified));
            if !s.name.trim().is_empty() {
                entries.push((s.name.trim().to_lowercase(), s.verified));
            }
            for sim in &s.similar_artists {
                if let Some(v) = sim.verified {
                    let k = glyph_core::dedupe::primary_artist(&sim.name).to_lowercase();
                    if !k.is_empty() {
                        entries.push((k, v));
                    }
                }
            }
            put_verified_entries(entries);
        }
        b.apply_cached_ratings(&mut s.top);
        b.remember_ratings(&s.top);
        let mut p = lock();
        if !s.top.is_empty() {
            p.tracks = s.top;
            p.songs_done = true;
            p.loading = false;
            have_songs = true;
        }
        p.stats = Some(glyph_core::catalog::ArtistStats { fans: s.fans.unwrap_or(0), verified: s.verified });
        have_stats = true;
        if !s.tags.is_empty() {
            p.tags = s.tags;
        }
        if !s.links.is_empty() {
            p.links = s.links;
        }
        p.total_songs = s.total_songs;
        p.total_releases = s.total_releases;
        if p.info.is_none() {
            use glyph_protocol::images::{low_banner_url, low_quality_url, medium_banner_url, medium_quality_url};
            let web = |u: &Option<String>| u.as_deref().map(str::trim).filter(|u| u.starts_with("https://")).map(str::to_string);
            let photo_low = web(&s.photo_low).or_else(|| web(&s.photo).map(|u| low_quality_url(&u)));
            let banner_low = web(&s.banner_low).or_else(|| web(&s.banner).map(|u| low_banner_url(&u))).or_else(|| photo_low.clone());
            let (photo_medium, banner_medium) = if data_saver {
                (None, None)
            } else {
                let pm = web(&s.photo_medium).or_else(|| web(&s.photo).map(|u| medium_quality_url(&u)));
                let bm = web(&s.banner_medium).or_else(|| web(&s.banner).map(|u| medium_banner_url(&u))).or_else(|| pm.clone());
                (pm, bm)
            };
            shown_remote = banner_low.is_some() || banner_medium.is_some();
            // The text is known now too: it never waits for the pictures.
            if shown_remote || s.bio.as_deref().is_some_and(|b| !b.trim().is_empty()) {
                let url = s.url.clone().unwrap_or_default();
                let links: Vec<Value> = if url.is_empty() { vec![] } else { vec![json!({ "label": "Wikipedia", "url": url })] };
                p.info = Some(json!({
                    "name": name,
                    "bio": s.bio.clone().unwrap_or_default(),
                    "photo": Value::Null,
                    "photo_low": photo_low,
                    "photo_medium": photo_medium,
                    "banner": Value::Null,
                    "banner_low": banner_low,
                    "banner_medium": banner_medium,
                    "links": links,
                }));
            }
        }
        let similar: Vec<String> = s.similar.into_iter().filter(|n| !n.eq_ignore_ascii_case(&name)).collect();
        if !similar.is_empty() {
            p.similar = similar;
            have_similar = true;
        }
        let similar_artists: Vec<glyph_protocol::ArtistMetaItem> = s
            .similar_artists
            .into_iter()
            .filter(|a| !a.name.eq_ignore_ascii_case(&name))
            .collect();
        if !similar_artists.is_empty() {
            p.similar_artists = similar_artists;
        }
        if !s.releases.is_empty() {
            p.releases = s.releases.into_iter().map(|r| server_release(r, &name)).collect();
            have_releases = true;
        }
        drop(p);
        if have_songs || have_stats || have_similar || have_releases {
            // Also for a quiet preload (hover card): it waits for the text.
            artist_event(&core, &page, refresh);
        }
    }
    // Songs (direct/no-server fallback only): search + fill from releases when few hits came back.
    let songs = async {
        if have_songs {
            return;
        }
        let mut found: Vec<Track> = Vec::new();
        let mut stream = b.search(&name);
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(Some(ev)) = tokio::time::timeout(left, stream.next()).await else { break };
            match ev {
                SearchEvent::Results { tracks, .. } => {
                    let mut changed = false;
                    for tr in tracks {
                        let dup = found.iter().any(|x| glyph_core::dedupe::normalize_title(&x.title) == glyph_core::dedupe::normalize_title(&tr.title));
                        if glyph_core::dedupe::by_artist(&tr.artist, &name) && !dup {
                            found.push(tr);
                            changed = true;
                        }
                    }
                    if changed {
                        lock().tracks = found.clone();
                        artist_event(&core, &page, suppress_partial);
                    }
                }
                SearchEvent::Done => break,
                _ => {}
            }
        }
        // Pull unique songs from releases whenever search returned few songs (direct mode).
        if found.len() < 20 {
            if let Ok(releases) = b.artist_releases(&name).await {
                for r in releases.iter().take(12) {
                    let Ok(tracks) = b.release_tracks(r).await else { continue };
                    for tr in tracks {
                        let n = glyph_core::dedupe::normalize_title(&tr.title);
                        if !found.iter().any(|x| glyph_core::dedupe::normalize_title(&x.title) == n) {
                            found.push(tr);
                        }
                    }
                    if found.len() >= 40 {
                        break;
                    }
                }
            }
        }
        if found.is_empty() {
            let st = core.st();
            let mut push_local = |tr: &Track| {
                let n = glyph_core::dedupe::normalize_title(&tr.title);
                if glyph_core::dedupe::by_artist(&tr.artist, &name)
                    && !found.iter().any(|x| glyph_core::dedupe::normalize_title(&x.title) == n)
                {
                    found.push(tr.clone());
                }
            };
            for tr in &st.library.liked {
                push_local(tr);
            }
            for pl in &st.library.playlists {
                for tr in &pl.tracks {
                    push_local(tr);
                }
            }
            for item in &st.library.recent {
                if let Some(tr) = item.track() {
                    push_local(tr);
                }
            }
        }
        {
            let mut p = lock();
            if p.tracks.len() < found.len() {
                p.tracks = found;
            }
            p.songs_done = true;
            p.loading = false;
        }
        artist_event(&core, &page, suppress_partial);
    };
    let stats = async {
        if have_stats {
            return;
        }
        let local_follow = u64::from(core.st().library.is_following(&name));
        match b.artist_stats(&name).await {
            Ok(Some(mut s)) => {
                s.fans = s.fans.saturating_add(local_follow);
                lock().stats = Some(s);
                artist_event(&core, &page, suppress_partial);
            }
            _ if local_follow > 0 => {
                lock().stats = Some(glyph_core::catalog::ArtistStats { fans: local_follow, verified: false });
                artist_event(&core, &page, suppress_partial);
            }
            _ => {}
        }
    };
    let similar = async {
        if have_similar {
            return;
        }
        if let Ok(v) = b.similar_artists(&name).await {
            // The artist itself is never its own suggestion.
            lock().similar = v.into_iter().filter(|n| !n.eq_ignore_ascii_case(&name)).collect();
            artist_event(&core, &page, suppress_partial);
        }
    };
    let releases = async {
        if have_releases {
            return;
        }
        if let Ok(v) = b.artist_releases(&name).await {
            lock().releases = v;
            artist_event(&core, &page, suppress_partial);
        }
    };
    let info = async {
        // Phase 1: fast low-quality preview so the hero banner & portrait appear
        // almost immediately. Under Data Saver this is the only network fetch
        // (while any locally cached high-res files are still reused in Phase 2).
        if let Some(sa) = server_info.clone().filter(|_| !shown_remote) {
            if let Ok(low_info) = b.artist_info_low_with_server(sa).await {
                let photo_low = low_info.image_low.as_ref().map(|p| crate::host::asset_url(p));
                let banner_low = low_info.banner_low.as_ref().map(|p| crate::host::asset_url(p)).or_else(|| photo_low.clone());
                let links: Vec<Value> = if low_info.url.is_empty() { vec![] } else { vec![json!({ "label": "Wikipedia", "url": low_info.url })] };
                {
                    let mut p = lock();
                    p.info = Some(json!({
                        "name": name,
                        "bio": low_info.about,
                        "photo": Value::Null,
                        "photo_low": photo_low,
                        "banner": Value::Null,
                        "banner_low": banner_low,
                        "links": links,
                    }));
                }
                artist_event(&core, &page, suppress_partial);
            }
        }

        // Phase 2: full high-resolution photo & banner (under Data Saver this
        // never downloads high-res, but still surfaces locally cached high-res).
        let res = b.artist_info_with_server(&name, &lang, server_info).await;
        {
            let mut p = lock();
            p.info_loading = false;
            p.loading = !p.songs_done && p.tracks.is_empty();
            if let Ok(Some(i)) = res {
                let photo_low = i.image_low.as_ref().map(|p| crate::host::asset_url(p));
                let banner_low = i.banner_low.as_ref().map(|p| crate::host::asset_url(p)).or_else(|| photo_low.clone());
                let photo_medium = i.image_medium.as_ref().map(|p| crate::host::asset_url(p));
                let banner_medium = i.banner_medium.as_ref().map(|p| crate::host::asset_url(p));
                let photo = i.image.as_ref().map(|p| crate::host::asset_url(p)).or_else(|| photo_medium.clone()).or_else(|| photo_low.clone());
                let banner = i.banner.as_ref().map(|p| crate::host::asset_url(p)).or_else(|| photo.clone()).or_else(|| banner_medium.clone()).or_else(|| banner_low.clone());
                let links: Vec<Value> = if i.url.is_empty() { vec![] } else { vec![json!({ "label": "Wikipedia", "url": i.url })] };
                p.info = Some(json!({
                    "name": name,
                    "bio": i.about,
                    "photo": photo,
                    "photo_low": photo_low,
                    "photo_medium": photo_medium,
                    "banner": banner,
                    "banner_low": banner_low,
                    "banner_medium": banner_medium,
                    "links": links,
                }));
            }
        }
        artist_event(&core, &page, suppress_partial);
    };
    futures::join!(songs, stats, similar, releases, info);
    {
        let mut p = lock();
        p.loading = false;
        p.info_loading = false;
    }
    let mut v = lock().json();
    if let Some((_, old)) = &cached {
        preserve_cached_artist_info(&mut v, old);
    }
    // A page without songs (all lookups failed, offline) is not kept, and
    // never replaces an older one that had songs.
    if v["tracks"].as_array().is_some_and(|t| !t.is_empty()) {
        artist_pages().put(&cache_key, &v);
    } else if let Some((_, old)) = cached {
        return Ok(old);
    }
    if suppress_partial {
        core.emit("artist", v.clone());
    }
    Ok(v)
}

/// The artist's picture for tiles, without loading the page. `None`: none known.
pub async fn artist_photo(core: C<'_>, name: String) -> Res<Option<String>> {
    let b = core.backend_or_err()?;
    let lang = core.st().config.resolved_language().to_string();
    let name = glyph_core::dedupe::primary_artist(&name);
    Ok(b.artist_photo(&name, &lang).await.map_err(err)?.map(|p| crate::host::asset_url(&p)))
}

/// Low, medium, and high resolution cached artist portraits (`medium`/`high` are `null` under Data Saver).
pub async fn artist_photo_pair(core: C<'_>, name: String) -> Res<Value> {
    let b = core.backend_or_err()?;
    let lang = core.st().config.resolved_language().to_string();
    let name = glyph_core::dedupe::primary_artist(&name);
    let pair = b.artist_photo_pair(&name, &lang).await.map_err(err)?;
    Ok(json!({
        "low": pair.low.as_ref().map(|p| crate::host::asset_url(p)),
        "medium": pair.medium.as_ref().map(|p| crate::host::asset_url(p)),
        "high": pair.high.as_ref().map(|p| crate::host::asset_url(p)),
    }))
}

const VERIFIED_CACHE_FILE: &str = "artist-verified-v1.json";
const VERIFIED_TTL_S: u64 = 14 * 86_400;
const VERIFIED_MAX_ENTRIES: usize = 2000;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct VerifiedEntry {
    verified: bool,
    #[serde(default)]
    saved_at_s: u64,
}

fn verified_now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn verified_is_fresh(e: &VerifiedEntry, now: u64) -> bool {
    e.saved_at_s == 0 || now.saturating_sub(e.saved_at_s) < VERIFIED_TTL_S
}

fn verified_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, VerifiedEntry>> {
    static KNOWN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, VerifiedEntry>>> =
        std::sync::OnceLock::new();
    KNOWN.get_or_init(|| {
        let path = glyph_core::paths::cache_dir().join(VERIFIED_CACHE_FILE);
        let now = verified_now_s();
        let mut map: std::collections::HashMap<String, VerifiedEntry> =
            glyph_core::paths::read_json(&path).unwrap_or_default();
        map.retain(|_, v| verified_is_fresh(v, now));
        std::sync::Mutex::new(map)
    })
}

fn get_verified_entry(key: &str) -> Option<bool> {
    let now = verified_now_s();
    verified_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
        .filter(|e| verified_is_fresh(e, now))
        .map(|e| e.verified)
}

fn put_verified_entries(entries: Vec<(String, bool)>) {
    if entries.is_empty() {
        return;
    }
    let now = verified_now_s();
    let snap: Option<std::collections::HashMap<String, VerifiedEntry>> = {
        let mut k = verified_cache().lock().unwrap_or_else(|e| e.into_inner());
        let mut dirty = false;
        for (key, verified) in entries {
            if key.is_empty() {
                continue;
            }
            let unchanged = k.get(&key).is_some_and(|e| e.verified == verified && verified_is_fresh(e, now));
            if !unchanged {
                k.insert(key, VerifiedEntry { verified, saved_at_s: now });
                dirty = true;
            }
        }
        if dirty {
            k.retain(|_, v| verified_is_fresh(v, now));
            if k.len() > VERIFIED_MAX_ENTRIES {
                let mut by_age: Vec<(String, u64)> = k.iter().map(|(key, v)| (key.clone(), v.saved_at_s)).collect();
                by_age.sort_by_key(|(_, ts)| *ts);
                let drop_n = k.len() - VERIFIED_MAX_ENTRIES;
                for (key, _) in by_age.into_iter().take(drop_n) {
                    k.remove(&key);
                }
            }
            Some(k.clone())
        } else {
            None
        }
    };
    if let Some(snap) = snap {
        let path = glyph_core::paths::cache_dir().join(VERIFIED_CACHE_FILE);
        std::thread::spawn(move || {
            let _ = glyph_core::paths::write_json(&path, &snap);
        });
    }
}

/// Drops cached artist-verification lookups under memory pressure (disk cache stays intact).
pub(crate) fn trim_verified_cache(aggressive: bool) {
    let mut k = verified_cache().lock().unwrap_or_else(|e| e.into_inner());
    if aggressive || k.len() > 512 {
        k.clear();
        k.shrink_to_fit();
    }
}

/// Batch service-based artist verification + portrait lookup. Uses the server's
/// `/v1/artists/meta` as the single source of truth; transient errors (`None`)
/// are never cached as `false`, while definitive `true`/`false` answers persist locally.
pub async fn artists_meta(core: C<'_>, names: Vec<String>) -> Res<Vec<glyph_protocol::ArtistMetaItem>> {
    let mut cleaned: Vec<(String, String)> = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();
    for raw in names {
        let who = glyph_core::dedupe::primary_artist(&raw);
        let key = who.to_lowercase();
        if !key.is_empty() && seen_keys.insert(key.clone()) {
            cleaned.push((who, key));
        }
    }
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }

    let mut out: Vec<glyph_protocol::ArtistMetaItem> = Vec::with_capacity(cleaned.len());
    let mut missing: Vec<String> = Vec::new();
    let now = verified_now_s();
    {
        let k = verified_cache().lock().unwrap_or_else(|e| e.into_inner());
        for (who, key) in &cleaned {
            if let Some(v) = k.get(key).filter(|e| verified_is_fresh(e, now)).map(|e| e.verified) {
                out.push(glyph_protocol::ArtistMetaItem { name: who.clone(), photo: None, photo_low: None, photo_medium: None, verified: Some(v) });
            } else {
                missing.push(who.clone());
            }
        }
    }
    if missing.is_empty() {
        return Ok(out);
    }

    let data_saver = core.st().config.storage.data_saver;
    let b = core.backend_or_err()?;
    let mut fetched = b.artists_meta(missing).await.map_err(err)?;
    let mut to_save = Vec::new();
    for item in &mut fetched {
        if let Some(u) = item.photo.as_deref() {
            let high = glyph_protocol::images::high_quality_url(u);
            let low = item
                .photo_low
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| glyph_protocol::images::low_quality_url(&high));
            let medium = item
                .photo_medium
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| glyph_protocol::images::medium_quality_url(&high));
            item.photo_low = Some(low.clone());
            item.photo_medium = Some(if data_saver { low.clone() } else { medium });
            item.photo = Some(if data_saver { low } else { high });
        }
        if let Some(v) = item.verified {
            let key = glyph_core::dedupe::primary_artist(&item.name).to_lowercase();
            if !key.is_empty() {
                to_save.push((key, v));
            }
        }
    }
    put_verified_entries(to_save);
    out.extend(fetched);
    Ok(out)
}

/// Is the artist verified? Uses the same server-backed batch lookup + persistent cache.
pub async fn artist_verified(core: C<'_>, name: String) -> Res<bool> {
    let who = glyph_core::dedupe::primary_artist(&name);
    let key = who.to_lowercase();
    if key.is_empty() {
        return Ok(false);
    }
    if let Some(v) = get_verified_entry(&key) {
        return Ok(v);
    }
    let items = artists_meta(core, vec![who]).await?;
    Ok(items.into_iter().next().and_then(|i| i.verified).unwrap_or(false))
}

/// Batch-checks which tracks are currently marked unavailable globally.
pub async fn unavailable_tracks(core: C<'_>, tracks: Vec<Track>) -> Vec<String> {
    core.query_unavailable(tracks).await
}

/// Returns the locally cached set of unavailable track keys (for initial UI hydrate).
pub fn unavailable_state(core: C<'_>) -> Vec<String> {
    core.unavailable_keys()
}

/// The songs of an album: from the catalog, else a search for "artist album".
/// The songs of an album; kept a week (`album_pages`), and an older copy is
/// used when the lookup finds nothing (offline, a service down).
pub async fn album(core: C<'_>, title: String, artist: String) -> Res<Vec<Track>> {
    let artist = glyph_core::dedupe::primary_artist(&artist);
    let key = format!("{}|{}", title.trim().to_lowercase(), artist.trim().to_lowercase());
    let cached: Option<(u64, Vec<Track>)> = album_pages()
        .get(&key)
        .and_then(|(age, v)| Some((age, serde_json::from_value::<Vec<Track>>(v).ok()?)))
        .filter(|(_, t)| !t.is_empty());
    if let Some((age, tracks)) = &cached {
        if *age < ALBUM_FRESH_S {
            return Ok(tracks.clone());
        }
    }
    match album_lookup(core, &title, &artist).await {
        Ok(found) if !found.is_empty() => {
            album_pages().put(&key, &json!(found));
            Ok(found)
        }
        other => match cached {
            Some((_, tracks)) => Ok(tracks),
            None => other,
        },
    }
}

async fn album_lookup(core: C<'_>, title: &str, artist: &str) -> Res<Vec<Track>> {
    let b = core.backend_or_err()?;
    let (title, artist) = (title.to_string(), artist.to_string());
    // The server's cached discography first; the catalog itself when it has none.
    let lang = core.st().config.resolved_language().to_string();
    let from_server: Vec<Release> = tokio::time::timeout(Duration::from_secs(4), b.artist_server(&artist, &lang))
        .await
        .ok()
        .flatten()
        .map(|s| s.releases.into_iter().map(|r| server_release(r, &artist)).collect())
        .unwrap_or_default();
    let releases = if from_server.iter().any(|r| r.title.eq_ignore_ascii_case(&title)) {
        from_server
    } else {
        b.artist_releases(&artist).await.unwrap_or_default()
    };
    if let Some(r) = releases.iter().find(|r| r.title.eq_ignore_ascii_case(&title)) {
        if let Ok(tracks) = b.release_tracks(r).await {
            if !tracks.is_empty() {
                return Ok(tracks);
            }
        }
    }
    let mut stream = b.search(&format!("{artist} {title}"));
    let mut found: Vec<Track> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok(Some(ev)) = tokio::time::timeout(left, stream.next()).await else { break };
        match ev {
            SearchEvent::Results { tracks, .. } => {
                for t in tracks {
                    if t.album.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&title)) && glyph_core::dedupe::by_artist(&t.artist, &artist) {
                        let n = glyph_core::dedupe::normalize_title(&t.title);
                        if !found.iter().any(|x| glyph_core::dedupe::normalize_title(&x.title) == n) {
                            found.push(t);
                        }
                    }
                }
            }
            SearchEvent::Done => break,
            _ => {}
        }
    }
    Ok(found)
}

pub async fn lyrics(core: C<'_>, track: Track) -> Res<Option<Value>> {
    let b = core.backend_or_err()?;
    let offset = core.st().library.lyrics_offset(&track);
    Ok(b.lyrics(&track).await.map_err(err)?.map(|l| dto::lyrics(&l, offset)))
}

/// A cover already on this device (downloaded songs, local files, the cover
/// cache). Never waits for the network, so the UI asks it before queueing.
pub fn cover_local(core: C, track: Track) -> Option<String> {
    let b = core.backend()?;
    b.cover_on_disk(&track).map(|p| p.to_string_lossy().into_owned())
}

/// Low, medium, and high resolution covers already cached on disk (zero network).
pub fn cover_local_pair(core: C, track: Track) -> Value {
    let pair = core.backend().map(|b| b.cover_pair_on_disk(&track)).unwrap_or_default();
    json!({
        "low": pair.low.map(|p| p.to_string_lossy().into_owned()),
        "medium": pair.medium.map(|p| p.to_string_lossy().into_owned()),
        "high": pair.high.map(|p| p.to_string_lossy().into_owned()),
    })
}

/// Error text when the server asked us to slow down: `cover_busy:<ms>`. The UI
/// then tries again quietly after that time instead of showing "no cover".
pub const COVER_BUSY: &str = "cover_busy";

fn finish_cover_res(core: C<'_>, track: &Track, res: glyph_core::cover::CoverResult) -> String {
    if res.album.is_some() || res.cover_url.is_some() {
        let changed = {
            let mut st = core.st();
            st.library.backfill_track_meta(track, res.album.as_deref(), res.cover_url.as_deref())
        };
        if changed {
            core.library_changed_soon();
        }
    }
    res.path.to_string_lossy().into_owned()
}

pub async fn cover_path(core: C<'_>, track: Track) -> Res<Option<String>> {
    let b = core.backend_or_err()?;
    let Some(res) = b.cover_with_meta(&track).await.map_err(err)? else {
        if let Some(wait) = b.covers_busy_for() {
            return Err(format!("{COVER_BUSY}:{}", wait.as_millis()));
        }
        return Ok(None);
    };
    Ok(Some(finish_cover_res(core, &track, res)))
}

/// Fast low-quality cover (~200 px) for immediate display and Data Saver.
pub async fn cover_low_path(core: C<'_>, track: Track) -> Res<Option<String>> {
    let b = core.backend_or_err()?;
    let Some(res) = b.cover_low_with_meta(&track).await.map_err(err)? else {
        if let Some(wait) = b.covers_busy_for() {
            return Err(format!("{COVER_BUSY}:{}", wait.as_millis()));
        }
        return Ok(None);
    };
    Ok(Some(finish_cover_res(core, &track, res)))
}

/// Medium-quality cover (~512 px) loaded between low and high. Returns `None` under Data Saver.
pub async fn cover_medium_path(core: C<'_>, track: Track) -> Res<Option<String>> {
    if core.st().config.storage.data_saver {
        return Ok(None);
    }
    let b = core.backend_or_err()?;
    let Some(res) = b.cover_medium_with_meta(&track).await.map_err(err)? else {
        if let Some(wait) = b.covers_busy_for() {
            return Err(format!("{COVER_BUSY}:{}", wait.as_millis()));
        }
        return Ok(None);
    };
    Ok(Some(finish_cover_res(core, &track, res)))
}

/// High-quality cover (up to 1000 px). Returns `None` under Data Saver.
pub async fn cover_high_path(core: C<'_>, track: Track) -> Res<Option<String>> {
    if core.st().config.storage.data_saver {
        return Ok(None);
    }
    let b = core.backend_or_err()?;
    let Some(res) = b.cover_high_with_meta(&track).await.map_err(err)? else {
        if let Some(wait) = b.covers_busy_for() {
            return Err(format!("{COVER_BUSY}:{}", wait.as_millis()));
        }
        return Ok(None);
    };
    Ok(Some(finish_cover_res(core, &track, res)))
}

pub async fn track_album(core: C<'_>, track: Track) -> Res<Option<String>> {
    let b = core.backend_or_err()?;
    let Some((cover_url, album)) = b.resolve_track_meta(&track).await.map_err(err)? else {
        return Ok(None);
    };
    let changed = {
        let mut st = core.st();
        st.library.backfill_track_meta(&track, album.as_deref(), cover_url.as_deref())
    };
    if changed {
        core.library_changed_soon();
    }
    Ok(album)
}

// ---- settings, system ----

/// Applies `cfg` to in-memory state, player, theme icon, disk, UI events, and backend sync.
pub(crate) async fn commit_config(core: &Arc<Core>, mut cfg: Config, preserve_player_controls: bool) -> Res {
    let (stats_was, shuffle_was, taste_was, community_was) = {
        let mut st = core.st();
        let was = (
            st.config.stats.enabled,
            st.config.playback.shuffle,
            st.config.taste.clone(),
            st.config.sharing.community_charts,
        );
        if preserve_player_controls {
            // Volume, shuffle and repeat are the player's own: the UI's copy may be older.
            cfg.player.volume = st.config.player.volume;
            cfg.player.shuffle = st.config.player.shuffle;
            cfg.player.repeat = st.config.player.repeat.clone();
        }
        // What this device keeps for itself (Settings > Account > Sync).
        glyph_core::settings_sync::update_kept(&mut cfg, &st.config);
        st.config = cfg.clone();
        was
    };
    if shuffle_was != cfg.playback.shuffle {
        core.apply_shuffle_style();
    }
    if stats_was != cfg.stats.enabled {
        crate::discover::on_stats_toggle(core, cfg.stats.enabled);
    }
    if taste_was != cfg.taste {
        crate::taste::on_taste_config_changed(core, &taste_was, &cfg.taste);
    }
    on_community_toggle(core, community_was, cfg.sharing.community_charts);
    crate::settings::apply_to_player(core, &cfg);
    core.config_changed();
    crate::theme_icon::sync_host_icon(core);
    if let Some(b) = core.backend() {
        b.set_config(cfg).await.map_err(err)?;
    }
    Ok(())
}

pub async fn set_config(core: C<'_>, config: Value) -> Res {
    let cfg: Config = serde_json::from_value(config).map_err(err)?;
    commit_config(core, cfg, true).await
}

pub fn output_devices() -> Vec<String> {
    glyph_audio::PlayerController::output_devices()
}

/// The outputs with their kind: `[{ name, kind }]`, kind = "speaker",
/// "bluetooth", "wired", "usb", "hdmi" or "other".
pub fn audio_outputs() -> Value {
    Value::Array(
        glyph_audio::PlayerController::outputs()
            .into_iter()
            .map(|o| json!({ "name": o.name, "kind": o.kind.as_str() }))
            .collect(),
    )
}

pub fn open_url(url: String) -> Res {
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:") || url.starts_with("sms:")) {
        return Err("unsupported link".into());
    }
    crate::host::get().open_url(&url)
}

/// Hands `text` to the system share sheet (phone share menu, "More").
pub fn share_system(text: String, title: Option<String>) -> Res {
    crate::host::get().share_text(&text, title.as_deref())
}

/// Puts `text` on the clipboard (phone share menu, "Copy link").
pub fn copy_text(text: String) -> Res {
    crate::host::get().write_clipboard(&text)
}

pub fn reveal_data_dir() -> Res {
    crate::host::get().open_path(&glyph_core::paths::data_dir())
}

pub fn downloaded_bytes(core: C, tracks: Vec<Track>) -> u64 {
    core.backend().map_or(0, |b| b.downloaded_bytes(&tracks))
}

// ---- mcp ----

pub async fn mcp_server_token(core: C<'_>, name: Option<String>) -> Res {
    crate::mcp_tools::request_server_token(core, name).await;
    Ok(())
}

pub async fn mcp_sessions(core: C<'_>) -> Res<Vec<glyph_protocol::mcp::Session>> {
    crate::mcp_tools::sessions(core).await
}

pub async fn mcp_rename_session(core: C<'_>, id: String, name: String) -> Res<glyph_protocol::mcp::Session> {
    crate::mcp_tools::rename_session(core, id, name).await
}

pub async fn mcp_revoke_session(core: C<'_>, id: String) -> Res {
    crate::mcp_tools::revoke_session(core, id).await
}

pub async fn mcp_claim_oauth(core: C<'_>, id: String) -> Res<glyph_protocol::mcp::Approval> {
    crate::mcp_tools::claim_oauth(core, id).await
}

#[cfg(test)]
mod tests {
    use super::preserve_cached_artist_info;
    use serde_json::json;

    #[test]
    fn preserve_cached_artist_info_keeps_missing_fields_and_prefers_fresh() {
        let cached = json!({
            "name": "Daft Punk",
            "info": {
                "name": "Daft Punk",
                "bio": "French electronic duo.",
                "photo": "asset://photo.webp",
                "banner": "asset://banner.webp",
                "fans": 6900000,
                "links": [{ "label": "Wikipedia", "url": "https://en.wikipedia.org/wiki/Daft_Punk" }],
                "tags": ["electronic"]
            }
        });
        let mut fresh_missing = json!({
            "name": "Daft Punk",
            "info": {
                "name": "Daft Punk",
                "bio": null,
                "photo": null,
                "banner": null,
                "fans": null,
                "links": [],
                "tags": []
            }
        });
        preserve_cached_artist_info(&mut fresh_missing, &cached);
        assert_eq!(fresh_missing["info"]["photo"], json!("asset://photo.webp"));
        assert_eq!(fresh_missing["info"]["banner"], json!("asset://banner.webp"));
        assert_eq!(fresh_missing["info"]["bio"], json!("French electronic duo."));
        assert_eq!(fresh_missing["info"]["fans"], json!(6900000));
        assert_eq!(fresh_missing["info"]["tags"], json!(["electronic"]));

        let mut fresh_present = json!({
            "name": "Daft Punk",
            "info": {
                "name": "Daft Punk",
                "photo": "asset://new-photo.webp",
                "banner": "asset://new-banner.webp",
                "fans": 7000000
            }
        });
        preserve_cached_artist_info(&mut fresh_present, &cached);
        assert_eq!(fresh_present["info"]["photo"], json!("asset://new-photo.webp"));
        assert_eq!(fresh_present["info"]["banner"], json!("asset://new-banner.webp"));
        assert_eq!(fresh_present["info"]["fans"], json!(7000000));
    }
}

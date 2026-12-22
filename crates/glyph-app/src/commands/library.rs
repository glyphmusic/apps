//! Library mutations, listening history and community synchronization.

use super::artists::artist_pages;
use super::feeds::follow_changed;
use super::C;
use crate::controller::Core;
use glyph_core::{ListKey, SearchItem};
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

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
pub(super) fn sync_glyph_likes(core: &Arc<Core>) {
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
    playlist_create_from_mix(core, name, tracks, None, None)
}

pub fn playlist_create_from_mix(core: C, name: String, tracks: Vec<Track>, mix_id: Option<String>, mix_label: Option<String>) -> String {
    let origin = mix_id.and_then(|id| glyph_core::taste::MisfitPlace::of_mix(&id, mix_label.as_deref().unwrap_or_default())).map(|p| p.origin());
    let limit = glyph_core::library::playlist_track_limit();
    let over = tracks.len() > limit;
    let id = lib(&core, |l| {
        let playlist = l.create_playlist(&name);
        playlist.origin = origin;
        let id = playlist.id.clone();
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

/// Materialize a smart rule in one library event. Keep addition dates for retained songs.
pub fn playlist_set_smart_tracks(core: C, id: String, mut tracks: Vec<Track>) -> bool {
    use glyph_core::sync::track_id;
    let mut keys = HashSet::new();
    tracks.retain(|t| keys.insert(track_id(t)));
    tracks.truncate(glyph_core::library::playlist_track_limit());
    {
        let mut st = core.st();
        let Some(p) = st.library.playlist_mut(&id) else { return false };
        if p.collab.is_some() {
            return false;
        }
        if p.tracks.iter().map(track_id).eq(tracks.iter().map(track_id)) {
            return true;
        }
        let mut next = glyph_core::paths::now_ms();
        let mut dates = std::collections::BTreeMap::new();
        for track in &tracks {
            let key = track_id(track);
            let date = p.track_added_at.get(&key).copied().unwrap_or_else(|| {
                next = next.saturating_add(1);
                next
            });
            dates.insert(key, date);
        }
        p.track_added_by.retain(|key, _| dates.contains_key(key));
        p.track_added_at = dates;
        p.tracks = tracks;
    }
    core.library_changed();
    true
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
    playlist_remove_many(core, id, vec![index]);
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
    let enabled = core.st().config.taste.is_server_mode();
    lib(&core, |l| {
        let place = glyph_core::taste::MisfitPlace::of_origin(l.playlist(&id).and_then(|p| p.origin.as_deref()));
        let now = glyph_core::paths::now_unix();
        for i in indices {
            if let Some(place) = place.as_ref().filter(|_| enabled) {
                if let Some(track) = l.playlist(&id).and_then(|p| p.tracks.get(i)).cloned() {
                    l.taste.record_misfit(&track, place, glyph_protocol::taste::MisfitKind::Removed, now);
                }
            }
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
            let place = glyph_core::taste::MisfitPlace::of_origin(l.playlist(&id).and_then(|p| p.origin.as_deref()));
            if l.insert_into_playlist(&id, index, track.clone()) {
                if let Some(place) = place {
                    l.taste.undo_misfit_removal(&track, &place);
                }
            }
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
pub(super) fn sync_glyph_follows(core: &Arc<Core>) {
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
    {
        let mut st = core.st();
        st.library.push_recent_list(list.clone());
        // Opening a list counts a little for its place in the sidebar.
        st.library.record_list_use(&list, 0.25, glyph_core::paths::now_unix());
    }
    // Both live in the small activity file: no full save for an opened list.
    core.listening_changed_soon();
    core.emit_library();
}

pub fn search_history_add(core: C, item: SearchItem) {
    if crate::private::active() {
        return;
    }
    lib(&core, |l| match item {
        SearchItem::Song { track } => l.push_search(track),
        SearchItem::Artist { name, track } => l.push_search_artist(&name, track),
        SearchItem::Query { text } => l.push_search_query(&text),
    });
}

pub fn search_history_remove(core: C, index: usize) {
    lib(&core, |l| l.remove_search(index));
}

pub async fn playlist_saves(core: C<'_>, keys: Vec<String>, on: Option<bool>) -> super::Res<Value> {
    core.backend_or_err()?.playlist_saves(keys, on).await.map_err(super::err)
}

pub async fn playlist_check_feedback(core: C<'_>, keys: Vec<String>, vote: Option<i8>) -> super::Res<Value> {
    let allowed = {
        let st = core.st();
        st.config.taste.is_server_mode() && !st.config.storage.data_saver
    };
    if !allowed || crate::storage::is_offline() {
        return Err("offline".into());
    }
    core.backend_or_err()?.playlist_check_feedback(keys, vote).await.map_err(super::err)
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
    if crate::storage::is_offline() || query.trim().len() < 2 || track.id.starts_with("local:") || !crate::private::counts_late(&track) {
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

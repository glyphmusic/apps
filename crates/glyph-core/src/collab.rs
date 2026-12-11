//! Shared (collaborative) playlists: playlists of other people I joined are
//! mirrored into the library (id `collab:{owner_id}:{id}`, never synced);
//! my own shared playlists get a `collab` marker with role `owner`.

use crate::library::{CollabRef, Playlist};
use crate::server_client::{CollabList, CollabPlaylist};
use crate::Library;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// The list is read at most this often during sync rounds (unless forced).
pub const EVERY_MS: u64 = 60 * 1000;

static LAST: AtomicU64 = AtomicU64::new(0);
static FORCE: AtomicBool = AtomicBool::new(false);

/// Summaries seen at the last successful fetch, to fetch only changed playlists.
fn seen() -> &'static Mutex<BTreeMap<String, String>> {
    static S: OnceLock<Mutex<BTreeMap<String, String>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// What one fetch brought: the list plus the joined playlists that changed.
#[derive(Debug, Clone, Default)]
pub struct CollabMirror {
    pub list: CollabList,
    /// Fresh copies of joined playlists (only the changed ones).
    pub fetched: Vec<CollabPlaylist>,
    pub my_id: String,
    pub my_handle: String,
}

/// Library id of a joined playlist.
pub fn mirror_id(owner_id: &str, id: &str) -> String {
    format!("collab:{owner_id}:{id}")
}

/// The next sync round reads the list again (and every joined playlist).
pub fn request_refresh() {
    FORCE.store(true, Ordering::Relaxed);
    seen().lock().unwrap().clear();
}

/// Time to read the list again in this sync round.
pub fn due(now: u64) -> bool {
    FORCE.load(Ordering::Relaxed) || now.saturating_sub(LAST.load(Ordering::Relaxed)) >= EVERY_MS
}

pub fn mark_fetched(now: u64) {
    LAST.store(now, Ordering::Relaxed);
    FORCE.store(false, Ordering::Relaxed);
}

fn summary_key(owner_id: &str, id: &str) -> String {
    format!("{owner_id}:{id}")
}

/// Joined playlists whose summary changed since the last fetch (`all`: every one).
pub fn changed(list: &CollabList, all: bool) -> Vec<(String, String)> {
    let seen = seen().lock().unwrap();
    list.playlists
        .iter()
        .filter(|s| all || seen.get(&summary_key(&s.owner.id, &s.id)) != Some(&summary_sig(s)))
        .map(|s| (s.owner.handle.clone(), s.id.clone()))
        .collect()
}

fn summary_sig(s: &crate::server_client::CollabSummary) -> String {
    format!("{}|{}|{}|{}", s.name, s.songs, s.cover.as_deref().unwrap_or(""), s.members)
}

/// Remembers a joined playlist as fetched (summary from the list).
pub fn remember(list: &CollabList, owner_id: &str, id: &str) {
    if let Some(s) = list.playlists.iter().find(|s| s.owner.id == owner_id && s.id == id) {
        seen().lock().unwrap().insert(summary_key(owner_id, id), summary_sig(s));
    }
}

/// Forget joined playlists no longer listed.
pub fn prune_seen(list: &CollabList) {
    let keep: BTreeSet<String> = list.playlists.iter().map(|s| summary_key(&s.owner.id, &s.id)).collect();
    seen().lock().unwrap().retain(|k, _| keep.contains(k));
}

/// A joined playlist as a library playlist.
pub fn to_playlist(p: &CollabPlaylist, old: Option<&Playlist>) -> Playlist {
    let mut tracks = p.tracks.clone();
    tracks.truncate(crate::library::playlist_track_limit());
    let present: BTreeSet<String> = tracks.iter().map(crate::sync::track_id).collect();
    let mut added_at = p.added_at.clone();
    added_at.retain(|k, _| present.contains(k));
    let mut added_by = p.added_by.clone();
    added_by.retain(|k, by| present.contains(k) && !by.is_empty());
    Playlist {
        local_only: false,
        created_at: p.created_at.or_else(|| old.and_then(|o| o.created_at)),
        id: mirror_id(&p.owner.id, &p.id),
        name: if p.name.trim().is_empty() { old.map(|o| o.name.clone()).unwrap_or_else(|| "Playlist".into()) } else { crate::library::clean_playlist_name(&p.name) },
        tracks,
        origin: None,
        cover: old.and_then(|o| o.cover.clone()),
        auto_download: old.is_some_and(|o| o.auto_download),
        shared_by: Some(p.owner.handle.clone()),
        track_added_at: added_at,
        description: crate::library::clean_description(&p.description),
        track_added_by: added_by,
        collab: Some(CollabRef { owner: p.owner.handle.clone(), owner_id: p.owner.id.clone(), id: p.id.clone(), role: "member".into() }),
    }
}

/// Puts a fetch into the library. Returns `true` when something changed.
pub fn apply(lib: &mut Library, m: &CollabMirror) -> bool {
    let before = lib.playlists.clone();
    // Joined playlists.
    let listed: BTreeSet<String> = m.list.playlists.iter().map(|s| mirror_id(&s.owner.id, &s.id)).collect();
    lib.playlists.retain(|p| !p.is_collab_member() || listed.contains(&p.id));
    for p in &m.fetched {
        let id = mirror_id(&p.owner.id, &p.id);
        if !listed.contains(&id) {
            continue;
        }
        let pos = lib.playlists.iter().position(|x| x.id == id);
        if !p.ready && pos.is_some() {
            // No readable copy yet: keep what is here.
            continue;
        }
        let pl = to_playlist(p, pos.map(|i| &lib.playlists[i]));
        match pos {
            Some(i) => lib.playlists[i] = pl,
            None => lib.playlists.push(pl),
        }
    }
    // Listed but never fetched (the fetch failed): a placeholder from the summary.
    for s in &m.list.playlists {
        let id = mirror_id(&s.owner.id, &s.id);
        if lib.playlist(&id).is_none() && !m.fetched.iter().any(|p| p.owner.id == s.owner.id && p.id == s.id) {
            let placeholder = CollabPlaylist { owner: s.owner.clone(), id: s.id.clone(), name: s.name.clone(), role: "member".into(), ..Default::default() };
            lib.playlists.push(to_playlist(&placeholder, None));
        }
    }
    // My own shared playlists.
    let owned: BTreeSet<&str> = m.list.owned.iter().map(String::as_str).collect();
    for p in lib.playlists.iter_mut().filter(|p| !p.is_collab_member()) {
        p.collab = owned.contains(p.id.as_str()).then(|| CollabRef {
            owner: m.my_handle.clone(),
            owner_id: m.my_id.clone(),
            id: p.id.clone(),
            role: "owner".into(),
        });
    }
    lib.playlists != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_client::{CollabSummary, Person};

    fn person(id: &str) -> Person {
        Person { id: id.into(), handle: format!("h{id}"), avatar: None }
    }

    #[test]
    fn mirrors_joined_marks_owned_and_drops_left() {
        let mut lib = Library::default();
        let mine = lib.create_playlist("Mine").id.clone();
        let list = CollabList {
            playlists: vec![CollabSummary { owner: person("o1"), id: "p1".into(), name: "Theirs".into(), songs: 0, members: 1, role: "member".into(), cover: None }],
            invites: vec![],
            owned: vec![mine.clone()],
        };
        let fetched = vec![CollabPlaylist { owner: person("o1"), id: "p1".into(), name: "Theirs".into(), role: "member".into(), ready: true, ..Default::default() }];
        let m = CollabMirror { list, fetched, my_id: "me".into(), my_handle: "me".into() };
        assert!(apply(&mut lib, &m));
        let joined = lib.playlist(&mirror_id("o1", "p1")).unwrap();
        assert!(joined.is_collab_member());
        assert_eq!(lib.playlist(&mine).unwrap().collab.as_ref().unwrap().role, "owner");
        let gone = CollabMirror { list: CollabList::default(), fetched: vec![], my_id: "me".into(), my_handle: "me".into() };
        assert!(apply(&mut lib, &gone));
        assert!(lib.playlist(&mirror_id("o1", "p1")).is_none());
        assert!(lib.playlist(&mine).unwrap().collab.is_none());
    }
}

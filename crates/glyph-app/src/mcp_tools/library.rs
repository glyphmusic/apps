//! Library, playlist, lyrics, listening history and sharing tools.

use super::{fail, find_ref, key, list_of, ok, play_all, refs_of, song, track_json, tracks_json};
use crate::controller::Core;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::sync::Arc;

/// A picture an assistant sends for a playlist cover, as the data URL
/// `storage::playlist_set_cover` takes; checked the same way first.
fn checked_cover(input: &str) -> Result<String, String> {
    let b64 = match input.split_once(";base64,") {
        Some((head, b64)) if head.starts_with("data:image/") => b64,
        Some(_) => return Err("cover must be a picture (data:image/...;base64,...).".into()),
        None => input,
    };
    let bytes = crate::account::b64_decode(b64.trim()).ok_or("cover is not valid base64.")?;
    if bytes.len() > 512 * 1024 {
        return Err("The picture is larger than 512 KB.".into());
    }
    match image::load_from_memory(&bytes) {
        Ok(img) if img.width() <= 1024 && img.height() <= 1024 => {}
        Ok(_) => return Err("The picture is larger than 1024x1024.".into()),
        Err(_) => return Err("The picture could not be read (use PNG, JPEG or WebP).".into()),
    }
    Ok(format!("data:image/png;base64,{}", b64.trim()))
}

pub(super) fn recent_songs(core: &Arc<Core>, args: &Value) -> Value {
    let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
    let songs: Vec<Track> = core.st().library.recent_tracks().take(limit).cloned().collect();
    ok(json!({ "songs": tracks_json(core, &songs) }))
}

pub(super) fn list_followed(core: &Arc<Core>) -> Value {
    let artists: Vec<String> = core.st().library.followed.iter().map(|f| f.name.clone()).collect();
    ok(json!({ "artists": artists }))
}

pub(super) fn follow_artist(core: &Arc<Core>, args: &Value) -> Value {
    let name = args["name"].as_str().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return fail("name is empty");
    }
    let want = args["follow"].as_bool().unwrap_or(true);
    crate::commands::set_follow(core, name.clone(), want);
    ok(json!({ "artist": name, "following": want }))
}

pub(super) fn list_playlists(core: &Arc<Core>) -> Value {
    // `tr` takes the state lock itself: before ours, or Glyph freezes.
    let liked = crate::i18n::tr(core, "library.liked");
    let st = core.st();
    let mut v = vec![json!({ "id": "liked", "name": liked, "songs": st.library.liked.len(), "cover": null })];
    v.extend(st.library.playlists.iter().map(|p| json!({ "id": p.id, "name": p.name, "songs": p.tracks.len(), "cover": p.cover.clone() })));
    ok(json!({ "playlists": v }))
}

pub(super) fn playlist(core: &Arc<Core>, name: &str, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("");
    let Some((title, tracks)) = list_of(core, id) else { return fail(format!("No playlist {id}.")) };
    if name == "get_playlist" {
        let songs = tracks_json(core, &tracks[..tracks.len().min(500)]);
        ok(json!({ "id": id, "name": title, "songs": songs, "total": tracks.len() }))
    } else if tracks.is_empty() {
        fail("The playlist is empty.")
    } else {
        play_all(core, tracks, args["shuffle"].as_bool().unwrap_or(false), Some(title.clone()));
        ok(json!(format!("Playing {title}.")))
    }
}

pub(super) fn create_playlist(core: &Arc<Core>, args: &Value) -> Value {
    let name = glyph_core::library::clean_playlist_name(args["name"].as_str().unwrap_or(""));
    if name.is_empty() {
        return fail("name is empty");
    }
    let songs = refs_of(core, args);
    let id = {
        let mut st = core.st();
        let p = st.library.create_playlist(&name);
        p.tracks = songs.clone();
        p.id.clone()
    };
    core.library_changed();
    ok(json!({ "id": id, "name": name, "songs": songs.len() }))
}

pub(super) fn rename_playlist(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("").to_string();
    let name = glyph_core::library::clean_playlist_name(args["name"].as_str().unwrap_or(""));
    if core.st().library.playlist(&id).is_none() || name.is_empty() {
        return fail("No such playlist or empty name.");
    }
    if crate::commands::is_member_playlist(core, &id) {
        return fail("Only the owner of this shared playlist can rename it.");
    }
    core.st().library.rename_playlist(&id, &name);
    core.library_changed();
    ok(json!({ "id": id, "name": name }))
}

pub(super) fn delete_playlist(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("").to_string();
    if core.st().library.playlist(&id).is_none() {
        return fail("No such playlist.");
    }
    if crate::commands::is_member_playlist(core, &id) {
        // A shared playlist of someone else: leave it.
        crate::commands::playlist_delete(core, id);
        return ok(json!("Left the shared playlist."));
    }
    core.st().library.delete_playlist(&id);
    core.library_changed();
    ok(json!("Deleted."))
}

pub(super) fn add_to_playlist(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("").to_string();
    if core.st().library.playlist(&id).is_none() {
        return fail("No such playlist.");
    }
    let songs = refs_of(core, args);
    if songs.is_empty() {
        return fail("No known song refs given.");
    }
    let n = if crate::commands::is_member_playlist(core, &id) {
        crate::commands::playlist_add(core, id.clone(), songs)
    } else {
        let n = {
            let mut st = core.st();
            songs.into_iter().filter(|t| st.library.add_to_playlist(&id, t.clone())).count()
        };
        core.library_changed();
        n
    };
    ok(json!(format!("Added {n} songs.")))
}

pub(super) fn remove_from_playlist(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("").to_string();
    let i = args["index"].as_u64().unwrap_or(u64::MAX) as usize;
    if core.st().library.playlist(&id).is_none_or(|p| i >= p.tracks.len()) {
        return fail("No such playlist or index.");
    }
    crate::commands::playlist_remove(core, id, i);
    ok(json!("Removed."))
}

pub(super) fn like(core: &Arc<Core>, name: &str, args: &Value) -> Value {
    let want = name == "like";
    let t = match args["ref"].as_str() {
        Some(r) => find_ref(core, r),
        None => core.st().current.clone(),
    };
    let Some(t) = t else { return fail("No such song.") };
    {
        let mut st = core.st();
        if st.library.is_liked(&t) != want {
            st.library.toggle_like(&t);
        }
    }
    core.library_changed();
    ok(json!({ "song": track_json(core, &t), "liked": want }))
}

pub(super) async fn get_lyrics(core: &Arc<Core>, args: &Value) -> Value {
    let Some(t) = core.st().current.clone() else { return fail("Nothing is playing.") };
    let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
    // `timed`: LRC with [mm:ss.xx] line and <mm:ss.xx> word stamps.
    let timed = args["timed"].as_bool().unwrap_or(false);
    let as_text = |l: &glyph_core::lyrics::Lyrics| {
        if timed && l.is_synced() {
            l.to_lrc()
        } else if l.synced.is_empty() {
            l.plain.clone().unwrap_or_default()
        } else {
            l.synced.iter().map(|x| x.text.clone()).collect::<Vec<_>>().join("
")
        }
    };
    let found = match b.lyrics(&t).await {
        Ok(Some(l)) => Some(l),
        _ => crate::plugins::first_lyrics(core),
    };
    match found {
        Some(l) => ok(json!({
            "title": t.title, "artist": t.artist, "duration_ms": t.duration_ms,
            "source": l.provider, "synced": l.is_synced(), "word_synced": l.has_word_sync(),
            "lyrics": as_text(&l),
        })),
        None => fail("No lyrics found for this song."),
    }
}

pub(super) fn set_lyrics(core: &Arc<Core>, args: &Value) -> Value {
    let text = args["lyrics"].as_str().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return fail("`lyrics` is empty.");
    }
    if text.len() > 128 * 1024 || text.lines().count() > 2000 || text.lines().any(|l| l.len() > 4000) {
        return fail("Lyrics are too long (at most 128 KiB, 2000 lines).");
    }
    let t = match args["ref"].as_str() {
        Some(r) => find_ref(core, r),
        None => core.st().current.clone(),
    };
    let Some(t) = t else { return fail("No such song (nothing is playing and no valid ref).") };
    let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
    let mut l = glyph_core::lyrics::Lyrics::from_user_text(&text);
    if l.synced.iter().any(|x| x.time_ms > 24 * 3600 * 1000) {
        return fail("A timestamp is out of range.");
    }
    l.provider = "AI".into();
    l.source_id = "ai".into();
    b.pin_lyrics(&t, &l);
    let ui_key = glyph_core::dedupe::ui_track_key(&t);
    let offset = core.st().library.lyrics_offset(&t);
    core.emit("lyrics", json!({ "key": ui_key, "lyrics": crate::dto::lyrics(&l, offset), "loading": false }));
    ok(json!({
        "song": track_json(core, &t),
        "lines": if l.is_synced() { l.synced.len() } else { l.plain.as_deref().map_or(0, |p| p.lines().count()) },
        "synced": l.is_synced(),
        "word_synced": l.has_word_sync(),
    }))
}

pub(super) fn listening_stats(core: &Arc<Core>, args: &Value) -> Value {
    use glyph_core::stats::{self, Range};
    if !core.st().config.stats.enabled {
        return fail("Listening statistics are turned off (Settings › Playback › Content).");
    }
    let range = match args["range"].as_str() {
        Some("last_month") => Range::LastMonth,
        Some("year") => Range::Year,
        Some("all") => Range::All,
        _ => Range::ThisMonth,
    };
    let s = core.st().library.stats.summary(range, stats::When::now());
    let artists: Vec<Value> = stats::top_artists(&s, 10).into_iter().map(|(n, a)| json!({ "artist": n, "minutes": a.ms / 60_000, "plays": a.plays })).collect();
    let songs: Vec<Value> = stats::top_tracks(&s, 10).into_iter().map(|x| json!({ "title": x.track.title, "artist": x.track.artist, "minutes": x.ms / 60_000, "plays": x.plays })).collect();
    ok(json!({ "minutes": s.ms / 60_000, "plays": s.plays, "skips": s.skips, "top_artists": artists, "top_songs": songs }))
}

pub(super) fn move_in_playlist(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("").to_string();
    let from = args["from"].as_u64().unwrap_or(u64::MAX) as usize;
    let to = args["to"].as_u64().unwrap_or(u64::MAX) as usize;
    let len = match core.st().library.playlist(&id) {
        Some(p) => p.tracks.len(),
        None => return fail("No such playlist."),
    };
    if from >= len || to >= len {
        return fail(format!("Index out of range ({len} songs)."));
    }
    crate::commands::playlist_move(core, id.clone(), from, to);
    ok(json!({ "id": id, "from": from, "to": to }))
}

pub(super) fn set_playlist_details(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("").to_string();
    if core.st().library.playlist(&id).is_none() {
        return fail("No such playlist (Liked Songs has no description or picture).");
    }
    if crate::commands::is_member_playlist(core, &id) {
        return fail("Only the owner of this shared playlist can change its details.");
    }
    let mut changed = Vec::new();
    if let Some(cover) = args["cover"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let data = match checked_cover(cover) {
            Ok(d) => d,
            Err(e) => return fail(e),
        };
        if let Err(e) = crate::storage::playlist_set_cover(core, id.clone(), data) {
            return fail(format!("The picture could not be saved: {e}"));
        }
        changed.push("cover");
    } else if args["remove_cover"].as_bool() == Some(true) {
        crate::storage::playlist_remove_cover(core, id.clone());
        changed.push("cover");
    }
    if let Some(text) = args["description"].as_str() {
        let text = glyph_core::library::clean_description(text);
        if let Some(p) = core.st().library.playlist_mut(&id) {
            p.description = text;
        }
        core.library_changed();
        changed.push("description");
    }
    if changed.is_empty() {
        return fail("Give description, cover or remove_cover.");
    }
    let (description, has_cover) = {
        let st = core.st();
        let p = st.library.playlist(&id);
        (p.map(|p| p.description.clone()), p.is_some_and(|p| p.cover.is_some()))
    };
    ok(json!({ "id": id, "changed": changed, "description": description, "has_cover": has_cover }))
}

pub(super) fn copy_playlist(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("");
    let Some((title, tracks)) = list_of(core, id) else { return fail(format!("No playlist {id}.")) };
    let name = args["name"].as_str().map(glyph_core::library::clean_playlist_name).filter(|n| !n.is_empty()).unwrap_or_else(|| {
        glyph_core::library::clean_playlist_name(&format!("{title} ({})", crate::i18n::tr(core, "playlist.copy_suffix")))
    });
    let n = tracks.len();
    let description = core.st().library.playlist(id).map(|p| p.description.clone()).unwrap_or_default();
    let new_id = crate::commands::playlist_create(core, name.clone(), tracks);
    if !description.is_empty() {
        if let Some(p) = core.st().library.playlist_mut(&new_id) {
            p.description = description;
        }
        core.library_changed();
    }
    ok(json!({ "id": new_id, "name": name, "songs": n }))
}

pub(super) fn merge_playlists(core: &Arc<Core>, args: &Value) -> Value {
    let ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
    if ids.is_empty() {
        return fail("ids is empty");
    }
    let mut songs: Vec<Track> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for id in &ids {
        let Some((_, tracks)) = list_of(core, id) else { return fail(format!("No playlist {id}.")) };
        songs.extend(tracks.into_iter().filter(|t| seen.insert(key(t))));
    }
    let into = args["into"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let (target, added) = match into {
        Some(target) => {
            if core.st().library.playlist(&target).is_none() {
                return fail(format!("No playlist {target} to merge into."));
            }
            let n = crate::commands::playlist_add(core, target.clone(), songs);
            (target, n)
        }
        None => {
            let name = glyph_core::library::clean_playlist_name(args["name"].as_str().unwrap_or(""));
            if name.is_empty() {
                return fail("Give `into` (a playlist id) or `name` for a new playlist.");
            }
            let n = songs.len();
            (crate::commands::playlist_create(core, name, songs), n)
        }
    };
    let mut deleted = Vec::new();
    if args["delete_sources"].as_bool() == Some(true) {
        for id in ids.iter().filter(|id| **id != target && id.as_str() != "liked" && id.as_str() != "recent") {
            crate::commands::playlist_delete(core, id.clone());
            deleted.push(id.clone());
        }
    }
    ok(json!({ "into": target, "added": added, "deleted": deleted }))
}

pub(super) fn remove_duplicates(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["id"].as_str().unwrap_or("").to_string();
    let dupes: Vec<usize> = {
        let st = core.st();
        let Some(p) = st.library.playlist(&id) else { return fail("No such playlist.") };
        let mut seen = std::collections::HashSet::new();
        p.tracks.iter().enumerate().filter(|(_, t)| !seen.insert(key(t))).map(|(i, _)| i).collect()
    };
    let n = dupes.len();
    crate::commands::playlist_remove_many(core, id.clone(), dupes);
    ok(json!({ "id": id, "removed": n }))
}

pub(super) fn list_saved_albums(core: &Arc<Core>) -> Value {
    let albums: Vec<Value> = core
        .st()
        .library
        .saved_albums
        .iter()
        .filter_map(|l| match l {
            glyph_core::ListKey::Album { title, artist, tracks, .. } => Some(json!({ "album": title, "artist": artist, "songs": tracks.len() })),
            _ => None,
        })
        .collect();
    ok(json!({ "albums": albums }))
}

pub(super) async fn save_album(core: &Arc<Core>, args: &Value) -> Value {
    let (title, artist) = (args["album"].as_str().unwrap_or("").trim().to_string(), args["artist"].as_str().unwrap_or("").trim().to_string());
    if title.is_empty() || artist.is_empty() {
        return fail("album and artist are needed");
    }
    let save = args["save"].as_bool().unwrap_or(true);
    let tracks = if save {
        match crate::commands::album(core, title.clone(), artist.clone()).await {
            Ok(t) if !t.is_empty() => t,
            _ => return fail(format!("No album \"{title}\" by {artist} found.")),
        }
    } else {
        Vec::new()
    };
    crate::commands::save_album(core, glyph_core::ListKey::Album { playlist_source: None, title: title.clone(), artist: artist.clone(), tracks }, save);
    ok(json!({ "album": title, "artist": artist, "saved": save }))
}

pub(super) fn list_hidden_artists(core: &Arc<Core>) -> Value {
    ok(json!({ "artists": core.st().library.hidden_artists.clone() }))
}

pub(super) fn hide_artist(core: &Arc<Core>, args: &Value) -> Value {
    let name = args["name"].as_str().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return fail("name is empty");
    }
    let hide = args["hide"].as_bool().unwrap_or(true);
    crate::commands::hide_artist(core, name.clone(), hide);
    ok(json!({ "artist": name, "hidden": hide }))
}

pub(super) fn clear_history(core: &Arc<Core>, args: &Value) -> Value {
    let what = args["what"].as_str().unwrap_or("all");
    let (played, searches) = match what {
        "played" => (true, false),
        "searches" => (false, true),
        "all" => (true, true),
        other => return fail(format!("Unknown `what` \"{other}\".")),
    };
    {
        let mut st = core.st();
        if played {
            st.library.recent.clear();
            st.library.recent_lists.clear();
            st.library.recent_artists.clear();
        }
        if searches {
            st.library.search_items.clear();
        }
    }
    core.library_changed();
    ok(json!({ "cleared": what }))
}

pub(super) async fn share_link(core: &Arc<Core>, args: &Value) -> Value {
    let link = if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let list = match id {
            "liked" => glyph_core::ListKey::Liked,
            id if core.st().library.playlist(id).is_some() => glyph_core::ListKey::Playlist { id: id.to_string() },
            _ => return fail(format!("No playlist {id}.")),
        };
        crate::discover::share(core, None, Some(list), Some(false)).await
    } else if let (Some(title), Some(artist)) = (
        args["album"].as_str().map(str::trim).filter(|s| !s.is_empty()),
        args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()),
    ) {
        let tracks = crate::commands::album(core, title.to_string(), artist.to_string()).await.unwrap_or_default();
        if tracks.is_empty() {
            return fail(format!("No album \"{title}\" by {artist} found."));
        }
        let list = glyph_core::ListKey::Album { playlist_source: None, title: title.to_string(), artist: artist.to_string(), tracks };
        crate::discover::share(core, None, Some(list), Some(false)).await
    } else if args["ref"].as_str().is_some() || args["query"].as_str().is_some() {
        match song(core, args).await {
            Some(t) => crate::discover::share(core, Some(t), None, Some(false)).await,
            None => return fail("No such song (give a ref from another answer, or a query)."),
        }
    } else if let Some(artist) = args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        crate::discover::copy_artist_link(core, artist.to_string(), Some(false)).await
    } else {
        return fail("Give ref/query, playlist_id, album + artist, or artist.");
    };
    match link {
        Ok(l) if !l.is_empty() => ok(json!({ "link": l })),
        Ok(_) => fail("Glyph could not make a link for this."),
        Err(e) => fail(e),
    }
}

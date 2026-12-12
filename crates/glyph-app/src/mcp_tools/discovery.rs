//! Search, recommendations, new releases and related music.

use super::{fail, ok, play_all, search, tracks_json};
use crate::controller::Core;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) async fn find_songs(core: &Arc<Core>, args: &Value) -> Value {
    let q = args["query"].as_str().unwrap_or("").trim().to_string();
    if q.is_empty() {
        return fail("query is empty");
    }
    let limit = args["limit"].as_u64().unwrap_or(10).clamp(1, 50) as usize;
    let found = search(core, &q, limit).await;
    ok(json!({ "songs": tracks_json(core, &found) }))
}

pub(super) async fn get_recommendations(core: &Arc<Core>, args: &Value) -> Value {
    let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
    crate::commands::load_feeds(core).await;
    let (recs, trending, mixes) = {
        let st = core.st();
        (st.feeds.recs.clone(), st.feeds.trending.clone(), st.feeds.mixes.clone())
    };
    let mixes: Vec<Value> = mixes
        .iter()
        .take(10)
        .map(|m| json!({ "title": m.title, "subtitle": m.subtitle, "songs": tracks_json(core, &m.tracks[..m.tracks.len().min(limit)]) }))
        .collect();
    ok(json!({
        "recommended": tracks_json(core, &recs[..recs.len().min(limit)]),
        "popular_now": tracks_json(core, &trending[..trending.len().min(limit)]),
        "mixes": mixes,
    }))
}

pub(super) async fn new_releases(core: &Arc<Core>, args: &Value) -> Value {
    let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
    if core.st().library.followed.is_empty() {
        return ok(json!({ "releases": [], "note": "The user follows no artists yet (follow_artist)." }));
    }
    crate::commands::load_feeds(core).await;
    let releases: Vec<Value> = core.st().feeds.new_releases.iter().take(limit).map(crate::dto::release).collect();
    ok(json!({ "releases": releases }))
}

pub(super) async fn similar_artists(core: &Arc<Core>, args: &Value) -> Value {
    let name = args["artist"].as_str().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return fail("artist is empty");
    }
    let page = match crate::commands::artist(core, name.clone(), Some(true)).await {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let artists: Vec<Value> = page["similar_artists"]
        .as_array()
        .map(|a| a.iter().take(20).map(|x| x.get("name").cloned().unwrap_or_else(|| x.clone())).collect())
        .unwrap_or_default();
    let songs: Vec<Track> = serde_json::from_value(page["similar"].clone()).unwrap_or_default();
    ok(json!({ "artist": name, "similar_artists": artists, "similar_songs": tracks_json(core, &songs[..songs.len().min(15)]) }))
}

pub(super) async fn album(core: &Arc<Core>, name: &str, args: &Value) -> Value {
    let (title, artist) = (args["album"].as_str().unwrap_or("").trim().to_string(), args["artist"].as_str().unwrap_or("").trim().to_string());
    if title.is_empty() || artist.is_empty() {
        return fail("album and artist are needed");
    }
    let tracks = match crate::commands::album(core, title.clone(), artist.clone()).await {
        Ok(t) if !t.is_empty() => t,
        Ok(_) => return fail(format!("No album \"{title}\" by {artist} found.")),
        Err(e) => return fail(e),
    };
    if name == "get_album" {
        ok(json!({ "album": title, "artist": artist, "songs": tracks_json(core, &tracks) }))
    } else {
        let n = tracks.len();
        play_all(core, tracks, args["shuffle"].as_bool().unwrap_or(false), Some(title.clone()));
        ok(json!(format!("Playing {title} by {artist} ({n} songs).")))
    }
}

pub(super) fn set_radio(core: &Arc<Core>, args: &Value) -> Value {
    let Some(on) = args["on"].as_bool() else { return fail("on is missing") };
    crate::discover::set_radio(core, on);
    ok(json!({ "radio": on }))
}

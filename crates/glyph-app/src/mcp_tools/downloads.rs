//! Download management on this device and other account devices.

use super::devices::{resolve_device, this_device_id, ResolvedDevice};
use super::{fail, list_of, ok, refs_of, song, track_json, tracks_json};
use crate::controller::Core;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::sync::Arc;

/// Songs a download call names: a song (`ref` / `query`), a playlist
/// (`playlist_id`) or an album (`album` + `artist`); with what they are.
async fn songs_for(core: &Arc<Core>, args: &Value) -> Result<(Vec<Track>, String), String> {
    if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let Some((title, tracks)) = list_of(core, id) else { return Err(format!("No playlist {id}.")) };
        if tracks.is_empty() {
            return Err("The playlist is empty.".into());
        }
        return Ok((tracks, title));
    }
    if let (Some(title), Some(artist)) = (
        args["album"].as_str().map(str::trim).filter(|s| !s.is_empty()),
        args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()),
    ) {
        return match crate::commands::album(core, title.to_string(), artist.to_string()).await {
            Ok(t) if !t.is_empty() => Ok((t, format!("{title} by {artist}"))),
            _ => Err(format!("No album \"{title}\" by {artist} found.")),
        };
    }
    match song(core, args).await {
        Some(t) => {
            let what = format!("{} - {}", t.artist, t.title);
            Ok((vec![t], what))
        }
        None => Err("Give ref, query, playlist_id, or album + artist.".into()),
    }
}

pub(super) fn list_downloads(core: &Arc<Core>, args: &Value) -> Value {
    let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
    let limit = args["limit"].as_u64().unwrap_or(100).clamp(1, 500) as usize;
    let saved = b.downloaded_tracks();
    let total = saved.len();
    let songs = tracks_json(core, &saved[..total.min(limit)]);
    let running: Vec<Value> = crate::storage::active_downloads(core)
        .into_iter()
        .map(|(t, p)| json!({ "song": track_json(core, &t), "progress": p }))
        .collect();
    let (outputs, _) = crate::account::outputs_snapshot(core);
    let waiting: Vec<Value> = crate::storage::waiting_device_downloads(core)
        .into_iter()
        .map(|(id, n)| {
            let name = outputs.iter().find(|o| o.device.id == id).map(|o| o.device.name.clone());
            json!({ "device_id": id, "device": name, "songs": n })
        })
        .collect();
    ok(json!({ "downloaded": songs, "total": total, "downloading": running, "waiting_for_devices": waiting }))
}

pub(super) async fn download(core: &Arc<Core>, args: &Value) -> Value {
    let (tracks, what) = match songs_for(core, args).await {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let n = tracks.len();
    crate::storage::download(core, tracks);
    ok(json!({ "downloading": n, "from": what, "note": "Progress: list_downloads." }))
}

pub(super) async fn download_on_device(core: &Arc<Core>, args: &Value) -> Value {
    let target = match resolve_device(core, args["device"].as_str().unwrap_or("")) {
        Ok(t) => t,
        Err(e) => return fail(e),
    };
    let id = match target {
        ResolvedDevice::Account(o) => o.device.id,
        ResolvedDevice::Local => match this_device_id(core) {
            Some(id) => id,
            None => {
                let (tracks, what) = match songs_for(core, args).await {
                    Ok(r) => r,
                    Err(e) => return fail(e),
                };
                let n = tracks.len();
                crate::storage::download(core, tracks);
                return ok(json!({ "device": "This device", "songs": n, "from": what, "started": true }));
            }
        },
        ResolvedDevice::Network { name, .. } => {
            return fail(format!("{name} is a speaker or player on the network; only devices signed in to the Glyph account can download."))
        }
    };
    let (tracks, what) = match songs_for(core, args).await {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let n = tracks.len();
    match crate::storage::download_on_device(core, &id, tracks, true).await {
        Ok((crate::storage::DeviceDownloadOutcome::Started, name)) => {
            ok(json!({ "device": name, "songs": n, "from": what, "started": true }))
        }
        Ok((crate::storage::DeviceDownloadOutcome::Waiting, name)) => ok(json!({
            "device": name, "songs": n, "from": what, "started": false, "waiting": true,
            "note": format!("{name} is offline or busy right now. The download waits in the account and starts as soon as {name} is online."),
        })),
        Err(e) => fail(e),
    }
}

pub(super) fn delete_download(core: &Arc<Core>, args: &Value) -> Value {
    let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
    let mut songs = refs_of(core, args);
    if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let Some((_, tracks)) = list_of(core, id) else { return fail(format!("No playlist {id}.")) };
        songs.extend(tracks);
    }
    if songs.is_empty() {
        return fail("Give `refs` (from list_downloads) or `playlist_id`.");
    }
    let mut removed = 0;
    for t in songs.into_iter().filter(|t| b.is_downloaded(t)) {
        if b.remove_download(&t) {
            removed += 1;
        }
    }
    if removed > 0 {
        core.emit_library();
    }
    ok(json!({ "removed": removed }))
}

pub(super) fn cancel_download(core: &Arc<Core>, args: &Value) -> Value {
    let songs: Vec<Track> = if args["all"].as_bool() == Some(true) {
        crate::storage::active_downloads(core).into_iter().map(|(t, _)| t).collect()
    } else {
        refs_of(core, args)
    };
    if songs.is_empty() {
        return ok(json!({ "cancelled": 0 }));
    }
    let n = songs.len();
    crate::storage::download_cancel(core, songs);
    ok(json!({ "cancelled": n }))
}

pub(super) fn set_auto_download(core: &Arc<Core>, args: &Value) -> Value {
    let id = args["playlist_id"].as_str().unwrap_or("").trim().to_string();
    let Some(on) = args["on"].as_bool() else { return fail("on is missing") };
    if id == "liked" {
        crate::storage::liked_auto_download(core, on);
        if on {
            let liked = core.st().library.liked.clone();
            crate::storage::download_tracks(core, liked, true);
        }
    } else if core.st().library.playlist(&id).is_some() {
        crate::storage::playlist_auto_download(core, id.clone(), on);
    } else {
        return fail(format!("No playlist {id}."));
    }
    ok(json!({ "playlist_id": id, "auto_download": on }))
}

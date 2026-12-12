//! Playback, queue, radio and sleep timer tools.

use super::{fail, key, list_of, ok, play_all, search, song, track_json, tracks_json};
use crate::controller::Core;
use glyph_core::config::ShuffleStyle;
use glyph_core::queue::ShuffleMode;
use glyph_core::RepeatMode;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::sync::Arc;

fn is_playing(core: &Core) -> bool {
    core.player_state().is_some_and(|s| matches!(s.status, glyph_audio::Status::Playing))
}

pub(super) fn now_playing(core: &Arc<Core>) -> Value {
    let cur = core.st().current.clone();
    let song = cur.map(|t| track_json(core, &t));
    let p = core.player_dto();
    let (queue_length, from) = {
        let st = core.st();
        (st.queue.upcoming().len(), st.context.clone())
    };
    ok(json!({
        "song": song,
        "playing": is_playing(core),
        "loading": p.status == "loading",
        "position_s": p.position as u64,
        "duration_s": p.duration.map(|d| d as u64),
        "volume": (p.volume * 100.0).round(),
        "shuffle": p.shuffle,
        "repeat": p.repeat,
        "queue_length": queue_length,
        "playing_from": from,
    }))
}

pub(super) fn play(core: &Arc<Core>) -> Value {
    if !is_playing(core) {
        core.toggle_play();
    }
    ok(json!("Playing."))
}

pub(super) fn pause(core: &Arc<Core>) -> Value {
    if is_playing(core) {
        core.toggle_play();
    }
    ok(json!("Paused."))
}

pub(super) fn toggle_play(core: &Arc<Core>) -> Value {
    core.toggle_play();
    ok(json!("Toggled."))
}

pub(super) fn next(core: &Arc<Core>) -> Value {
    core.next(false);
    ok(json!("Skipped."))
}

pub(super) fn previous(core: &Arc<Core>) -> Value {
    core.previous();
    ok(json!("Back to the previous song."))
}

pub(super) fn seek(core: &Arc<Core>, args: &Value) -> Value {
    let s = args["seconds"].as_f64().unwrap_or(0.0).max(0.0);
    core.seek(s);
    ok(json!(format!("At {s:.0} s.")))
}

pub(super) fn set_volume(core: &Arc<Core>, args: &Value) -> Value {
    let v = args["volume"].as_f64().unwrap_or(50.0).clamp(0.0, 100.0);
    core.set_volume((v / 100.0) as f32);
    ok(json!(format!("Volume {v:.0} %.")))
}

pub(super) fn set_shuffle(core: &Arc<Core>, args: &Value) -> Value {
    let on = args["on"].as_bool().unwrap_or(true);
    let style = match args["style"].as_str() {
        Some("random") => Some(ShuffleStyle::Random),
        Some("smart") => Some(ShuffleStyle::Smart),
        _ => None,
    };
    if let Some(style) = style {
        {
            let mut st = core.st();
            st.config.playback.shuffle = style;
            let recent: Vec<String> = st.library.recent_tracks().map(key).collect();
            st.queue.set_recent(recent);
            st.queue.set_shuffle_mode(match style {
                ShuffleStyle::Smart => ShuffleMode::Smart,
                ShuffleStyle::Random => ShuffleMode::Random,
            });
        }
        core.config_changed();
        core.emit_queue();
    }
    core.set_shuffle(on);
    ok(json!(if on { "Shuffle on." } else { "Shuffle off." }))
}

pub(super) fn set_repeat(core: &Arc<Core>, args: &Value) -> Value {
    let mode = match args["mode"].as_str() {
        Some("all") => RepeatMode::All,
        Some("one") => RepeatMode::One,
        _ => RepeatMode::Off,
    };
    core.set_repeat(crate::dto::repeat_name(mode));
    ok(json!("Repeat set."))
}

pub(super) async fn play_song(core: &Arc<Core>, args: &Value) -> Value {
    match song(core, args).await {
        Some(t) => {
            let v = track_json(core, &t);
            core.play_list(vec![t], 0, None);
            ok(json!({ "playing": v }))
        }
        None => fail("No such song (give a ref from another answer, or a query)."),
    }
}

pub(super) async fn play_artist(core: &Arc<Core>, args: &Value) -> Value {
    let name = args["name"].as_str().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return fail("name is empty");
    }
    let shuffle = args["shuffle"].as_bool().unwrap_or(false);
    let songs: Vec<Track> = search(core, &name, 40).await.into_iter().filter(|t| glyph_core::dedupe::by_artist(&t.artist, &name)).collect();
    if songs.is_empty() {
        return fail(format!("No songs by {name} found."));
    }
    let n = songs.len();
    play_all(core, songs, shuffle, Some(name.clone()));
    ok(json!(format!("Playing {n} songs by {name}.")))
}

pub(super) async fn queue_add(core: &Arc<Core>, args: &Value) -> Value {
    let next = args["next"].as_bool().unwrap_or(false);
    match song(core, args).await {
        Some(t) => {
            let v = track_json(core, &t);
            core.queue_add(vec![t], next);
            ok(json!({ "queued": v, "next": next }))
        }
        None => fail("No such song (give a ref from another answer, or a query)."),
    }
}

pub(super) fn get_queue(core: &Arc<Core>) -> Value {
    let (up, manual, from) = {
        let st = core.st();
        (st.queue.upcoming().into_iter().cloned().collect::<Vec<Track>>(), st.queue.manual_len(), st.context.clone())
    };
    let m = manual.min(up.len());
    let first = tracks_json(core, &up[..m]);
    let rest = tracks_json(core, &up[m..up.len().min(m + 50)]);
    ok(json!({ "up_next": first, "next_from": from, "later": rest, "total": up.len() }))
}

pub(super) fn queue_remove(core: &Arc<Core>, args: &Value) -> Value {
    let i = args["index"].as_u64().unwrap_or(u64::MAX) as usize;
    let (first, len) = {
        let st = core.st();
        (st.queue.history().len() + usize::from(st.queue.current().is_some()), st.queue.upcoming().len())
    };
    if i >= len {
        return fail(format!("Queue index {i} out of range ({len} upcoming songs)."));
    }
    core.queue_remove(first + i);
    ok(json!({ "removed_index": i }))
}

pub(super) fn queue_move(core: &Arc<Core>, args: &Value) -> Value {
    let from = args["from"].as_u64().unwrap_or(u64::MAX) as usize;
    let to = args["to"].as_u64().unwrap_or(u64::MAX) as usize;
    let (first, len) = {
        let st = core.st();
        (st.queue.history().len() + usize::from(st.queue.current().is_some()), st.queue.upcoming().len())
    };
    if from >= len || to >= len {
        return fail(format!("Queue index out of range ({len} upcoming songs)."));
    }
    core.queue_move(first + from, first + to);
    ok(json!({ "from": from, "to": to }))
}

pub(super) fn queue_jump(core: &Arc<Core>, args: &Value) -> Value {
    let i = args["index"].as_u64().unwrap_or(u64::MAX) as usize;
    let (first, track, len) = {
        let st = core.st();
        let up = st.queue.upcoming();
        let len = up.len();
        let track = up.get(i).map(|t| (*t).clone());
        (st.queue.history().len() + usize::from(st.queue.current().is_some()), track, len)
    };
    let Some(track) = track else {
        return fail(format!("Queue index {i} out of range ({len} upcoming songs)."));
    };
    core.queue_jump(first + i);
    ok(json!({ "playing": track_json(core, &track), "index": i }))
}

pub(super) fn queue_clear(core: &Arc<Core>) -> Value {
    let cleared = core.st().queue.upcoming().len();
    core.queue_clear();
    ok(json!({ "cleared": cleared }))
}

pub(super) async fn start_radio(core: &Arc<Core>, args: &Value) -> Value {
    if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        if id == "recent" {
            let (title, seeds) = list_of(core, id).unwrap_or_else(|| ("Recent".into(), Vec::new()));
            if seeds.is_empty() {
                return fail("No recently played songs to base radio on.");
            }
            crate::discover::start_radio_tracks(core, seeds, title.clone());
            return ok(json!({ "started": true, "from": title }));
        }
        let list = if id == "liked" {
            glyph_core::ListKey::Liked
        } else {
            if core.st().library.playlist(id).is_none() {
                return fail(format!("No playlist {id}."));
            }
            glyph_core::ListKey::Playlist { id: id.to_string() }
        };
        let title = list_of(core, id).map_or_else(|| id.to_string(), |(t, _)| t);
        crate::discover::start_list_radio(core, &list);
        ok(json!({ "started": true, "from": title }))
    } else if let Some(artist) = args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let mut seeds: Vec<Track> = {
            let st = core.st();
            st.library
                .liked
                .iter()
                .chain(st.library.recent_tracks())
                .filter(|t| glyph_core::dedupe::by_artist(&t.artist, artist))
                .take(5)
                .cloned()
                .collect()
        };
        if seeds.is_empty() {
            seeds = search(core, artist, 10)
                .await
                .into_iter()
                .filter(|t| glyph_core::dedupe::by_artist(&t.artist, artist))
                .take(5)
                .collect();
        }
        if seeds.is_empty() {
            return fail(format!("No songs by {artist} found to start radio."));
        }
        crate::discover::start_radio_tracks(core, seeds, artist.to_string());
        ok(json!({ "started": true, "from": artist }))
    } else if args["ref"].as_str().is_some() || args["query"].as_str().is_some() {
        match song(core, args).await {
            Some(t) => {
                let v = track_json(core, &t);
                let title = t.title.clone();
                crate::discover::start_radio_tracks(core, vec![t], title);
                ok(json!({ "started": true, "seed": v }))
            }
            None => fail("No such song (give a ref from another answer, or a query)."),
        }
    } else if let Some(cur) = core.st().current.clone() {
        let v = track_json(core, &cur);
        let title = cur.title.clone();
        crate::discover::start_radio_tracks(core, vec![cur], title);
        ok(json!({ "started": true, "seed": v }))
    } else {
        fail("Nothing is playing and no ref, query, artist, or playlist_id was given.")
    }
}

pub(super) fn sleep_timer(core: &Arc<Core>, args: &Value) -> Value {
    let off = args["off"].as_bool() == Some(true) || args["minutes"].as_u64() == Some(0);
    if off {
        crate::discover::set_sleep_timer(core, None, false);
    } else if args["end_of_song"].as_bool() == Some(true) {
        crate::discover::set_sleep_timer(core, None, true);
    } else if let Some(mins) = args["minutes"].as_u64() {
        crate::discover::set_sleep_timer(core, Some((mins as u32).clamp(1, 480)), false);
    }
    ok(crate::discover::sleep_status(core))
}

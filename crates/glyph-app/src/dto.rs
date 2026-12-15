//! Shapes the Svelte UI expects (`glyph-ui/src/lib/api/types.ts`), built
//! from glyph-core / glyph-audio values. Field names stay snake_case.

use glyph_audio::{PlayerState, Status};
use glyph_core::{Library, Lyrics, Queue, RecentItem, RepeatMode};
use glyph_protocol::{ProviderId, Track};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize)]
pub struct Player {
    pub status: &'static str,
    pub current: Option<Track>,
    /// Seconds.
    pub position: f64,
    pub duration: Option<f64>,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: &'static str,
    pub source: Option<ProviderId>,
    pub preview: bool,
    pub error: Option<String>,
    pub loop_a: Option<f64>,
    pub loop_b: Option<f64>,
    // Player events merge into UI state. Explicit null clears the previous effects.
    pub audio_fx: Option<glyph_protocol::playback::AudioFx>,
}

pub struct PlayerInput<'a> {
    pub state: Option<&'a PlayerState>,
    pub current: Option<&'a Track>,
    pub resolving: bool,
    pub radio_loading: bool,
    pub muted: bool,
    pub volume: f32,
    pub queue: &'a Queue,
    pub error: Option<&'a String>,
    pub loop_marks: (Option<f64>, Option<f64>),
    pub restored_pos: Option<std::time::Duration>,
    pub restored_duration: Option<std::time::Duration>,
    pub resume_at: Option<std::time::Duration>,
}

pub fn repeat_name(r: RepeatMode) -> &'static str {
    match r {
        RepeatMode::Off => "off",
        RepeatMode::All => "all",
        RepeatMode::One => "one",
    }
}

pub fn repeat_from(s: &str) -> RepeatMode {
    match s {
        "all" => RepeatMode::All,
        "one" => RepeatMode::One,
        _ => RepeatMode::Off,
    }
}

/// The repeat mode after one tap on a repeat button: off -> all -> one -> off.
pub fn next_repeat(s: &str) -> &'static str {
    match s {
        "off" => "all",
        "all" => "one",
        _ => "off",
    }
}

pub fn player(i: PlayerInput) -> Player {
    let loading_track = i.resolving || i.radio_loading;
    let status = if loading_track {
        "loading"
    } else if i.error.is_some() {
        "error"
    } else {
        match i.state.map(|s| s.status) {
            Some(Status::Loading) => "loading",
            Some(Status::Playing) => "playing",
            Some(Status::Paused) | Some(Status::Ended) => "paused",
            Some(Status::Idle) | None => if i.current.is_some() { "paused" } else { "idle" },
        }
    };
    let duration = i
        .state
        .and_then(|s| s.duration)
        .or(i.restored_duration)
        .map(|d| d.as_secs_f64())
        .or_else(|| i.current.and_then(|t| t.duration_ms).map(|ms| ms as f64 / 1000.0));
    // A radio being built keeps the playing song's position (no jump to 0).
    let position = if i.resolving {
        i.resume_at.map_or(0.0, |d| d.as_secs_f64())
    } else if i.error.is_some() {
        match i.state {
            Some(s) if !matches!(s.status, Status::Ended | Status::Idle) => s.position.as_secs_f64(),
            _ => 0.0,
        }
    } else if let Some(pos) = i.restored_pos {
        pos.as_secs_f64()
    } else {
        match i.state {
            Some(s) if s.status == Status::Ended => 0.0,
            Some(s) => s.position.as_secs_f64(),
            None => 0.0,
        }
    };
    Player {
        status,
        current: i.current.cloned(),
        position,
        duration,
        volume: i.volume,
        muted: i.muted,
        shuffle: i.queue.shuffle(),
        repeat: repeat_name(i.queue.repeat()),
        source: i.state.and_then(|s| s.provider).or_else(|| i.current.map(|t| t.source)),
        preview: i.state.is_some_and(|s| s.is_preview),
        error: i.error.cloned(),
        loop_a: i.loop_marks.0,
        loop_b: i.loop_marks.1,
        audio_fx: {
            let fx = glyph_audio::fx::get();
            let w = glyph_protocol::playback::AudioFx {
                speed: fx.speed,
                pitch_st: fx.pitch_st,
                link_speed_pitch: fx.link_speed_pitch,
                reverb_enabled: fx.reverb_enabled,
                reverb_mix: if fx.reverb_enabled { fx.reverb_mix } else { 0.0 },
            };
            (!w.is_neutral()).then_some(w)
        },
    }
}

/// `{ items, index, user, context }`: the played songs, the current one and
/// what comes next, in one list; `index` points at the current song.
pub fn queue(q: &Queue, context: Option<&String>) -> Value {
    let mut items = q.history();
    let current = q.current();
    let index = current.map(|_| items.len());
    items.reserve(usize::from(current.is_some()) + q.upcoming_len());
    items.extend(current);
    items.extend(q.upcoming_iter());
    json!({ "items": items, "index": index, "user": q.manual_len(), "context": context })
}

/// Index into the UI's queue list -> index into `Queue::upcoming()`.
pub fn upcoming_index(q: &Queue, ui_index: usize) -> Option<usize> {
    let first = q.history().len() + usize::from(q.current().is_some());
    ui_index.checked_sub(first)
}

pub fn library(lib: &Library, downloads: &[Track]) -> Value {
    let recent: Vec<Value> = lib
        .recent
        .iter()
        .map(|r| match r {
            RecentItem::Song { track, from } => match from {
                Some(list) => json!({ "kind": "song", "track": track, "from": list }),
                None => json!({ "kind": "song", "track": track }),
            },
            RecentItem::Artist { name, track } => json!({ "kind": "artist", "name": name, "track": track }),
        })
        .collect();
    let trash: Vec<Value> = lib
        .playlist_trash
        .iter()
        .map(|(id, p)| json!({ "id": id, "name": p.name }))
        .collect();
    // Own playlist covers are files; the webview loads them via the asset protocol.
    let playlists: Vec<Value> = lib
        .playlists
        .iter()
        .map(|p| {
            let mut v = json!(p);
            if let Some(c) = p.cover.as_deref().filter(|c| !c.starts_with("http")) {
                v["cover"] = json!(crate::host::asset_url(std::path::Path::new(c)));
            }
            v
        })
        .collect();
    let mut v = json!({
        "liked": lib.liked,
        "saved_albums": lib.saved_albums,
        "pinned": lib.pinned,
        "folders": lib.folders,
        "recent_lists": lib.recent_lists,
        "downloads": downloads,
        "search_history": lib.search_items,
    });
    // These are already JSON objects. Move them without reserializing every track.
    v["recent"] = Value::Array(recent);
    v["playlists"] = Value::Array(playlists);
    v["playlist_trash"] = Value::Array(trash);
    v["liked_auto_download"] = json!(lib.liked_auto_download);
    // Older saved versions of own playlists (newest first), not the current state.
    let mut versions: Vec<(&String, &glyph_core::library::PlaylistRevision)> = lib
        .playlist_versions
        .iter()
        .filter(|(_, r)| lib.playlist(&r.playlist.id) != Some(&r.playlist))
        .collect();
    versions.sort_by_key(|(_, r)| std::cmp::Reverse(r.saved_at));
    v["playlist_versions"] = json!(versions
        .iter()
        .map(|(k, r)| json!({ "revision": k, "id": r.playlist.id, "saved_at": date_text(r.saved_at) }))
        .collect::<Vec<_>>());
    // Sidebar: artist pages opened lately, and how much each entry is used
    // (listening counts most, ties go by recency).
    v["recent_artists"] = json!(lib.recent_artists.iter().map(|a| json!({ "name": a.name, "track": a.track })).collect::<Vec<_>>());
    let now = glyph_core::paths::now_unix();
    let mut weights = serde_json::Map::new();
    for k in lib.recent_lists.iter().chain(lib.pinned.iter()) {
        let id = Library::list_id(k);
        weights.insert(id, json!(lib.list_weight(k, now)));
    }
    for a in &lib.recent_artists {
        let id = Library::artist_id(&a.name);
        weights.insert(id.clone(), json!(lib.use_weight(&id, now)));
    }
    v["sidebar_weights"] = Value::Object(weights);
    v["followed"] = json!(lib.followed.iter().map(|f| f.name.as_str()).collect::<Vec<_>>());
    v["hidden_sidebar"] = json!(lib.sidebar_hidden);
    v["hidden_artists"] = json!(lib.hidden_artists);
    v["snoozed_tracks"] = json!(lib.taste.active_breaks(now)
        .map(|(_, (key, until))| (key, until)).collect::<std::collections::BTreeMap<_, _>>());
    v["disliked_tracks"] = json!(lib
        .taste
        .disliked_tracks
        .values()
        .map(|t| format!("{}|{}", t.title.trim().to_lowercase(), t.artist.trim().to_lowercase()))
        .collect::<Vec<_>>());
    v["home_top"] = lib.home_top(now);
    v
}

pub fn lyrics(l: &Lyrics, offset_ms: i64) -> Value {
    let synced = !l.synced.is_empty();
    let word_synced = l.has_word_sync();
    let lines: Vec<Value> = if synced {
        l.synced
            .iter()
            .map(|x| {
                let mut obj = json!({ "time_ms": x.time_ms, "text": x.text });
                if let Some(end_ms) = x.end_ms {
                    obj["end_ms"] = json!(end_ms);
                }
                if !x.words.is_empty() {
                    obj["words"] = json!(x
                        .words
                        .iter()
                        .map(|w| json!({ "time_ms": w.time_ms, "end_ms": w.end_ms, "text": w.text }))
                        .collect::<Vec<_>>());
                }
                obj
            })
            .collect()
    } else {
        l.plain
            .as_deref()
            .unwrap_or_default()
            .lines()
            .map(|t| json!({ "time_ms": Value::Null, "text": t }))
            .collect()
    };
    json!({
        "synced": synced,
        "word_synced": word_synced,
        "lines": lines,
        "score": l.match_score,
        "source": l.provider,
        "offset_ms": offset_ms,
        "instrumental": l.instrumental,
    })
}

pub fn release(r: &glyph_core::providers::deezer::Release) -> Value {
    let kind = match r.kind {
        glyph_core::catalog::AlbumKind::Album => "album",
        glyph_core::catalog::AlbumKind::Ep => "ep",
        glyph_core::catalog::AlbumKind::Single => "single",
        glyph_core::catalog::AlbumKind::Compilation => "compilation",
    };
    json!({ "id": r.id, "title": r.title, "artist": r.artist, "kind": kind, "year": r.year, "date": r.released, "cover_url": r.cover_url, "tracks": r.tracks })
}

/// "2026-11-15 14:30" (UTC) for a Unix time.
fn date_text(t: u64) -> String {
    let (days, rem) = ((t / 86_400) as i64, t % 86_400);
    // Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glyph_audio::BackendKind;
    use std::time::Duration;

    fn track(id: &str, dur_ms: u64) -> Track {
        Track {
            id: id.into(),
            source: ProviderId::Deezer,
            title: id.into(),
            artist: "Artist".into(),
            album: None,
            duration_ms: Some(dur_ms),
            cover_url: None,
            isrc: None,
            permalink: None,
            external_ids: Default::default(),
            explicit: false, explicit_rating: None,
            popularity: None,
        }
    }

    fn state(status: Status, pos_s: u64, dur_s: u64, t: Track) -> PlayerState {
        PlayerState {
            status,
            track: Some(t),
            provider: Some(ProviderId::Deezer),
            backend: Some(BackendKind::Native),
            is_preview: false,
            position: Duration::from_secs(pos_s),
            duration: Some(Duration::from_secs(dur_s)),
            volume: 0.8,
        }
    }

    #[test]
    fn ended_and_error_states_do_not_appear_stuck_at_end() {
        let q = Queue::default();
        let a = track("a", 210_000);
        let b = track("b", 180_000);
        let ended_state = state(Status::Ended, 209, 210, a.clone());

        // Finished queue without next track resets position to 0 instead of 209/210.
        let p = player(PlayerInput {
            state: Some(&ended_state),
            current: Some(&a),
            resolving: false,
            radio_loading: false,
            muted: false,
            volume: 0.8,
            queue: &q,
            error: None,
            loop_marks: (None, None),
            restored_pos: None,
            restored_duration: None,
            resume_at: None,
        });
        assert_eq!(p.status, "paused");
        assert_eq!(p.position, 0.0);

        // Radio extending after queue end shows loading at 0:00.
        let r = player(PlayerInput {
            state: Some(&ended_state),
            current: Some(&a),
            resolving: false,
            radio_loading: true,
            muted: false,
            volume: 0.8,
            queue: &q,
            error: None,
            loop_marks: (None, None),
            restored_pos: None,
            restored_duration: None,
            resume_at: None,
        });
        assert_eq!(r.status, "loading");
        assert_eq!(r.position, 0.0);

        // Failed next track with stale state cleared shows error and new duration at 0:00.
        let err = "no_source".to_string();
        let e = player(PlayerInput {
            state: None,
            current: Some(&b),
            resolving: false,
            radio_loading: false,
            muted: false,
            volume: 0.8,
            queue: &q,
            error: Some(&err),
            loop_marks: (None, None),
            restored_pos: None,
            restored_duration: None,
            resume_at: None,
        });
        assert_eq!(e.status, "error");
        assert_eq!(e.position, 0.0);
        assert_eq!(e.duration, Some(180.0));
    }
}

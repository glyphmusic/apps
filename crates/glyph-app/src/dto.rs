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
    library_diff(lib, downloads, None).0.unwrap_or_else(|| json!({}))
}

/// Streaming zero-allocation hasher for JSON-serializable sections.
struct HashWriter(std::collections::hash_map::DefaultHasher);

impl std::io::Write for HashWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        use std::hash::Hasher;
        self.0.write(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn hash_track(h: &mut impl std::hash::Hasher, t: &Track) {
    use std::hash::Hash;
    let Track {
        id,
        source,
        title,
        artist,
        album,
        duration_ms,
        cover_url,
        isrc,
        permalink,
        external_ids,
        explicit,
        explicit_rating,
        popularity,
    } = t;
    id.hash(h);
    source.hash(h);
    title.hash(h);
    artist.hash(h);
    album.hash(h);
    duration_ms.hash(h);
    cover_url.hash(h);
    isrc.hash(h);
    permalink.hash(h);
    external_ids.hash(h);
    explicit.hash(h);
    explicit_rating.map(|r| r as u8).hash(h);
    popularity.hash(h);
}

fn hash_tracks(tracks: &[Track]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    tracks.len().hash(&mut h);
    for t in tracks {
        hash_track(&mut h, t);
    }
    h.finish()
}

fn hash_playlists(playlists: &[glyph_core::Playlist]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    playlists.len().hash(&mut h);
    for p in playlists {
        let glyph_core::Playlist {
            created_at,
            local_only,
            id,
            name,
            tracks,
            origin,
            cover,
            auto_download,
            shared_by,
            track_added_at,
            description,
            track_added_by,
            collab,
        } = p;
        created_at.hash(&mut h);
        local_only.hash(&mut h);
        id.hash(&mut h);
        name.hash(&mut h);
        tracks.len().hash(&mut h);
        for t in tracks {
            hash_track(&mut h, t);
        }
        origin.hash(&mut h);
        cover.hash(&mut h);
        auto_download.hash(&mut h);
        shared_by.hash(&mut h);
        track_added_at.hash(&mut h);
        description.hash(&mut h);
        track_added_by.hash(&mut h);
        if let Some(c) = collab {
            let glyph_core::library::CollabRef { owner, owner_id, id, role } = c;
            true.hash(&mut h);
            owner.hash(&mut h);
            owner_id.hash(&mut h);
            id.hash(&mut h);
            role.hash(&mut h);
        } else {
            false.hash(&mut h);
        }
    }
    h.finish()
}

fn serialize_hash<T: Serialize + ?Sized>(val: &T) -> u64 {
    use std::hash::Hasher;
    let mut w = HashWriter(std::collections::hash_map::DefaultHasher::new());
    let _ = serde_json::to_writer(&mut w, val);
    w.0.finish()
}

/// Builds either the full library DTO (when `prev` is `None`) or a minimal
/// `{"__patch": {..}}` object containing only the top-level sections whose
/// serialized hash changed. Unchanged heavy sections (`liked`, `playlists`,
/// `downloads`, `saved_albums`, ...) are hashed directly without allocating
/// any `serde_json::Value` tree or intermediate `String`.
pub fn library_diff(
    lib: &Library,
    downloads: &[Track],
    prev: Option<&std::collections::HashMap<String, u64>>,
) -> (Option<Value>, std::collections::HashMap<String, u64>) {
    let mut hashes = std::collections::HashMap::with_capacity(24);
    let mut out = serde_json::Map::new();
    let full = prev.is_none();

    macro_rules! section_direct {
        ($key:expr, $val:expr) => {{
            let h = serialize_hash(&$val);
            let changed = full || prev.and_then(|p| p.get($key)).copied() != Some(h);
            hashes.insert($key.to_string(), h);
            if changed {
                out.insert($key.to_string(), json!($val));
            }
        }};
    }

    {
        let h = hash_tracks(&lib.liked);
        let changed = full || prev.and_then(|p| p.get("liked")).copied() != Some(h);
        hashes.insert("liked".to_string(), h);
        if changed {
            out.insert("liked".to_string(), json!(lib.liked));
        }
    }
    section_direct!("saved_albums", lib.saved_albums);
    section_direct!("pinned", lib.pinned);
    section_direct!("folders", lib.folders);
    section_direct!("recent_lists", lib.recent_lists);
    {
        let h = hash_tracks(downloads);
        let changed = full || prev.and_then(|p| p.get("downloads")).copied() != Some(h);
        hashes.insert("downloads".to_string(), h);
        if changed {
            out.insert("downloads".to_string(), json!(downloads));
        }
    }
    section_direct!("search_history", lib.search_items);
    section_direct!("liked_auto_download", lib.liked_auto_download);
    section_direct!("hidden_sidebar", lib.sidebar_hidden);
    section_direct!("hidden_artists", lib.hidden_artists);

    // Playlists: hash the raw Rust slice directly (includes cover paths, tracks, names)
    // and only allocate JSON + asset_url rewrites when the playlists actually changed.
    {
        let h = hash_playlists(&lib.playlists);
        let changed = full || prev.and_then(|p| p.get("playlists")).copied() != Some(h);
        hashes.insert("playlists".to_string(), h);
        if changed {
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
            out.insert("playlists".to_string(), Value::Array(playlists));
        }
    }

    // Recent items
    {
        let h = serialize_hash(&lib.recent);
        let changed = full || prev.and_then(|p| p.get("recent")).copied() != Some(h);
        hashes.insert("recent".to_string(), h);
        if changed {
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
            out.insert("recent".to_string(), Value::Array(recent));
        }
    }

    // Playlist trash
    {
        let h = serialize_hash(&lib.playlist_trash);
        let changed = full || prev.and_then(|p| p.get("playlist_trash")).copied() != Some(h);
        hashes.insert("playlist_trash".to_string(), h);
        if changed {
            let trash: Vec<Value> = lib
                .playlist_trash
                .iter()
                .map(|(id, p)| json!({ "id": id, "name": p.name }))
                .collect();
            out.insert("playlist_trash".to_string(), Value::Array(trash));
        }
    }

    // Playlist versions
    {
        let mut versions: Vec<(&String, &glyph_core::library::PlaylistRevision)> = lib
            .playlist_versions
            .iter()
            .filter(|(_, r)| lib.playlist(&r.playlist.id) != Some(&r.playlist))
            .collect();
        versions.sort_by_key(|(_, r)| std::cmp::Reverse(r.saved_at));
        let v = json!(versions
            .iter()
            .map(|(k, r)| json!({ "revision": k, "id": r.playlist.id, "saved_at": date_text(r.saved_at) }))
            .collect::<Vec<_>>());
        let h = serialize_hash(&v);
        let changed = full || prev.and_then(|p| p.get("playlist_versions")).copied() != Some(h);
        hashes.insert("playlist_versions".to_string(), h);
        if changed {
            out.insert("playlist_versions".to_string(), v);
        }
    }

    // Recent artists
    {
        let h = serialize_hash(&lib.recent_artists);
        let changed = full || prev.and_then(|p| p.get("recent_artists")).copied() != Some(h);
        hashes.insert("recent_artists".to_string(), h);
        if changed {
            out.insert(
                "recent_artists".to_string(),
                json!(lib.recent_artists.iter().map(|a| json!({ "name": a.name, "track": a.track })).collect::<Vec<_>>()),
            );
        }
    }

    let now = glyph_core::paths::now_unix();
    {
        let mut weights = serde_json::Map::new();
        for k in lib.recent_lists.iter().chain(lib.pinned.iter()) {
            let id = Library::list_id(k);
            weights.insert(id, json!(lib.list_weight(k, now)));
        }
        for a in &lib.recent_artists {
            let id = Library::artist_id(&a.name);
            weights.insert(id.clone(), json!(lib.use_weight(&id, now)));
        }
        let v = Value::Object(weights);
        let h = serialize_hash(&v);
        let changed = full || prev.and_then(|p| p.get("sidebar_weights")).copied() != Some(h);
        hashes.insert("sidebar_weights".to_string(), h);
        if changed {
            out.insert("sidebar_weights".to_string(), v);
        }
    }

    {
        let followed: Vec<&str> = lib.followed.iter().map(|f| f.name.as_str()).collect();
        section_direct!("followed", followed);
    }

    {
        let snoozed: std::collections::BTreeMap<_, _> = lib.taste.active_breaks(now).map(|(_, (key, until))| (key, until)).collect();
        section_direct!("snoozed_tracks", snoozed);
    }

    {
        let disliked: Vec<String> = lib
            .taste
            .disliked_tracks
            .values()
            .map(|t| format!("{}|{}", t.title.trim().to_lowercase(), t.artist.trim().to_lowercase()))
            .collect();
        section_direct!("disliked_tracks", disliked);
    }

    {
        let v = lib.home_top(now);
        let h = serialize_hash(&v);
        let changed = full || prev.and_then(|p| p.get("home_top")).copied() != Some(h);
        hashes.insert("home_top".to_string(), h);
        if changed {
            out.insert("home_top".to_string(), v);
        }
    }

    let payload = if full {
        Some(Value::Object(out))
    } else if out.is_empty() {
        None
    } else {
        let mut p = serde_json::Map::with_capacity(1);
        p.insert("__patch".to_string(), Value::Object(out));
        Some(Value::Object(p))
    };
    (payload, hashes)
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

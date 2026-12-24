//! Search results, pagination, query suggestions and theme mixes.

use super::{hidden_artist, now_s, scope_of, Res, C};
use crate::controller::{Core, SearchCache};
use futures::StreamExt;
use glyph_core::taste::SearchQuery;
use glyph_core::ListKey;
use glyph_protocol::{SearchEvent, Track};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SEARCH_SETTLE: Duration = Duration::from_millis(800);
const SEARCH_PINNED: usize = 3;
/// A result this much better than a pinned row still goes above it.
const SEARCH_CLEAR_WIN: f32 = 1.0;

/// Same song from the same source (what the results are deduplicated by).
fn src_key(t: &Track) -> String {
    format!("{:?}:{}", t.source, t.id)
}

impl SearchCache {
    fn clear_results(&mut self) {
        self.tracks.clear();
        self.scores.clear();
        self.places.clear();
        self.first_rows.clear();
        self.shown_at = None;
    }

    /// Inserts `t` (score `sc`) below everything that scores at least as well.
    fn insert_ranked(&mut self, t: Track, sc: f32) {
        let at = self.scores.iter().position(|&x| x < sc).unwrap_or(self.scores.len());
        self.tracks.insert(at, t);
        self.scores.insert(at, sc);
        self.shown_at.get_or_insert_with(Instant::now);
    }

    /// `t` came again (another provider, better data): it replaces its row
    /// and moves to where its new score puts it.
    fn replace_ranked(&mut self, t: Track, sc: f32) {
        if self.remove_track(t.source, &t.id) {
            self.insert_ranked(t, sc);
        }
    }

    /// Keeps the first rows of `order` where they were on screen: after a
    /// moment only a clearly better result moves them down.
    fn hold_first_rows(&mut self, order: &mut Vec<usize>) {
        if self.shown_at.is_some_and(|at| at.elapsed() >= SEARCH_SETTLE) {
            // Held rows never pass each other: `next` is below the last one.
            let mut next = 0usize;
            for (place, key) in self.first_rows.iter().enumerate() {
                let Some(from) = order.iter().position(|&i| src_key(&self.tracks[i]) == *key) else { continue };
                let mut to = place.max(next);
                while to < from && self.scores[order[to]] >= self.scores[order[from]] + SEARCH_CLEAR_WIN {
                    to += 1;
                }
                if to < from {
                    let row = order.remove(from);
                    order.insert(to, row);
                }
                next = next.max(to.min(from) + 1);
            }
        }
        self.first_rows = order.iter().take(SEARCH_PINNED).map(|&i| src_key(&self.tracks[i])).collect();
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

/// Artists in the results, best matches for the query first. The artist of
/// the best song comes before artists that only share a word with the query.
fn search_artists(tracks: &[&Track], query: &str, lib: &glyph_core::Library, max: usize) -> Vec<Value> {
    let q = norm_amp(&plain_query(query));
    let split_artist = glyph_protocol::taste::split_artist_query(&q).map(|s| norm_amp(&s.artist));
    let mut found: Vec<(String, &Track, usize)> = Vec::new();
    let mut positions = std::collections::HashMap::new();
    let lead = tracks.first().map(|t| glyph_core::dedupe::primary_artist(&t.artist).to_ascii_lowercase());
    for &tr in tracks {
        let name = glyph_core::dedupe::primary_artist(&tr.artist);
        // Longer ones are video titles in the wrong field.
        if name.is_empty() || name.chars().count() > 40 {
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
        let lead = lead.as_deref() == Some(name.to_ascii_lowercase().as_str());
        let relevance = score(&name).max(if lead { 300 } else { 0 });
        ((relevance > 0 || count >= 3) && !lib.is_hidden(&name))
            .then_some((name, track, relevance + count as i32))
    }).collect();
    found.sort_by_key(|(_, _, score)| -*score);
    found.into_iter().take(max).map(|(n, t, _)| json!({ "name": n, "track": t })).collect()
}

/// How many top songs (0..=3) should appear above the artist rows because a
/// song is a stronger or hotter match than the top artist.
fn lead_tracks_count(tracks: &[&Track], scores: &[f32], artists: &[Value], query: &str) -> usize {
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
    let search = SearchQuery::new(query);
    let artist_exact = !top_artist.is_empty()
        && (search.names_artist(&top_artist) || top_artist.starts_with(&q) && q.len() >= 4 && !q.contains(' '));
    let top = tracks[0];
    let top_score = scores.first().copied().unwrap_or(0.0);
    let title_exact = search.names_title(top);
    let pop = top.popularity.unwrap_or(0);

    // Song outranks artists when:
    // 1. Exact song title match (even if an artist shares a similar name, when popular), OR
    // 2. Query isn't an exact artist name and top track is a strong or popular/hot hit.
    let song_wins = (title_exact && (!artist_exact || pop >= 65))
        || (!artist_exact && (top_score >= 4.2 || (pop >= 72 && top_score >= 2.8)));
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
fn search_completions(tracks: &[&Track], query: &str, max: usize) -> Vec<String> {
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
    let mut st = core.st();
    // Copies of a song appear once, its other versions further down.
    let plain = plain_query(&st.search.query);
    let mut shown = SearchQuery::new(&plain).arrange(&st.search.tracks, &st.search.scores);
    st.search.hold_first_rows(&mut shown.order);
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
    let tracks: Vec<&Track> = shown.order.iter().map(|&i| &c.tracks[i]).collect();
    let scores: Vec<f32> = shown.order.iter().map(|&i| c.scores[i]).collect();
    let artists = search_artists(&tracks, &c.query, &st.library, 6);
    let lead_tracks = lead_tracks_count(&tracks, &scores, &artists, &plain);
    json!({
        "query": c.query, "tracks": tracks,
        "top": shown.top,
        "artists": artists,
        "lead_tracks": lead_tracks,
        "albums": albums, "suggestions": search_completions(&tracks, &c.query, 6),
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
    let taste = if st.config.taste.enabled {
        glyph_core::taste::Taste::from_library(&st.library)
    } else {
        glyph_core::taste::Taste::default()
    };
    let search = SearchQuery::new(&plain_query(query));
    st.search.clear_results();
    for t in found {
        let sc = search.score(&t, &taste, &[]);
        st.search.insert_ranked(t, sc);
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
    let ranking = SearchQuery::new(&plain);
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
                SearchEvent::Results { provider, tracks } => {
                    let hide = st.config.audio.hide_explicit;
                    st.search.places.note(provider, &tracks);
                    for t in tracks {
                        if hidden_artist(&st.library, &t.artist)
                            || (t.maybe_explicit() && hide)
                            || !glyph_core::taste::matches_phrases(&t, &phrases)
                            || !ops.matches(&t)
                            || !ranking.relevant(&t)
                        {
                            // If a later rating upgrade (e.g. lyrics/iTunes) flagged a
                            // previously shown track explicit while hide_explicit is on, drop it.
                            if st.search.remove_track(t.source, &t.id) {
                                changed = true;
                            }
                            continue;
                        }
                        // Ranked by text match, versions, popularity, the
                        // source's own order and the user's taste.
                        let sc = ranking.score(&t, &taste, st.search.places.of(&t));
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
        // As the page shows them: a copy of the first song is not worth it.
        let shown = ranking.arrange(&st.search.tracks, &st.search.scores).order;
        shown.into_iter().take(2).map(|i| st.search.tracks[i].clone()).collect()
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
    let ranking = SearchQuery::new(&plain);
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
                        || !ranking.relevant(&t)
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

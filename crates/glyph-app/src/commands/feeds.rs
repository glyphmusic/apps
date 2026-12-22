//! Home recommendations, saved mixes, charts and new releases.

use super::library::{sync_glyph_follows, sync_glyph_likes};
use super::{hidden_artist, now_s, scope_of, Res, C};
use crate::controller::Core;
use crate::dto;
use glyph_core::providers::deezer::Release;
use glyph_core::server_client::CommunityCharts;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Feeds and releases up to this old are shown while fresh ones load.
const STALE_FEEDS_S: u64 = 7 * 24 * 3600;
/// Releases up to this old are not loaded again.
const FRESH_RELEASES_S: u64 = 12 * 3600;
/// "New from artists you follow": the last eight weeks.
const RELEASE_DAYS: u32 = 56;

/// Bump when the Daily Mix clustering algorithm changes so stale mixes saved
/// earlier today are regenerated immediately on launch.
const MIX_ALGO_VERSION: u8 = 2;

/// The mixes made for the user, kept on disk: the Daily Mixes for the day
/// (the time-of-day mix follows the hour) and the Weekly Mix for the week.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SavedMixes {
    #[serde(default)]
    version: u8,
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
    if saved.version != MIX_ALGO_VERSION || saved.day != day || saved.daily.is_empty() {
        if !fresh.is_empty() {
            saved.version = MIX_ALGO_VERSION;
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
    let daily = if saved.daily.is_empty() { fresh } else { saved.daily.clone() };
    st.feeds.mixes = shown_mixes(st, daily, saved.weekly.clone());
    if changed {
        std::thread::spawn(move || {
            let _ = glyph_core::paths::write_json(&path, &saved);
        });
    }
}

/// The mixes as Home shows them: the Daily Mixes, then the Weekly Mix, without
/// songs hidden since they were made.
fn shown_mixes(
    st: &crate::controller::State,
    daily: Vec<glyph_core::taste::DailyMix>,
    weekly: Option<glyph_core::taste::DailyMix>,
) -> Vec<glyph_core::taste::DailyMix> {
    let hide = st.config.audio.hide_explicit;
    let lib = &st.library;
    let keep = |t: &Track| !hidden_artist(lib, &t.artist) && !lib.taste.is_excluded(t) && !(hide && t.maybe_explicit());
    let mut out = daily;
    out.retain(|m| m.kind != "weekly");
    out.extend(weekly);
    for m in &mut out {
        m.tracks.retain(|t| keep(t));
    }
    out.retain(|m| m.tracks.len() >= 2);
    out
}

/// The saved mixes that are still right now: today's Daily Mixes and this
/// week's Weekly Mix. Nothing older: an open mix would lose its songs when the
/// new one with the same id replaces it.
fn restore_mixes(st: &mut crate::controller::State, saved: SavedMixes) {
    use glyph_core::taste::{local_week_key, TimeBucket};
    if !st.config.taste.enabled || !st.feeds.mixes.is_empty() {
        return;
    }
    let mut daily = if saved.version == MIX_ALGO_VERSION && saved.day == crate::taste::today_key() { saved.daily } else { Vec::new() };
    // The morning's mix is not shown in the evening.
    let time_id = format!("daily-time-{}", TimeBucket::now().as_str());
    daily.retain(|m| m.kind != "time" || m.id == time_id);
    let weekly = if saved.week == local_week_key() { saved.weekly } else { None };
    st.feeds.mixes = shown_mixes(st, daily, weekly);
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

fn save_releases_cache(scope: &std::path::Path, artists: &[String], releases: &[Release]) {
    if let Ok(bytes) = serde_json::to_vec(&(now_s(), artists, releases)) {
        let _ = glyph_core::paths::write_atomic(&releases_cache_path(scope), &bytes);
    }
}

/// The cached releases of exactly these artists and their age in seconds.
fn load_releases_cache(scope: &std::path::Path, artists: &[String]) -> Option<(u64, Vec<Release>)> {
    let (at, names, releases): (u64, Vec<String>, Vec<Release>) = serde_json::from_slice(&std::fs::read(releases_cache_path(scope)).ok()?).ok()?;
    let age_s = now_s().saturating_sub(at);
    (age_s < STALE_FEEDS_S && names == artists).then_some((age_s, releases))
}

/// A file of its own: `feeds.json` is a fixed tuple older versions read too.
fn charts_cache_path(scope: &std::path::Path) -> std::path::PathBuf {
    scope.with_extension("charts.json")
}

/// Keeps the charts as `server` sent them; what is hidden is left out when
/// they are shown.
fn save_charts_cache(scope: &std::path::Path, server: &str, charts: &CommunityCharts) {
    if !no_charts(charts) {
        let _ = glyph_core::paths::write_json(&charts_cache_path(scope), &(now_s(), server, charts));
    }
}

fn load_charts_cache(scope: &std::path::Path, server: &str) -> Option<CommunityCharts> {
    let (at, from, charts): (u64, String, CommunityCharts) = glyph_core::paths::read_json(&charts_cache_path(scope))?;
    (now_s().saturating_sub(at) < STALE_FEEDS_S && from == server).then_some(charts)
}

/// Older servers omit counts. A failed request returns a completely empty default.
fn no_charts(charts: &CommunityCharts) -> bool {
    charts.stats.is_none() && charts.most_liked.is_empty() && charts.most_played.is_empty() && charts.hot.is_empty()
}

fn apply_charts(st: &mut crate::controller::State, charts: CommunityCharts) {
    if no_charts(&charts) {
        return;
    }
    st.feeds.community_liked = charts.most_liked.into_iter().filter(|t| feed_ok(st, t)).take(20).collect();
    st.feeds.community_played = charts.most_played.into_iter().filter(|t| feed_ok(st, t)).take(20).collect();
    st.feeds.community_hot = charts.hot.into_iter().filter(|t| feed_ok(st, t)).take(20).collect();
    st.feeds.chart_stats = charts.stats;
}

fn feeds_json(core: &Core) -> Value {
    let st = core.st();
    json!({
        "recs": st.feeds.recs, "trending": st.feeds.trending,
        "community_liked": st.feeds.community_liked,
        "community_played": st.feeds.community_played,
        "community_hot": st.feeds.community_hot,
        "chart_stats": st.feeds.chart_stats,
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

/// Whose feeds `st` holds, as [`scope_of`] says it.
fn scope_in(st: &crate::controller::State) -> std::path::PathBuf {
    st.library.storage_path.0.clone().unwrap_or_else(glyph_core::Library::guest_path)
}

/// The followed artists "New from artists you follow" asks for.
fn release_artists(st: &crate::controller::State) -> Vec<String> {
    st.library.followed.iter().take(40).map(|a| a.name.clone()).collect()
}

/// Puts the cached "New from artists you follow" on screen (cached for 12
/// hours per follow list). `false`: it has to be loaded again.
fn restore_releases(core: &Core) -> bool {
    let (scope, artists) = {
        let st = core.st();
        (scope_in(&st), release_artists(&st))
    };
    if artists.is_empty() {
        core.st().feeds.new_releases.clear();
        return true;
    }
    let Some((age_s, cached)) = load_releases_cache(&scope, &artists) else { return false };
    let mut st = core.st();
    if scope_in(&st) != scope {
        return false;
    }
    if age_s < FRESH_RELEASES_S {
        st.feeds.new_releases = cached;
        return true;
    }
    // An older list for the same artists is shown while the fresh one loads.
    if st.feeds.new_releases.is_empty() {
        let list: Vec<Release> = cached.into_iter().filter(|r| !hidden_artist(&st.library, &r.artist)).take(20).collect();
        st.feeds.new_releases = list;
    }
    false
}

/// Loads "New from artists you follow" from the catalog: several requests for
/// each of up to 40 artists, about ten seconds. One run at a time; a load that
/// asked (`asked`) before the last run ended takes over what that one cached.
async fn refresh_releases(core: &Arc<Core>, asked: Instant, epoch: u64) {
    /// When the last run ended.
    static DONE: tokio::sync::Mutex<Option<Instant>> = tokio::sync::Mutex::const_new(None);
    let mut done = DONE.lock().await;
    if done.is_some_and(|at| at >= asked) && restore_releases(core) {
        emit_feeds(core);
        return;
    }
    // No artist would answer, and that empty list would stay for 12 hours.
    if crate::storage::is_offline() {
        return;
    }
    let Some(b) = core.backend() else { return };
    let (scope, mut artists) = {
        let st = core.st();
        (scope_in(&st), release_artists(&st))
    };
    let mut missing = artists.clone();
    let mut list: Vec<Release> = Vec::new();
    let current = loop {
        let Ok(found) = b.new_releases(missing, RELEASE_DAYS).await else { return };
        for r in found {
            if !list.iter().any(|x| x.id == r.id) {
                list.push(r);
            }
        }
        let mut st = core.st();
        // Signed in or out meanwhile: these are another account's artists.
        if scope_in(&st) != scope {
            return;
        }
        // Followed meanwhile (here or on another device): those are still to
        // load. Unfollowed: their releases go.
        let now = release_artists(&st);
        missing = now.iter().filter(|n| !artists.contains(n)).cloned().collect();
        artists = now;
        if missing.is_empty() {
            list.retain(|r| artists.iter().any(|a| r.artist.eq_ignore_ascii_case(a)));
            list.sort_by(|a, b| b.released.cmp(&a.released));
            let shown: Vec<Release> = list.iter().filter(|r| !hidden_artist(&st.library, &r.artist)).take(20).cloned().collect();
            st.feeds.new_releases = shown;
            break st.feeds.epoch == epoch;
        }
    };
    save_releases_cache(&scope, &artists, &list);
    *done = Some(Instant::now());
    // After a reload the feeds may be empty for a moment: that load shows the
    // list itself.
    if current {
        emit_feeds(core);
    }
}

impl Core {
    /// Only "New from artists you follow", complete when this returns (the
    /// MCP tool; Home shows the row before its releases are fresh).
    pub(crate) async fn load_new_releases(self: &Arc<Self>) {
        sync_glyph_follows(self);
        let (asked, epoch) = (Instant::now(), self.st().feeds.epoch);
        if !restore_releases(self) {
            refresh_releases(self, asked, epoch).await;
        }
    }
}

/// Follow / unfollow: only that artist's releases join or leave the row.
pub fn follow_changed(core: &Arc<Core>, name: String, now: bool) {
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
        let Ok(found) = b.new_releases(vec![name], RELEASE_DAYS).await else { return };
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

/// Last session's rows, for the parts of Home that are empty now.
struct SavedRows {
    /// Trending and recommendations.
    feeds: Option<(Vec<Track>, Vec<Track>)>,
    charts: Option<CommunityCharts>,
    mixes: Option<SavedMixes>,
}

/// Reads them without the state lock: the files can be slow on a phone.
fn read_saved_rows(core: &Core, scope: &std::path::Path) -> SavedRows {
    let (feeds, charts, mixes, server) = {
        let st = core.st();
        (feeds_empty(&st), charts_empty(&st), st.feeds.mixes.is_empty() && st.config.taste.enabled, st.config.effective_server_url().to_string())
    };
    SavedRows {
        feeds: if feeds { load_feeds_cache(scope, STALE_FEEDS_S) } else { None },
        charts: if charts { load_charts_cache(scope, &server) } else { None },
        mixes: if mixes { glyph_core::paths::read_json(&saved_mixes_path(scope)) } else { None },
    }
}

fn feeds_empty(st: &crate::controller::State) -> bool {
    st.feeds.trending.is_empty() && st.feeds.recs.is_empty()
}

fn charts_empty(st: &crate::controller::State) -> bool {
    let f = &st.feeds;
    f.chart_stats.is_none() && f.community_liked.is_empty() && f.community_played.is_empty() && f.community_hot.is_empty()
}

/// Shows the saved rows. Another load may have filled some of them since they
/// were read: those stay.
fn restore_rows(st: &mut crate::controller::State, saved: SavedRows) {
    if let Some((trending, recs)) = saved.feeds.filter(|_| feeds_empty(st)) {
        let t: Vec<Track> = trending.into_iter().filter(|t| feed_ok(st, t)).collect();
        let r: Vec<Track> = recs.into_iter().filter(|t| feed_ok(st, t) && !st.library.taste.is_excluded(t)).collect();
        st.feeds.trending = t;
        st.feeds.recs = r;
    }
    if let Some(charts) = saved.charts.filter(|_| charts_empty(st)) {
        apply_charts(st, charts);
    }
    if let Some(mixes) = saved.mixes {
        restore_mixes(st, mixes);
    }
}

/// "Popular right now" and the community charts go on screen (and the charts
/// to disk) while the recommendations still load.
fn show_charts(core: &Core, scope: &std::path::Path, trending: &[Track], community: CommunityCharts) {
    let server = core.st().config.effective_server_url().to_string();
    save_charts_cache(scope, &server, &community);
    {
        let mut st = core.st();
        // Offline: keep what is on screen instead of an empty row.
        if !trending.is_empty() || st.feeds.trending.is_empty() {
            let list: Vec<Track> = trending.iter().filter(|t| feed_ok(&st, t)).take(20).cloned().collect();
            st.feeds.trending = list;
        }
        apply_charts(&mut st, community);
    }
    emit_feeds(core);
}

/// Loads "Recommended for you", "Popular right now" and the new releases;
/// every stage that is ready goes to the UI as a `home` event. The releases
/// come last, also after this returned.
pub async fn load_feeds(core: &Arc<Core>) -> Value {
    // Last session's feeds on screen at once (also before the backend is
    // up); the fresh ones replace them as they arrive.
    let (scope, epoch) = loop {
        let scope = scope_of(core);
        let saved = read_saved_rows(core, &scope);
        let mut st = core.st();
        // Signed in or out while the files were read: they are not this account's.
        if scope_in(&st) != scope {
            continue;
        }
        if st.feeds.loading {
            drop(st);
            return feeds_json(core);
        }
        restore_rows(&mut st, saved);
        st.feeds.loading = true;
        break (scope, st.feeds.epoch);
    };
    let asked = Instant::now();
    let releases_fresh = restore_releases(core);
    emit_feeds(core);
    let out = load_rows(core, scope, epoch).await;
    // Only now: the releases take up to 80 and more catalog requests, and
    // "Popular right now" would wait behind them. A reload meanwhile
    // (another epoch) loads them itself.
    if !releases_fresh && core.backend().is_some() && core.st().feeds.epoch == epoch {
        let core = core.clone();
        crate::rt::spawn(async move { refresh_releases(&core, asked, epoch).await });
    }
    out
}

/// Everything of [`load_feeds`] but the new releases.
async fn load_rows(core: &Arc<Core>, scope: std::path::PathBuf, epoch: u64) -> Value {
    // A reload (sign-in, sign-out, feedback) came after this load started.
    let stale = |core: &Arc<Core>| core.st().feeds.epoch != epoch;
    sync_glyph_follows(core);
    sync_glyph_likes(core);
    let Some(b) = core.backend() else {
        core.st().feeds.loading = false;
        return feeds_json(core);
    };
    // Data saver: reuse the last feeds for up to 12 hours.
    if core.st().config.storage.data_saver {
        if let Some((trending, recs)) = load_feeds_cache(&scope, 12 * 3600) {
            {
                let mut st = core.st();
                st.feeds.trending = trending;
                st.feeds.recs = recs.into_iter().filter(|t| !st.library.taste.is_excluded(t)).collect();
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
        // The charts do not wait for the recommendations (up to 10 s).
        let charts = async {
            let (trending, community) = futures::join!(b.trending(30), b.community_charts(20));
            let trending = trending.unwrap_or_default();
            if !stale(core) {
                show_charts(core, &scope, &trending, community);
            }
            trending
        };
        let (trending, server_resp) = futures::join!(
            charts,
            crate::taste::run_server_recommend(
                core,
                glyph_core::taste::TastePurpose::Home,
                seed_reqs,
                &[],
                Some(20),
            ),
        );
        if stale(core) {
            return feeds_json(core);
        }
        if let Some(resp) = server_resp {
            if !resp.recommendations.is_empty() || !resp.mixes.is_empty() {
                let hour = glyph_core::taste::local_hour();
                let date_key = crate::taste::today_key();
                {
                    let mut st = core.st();
                    let recs: Vec<Track> = resp
                        .recommendations
                        .into_iter()
                        .map(|r| r.track)
                        .filter(|t| {
                            feed_ok(&st, t)
                                && !st.library.is_hidden(&t.artist)
                                && !st.library.taste.is_excluded(t)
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
    show_charts(core, &scope, &trending, community);
    // Songs suggested by several seeds, onboarding picks, and collaborative artists.
    let mut found: Vec<(Track, f32)> = Vec::new();
    let mut sources = std::collections::HashMap::<String, Vec<String>>::new();
    for (seed, sim) in seeds.iter().zip(similar) {
        for (i, t) in sim.unwrap_or_default().into_iter().take(25).enumerate() {
            sources.entry(glyph_core::taste::song_key(&t)).or_default().push(seed.artist.clone());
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
                    && !st.library.taste.is_excluded(t)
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
            for t in &list {
                if let Some(artists) = sources.get(&glyph_core::taste::song_key(t)) {
                    crate::taste::remember_reason(&mut st.feeds, t, "similar", artists);
                }
            }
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
        st.feeds.reasons.clear();
        st.feeds.trending.clear();
        st.feeds.community_liked.clear();
        st.feeds.community_played.clear();
        st.feeds.community_hot.clear();
        st.feeds.chart_stats = None;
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

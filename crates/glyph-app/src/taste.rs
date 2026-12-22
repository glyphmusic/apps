//! App-layer orchestration for Glyph's server-first music taste engine:
//! - Default server mode: calls `POST /v1/taste/recommend` for Home feeds,
//!   Daily Mixes, Radio/Autoplay, collaborative filtering, tag enrichment, and
//!   real-time user-intent inference.
//! - Local-only opt-out (`config.taste.server_collab == false`): strictly
//!   on-device with zero server taste requests and cleared server caches.
//! - Visible Taste Profile snapshots, onboarding calibration, and explicit
//!   positive/negative feedback for tracks, genres/moods, and versions.

use crate::controller::Core;
use glyph_core::config::TasteConfig;
use glyph_core::taste::{
    self, SessionEventContext, Taste, TastePurpose, TasteRecommendResponse, TasteSeedTrack,
    TasteTagSignal,
};
use glyph_core::ListKey;
use glyph_protocol::taste::TasteCollabRequest;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

type Res<T = ()> = Result<T, String>;
type C<'a> = &'a Arc<Core>;

const COLLAB_TTL_S: u64 = 2 * 3600;

fn now_s() -> u64 {
    glyph_core::paths::now_unix()
}

fn current_hour() -> u8 {
    taste::local_hour()
}

pub fn today_key() -> String {
    taste::local_date_key()
}

/// Saved Home mixes of this account are made again (see `commands::settle_mixes`).
fn forget_mixes(core: &Core, what: crate::commands::ForgetMixes) {
    let scope = core.st().library.storage_path.0.clone().unwrap_or_else(glyph_core::Library::guest_path);
    crate::commands::forget_saved_mixes(&scope, what);
}

fn server_taste_available(core: &Core) -> bool {
    core.backend().is_some_and(|b| b.server_taste_available())
}

/// The place Glyph made that is playing now (a mix, a playlist Glyph made, a
/// radio queue), if any: a skip in its first seconds says the song does not
/// fit there (see [`glyph_core::taste::MisfitPlace`]).
pub fn misfit_place(st: &crate::controller::State) -> Option<glyph_core::taste::MisfitPlace> {
    if st.queue.current_is_manual() {
        return None;
    }
    queue_place(st)
}

pub fn queue_place(st: &crate::controller::State) -> Option<glyph_core::taste::MisfitPlace> {
    use glyph_core::taste::MisfitPlace;
    match st.playing_from.as_ref() {
        Some(ListKey::Mix { id, label, .. }) => MisfitPlace::of_mix(id, label),
        Some(ListKey::Playlist { id }) => MisfitPlace::of_origin(st.library.playlist(id).and_then(|p| p.origin.as_deref())),
        Some(_) => None,
        None => MisfitPlace::of_radio(&st.library.taste, st.radio_artist.as_deref()?),
    }
}

/// Maps the current queue/list source into a semantic listening context so skip
/// and completion signals reflect real user intention.
pub fn play_context_from_state(
    playing_from: Option<&ListKey>,
    context_label: Option<&str>,
    is_manual_queue: bool,
) -> SessionEventContext {
    if is_manual_queue {
        return SessionEventContext::Explicit;
    }
    if let Some(list) = playing_from {
        return match list {
            ListKey::Liked | ListKey::Playlist { .. } | ListKey::Downloads => {
                SessionEventContext::Library
            }
            ListKey::Album { .. } | ListKey::ArtistLiked { .. } => SessionEventContext::Explicit,
            ListKey::Recent => SessionEventContext::Unknown,
            ListKey::Mix { .. } => SessionEventContext::Radio,
        };
    }
    if let Some(ctx) = context_label {
        let low = ctx.to_lowercase();
        if low.starts_with("glyph drift · ") || low.contains("radio")
            || low.contains("mix")
            || low.contains("discovery")
            || low.contains("entdecken")
            || low.contains("empfohlen")
            || low.contains("recommended")
        {
            return SessionEventContext::Radio;
        }
        if low.contains("search") || low.contains("suche") {
            return SessionEventContext::Search;
        }
    }
    SessionEventContext::Unknown
}

/// Returns the complete visible Taste Profile snapshot for the UI.
pub fn taste_profile(core: C) -> Value {
    let server_ok = server_taste_available(core);
    let st = core.st();
    let prof = taste::build_profile(
        &st.library,
        &st.config.taste,
        server_ok,
        now_s(),
        current_hour(),
    );
    serde_json::to_value(prof).unwrap_or_else(|_| json!({}))
}

/// Returns the current Daily Mixes (building locally on demand if none are cached yet).
pub fn taste_mixes(core: C) -> Value {
    let scope = core.st().library.storage_path.0.clone().unwrap_or_else(glyph_core::Library::guest_path);
    let mut st = core.st();
    if !st.config.taste.enabled {
        return json!([]);
    }
    // Home restores the weekly mix early: today's daily mixes can still be missing.
    if !st.feeds.mixes.iter().any(|m| m.kind != "weekly") {
        let taste = Taste::from_library(&st.library);
        let hide = st.config.audio.hide_explicit;
        let pool: Vec<Track> = st
            .feeds
            .recs
            .iter()
            .chain(st.feeds.trending.iter())
            .cloned()
            .collect();
        let fresh = taste::build_daily_mixes(
            &st.library,
            &taste,
            &pool,
            &today_key(),
            current_hour(),
            hide,
        );
        crate::commands::settle_mixes(&scope, &mut st, fresh, &pool);
    }
    serde_json::to_value(&st.feeds.mixes).unwrap_or_else(|_| json!([]))
}

pub(crate) fn remember_reason(feeds: &mut crate::controller::Feeds, track: &Track, reason: &str, artists: &[String]) {
    let k = taste::song_key(track);
    feeds.reasons.retain(|(key, _)| *key != k);
    feeds.reasons.push_front((k, json!({ "reason": reason, "because_of": artists.iter().take(2).collect::<Vec<_>>() })));
    feeds.reasons.truncate(240);
}

pub(crate) fn remember_similar(core: &Core, tracks: &[Track], seeds: &[Track]) {
    let mut st = core.st();
    let artists: Vec<_> = seeds.iter().take(2).map(|s| s.artist.clone()).collect();
    for t in tracks {
        remember_reason(&mut st.feeds, t, "similar", &artists);
    }
}

pub fn taste_reason(core: C, track: Track) -> Value {
    let drift = crate::discover::is_drift_pick(core, &track);
    let st = core.st();
    let k = taste::song_key(&track);
    st.feeds.reasons.iter().find(|(key, _)| *key == k)
        .filter(|(_, detail)| st.config.taste.is_server_mode() || detail["reason"] == "similar")
        .map(|(_, detail)| detail.clone())
        .unwrap_or_else(|| if drift { json!({ "reason": "drift" }) } else { Value::Null })
}

pub fn taste_snooze_track(core: C, track: Track, days: u8) {
    {
        let mut st = core.st();
        st.library.taste.snooze(&track, days, now_s());
        crate::commands::forget_theme_mixes(&mut st.feeds);
    }
    core.library_changed();
    crate::commands::reload_feeds(core);
}

/// Runs the server-first Taste Engine (`POST /v1/taste/recommend`) when Server
/// Taste is enabled (default) and the server supports `capability::TASTE_ENGINE`.
/// Returns `None` when opted out to Local-only, offline, or on an older server,
/// allowing callers to fall back seamlessly to the local engine.
pub async fn run_server_recommend(
    core: &Arc<Core>,
    purpose: TastePurpose,
    seed_tracks: Vec<TasteSeedTrack>,
    extra_exclude_keys: &[String],
    limit: Option<usize>,
) -> Option<TasteRecommendResponse> {
    if crate::storage::is_offline() {
        return None;
    }
    let b = core.backend()?;
    if !b.server_taste_engine_available() {
        return None;
    }
    let req = {
        let st = core.st();
        if !st.config.taste.is_server_mode() {
            return None;
        }
        let now = now_s();
        let hour = current_hour();
        let is_weekend = taste::local_is_weekend();
        let taste = Taste::from_library_context(&st.library, now, hour, is_weekend);
        if taste.is_empty() && seed_tracks.is_empty() {
            return None;
        }
        taste.build_recommend_request(
            &st.library,
            purpose,
            seed_tracks,
            extra_exclude_keys,
            today_key(),
            hour,
            is_weekend,
            st.config.audio.hide_explicit,
            now,
            limit,
        )
    };

    let resp = tokio::time::timeout(Duration::from_secs(10), b.taste_recommend(req))
        .await
        .ok()?
        .ok()??;

    // Re-check opt-out in case the user switched to Local-only while request was in flight.
    let now = now_s();
    let updated = {
        let mut st = core.st();
        if !st.config.taste.is_server_mode() {
            return None;
        }
        for rec in &resp.recommendations {
            remember_reason(&mut st.feeds, &rec.track, &rec.reason, &rec.because_of);
        }
        if !resp.artist_tags.is_empty() {
            st.library.taste.merge_artist_tags(&resp.artist_tags, now);
        }
        if !resp.collab.recommendations.is_empty() || resp.collab.model_ready {
            st.library.taste.set_collab_cache(resp.collab.clone(), now);
        }
        st.library.taste.last_server_intent = Some(resp.intent.clone());
        true
    };
    if updated {
        core.library_changed_soon();
    }
    Some(resp)
}

/// Runs bounded metadata tag enrichment and (when in server mode on an older
/// server without `TASTE_ENGINE`) collaborative filtering. Strictly respects
/// local-only opt-out.
pub async fn enrich_and_sync(core: &Arc<Core>, force: bool) {
    if crate::storage::is_offline() {
        return;
    }
    let Some(b) = core.backend() else { return };
    let (cfg, missing_tags, collab_req, need_collab) = {
        let st = core.st();
        let cfg = st.config.taste.clone();
        if !cfg.enabled {
            return;
        }
        let now = now_s();
        let taste = Taste::from_library_at(&st.library, now);
        let missing = if cfg.metadata_enrichment {
            taste.missing_tag_artists(&st.library, now, 18)
        } else {
            Vec::new()
        };
        let collab_stale = force
            || st
                .library
                .taste
                .collab_cache
                .as_ref()
                .is_none_or(|c| now.saturating_sub(c.fetched_at_s) >= COLLAB_TTL_S);
        let need_collab = cfg.server_collab && collab_stale && !taste.is_empty();
        let req = if need_collab {
            let prof = taste::build_profile(&st.library, &cfg, true, now, current_hour());
            let genre_scores = prof
                .top_genres
                .iter()
                .map(|g| TasteTagSignal { tag: g.name.clone(), score: g.score })
                .collect();
            let mood_scores = prof
                .moods
                .iter()
                .map(|m| TasteTagSignal { tag: m.name.clone(), score: m.score })
                .collect();
            let session_pairs = st
                .library
                .taste
                .session_pairs
                .iter()
                .take(12)
                .map(|(a, b, _)| (a.clone(), b.clone()))
                .collect();
            Some(TasteCollabRequest {
                positive: taste.top_positive_signals(30),
                negative: taste.negative_artists(25),
                avoided_tags: taste.avoided_tags(15),
                genre_scores,
                mood_scores,
                session_pairs,
                limit: Some(15),
                contribute: true,
            })
        } else {
            None
        };
        (cfg, missing, req, need_collab)
    };

    let mut changed = false;
    let now = now_s();

    // 1. Metadata tag enrichment (server cache when server mode is on, else local direct Deezer).
    if !missing_tags.is_empty() {
        if let Ok(Ok(items)) = tokio::time::timeout(
            Duration::from_secs(8),
            b.taste_tags(missing_tags, cfg.server_collab),
        )
        .await
        {
            if !items.is_empty() {
                core.st().library.taste.merge_artist_tags(&items, now);
                changed = true;
            }
        }
    }

    // 2. Server collaborative filtering (strictly skipped if user opted out to local-only).
    if need_collab {
        if let Some(req) = collab_req {
            if let Ok(Ok(Some(resp))) =
                tokio::time::timeout(Duration::from_secs(8), b.taste_collab(req)).await
            {
                let mut st = core.st();
                if st.config.taste.is_server_mode() {
                    st.library.taste.set_collab_cache(resp, now);
                    changed = true;
                }
            }
        }
    } else if !cfg.server_collab {
        let mut st = core.st();
        if st.library.taste.collab_cache.is_some() || st.library.taste.last_server_intent.is_some() {
            st.library.taste.clear_collab_cache();
            changed = true;
        }
    }

    if changed {
        core.library_changed_soon();
    }
}

/// Forces a refresh of server/local taste recommendations, tags, Daily Mixes, and Home feeds.
pub async fn taste_refresh(core: C<'_>) -> Res<Value> {
    let server_engine = {
        let st = core.st();
        st.config.taste.is_server_mode()
            && core.backend().is_some_and(|b| b.server_taste_engine_available())
    };
    if !server_engine {
        enrich_and_sync(core, true).await;
    }
    forget_mixes(core, crate::commands::ForgetMixes::Daily);
    crate::commands::reload_feeds(core);
    if server_engine {
        // Also eagerly update tags/collab/intent for the immediate Taste Profile return value.
        let _ = run_server_recommend(core, TastePurpose::Home, Vec::new(), &[], Some(16)).await;
    }
    Ok(taste_profile(core))
}

/// Fetches genre-diverse starter artists & tracks for the onboarding picker.
pub async fn taste_onboarding_catalog(core: C<'_>) -> Res<Value> {
    let catalog = match core.backend() {
        Some(b) => tokio::time::timeout(Duration::from_secs(6), b.taste_onboarding())
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_else(fallback_onboarding_catalog),
        None => fallback_onboarding_catalog(),
    };
    serde_json::to_value(catalog).map_err(|e| e.to_string())
}

fn fallback_onboarding_catalog() -> glyph_protocol::OnboardingCatalogResponse {
    const STARTERS: &[(&str, &str)] = &[
        ("Tame Impala", "Indie"),
        ("Arctic Monkeys", "Indie Rock"),
        ("Men I Trust", "Dream Pop"),
        ("Daft Punk", "French House"),
        ("Fred again..", "House"),
        ("Kaytranada", "House"),
        ("Kendrick Lamar", "Hip-Hop"),
        ("Tyler, The Creator", "Hip-Hop"),
        ("Travis Scott", "Trap"),
        ("Frank Ocean", "R&B"),
        ("SZA", "R&B"),
        ("The Weeknd", "Pop"),
        ("Billie Eilish", "Pop"),
        ("Dua Lipa", "Pop"),
        ("Radiohead", "Alternative"),
        ("Linkin Park", "Rock"),
        ("Metallica", "Metal"),
        ("Deftones", "Metal"),
        ("Miles Davis", "Jazz"),
        ("Nujabes", "Lo-Fi"),
        ("Lana Del Rey", "Dream Pop"),
        ("Bon Iver", "Folk & Acoustic"),
        ("Bad Bunny", "Latin"),
        ("Burna Boy", "Afrobeats"),
        ("Hans Zimmer", "Soundtrack"),
        ("Ludovico Einaudi", "Classical"),
        ("Gorillaz", "Alternative"),
        ("Flume", "Future Bass"),
    ];
    let mut genres = Vec::new();
    let mut artists = Vec::with_capacity(STARTERS.len());
    for &(name, genre) in STARTERS {
        if !genres.iter().any(|g: &String| g == genre) {
            genres.push(genre.to_string());
        }
        artists.push(glyph_protocol::OnboardingArtist {
            name: name.to_string(),
            genre: genre.to_string(),
            photo: None,
            sample_track: None,
        });
    }
    glyph_protocol::OnboardingCatalogResponse {
        genres,
        artists,
        tracks: Vec::new(),
    }
}

/// Saves onboarding favorites (artists, songs, genres), triggers enrichment
/// and feed refresh, and returns the updated Taste Profile.
pub async fn taste_onboarding_save(
    core: C<'_>,
    artists: Vec<String>,
    tracks: Vec<Track>,
    genres: Vec<String>,
    follow_artists: Option<bool>,
) -> Res<Value> {
    {
        let mut st = core.st();
        st.library
            .taste
            .set_onboarding(artists.clone(), tracks, genres);
        if follow_artists == Some(true) {
            for a in &artists {
                if !st.library.is_following(a) {
                    st.library.toggle_follow(a, None);
                }
            }
        }
    }
    forget_mixes(core, crate::commands::ForgetMixes::Daily);
    core.library_changed();
    let core_bg = core.clone();
    crate::rt::spawn(async move {
        enrich_and_sync(&core_bg, true).await;
        crate::commands::reload_feeds(&core_bg);
    });
    Ok(taste_profile(core))
}

/// Marks or unmarks a single track as "Not interested / Disliked".
pub fn taste_dislike_track(core: C, track: Track, disliked: bool) -> Value {
    {
        let mut st = core.st();
        st.library.taste.set_disliked_track(&track, disliked);
        if disliked {
            let k = glyph_core::dedupe::track_key(&track);
            st.feeds
                .recs
                .retain(|t| glyph_core::dedupe::track_key(t) != k);
            for mix in &mut st.feeds.mixes {
                mix.tracks
                    .retain(|t| glyph_core::dedupe::track_key(t) != k);
            }
            for e in st.feeds.theme_mixes.values_mut() {
                if let Some(mix) = &mut e.mix {
                    mix.tracks.retain(|t| glyph_core::dedupe::track_key(t) != k);
                }
            }
        }
    }
    core.library_changed();
    crate::commands::reload_feeds(core);
    taste_profile(core)
}

/// Sets explicit like (`+1`), dislike (`-1`), or neutral (`None`) for a genre or mood.
pub fn taste_tag_feedback(core: C, tag: String, preference: Option<i8>) -> Value {
    {
        let mut st = core.st();
        st.library.taste.set_tag_feedback(&tag, preference);
        crate::commands::forget_theme_mixes(&mut st.feeds);
    }
    forget_mixes(core, crate::commands::ForgetMixes::Daily);
    core.library_changed();
    crate::commands::reload_feeds(core);
    taste_profile(core)
}

/// Sets explicit prefer (`+1`), avoid (`-1`), or neutral (`None`) for a version/style.
pub fn taste_version_feedback(core: C, style: String, preference: Option<i8>) -> Value {
    {
        let mut st = core.st();
        st.library.taste.set_version_feedback(&style, preference);
        crate::commands::forget_theme_mixes(&mut st.feeds);
    }
    forget_mixes(core, crate::commands::ForgetMixes::Daily);
    core.library_changed();
    crate::commands::reload_feeds(core);
    taste_profile(core)
}

/// Resets learned taste signals and explicit taste preferences.
pub fn taste_reset(core: C) -> Value {
    {
        let mut st = core.st();
        st.library.taste.reset();
        st.feeds.reasons.clear();
        st.library.recommendation_feedback.clear();
        st.feeds.mixes.clear();
        crate::commands::forget_theme_mixes(&mut st.feeds);
    }
    forget_mixes(core, crate::commands::ForgetMixes::All);
    core.library_changed();
    crate::commands::reload_feeds(core);
    taste_profile(core)
}

/// The Taste Profile as a file to save (`glyph-taste.json`).
pub fn taste_export(core: C) -> Value {
    let file = glyph_core::sync::export_taste(&core.st().library.taste);
    json!({ "name": "glyph-taste.json", "text": serde_json::to_string_pretty(&file).unwrap_or_default() })
}

/// Reads a Taste file (or a whole account export) and merges it into the
/// Taste Profile. Returns the updated profile and how many entries were taken.
pub fn taste_import(core: C, text: &str) -> Result<Value, String> {
    let file: Value = serde_json::from_str(text).map_err(|_| "not a Glyph taste file".to_string())?;
    let n = {
        let mut st = core.st();
        crate::commands::forget_theme_mixes(&mut st.feeds);
        glyph_core::sync::import_taste(&mut st.library.taste, &file)
    };
    if n == 0 {
        return Err("no taste data in this file".into());
    }
    forget_mixes(core, crate::commands::ForgetMixes::All);
    core.library_changed();
    crate::commands::reload_feeds(core);
    Ok(json!({ "imported": n, "profile": taste_profile(core) }))
}

/// Hook called when `config.taste` changes in Settings (including Server -> Local-only opt-out).
pub fn on_taste_config_changed(core: &Arc<Core>, old: &TasteConfig, new: &TasteConfig) {
    if old == new {
        return;
    }
    if !new.server_collab || !new.enabled {
        let mut cleared = false;
        {
            let mut st = core.st();
            if st.library.taste.collab_cache.is_some()
                || st.library.taste.last_server_intent.is_some()
            {
                st.library.taste.clear_collab_cache();
                cleared = true;
            }
            if !new.enabled {
                st.feeds.mixes.clear();
                crate::commands::forget_theme_mixes(&mut st.feeds);
            }
        }
        if !new.enabled {
            forget_mixes(core, crate::commands::ForgetMixes::All);
        }
        if cleared {
            core.library_changed();
        }
    }
    if new.enabled && new.server_collab && (!old.server_collab || !old.enabled) {
        // Back on the server: the account gets what changed here meanwhile.
        crate::account::library_changed(core);
        let core_bg = core.clone();
        crate::rt::spawn(async move {
            enrich_and_sync(&core_bg, true).await;
            crate::commands::reload_feeds(&core_bg);
        });
    } else {
        crate::commands::reload_feeds(core);
    }
}

//! Derive listening preferences and current intent from a library snapshot.

use super::graph::{build_artist_graph, build_artist_links};
use super::{
    credited, credited_named, detect_versions, local_hour, local_is_weekend, song_key, title_case,
    user_region, ArtistSignal, SessionEvent, Taste, TimeBucket, DEFAULT_ODD_VERSIONS,
    SESSION_WINDOW_S, VERSION_STYLES,
};
use crate::dedupe::{normalize_artist, normalize_title, primary_artist};
use crate::library::Library;
use glyph_protocol::taste::{
    artist_genres, builtin_artist_genres, classify_tags_full, extract_query_intent, mood_energy_valence,
    InferredIntent, ListeningMode, SessionEventContext, SessionEventOutcome,
};
use std::collections::{BTreeMap, HashMap, HashSet};

const LONG_DECAY_HALF_LIFE_S: f64 = 45.0 * 86_400.0;

/// Time decay factor in `0.1..=1.0` with a 45-day long-term half-life.
fn recency_decay(last_s: u64, now_s: u64) -> f32 {
    if last_s == 0 || now_s <= last_s {
        return 1.0;
    }
    let age = (now_s - last_s) as f64;
    ((-age / LONG_DECAY_HALF_LIFE_S).exp2() as f32).clamp(0.10, 1.0)
}

/// Per-genre time-of-day lift from the plays and skips of each artist per
/// time of day. A genre that makes up 30 % of all listening but 60 % of the
/// evenings gets a positive evening lift; skips at a time pull it down
/// there. Few listens are pulled toward `0` (prior of 3).
fn build_genre_time(
    signals: &BTreeMap<String, ArtistSignal>,
    meta: &HashMap<String, (Vec<String>, Vec<String>, Vec<String>, Vec<String>)>,
) -> HashMap<String, [f32; 4]> {
    let mut pos: HashMap<String, [f32; 4]> = HashMap::new();
    let mut neg: HashMap<String, [f32; 4]> = HashMap::new();
    let mut all = [0.0f32; 4];
    for (k, sig) in signals {
        for b in 0..4 {
            all[b] += sig.time_buckets[b];
        }
        let Some((genres, ..)) = meta.get(k) else { continue };
        if genres.is_empty() {
            continue;
        }
        let share = 1.0 / genres.len().min(3) as f32;
        for g in genres.iter().take(3) {
            let p = pos.entry(g.clone()).or_default();
            for b in 0..4 {
                p[b] += sig.time_buckets[b] * share;
            }
            let n = neg.entry(g.clone()).or_default();
            for b in 0..4 {
                n[b] += sig.bucket_skips[b] * share;
            }
        }
    }
    let total: f32 = all.iter().sum();
    if total < 8.0 {
        return HashMap::new();
    }
    let mut out = HashMap::new();
    for (g, p) in pos {
        let n = neg.get(&g).copied().unwrap_or_default();
        let g_total: f32 = p.iter().sum();
        if g_total + n.iter().sum::<f32>() < 3.0 {
            continue;
        }
        let mut lifts = [0.0f32; 4];
        for b in 0..4 {
            let expected = g_total * all[b] / total;
            lifts[b] = ((p[b] - n[b] * 1.5 - expected) / (expected + 3.0)).clamp(-1.0, 1.0);
        }
        out.insert(g, lifts);
    }
    out
}

/// How much an artist's skips speak against it: `(penalty, excess rate)`.
/// The skip rate is pulled toward the listener's own `baseline` (Bayesian,
/// 1.5 listens of prior), only the part above it counts, and it grows with
/// the log of the evidence. A run of skips right now adds a short-term push.
fn skip_evidence(sig: &ArtistSignal, baseline: f32) -> (f32, f32) {
    let sk = sig.weighted_skips();
    let streak = sig.consecutive_skips.min(6) as f32 * 0.70;
    if sk <= 0.0 {
        return (streak, 0.0);
    }
    const PRIOR: f32 = 1.5;
    let n = sk + sig.plays as f32;
    let rate = (sk + baseline * PRIOR) / (n + PRIOR);
    let excess = (rate - baseline).max(0.0);
    (excess * (1.0 + n).ln() * 6.0 + streak, excess)
}

/// Sublinear log-power compression so a single heavily-liked artist never
/// squashes the rest of a listener's multi-genre library to near-zero.
fn sublinear_pos(v: f32) -> f32 {
    if v <= 0.0 {
        0.0
    } else {
        (1.0 + v).ln().powf(1.15)
    }
}

impl Taste {
    pub fn from_library(lib: &Library) -> Self {
        Self::from_library_at(lib, crate::paths::now_unix())
    }

    pub fn from_library_at(lib: &Library, now_s: u64) -> Self {
        Self::from_library_context(lib, now_s, local_hour(), local_is_weekend())
    }

    pub fn from_library_context(lib: &Library, now_s: u64, hour: u8, is_weekend: bool) -> Self {
        let mut raw_w: HashMap<String, f32> = HashMap::new();
        let mut display_map: HashMap<String, String> = HashMap::new();
        let mut reasons: HashMap<String, Vec<String>> = HashMap::new();

        let add_reason = |reasons: &mut HashMap<String, Vec<String>>, k: &str, r: &str| {
            let list = reasons.entry(k.to_string()).or_default();
            if !list.iter().any(|x| x == r) {
                list.push(r.to_string());
            }
        };

        let add = |raw_w: &mut HashMap<String, f32>,
                   display_map: &mut HashMap<String, String>,
                   reasons: &mut HashMap<String, Vec<String>>,
                   credit: &str,
                   v: f32,
                   reason: Option<&str>| {
            for (norm, disp) in credited_named(credit) {
                *raw_w.entry(norm.clone()).or_default() += v;
                display_map.entry(norm.clone()).or_insert(disp);
                if let Some(r) = reason {
                    add_reason(reasons, &norm, r);
                }
            }
        };

        // Explicit positive library signals (sublinear cap per artist on liked)
        let mut liked_per_artist: HashMap<String, u32> = HashMap::new();
        for t in &lib.liked {
            for (norm, disp) in credited_named(&t.artist) {
                let c = liked_per_artist.entry(norm.clone()).or_default();
                *c += 1;
                // Diminishing returns after 5 liked songs so one artist can't drown out others.
                let step = 3.0 / (1.0 + (*c - 1) as f32 * 0.22);
                *raw_w.entry(norm.clone()).or_default() += step;
                display_map.entry(norm.clone()).or_insert(disp);
                add_reason(&mut reasons, &norm, "liked");
            }
        }
        for f in &lib.followed {
            add(&mut raw_w, &mut display_map, &mut reasons, &f.name, 6.0, Some("followed"));
        }
        for pl in &lib.playlists {
            if pl.shared_by.is_some() {
                continue;
            }
            let mut per_pl: HashMap<String, u32> = HashMap::new();
            for t in &pl.tracks {
                for (norm, disp) in credited_named(&t.artist) {
                    let c = per_pl.entry(norm.clone()).or_default();
                    *c += 1;
                    if *c <= 3 {
                        *raw_w.entry(norm.clone()).or_default() += 1.0;
                        display_map.entry(norm.clone()).or_insert(disp);
                        add_reason(&mut reasons, &norm, "playlist");
                    }
                }
            }
        }

        // Onboarding picks (cold-start bootstrap)
        for a in &lib.taste.onboarding_artists {
            add(&mut raw_w, &mut display_map, &mut reasons, a, 6.5, Some("onboarding"));
        }
        for t in &lib.taste.onboarding_tracks {
            add(&mut raw_w, &mut display_map, &mut reasons, &t.artist, 4.0, Some("onboarding"));
        }

        // Implicit listening & recency
        for (i, t) in lib.recent_tracks().enumerate() {
            if lib.taste.is_disliked_track(t) {
                continue;
            }
            if lib
                .taste
                .track_signals
                .get(&song_key(t))
                .is_some_and(|s| s.plays == 0 && s.total_skips() > 0)
            {
                continue;
            }
            add(&mut raw_w, &mut display_map, &mut reasons, &t.artist, 1.5 * 0.96f32.powi(i as i32), Some("recent"));
        }
        for (a, n) in &lib.artist_plays {
            for norm in credited(a) {
                let tracked = lib
                    .taste
                    .artist_signals
                    .get(&norm)
                    .map_or(0, |s| s.plays.saturating_add(s.total_skips()));
                let legacy_plays = n.saturating_sub(tracked);
                if legacy_plays > 0 {
                    *raw_w.entry(norm.clone()).or_default() += (1.0 + legacy_plays as f32).ln() * 1.2;
                    if legacy_plays >= 3 {
                        add_reason(&mut reasons, &norm, "frequent");
                    }
                }
            }
        }
        for (a, n) in &lib.artist_skips {
            for norm in credited(a) {
                let tracked = lib
                    .taste
                    .artist_signals
                    .get(&norm)
                    .map_or(0, |s| s.total_skips());
                let legacy_skips = n.saturating_sub(tracked);
                if legacy_skips > 0 {
                    *raw_w.entry(norm.clone()).or_default() -= (legacy_skips as f32).min(10.0) * 0.6;
                    if legacy_skips >= 3 {
                        add_reason(&mut reasons, &norm, "skips");
                    }
                }
            }
        }

        // Rich implicit behavioral & intent signals (dual-horizon!)
        let mut artist_time: HashMap<String, [f32; 4]> = HashMap::new();
        let mut recent_raw: HashMap<String, f32> = HashMap::new();
        // Everyone skips: a quarter to half of all songs, in every context
        // (Donier 2020, Meggetto et al. 2021). So an artist counts against the
        // listener only when skipped more often than the listener's own
        // usual rate, and counts give confidence, not preference (Hu, Koren
        // & Volinsky 2008). Prior: 25 % over 20 listens.
        let baseline_skip = {
            let (sk, all) = lib.taste.artist_signals.values().fold((0.0f32, 0.0f32), |(sk, all), s| {
                let w = s.weighted_skips();
                (sk + w, all + w + s.plays as f32)
            });
            ((sk + 0.25 * 20.0) / (all + 20.0)).clamp(0.10, 0.50)
        };
        for (norm, sig) in &lib.taste.artist_signals {
            if !sig.display.is_empty() {
                display_map.entry(norm.clone()).or_insert_with(|| sig.display.clone());
            }
            let decay = recency_decay(sig.last_event_s, now_s);
            let chosen_completions = sig.completions as f32 - sig.passive_completions.min(sig.completions) as f32 * 0.5;
            let pos = (1.0 + sig.plays as f32).ln() * 1.1
                + (1.0 + chosen_completions).ln() * 1.45
                + (1.0 + sig.replays as f32).ln() * 2.15
                + (1.0 + sig.deliberate_plays as f32).ln() * 0.85;
            let (neg, excess_skip) = skip_evidence(sig, baseline_skip);
            let abandon = sig.abandon_rate();
            let short_momentum = sig.decayed_recent(now_s);
            if short_momentum > 0.1 {
                recent_raw.insert(norm.clone(), short_momentum);
            }
            // Dual-horizon blend: long-term decayed signal + short-term 7-day phase momentum.
            let delta = (pos - neg) * decay + short_momentum * 0.45;
            *raw_w.entry(norm.clone()).or_default() += delta;
            if sig.replays >= 2 {
                add_reason(&mut reasons, norm, "replayed");
            }
            if sig.completions >= 3 && abandon < 0.3 {
                add_reason(&mut reasons, norm, "frequent");
            }
            if excess_skip >= 0.2 && sig.total_skips() >= 2 {
                add_reason(&mut reasons, norm, "high_skips");
            }
            let sum_t: f32 = sig.time_buckets.iter().sum();
            if sum_t > 0.0 {
                artist_time.insert(
                    norm.clone(),
                    [
                        sig.time_buckets[0] / sum_t,
                        sig.time_buckets[1] / sum_t,
                        sig.time_buckets[2] / sum_t,
                        sig.time_buckets[3] / sum_t,
                    ],
                );
            }
        }

        // Explicit recommendation feedback
        for (a, preference) in &lib.recommendation_feedback {
            let reason = if *preference > 0 { "more" } else { "less" };
            let delta = if *preference > 0 { 8.0 } else { -12.0 };
            for norm in credited(a) {
                *raw_w.entry(norm.clone()).or_default() += delta;
                add_reason(&mut reasons, &norm, reason);
            }
        }

        // Recent search picks AND search query genre/mood/era intent
        let mut query_genres: Vec<String> = Vec::new();
        let mut query_moods: Vec<String> = Vec::new();
        let mut query_eras: Vec<String> = Vec::new();
        for (i, item) in lib.search_items.iter().take(40).enumerate() {
            let fade = 0.95f32.powi(i as i32);
            match item {
                crate::library::SearchItem::Artist { name, .. } => {
                    add(&mut raw_w, &mut display_map, &mut reasons, name, 2.5 * fade, None);
                }
                crate::library::SearchItem::Song { track } => {
                    add(&mut raw_w, &mut display_map, &mut reasons, &track.artist, 1.5 * fade, None);
                }
                crate::library::SearchItem::Query { text } if i < 10 => {
                    let (gs, ms, es) = extract_query_intent(text);
                    for g in gs {
                        if !query_genres.contains(&g) { query_genres.push(g); }
                    }
                    for m in ms {
                        if !query_moods.contains(&m) { query_moods.push(m); }
                    }
                    for e in es {
                        if !query_eras.contains(&e) { query_eras.push(e); }
                    }
                }
                crate::library::SearchItem::Query { .. } => {}
            }
        }

        // Hidden / blocked artists
        let hidden: HashSet<String> = lib
            .hidden_artists
            .iter()
            .chain(
                lib.recommendation_feedback
                    .iter()
                    .filter(|(_, v)| **v <= -2)
                    .map(|(a, _)| a),
            )
            .flat_map(|h| credited(h))
            .collect();
        for h in &hidden {
            raw_w.remove(h);
            recent_raw.remove(h);
        }

        // Sublinear log-power normalization for positive artist weights!
        let max_pos_comp = raw_w
            .values()
            .filter(|v| **v > 0.0)
            .map(|v| sublinear_pos(*v))
            .fold(0.0f32, f32::max)
            .max(1.0);
        let max_neg = raw_w
            .values()
            .filter(|v| **v < 0.0)
            .map(|v| v.abs())
            .fold(0.0f32, f32::max)
            .max(4.0);
        let max_recent = recent_raw.values().cloned().fold(0.0f32, f32::max).max(1.0);

        let mut artists: HashMap<String, f32> = HashMap::new();
        let mut artist_affinities: HashMap<String, f32> = HashMap::new();
        let mut artist_recent: HashMap<String, f32> = HashMap::new();
        for (k, v) in raw_w {
            if v > 0.0 {
                let norm_v = (sublinear_pos(v) / max_pos_comp).clamp(0.0, 1.0);
                artists.insert(k.clone(), norm_v);
                artist_affinities.insert(k.clone(), norm_v);
            } else if v < 0.0 {
                let neg_v = -(v.abs() / max_neg).min(1.0);
                artist_affinities.insert(k, neg_v);
            }
        }
        for (k, v) in recent_raw {
            artist_recent.insert(k, (v / max_recent).clamp(0.0, 1.0));
        }
        for h in &hidden {
            artist_affinities.insert(h.clone(), -1.0);
        }

        // Track-level skip penalties, replay/curation love, recency fatigue & explicit dislikes
        let mut track_penalties: HashMap<String, f32> = HashMap::new();
        let mut track_love: HashMap<String, f32> = HashMap::new();
        let mut track_fatigue: HashMap<String, f32> = HashMap::new();
        for (k, sig) in &lib.taste.track_signals {
            let decay = recency_decay(sig.last_event_s, now_s);
            let sk = sig.weighted_skips();
            if sk > 0.0 {
                let pos = sig.plays as f32 + sig.completions as f32 * 0.8 + sig.replays as f32 * 1.4;
                let base = sk / (pos + sk + 1.5);
                let streak_boost = (sig.consecutive_skips.min(4) as f32) * 0.14;
                let pen = ((base + streak_boost) * decay).clamp(0.0, 1.0);
                if pen > 0.12 {
                    track_penalties.insert(k.clone(), pen);
                }
            }
            let love_raw = sig.replays as f32 * 0.45
                + sig.queue_adds as f32 * 0.25
                + sig.playlist_adds as f32 * 0.30
                + sig.saves.min(1) as f32 * 0.35
                + sig.deliberate_plays as f32 * 0.15;
            if love_raw > 0.0 {
                track_love.insert(k.clone(), (love_raw / (love_raw + 1.2)).clamp(0.0, 1.0));
            }
            // Recency fatigue: tracks played in the last 6 hours gently cool down in mixes.
            if sig.last_played_s > 0 && now_s >= sig.last_played_s {
                let age_s = now_s - sig.last_played_s;
                if age_s < 6 * 3600 {
                    let fat = (1.0 - (age_s as f32 / (6.0 * 3600.0))).clamp(0.0, 1.0);
                    track_fatigue.insert(k.clone(), fat);
                }
            }
        }
        let disliked_tracks: HashSet<String> = lib.taste.disliked_tracks.keys().cloned().collect();
        for dk in &disliked_tracks {
            track_penalties.insert(dk.clone(), 1.0);
        }

        // Artist genre/mood/era metadata map (cached + built-in fallback)
        let mut artist_meta: HashMap<String, (Vec<String>, Vec<String>, Vec<String>, Vec<String>)> =
            HashMap::new();
        for (k, c) in &lib.taste.artist_tags {
            if !c.artist.is_empty() {
                display_map.entry(k.clone()).or_insert_with(|| c.artist.clone());
            }
            let genres = artist_genres(k, &c.genres, &c.tags);
            let moods = if c.moods.is_empty() && !genres.is_empty() {
                classify_tags_full(&genres, k).1
            } else {
                c.moods.clone()
            };
            artist_meta.insert(k.clone(), (genres, moods, c.eras.clone(), c.similar.clone()));
        }
        for k in artist_affinities
            .keys()
            .chain(lib.taste.session_events.iter().map(|e| &e.artist))
        {
            let norm = normalize_artist(k);
            let key = if norm.is_empty() { k.clone() } else { norm };
            if !artist_meta.contains_key(&key) {
                if let Some(gs) = builtin_artist_genres(&key) {
                    let raw: Vec<String> = gs.iter().map(|s| (*s).to_string()).collect();
                    let (genres, moods, eras, _) = classify_tags_full(&raw, &key);
                    artist_meta.insert(key, (genres, moods, eras, Vec::new()));
                }
            }
        }

        let genre_time = build_genre_time(&lib.taste.artist_signals, &artist_meta);

        // Aggregate genre, mood & era scores with breadth bonus + explicit feedback
        let mut genre_raw: HashMap<String, f32> = HashMap::new();
        let mut genre_artists: HashMap<String, u32> = HashMap::new();
        let mut mood_raw: HashMap<String, f32> = HashMap::new();
        let mut era_raw: HashMap<String, f32> = HashMap::new();

        // The old picker automatically saved Electronic with these starter artists.
        let legacy_electronic = lib.taste.onboarding_artists.iter().any(|a| {
            matches!(normalize_artist(a).as_str(), "daft punk" | "fred again" | "flume")
        });
        for g in &lib.taste.onboarding_genres {
            if g != "Electronic" || !legacy_electronic {
                *genre_raw.entry(g.clone()).or_default() += 1.25;
            }
        }
        for g in &query_genres {
            *genre_raw.entry(g.clone()).or_default() += 0.55;
        }
        for m in &query_moods {
            *mood_raw.entry(m.clone()).or_default() += 0.55;
        }
        for e in &query_eras {
            *era_raw.entry(e.clone()).or_default() += 0.60;
        }

        for (artist_k, aff) in &artist_affinities {
            if let Some((genres, moods, eras, _)) = artist_meta.get(artist_k) {
                let eff_aff = if *aff >= 0.0 { *aff } else { *aff * 0.35 };
                for (i, g) in genres.iter().enumerate() {
                    let rank_w = 1.0 / (1.0 + i as f32 * 0.35);
                    *genre_raw.entry(g.clone()).or_default() += eff_aff * rank_w;
                    if *aff > 0.15 && i < 2 {
                        *genre_artists.entry(g.clone()).or_default() += 1;
                    }
                }
                for (i, m) in moods.iter().enumerate() {
                    let rank_w = 1.0 / (1.0 + i as f32 * 0.35);
                    *mood_raw.entry(m.clone()).or_default() += eff_aff * rank_w;
                }
                for e in eras {
                    *era_raw.entry(e.clone()).or_default() += eff_aff * 0.7;
                }
            }
        }
        // Genre breadth lift: genres supported by multiple distinct loved artists gain confidence.
        for (g, v) in &mut genre_raw {
            if *v > 0.0 {
                let distinct = genre_artists.get(g).copied().unwrap_or(1);
                *v *= 1.0 + 0.18 * (distinct as f32).ln();
            }
        }

        // Apply explicit tag feedback (`+1` / `-1`).
        for (tag_l, pref) in &lib.taste.tag_feedback {
            let delta = if *pref > 0 { 2.5 } else { -3.5 };
            let mut matched = false;
            for (g, v) in &mut genre_raw {
                if g.to_lowercase() == *tag_l {
                    *v += delta;
                    matched = true;
                }
            }
            for (m, v) in &mut mood_raw {
                if m.to_lowercase() == *tag_l {
                    *v += delta;
                    matched = true;
                }
            }
            if !matched {
                let label = title_case(tag_l);
                *genre_raw.entry(label).or_default() += delta;
            }
        }

        let normalize_signed = |raw: HashMap<String, f32>| -> HashMap<String, f32> {
            let max_p = raw.values().cloned().fold(0.0f32, f32::max).max(1.0);
            let max_n = raw
                .values()
                .filter(|v| **v < 0.0)
                .map(|v| v.abs())
                .fold(0.0f32, f32::max)
                .max(1.5);
            raw.into_iter()
                .map(|(k, v)| {
                    let s = if v >= 0.0 {
                        (v / max_p).min(1.0)
                    } else {
                        -(v.abs() / max_n).min(1.0)
                    };
                    (k, s)
                })
                .collect()
        };
        let genre_scores = normalize_signed(genre_raw);
        let mood_scores = normalize_signed(mood_raw);
        let era_scores = normalize_signed(era_raw);

        // Adaptive version/style preferences
        let mut version_scores: HashMap<String, f32> = HashMap::new();
        for &style in VERSION_STYLES {
            let explicit = lib.taste.version_feedback.get(style).copied();
            let sig = lib.taste.version_signals.get(style);
            let liked_cnt = lib
                .liked
                .iter()
                .filter(|t| detect_versions(&t.title, t.album.as_deref()).contains(&style))
                .count() as f32;
            let score = if let Some(p) = explicit.filter(|p| *p != 0) {
                if p > 0 { 0.85 } else { -0.95 }
            } else {
                let plays = sig.map_or(0.0, |s| s.plays as f32 + s.completions as f32 * 0.7) + liked_cnt * 2.0;
                let skips = sig.map_or(0.0, |s| s.skips as f32);
                let total = plays + skips;
                if total >= 1.0 {
                    let prior = if DEFAULT_ODD_VERSIONS.contains(&style) { -0.55 } else { 0.0 };
                    let learned = (plays - skips * 1.25) / (total + 2.0);
                    let conf = (total / (total + 2.5)).clamp(0.0, 1.0);
                    (prior * (1.0 - conf) + learned * conf).clamp(-1.0, 1.0)
                } else if DEFAULT_ODD_VERSIONS.contains(&style) {
                    -0.55
                } else {
                    0.0
                }
            };
            version_scores.insert(style.to_string(), score);
        }

        // Variety score (normalized Shannon entropy across positive artists).
        let variety_score = {
            let vals: Vec<f32> = artists.values().copied().filter(|v| *v > 0.02).collect();
            if vals.len() <= 1 {
                0.0
            } else {
                let sum: f32 = vals.iter().sum();
                let h: f32 = vals
                    .iter()
                    .map(|v| {
                        let p = *v / sum;
                        -p * p.ln()
                    })
                    .sum();
                (h / (vals.len() as f32).ln()).clamp(0.0, 1.0)
            }
        };

        // Local real-time session intention inference
        let (intent, session_genres, session_moods, repelled_artists, repelled_genres, repelled_moods) =
            infer_local_intent(
                &lib.taste.session_events,
                &query_genres,
                &query_moods,
                &artist_meta,
                &genre_scores,
                &mood_scores,
                variety_score,
                hour,
                is_weekend,
                now_s,
            );

        let liked = lib.liked.iter().map(song_key).collect();
        let artist_links = build_artist_links(lib, &artist_meta, now_s);
        let artist_graph = build_artist_graph(lib, &artists, &artist_affinities, &hidden, &artist_links);
        let search_picks = lib
            .search_items
            .iter()
            .filter_map(|i| match i {
                crate::library::SearchItem::Song { track } => Some(song_key(track)),
                _ => None,
            })
            .collect();

        Self {
            artists,
            artist_recent,
            artist_affinities,
            artist_display: display_map,
            artist_reasons: reasons,
            artist_time,
            genre_time,
            artist_meta,
            genre_scores,
            mood_scores,
            era_scores,
            version_scores,
            track_penalties,
            track_love,
            track_fatigue,
            disliked_tracks,
            snoozed_tracks: lib.taste.active_breaks(now_s).map(|(key, _)| key.clone()).collect(),
            hidden,
            liked,
            session_genres,
            session_moods,
            repelled_artists,
            repelled_genres,
            repelled_moods,
            intent,
            variety_score,
            region: user_region(),
            artist_links,
            artist_graph,
            search_picks,
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn infer_local_intent(
    events: &[SessionEvent],
    query_genres: &[String],
    query_moods: &[String],
    artist_meta: &HashMap<String, (Vec<String>, Vec<String>, Vec<String>, Vec<String>)>,
    genre_scores: &HashMap<String, f32>,
    mood_scores: &HashMap<String, f32>,
    variety_score: f32,
    hour: u8,
    is_weekend: bool,
    now_s: u64,
) -> (
    InferredIntent,
    HashMap<String, f32>,
    HashMap<String, f32>,
    HashSet<String>,
    HashSet<String>,
    HashSet<String>,
) {
    let mut sess_genres: HashMap<String, f32> = HashMap::new();
    let mut sess_moods: HashMap<String, f32> = HashMap::new();
    let mut repelled_artists: HashSet<String> = HashSet::new();
    let mut repelled_genres: HashSet<String> = HashSet::new();
    let mut repelled_moods: HashSet<String> = HashSet::new();
    let mut recent_pos_events: Vec<(String, String)> = Vec::new();
    let mut early_skips_recent = 0u32;
    let mut completions_recent = 0u32;
    let mut replays_or_likes = 0u32;
    let mut library_events = 0u32;
    let mut discovery_events = 0u32;
    let mut total_recent = 0u32;

    let active_events: Vec<&SessionEvent> = events
        .iter()
        .filter(|e| now_s.saturating_sub(e.timestamp_s) <= SESSION_WINDOW_S)
        .take(16)
        .collect();

    let recent_skip_streak = active_events
        .iter()
        .take_while(|e| matches!(e.outcome, SessionEventOutcome::SkippedEarly | SessionEventOutcome::SkippedMid))
        .count();

    for (idx, ev) in active_events.iter().enumerate() {
        let age_mins = (now_s.saturating_sub(ev.timestamp_s) / 60) as f32;
        let decay = 0.5f32.powf(age_mins / 45.0).clamp(0.15, 1.0);
        let ak = normalize_artist(&primary_artist(&ev.artist));
        let tk = normalize_title(&ev.title);
        let is_lib = ev.context == SessionEventContext::Library;
        let is_disc = matches!(ev.context, SessionEventContext::Radio | SessionEventContext::Search);
        if age_mins <= 90.0 {
            total_recent += 1;
            if is_lib { library_events += 1; }
            if is_disc { discovery_events += 1; }
        }
        let delta = match ev.outcome {
            SessionEventOutcome::Replayed => {
                replays_or_likes += 1;
                completions_recent += 1;
                if !ak.is_empty() { recent_pos_events.push((ak.clone(), tk)); }
                2.4 * decay
            }
            SessionEventOutcome::Liked => {
                replays_or_likes += 1;
                if !ak.is_empty() { recent_pos_events.push((ak.clone(), tk)); }
                2.2 * decay
            }
            SessionEventOutcome::Queued => {
                if !ak.is_empty() { recent_pos_events.push((ak.clone(), tk)); }
                1.7 * decay
            }
            SessionEventOutcome::Completed => {
                completions_recent += 1;
                if !ak.is_empty() { recent_pos_events.push((ak.clone(), tk)); }
                1.4 * decay
            }
            SessionEventOutcome::Played => {
                if !ak.is_empty() { recent_pos_events.push((ak.clone(), tk)); }
                0.85 * decay
            }
            SessionEventOutcome::SkippedMid => {
                if age_mins <= 30.0 && !ak.is_empty() { repelled_artists.insert(ak.clone()); }
                if is_lib { -0.25 * decay } else { -0.55 * decay }
            }
            SessionEventOutcome::SkippedEarly => {
                if idx < 4 && age_mins <= 20.0 { early_skips_recent += 1; }
                if age_mins <= 35.0 && !ak.is_empty() { repelled_artists.insert(ak.clone()); }
                if is_lib { -0.55 * decay } else { -1.45 * decay }
            }
            SessionEventOutcome::Unliked => -1.1 * decay,
        };

        if let Some((genres, moods, _, _)) = artist_meta.get(&ak) {
            for (i, g) in genres.iter().enumerate() {
                let w = 1.0 / (1.0 + i as f32 * 0.35);
                *sess_genres.entry(g.clone()).or_default() += delta * w;
                if matches!(ev.outcome, SessionEventOutcome::SkippedEarly) && age_mins <= 25.0 && i < 2 {
                    repelled_genres.insert(g.clone());
                }
            }
            for (i, m) in moods.iter().enumerate() {
                let w = 1.0 / (1.0 + i as f32 * 0.35);
                *sess_moods.entry(m.clone()).or_default() += delta * w;
                if matches!(ev.outcome, SessionEventOutcome::SkippedEarly) && age_mins <= 25.0 && i < 2 {
                    repelled_moods.insert(m.clone());
                }
            }
        }
    }

    for g in query_genres {
        *sess_genres.entry(g.clone()).or_default() += 1.6;
        repelled_genres.remove(g);
    }
    for m in query_moods {
        *sess_moods.entry(m.clone()).or_default() += 1.6;
        repelled_moods.remove(m);
    }
    repelled_genres.retain(|g| sess_genres.get(g).copied().unwrap_or(0.0) <= 0.1);
    repelled_moods.retain(|m| sess_moods.get(m).copied().unwrap_or(0.0) <= 0.1);

    // ArtistDive requires >= 3 positive plays of an artist spanning >= 2 distinct tracks
    // (looping a single favorite song twice is Comfort, not a discography dive).
    let last5: Vec<&(String, String)> = recent_pos_events.iter().take(5).collect();
    let mut artist_counts: HashMap<&String, usize> = HashMap::new();
    let mut artist_titles: HashMap<&String, HashSet<&String>> = HashMap::new();
    for (a, tk) in &last5 {
        *artist_counts.entry(a).or_default() += 1;
        artist_titles.entry(a).or_default().insert(tk);
    }
    let is_artist_dive = last5.len() >= 3
        && artist_counts
            .iter()
            .any(|(a, &c)| c >= 3 && artist_titles.get(a).is_some_and(|s| s.len() >= 2));
    let vibe_pivot = recent_skip_streak >= 2 || early_skips_recent >= 2;

    let bucket = TimeBucket::from_hour(hour);
    let prior_moods = bucket.aligned_moods();
    let mut e_sum = 0.0f32;
    let mut e_w = 0.0f32;
    for (m, &v) in &sess_moods {
        if v > 0.1 {
            e_sum += mood_energy_valence(m).0 * v;
            e_w += v;
        }
    }
    let prior_e = prior_moods.iter().map(|m| mood_energy_valence(m).0).sum::<f32>()
        / (prior_moods.len().max(1) as f32)
        + if is_weekend && (hour >= 18 || hour <= 2) { 0.08 } else { 0.0 };
    let mut energy = if e_w > 0.0 {
        (e_sum / e_w) * 0.78 + prior_e * 0.22
    } else {
        prior_e
    };
    if vibe_pivot && !repelled_moods.is_empty() {
        let rep_e = repelled_moods.iter().map(|m| mood_energy_valence(m).0).sum::<f32>()
            / repelled_moods.len() as f32;
        energy = if rep_e >= 0.55 {
            (energy * 0.4 + 0.30).clamp(0.18, 0.55)
        } else {
            (energy * 0.4 + 0.68).clamp(0.50, 0.85)
        };
    }

    let focus_cues = ["Focus"];
    let focus_genres_set = ["Lo-Fi", "Ambient", "Classical", "Instrumental", "Soundtrack"];
    let has_focus = sess_moods.iter().any(|(m, &v)| v > 0.6 && focus_cues.contains(&m.as_str()))
        || sess_genres.iter().any(|(g, &v)| v > 0.6 && focus_genres_set.contains(&g.as_str()));
    let distinct_recent = recent_pos_events.iter().take(6).map(|(a, _)| a).collect::<HashSet<_>>().len();

    let mode = if vibe_pivot {
        ListeningMode::VibeReset
    } else if is_artist_dive && early_skips_recent == 0 {
        ListeningMode::ArtistDive
    } else if replays_or_likes >= 2 {
        ListeningMode::Comfort
    } else if has_focus && completions_recent >= 2 && early_skips_recent == 0 {
        ListeningMode::DeepFocus
    } else if total_recent >= 3 && library_events * 10 >= total_recent * 7 && early_skips_recent == 0 {
        ListeningMode::Comfort
    } else if (total_recent >= 2 && discovery_events * 2 >= total_recent)
        || (distinct_recent >= 4 && variety_score >= 0.55)
    {
        ListeningMode::Discovery
    } else if energy >= 0.72 && e_w >= 1.0 {
        ListeningMode::HighEnergy
    } else if (hour >= 22 || hour <= 4) && energy <= 0.46 {
        ListeningMode::LateNightWindDown
    } else {
        ListeningMode::Balanced
    };

    let base_nov = variety_score.clamp(0.20, 0.85);
    let novelty = match mode {
        ListeningMode::Discovery => (base_nov + 0.25).clamp(0.55, 0.95),
        ListeningMode::Comfort => (base_nov - 0.28).clamp(0.10, 0.45),
        ListeningMode::DeepFocus => (base_nov - 0.15).clamp(0.20, 0.55),
        ListeningMode::ArtistDive => (base_nov - 0.10).clamp(0.25, 0.60),
        ListeningMode::VibeReset => 0.62,
        _ => base_nov,
    };

    let mut focus_g: Vec<(String, f32)> = sess_genres
        .iter()
        .filter(|(g, v)| **v > 0.2 && !repelled_genres.contains(*g))
        .map(|(g, v)| (g.clone(), *v))
        .collect();
    if focus_g.is_empty() || vibe_pivot {
        for (g, &s) in genre_scores {
            if s > 0.25 && !repelled_genres.contains(g) && !focus_g.iter().any(|(x, _)| x == g) {
                focus_g.push((g.clone(), s * 0.8));
            }
        }
    }
    focus_g.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut focus_m: Vec<(String, f32)> = sess_moods
        .iter()
        .filter(|(m, v)| **v > 0.2 && !repelled_moods.contains(*m))
        .map(|(m, v)| (m.clone(), *v))
        .collect();
    if focus_m.is_empty() || vibe_pivot {
        for (m, &s) in mood_scores {
            if s > 0.25 && !repelled_moods.contains(m) && !focus_m.iter().any(|(x, _)| x == m) {
                focus_m.push((m.clone(), s * 0.8));
            }
        }
    }
    if focus_m.is_empty() {
        for &m in prior_moods.iter().take(2) {
            focus_m.push((m.to_string(), 0.5));
        }
    }
    focus_m.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let intent = InferredIntent {
        mode,
        focus_genres: focus_g.into_iter().take(3).map(|(g, _)| g).collect(),
        focus_moods: focus_m.into_iter().take(3).map(|(m, _)| m).collect(),
        energy: energy.clamp(0.0, 1.0),
        novelty,
        vibe_pivot,
    };

    (intent, sess_genres, sess_moods, repelled_artists, repelled_genres, repelled_moods)
}

//! Daily, weekly and themed mixes for local playback and search.

use super::{credited, song_key, Taste, TimeBucket};
use crate::dedupe::{normalize_artist, primary_artist, track_key};
use crate::library::Library;
use glyph_protocol::taste::{
    builtin_artist_genres, genre_default_moods, genre_energy_target, genre_similarity,
    mix_genre_fit, mix_query_norm, mood_energy_valence, DailyMix, ListeningMode, MixTheme,
    MIX_GENRE_FIT_THRESHOLD,
};
use glyph_protocol::Track;
use std::collections::{HashMap, HashSet, VecDeque};

fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Deterministic daily jitter in `0.0..0.35` so Daily Mixes rotate cleanly every day.
fn daily_jitter(date_key: &str, mix_id: &str, track_k: &str) -> f32 {
    let h = fnv1a(&format!("{date_key}|{mix_id}|{track_k}"));
    ((h % 1000) as f32 / 1000.0) * 0.35
}

fn spread_mix_artists(tracks: Vec<Track>, max_per_artist: usize, limit: usize) -> Vec<Track> {
    let mut by_artist: Vec<(String, VecDeque<Track>)> = Vec::new();
    for t in tracks {
        let a = normalize_artist(&primary_artist(&t.artist));
        if let Some((_, q)) = by_artist.iter_mut().find(|(k, _)| *k == a) {
            if q.len() < max_per_artist {
                q.push_back(t);
            }
        } else {
            let mut q = VecDeque::new();
            q.push_back(t);
            by_artist.push((a, q));
        }
    }
    let mut out: Vec<Track> = Vec::with_capacity(limit);
    let mut last: Option<String> = None;
    while out.len() < limit {
        let pick = by_artist
            .iter()
            .enumerate()
            .filter(|(_, (a, q))| !q.is_empty() && last.as_deref() != Some(a.as_str()))
            .max_by(|(ia, (_, qa)), (ib, (_, qb))| qa.len().cmp(&qb.len()).then_with(|| ib.cmp(ia)))
            .map(|(i, _)| i);
        let Some(i) = pick else { break };
        if let Some(t) = by_artist[i].1.pop_front() {
            last = Some(by_artist[i].0.clone());
            out.push(t);
        }
    }
    out
}

/// Generates personalized Daily Mixes locally (Intent/Session Mix, soft
/// genre-family mixes, Time-of-Day Mix, and Discovery Mix), used in Local-only
/// opt-out mode or when offline / server unavailable.
pub fn build_daily_mixes(
    lib: &Library,
    taste: &Taste,
    candidates: &[Track],
    date_key: &str,
    current_hour: u8,
    hide_explicit: bool,
) -> Vec<DailyMix> {
    let bucket = TimeBucket::from_hour(current_hour);
    let recent_keys: HashSet<String> = lib.recent_tracks().take(25).map(track_key).collect();

    let mut familiar_all: Vec<Track> = Vec::new();
    let mut familiar_seen: HashSet<String> = HashSet::new();
    let mut add_fam = |t: &Track| {
        if (hide_explicit && t.maybe_explicit())
            || taste.is_hidden(&t.artist)
            || taste.is_excluded(t)
        {
            return;
        }
        if familiar_seen.insert(track_key(t)) {
            familiar_all.push(t.clone());
        }
    };
    for t in &lib.liked { add_fam(t); }
    for t in &lib.taste.onboarding_tracks { add_fam(t); }
    for pl in &lib.playlists {
        if pl.shared_by.is_none() {
            for t in &pl.tracks { add_fam(t); }
        }
    }
    for t in lib.recent_tracks() {
        if lib
            .taste
            .track_signals
            .get(&song_key(t))
            .is_some_and(|s| s.plays == 0 && s.total_skips() > 0)
        {
            continue;
        }
        add_fam(t);
    }

    let mut fresh_all: Vec<Track> = Vec::new();
    let mut fresh_seen: HashSet<String> = HashSet::new();
    for t in candidates {
        if (hide_explicit && t.maybe_explicit())
            || taste.is_hidden(&t.artist)
            || taste.is_excluded(t)
        {
            continue;
        }
        let k = track_key(t);
        if !familiar_seen.contains(&k) && fresh_seen.insert(k) {
            fresh_all.push(t.clone());
        }
    }
    if familiar_all.is_empty() && fresh_all.is_empty() {
        return Vec::new();
    }

    let mut mixes: Vec<DailyMix> = Vec::new();

    // 0. Session / Intent Mix (when active listening mode is distinctive or pivoting).
    let show_intent_mix = taste.intent.vibe_pivot
        || !matches!(taste.intent.mode, ListeningMode::Balanced)
        || !taste.session_genres.is_empty();
    if show_intent_mix {
        let mix_id = format!("daily-intent-{}", taste.intent.mode.as_str());
        let mut scored: Vec<(Track, f32)> = familiar_all
            .iter()
            .map(|t| (t, true))
            .chain(fresh_all.iter().map(|t| (t, false)))
            .filter(|(t, _)| !credited(&t.artist).iter().any(|a| taste.repelled_artists.contains(a)))
            .map(|(t, fam)| {
                let s = taste.score_recommendation(t, 0.9 + taste.session_intent_affinity(t) * 0.9, bucket, fam)
                    + daily_jitter(date_key, &mix_id, &track_key(t));
                (t.clone(), s)
            })
            .filter(|(_, s)| s.is_finite() && *s > -0.3)
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        let tracks = spread_mix_artists(scored.into_iter().map(|(t, _)| t).collect(), 2, 18);
        if tracks.len() >= 3 {
            let lead_genre = taste.intent.focus_genres.first().cloned();
            let (title, hue) = match taste.intent.mode {
                ListeningMode::VibeReset => ("Fresh Pivot Mix".to_string(), 168u16),
                ListeningMode::DeepFocus => ("Deep Focus Mix".to_string(), 210u16),
                ListeningMode::ArtistDive => ("In the Zone".to_string(), 292u16),
                ListeningMode::Comfort => ("Comfort Mix".to_string(), 28u16),
                ListeningMode::HighEnergy => ("Energy Boost".to_string(), 12u16),
                ListeningMode::LateNightWindDown => ("Wind Down Mix".to_string(), 248u16),
                ListeningMode::Discovery | ListeningMode::Balanced => (
                    lead_genre
                        .as_deref()
                        .map(|g| format!("{g} Session"))
                        .unwrap_or_else(|| "Right Now Mix".to_string()),
                    328u16,
                ),
            };
            let tags: Vec<String> = taste.intent.focus_moods.iter().take(2).cloned().collect();
            let subtitle = mix_artists_subtitle(&tracks, lead_genre.as_deref());
            mixes.push(DailyMix {
                id: mix_id,
                kind: "intent".into(),
                title,
                subtitle,
                tags,
                accent_hue: hue,
                tracks,
            });
        }
    }

    // 1. Genre / Cluster Daily Mixes (up to 3 distinct top genres with directional
    //    genre matching, energy coherence, and core-anchor validation).
    let mut top_genres: Vec<(String, f32)> = taste
        .genre_scores
        .iter()
        .filter(|(_, s)| **s > 0.12)
        .map(|(g, s)| (g.clone(), *s))
        .collect();
    top_genres.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let energy_coherence = |ms: &[String], target_e: Option<f32>| -> f32 {
        let Some(te) = target_e else { return 0.0 };
        if ms.is_empty() {
            return 0.0;
        }
        let avg_e = ms.iter().map(|m| mood_energy_valence(m).0).sum::<f32>() / ms.len() as f32;
        if (te >= 0.75 && avg_e <= 0.34) || (te <= 0.35 && avg_e >= 0.80) {
            return -0.50;
        }
        ((0.35 - (avg_e - te).abs()) * 0.55).clamp(-0.35, 0.22)
    };

    let mut used_globally: HashSet<String> = HashSet::new();
    let mut chosen_genres: Vec<String> = Vec::new();
    let mut cluster_idx = 0usize;

    for (genre, _) in top_genres.into_iter().take(12) {
        if cluster_idx >= 3 {
            break;
        }
        if chosen_genres.iter().any(|cg| genre_similarity(&genre, cg) >= 0.78) {
            continue;
        }
        let mix_id = format!("daily-genre-{}", cluster_idx + 1);
        let target_e = genre_energy_target(&genre);

        let score_genre_track = |t: &Track, is_familiar: bool| -> Option<(Track, f32)> {
            if used_globally.contains(&track_key(t)) {
                return None;
            }
            let (gs, ms) = taste.primary_artist_genres_moods(t);
            let (gm, is_direct) = mix_genre_fit(&gs, &genre);
            if gm < MIX_GENRE_FIT_THRESHOLD {
                return None;
            }
            let e_coh = energy_coherence(&ms, target_e);
            if !is_direct && e_coh <= -0.45 {
                return None;
            }
            let base = 0.45 + gm * 1.15 + if is_direct { 0.30 } else { 0.0 } + e_coh;
            let s = taste.score_recommendation(t, base, bucket, is_familiar)
                + daily_jitter(date_key, &mix_id, &track_key(t)) * 0.8;
            (s.is_finite() && s > -0.35).then(|| (t.clone(), s))
        };

        let mut fam_scored: Vec<(Track, f32)> = familiar_all
            .iter()
            .filter_map(|t| score_genre_track(t, true))
            .collect();
        fam_scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));

        let mut fresh_scored: Vec<(Track, f32)> = fresh_all
            .iter()
            .filter_map(|t| score_genre_track(t, false))
            .collect();
        fresh_scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));

        let mut combined: Vec<Track> = Vec::new();
        let mut fi = fam_scored.into_iter().map(|(t, _)| t);
        let mut ni = fresh_scored.into_iter().map(|(t, _)| t);
        for _ in 0..24 {
            if let Some(t) = fi.next() { combined.push(t); }
            if let Some(t) = ni.next() { combined.push(t); }
        }
        let tracks = spread_mix_artists(combined, 3, 20);
        if tracks.len() < 3 {
            continue;
        }
        let mut direct_tracks = 0usize;
        let mut direct_artists: HashSet<String> = HashSet::new();
        for t in &tracks {
            let (gs, _) = taste.primary_artist_genres_moods(t);
            if mix_genre_fit(&gs, &genre).1 {
                direct_tracks += 1;
                direct_artists.insert(normalize_artist(&primary_artist(&t.artist)));
            }
        }
        if direct_tracks < 2.max(tracks.len().div_ceil(3)) {
            continue;
        }
        if tracks.len() >= 6 && direct_artists.len() < 2 {
            continue;
        }
        for t in &tracks {
            used_globally.insert(track_key(t));
        }
        chosen_genres.push(genre.clone());
        let subtitle = mix_artists_subtitle(&tracks, Some(&genre));
        let hue = (fnv1a(&genre) % 360) as u16;
        cluster_idx += 1;
        mixes.push(DailyMix {
            id: mix_id,
            kind: "genre".into(),
            title: format!("Daily Mix {cluster_idx}"),
            subtitle,
            tags: vec![genre],
            accent_hue: hue,
            tracks,
        });
    }

    if !mixes.iter().any(|m| m.kind == "genre") {
        let mix_id = "daily-genre-1".to_string();
        let mut all_scored: Vec<(Track, f32)> = familiar_all
            .iter()
            .map(|t| (t.clone(), taste.score_recommendation(t, 1.1, bucket, true) + daily_jitter(date_key, &mix_id, &track_key(t))))
            .chain(fresh_all.iter().map(|t| (t.clone(), taste.score_recommendation(t, 0.9, bucket, false) + daily_jitter(date_key, &mix_id, &track_key(t)))))
            .filter(|(_, s)| s.is_finite() && *s > -0.5)
            .collect();
        all_scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        let tracks = spread_mix_artists(all_scored.into_iter().map(|(t, _)| t).collect(), 3, 20);
        if tracks.len() >= 2 {
            let subtitle = mix_artists_subtitle(&tracks, None);
            mixes.push(DailyMix {
                id: mix_id,
                kind: "genre".into(),
                title: "Daily Mix 1".into(),
                subtitle,
                tags: vec![],
                accent_hue: 328,
                tracks,
            });
        }
    }

    // 2. Time-of-Day Mix.
    {
        let mix_id = format!("daily-time-{}", bucket.as_str());
        let mut scored: Vec<(Track, f32)> = familiar_all
            .iter()
            .map(|t| {
                let ta = taste.time_affinity(t, bucket);
                let sc = taste.score_recommendation(t, 0.8 + ta * 1.5, bucket, true)
                    + daily_jitter(date_key, &mix_id, &track_key(t));
                (t.clone(), sc)
            })
            .chain(fresh_all.iter().map(|t| {
                let ta = taste.time_affinity(t, bucket);
                let sc = taste.score_recommendation(t, 0.7 + ta * 1.5, bucket, false)
                    + daily_jitter(date_key, &mix_id, &track_key(t));
                (t.clone(), sc)
            }))
            .filter(|(_, s)| s.is_finite() && *s > -0.3)
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        let tracks = spread_mix_artists(scored.into_iter().map(|(t, _)| t).collect(), 2, 18);
        if tracks.len() >= 3 {
            let (title, hue) = match bucket {
                TimeBucket::Morning => ("Morning Mix", 36u16),
                TimeBucket::Afternoon => ("Afternoon Mix", 198u16),
                TimeBucket::Evening => ("Evening Mix", 278u16),
                TimeBucket::Night => ("Late Night Mix", 242u16),
            };
            let tags: Vec<String> = bucket.aligned_moods().iter().take(2).map(|s| (*s).to_string()).collect();
            let subtitle = mix_artists_subtitle(&tracks, None);
            mixes.push(DailyMix {
                id: mix_id,
                kind: "time".into(),
                title: title.into(),
                subtitle,
                tags,
                accent_hue: hue,
                tracks,
            });
        }
    }

    // 3. Discovery Mix.
    {
        let mix_id = "daily-discovery".to_string();
        let collab_boost: HashMap<String, f32> = lib
            .taste
            .collab_cache
            .as_ref()
            .map(|c| {
                c.recommendations
                    .iter()
                    .map(|r| (normalize_artist(&r.artist), r.score.clamp(0.0, 2.0)))
                    .collect()
            })
            .unwrap_or_default();

        let mut scored: Vec<(Track, f32)> = fresh_all
            .iter()
            .filter(|t| !taste.is_liked(t) && !recent_keys.contains(&track_key(t)))
            .map(|t| {
                let cb = credited(&t.artist)
                    .iter()
                    .filter_map(|a| collab_boost.get(a))
                    .cloned()
                    .fold(0.0f32, f32::max);
                let sc = taste.score_recommendation(t, 0.9 + cb * 0.8, bucket, false)
                    + daily_jitter(date_key, &mix_id, &track_key(t));
                (t.clone(), sc)
            })
            .filter(|(_, s)| s.is_finite() && *s > -0.3)
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        let tracks = spread_mix_artists(scored.into_iter().map(|(t, _)| t).collect(), 2, 18);
        if tracks.len() >= 3 {
            let subtitle = mix_artists_subtitle(&tracks, None);
            mixes.push(DailyMix {
                id: mix_id,
                kind: "discovery".into(),
                title: "Discovery Mix".into(),
                subtitle,
                tags: vec!["Fresh".into()],
                accent_hue: 325,
                tracks,
            });
        }
    }

    mixes
}

/// The Weekly Mix: songs the user knows and new ones (about half each),
/// ranked by taste and shuffled by `week_key`, so it stays the same all week.
pub fn build_weekly_mix(
    lib: &Library,
    taste: &Taste,
    candidates: &[Track],
    week_key: &str,
    hide_explicit: bool,
) -> Option<DailyMix> {
    let mix_id = "weekly".to_string();
    let bucket = TimeBucket::Afternoon;
    let familiar = familiar_mix_pool(lib, taste, hide_explicit);
    let mut seen: HashSet<String> = familiar.iter().map(track_key).collect();
    let rank = |v: Vec<(Track, f32)>| -> Vec<Track> {
        let mut v: Vec<(Track, f32)> = v.into_iter().filter(|(_, s)| s.is_finite() && *s > -0.5).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        v.into_iter().map(|(t, _)| t).collect()
    };
    // Twice the usual shuffle: a week's mix should not be just the top songs again.
    let jitter = |t: &Track| daily_jitter(week_key, &mix_id, &track_key(t)) * 2.0;
    let fam = rank(
        familiar
            .iter()
            .map(|t| (t.clone(), taste.score_recommendation(t, 1.0, bucket, true) + jitter(t)))
            .collect(),
    );
    let fresh = rank(
        candidates
            .iter()
            .filter(|t| {
                !(hide_explicit && t.maybe_explicit())
                    && !taste.is_hidden(&t.artist)
                    && !taste.is_excluded(t)
                    && seen.insert(track_key(t))
            })
            .map(|t| (t.clone(), taste.score_recommendation(t, 0.95, bucket, false) + jitter(t)))
            .collect(),
    );
    let mut combined: Vec<Track> = Vec::new();
    let (mut fi, mut ni) = (fam.into_iter(), fresh.into_iter());
    for _ in 0..40 {
        combined.extend(fi.next());
        combined.extend(ni.next());
    }
    let tracks = spread_mix_artists(combined, 2, 30);
    if tracks.len() < 5 {
        return None;
    }
    Some(DailyMix {
        id: mix_id,
        kind: "weekly".into(),
        title: "Weekly Mix".into(),
        subtitle: mix_artists_subtitle(&tracks, None),
        tags: Vec::new(),
        accent_hue: 152,
        tracks,
    })
}

// Mixes in search

/// What searching for "Today's Mix", "mixes" or "made for you" means: every mix made for the user.
const MIX_WORDS: &[&str] = &[
    "mix", "mixes", "daily mix", "daily mixes", "todays mix", "today mix", "todays mixes",
    "today mixes", "mix today", "mix todays", "mixes today", "tagesmix", "tages mix",
    "mix des tages", "heute mix", "mix heute", "dein mix", "deine mixes", "mein mix",
    "meine mixes", "für dich", "fur dich", "für dich erstellt", "fur dich erstellt",
    "made for you", "for you", "glyph mix", "glyph mixes",
];

/// Multi-word phrases that identify the user's personal mixes even with extra words around them.
const MIX_PHRASES: &[&str] = &[
    "daily mix", "daily mixes", "todays mix", "today mix", "todays mixes", "today mixes",
    "mix today", "mix todays", "mixes today", "tages mix", "mix des tages", "heute mix",
    "mix heute", "dein mix", "deine mixes", "mein mix", "meine mixes", "für dich", "fur dich",
    "made for you", "for you", "glyph mix", "glyph mixes",
];

const MIX_NOUNS: &[&str] = &["mix", "mixes", "mixe", "tagesmix", "tagesmixes", "tagesmixe"];

/// Words that ask for the Weekly Mix ("weekly mix", "Wochenmix", "Mix der Woche").
const WEEK_WORDS: &[&str] = &[
    "weekly", "week", "weeks", "woche", "wochen", "wöchentlich", "wochentlich", "wochenmix",
];

const MIX_QUALIFIERS: &[&str] = &[
    "today", "todays", "heute", "heutige", "heutiger", "heutigen", "tages", "tag", "daily",
    "täglich", "taglich", "tägliche", "tagliche", "glyph", "dein", "deine", "deinen", "mein",
    "meine", "meinen", "my", "your", "dich", "you", "personal", "persönlich", "personlich",
];

fn mix_tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The user's mixes a search finds: all of them for "mix", "Today's Mix",
/// "Mix today", "today Mix blabla", "todey mxi", or "made for you", else the
/// ones named like the query (fuzzy, any word order) or tagged with its theme.
pub fn mixes_for_query(mixes: &[DailyMix], query: &str, theme: Option<&MixTheme>) -> Vec<DailyMix> {
    use glyph_protocol::taste::fuzzy_word_eq;
    let q = mix_query_norm(query);
    if q.is_empty() {
        return Vec::new();
    }
    let words = mix_tokens(&q);
    let spaced = format!(" {} ", words.join(" "));
    let has_mix_noun = words.iter().any(|w| {
        MIX_NOUNS.contains(&w.as_str()) || MIX_NOUNS.iter().any(|n| fuzzy_word_eq(w, n, false))
    });
    let has_tagesmix =
        words.iter().any(|w| w.starts_with("tagesmix") || fuzzy_word_eq(w, "tagesmix", false));
    let has_qualifier = words.iter().any(|w| {
        MIX_QUALIFIERS.contains(&w.as_str())
            || MIX_QUALIFIERS.iter().any(|k| k.chars().count() >= 4 && fuzzy_word_eq(w, k, false))
    });
    let has_fuzzy_phrase = words.windows(2).any(|win| {
        (fuzzy_word_eq(&win[0], "für", false) && fuzzy_word_eq(&win[1], "dich", false))
            || (fuzzy_word_eq(&win[0], "fur", false) && fuzzy_word_eq(&win[1], "dich", false))
            || (fuzzy_word_eq(&win[0], "for", false) && fuzzy_word_eq(&win[1], "you", false))
    });
    // "weekly mix", "Wochenmix": the Weekly Mix, not every mix.
    // Typos only next to "mix" ("weekyl mix"), so "weeknd" stays a search for The Weeknd.
    let exact_week = words.iter().any(|w| WEEK_WORDS.contains(&w.as_str()) || w.starts_with("wochenmix"));
    let fuzzy_week = has_mix_noun
        && words.iter().any(|w| WEEK_WORDS.iter().any(|k| k.chars().count() >= 5 && fuzzy_word_eq(w, k, false)));
    let wants_week = (exact_week && (has_mix_noun || words.len() == 1 || words.iter().any(|w| w.starts_with("wochenmix"))))
        || fuzzy_week;
    if wants_week {
        let weekly: Vec<DailyMix> = mixes.iter().filter(|m| m.kind == "weekly").cloned().collect();
        if !weekly.is_empty() {
            return weekly;
        }
    }
    let all = MIX_WORDS.iter().any(|w| *w == q || (q.chars().count() >= 4 && w.starts_with(q.as_str())))
        || MIX_PHRASES.iter().any(|p| spaced.contains(&format!(" {p} ")))
        || has_fuzzy_phrase
        || has_tagesmix
        || (has_mix_noun && has_qualifier);
    mixes
        .iter()
        .filter(|m| {
            if all {
                return true;
            }
            let title = mix_query_norm(&m.title);
            if q.chars().count() >= 3 && (title.contains(&q) || q.contains(&title)) {
                return true;
            }
            let title_words = mix_tokens(&title);
            if !title_words.is_empty()
                && title_words
                    .iter()
                    .all(|tw| words.iter().any(|w| fuzzy_word_eq(w, tw, true)))
            {
                return true;
            }
            theme.is_some_and(|th| {
                m.tags.iter().any(|tag| {
                    th.genres.iter().any(|g| genre_similarity(g, tag) >= 0.8)
                        || th.moods.iter().any(|md| md.eq_ignore_ascii_case(tag))
                })
            })
        })
        .cloned()
        .collect()
}

/// Songs the user already knows (likes, onboarding picks, own playlists,
/// history without skip-only plays), as the Daily Mixes use them.
fn familiar_mix_pool(lib: &Library, taste: &Taste, hide_explicit: bool) -> Vec<Track> {
    let mut out: Vec<Track> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |t: &Track| {
        if (hide_explicit && t.maybe_explicit()) || taste.is_hidden(&t.artist) || taste.is_excluded(t) {
            return;
        }
        if seen.insert(track_key(t)) {
            out.push(t.clone());
        }
    };
    for t in &lib.liked {
        add(t);
    }
    for t in &lib.taste.onboarding_tracks {
        add(t);
    }
    for pl in &lib.playlists {
        if pl.shared_by.is_none() {
            for t in &pl.tracks {
                add(t);
            }
        }
    }
    for t in lib.recent_tracks() {
        let skipped_only = lib
            .taste
            .track_signals
            .get(&song_key(t))
            .is_some_and(|s| s.plays == 0 && s.total_skips() > 0);
        if !skipped_only {
            add(t);
        }
    }
    out
}

/// True when a track title clearly contradicts a low-energy mood theme (e.g.
/// an electro/phonk/remix track in a Chill Mix).
pub fn title_contradicts_theme(theme: &MixTheme, title: &str) -> bool {
    if theme.moods.is_empty() {
        return false;
    }
    let target_e = theme.moods.iter().map(|m| mood_energy_valence(m).0).sum::<f32>()
        / theme.moods.len() as f32;
    if target_e > 0.35 {
        return false;
    }
    let tl = title.to_ascii_lowercase();
    ["electro", "hardstyle", "sped up", "nightcore", "montagem", "phonk", "club mix", "remix"]
        .iter()
        .any(|w| tl.contains(w))
}

/// Picks up to `limit` positive artists (and their similar artists) from the
/// user's local taste profile whose known genres/moods fit `theme`.
impl Taste {
    pub fn theme_seed_artists(&self, theme: &MixTheme, limit: usize) -> Vec<String> {
        if theme.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut ranked: Vec<(&String, f32)> = self
            .artist_affinities
            .iter()
            .filter(|(k, w)| **w >= 0.25 && !self.is_hidden(k))
            .map(|(k, w)| (k, *w))
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));

        let artist_fits = |norm: &str| -> bool {
            if let Some((gs, ms, es, _)) = self.artist_meta.get(norm) {
                return theme.fit_tags(gs, ms, es).flatten().is_some();
            }
            if let Some(gs) = builtin_artist_genres(norm) {
                let gvec: Vec<String> = gs.iter().map(|s| (*s).to_string()).collect();
                let mut mvec: Vec<String> = Vec::new();
                for &g in gs {
                    for &m in genre_default_moods(g) {
                        if !mvec.iter().any(|x| x == m) {
                            mvec.push(m.to_string());
                        }
                    }
                }
                return theme.fit_tags(&gvec, &mvec, &[]).flatten().is_some();
            }
            false
        };

        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut similar_pool: Vec<String> = Vec::new();
        let own_cap = limit.min(3);

        for (norm, _) in ranked.into_iter().take(24) {
            if !artist_fits(norm) {
                continue;
            }
            if out.len() < own_cap && seen.insert(norm.clone()) {
                let disp = self.artist_display.get(norm).cloned().unwrap_or_else(|| norm.clone());
                out.push(disp);
            }
            if let Some((_, _, _, sim)) = self.artist_meta.get(norm) {
                for s in sim {
                    let sk = normalize_artist(s);
                    if !sk.is_empty() && !self.is_hidden(&sk) && seen.insert(sk) {
                        similar_pool.push(s.clone());
                    }
                }
            }
        }
        for s in similar_pool {
            if out.len() >= limit {
                break;
            }
            let sk = normalize_artist(&s);
            if artist_fits(&sk) {
                out.push(s);
            }
        }
        out
    }
}

/// Drops the songs of `mix` (a theme mix from the server) that are known
/// here to be of another genre or mood than `theme`.
pub fn keep_theme_fits(taste: &Taste, mix: &mut DailyMix, theme: &MixTheme) {
    mix.tracks.retain(|t| theme_fit(taste, t, theme).is_some());
}

/// How well `t` fits `theme` in `0.0..=1.0`; `None` when it does not fit,
/// `Some(None)` when nothing is known about its genres.
fn theme_fit(taste: &Taste, t: &Track, theme: &MixTheme) -> Option<Option<f32>> {
    if title_contradicts_theme(theme, &t.title) {
        return None;
    }
    let (gs, ms, es) = taste.track_genres_moods_eras(t);
    let fit = theme.fit_tags(&gs, &ms, &es)?;
    if fit.is_some() {
        let artists = credited(&t.artist);
        if artists.len() > 1 {
            let primary = &artists[0];
            let primary_known = taste
                .artist_meta
                .get(primary)
                .is_some_and(|(g, m, _, _)| !g.is_empty() || !m.is_empty())
                || builtin_artist_genres(primary).is_some();
            if !primary_known {
                return Some(None);
            }
        }
    }
    Some(fit)
}

/// A mix for a searched theme ("Hip-Hop Mix", "Chill Mix"), made from the
/// user's own songs and `candidates` (feeds, search hits) that fit the theme,
/// ranked by the user's taste. `trusted` are the server's songs for the theme
/// (`/v1/taste/theme`): they count as fitting when their genres are unknown.
/// `loose` (search hits with unknown genres) fills a short mix. Built here,
/// without requests.
#[allow(clippy::too_many_arguments)]
pub fn build_theme_mix(
    lib: &Library,
    taste: &Taste,
    candidates: &[Track],
    trusted: &[Track],
    loose: &[Track],
    theme: &MixTheme,
    date_key: &str,
    current_hour: u8,
    hide_explicit: bool,
) -> Option<DailyMix> {
    if theme.is_empty() {
        return None;
    }
    let bucket = TimeBucket::from_hour(current_hour);
    let key = theme.key();
    let mix_id = format!("search-{key}");
    let familiar = familiar_mix_pool(lib, taste, hide_explicit);
    let mut seen: HashSet<String> = familiar.iter().map(track_key).collect();
    let usable = |t: &Track| !(hide_explicit && t.maybe_explicit()) && !taste.is_hidden(&t.artist) && !taste.is_excluded(t);

    let score = |t: &Track, fit: f32, fam: bool| -> Option<(Track, f32)> {
        let s = taste.score_recommendation(t, 0.6 + fit * 0.9, bucket, fam) + daily_jitter(date_key, &mix_id, &track_key(t));
        (s.is_finite() && s > -0.5).then(|| (t.clone(), s))
    };
    let rank = |mut v: Vec<(Track, f32)>| -> Vec<Track> {
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        v.into_iter().map(|(t, _)| t).collect()
    };

    let fam = rank(
        familiar
            .iter()
            .filter_map(|t| theme_fit(taste, t, theme).flatten().and_then(|f| score(t, f, true)))
            .collect(),
    );
    let mut fresh_scored = Vec::new();
    let mut unknown_scored = Vec::new();
    let is_in = |list: &[Track], t: &Track| list.iter().any(|l| l.source == t.source && l.id == t.id);
    for t in trusted.iter().chain(candidates.iter()).chain(loose.iter()) {
        if !usable(t) || !seen.insert(track_key(t)) {
            continue;
        }
        let server_pick = is_in(trusted, t);
        match theme_fit(taste, t, theme) {
            Some(Some(f)) => fresh_scored.extend(score(t, f, false)),
            // The server picked it for this theme: its genre is just not known here.
            // A song known here to be of another genre stays out.
            Some(None) if server_pick => fresh_scored.extend(score(t, 0.55, false)),
            // Unknown genres: only search hits, and only below the songs that surely fit.
            Some(None) if is_in(loose, t) => {
                unknown_scored.extend(score(t, 0.0, false))
            }
            _ => {}
        }
    }
    let fresh = rank(fresh_scored);

    let fam_cap = if fresh.len() >= 6 { 10 } else { 25 };
    let mut combined: Vec<Track> = Vec::new();
    let (mut fi, mut ni) = (fam.into_iter().take(fam_cap), fresh.into_iter());
    for _ in 0..30 {
        combined.extend(ni.next());
        combined.extend(fi.next());
    }
    if combined.len() < 12 {
        combined.extend(rank(unknown_scored).into_iter().take(12 - combined.len()));
    }
    let tracks = spread_mix_artists(combined, 2, 25);
    if tracks.len() < 5 {
        return None;
    }
    Some(DailyMix {
        id: mix_id,
        kind: "theme".into(),
        title: theme.title(),
        subtitle: mix_artists_subtitle(&tracks, None),
        tags: theme.tags(),
        accent_hue: (fnv1a(&key) % 360) as u16,
        tracks,
    })
}

fn mix_artists_subtitle(tracks: &[Track], lead_tag: Option<&str>) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for t in tracks {
        let a = primary_artist(&t.artist);
        let k = normalize_artist(&a);
        if !k.is_empty() && seen.insert(k) {
            names.push(a);
            if names.len() >= 3 {
                break;
            }
        }
    }
    let artists = names.join(", ");
    match (lead_tag, artists.is_empty()) {
        (Some(tag), false) => format!("{tag} · {artists}"),
        (Some(tag), true) => tag.to_string(),
        (None, false) => artists,
        (None, true) => String::new(),
    }
}

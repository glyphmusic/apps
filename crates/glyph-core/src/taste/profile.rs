//! Visible Taste Profile and its listening insights.

use super::{local_is_weekend, title_case, ArtistSignal, Taste, TimeBucket, VERSION_STYLES};
use crate::config::TasteConfig;
use crate::dedupe::normalize_artist;
use crate::library::Library;
use glyph_protocol::taste::{CollabArtistRec, InferredIntent};
use glyph_protocol::Track;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeightedTag {
    pub name: String,
    /// `0.0..=1.0` magnitude.
    pub score: f32,
    /// Share percentage `0..=100`.
    pub share_pct: u8,
    /// Explicit user feedback: `-1`, `0`, or `+1`.
    pub feedback: i8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionInsight {
    pub style: String,
    pub score: f32,
    pub plays: u32,
    pub skips: u32,
    pub feedback: i8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListeningHabits {
    /// Shares `0..=100` for `[Morning, Afternoon, Evening, Night]`.
    pub time_of_day: [u8; 4],
    /// Genres that fit each time of day best (learned from plays and skips).
    #[serde(default)]
    pub day_genres: [Vec<String>; 4],
    pub peak_period: TimeBucket,
    /// Completion ratio `0.0..=1.0`.
    pub completion_rate: f32,
    /// Early skip rate `0.0..=1.0`.
    pub early_skip_rate: f32,
    /// Artist diversity / Shannon entropy `0.0..=1.0`.
    pub variety_score: f32,
    pub total_plays: u32,
    pub total_skips: u32,
    #[serde(default)]
    pub total_replays: u32,
    pub versions: Vec<VersionInsight>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtistAffinityInsight {
    pub name: String,
    pub score: f32,
    pub reasons: Vec<String>,
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtistDislikeInsight {
    pub name: String,
    /// `"hidden"`, `"blocked"`, `"less"`, or `"high_skips"`.
    pub kind: String,
    pub skips: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TasteProfile {
    /// `"server"` (default server-powered Taste Engine), `"local"` (opted out / offline), or `"off"`.
    pub mode: String,
    /// `0.0..=1.0` profile maturity.
    pub confidence: f32,
    pub signals_count: u32,
    pub onboarding_done: bool,
    pub top_genres: Vec<WeightedTag>,
    pub avoided_genres: Vec<WeightedTag>,
    pub moods: Vec<WeightedTag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_eras: Vec<WeightedTag>,
    #[serde(default)]
    pub intent: InferredIntent,
    pub habits: ListeningHabits,
    pub liked_artists: Vec<ArtistAffinityInsight>,
    pub disliked_artists: Vec<ArtistDislikeInsight>,
    pub disliked_tracks: Vec<Track>,
    pub onboarding_artists: Vec<String>,
    pub onboarding_tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub onboarding_genres: Vec<String>,
    pub collab_recs: Vec<CollabArtistRec>,
    pub collab_contributors: u32,
    pub collab_model_ready: bool,
}

/// Builds the complete visible Taste Profile snapshot for the UI.
pub fn build_profile(
    lib: &Library,
    cfg: &TasteConfig,
    server_available: bool,
    now_s: u64,
    current_hour: u8,
) -> TasteProfile {
    let taste = Taste::from_library_context(lib, now_s, current_hour, local_is_weekend());
    let mode = if !cfg.enabled {
        "off"
    } else if cfg.server_collab && server_available {
        "server"
    } else {
        "local"
    }
    .to_string();

    // Genres (positive & avoided).
    let mut pos_g: Vec<(String, f32)> = taste
        .genre_scores
        .iter()
        .filter(|(_, s)| **s > 0.05)
        .map(|(k, s)| (k.clone(), *s))
        .collect();
    pos_g.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let sum_g: f32 = pos_g.iter().take(10).map(|(_, s)| *s).sum::<f32>().max(0.001);
    let top_genres: Vec<WeightedTag> = pos_g
        .into_iter()
        .take(10)
        .map(|(name, score)| {
            let fb = lib.taste.tag_feedback.get(&name.to_lowercase()).copied().unwrap_or(0);
            WeightedTag {
                name,
                score,
                share_pct: ((score / sum_g) * 100.0).round().clamp(1.0, 100.0) as u8,
                feedback: fb,
            }
        })
        .collect();

    let mut neg_g: Vec<(String, f32)> = taste
        .genre_scores
        .iter()
        .filter(|(_, s)| **s <= -0.15)
        .map(|(k, s)| (k.clone(), s.abs()))
        .collect();
    neg_g.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let avoided_genres: Vec<WeightedTag> = neg_g
        .into_iter()
        .take(8)
        .map(|(name, score)| {
            let fb = lib.taste.tag_feedback.get(&name.to_lowercase()).copied().unwrap_or(0);
            WeightedTag {
                name,
                score,
                share_pct: (score * 100.0).round().clamp(1.0, 100.0) as u8,
                feedback: fb,
            }
        })
        .collect();

    // Moods.
    let mut pos_m: Vec<(String, f32)> = taste
        .mood_scores
        .iter()
        .filter(|(_, s)| **s > 0.05)
        .map(|(k, s)| (k.clone(), *s))
        .collect();
    pos_m.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let sum_m: f32 = pos_m.iter().take(8).map(|(_, s)| *s).sum::<f32>().max(0.001);
    let moods: Vec<WeightedTag> = pos_m
        .into_iter()
        .take(8)
        .map(|(name, score)| {
            let fb = lib.taste.tag_feedback.get(&name.to_lowercase()).copied().unwrap_or(0);
            WeightedTag {
                name,
                score,
                share_pct: ((score / sum_m) * 100.0).round().clamp(1.0, 100.0) as u8,
                feedback: fb,
            }
        })
        .collect();

    // Eras.
    let mut pos_e: Vec<(String, f32)> = taste
        .era_scores
        .iter()
        .filter(|(_, s)| **s > 0.08)
        .map(|(k, s)| (k.clone(), *s))
        .collect();
    pos_e.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let sum_e: f32 = pos_e.iter().take(5).map(|(_, s)| *s).sum::<f32>().max(0.001);
    let top_eras: Vec<WeightedTag> = pos_e
        .into_iter()
        .take(5)
        .map(|(name, score)| WeightedTag {
            name,
            score,
            share_pct: ((score / sum_e) * 100.0).round().clamp(1.0, 100.0) as u8,
            feedback: 0,
        })
        .collect();

    // Listening habits.
    let mut buckets = [0.0f32; 4];
    let mut total_plays: u32 = 0;
    let mut total_completions: u32 = 0;
    let mut total_replays: u32 = 0;
    let mut total_early_skips: u32 = 0;
    let mut total_skips: u32 = 0;
    for sig in lib.taste.artist_signals.values() {
        for i in 0..4 {
            buckets[i] += sig.time_buckets[i];
        }
        total_plays = total_plays.saturating_add(sig.plays);
        total_completions = total_completions.saturating_add(sig.completions);
        total_replays = total_replays.saturating_add(sig.replays);
        total_early_skips = total_early_skips.saturating_add(sig.instant_skips + sig.early_skips);
        total_skips = total_skips.saturating_add(sig.total_skips());
    }
    if buckets.iter().sum::<f32>() <= 0.0 && !lib.stats.is_empty() {
        let summary = lib.stats.summary(crate::stats::Range::All, crate::stats::When::now());
        for (h, ms) in summary.hours.iter().enumerate() {
            buckets[TimeBucket::from_hour(h as u8).index()] += *ms as f32 / 60_000.0;
        }
    }
    if total_plays == 0 {
        total_plays = lib.artist_plays.values().copied().sum();
    }
    if total_skips == 0 {
        total_skips = lib.artist_skips.values().copied().sum();
        total_early_skips = total_skips;
    }

    let bucket_sum: f32 = buckets.iter().sum();
    let time_of_day = if bucket_sum > 0.0 {
        [
            ((buckets[0] / bucket_sum) * 100.0).round() as u8,
            ((buckets[1] / bucket_sum) * 100.0).round() as u8,
            ((buckets[2] / bucket_sum) * 100.0).round() as u8,
            ((buckets[3] / bucket_sum) * 100.0).round() as u8,
        ]
    } else {
        [0, 0, 0, 0]
    };
    let peak_period = if bucket_sum > 0.0 {
        let best_i = buckets
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap_or(0);
        TimeBucket::from_index(best_i)
    } else {
        TimeBucket::from_hour(current_hour)
    };

    let outcomes = (total_plays + total_skips) as f32;
    let completion_rate = if outcomes > 0.0 {
        let completed_est = if total_completions > 0 {
            total_completions as f32
        } else {
            total_plays as f32 * 0.85
        };
        (completed_est / outcomes).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let early_skip_rate = if outcomes > 0.0 {
        (total_early_skips as f32 / outcomes).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let versions: Vec<VersionInsight> = VERSION_STYLES
        .iter()
        .map(|&style| {
            let sig = lib.taste.version_signals.get(style);
            VersionInsight {
                style: style.to_string(),
                score: taste.version_scores.get(style).copied().unwrap_or(0.0),
                plays: sig.map_or(0, |s| s.plays),
                skips: sig.map_or(0, |s| s.skips),
                feedback: lib.taste.version_feedback.get(style).copied().unwrap_or(0),
            }
        })
        .collect();

    // Likes ("Mag ich").
    let mut liked_a: Vec<(&String, &f32)> = taste.artists.iter().collect();
    liked_a.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let liked_artists: Vec<ArtistAffinityInsight> = liked_a
        .into_iter()
        .take(12)
        .map(|(norm, score)| ArtistAffinityInsight {
            name: taste
                .artist_display
                .get(norm)
                .cloned()
                .unwrap_or_else(|| title_case(norm)),
            score: *score,
            reasons: taste.artist_reasons.get(norm).cloned().unwrap_or_default(),
            genres: taste
                .artist_meta
                .get(norm)
                .map(|(g, _, _, _)| g.iter().take(2).cloned().collect())
                .unwrap_or_default(),
        })
        .collect();

    // Dislikes ("Mag ich nicht").
    let mut disliked_artists: Vec<ArtistDislikeInsight> = Vec::new();
    let mut seen_dis = HashSet::new();
    for h in &lib.hidden_artists {
        let k = normalize_artist(h);
        if !k.is_empty() && seen_dis.insert(k.clone()) {
            let skips = lib.taste.artist_signals.get(&k).map_or(0, |s| s.total_skips());
            disliked_artists.push(ArtistDislikeInsight {
                name: h.clone(),
                kind: "hidden".into(),
                skips,
            });
        }
    }
    for (a, pref) in &lib.recommendation_feedback {
        if *pref < 0 {
            let k = normalize_artist(a);
            if !k.is_empty() && seen_dis.insert(k.clone()) {
                let skips = lib.taste.artist_signals.get(&k).map_or(0, |s| s.total_skips());
                disliked_artists.push(ArtistDislikeInsight {
                    name: taste
                        .artist_display
                        .get(&k)
                        .cloned()
                        .unwrap_or_else(|| title_case(a)),
                    kind: if *pref <= -2 { "blocked" } else { "less" }.into(),
                    skips,
                });
            }
        }
    }
    let mut skipped_a: Vec<(&String, &ArtistSignal)> = lib
        .taste
        .artist_signals
        .iter()
        .filter(|(k, s)| {
            !seen_dis.contains(*k) && s.total_skips() >= 2 && s.abandon_rate() >= 0.45
        })
        .collect();
    skipped_a.sort_by(|a, b| b.1.total_skips().cmp(&a.1.total_skips()));
    for (k, sig) in skipped_a.into_iter().take(8) {
        seen_dis.insert(k.clone());
        disliked_artists.push(ArtistDislikeInsight {
            name: if sig.display.is_empty() {
                title_case(k)
            } else {
                sig.display.clone()
            },
            kind: "high_skips".into(),
            skips: sig.total_skips(),
        });
    }

    let signals_count = (lib.liked.len()
        + lib.followed.len()
        + lib.taste.onboarding_artists.len()
        + lib.taste.onboarding_tracks.len()
        + lib.recommendation_feedback.len()
        + lib.taste.disliked_tracks.len()
        + lib.taste.tag_feedback.len()
        + lib.taste.version_feedback.len()) as u32
        + total_plays
        + total_skips
        + total_replays;
    let confidence = (1.0 - (-(signals_count as f32) / 18.0).exp()).clamp(0.0, 1.0);

    let (collab_recs, collab_contributors, collab_model_ready) = if cfg.enabled && cfg.server_collab {
        match &lib.taste.collab_cache {
            Some(c) => (c.recommendations.clone(), c.contributors, c.model_ready),
            None => (Vec::new(), 0, false),
        }
    } else {
        (Vec::new(), 0, false)
    };

    // Prefer fresh local session intent when session events exist, else use server intent if in server mode.
    let intent = if !lib.taste.session_events.is_empty() || !cfg.server_collab {
        taste.intent.clone()
    } else {
        lib.taste
            .last_server_intent
            .clone()
            .unwrap_or_else(|| taste.intent.clone())
    };

    TasteProfile {
        mode,
        confidence,
        signals_count,
        onboarding_done: lib.taste.onboarding_done,
        top_genres,
        avoided_genres,
        moods,
        top_eras,
        intent,
        habits: ListeningHabits {
            time_of_day,
            day_genres: taste.day_genres(2),
            peak_period,
            completion_rate,
            early_skip_rate,
            variety_score: taste.variety_score,
            total_plays,
            total_skips,
            total_replays,
            versions,
        },
        liked_artists,
        disliked_artists,
        disliked_tracks: lib.taste.disliked_tracks.values().cloned().collect(),
        onboarding_artists: lib.taste.onboarding_artists.clone(),
        onboarding_tracks: lib.taste.onboarding_tracks.clone(),
        onboarding_genres: lib.taste.onboarding_genres.clone(),
        collab_recs,
        collab_contributors,
        collab_model_ready,
    }
}

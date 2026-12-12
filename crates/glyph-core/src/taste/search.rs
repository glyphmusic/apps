//! Query parsing and intent-aware search ranking.

use super::{credited, detect_versions, isrc_country, Taste, DEFAULT_ODD_VERSIONS};
use crate::dedupe::normalize_title;
use glyph_protocol::taste::{extract_query_intent, genre_similarity, mood_similarity};
use glyph_protocol::Track;

/// Splits `query` into the plain words (quotes removed, sent to the sources)
/// and the quoted phrases that must match exactly.
pub fn parse_query(query: &str) -> (String, Vec<String>) {
    let mut plain = String::new();
    let mut phrases = Vec::new();
    let mut in_quote = false;
    let mut cur = String::new();
    for c in query.chars() {
        match c {
            '"' | '\u{201c}' | '\u{201d}' | '\u{201e}' => {
                if in_quote {
                    let p = cur.trim().to_lowercase();
                    if !p.is_empty() {
                        phrases.push(p);
                    }
                    plain.push(' ');
                    plain.push_str(cur.trim());
                    plain.push(' ');
                    cur.clear();
                }
                in_quote = !in_quote;
            }
            _ if in_quote => cur.push(c),
            _ => plain.push(c),
        }
    }
    if in_quote && !cur.trim().is_empty() {
        phrases.push(cur.trim().to_lowercase());
        plain.push(' ');
        plain.push_str(cur.trim());
    }
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    (plain, phrases)
}

fn squash(s: &str) -> String {
    crate::dedupe::squash(s)
}

/// Strips an artist prefix followed by a hyphen or en dash before squashing.
fn strip_artist_prefix(title: &str, artist: &str) -> String {
    let t_low = title.trim().to_lowercase();
    let a_low = artist.trim().to_lowercase();
    if !a_low.is_empty() {
        if let Some(rest) = t_low
            .strip_prefix(&format!("{a_low} - "))
            .or_else(|| t_low.strip_prefix(&format!("{a_low} \u{2013} ")))
        {
            if !rest.trim().is_empty() {
                return squash(rest);
            }
        }
    }
    squash(title)
}

/// Penalty for noisy / long-titled YouTube-only videos (reactions, compilations,
/// tutorials, clickbait, 1-hour loops) that are not verified catalog releases.
fn youtube_video_noise_penalty(t: &Track, query: &str) -> f32 {
    if t.source != glyph_protocol::ProviderId::YouTube
        || t.sources().iter().any(|p| matches!(p, glyph_protocol::ProviderId::Deezer | glyph_protocol::ProviderId::Spotify))
    {
        return 0.0;
    }
    let q_low = query.to_lowercase();
    let t_low = t.title.to_lowercase();
    let mut pen = 0.0f32;

    // Long noisy video titles (unless the user themselves typed a long query).
    let t_chars = t.title.chars().count();
    let q_chars = query.chars().count();
    if t_chars > 52 {
        let extra = t_chars.saturating_sub(q_chars.max(38));
        if extra > 12 {
            pen += ((extra - 12) as f32 * 0.045).min(2.0);
        }
    }

    // Many extra words in the title not present in the query or artist name.
    let qw = words(query);
    let aw = words(&t.artist);
    let tw = words(&t.title);
    let extra_words = tw
        .iter()
        .filter(|w| !JOINERS.contains(&w.as_str()) && !qw.iter().any(|q| word_close(q, w)) && !aw.iter().any(|a| word_close(a, w)))
        .count();
    if extra_words > 6 {
        pen += ((extra_words - 6) as f32 * 0.22).min(1.2);
    }

    // Non-song / clickbait YouTube video markers (unless explicitly queried).
    const VIDEO_MARKERS: &[&str] = &[
        "reaction", "reacts to", "review", "tutorial", "how to", "podcast", "interview",
        "full album", "1 hour", "10 hours", "hour loop", "compilation", "playlist",
        "mashup", "behind the scenes", "making of", "vlog", "tier list", "explained",
        "analysis", "gameplay", "amv", "#shorts", "lyrics on screen", "sub español",
        "traducida", "type beat", "karaoke",
    ];
    if VIDEO_MARKERS.iter().any(|m| t_low.contains(m) && !q_low.contains(m)) {
        pen += 1.6;
    }

    // Cluttered YouTube formatting (pipes, hashtags, CJK brackets).
    let sep_count = t.title.matches('|').count() + t.title.matches('#').count() + t.title.matches("//").count();
    if sep_count >= 2 || t.title.contains('【') || t.title.contains('】') {
        pen += 0.6;
    }

    // Very long YouTube uploads (>10 min) unless the user asked for a mix/album/set/live.
    const LONG_OK: &[&str] = &["mix", "album", "set", "hour", "live", "concert", "podcast", "medley", "symphony"];
    if t.duration_ms.is_some_and(|d| d > 10 * 60_000) && !LONG_OK.iter().any(|w| q_low.contains(w)) {
        pen += 1.5;
    }

    pen.min(4.2)
}

/// Every quoted phrase appears in the title, artist or album.
pub fn matches_phrases(t: &Track, phrases: &[String]) -> bool {
    if phrases.is_empty() {
        return true;
    }
    let hay = [
        squash(&t.title),
        squash(&t.artist),
        t.album.as_deref().map(squash).unwrap_or_default(),
    ];
    phrases.iter().all(|p| {
        let p = squash(p);
        hay.iter().any(|h| h.contains(&p))
    })
}

/// Levenshtein distance, giving up (returns `max + 1`) once it passes `max`.
fn edit_distance(a: &str, b: &str, max: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            row_min = row_min.min(cur[j]);
        }
        if row_min > max {
            return max + 1;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// The same word, or a small typo of it ("beleiver" ~ "believer"). Short
/// words must match exactly so "the" never turns into "she".
pub(super) fn word_close(typed: &str, real: &str) -> bool {
    if typed == real {
        return true;
    }
    let n = typed.chars().count().min(real.chars().count());
    let max = match n {
        0..=3 => return false,
        4..=7 => 1,
        _ => 2,
    };
    edit_distance(typed, real, max) <= max
}

fn words(s: &str) -> Vec<String> {
    crate::dedupe::squash(s)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

const JOINERS: [&str; 15] = [
    "by", "von", "feat", "ft", "featuring", "x", "and", "und",
    "song", "songs", "track", "tracks", "lied", "lieder", "musik",
];

fn title_artist_match(t: &Track, q: &str) -> f32 {
    let qw = words(q);
    if qw.len() < 2 {
        return 0.0;
    }
    // Typo tolerant: "imagine dragns beleiver" still names the song.
    let in_query = |w: &String| qw.iter().any(|q| word_close(q, w));
    let all_in_query = |ws: &[String]| !ws.is_empty() && ws.iter().all(in_query);
    let core_title = words(&normalize_title(&t.title));
    let full_title = words(&t.title);
    let credits: Vec<String> = credited(&t.artist).iter().flat_map(|a| words(a)).collect();
    let halves: Vec<&str> = t.title.split(" - ").collect();
    let artist_typed = credited(&t.artist).iter().any(|a| all_in_query(&words(a)))
        || (halves.len() == 2 && halves.iter().all(|h| all_in_query(&words(&normalize_title(h)))));
    let mut s = 0.0;
    if all_in_query(&core_title) && artist_typed {
        s += 4.0;
    }
    let album = t.album.as_deref().map(words).unwrap_or_default();
    let missing = qw
        .iter()
        .filter(|w| {
            let found = |ws: &[String]| ws.iter().any(|x| word_close(w, x));
            !JOINERS.contains(&w.as_str()) && !found(&full_title) && !found(&credits) && !found(&album)
        })
        .count();
    s - (missing as f32 * 0.6).min(2.4)
}

/// How well a search result matches the typed words.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum MatchTier {
    /// No words, or a mood / genre / era search: taste leads.
    Open,
    /// Title or artist as typed, or title plus artist named.
    Exact,
    /// Part of the title or artist, or a close typo.
    Partial,
    /// Hardly matches the words.
    Weak,
}

impl MatchTier {
    /// Most taste can add: less than the gap to the next better tier.
    pub(super) fn taste_cap(self) -> f32 {
        match self {
            MatchTier::Open => f32::INFINITY,
            MatchTier::Exact => 2.5,
            // "starts with" is 1.0 below an exact title.
            MatchTier::Partial => 0.8,
            MatchTier::Weak => 0.4,
        }
    }
}

/// Rank of `t` for `query` (higher first): text match, search genre/mood/era
/// intent understanding, adaptive version/style preference, artist/genre taste,
/// replay love, negative skip/dislike signals, region, and metadata completeness.
pub fn score(t: &Track, query: &str, taste: &Taste) -> f32 {
    let q = squash(query);
    let artist = squash(&t.artist);
    let title = strip_artist_prefix(&t.title, &t.artist);
    let mut s = 0.0;
    // How sure the text match is: most searches name one song or artist
    // (about 80 % on Deezer, Salamanca et al.), so taste only breaks ties
    // between equally good matches; for a mood or genre search it leads.
    let mut tier = MatchTier::Open;
    if !q.is_empty() {
        if title == q {
            s += 3.0;
        } else if title.starts_with(&q) {
            s += 2.0;
        } else if title.contains(&q) {
            s += 1.2;
        }
        if artist == q {
            s += 2.5;
        } else if !artist.is_empty() && (artist.contains(&q) || q.contains(&artist)) {
            s += 1.0;
        }
        let named = title_artist_match(t, &q);
        s += named;
        let mut split_exact = false;
        if let Some(split) = glyph_protocol::taste::split_artist_query(query) {
            let want_artist = squash(&split.artist);
            let want_aw = words(&want_artist);
            let track_aw: Vec<String> = credited(&t.artist).iter().flat_map(|a| words(a)).collect();
            let artist_match = !want_artist.is_empty()
                && (artist == want_artist
                    || artist.contains(&want_artist)
                    || (!want_aw.is_empty()
                        && want_aw.iter().all(|w| track_aw.iter().any(|tw| word_close(w, tw)))));
            if artist_match {
                match split.title.as_deref().map(squash).filter(|x| !x.is_empty()) {
                    Some(want_title) => {
                        let want_tw = words(&want_title);
                        let track_tw = words(&title);
                        let exact_title = title == want_title
                            || title.starts_with(&want_title)
                            || title.contains(&want_title)
                            || (!want_tw.is_empty()
                                && want_tw.iter().all(|w| track_tw.iter().any(|tw| word_close(w, tw))));
                        if exact_title {
                            s += if title == want_title { 5.2 } else { 4.2 };
                            split_exact = true;
                        } else if want_tw.iter().any(|w| track_tw.iter().any(|tw| word_close(w, tw))) {
                            s += 2.0;
                        } else {
                            s += 0.8;
                        }
                    }
                    None => {
                        s += 3.2;
                        split_exact = true;
                    }
                }
            }
        }
        tier = if title == q || artist == q || named >= 3.5 || split_exact {
            MatchTier::Exact
        } else if s > 0.0 {
            MatchTier::Partial
        } else {
            MatchTier::Weak
        };

        // One mistyped word ("beleiver", "metalica"): nothing matched as
        // written, but a close word in the title or the artist did.
        let exact_hit = title.contains(&q) || (!artist.is_empty() && (artist.contains(&q) || q.contains(&artist)));
        let qw = words(&q);
        if !exact_hit && qw.len() == 1 {
            let w = &qw[0];
            if words(&title).iter().any(|x| word_close(w, x)) {
                s += 1.5;
                tier = MatchTier::Partial;
            } else if words(&t.artist).iter().any(|x| word_close(w, x)) {
                s += 1.3;
                tier = MatchTier::Partial;
            }
        }

        // Search query musical intent (e.g. "chill late night", "90s hip hop", "traurig indie"):
        // boost tracks whose artist genres/moods/eras align with the queried vibe!
        let (qg, qm, qe) = extract_query_intent(&q);
        if !qg.is_empty() || !qm.is_empty() || !qe.is_empty() {
            tier = MatchTier::Open;
            let (tg, tm, te) = taste.track_genres_moods_eras(t);
            let mut intent_hit = 0.0f32;
            for want in &qg {
                let best = tg.iter().map(|g| genre_similarity(g, want)).fold(0.0f32, f32::max);
                if best >= 0.70 {
                    intent_hit += best * 1.1;
                }
            }
            for want in &qm {
                let best = tm.iter().map(|m| mood_similarity(m, want)).fold(0.0f32, f32::max);
                if best >= 0.70 {
                    intent_hit += best * 0.75;
                }
            }
            for want in &qe {
                if te.iter().any(|e| e == want) {
                    intent_hit += 0.65;
                }
            }
            s += intent_hit.min(2.2);
        }
    }

    // Adaptive version/style scoring.
    let q_versions = detect_versions(query, None);
    for style in detect_versions(&t.title, t.album.as_deref()) {
        if q_versions.contains(&style) {
            s += 0.8;
            continue;
        }
        let pref = taste
            .version_scores
            .get(style)
            .copied()
            .unwrap_or_else(|| if DEFAULT_ODD_VERSIONS.contains(&style) { -0.55 } else { 0.0 });
        if pref < 0.0 {
            s += (pref * 2.7).max(-2.2);
        } else if pref > 0.15 {
            s += (pref * 0.7).min(0.6);
        }
    }

    // Signed artist taste + soft genre alignment + replay/like love + negative song signals.
    let mut p = 0.0;
    let aff = taste.artist_affinity(&t.artist);
    if aff >= 0.0 {
        p += aff * 2.0;
    } else {
        p += aff * 1.6;
    }
    p += taste.track_tag_affinity(t) * 0.50;
    p += taste.track_love_score(t) * 0.65;
    if taste.is_liked(t) {
        p += 1.0;
    }
    // Picked from search before: people search the same songs again.
    if taste.is_search_pick(t) {
        p += 0.8;
    }
    // New artists close to the listener's favourites rank above strangers.
    if aff >= 0.0 {
        p += taste.graph_affinity(&t.artist) * 0.6;
    }
    if taste.is_disliked_track(t) {
        p -= 1.8;
    } else {
        p -= taste.track_skip_penalty(t) * 0.9;
    }
    // A weaker match never climbs over a clearly better one on taste alone.
    s += p.clamp(-3.5, tier.taste_cap());

    // Popularity & recent search demand lift (Deezer rank, Spotify popularity,
    // and server rolling-window demand boost).
    if let Some(pop) = t.popularity.filter(|&p| p > 0) {
        let p = (pop.min(100) as f32) / 100.0;
        let weight = match tier {
            MatchTier::Weak => 0.4,
            _ => 1.4,
        };
        s += p * weight;
    }

    // Multi-source confirmation: found on more than one provider.
    if t.sources().len() >= 2 {
        s += 0.25;
    }

    // Demote noisy / long-titled YouTube videos that aren't verified catalog tracks.
    s -= youtube_video_noise_penalty(t, query);

    // Proper release (ISRC) + user region lift; never a filter.
    if let Some(isrc) = t.isrc.as_deref().filter(|i| !i.trim().is_empty()) {
        s += 0.3;
        if taste.region.is_some() && isrc_country(isrc) == taste.region {
            s += 0.5;
        }
    }
    // Completeness check.
    if t.cover_url.as_deref().is_none_or(|c| c.trim().is_empty()) {
        s -= 0.6;
    }
    if t.duration_ms.is_none_or(|d| d == 0) {
        s -= 0.5;
    }
    s
}

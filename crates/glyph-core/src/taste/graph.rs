//! Artist relationships from playlists, listening sequences and cached recommendations.

use super::SHORT_DECAY_HALF_LIFE_S;
use crate::dedupe::{normalize_artist, primary_artist};
use crate::library::Library;
use std::collections::{HashMap, HashSet};

/// Most links kept per artist.
const MAX_LINKS: usize = 24;
/// Largest playlist (distinct artists) read for playlist neighbours.
const MAX_PLAYLIST_ARTISTS: usize = 60;

/// Combines two link strengths like independent evidence (noisy-or), so
/// several weak hints add up but never pass `1.0`.
fn noisy_or(a: f32, b: f32) -> f32 {
    1.0 - (1.0 - a.clamp(0.0, 1.0)) * (1.0 - b.clamp(0.0, 1.0))
}

fn link(links: &mut HashMap<String, HashMap<String, f32>>, a: &str, b: &str, w: f32) {
    if a.is_empty() || b.is_empty() || a == b || w <= 0.0 {
        return;
    }
    let e = links.entry(a.to_string()).or_default().entry(b.to_string()).or_insert(0.0);
    *e = noisy_or(*e, w);
}

/// Glyph's own artist graph, built only from what Glyph already knows (no
/// extra request): cached similar artists, songs the listener played one
/// after another to the end, artists sharing the listener's playlists, and
/// the collaborative cache ("because of" seeds).
pub fn build_artist_links(
    lib: &Library,
    artist_meta: &HashMap<String, (Vec<String>, Vec<String>, Vec<String>, Vec<String>)>,
    now_s: u64,
) -> HashMap<String, Vec<(String, f32)>> {
    let mut links: HashMap<String, HashMap<String, f32>> = HashMap::new();
    // 1. Cached similar artists (ranked lists): strong but one-way, mirrored softly.
    for (a, (_, _, _, similar)) in artist_meta {
        for (i, s) in similar.iter().take(MAX_LINKS).enumerate() {
            let b = normalize_artist(s);
            let w = (0.9 - i as f32 * 0.035).max(0.25);
            link(&mut links, a, &b, w);
            link(&mut links, &b, a, w * 0.6);
        }
    }
    // 2. Co-listened pairs: both songs ran to the end one after another.
    for (x, y, ts) in &lib.taste.session_pairs {
        let decay = 0.5f64.powf(now_s.saturating_sub(*ts) as f64 / SHORT_DECAY_HALF_LIFE_S) as f32;
        let w = 0.35 + 0.5 * decay.clamp(0.0, 1.0);
        let (kx, ky) = (normalize_artist(x), normalize_artist(y));
        link(&mut links, &kx, &ky, w);
        link(&mut links, &ky, &kx, w);
    }
    // 3. Playlist neighbours: artists the listener put side by side.
    for p in &lib.playlists {
        let mut set: Vec<String> = Vec::new();
        for t in &p.tracks {
            let k = normalize_artist(&primary_artist(&t.artist));
            if !k.is_empty() && !set.contains(&k) {
                set.push(k);
                if set.len() >= MAX_PLAYLIST_ARTISTS {
                    break;
                }
            }
        }
        if set.len() < 2 {
            continue;
        }
        // Small, focused playlists say more than huge mixed ones.
        let w = (0.9 / (set.len() as f32).sqrt()).clamp(0.08, 0.55);
        for (i, a) in set.iter().enumerate() {
            for b in set.iter().skip(i + 1) {
                link(&mut links, a, b, w);
                link(&mut links, b, a, w);
            }
        }
    }
    // 4. Collaborative cache: "people who like X also like Y".
    if let Some(c) = &lib.taste.collab_cache {
        for rec in &c.recommendations {
            let b = normalize_artist(&rec.artist);
            for src in &rec.because_of {
                let a = normalize_artist(src);
                let w = (0.45 + rec.score.clamp(0.0, 1.0) * 0.4).min(0.85);
                link(&mut links, &a, &b, w);
                link(&mut links, &b, &a, w * 0.5);
            }
        }
    }
    links
        .into_iter()
        .map(|(a, m)| {
            let mut v: Vec<(String, f32)> = m.into_iter().collect();
            v.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
            v.truncate(MAX_LINKS);
            (a, v)
        })
        .collect()
}

/// How close every artist is to what the listener loves, one hop through
/// [`build_artist_links`]. Hidden or disliked artists stay out.
pub(super) fn build_artist_graph(
    lib: &Library,
    artists: &HashMap<String, f32>,
    affinities: &HashMap<String, f32>,
    hidden: &HashSet<String>,
    links: &HashMap<String, Vec<(String, f32)>>,
) -> HashMap<String, f32> {
    let mut g: HashMap<String, f32> = HashMap::new();
    for (a, &w) in artists {
        if w < 0.05 {
            continue;
        }
        let Some(ls) = links.get(a) else { continue };
        for (b, s) in ls {
            let e = g.entry(b.clone()).or_insert(0.0);
            *e = noisy_or(*e, w * s);
        }
    }
    if let Some(c) = &lib.taste.collab_cache {
        for rec in &c.recommendations {
            let b = normalize_artist(&rec.artist);
            let e = g.entry(b).or_insert(0.0);
            *e = noisy_or(*e, rec.score.clamp(0.0, 1.0) * 0.7);
        }
    }
    g.retain(|k, v| !hidden.contains(k) && affinities.get(k).is_none_or(|a| *a > -0.15) && *v > 0.02);
    g
}

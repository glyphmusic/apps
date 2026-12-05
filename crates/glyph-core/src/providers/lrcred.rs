//! lrc.red: open word-synced lyrics by ISRC (the source Spicetify's
//! lyrics-plus uses for karaoke lyrics). No API key.

use crate::dedupe::{artist_similarity, title_similarity};
use crate::lyrics::Lyrics;
use serde::Deserialize;
use std::time::Duration;

const BASE: &str = "https://lrc.red";
const TIMEOUT: Duration = Duration::from_secs(6);
const CLIENT_ID: &str = "Glyph (https://glyph.my)";

#[derive(Debug, Clone, Deserialize)]
struct Hit {
    #[serde(default)]
    isrc: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    duration: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    hits: Vec<Hit>,
}

fn valid_isrc(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 12
        && b[..2].iter().all(u8::is_ascii_alphabetic)
        && b[2..5].iter().all(u8::is_ascii_alphanumeric)
        && b[5..].iter().all(u8::is_ascii_digit)
}

async fn get(http: &reqwest::Client, url: &str) -> Option<reqwest::Response> {
    let r = http.get(url).header("X-Client-ID", CLIENT_ID).timeout(TIMEOUT).send().await.ok()?;
    r.status().is_success().then_some(r)
}

fn score(hit: &Hit, title: &str, artist: &str, duration_ms: Option<u64>) -> f32 {
    let ts = title_similarity(title, &hit.title);
    let a = artist_similarity(artist, &hit.artist);
    let ds = match (duration_ms, hit.duration) {
        (Some(want), Some(have)) if have > 0.0 => {
            let diff = (want as f64 / 1000.0 - have).abs();
            if diff <= 2.0 { 1.0 } else { (1.0 - (diff - 2.0) / 10.0).clamp(0.0, 1.0) as f32 }
        }
        _ => 0.9,
    };
    (ts * 0.5 + a * 0.3 + ds * 0.2).clamp(0.0, 1.0)
}

async fn find(http: &reqwest::Client, title: &str, artist: &str, isrc: Option<&str>, duration_ms: Option<u64>) -> Option<(Hit, f32)> {
    if let Some(code) = isrc.map(str::trim).filter(|s| valid_isrc(s)) {
        let code = code.to_ascii_uppercase();
        if let Some(r) = get(http, &format!("{BASE}/s/{code}.json")).await {
            if let Ok(hit) = r.json::<Hit>().await {
                let s = score(&hit, title, artist, duration_ms).max(0.9);
                return Some((hit, s));
            }
        }
    }
    let q = format!("{} {}", title.trim(), artist.trim());
    let r = http
        .get(format!("{BASE}/search.json"))
        .query(&[("q", q.as_str())])
        .header("X-Client-ID", CLIENT_ID)
        .timeout(TIMEOUT)
        .send()
        .await
        .ok()?;
    if !r.status().is_success() {
        return None;
    }
    let resp: SearchResponse = r.json().await.ok()?;
    resp.hits
        .into_iter()
        .filter(|h| valid_isrc(&h.isrc))
        .map(|h| {
            let s = score(&h, title, artist, duration_ms);
            (h, s)
        })
        .filter(|(h, s)| {
            *s >= 0.75
                && match (duration_ms, h.duration) {
                    (Some(want), Some(have)) => (want as f64 / 1000.0 - have).abs() <= 5.0,
                    _ => true,
                }
        })
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
}

/// Word-synced (or line-synced) lyrics from lrc.red, `None` when it has none.
pub async fn lookup(
    http: &reqwest::Client,
    title: &str,
    artist: &str,
    isrc: Option<&str>,
    duration_ms: Option<u64>,
) -> Option<Lyrics> {
    let (hit, match_score) = find(http, title, artist, isrc, duration_ms).await?;
    let body = get(http, &format!("{BASE}/s/{}.lrc", hit.isrc)).await?.text().await.ok()?;
    let synced = Lyrics::parse_lrc(&body);
    if synced.iter().all(|l| l.text.trim().is_empty()) {
        return None;
    }
    let plain = synced.iter().map(|l| l.text.as_str()).filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join("\n");
    Some(Lyrics {
        provider: "lrc.red".into(),
        match_score,
        synced,
        plain: Some(plain),
        instrumental: false,
        source_id: format!("lrcred:{}", hit.isrc),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isrc_check() {
        assert!(valid_isrc("USUG12000658"));
        assert!(!valid_isrc("USUG1200065"));
        assert!(!valid_isrc("12UG12000658"));
    }

    #[test]
    fn scores_close_match_high() {
        let h = Hit { isrc: "USUG12000658".into(), title: "Save Your Tears".into(), artist: "The Weeknd".into(), duration: Some(215.7) };
        assert!(score(&h, "Save Your Tears", "The Weeknd", Some(215_000)) > 0.9);
    }
}

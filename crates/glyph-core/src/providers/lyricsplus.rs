//! LyricsPlus v2: multi-source word/syllable-synced lyrics (Apple Music,
//! Musixmatch, Spotify) via community LyricsPlus/KPoe mirrors. No API key.

use crate::dedupe::{artist_similarity, title_similarity};
use crate::lyrics::Lyrics;
use glyph_protocol::{LyricLine, LyricWord};
use serde::Deserialize;
use std::time::Duration;

const MIRRORS: &[&str] = &[
    "https://lyricsplus.binimum.org",
    "https://lyricsplus.atomix.one",
    "https://lyricsplus-seven.vercel.app",
    "https://lyricsplus.prjktla.my.id",
];

const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiResponse {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    metadata: ApiMeta,
    #[serde(default)]
    lyrics: Vec<ApiLine>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiMeta {
    #[serde(default)]
    source: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    duration: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiLine {
    #[serde(default)]
    time: u64,
    #[serde(default)]
    duration: u64,
    #[serde(default)]
    text: String,
    #[serde(default)]
    syllabus: Vec<ApiSyllable>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiSyllable {
    #[serde(default)]
    time: u64,
    #[serde(default)]
    duration: u64,
    #[serde(default)]
    text: String,
}

fn display_source(raw: &str) -> String {
    let s = raw.trim();
    match s.to_ascii_lowercase().as_str() {
        "apple" | "applemusic" | "apple music" => "Apple Music".into(),
        "musixmatch" | "musixmatch-word" => "Musixmatch".into(),
        "spotify" => "Spotify".into(),
        "qq" | "qqmusic" => "QQ Music".into(),
        "netease" => "NetEase".into(),
        "kugou" => "KuGou".into(),
        "" => "LyricsPlus".into(),
        _ => s.to_string(),
    }
}

fn parse_response(resp: ApiResponse, title: &str, artist: &str, duration_ms: Option<u64>) -> Option<Lyrics> {
    if resp.lyrics.is_empty() {
        return None;
    }

    let mut synced: Vec<LyricLine> = Vec::with_capacity(resp.lyrics.len());
    let mut plain_lines: Vec<String> = Vec::with_capacity(resp.lyrics.len());

    for line in resp.lyrics {
        let mut words: Vec<LyricWord> = Vec::new();
        for syl in line.syllabus {
            if syl.text.is_empty() {
                continue;
            }
            let end_ms = syl.time.saturating_add(syl.duration);
            if syl.text.trim().is_empty() {
                if let Some(prev) = words.last_mut() {
                    prev.text.push_str(&syl.text);
                }
            } else {
                words.push(LyricWord {
                    time_ms: syl.time,
                    end_ms: end_ms.max(syl.time),
                    text: syl.text,
                });
            }
        }

        // Fill in zero-duration word ends from the next word or line end.
        let line_end = if line.duration > 0 {
            Some(line.time.saturating_add(line.duration))
        } else {
            words.last().map(|w| w.end_ms).filter(|&e| e > line.time)
        };
        for i in 0..words.len() {
            if words[i].end_ms <= words[i].time_ms {
                let next_start = words.get(i + 1).map(|w| w.time_ms).or(line_end).unwrap_or(words[i].time_ms + 300);
                words[i].end_ms = next_start.max(words[i].time_ms);
            }
        }

        let text = if !line.text.trim().is_empty() {
            line.text
        } else {
            words.iter().map(|w| w.text.as_str()).collect::<String>()
        };
        if !text.trim().is_empty() {
            plain_lines.push(text.clone());
        }
        synced.push(LyricLine {
            time_ms: line.time,
            text,
            end_ms: line_end,
            words,
        });
    }

    if synced.is_empty() {
        return None;
    }
    synced.sort_by_key(|l| l.time_ms);

    let score = compute_score(&resp.metadata, title, artist, duration_ms);
    let provider = display_source(&resp.metadata.source);
    let source_id = format!("lyricsplus:{}:{}", provider.to_lowercase(), resp.kind.to_lowercase());

    let mut out = Lyrics {
        provider,
        match_score: score,
        synced,
        plain: (!plain_lines.is_empty()).then(|| plain_lines.join("\n")),
        instrumental: false,
        source_id,
    };
    // Unsynced versions ("type": "None"/"Static") come with every line at 0.
    if matches!(resp.kind.to_ascii_lowercase().as_str(), "none" | "static" | "plain" | "unsynced") {
        out.synced.clear();
    }
    out.drop_fake_timing();
    Some(out)
}

fn compute_score(meta: &ApiMeta, title: &str, artist: &str, duration_ms: Option<u64>) -> f32 {
    let ts = if meta.title.trim().is_empty() {
        0.92
    } else {
        title_similarity(title, &meta.title)
    };
    let a = if meta.artist.trim().is_empty() {
        0.92
    } else {
        artist_similarity(artist, &meta.artist)
    };
    let ds = match (duration_ms, meta.duration) {
        (Some(want), Some(have)) if have > 0.0 => {
            let have_secs = if have > 10_000.0 { have / 1000.0 } else { have };
            let diff = (want as f64 / 1000.0 - have_secs).abs();
            if diff <= 2.0 {
                1.0
            } else {
                (1.0 - (diff - 2.0) / 10.0).clamp(0.0, 1.0) as f32
            }
        }
        _ => 0.9,
    };
    (ts * 0.5 + a * 0.3 + ds * 0.2).clamp(0.0, 1.0)
}

/// Fetches word/syllable-synced lyrics from LyricsPlus mirrors.
/// Returns `None` if no mirror has lyrics for this track.
pub async fn lookup(
    http: &reqwest::Client,
    title: &str,
    artist: &str,
    album: Option<&str>,
    duration_ms: Option<u64>,
    source_hint: Option<&str>,
) -> Option<Lyrics> {
    let mut query: Vec<(&str, String)> = vec![
        ("title", title.trim().to_string()),
        ("artist", artist.trim().to_string()),
    ];
    if let Some(alb) = album.map(str::trim).filter(|s| !s.is_empty()) {
        query.push(("album", alb.to_string()));
    }
    if let Some(d) = duration_ms.filter(|&ms| ms > 0) {
        query.push(("duration", (d / 1000).to_string()));
    }
    if let Some(src) = source_hint.filter(|s| !s.is_empty()) {
        query.push(("source", src.to_string()));
    }

    for base in MIRRORS {
        let url = format!("{base}/v2/lyrics/get");
        let resp = match http.get(&url).query(&query).timeout(TIMEOUT).send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) if r.status().as_u16() == 404 => return None,
            Ok(_) | Err(_) => continue,
        };
        let Ok(parsed) = resp.json::<ApiResponse>().await else {
            continue;
        };
        if let Some(lyrics) = parse_response(parsed, title, artist, duration_ms) {
            if lyrics.match_score >= 0.55 {
                return Some(lyrics);
            }
            return None;
        }
        return None;
    }
    None
}

/// Fetches candidates from all LyricsPlus sources (Apple Music, Musixmatch
/// word/line, and default/other mirrors such as Spotify) in parallel.
pub async fn candidates(
    http: &reqwest::Client,
    title: &str,
    artist: &str,
    album: Option<&str>,
    duration_ms: Option<u64>,
) -> Vec<Lyrics> {
    let (apple, mxm, other) = futures::join!(
        lookup(http, title, artist, album, duration_ms, Some("apple")),
        lookup(http, title, artist, album, duration_ms, Some("musixmatch-word,musixmatch")),
        lookup(http, title, artist, album, duration_ms, None),
    );
    let mut out = Vec::new();
    for item in [apple, mxm, other].into_iter().flatten() {
        if !out.iter().any(|existing: &Lyrics| {
            existing.provider == item.provider
                && existing.has_word_sync() == item.has_word_sync()
                && existing.synced.len() == item.synced.len()
        }) {
            out.push(item);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_word_synced_response() {
        let raw = r#"{
            "type": "Word",
            "metadata": { "source": "Apple", "title": "Save Your Tears", "artist": "The Weeknd" },
            "lyrics": [
                {
                    "time": 2037,
                    "duration": 3286,
                    "text": "Save your tears",
                    "syllabus": [
                        { "time": 2037, "duration": 600, "text": "Save " },
                        { "time": 2637, "duration": 500, "text": "your " },
                        { "time": 3137, "duration": 900, "text": "tears" }
                    ]
                }
            ]
        }"#;
        let parsed: ApiResponse = serde_json::from_str(raw).unwrap();
        let l = parse_response(parsed, "Save Your Tears", "The Weeknd", Some(191_000)).unwrap();
        assert_eq!(l.provider, "Apple Music");
        assert!(l.has_word_sync());
        assert_eq!(l.synced.len(), 1);
        assert_eq!(l.synced[0].words.len(), 3);
        assert_eq!(l.synced[0].words[0].text, "Save ");
        assert_eq!(l.synced[0].words[0].end_ms, 2637);
        assert_eq!(l.synced[0].end_ms, Some(5323));
    }
}

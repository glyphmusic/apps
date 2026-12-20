//! Optional keyless catalog lookup. No media bytes, source URLs, file names,
//! microphone metadata or stable device identifiers go into this request.
use super::fingerprint::{signature, Peak};
use glyph_core::paths;
use glyph_protocol::{ProviderId, Track};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
struct Answer {
    matches: Vec<serde::de::IgnoredAny>,
    track: Option<Song>,
}

#[derive(Deserialize)]
struct Song {
    key: String,
    title: String,
    subtitle: String,
    isrc: Option<String>,
}

pub async fn lookup(
    http: &reqwest::Client,
    peaks: &[Peak],
    samples: usize,
) -> anyhow::Result<Option<Track>> {
    let url = format!(
        "https://amp.shazam.com/discovery/v5/en/US/web/-/tag/{}/{}?sync=true&webv3=true&sampling=true&shazamapiversion=v3",
        Uuid::new_v4(), Uuid::new_v4()
    );
    let answer: Answer = http
        .post(url)
        .timeout(std::time::Duration::from_secs(12))
        .json(&json!({
            "timezone": "UTC", "timestamp": paths::now_ms(),
            "signature": { "uri": signature(peaks, samples), "samplems": samples / 16 },
            "context": {}, "geolocation": {}
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if answer.matches.is_empty() {
        return Ok(None);
    }
    let song = answer
        .track
        .ok_or_else(|| anyhow::anyhow!("missing match"))?;
    anyhow::ensure!(!song.title.trim().is_empty() && !song.subtitle.trim().is_empty());
    // Metadata-only tracks resolve by title and artist, like a playlist import.
    Ok(Some(Track {
        id: format!("identify:{}", song.key),
        source: ProviderId::MusicBrainz,
        title: song.title,
        artist: song.subtitle,
        isrc: song.isrc,
        album: None,
        duration_ms: None,
        cover_url: None,
        permalink: None,
        external_ids: Default::default(),
        explicit: false,
        explicit_rating: None,
        popularity: None,
    }))
}

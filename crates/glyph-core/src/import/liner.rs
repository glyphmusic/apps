//! Liner's public share pages and the metadata index of desktop downloads.
use super::{files::ParsedList, links::meta_track};
use crate::{provider::unescape_html, ytdlp::valid_video_id};
use anyhow::{anyhow, ensure, Result};
use glyph_protocol::{ProviderId, Track};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn saved_path() -> Option<PathBuf> {
    let path = dirs::config_dir()?.join("@liner/client/saved-tracks/library.json");
    path.is_file().then_some(path)
}

// Only these fields can leave the native reader. Ignore lyrics, file names and keys.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Song {
    track_id: String,
    title: String,
    artists: String,
    album: Option<String>,
    duration_ms: Option<u64>,
}

impl Song {
    fn track(self) -> Result<Track> {
        let link = valid_video_id(&self.track_id)
            .then(|| format!("https://www.youtube.com/watch?v={}", self.track_id));
        let source = if link.is_some() {
            ProviderId::YouTube
        } else {
            ProviderId::MusicBrainz
        };
        meta_track(
            source,
            self.track_id,
            &self.title,
            &self.artists,
            self.album,
            self.duration_ms,
            None,
            link,
        )
        .ok_or_else(|| anyhow!("Missing Liner track title"))
    }
}

pub fn saved_metadata() -> Result<String> {
    use std::io::{BufReader, Read};
    let file =
        std::fs::File::open(saved_path().ok_or_else(|| anyhow!("Liner library not found"))?)?;
    let songs: Vec<Song> = serde_json::from_reader(BufReader::new(file.take(128 * 1024 * 1024)))?;
    ensure!(
        !songs.is_empty() && songs.iter().all(|s| !s.title.trim().is_empty()),
        "No readable Liner library"
    );
    Ok(serde_json::to_string(&songs)?)
}

pub(super) fn saved_list(value: serde_json::Value, name: &str) -> Result<ParsedList> {
    let songs: Vec<Song> = serde_json::from_value(value)?;
    let tracks = songs.into_iter().map(Song::track).collect::<Result<_>>()?;
    Ok(ParsedList {
        name: name.into(),
        label: "liner/saved".into(),
        tracks,
    })
}

fn field<'a>(html: &'a str, marker: &str) -> Option<&'a str> {
    let rest = html.split_once(marker)?.1;
    let rest = rest
        .strip_prefix(r#"<span class="e" title="Explicit">E</span>"#)
        .unwrap_or(rest);
    Some(rest.split_once('<')?.0.trim())
}

fn duration(text: &str) -> Option<u64> {
    text.split(':')
        .try_fold(0_u64, |v, n| {
            v.checked_mul(60)?.checked_add(n.parse().ok()?)
        })?
        .checked_mul(1000)
}

fn parse_page(html: &str, album: bool) -> Result<(String, Vec<Track>)> {
    let name = field(html, r#"<h1 class="title">"#)
        .map(unescape_html)
        .unwrap_or_default();
    let mut tracks = Vec::new();
    for row in html.split(r#"href="liner://track?id="#).skip(1) {
        let row = row
            .split_once("</a>")
            .ok_or_else(|| anyhow!("Incomplete Liner row"))?
            .0;
        let id = row.split('"').next().unwrap_or_default();
        ensure!(valid_video_id(id), "Invalid Liner track identifier");
        let mut track = Song {
            track_id: id.into(),
            title: unescape_html(field(row, r#"class="name">"#).unwrap_or_default()),
            artists: unescape_html(field(row, r#"class="by">"#).unwrap_or_default()),
            album: album.then(|| name.clone()),
            duration_ms: field(row, r#"class="dur">"#).and_then(duration),
        }
        .track()?;
        track.explicit = row.contains(r#"title="Explicit""#);
        tracks.push(track);
    }
    ensure!(
        !name.is_empty() && !tracks.is_empty(),
        "No public Liner tracks found"
    );
    let expected = html
        .split("<span>")
        .filter_map(|s| s.split_once("</span>"))
        .find_map(|(s, _)| {
            let (n, unit) = s.split_once(' ')?;
            matches!(unit, "track" | "tracks" | "song" | "songs")
                .then(|| n.replace(',', "").parse::<usize>().ok())
                .flatten()
        });
    ensure!(
        expected.is_none_or(|n| n == tracks.len()),
        "Liner only shared part of this list"
    );
    Ok((name, tracks))
}

pub(super) async fn fetch(
    http: &reqwest::Client,
    kind: &str,
    id: &str,
) -> Result<(String, Vec<Track>)> {
    let url = format!("https://link.tryliner.fun/{kind}?id={id}");
    let html = http
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_page(&html, kind == "album")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_rows_keep_explicit_titles_and_reject_truncated_lists() {
        let page = r#"<h1 class="title">A &amp; B</h1><span>1 track</span><a href="liner://track?id=dQw4w9WgXcQ"><span class="name"><span class="e" title="Explicit">E</span>Intro</span><span class="by">Artist</span><span class="dur">1:15</span></a>"#;
        let (name, tracks) = parse_page(page, true).unwrap();
        assert_eq!(name, "A & B");
        assert_eq!(tracks[0].title, "Intro");
        assert!(tracks[0].explicit);
        assert_eq!(tracks[0].duration_ms, Some(75000));
        assert!(parse_page(&page.replace("1 track", "2 tracks"), true).is_err());
    }
}

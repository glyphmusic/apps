//! Deezer public API (no key): metadata + 30 s previews only.

use crate::provider::*;
use anyhow::Result;
use async_trait::async_trait;
use glyph_protocol::{Capabilities, PlaybackSource, ProviderId, Track};
use serde::Deserialize;

const API: &str = "https://api.deezer.com";

pub struct Deezer {
    http: reqwest::Client,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DTrack {
    #[serde(deserialize_with = "de_flex_string")]
    id: String,
    #[serde(default)]
    readable: Option<bool>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    isrc: Option<String>,
    #[serde(default)]
    link: Option<String>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    duration: Option<f64>,
    #[serde(default)]
    preview: Option<String>,
    #[serde(default)]
    artist: Option<DArtist>,
    #[serde(default)]
    contributors: Option<Vec<DArtist>>,
    #[serde(default)]
    album: Option<DAlbum>,
    #[serde(default)]
    explicit_lyrics: Option<bool>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    explicit_content_lyrics: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    rank: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct DArtist {
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "de_opt_flex_string")]
    id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DAlbum {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    cover_xl: Option<String>,
    #[serde(default)]
    cover_big: Option<String>,
    #[serde(default)]
    cover_medium: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DList {
    #[serde(default)]
    pub data: Vec<DTrack>,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub total: Option<usize>,
}

const EMPTY_DEEZER_HASH: &str = "d41d8cd98f00b204e9800998ecf8427e";

impl DTrack {
    // The top list and track details include contributors. Search and album
    // rows often have only the lead artist, even for the same recording.
    fn artist_line(&self) -> String {
        let mut names = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for artist in self.artist.iter().chain(self.contributors.iter().flatten()) {
            if let Some(role) = &artist.role {
                if !matches!(role.trim().to_ascii_lowercase().as_str(), "" | "main" | "featured" | "remixer" | "performer") {
                    continue;
                }
            }
            let name = artist.name.trim();
            if !name.is_empty() && seen.insert(name.to_lowercase()) {
                names.push(name);
            }
        }
        names.join(", ")
    }
}

/// Deezer keeps a normal-looking picture hash for many artists without a
/// photo; its CDN then redirects to the blank picture (grey person icon).
/// Load the tiny 56x56 variant and see where it lands. Errors count as
/// "not blank" so a network hiccup never drops a real photo.
pub(crate) async fn picture_is_blank(http: &reqwest::Client, url: &str) -> bool {
    let Some((_, rest)) = url.split_once("/images/artist/") else { return false };
    let hash = rest.split('/').next().unwrap_or("");
    if hash.is_empty() || hash.eq_ignore_ascii_case(EMPTY_DEEZER_HASH) {
        return true;
    }
    let small = format!("https://cdn-images.dzcdn.net/images/artist/{hash}/56x56-000000-80-0-0.jpg");
    match http.head(&small).timeout(std::time::Duration::from_secs(4)).send().await {
        Ok(r) => crate::cover::is_deezer_blank_placeholder(r.url().as_str()),
        Err(_) => false,
    }
}

fn is_valid_deezer_cover(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some((_, rest)) = trimmed.split_once("/images/cover/") {
        let Some(hash) = rest.split('/').next() else { return false };
        return !hash.is_empty() && !hash.eq_ignore_ascii_case(EMPTY_DEEZER_HASH);
    }
    true
}

pub(crate) fn convert(t: DTrack) -> Option<Track> {
    if t.readable == Some(false) || t.title.is_empty() {
        return None;
    }
    let artist = t.artist_line();
    let album = t.album;
    let code = t.explicit_content_lyrics.map(|v| v as u64);
    let explicit_rating = match (t.explicit_lyrics, code) {
        (Some(true), _) | (_, Some(1 | 4 | 7)) => Some(glyph_protocol::ExplicitRating::Explicit),
        (_, Some(2 | 6)) => Some(glyph_protocol::ExplicitRating::Unknown),
        (_, Some(0 | 3)) | (Some(false), None) => Some(glyph_protocol::ExplicitRating::Clean),
        _ => None,
    };
    Some(Track {
        permalink: t.link.or_else(|| Some(format!("https://www.deezer.com/track/{}", t.id))),
        id: t.id,
        source: ProviderId::Deezer,
        title: t.title,
        artist: if artist.is_empty() { "Unknown".into() } else { artist },
        cover_url: album.as_ref().and_then(|a| {
            [&a.cover_xl, &a.cover_big, &a.cover_medium]
                .into_iter()
                .flatten()
                .find(|u| is_valid_deezer_cover(u))
                .cloned()
        }),
        album: album.and_then(|a| a.title),
        duration_ms: t.duration.and_then(secs_to_ms),
        isrc: t.isrc.filter(|s| !s.is_empty()),
        external_ids: Default::default(),
        explicit: explicit_rating == Some(glyph_protocol::ExplicitRating::Explicit),
        explicit_rating,
        popularity: t.rank.filter(|&r| r > 0.0).map(|r| (r.min(1_000_000.0) / 10_000.0).round() as u32),
    })
}

pub fn parse_search(json: &str) -> Result<Vec<Track>> {
    let l: DList = serde_json::from_str(json)?;
    Ok(l.data.into_iter().filter_map(convert).collect())
}

/// Deezer reports errors as HTTP 200 + `{"error":{...}}`. Code 4 = quota.
fn check_error(v: &serde_json::Value) -> Result<()> {
    if let Some(e) = v.get("error") {
        let code = e["code"].as_i64().unwrap_or(0);
        return Err(match code {
            4 => ProviderError::Quota,
            800 => ProviderError::NotFound,
            _ => ProviderError::Other(e["message"].as_str().unwrap_or("deezer error").to_string()),
        }
        .into());
    }
    Ok(())
}

/// One release of an artist (album, EP, single, compilation).
#[derive(Debug, Clone, PartialEq, serde::Serialize, Deserialize)]
pub struct Release {
    /// Deezer album id.
    pub id: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub year: Option<u16>,
    /// Release day `YYYY-MM-DD`, when the catalog says.
    #[serde(default)]
    pub released: Option<String>,
    pub kind: crate::catalog::AlbumKind,
    /// Number of tracks on this release, when known.
    #[serde(default)]
    pub tracks: Option<u32>,
}

impl Release {
    /// A stand-in song for the release's cover (cover cache, menus).
    pub fn cover_track(&self) -> Track {
        Track {
            id: format!("album:{}", self.id),
            source: ProviderId::Deezer,
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: Some(self.title.clone()),
            duration_ms: None,
            cover_url: self.cover_url.clone(),
            isrc: None,
            permalink: Some(format!("https://www.deezer.com/album/{}", self.id)),
            external_ids: Default::default(),
            explicit: false,
            explicit_rating: None,
            popularity: None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct DArtistHit {
    #[serde(deserialize_with = "de_flex_string")]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    nb_fan: u64,
}

#[derive(Debug, Deserialize)]
struct DRelease {
    #[serde(deserialize_with = "de_flex_string")]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    cover_xl: Option<String>,
    #[serde(default)]
    cover_big: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    record_type: Option<String>,
}

impl Deezer {
    pub fn new(http: reqwest::Client) -> Self {
        Self { http }
    }

    /// The Deezer artist for a name: exact (normalised) name, most fans.
    pub async fn artist_id(&self, name: &str) -> Result<Option<String>> {
        let v = self.get(&format!("{API}/search/artist"), &[("q", name), ("limit", "10")]).await?;
        let hits: Vec<DArtistHit> = serde_json::from_value(v["data"].clone()).unwrap_or_default();
        let want = crate::dedupe::normalize_artist(name);
        Ok(hits.into_iter().filter(|a| crate::dedupe::normalize_artist(&a.name) == want).max_by_key(|a| a.nb_fan).map(|a| a.id))
    }

    /// Official profile photo, selected by exact artist name rather than a song cover.
    /// Rejects Deezer's auto-substituted album covers (where `images/artist/<md5>` shares
    /// its MD5 hash with one of the artist's top track covers or the blank placeholder hash).
    pub async fn artist_picture(&self, name: &str) -> Result<Option<String>> {
        const EMPTY_HASH: &str = "d41d8cd98f00b204e9800998ecf8427e";
        fn dz_hash(url: &str) -> Option<&str> {
            let rest = url
                .split_once("/images/artist/")
                .or_else(|| url.split_once("/images/cover/"))
                .map(|(_, r)| r)?;
            let h = rest.split('/').next()?;
            (h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()) && !h.eq_ignore_ascii_case(EMPTY_HASH)).then_some(h)
        }
        let v = self.get(&format!("{API}/search/artist"), &[("q", name), ("limit", "10")]).await?;
        let want = crate::dedupe::normalize_artist(name);
        let best = v["data"].as_array().into_iter().flatten()
            .filter(|a| a["name"].as_str().is_some_and(|n| crate::dedupe::normalize_artist(n) == want))
            .filter_map(|a| {
                let id = a["id"].as_u64().map(|n| n.to_string()).or_else(|| a["id"].as_str().map(str::to_string))?;
                let url = ["picture_xl", "picture_big", "picture_medium", "picture"].into_iter()
                    .find_map(|key| a[key].as_str().filter(|u| u.starts_with("https://")))?;
                Some((a["nb_fan"].as_u64().unwrap_or(0), id, url.to_string()))
            })
            .max_by_key(|(fans, _, _)| *fans);
        let Some((_, id, url)) = best else { return Ok(None) };
        if url.contains("/images/artist/") {
            let Some(pic_hash) = dz_hash(&url) else { return Ok(None) };
            if picture_is_blank(&self.http, &url).await {
                return Ok(None);
            }
            if let Ok(top) = self.get(&format!("{API}/artist/{id}/top"), &[("limit", "10")]).await {
                let is_cover = top["data"].as_array().into_iter().flatten().any(|tr| {
                    tr["md5_image"].as_str().is_some_and(|h| h.eq_ignore_ascii_case(pic_hash))
                        || tr["album"]["md5_image"].as_str().is_some_and(|h| h.eq_ignore_ascii_case(pic_hash))
                        || tr["album"]["cover_xl"].as_str().and_then(dz_hash).is_some_and(|h| h.eq_ignore_ascii_case(pic_hash))
                        || tr["album"]["cover_big"].as_str().and_then(dz_hash).is_some_and(|h| h.eq_ignore_ascii_case(pic_hash))
                });
                if is_cover {
                    return Ok(None);
                }
            }
        }
        Ok(Some(url))
    }

    /// Last-resort non-blank Deezer pictures for an artist when every real
    /// portrait source returned nothing: the artist picture first, then top
    /// track covers. A picture can still turn out blank on download (the CDN
    /// redirects it to the placeholder), so callers try them in order.
    pub async fn artist_cover_candidates(&self, name: &str) -> Result<Vec<String>> {
        fn dz_non_blank(url: &str) -> bool {
            if let Some((_, rest)) = url.split_once("/images/artist/").or_else(|| url.split_once("/images/cover/")) {
                let Some(h) = rest.split('/').next() else { return false };
                return h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()) && !h.eq_ignore_ascii_case(EMPTY_DEEZER_HASH);
            }
            url.starts_with("https://")
        }
        let v = self.get(&format!("{API}/search/artist"), &[("q", name), ("limit", "10")]).await?;
        let want = crate::dedupe::normalize_artist(name);
        let best = v["data"].as_array().into_iter().flatten()
            .filter(|a| a["name"].as_str().is_some_and(|n| crate::dedupe::normalize_artist(n) == want))
            .max_by_key(|a| a["nb_fan"].as_u64().unwrap_or(0));
        let Some(artist) = best else { return Ok(Vec::new()) };
        let mut out: Vec<String> = Vec::new();
        if let Some(u) = ["picture_xl", "picture_big", "picture_medium", "picture"]
            .into_iter()
            .find_map(|key| artist[key].as_str().filter(|u| dz_non_blank(u)))
        {
            out.push(u.to_string());
        }
        let id = artist["id"].as_u64().map(|n| n.to_string()).or_else(|| artist["id"].as_str().map(str::to_string));
        if let Some(id) = id {
            if let Ok(top) = self.get(&format!("{API}/artist/{id}/top"), &[("limit", "10")]).await {
                for tr in top["data"].as_array().into_iter().flatten() {
                    if let Some(u) = ["cover_xl", "cover_big", "cover_medium"]
                        .into_iter()
                        .find_map(|key| tr["album"][key].as_str().filter(|u| dz_non_blank(u)))
                    {
                        if !out.iter().any(|o| o == u) {
                            out.push(u.to_string());
                        }
                    }
                    if out.len() >= 3 {
                        break;
                    }
                }
            }
        }
        Ok(out)
    }

    /// Every release of an artist (the whole discography, not only what a
    /// song search happens to find), newest first.
    pub async fn artist_releases(&self, name: &str) -> Result<Vec<Release>> {
        let Some(id) = self.artist_id(name).await? else { return Ok(Vec::new()) };
        self.releases_of(&id, name).await
    }

    /// Releases of `name` out between `since` and `today` (`YYYY-MM-DD`).
    /// Deezer's artist album list also holds releases the artist only
    /// features on, so each one is checked against the album's main artist.
    pub async fn artist_new_releases(&self, name: &str, since: &str, today: &str) -> Result<Vec<Release>> {
        let Some(id) = self.artist_id(name).await? else { return Ok(Vec::new()) };
        let recent: Vec<Release> = self.releases_of(&id, name).await?.into_iter()
            .filter(|r| r.released.as_deref().is_some_and(|day| day >= since && day <= today))
            .collect();
        let mut out = Vec::new();
        for r in recent {
            let Ok(v) = self.get(&format!("{API}/album/{}", r.id), &[]).await else { continue };
            let main = v["artist"]["id"].as_u64().map(|n| n.to_string()).or_else(|| v["artist"]["id"].as_str().map(str::to_string));
            if main.as_deref() == Some(id.as_str()) {
                out.push(r);
            }
        }
        Ok(out)
    }

    async fn releases_of(&self, id: &str, name: &str) -> Result<Vec<Release>> {
        let mut out: Vec<Release> = Vec::new();
        let mut index = 0usize;
        // Paged by 100; four pages cover even very large catalogs.
        for _ in 0..4 {
            let idx = index.to_string();
            let v = self.get(&format!("{API}/artist/{id}/albums"), &[("limit", "100"), ("index", idx.as_str())]).await?;
            let page: Vec<DRelease> = serde_json::from_value(v["data"].clone()).unwrap_or_default();
            let n = page.len();
            for r in page {
                if r.title.trim().is_empty() || out.iter().any(|o| o.id == r.id) {
                    continue;
                }
                out.push(Release {
                    id: r.id,
                    title: r.title,
                    artist: name.to_string(),
                    cover_url: r.cover_xl.or(r.cover_big),
                    year: r.release_date.as_deref().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()).filter(|y| *y > 1900),
                    released: r.release_date.clone().filter(|d| d.len() == 10 && !d.starts_with("0000")),
                    kind: r.record_type.as_deref().and_then(crate::catalog::AlbumKind::parse).unwrap_or(crate::catalog::AlbumKind::Album),
                    tracks: None,
                });
            }
            if n < 100 || v["next"].is_null() {
                break;
            }
            index += 100;
        }
        // Same title twice (clean + explicit, deluxe re-issues under the same
        // name): keep the newest.
        out.sort_by(|a, b| b.released.cmp(&a.released).then(b.year.cmp(&a.year)));
        let mut seen = std::collections::HashSet::new();
        out.retain(|r| seen.insert(r.title.to_lowercase()));
        Ok(out)
    }

    /// The songs of a release, in order.
    pub async fn album_tracks(&self, release: &Release) -> Result<Vec<Track>> {
        let v = self.get_retry(&format!("{API}/album/{}/tracks", release.id), &[("limit", "200")]).await?;
        let list: Vec<DTrack> = serde_json::from_value(v["data"].clone()).unwrap_or_default();
        Ok(list
            .into_iter()
            .filter_map(convert)
            .map(|mut t| {
                t.album = Some(release.title.clone());
                if t.cover_url.is_none() {
                    t.cover_url = release.cover_url.clone();
                }
                t
            })
            .collect())
    }

    pub(crate) async fn get(&self, url: &str, query: &[(&str, &str)]) -> Result<serde_json::Value> {
        let v: serde_json::Value = send_json(
            self.http
                .get(url)
                .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
                .query(query),
        )
        .await?;
        check_error(&v)?;
        Ok(v)
    }

    /// Like [`Self::get`], retrying Deezer's 5 s quota window (HTTP 429 or JSON
    /// error code 4) for bulk playlist / profile transfers.
    pub(crate) async fn get_retry(&self, url: &str, query: &[(&str, &str)]) -> Result<serde_json::Value> {
        for attempt in 0..5u32 {
            let v: serde_json::Value = send_json_with_retry(
                self.http
                    .get(url)
                    .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
                    .query(query),
                3,
            )
            .await?;
            match check_error(&v) {
                Ok(()) => return Ok(v),
                Err(e) if matches!(e.downcast_ref::<ProviderError>(), Some(ProviderError::Quota)) && attempt < 4 => {
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
                Err(e) => return Err(e),
            }
        }
        Err(ProviderError::Quota.into())
    }

    /// Songs like `track` without any key: top songs of the artists Deezer
    /// lists as related, interleaved (one per artist per round).
    pub async fn related_tracks(&self, track: &Track) -> Result<Vec<Track>> {
        // The artist's Deezer id: from the song itself or a search.
        let artist_id = match id_at(ProviderId::Deezer, track) {
            Some(id) => self.fetch_track(id).await.ok().and_then(|t| t.artist.and_then(|a| a.id)),
            None => None,
        };
        let artist_id = match artist_id {
            Some(a) => a,
            None => {
                let q = format!("{} {}", track.artist, track.title);
                let v = self.get(&format!("{API}/search"), &[("q", q.trim()), ("limit", "5")]).await?;
                let l: DList = serde_json::from_value(v)?;
                let want = crate::dedupe::normalize_artist(&track.artist);
                l.data
                    .into_iter()
                    .filter_map(|t| t.artist)
                    .find(|a| crate::dedupe::normalize_artist(&a.name) == want)
                    .and_then(|a| a.id)
                    .ok_or(ProviderError::NotFound)?
            }
        };
        #[derive(Deserialize)]
        struct Related {
            #[serde(default)]
            data: Vec<DArtist>,
        }
        let v = self.get(&format!("{API}/artist/{artist_id}/related"), &[("limit", "8")]).await?;
        let rel: Related = serde_json::from_value(v)?;
        // Three at a time: several songs are asked about at once, and Deezer
        // allows 50 requests in 5 seconds.
        use futures::stream::StreamExt;
        let per_artist: Vec<Vec<Track>> = futures::stream::iter(rel.data.into_iter().filter_map(|a| a.id).take(6))
            .map(|a| async move {
                let v = self.get(&format!("{API}/artist/{a}/top"), &[("limit", "3")]).await.ok()?;
                let l: DList = serde_json::from_value(v).ok()?;
                Some(l.data.into_iter().filter_map(convert).collect())
            })
            .buffered(3)
            .filter_map(futures::future::ready)
            .collect()
            .await;
        let mut out = Vec::new();
        for round in 0..3 {
            for list in &per_artist {
                if let Some(t) = list.get(round) {
                    out.push(t.clone());
                }
            }
        }
        Ok(out)
    }

    /// Artists Deezer lists as related to `artist` (needs no key).
    pub async fn related_artists(&self, artist: &str) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Related {
            #[serde(default)]
            data: Vec<DArtist>,
        }
        let id = self.artist_id(artist.trim()).await?.ok_or(ProviderError::NotFound)?;
        let v = self.get(&format!("{API}/artist/{id}/related"), &[("limit", "20")]).await?;
        let rel: Related = serde_json::from_value(v)?;
        Ok(rel.data.into_iter().map(|a| a.name).filter(|n| !n.trim().is_empty()).collect())
    }

    /// Popular right now (Deezer's public chart).
    pub async fn chart(&self, limit: usize) -> Result<Vec<Track>> {
        let n = limit.clamp(1, 100).to_string();
        let v = self.get(&format!("{API}/chart/0/tracks"), &[("limit", n.as_str())]).await?;
        let l: DList = serde_json::from_value(v)?;
        Ok(l.data.into_iter().filter_map(convert).collect())
    }

    async fn fetch_track(&self, id: &str) -> Result<DTrack> {
        let v = self.get(&format!("{API}/track/{id}"), &[]).await?;
        Ok(serde_json::from_value(v)?)
    }

    pub(crate) async fn paged(&self, first: String) -> Result<Vec<Track>> {
        use futures::stream::StreamExt;
        let max_tracks = crate::library::playlist_track_limit();
        let v = self.get_retry(&first, &[("limit", "100"), ("index", "0")]).await?;
        let l: DList = serde_json::from_value(v)?;
        let mut out: Vec<Track> = l.data.into_iter().filter_map(convert).collect();
        if l.next.is_none() {
            return Ok(out);
        }
        if let Some(total) = l.total {
            if total > max_tracks {
                anyhow::bail!("Playlist exceeds this server's limit of {max_tracks} songs");
            }
            if total > 100 {
                let offsets: Vec<usize> = (100..total).step_by(100).collect();
                let mut pages: Vec<Vec<Track>> = vec![Vec::new(); offsets.len()];
                let mut stream = futures::stream::iter(offsets.into_iter().enumerate())
                    .map(|(slot, idx)| {
                        let url = first.clone();
                        async move {
                            let off = idx.to_string();
                            let v = self.get_retry(&url, &[("limit", "100"), ("index", off.as_str())]).await?;
                            let l: DList = serde_json::from_value(v)?;
                            Ok::<_, anyhow::Error>((slot, l.data.into_iter().filter_map(convert).collect()))
                        }
                    })
                    .buffer_unordered(3);
                while let Some(res) = stream.next().await {
                    let (slot, tracks) = res?;
                    pages[slot] = tracks;
                }
                for tracks in pages {
                    out.extend(tracks);
                }
            }
            if out.len() > max_tracks {
                anyhow::bail!("Playlist exceeds this server's limit of {max_tracks} songs");
            }
            return Ok(out);
        }
        let mut url = l.next.unwrap();
        let max_pages = max_tracks.div_ceil(100);
        for page_index in 1..=max_pages {
            let next = reqwest::Url::parse(&url)?;
            if next.scheme() != "https" || next.host_str() != Some("api.deezer.com")
                || next.port_or_known_default() != Some(443) || !next.username().is_empty() || next.password().is_some() {
                anyhow::bail!("invalid provider pagination URL");
            }
            let v = self.get_retry(&url, &[]).await?;
            let l: DList = serde_json::from_value(v)?;
            out.extend(l.data.into_iter().filter_map(convert));
            match l.next {
                Some(n) => {
                    if out.len() > max_tracks || page_index == max_pages {
                        anyhow::bail!("Playlist exceeds this server's limit of {max_tracks} songs");
                    }
                    url = n;
                }
                None => break,
            }
        }
        Ok(out)
    }

    pub async fn playlist(&self, id: &str) -> Result<(String, Vec<Track>)> {
        let meta_url = format!("{API}/playlist/{id}");
        let tracks_url = format!("{API}/playlist/{id}/tracks");
        let (v, tracks) = tokio::try_join!(self.get_retry(&meta_url, &[]), self.paged(tracks_url))?;
        let name = v["title"].as_str().unwrap_or("Deezer playlist").to_string();
        Ok((name, tracks))
    }

    /// Title, artist and songs of an album.
    pub async fn album(&self, id: &str) -> Result<(String, String, Vec<Track>)> {
        let v = self.get(&format!("{API}/album/{id}"), &[]).await?;
        let release = Release {
            id: id.to_string(),
            title: v["title"].as_str().unwrap_or("Deezer album").to_string(),
            artist: v["artist"]["name"].as_str().unwrap_or("").to_string(),
            cover_url: v["cover_xl"].as_str().or(v["cover_big"].as_str()).map(str::to_string),
            year: None,
            released: None,
            kind: crate::catalog::AlbumKind::Album,
            tracks: None,
        };
        let tracks = self.album_tracks(&release).await?;
        Ok((release.title, release.artist, tracks))
    }

    /// An artist's name and top songs.
    pub async fn artist_top(&self, id: &str) -> Result<(String, Vec<Track>)> {
        let v = self.get(&format!("{API}/artist/{id}"), &[]).await?;
        let name = v["name"].as_str().unwrap_or("Deezer artist").to_string();
        let top = self.get(&format!("{API}/artist/{id}/top"), &[("limit", "50")]).await?;
        let list: Vec<DTrack> = serde_json::from_value(top["data"].clone()).unwrap_or_default();
        Ok((name, list.into_iter().filter_map(convert).collect()))
    }

    /// One song by id.
    pub async fn track_by_id(&self, id: &str) -> Result<Track> {
        convert(self.fetch_track(id).await?).ok_or_else(|| ProviderError::NotFound.into())
    }

    /// Fetches fresh candidate tracks for a searched theme directly from
    /// Deezer's public API (editorial playlists, official mood radio, and top
    /// tracks of taste-matched artists), so theme mixes work locally without
    /// the Glyph server.
    pub async fn theme_tracks(
        &self,
        theme: &glyph_protocol::MixTheme,
        taste_artists: &[String],
    ) -> Vec<Track> {
        use std::collections::HashSet;
        let mut out: Vec<Track> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut add = |list: Vec<Track>| {
            for t in list {
                if crate::taste::title_contradicts_theme(theme, &t.title) {
                    continue;
                }
                if seen.insert(crate::dedupe::track_key(&t)) {
                    out.push(t);
                }
            }
        };

        // 1. Taste-matched artists (and fallback starters for mood themes).
        let mut seed_artists: Vec<String> = taste_artists.iter().take(4).cloned().collect();
        if seed_artists.len() < 2 && theme.genres.is_empty() && !theme.moods.is_empty() {
            let defaults: &[&str] = match theme.moods[0].to_ascii_lowercase().as_str() {
                "chill" => &["Men I Trust", "Nujabes", "Bon Iver"],
                "focus" => &["Nujabes", "Ludovico Einaudi"],
                "dreamy" => &["Men I Trust", "Lana Del Rey"],
                "energetic" => &["Daft Punk", "Fred again.."],
                "melancholic" => &["Bon Iver", "Radiohead"],
                _ => &[],
            };
            for &a in defaults {
                if !seed_artists.iter().any(|x| x.eq_ignore_ascii_case(a)) {
                    seed_artists.push(a.to_string());
                }
            }
        }
        let artist_futs = seed_artists.iter().take(4).map(|a| async move {
            let id = self.artist_id(a).await.ok().flatten()?;
            let v = self.get(&format!("{API}/artist/{id}/top"), &[("limit", "5")]).await.ok()?;
            let l: DList = serde_json::from_value(v).ok()?;
            Some(l.data.into_iter().filter_map(convert).collect::<Vec<_>>())
        });
        for tracks in futures::future::join_all(artist_futs).await.into_iter().flatten() {
            add(tracks);
        }

        // 2. Curated Deezer editorial playlists for the theme name.
        let name = theme.name();
        if !name.is_empty() {
            let low_e = !theme.moods.is_empty()
                && theme.moods.iter().map(|m| glyph_protocol::taste::mood_energy_valence(m).0).sum::<f32>()
                    / theme.moods.len() as f32
                    <= 0.35;
            let name_l = name.to_ascii_lowercase();
            let want_xmas = ["christmas", "weihnacht", "xmas", "noel"].iter().any(|w| name_l.contains(w));
            if let Ok(v) = self
                .get(&format!("{API}/search/playlist"), &[("q", name.as_str()), ("limit", "25")])
                .await
            {
                let mut ranked: Vec<(i32, u64)> = v["data"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| {
                        let id = p["id"].as_u64()?;
                        let n = p["nb_tracks"].as_u64().unwrap_or(0);
                        if n < 15 {
                            return None;
                        }
                        let tl = p["title"].as_str().unwrap_or("").to_ascii_lowercase();
                        if !want_xmas && ["christmas", "weihnacht", "xmas", "noel"].iter().any(|w| tl.contains(w)) {
                            return None;
                        }
                        let uname = p["user"]["name"].as_str().unwrap_or("").to_ascii_lowercase();
                        let mut score = if uname.contains("deezer") { 100 } else { 0 };
                        if (30..=300).contains(&n) {
                            score += 15;
                        }
                        if low_e
                            && (uname.contains("edm")
                                || uname.contains("dance")
                                || tl.contains("party")
                                || tl.contains("club")
                                || tl.contains("house"))
                        {
                            score -= 40;
                        }
                        Some((score, id))
                    })
                    .collect();
                ranked.sort_by(|a, b| b.0.cmp(&a.0));
                let has_ed = ranked.first().is_some_and(|(s, _)| *s >= 50);
                let picks: Vec<u64> = ranked
                    .into_iter()
                    .filter(|(s, _)| !has_ed || *s >= 50)
                    .map(|(_, id)| id)
                    .take(2)
                    .collect();
                let pl_futs = picks.into_iter().map(|id| async move {
                    let v = self
                        .get(&format!("{API}/playlist/{id}/tracks"), &[("limit", "35")])
                        .await
                        .ok()?;
                    let l: DList = serde_json::from_value(v).ok()?;
                    Some(l.data.into_iter().filter_map(convert).collect::<Vec<_>>())
                });
                for tracks in futures::future::join_all(pl_futs).await.into_iter().flatten() {
                    add(tracks);
                }
            }
        }

        // 3. Official Deezer mood radio for mood-only themes.
        if theme.genres.is_empty() {
            let radio_id = theme.moods.iter().find_map(|m| {
                Some(match m.to_ascii_lowercase().as_str() {
                    "chill" => 37675u64,
                    "melancholic" => 39051,
                    "energetic" => 36901,
                    "warm" => 39031,
                    "upbeat" => 37665,
                    _ => return None,
                })
            });
            if let Some(rid) = radio_id {
                if let Ok(v) = self
                    .get(&format!("{API}/radio/{rid}/tracks"), &[("limit", "25")])
                    .await
                {
                    if let Ok(l) = serde_json::from_value::<DList>(v) {
                        add(l.data.into_iter().filter_map(convert).collect());
                    }
                }
            }
        }

        out.truncate(100);
        out
    }

    /// Public favourites of a user id.
    pub async fn user_favorites(&self, user_id: &str) -> Result<(String, Vec<Track>)> {
        let user_url = format!("{API}/user/{user_id}");
        let tracks_url = format!("{API}/user/{user_id}/tracks");
        let (user_res, tracks_res) = tokio::join!(self.get(&user_url, &[]), self.paged(tracks_url));
        let name = match user_res {
            Ok(v) => format!("{} (Deezer)", v["name"].as_str().unwrap_or("favorites")),
            Err(_) => "Deezer favorites".to_string(),
        };
        Ok((name, tracks_res?))
    }
}

#[async_trait]
impl MusicProvider for Deezer {
    fn id(&self) -> ProviderId {
        ProviderId::Deezer
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::Preview
    }

    async fn search(&self, query: &str) -> Result<Vec<Track>> {
        self.search_page(query, 0).await
    }

    async fn search_page(&self, query: &str, page: usize) -> Result<Vec<Track>> {
        let index = (page * 20).to_string();
        let v = self.get(&format!("{API}/search"), &[("q", query), ("limit", "20"), ("index", index.as_str())]).await?;
        let l: DList = serde_json::from_value(v)?;
        Ok(l.data.into_iter().filter_map(convert).collect())
    }

    async fn track(&self, id: &str) -> Result<Track> {
        convert(self.fetch_track(id).await?).ok_or_else(|| ProviderError::NotFound.into())
    }

    /// 30 s preview. Preview URLs are signed and expire, so always re-fetch.
    async fn playback_source(&self, track: &Track) -> Result<PlaybackSource> {
        let id = id_at(ProviderId::Deezer, track).ok_or(ProviderError::Unsupported)?;
        let t = self.fetch_track(id).await?;
        let url = t.preview.filter(|u| !u.is_empty()).ok_or(ProviderError::NotFound)?;
        Ok(PlaybackSource::Preview { provider: ProviderId::Deezer, url })
    }

    async fn find_by_isrc(&self, isrc: &str) -> Result<Option<Track>> {
        match self.get(&format!("{API}/track/isrc:{isrc}"), &[]).await {
            Ok(v) => Ok(serde_json::from_value::<DTrack>(v).ok().and_then(convert)),
            Err(e) if matches!(e.downcast_ref::<ProviderError>(), Some(ProviderError::NotFound)) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_and_maps_errors() {
        let json = r#"{"data":[{"id":67238732,"readable":true,"title":"Instant Crush","isrc":"USQX91300105",
          "link":"https://www.deezer.com/track/67238732","duration":337,"preview":"https://cdn/p.mp3",
          "artist":{"name":"Daft Punk"},"contributors":[{"name":"daft punk","role":"Main"},
          {"name":" Julian Casablancas ","role":"Featured"},{"name":"Studio","role":"Producer"}],"album":{"title":"RAM","cover_xl":"https://c/xl.jpg"}}],"total":1}"#;
        let t = parse_search(json).unwrap();
        assert_eq!(t[0].id, "67238732");
        assert_eq!(t[0].artist, "Daft Punk, Julian Casablancas");
        assert_eq!(t[0].duration_ms, Some(337_000));
        assert_eq!(t[0].isrc.as_deref(), Some("USQX91300105"));
        assert_eq!(t[0].album.as_deref(), Some("RAM"));

        let q: serde_json::Value = serde_json::json!({"error":{"type":"Exception","message":"Quota limit exceeded","code":4}});
        let e = check_error(&q).unwrap_err();
        assert!(matches!(e.downcast_ref::<ProviderError>(), Some(ProviderError::Quota)));
        assert!(check_error(&serde_json::json!({"data":[]})).is_ok());
    }
}

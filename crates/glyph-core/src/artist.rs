//! Artist info for the artist page: a short bio and dual-quality (low + high)
//! photos/banners from the server or Wikipedia (official MediaWiki / REST APIs,
//! text under CC BY-SA, so the UI links the article). Only pages whose short
//! description says "musician" (in any of the UI languages) are accepted, so a
//! common name does not pull in a footballer or a city.

use crate::paths;
use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistImageQuality {
    LowPhoto,
    LowBanner,
    High,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtistPhotoPair {
    pub low: Option<PathBuf>,
    pub high: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ArtistInfo {
    /// Plain-text summary (first paragraph).
    pub about: String,
    /// Article URL, shown as the source link.
    pub url: String,
    /// High-resolution cached photo, if available (omitted under Data Saver).
    pub image: Option<PathBuf>,
    /// Fast low-resolution cached photo for immediate preview & Data Saver.
    #[serde(default)]
    pub image_low: Option<PathBuf>,
    /// High-resolution banner image, if available (omitted under Data Saver).
    #[serde(default)]
    pub banner: Option<PathBuf>,
    /// Fast low-resolution cached banner for immediate preview & Data Saver.
    #[serde(default)]
    pub banner_low: Option<PathBuf>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DiskCacheEntry {
    cached_at_s: u64,
    info: ArtistInfo,
}

fn disk_cache_path(name: &str, lang: &str) -> PathBuf {
    let dir = paths::cache_dir().join("artists");
    let norm = crate::dedupe::normalize_artist(name);
    let key = format!("{}:{}", lang, norm);
    dir.join(format!("info-v3-{}.json", paths::hash_hex(&key)))
}

fn load_disk_cache(name: &str, lang: &str) -> Option<ArtistInfo> {
    let path = disk_cache_path(name, lang);
    let data = std::fs::read(&path).ok()?;
    let entry: DiskCacheEntry = serde_json::from_slice(&data).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if now.saturating_sub(entry.cached_at_s) > 7 * 86_400 {
        return None;
    }
    for p in [&entry.info.image, &entry.info.image_low, &entry.info.banner, &entry.info.banner_low] {
        if let Some(ref img) = p {
            if !img.is_file() {
                return None;
            }
        }
    }
    Some(entry.info)
}

fn save_disk_cache(name: &str, lang: &str, info: &ArtistInfo) {
    let path = disk_cache_path(name, lang);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let entry = DiskCacheEntry {
        cached_at_s: now,
        info: info.clone(),
    };
    if let Ok(bytes) = serde_json::to_vec(&entry) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = paths::write_atomic(&path, &bytes);
    }
}

/// Words in Wikidata short descriptions that mark a musical act.
const MUSIC_WORDS: &[&str] = &[
    "musician", "singer", "rapper", "band", "duo", "trio", "group", "dj", "producer", "songwriter", "composer",
    "vocalist", "guitarist", "drummer", "pianist", "record", "hip hop", "music", "musiker", "sänger", "sängerin",
    "komponist", "produzent", "рэп", "репер", "певец", "певица", "музыкант", "группа", "исполнитель", "продюсер",
    "композитор", "диджей", "автор песен",
];

fn is_musical(desc: &str) -> bool {
    let d = desc.to_lowercase();
    MUSIC_WORDS.iter().any(|w| d.contains(w))
}

fn names_match(name: &str, title: &str) -> bool {
    let n = crate::dedupe::normalize_artist(name);
    // "Muse (band)" -> "muse"
    let t = crate::dedupe::normalize_artist(title.split(" (").next().unwrap_or(title));
    !n.is_empty() && n == t
}

/// Subset of `/v1/artist` fields needed to resolve bio and cached images without
/// repeating the `/v1/artist` request.
#[derive(Debug, Clone, Default)]
pub struct ServerArtistInfo {
    pub bio: Option<String>,
    pub url: Option<String>,
    pub photo: Option<String>,
    pub photo_low: Option<String>,
    pub banner: Option<String>,
    pub banner_low: Option<String>,
}

/// Looks the artist up on Wikipedia in `lang`, then English.
pub async fn lookup(http: &reqwest::Client, name: &str, lang: &str) -> Result<Option<ArtistInfo>> {
    lookup_via(http, name, lang, None).await
}

fn trim_non_empty(opt: &Option<String>) -> Option<&str> {
    opt.as_deref().map(str::trim).filter(|u| !u.is_empty())
}

/// Fast low-quality pass for an already-fetched server payload: downloads ONLY
/// the small (~256/480 px) preview photo and banner so the UI can paint right
/// away before high-resolution assets finish downloading.
pub async fn resolve_server_info_low(
    http: &reqwest::Client,
    sa: &ServerArtistInfo,
    server: Option<&crate::server_client::ServerClient>,
) -> ArtistInfo {
    let want_photo_low = trim_non_empty(&sa.photo_low)
        .map(str::to_string)
        .or_else(|| trim_non_empty(&sa.photo).map(glyph_protocol::images::low_quality_url));
    let want_banner_low = trim_non_empty(&sa.banner_low)
        .map(str::to_string)
        .or_else(|| trim_non_empty(&sa.banner).map(glyph_protocol::images::low_banner_url));
    let same_url = want_photo_low.is_some() && want_photo_low == want_banner_low;

    let photo_fut = async {
        match want_photo_low.as_deref() {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::LowPhoto).await.ok(),
            None => None,
        }
    };
    let banner_fut = async {
        if same_url {
            return None;
        }
        match want_banner_low.as_deref() {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::LowBanner).await.ok(),
            None => None,
        }
    };

    let (photo_low, raw_banner_low) = tokio::join!(photo_fut, banner_fut);
    let banner_low = if same_url {
        photo_low.clone()
    } else {
        raw_banner_low.or_else(|| photo_low.clone())
    };

    ArtistInfo {
        about: sa.bio.clone().unwrap_or_default(),
        url: sa.url.clone().unwrap_or_default(),
        image: None,
        image_low: photo_low,
        banner: None,
        banner_low,
    }
}

async fn resolve_server_info(
    http: &reqwest::Client,
    name: &str,
    lang: &str,
    sa: ServerArtistInfo,
    server: Option<&crate::server_client::ServerClient>,
) -> ArtistInfo {
    let data_saver = crate::cover::data_saver();
    if data_saver {
        return resolve_server_info_low(http, &sa, server).await;
    }

    let want_photo = trim_non_empty(&sa.photo).map(glyph_protocol::images::high_quality_url);
    let want_banner = trim_non_empty(&sa.banner).map(glyph_protocol::images::high_quality_url);
    let want_photo_low = trim_non_empty(&sa.photo_low)
        .map(str::to_string)
        .or_else(|| want_photo.as_deref().map(glyph_protocol::images::low_quality_url));
    let want_banner_low = trim_non_empty(&sa.banner_low)
        .map(str::to_string)
        .or_else(|| want_banner.as_deref().map(glyph_protocol::images::low_banner_url));
    let same_high = want_photo.is_some() && want_photo == want_banner;
    let same_low = want_photo_low.is_some() && want_photo_low == want_banner_low;

    let photo_fut = async {
        match want_photo.as_deref() {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::High).await.ok(),
            None => None,
        }
    };
    let banner_fut = async {
        if same_high {
            return None;
        }
        match want_banner.as_deref() {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::High).await.ok(),
            None => None,
        }
    };
    let photo_low_fut = async {
        match want_photo_low.as_deref() {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::LowPhoto).await.ok(),
            None => None,
        }
    };
    let banner_low_fut = async {
        if same_low {
            return None;
        }
        match want_banner_low.as_deref() {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::LowBanner).await.ok(),
            None => None,
        }
    };

    let (photo, raw_banner, photo_low, raw_banner_low) =
        tokio::join!(photo_fut, banner_fut, photo_low_fut, banner_low_fut);
    let banner = if same_high {
        photo.clone()
    } else {
        raw_banner.or_else(|| photo.clone())
    };
    let banner_low = if same_low {
        photo_low.clone()
    } else {
        raw_banner_low.or_else(|| photo_low.clone())
    };
    let photo_complete = want_photo.is_none() || photo.is_some();
    let banner_complete = want_banner.is_none() || if same_high { photo.is_some() } else { banner.is_some() };

    let info = ArtistInfo {
        about: sa.bio.unwrap_or_default(),
        url: sa.url.unwrap_or_default(),
        image: photo,
        image_low: photo_low,
        banner,
        banner_low,
    };
    // Avoid poisoning the 7-day disk cache when a server-provided image URL
    // transiently failed to download.
    if photo_complete && banner_complete {
        save_disk_cache(name, lang, &info);
    }
    info
}

/// Resolves artist bio/photo/banner, reusing an already-fetched server artist
/// payload when available so we avoid a duplicate `/v1/artist` round-trip.
pub async fn lookup_with_server(
    http: &reqwest::Client,
    name: &str,
    lang: &str,
    server_info: Option<ServerArtistInfo>,
    server: Option<&crate::server_client::ServerClient>,
) -> Result<Option<ArtistInfo>> {
    let lang = if matches!(lang, "en" | "de" | "ru") { lang } else { "en" };
    let data_saver = crate::cover::data_saver();
    if let Some(mut cached) = load_disk_cache(name, lang) {
        if data_saver {
            // Under Data Saver only expose low-quality assets (never high).
            let has_low = cached.image_low.is_some() || cached.banner_low.is_some()
                || (cached.image.is_none() && cached.banner.is_none());
            if has_low {
                cached.image = None;
                cached.banner = None;
                return Ok(Some(cached));
            }
        } else {
            let missing_expected_photo = server_info
                .as_ref()
                .and_then(|s| s.photo.as_deref())
                .is_some_and(|u| !u.trim().is_empty())
                && cached.image.is_none();
            let missing_expected_banner = server_info
                .as_ref()
                .and_then(|s| s.banner.as_deref().or(s.photo.as_deref()))
                .is_some_and(|u| !u.trim().is_empty())
                && cached.banner.is_none();
            if !missing_expected_photo && !missing_expected_banner {
                return Ok(Some(cached));
            }
        }
    }

    if let Some(sa) = server_info {
        return Ok(Some(resolve_server_info(http, name, lang, sa, server).await));
    }

    // 2. Prefer server `/v1/artist` first when ServerClient is configured:
    if let Some(srv) = server {
        match srv.artist(name, lang).await {
            Ok(Some(sa)) => {
                let info = resolve_server_info(
                    http,
                    name,
                    lang,
                    ServerArtistInfo {
                        bio: sa.bio,
                        url: sa.url,
                        photo: sa.photo,
                        photo_low: sa.photo_low,
                        banner: sa.banner,
                        banner_low: sa.banner_low,
                    },
                    Some(srv),
                )
                .await;
                return Ok(Some(info));
            }
            Ok(None) => {}
            Err(e) => tracing::debug!(name = %name, "server artist lookup failed: {e}"),
        }
    }

    // 3. Fallback to direct Wikipedia lookup:
    let mut langs = vec![lang.to_string()];
    if lang != "en" {
        langs.push("en".into());
    }
    for l in langs {
        match lookup_in(http, name, &l, server).await {
            Ok(Some(info)) => {
                if !data_saver {
                    save_disk_cache(name, lang, &info);
                }
                return Ok(Some(info));
            }
            Ok(None) => {}
            Err(e) => tracing::debug!(lang = %l, "wikipedia lookup failed: {e}"),
        }
    }
    Ok(None)
}

pub async fn lookup_via(http: &reqwest::Client, name: &str, lang: &str, server: Option<&crate::server_client::ServerClient>) -> Result<Option<ArtistInfo>> {
    lookup_with_server(http, name, lang, None, server).await
}

async fn lookup_in(http: &reqwest::Client, name: &str, lang: &str, server: Option<&crate::server_client::ServerClient>) -> Result<Option<ArtistInfo>> {
    let api = format!("https://{lang}.wikipedia.org/w/api.php");
    let api = reqwest::Url::parse_with_params(&api, &[("action", "query"), ("list", "search"), ("srsearch", name), ("srlimit", "5"), ("format", "json")])?;
    let api = server.map(|s| s.upstream_url(api.as_str())).unwrap_or_else(|| api.into());
    let request = server.map(|s| s.authorize_url(http.get(&api), &api)).unwrap_or_else(|| http.get(&api));
    let found: Value = request
        .timeout(Duration::from_secs(8))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let titles: Vec<String> = found["query"]["search"]
        .as_array()
        .map(|a| a.iter().filter_map(|h| h["title"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let data_saver = crate::cover::data_saver();
    for title in titles.into_iter().filter(|t| names_match(name, t)) {
        let mut url = reqwest::Url::parse(&format!("https://{lang}.wikipedia.org/api/rest_v1/page/summary/"))?;
        url.path_segments_mut().map_err(|_| anyhow::anyhow!("bad url"))?.pop_if_empty().push(&title.replace(' ', "_"));
        let url = server.map(|s| s.upstream_url(url.as_str())).unwrap_or_else(|| url.into());
        let request = server.map(|s| s.authorize_url(http.get(&url), &url)).unwrap_or_else(|| http.get(&url));
        let s: Value = request.timeout(Duration::from_secs(8)).send().await?.error_for_status()?.json().await?;
        if s["type"].as_str() == Some("disambiguation") {
            continue;
        }
        if !is_musical(s["description"].as_str().unwrap_or("")) {
            continue;
        }
        let about = s["extract"].as_str().unwrap_or("").trim().to_string();
        if about.is_empty() {
            continue;
        }
        let page = s["content_urls"]["desktop"]["page"].as_str().unwrap_or("").to_string();
        let orig_url = s["originalimage"]["source"].as_str().map(str::to_string);
        let thumb_url = s["thumbnail"]["source"].as_str().map(str::to_string);
        let low_src = thumb_url.as_deref().or(orig_url.as_deref());
        let high_src = orig_url.as_deref().or(thumb_url.as_deref());
        let image_low = match low_src {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::LowPhoto).await.ok(),
            None => None,
        };
        let image = if data_saver {
            None
        } else {
            match high_src {
                Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::High).await.ok(),
                None => None,
            }
        };
        let banner = image.clone();
        let banner_low = image_low.clone();
        return Ok(Some(ArtistInfo { about, url: page, image, image_low, banner, banner_low }));
    }
    Ok(None)
}

/// Downloads an artist image into the cache at the requested quality tier:
/// - `LowPhoto`: max 256 px, WebP q=72
/// - `LowBanner`: max 480 px, WebP q=72
/// - `High`: max 1920 px, WebP q=85
pub async fn fetch_image_with_quality(
    http: &reqwest::Client,
    url: &str,
    server: Option<&crate::server_client::ServerClient>,
    quality: ArtistImageQuality,
) -> Result<PathBuf> {
    let dir = paths::cache_dir().join("artists");
    let target_raw = match quality {
        ArtistImageQuality::LowPhoto => glyph_protocol::images::low_quality_url(url),
        ArtistImageQuality::LowBanner => glyph_protocol::images::low_banner_url(url),
        ArtistImageQuality::High => glyph_protocol::images::high_quality_url(url),
    };
    let (prefix, max_px, webp_q) = match quality {
        ArtistImageQuality::LowPhoto => ("validated-v3-low", 256u32, 72.0f32),
        ArtistImageQuality::LowBanner => ("validated-v3-low-ban", 480u32, 72.0f32),
        ArtistImageQuality::High => ("validated-v3-high", 1920u32, 85.0f32),
    };
    let resolved = server.map(|s| s.upstream_url(&target_raw)).unwrap_or_else(|| target_raw.clone());
    let path = dir.join(format!("{prefix}-{}.webp", paths::hash_hex(&resolved)));
    if path.is_file() {
        return Ok(path);
    }
    let img = match crate::cover::download_image(http, &resolved, server).await {
        Ok(img) => img,
        Err(_) if target_raw != url => {
            let orig = server.map(|s| s.upstream_url(url)).unwrap_or_else(|| url.to_string());
            crate::cover::download_image(http, &orig, server).await?
        }
        Err(e) => return Err(e),
    };
    let dest = path.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        let img = if img.width().max(img.height()) > max_px {
            img.thumbnail(max_px, max_px)
        } else {
            img
        };
        let out = crate::profile_images::encode_webp(&img, webp_q)?;
        std::fs::create_dir_all(&dir)?;
        paths::write_atomic(&dest, &out)
    })
    .await??;
    Ok(path)
}

/// Downloads an artist image URL (via the server upstream proxy when available)
/// into the local artist image cache, respecting Data Saver.
pub async fn fetch_photo_url(http: &reqwest::Client, url: &str, server: Option<&crate::server_client::ServerClient>) -> Result<PathBuf> {
    let quality = if crate::cover::data_saver() {
        ArtistImageQuality::LowPhoto
    } else {
        ArtistImageQuality::High
    };
    fetch_image_with_quality(http, url, server, quality).await
}

/// Downloads low (and, unless Data Saver is on, high) artist portrait variants.
pub async fn fetch_photo_pair(
    http: &reqwest::Client,
    high_url: &str,
    low_url: Option<&str>,
    server: Option<&crate::server_client::ServerClient>,
) -> ArtistPhotoPair {
    let low_src = low_url.filter(|s| !s.trim().is_empty()).unwrap_or(high_url);
    if crate::cover::data_saver() {
        let low = fetch_image_with_quality(http, low_src, server, ArtistImageQuality::LowPhoto).await.ok();
        return ArtistPhotoPair { low, high: None };
    }
    let (low, high) = tokio::join!(
        fetch_image_with_quality(http, low_src, server, ArtistImageQuality::LowPhoto),
        fetch_image_with_quality(http, high_url, server, ArtistImageQuality::High),
    );
    ArtistPhotoPair { low: low.ok(), high: high.ok() }
}

/// Public catalog profile pictures also cover artists without a Wikipedia article.
pub async fn portrait(http: &reqwest::Client, name: &str) -> Result<Option<PathBuf>> {
    let provider = crate::providers::deezer::Deezer::new(http.clone());
    let Some(url) = provider.artist_picture(name).await? else { return Ok(None) };
    fetch_photo_url(http, &url, None).await.map(Some)
}

/// Public catalog profile picture pair (low + high, or low-only under Data Saver).
pub async fn portrait_pair(http: &reqwest::Client, name: &str) -> Result<ArtistPhotoPair> {
    let provider = crate::providers::deezer::Deezer::new(http.clone());
    let Some(url) = provider.artist_picture(name).await? else {
        return Ok(ArtistPhotoPair::default());
    };
    Ok(fetch_photo_pair(http, &url, None, None).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn musical_descriptions() {
        assert!(is_musical("British rock band"));
        assert!(is_musical("российский рэп-исполнитель"));
        assert!(is_musical("deutscher Rapper"));
        assert!(!is_musical("Argentine footballer"));
        assert!(!is_musical("city in Germany"));
    }

    #[test]
    fn title_matching() {
        assert!(names_match("Muse", "Muse (band)"));
        assert!(names_match("The Chemical Brothers", "The Chemical Brothers"));
        assert!(!names_match("Muse", "Museum of Modern Art"));
    }

    #[test]
    fn disk_cache_roundtrip() {
        let info = ArtistInfo {
            about: "Daft Punk was a French electronic duo.".into(),
            url: "https://en.wikipedia.org/wiki/Daft_Punk".into(),
            image: None,
            image_low: None,
            banner: None,
            banner_low: None,
        };
        save_disk_cache("Daft Punk", "en", &info);
        let loaded = load_disk_cache("Daft Punk", "en");
        assert_eq!(loaded, Some(info));
    }
}

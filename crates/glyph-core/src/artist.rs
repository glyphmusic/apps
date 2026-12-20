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
    MediumPhoto,
    MediumBanner,
    High,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtistPhotoPair {
    pub low: Option<PathBuf>,
    pub medium: Option<PathBuf>,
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
    /// Medium-resolution cached photo (~512 px) loaded between low and high.
    #[serde(default)]
    pub image_medium: Option<PathBuf>,
    /// High-resolution banner image, if available (omitted under Data Saver).
    #[serde(default)]
    pub banner: Option<PathBuf>,
    /// Fast low-resolution cached banner for immediate preview & Data Saver.
    #[serde(default)]
    pub banner_low: Option<PathBuf>,
    /// Medium-resolution cached banner (~1060 px) loaded between low and high.
    #[serde(default)]
    pub banner_medium: Option<PathBuf>,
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

fn device_offline() -> bool {
    crate::connectivity::platform_online() == Some(false) || crate::outage::current().is_some()
}

fn load_disk_cache(name: &str, lang: &str) -> Option<ArtistInfo> {
    purge_saved_placeholders();
    let path = disk_cache_path(name, lang);
    let data = std::fs::read(&path).ok()?;
    let mut entry: DiskCacheEntry = serde_json::from_slice(&data).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let has_any_art = entry.info.image.is_some()
        || entry.info.image_medium.is_some()
        || entry.info.image_low.is_some()
        || entry.info.banner.is_some()
        || entry.info.banner_medium.is_some()
        || entry.info.banner_low.is_some();
    let max_age = if has_any_art { 7 * 86_400 } else { 6 * 3_600 };
    if !device_offline() && now.saturating_sub(entry.cached_at_s) > max_age {
        return None;
    }
    // Clear any individually evicted cached files instead of discarding the
    // entire artist record (so offline views still show surviving tiers).
    for p in [
        &mut entry.info.image,
        &mut entry.info.image_medium,
        &mut entry.info.image_low,
        &mut entry.info.banner,
        &mut entry.info.banner_medium,
        &mut entry.info.banner_low,
    ] {
        if p.as_ref().is_some_and(|img| !img.is_file()) {
            *p = None;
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
    pub photo_medium: Option<String>,
    pub banner: Option<String>,
    pub banner_low: Option<String>,
    pub banner_medium: Option<String>,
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
        image_medium: None,
        banner: None,
        banner_low,
        banner_medium: None,
    }
}

/// Intermediate medium-quality pass (~512 px photo / ~1060 px banner) emitted
/// between low and high. Skipped when Data Saver is enabled.
pub async fn resolve_server_info_medium(
    http: &reqwest::Client,
    sa: &ServerArtistInfo,
    server: Option<&crate::server_client::ServerClient>,
) -> ArtistInfo {
    if crate::cover::data_saver() {
        return resolve_server_info_low(http, sa, server).await;
    }
    let want_photo_med = trim_non_empty(&sa.photo_medium)
        .map(str::to_string)
        .or_else(|| trim_non_empty(&sa.photo).map(glyph_protocol::images::medium_quality_url));
    let want_banner_med = trim_non_empty(&sa.banner_medium)
        .map(str::to_string)
        .or_else(|| trim_non_empty(&sa.banner).map(glyph_protocol::images::medium_banner_url));
    let same_url = want_photo_med.is_some() && want_photo_med == want_banner_med;

    let photo_fut = async {
        match want_photo_med.as_deref() {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::MediumPhoto).await.ok(),
            None => None,
        }
    };
    let banner_fut = async {
        if same_url {
            return None;
        }
        match want_banner_med.as_deref() {
            Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::MediumBanner).await.ok(),
            None => None,
        }
    };
    let (photo_med, raw_banner_med) = tokio::join!(photo_fut, banner_fut);
    let banner_med = if same_url {
        photo_med.clone()
    } else {
        raw_banner_med.or_else(|| photo_med.clone())
    };
    ArtistInfo {
        about: sa.bio.clone().unwrap_or_default(),
        url: sa.url.clone().unwrap_or_default(),
        image: None,
        image_low: None,
        image_medium: photo_med,
        banner: None,
        banner_low: None,
        banner_medium: banner_med,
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

    let (photo, raw_banner, photo_low, raw_banner_low) = tokio::join!(
        photo_fut,
        banner_fut,
        photo_low_fut,
        banner_low_fut
    );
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
        image_medium: None,
        banner,
        banner_low,
        banner_medium: None,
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
        // Artwork can be cached before the server has finished enriching an
        // artist. Keep the artwork, but accept a newly available biography or
        // source URL instead of returning the metadata-poor cached entry.
        if let Some(server_info) = server_info.as_ref() {
            if cached.about.trim().is_empty() {
                if let Some(bio) = server_info.bio.as_deref().map(str::trim).filter(|bio| !bio.is_empty()) {
                    cached.about = bio.to_string();
                }
            }
            if cached.url.trim().is_empty() {
                if let Some(url) = server_info.url.as_deref().map(str::trim).filter(|url| !url.is_empty()) {
                    cached.url = url.to_string();
                }
            }
        }
        if data_saver {
            // Under Data Saver, reuse any locally cached artwork (including
            // high-res files already on disk, costing 0 network bytes).
            let has_any = cached.image.is_some()
                || cached.image_low.is_some()
                || cached.banner.is_some()
                || cached.banner_low.is_some()
                || !cached.about.is_empty();
            if has_any {
                return Ok(Some(cached));
            }
        } else if device_offline() {
            if cached.image.is_some() || cached.image_medium.is_some() || cached.image_low.is_some()
                || cached.banner.is_some() || cached.banner_medium.is_some() || cached.banner_low.is_some()
                || !cached.about.is_empty()
            {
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
            let missing_bio = cached.about.trim().is_empty()
                && server_info.as_ref().and_then(|s| s.bio.as_deref()).is_some_and(|bio| !bio.trim().is_empty());
            if !missing_expected_photo && !missing_expected_banner && !missing_bio {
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
                        photo_medium: sa.photo_medium,
                        banner: sa.banner,
                        banner_low: sa.banner_low,
                        banner_medium: sa.banner_medium,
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
        let image_medium = if data_saver {
            None
        } else {
            match low_src {
                Some(u) => fetch_image_with_quality(http, u, server, ArtistImageQuality::MediumPhoto).await.ok(),
                None => None,
            }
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
        let banner_medium = image_medium.clone();
        let banner_low = image_low.clone();
        return Ok(Some(ArtistInfo {
            about,
            url: page,
            image,
            image_low,
            image_medium,
            banner,
            banner_low,
            banner_medium,
        }));
    }
    Ok(None)
}

/// Downloads an artist image into the cache at the requested quality tier:
/// - `LowPhoto`: max 200 px, WebP q=70
/// - `LowBanner`: max 480 px, WebP q=70
/// - `MediumPhoto`: max 512 px, WebP q=78
/// - `MediumBanner`: max 1060 px, WebP q=78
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
        ArtistImageQuality::MediumPhoto => glyph_protocol::images::medium_quality_url(url),
        ArtistImageQuality::MediumBanner => glyph_protocol::images::medium_banner_url(url),
        ArtistImageQuality::High => glyph_protocol::images::high_quality_url(url),
    };
    let (prefix, max_px, webp_q) = match quality {
        ArtistImageQuality::LowPhoto => ("validated-v4-low", 200u32, 70.0f32),
        ArtistImageQuality::LowBanner => ("validated-v4-low-ban", 480u32, 70.0f32),
        ArtistImageQuality::MediumPhoto => ("validated-v4-med", 512u32, 78.0f32),
        ArtistImageQuality::MediumBanner => ("validated-v4-med-ban", 1060u32, 78.0f32),
        ArtistImageQuality::High => ("validated-v4-high", 1920u32, 85.0f32),
    };
    let resolved = server.map(|s| s.upstream_url(&target_raw)).unwrap_or_else(|| target_raw.clone());
    let path = dir.join(format!("{prefix}-{}.webp", paths::hash_hex(&resolved)));
    if path.is_file() {
        return Ok(path);
    }
    let mut attempts: Vec<(String, bool)> = vec![(resolved.clone(), server.is_some())];
    if target_raw != url {
        let orig = server.map(|s| s.upstream_url(url)).unwrap_or_else(|| url.to_string());
        if !attempts.iter().any(|(u, _)| u == &orig) {
            attempts.push((orig, server.is_some()));
        }
    }
    if server.is_some() {
        // Fall back to direct HTTPS when the server proxy denies a newly-added CDN host
        // (e.g. lh3.googleusercontent.com / mzstatic.com on an older server) or rate-limits.
        if target_raw.starts_with("https://") && !attempts.iter().any(|(u, _)| u == &target_raw) {
            attempts.push((target_raw.clone(), false));
        }
        if url.starts_with("https://") && !attempts.iter().any(|(u, _)| u == url) {
            attempts.push((url.to_string(), false));
        }
    }
    let mut last_err = None;
    let mut img_opt = None;
    for (cand, use_srv) in attempts {
        match crate::cover::download_image(http, &cand, if use_srv { server } else { None }).await {
            Ok(img) => {
                img_opt = Some(img);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let img = match img_opt {
        Some(img) => img,
        None => return Err(last_err.unwrap_or_else(|| anyhow::anyhow!("artist image unavailable"))),
    };
    if is_blank_placeholder(&img) {
        anyhow::bail!("artist image is a blank placeholder");
    }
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

/// True for a "no picture" template instead of a real artist picture:
/// Deezer's grey person outline, YouTube's one-letter avatar (one flat colour
/// with a single white letter) or a picture of one flat colour.
pub fn is_blank_placeholder(img: &image::DynamicImage) -> bool {
    let small = img.resize_exact(32, 32, image::imageops::FilterType::Triangle).to_rgb8();
    is_deezer_blank(&small) || is_letter_or_flat(&small)
}

/// YouTube's default avatar: the corners and most of the picture share one
/// colour, and everything else is that colour blended towards white (the letter).
fn is_letter_or_flat(small: &image::RgbImage) -> bool {
    let bg = small.get_pixel(0, 0).0;
    let near = |p: [u8; 3], q: [u8; 3], d: u8| p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= d);
    let corners = [(31, 0), (0, 31), (31, 31)];
    if !corners.iter().all(|&(x, y)| near(small.get_pixel(x, y).0, bg, 12)) {
        return false;
    }
    let total = small.pixels().len();
    let flat = small.pixels().filter(|p| near(p.0, bg, 14)).count();
    if flat * 100 >= total * 98 {
        return true;
    }
    // The letter avatars sit on a coloured background; white logos on black
    // or grey are real pictures.
    let bg_colour = bg.iter().max().unwrap_or(&0) - bg.iter().min().unwrap_or(&0);
    let bg_light = bg.iter().map(|c| u16::from(*c)).sum::<u16>() / 3;
    if bg_colour < 22 || bg_light < 45 || flat * 100 < total * 75 {
        return false;
    }
    // Every other pixel must lie between the background and white.
    small.pixels().filter(|p| !near(p.0, bg, 14)).all(|p| {
        let mut ts = Vec::with_capacity(3);
        for k in 0..3 {
            let room = 255 - i16::from(bg[k]);
            let step = i16::from(p.0[k]) - i16::from(bg[k]);
            if room < 24 {
                if step.abs() > 20 {
                    return false;
                }
            } else {
                ts.push(f32::from(step) / f32::from(room));
            }
        }
        let (lo, hi) = ts.iter().fold((f32::MAX, f32::MIN), |(l, h), t| (l.min(*t), h.max(*t)));
        ts.is_empty() || (lo > -0.12 && hi < 1.12 && hi - lo < 0.18)
    })
}

/// Deezer's empty artist picture: a grey person outline on a pale grey-lilac
/// background, with no real colour anywhere.
fn is_deezer_blank(small: &image::RgbImage) -> bool {
    let near_bg = |p: &image::Rgb<u8>| {
        let [r, g, b] = p.0;
        r.abs_diff(234) <= 10 && g.abs_diff(231) <= 10 && b.abs_diff(238) <= 10
    };
    let corners = [(0, 0), (31, 0), (0, 31), (31, 31)];
    if !corners.iter().all(|&(x, y)| near_bg(small.get_pixel(x, y))) {
        return false;
    }
    small.pixels().all(|p| {
        let [r, g, b] = p.0;
        let grey = r.max(g).max(b) - r.min(g).min(b) <= 16;
        let light = (180..=245).contains(&((u16::from(r) + u16::from(g) + u16::from(b)) / 3));
        grey && light
    })
}

/// Deletes artist pictures saved before the placeholder check existed, once
/// per app run, in the background.
fn purge_saved_placeholders() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| {
            let Ok(dir) = std::fs::read_dir(paths::cache_dir().join("artists")) else { return };
            for entry in dir.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|e| e != "webp") {
                    continue;
                }
                if image::open(&path).is_ok_and(|img| is_blank_placeholder(&img)) {
                    let _ = std::fs::remove_file(&path);
                }
            }
        });
    });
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

/// Returns the disk cache path if already downloaded, without touching the network.
fn cached_image_path(
    url: &str,
    server: Option<&crate::server_client::ServerClient>,
    quality: ArtistImageQuality,
) -> PathBuf {
    let dir = paths::cache_dir().join("artists");
    let target_raw = match quality {
        ArtistImageQuality::LowPhoto => glyph_protocol::images::low_quality_url(url),
        ArtistImageQuality::LowBanner => glyph_protocol::images::low_banner_url(url),
        ArtistImageQuality::MediumPhoto => glyph_protocol::images::medium_quality_url(url),
        ArtistImageQuality::MediumBanner => glyph_protocol::images::medium_banner_url(url),
        ArtistImageQuality::High => glyph_protocol::images::high_quality_url(url),
    };
    let prefix = match quality {
        ArtistImageQuality::LowPhoto => "validated-v4-low",
        ArtistImageQuality::LowBanner => "validated-v4-low-ban",
        ArtistImageQuality::MediumPhoto => "validated-v4-med",
        ArtistImageQuality::MediumBanner => "validated-v4-med-ban",
        ArtistImageQuality::High => "validated-v4-high",
    };
    let resolved = server.map(|s| s.upstream_url(&target_raw)).unwrap_or(target_raw);
    dir.join(format!("{prefix}-{}.webp", paths::hash_hex(&resolved)))
}

/// Downloads low + high artist portrait variants for the local disk cache.
/// Under Data Saver, only `low` is downloaded from the network, while any
/// already-cached local `high` file is still returned immediately (0 bytes).
pub async fn fetch_photo_pair(
    http: &reqwest::Client,
    high_url: &str,
    low_url: Option<&str>,
    _medium_url: Option<&str>,
    server: Option<&crate::server_client::ServerClient>,
) -> ArtistPhotoPair {
    let low_src = low_url.filter(|s| !s.trim().is_empty()).unwrap_or(high_url);
    let cached_high = cached_image_path(high_url, server, ArtistImageQuality::High);
    if crate::cover::data_saver() {
        if cached_high.is_file() {
            let cached_low = cached_image_path(low_src, server, ArtistImageQuality::LowPhoto);
            return ArtistPhotoPair {
                low: cached_low.is_file().then_some(cached_low).or_else(|| Some(cached_high.clone())),
                medium: None,
                high: Some(cached_high),
            };
        }
        let low = fetch_image_with_quality(http, low_src, server, ArtistImageQuality::LowPhoto).await.ok();
        return ArtistPhotoPair { low, medium: None, high: None };
    }
    let (low, high) = tokio::join!(
        fetch_image_with_quality(http, low_src, server, ArtistImageQuality::LowPhoto),
        fetch_image_with_quality(http, high_url, server, ArtistImageQuality::High),
    );
    ArtistPhotoPair { low: low.ok(), medium: None, high: high.ok() }
}

/// Public catalog profile pictures also cover artists without a Wikipedia article.
pub async fn portrait(http: &reqwest::Client, name: &str) -> Result<Option<PathBuf>> {
    let provider = crate::providers::deezer::Deezer::new(http.clone());
    let Some(url) = provider.artist_picture(name).await? else { return Ok(None) };
    fetch_photo_url(http, &url, None).await.map(Some)
}

/// Public catalog profile picture variants (low + medium + high, or low-only under Data Saver).
pub async fn portrait_pair(http: &reqwest::Client, name: &str) -> Result<ArtistPhotoPair> {
    let provider = crate::providers::deezer::Deezer::new(http.clone());
    let Some(url) = provider.artist_picture(name).await? else {
        return Ok(ArtistPhotoPair::default());
    };
    Ok(fetch_photo_pair(http, &url, None, None, None).await)
}

/// Last-resort artist artwork when every real portrait source returned nothing:
/// checks Deezer's non-blank picture / top-track cover, then keyless Apple Music / iTunes.
pub async fn fallback_cover_pair(http: &reqwest::Client, name: &str) -> ArtistPhotoPair {
    let dz = crate::providers::deezer::Deezer::new(http.clone());
    for url in dz.artist_cover_candidates(name).await.unwrap_or_default() {
        let pair = fetch_photo_pair(http, &url, None, None, None).await;
        if pair.low.is_some() || pair.medium.is_some() || pair.high.is_some() {
            return pair;
        }
    }
    if let Some(url) = itunes_artist_cover(http, name).await {
        return fetch_photo_pair(http, &url, None, None, None).await;
    }
    ArtistPhotoPair::default()
}

async fn itunes_artist_cover(http: &reqwest::Client, name: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Resp {
        #[serde(default)]
        results: Vec<Item>,
    }
    #[derive(serde::Deserialize)]
    struct Item {
        #[serde(rename = "artistName", default)]
        artist_name: String,
        #[serde(rename = "artworkUrl100")]
        artwork_url_100: Option<String>,
    }
    let want = crate::dedupe::normalize_artist(name);
    if want.is_empty() {
        return None;
    }
    let url = reqwest::Url::parse_with_params(
        "https://itunes.apple.com/search",
        &[("term", name.trim()), ("media", "music"), ("entity", "song"), ("limit", "8")],
    )
    .ok()?;
    let resp: Resp = http
        .get(url)
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    resp.results
        .into_iter()
        .find(|i| {
            crate::dedupe::normalize_artist(&i.artist_name) == want
                && i.artwork_url_100.as_deref().is_some_and(|u| u.starts_with("https://"))
        })
        .and_then(|i| i.artwork_url_100)
        .map(|u| glyph_protocol::images::high_quality_url(&u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn musical_descriptions_and_title_matching() {
        assert!(is_musical("British rock band"));
        assert!(is_musical("российский рэп-исполнитель"));
        assert!(is_musical("deutscher Rapper"));
        assert!(!is_musical("Argentine footballer"));
        assert!(!is_musical("city in Germany"));

        assert!(names_match("Muse", "Muse (band)"));
        assert!(names_match("The Chemical Brothers", "The Chemical Brothers"));
        assert!(!names_match("Muse", "Museum of Modern Art"));
    }

    #[test]
    fn spots_blank_placeholders_and_avatars() {
        let mut blank = image::RgbImage::from_pixel(200, 200, image::Rgb([234, 231, 238]));
        for x in 70..130 {
            for y in 50..60 {
                blank.put_pixel(x, y, image::Rgb([196, 194, 199]));
            }
        }
        assert!(is_blank_placeholder(&image::DynamicImage::ImageRgb8(blank.clone())));
        let mut photo = blank;
        for x in 60..140 {
            for y in 80..160 {
                photo.put_pixel(x, y, image::Rgb([180, 60, 40]));
            }
        }
        assert!(!is_blank_placeholder(&image::DynamicImage::ImageRgb8(photo)));
        let mut logo = image::RgbImage::from_pixel(50, 50, image::Rgb([24, 24, 24]));
        for x in 10..40 {
            for y in 20..30 {
                logo.put_pixel(x, y, image::Rgb([255, 255, 255]));
            }
        }
        assert!(!is_blank_placeholder(&image::DynamicImage::ImageRgb8(logo)));

        let mut letter = image::RgbImage::from_pixel(88, 88, image::Rgb([92, 107, 192]));
        for x in 38..50 {
            for y in 24..64 {
                letter.put_pixel(x, y, image::Rgb([255, 255, 255]));
            }
        }
        assert!(is_blank_placeholder(&image::DynamicImage::ImageRgb8(letter)));
        let flat = image::RgbImage::from_pixel(64, 64, image::Rgb([176, 104, 64]));
        assert!(is_blank_placeholder(&image::DynamicImage::ImageRgb8(flat)));
    }
}

//! The picture of an imported list (playlist, album, artist), so the playlist
//! in Glyph looks like the original. Best effort: a list without one keeps
//! the cover Glyph makes of its songs.

use super::{keyless, links, parse_url, RemoteSource as R};
use anyhow::{anyhow, Result};
use image::imageops::FilterType;

/// Side of the saved picture, like the one a person picks.
const SIZE: u32 = 512;

/// Pictures the services make themselves: Spotify's four-cover mosaic and the
/// first video of a YouTube list. Glyph draws its own from the songs, and that
/// one follows later changes.
fn is_automatic(url: &str) -> bool {
    url.contains("//mosaic.scdn.co/") || url.contains("ytimg.com/vi")
}

/// Spotify names its 300 px pictures: the same ones in 640 px (editorial
/// playlists and albums).
fn large(url: &str) -> String {
    url.replace("/ab67706f00000002", "/ab67706f00000003").replace("/ab67616d00001e02", "/ab67616d0000b273")
}

/// `og:image` addresses of a page, in order.
fn og_images(html: &str) -> Vec<String> {
    html.split(r#"property="og:image" content=""#).skip(1).filter_map(|s| s.split('"').next()).map(|u| u.replace("&amp;", "&")).collect()
}

/// Apple only names a wide card picture: the same one as a square.
fn apple_square(url: &str) -> Option<String> {
    let (base, _) = url.split_once('?').map_or(url, |x| x.0).rsplit_once('/')?;
    base.contains(".mzstatic.com/image/thumb/").then(|| format!("{base}/600x600cc.jpg"))
}

/// Address of the picture behind a list link.
async fn find(http: &reqwest::Client, link: &str) -> Option<String> {
    let src = parse_url(link)?;
    let peek = |url: String| {
        let src = src.clone();
        async move { keyless::peek_link_meta(http, &url, &src).await?.1 }
    };
    match &src {
        R::SpotifyPlaylist(id) => peek(format!("https://open.spotify.com/playlist/{id}")).await,
        R::SpotifyAlbum(id) => peek(format!("https://open.spotify.com/album/{id}")).await,
        R::SpotifyArtist(id) => peek(format!("https://open.spotify.com/artist/{id}")).await,
        R::DeezerPlaylist(_) | R::DeezerAlbum(_) => peek(link.to_string()).await,
        // Only the page tells an own picture from the first video.
        R::YouTubePlaylist(id) => og_images(&links::fetch_page(http, &format!("https://www.youtube.com/playlist?list={id}")).await.ok()?).pop(),
        R::SoundCloud(url) => {
            let v: serde_json::Value =
                http.get("https://soundcloud.com/oembed").query(&[("format", "json"), ("url", url)]).send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
            v["thumbnail_url"].as_str().map(str::to_string)
        }
        R::AppleMusic(url) => apple_square(og_images(&links::fetch_page(http, url).await.ok()?).first()?),
        R::Bandcamp(url) => og_images(&links::fetch_page(http, url).await.ok()?).into_iter().next(),
        _ => None,
    }
}

/// The picture of a list as a square WebP. `known`: its address when the
/// service already named it; else it is looked up behind `link`.
pub async fn fetch(http: &reqwest::Client, known: Option<&str>, link: Option<&str>) -> Result<Vec<u8>> {
    let url = match (known, link) {
        (Some(u), _) => Some(u.to_string()),
        (None, Some(l)) => find(http, l).await,
        (None, None) => None,
    };
    let url = url.filter(|u| u.starts_with("https://") && !is_automatic(u)).ok_or_else(|| anyhow!("the list has no picture of its own"))?;
    let big = large(&url);
    let img = match crate::cover::download_image(http, &big, None).await {
        Err(_) if big != url => crate::cover::download_image(http, &url, None).await?,
        r => r?,
    };
    tokio::task::spawn_blocking(move || {
        let side = img.width().min(img.height());
        let img = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
        let img = if side > SIZE { img.resize_exact(SIZE, SIZE, FilterType::Lanczos3) } else { img };
        crate::profile_images::encode_webp(&img, 82.0)
    })
    .await?
}

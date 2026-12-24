//! Public short videos. Only follow links within the selected service, with
//! a fresh anonymous session. Login walls and missing media are not matches.
use anyhow::{ensure, Context, Result};
use reqwest::Url;
use std::{io::Write, time::Duration};
use tempfile::NamedTempFile;

fn allowed(url: &Url, domains: &[&str]) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.domain().is_some_and(|host| {
            domains.iter().any(|d| {
                host == *d
                    || host
                        .strip_suffix(d)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            })
        })
}

/// The services [`fetch`] knows.
pub fn supported(url: &Url) -> bool {
    allowed(url, &["tiktok.com", "instagram.com"])
}

fn media_url(html: &str, tiktok: bool) -> Option<String> {
    if tiktok {
        let (_, script) = html.split_once("id=\"__UNIVERSAL_DATA_FOR_REHYDRATION__\"")?;
        let body = script.split_once('>')?.1.split_once("</script>")?.0;
        let data: serde_json::Value = serde_json::from_str(body).ok()?;
        return data
            .pointer("/__DEFAULT_SCOPE__/webapp.video-detail/itemInfo/itemStruct/video/playAddr")?
            .as_str()
            .map(String::from);
    }
    for tag in html
        .split("<meta ")
        .skip(1)
        .filter_map(|s| s.split_once('>').map(|v| v.0))
    {
        if tag.contains("property=\"og:video\"") || tag.contains("property=\"og:video:secure_url\"")
        {
            let value = tag.split_once("content=\"")?.1.split_once('"')?.0;
            return Some(glyph_core::provider::unescape_html(value));
        }
    }
    glyph_core::import::links::json_ld_blocks(html)
        .iter()
        .find_map(|v| v["contentUrl"].as_str().map(String::from))
}

pub async fn fetch(mut url: Url, cancelled: impl Fn() -> bool) -> Result<NamedTempFile> {
    let tiktok = allowed(&url, &["tiktok.com"]);
    let domains: &[&str] = if tiktok {
        ensure!(matches!(
            url.domain(),
            Some(
                "www.tiktok.com"
                    | "tiktok.com"
                    | "vm.tiktok.com"
                    | "vt.tiktok.com"
                    | "m.tiktok.com"
            )
        ));
        &[
            "tiktok.com",
            "tiktokcdn.com",
            "tiktokcdn-eu.com",
            "tiktokcdn-us.com",
        ]
    } else {
        ensure!(allowed(&url, &["instagram.com"]));
        ensure!(matches!(
            url.domain(),
            Some("www.instagram.com" | "instagram.com")
        ));
        ensure!(matches!(
            url.path_segments().and_then(|mut s| s.next()),
            Some("reel" | "reels" | "p" | "tv")
        ));
        &["instagram.com", "cdninstagram.com", "fbcdn.net"]
    };
    url.set_fragment(None);
    url.set_query(None);
    let http = reqwest::Client::builder()
        .cookie_store(true)
        .user_agent(concat!("Glyph/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() < 5 && allowed(attempt.url(), domains) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()?;
    let mut page = http.get(url).send().await?.error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = page.chunk().await? {
        ensure!(!cancelled() && body.len() + chunk.len() <= 5_000_000);
        body.extend_from_slice(&chunk);
    }
    let link = media_url(std::str::from_utf8(&body)?, tiktok).context("no public video")?;
    let video = Url::parse(&link)?;
    ensure!(allowed(&video, domains) && !cancelled());
    let mut stream = http
        .get(video)
        .header("Referer", page.url().as_str())
        .send()
        .await?
        .error_for_status()?;
    ensure!(stream.status().is_success());
    let mut file = super::temp_file()?;
    let mut size = 0;
    while let Some(chunk) = stream.chunk().await? {
        size += chunk.len();
        ensure!(!cancelled() && size <= 256 * 1024 * 1024);
        file.write_all(&chunk)?;
    }
    Ok(file)
}

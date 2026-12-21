//! YouTube on this computer through the optional r-dlp helper for the audio
//! URL, and YouTube's own search endpoint for finding a song's video.
//!
//! r-dlp skips what makes yt-dlp slow for a music player (a Python start-up
//! per call, a JS runtime, generic extractors). yt-dlp stays the fallback when
//! it is installed and r-dlp cannot resolve a video.

use crate::provider::{Candidate, ProviderError};
use crate::ytdlp::LocalAudio;
use anyhow::{anyhow, bail, Context, Result};
use futures::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Keep the warmed connection on the same runtime that plays the next song.
pub fn warm_up(bin: Option<&Path>) {
    let Some(bin) = bin else { return };
    let bin = bin.to_path_buf();
    let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
    runtime.spawn(async move {
        let started = Instant::now();
        match run(&bin, &["--help"]).await {
            Ok(_) => tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, "r-dlp is ready"),
            Err(e) => tracing::debug!("r-dlp warmup failed: {e:#}"),
        }
    });
}

/// Direct audio URL of a video through r-dlp.
pub async fn resolve(bin: &Path, video_id: &str) -> Result<LocalAudio> {
    resolve_with(bin, video_id, false).await
}

/// The video's multichannel (5.1 / 7.1) stream; `ProviderError::Unsupported`
/// when it has only stereo.
pub async fn resolve_surround(bin: &Path, video_id: &str) -> Result<LocalAudio> {
    resolve_with(bin, video_id, true).await
}

#[derive(Debug, Deserialize)]
struct RdlpAudio {
    id: String,
    title: String,
    url: String,
    #[serde(default)]
    mime_type: String,
    #[serde(default)]
    channels: u32,
    duration_seconds: Option<f64>,
    #[serde(default)]
    user_agent: String,
}

async fn resolve_with(bin: &Path, video_id: &str, surround: bool) -> Result<LocalAudio> {
    if !crate::ytdlp::valid_video_id(video_id) {
        bail!(ProviderError::NotFound);
    }
    let started = Instant::now();
    let mut args = Vec::with_capacity(2);
    if surround { args.push("--surround"); }
    args.push(video_id);
    let out = run(bin, &args).await.map_err(|e| {
        if surround && e.to_string().to_lowercase().contains("surround") {
            ProviderError::Unsupported.into()
        } else { e }
    })?;
    let audio: RdlpAudio = serde_json::from_slice(&out).context("r-dlp output is not JSON")?;
    if audio.id != video_id || !audio.url.starts_with("https://") {
        bail!("r-dlp returned an unexpected stream");
    }
    tracing::info!(video_id, surround, elapsed_ms = started.elapsed().as_millis() as u64, "r-dlp resolved");
    let now = crate::paths::now_unix();
    Ok(LocalAudio {
        expires: crate::ytdlp::url_expiry(&audio.url).unwrap_or(now + 3600),
        video_id: audio.id,
        mime: Some(if audio.mime_type.contains("webm") { "audio/webm" } else { "audio/mp4" }.to_string()),
        url: audio.url,
        duration_ms: audio.duration_seconds.and_then(crate::provider::secs_to_ms),
        title: audio.title,
        channel: String::new(),
        headers: vec![("User-Agent".into(), if audio.user_agent.is_empty() {
            if surround { RDLP_SURROUND_USER_AGENT } else { RDLP_USER_AGENT }
        } else { audio.user_agent.as_str() }.into())],
        channels: audio.channels.clamp(1, 16) as u8,
    })
}

fn command(bin: &Path) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(bin);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

async fn run(bin: &Path, args: &[&str]) -> Result<Vec<u8>> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _permit = SLOTS.acquire().await.map_err(|_| anyhow!("r-dlp scheduler stopped"))?;
    let child = command(bin).args(args).spawn().with_context(|| format!("cannot start {}", bin.display()))?;
    let out = tokio::time::timeout(Duration::from_secs(20), child.wait_with_output())
        .await.map_err(|_| ProviderError::Timeout)??;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let lower = msg.to_lowercase();
        if lower.contains("unavailable") || lower.contains("private") || lower.contains("removed") {
            return Err(ProviderError::NotFound.into());
        }
        if lower.contains("surround") || lower.contains("direct audio") {
            return Err(ProviderError::Unsupported.into());
        }
        return Err(ProviderError::Other(format!("r-dlp: {}", if msg.is_empty() { "process failed" } else { &msg })).into());
    }
    Ok(out.stdout)
}

// ------------------------------------------------------------ status/install

const RDLP_REPO: &str = "glyphmusic/r-dlp";
const RDLP_RELEASE_BASE: &str = "https://github.com/glyphmusic/r-dlp/releases/download";
const RDLP_MAX_BINARY_BYTES: u64 = 150 * 1024 * 1024;
const RDLP_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const RDLP_SURROUND_USER_AGENT: &str = "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RdlpStatus {
    pub latest_version: Option<String>,
    pub update_available: Option<bool>,
    pub update_error: Option<String>,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub managed: bool,
    pub can_install: bool,
}

fn exe_name(base: &str) -> String {
    if cfg!(windows) { format!("{base}.exe") } else { base.to_string() }
}

pub fn managed_path() -> Option<PathBuf> {
    let path = crate::paths::data_dir().join("bin").join(exe_name("r-dlp"));
    path.is_file().then_some(path)
}

pub fn locate(configured: Option<&str>) -> Option<PathBuf> {
    if let Some(raw) = configured.map(str::trim).filter(|p| !p.is_empty()) {
        let path = PathBuf::from(raw);
        if path.is_file() { return Some(path); }
        tracing::warn!("rdlp_path {} does not exist, looking elsewhere", path.display());
    }
    let file = exe_name("r-dlp");
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
        .or_else(managed_path)
}

pub async fn version(bin: &Path) -> Option<String> {
    let out = tokio::time::timeout(Duration::from_secs(60), command(bin).arg("--version").output()).await.ok()?.ok()?;
    let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !value.is_empty()).then_some(value)
}

fn release_asset_for(version: &str) -> Option<String> {
    let target = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        _ => return None,
    };
    let extension = if cfg!(windows) { "zip" } else { "tar.gz" };
    Some(format!("r-dlp-{version}-{target}.{extension}"))
}

pub fn release_asset() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") | ("macos", "x86_64") | ("macos", "aarch64")
        | ("linux", "x86_64") | ("linux", "aarch64") => Some("supported"),
        _ => None,
    }
}

fn release_version(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.trim().trim_start_matches('v').split('.');
    Some([parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?])
}

#[derive(Deserialize)]
struct LatestRelease { tag_name: String }

async fn latest_version(http: &reqwest::Client) -> Result<String> {
    let release: LatestRelease = http
        .get(format!("https://api.github.com/repos/{RDLP_REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(8))
        .send().await?.error_for_status()?.json().await?;
    let version = release.tag_name.trim_start_matches('v').to_string();
    release_version(&version).ok_or_else(|| anyhow!("invalid r-dlp release version"))?;
    Ok(version)
}

pub async fn status(configured: Option<&str>) -> RdlpStatus {
    let path = locate(configured);
    let version = match &path { Some(path) => version(path).await, None => None };
    RdlpStatus {
        latest_version: None,
        update_available: None,
        update_error: None,
        managed: path.is_some() && path == managed_path(),
        path,
        version,
        can_install: release_asset().is_some(),
    }
}

pub async fn status_with_updates(configured: Option<&str>, http: &reqwest::Client) -> RdlpStatus {
    let (mut status, latest) = tokio::join!(status(configured), latest_version(http));
    match latest {
        Ok(latest) => {
            status.update_available = status.version.as_deref().and_then(release_version).zip(release_version(&latest)).map(|(old, new)| old < new);
            status.latest_version = Some(latest);
        }
        Err(_) => status.update_error = Some("release check unavailable".into()),
    }
    status
}

fn extract_binary(archive: &Path, dest: &Path) -> Result<()> {
    let name = exe_name("r-dlp");
    let tmp = dest.with_extension("part");
    let _ = std::fs::remove_file(&tmp);
    let is_zip = archive.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains(".zip"));
    if is_zip {
        let file = std::fs::File::open(archive)?;
        let mut zip = zip::ZipArchive::new(file)?;
        let index = (0..zip.len()).find(|&i| zip.by_index(i).ok().is_some_and(|e| !e.is_dir() && e.name().ok().and_then(|n| n.rsplit('/').next().map(str::to_string)).as_deref() == Some(name.as_str())))
            .ok_or_else(|| anyhow!("the r-dlp archive contains no executable"))?;
        let mut input = zip.by_index(index)?;
        let mut output = std::fs::File::create(&tmp)?;
        std::io::copy(&mut input, &mut output)?;
    } else {
        let file = std::fs::File::open(archive)?;
        let decoder = flate2::read::GzDecoder::new(file);
        let mut tar = tar::Archive::new(decoder);
        let mut found = false;
        for item in tar.entries()? {
            let mut item = item?;
            if item.header().entry_type().is_file() && item.path()?.file_name().and_then(|n| n.to_str()) == Some(name.as_str()) {
                let mut output = std::fs::File::create(&tmp)?;
                std::io::copy(&mut item, &mut output)?;
                found = true;
                break;
            }
        }
        if !found { return Err(anyhow!("the r-dlp archive contains no executable")); }
    }
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(tmp, dest)?;
    Ok(())
}

pub async fn install(http: &reqwest::Client) -> Result<String> {
    let wanted_version = latest_version(http).await?;
    let asset = release_asset_for(&wanted_version).ok_or_else(|| anyhow!("no official r-dlp build for this system"))?;
    let base = format!("{RDLP_RELEASE_BASE}/v{wanted_version}");
    let sums = http.get(format!("{base}/SHA256SUMS.txt")).timeout(Duration::from_secs(60)).send().await?.error_for_status()?.text().await?;
    let signature = http.get(format!("{base}/SHA256SUMS.txt.minisig")).timeout(Duration::from_secs(60)).send().await?.error_for_status()?.text().await?;
    glyph_protocol::release::verify_checksums(sums.as_bytes(), &signature, RDLP_REPO, &format!("v{wanted_version}"))
        .map_err(|e| anyhow!("{e}; r-dlp install refused"))?;
    let expected = glyph_protocol::checksum_for_asset(&sums, &asset).ok_or_else(|| anyhow!("checksum manifest has no valid entry for {asset}"))?;
    let archive_path = crate::paths::data_dir().join("bin").join(format!("{asset}.part"));
    std::fs::create_dir_all(archive_path.parent().unwrap())?;
    let response = http.get(format!("{base}/{asset}")).timeout(Duration::from_secs(10 * 60)).send().await?.error_for_status()?;
    if response.content_length().is_some_and(|n| n > RDLP_MAX_BINARY_BYTES) { bail!("r-dlp download is unexpectedly large"); }
    let mut hash = Sha256::new();
    let mut file = tokio::fs::File::create(&archive_path).await?;
    let mut bytes = 0u64;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(60), stream.next()).await.map_err(|_| anyhow!("r-dlp download stalled"))? {
        let chunk = chunk?;
        bytes += chunk.len() as u64;
        if bytes > RDLP_MAX_BINARY_BYTES { bail!("r-dlp download is unexpectedly large"); }
        hash.update(&chunk);
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await?;
    }
    tokio::io::AsyncWriteExt::flush(&mut file).await?;
    drop(file);
    let got = hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
    if got != expected { let _ = std::fs::remove_file(&archive_path); bail!("r-dlp checksum mismatch"); }
    let dest = crate::paths::data_dir().join("bin").join(exe_name("r-dlp"));
    let archive = archive_path.clone();
    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || extract_binary(&archive, &dest_clone)).await??;
    let _ = std::fs::remove_file(archive_path);
    version(&dest).await.ok_or_else(|| anyhow!("installed r-dlp does not start"))
}

// ------------------------------------------------------------------ search

const SEARCH_URL: &str = "https://www.youtube.com/youtubei/v1/search?prettyPrint=false";
/// Videos only (YouTube's own filter parameter).
const VIDEOS_ONLY: &str = "EgIQAQ==";
const WEB_CLIENT_VERSION: &str = "2.20260930.01.00";

/// After several failed searches in a row the endpoint is left alone for a
/// moment, so a blocked or changed API does not slow every lookup down. One
/// slow answer or network hiccup does not count: without yt-dlp as the
/// fallback a pause means no song is found at all.
static SEARCH_BROKEN_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
static SEARCH_FAILS: Mutex<u32> = Mutex::new(0);
const FAILS_BEFORE_PAUSE: u32 = 3;
const SEARCH_PAUSE: Duration = Duration::from_secs(60);

fn search_paused() -> bool {
    SEARCH_BROKEN_UNTIL.lock().unwrap().is_some_and(|t| Instant::now() < t)
}

fn search_failed() {
    let mut fails = SEARCH_FAILS.lock().unwrap();
    *fails += 1;
    if *fails >= FAILS_BEFORE_PAUSE {
        *fails = 0;
        *SEARCH_BROKEN_UNTIL.lock().unwrap() = Some(Instant::now() + SEARCH_PAUSE);
    }
}

fn search_worked() {
    *SEARCH_FAILS.lock().unwrap() = 0;
    *SEARCH_BROKEN_UNTIL.lock().unwrap() = None;
}

/// `"1:02:03"` / `"3:45"` -> ms.
fn parse_length(s: &str) -> Option<u64> {
    let mut total = 0u64;
    for part in s.trim().split(':') {
        total = total * 60 + part.trim().parse::<u64>().ok()?;
    }
    (total > 0).then_some(total * 1000)
}

fn text_of(v: &serde_json::Value) -> Option<String> {
    if let Some(s) = v["simpleText"].as_str() {
        return Some(s.to_string());
    }
    let runs = v["runs"].as_array()?;
    let s: String = runs.iter().filter_map(|r| r["text"].as_str()).collect();
    (!s.is_empty()).then_some(s)
}

/// Every `videoRenderer` in a search response, in order.
fn video_renderers<'a>(v: &'a serde_json::Value, out: &mut Vec<&'a serde_json::Value>) {
    match v {
        serde_json::Value::Object(m) => {
            if let Some(r) = m.get("videoRenderer") {
                out.push(r);
                return;
            }
            for x in m.values() {
                video_renderers(x, out);
            }
        }
        serde_json::Value::Array(a) => {
            for x in a {
                video_renderers(x, out);
            }
        }
        _ => {}
    }
}

/// Parses a search response into resolver candidates (live streams and
/// broken entries left out).
pub fn parse_search(json: &serde_json::Value, n: usize) -> Vec<Candidate> {
    let mut found = Vec::new();
    video_renderers(json, &mut found);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for r in found {
        let Some(id) = r["videoId"].as_str().filter(|id| crate::ytdlp::valid_video_id(id)) else { continue };
        if !seen.insert(id.to_string()) {
            continue;
        }
        let Some(title) = text_of(&r["title"]) else { continue };
        // No length text: a live stream or an upcoming premiere.
        let Some(dur) = r["lengthText"].as_object().and_then(|_| text_of(&r["lengthText"])).and_then(|s| parse_length(&s)) else { continue };
        let channel = text_of(&r["ownerText"]).or_else(|| text_of(&r["longBylineText"])).unwrap_or_default();
        let (track, bonus) = crate::providers::youtube::video_track(id, &title, &channel, None, Some(dur));
        out.push(Candidate { track, bonus });
        if out.len() >= n {
            break;
        }
    }
    out
}

/// YouTube search through its own web endpoint (no program, no API key).
pub async fn search(http: &reqwest::Client, query: &str, n: usize) -> Result<Vec<Candidate>> {
    if search_paused() {
        anyhow::bail!("native YouTube search paused after an error");
    }
    let body = serde_json::json!({
        "context": {"client": {"clientName": "WEB", "clientVersion": WEB_CLIENT_VERSION, "hl": "en", "gl": "US"}},
        "query": query,
        "params": VIDEOS_ONLY,
    });
    let started = Instant::now();
    let once = || async {
        let resp = http
            .post(SEARCH_URL)
            .header("X-Youtube-Client-Name", "1")
            .header("X-Youtube-Client-Version", WEB_CLIENT_VERSION)
            .header("Origin", "https://www.youtube.com")
            .json(&body)
            .timeout(Duration::from_secs(4))
            .send()
            .await?
            .error_for_status()?;
        let json: serde_json::Value = resp.json().await?;
        Ok::<_, anyhow::Error>(parse_search(&json, n))
    };
    // A dropped connection or one slow answer: one quick second try.
    let res = match once().await {
        Ok(out) => Ok(out),
        Err(e) => {
            tracing::debug!("native YouTube search failed once, retrying: {e:#}");
            tokio::time::sleep(Duration::from_millis(150)).await;
            once().await
        }
    };
    match res {
        Ok(out) if !out.is_empty() => {
            search_worked();
            tracing::info!(elapsed_ms = started.elapsed().as_millis() as u64, results = out.len(), "native YouTube search");
            Ok(out)
        }
        Ok(_) => {
            search_worked();
            Err(ProviderError::NotFound.into())
        }
        Err(e) => {
            search_failed();
            Err(e.context("native YouTube search failed"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lengths_and_video_renderers() {
        assert_eq!(parse_length("3:45"), Some(225_000));
        assert_eq!(parse_length("1:02:03"), Some(3_723_000));
        assert_eq!(parse_length("LIVE"), None);

        let json = serde_json::json!({
            "contents": {"twoColumnSearchResultsRenderer": {"primaryContents": {"sectionListRenderer": {"contents": [
                {"itemSectionRenderer": {"contents": [
                    {"videoRenderer": {"videoId": "dQw4w9WgXcQ", "title": {"runs": [{"text": "Rick Astley - Never Gonna Give You Up (Official Video)"}]},
                        "ownerText": {"runs": [{"text": "Rick Astley"}]}, "lengthText": {"simpleText": "3:33"}}},
                    {"videoRenderer": {"videoId": "liveliveliv", "title": {"runs": [{"text": "24/7 radio"}]}}},
                    {"shelfRenderer": {"content": {"verticalListRenderer": {"items": [
                        {"videoRenderer": {"videoId": "9bZkp7q19f0", "title": {"simpleText": "PSY - GANGNAM STYLE"},
                            "longBylineText": {"runs": [{"text": "officialpsy"}]}, "lengthText": {"simpleText": "4:13"}}}
                    ]}}}}
                ]}}
            ]}}}}
        });
        let c = parse_search(&json, 10);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].track.id, "dQw4w9WgXcQ");
        assert_eq!(c[0].track.artist, "Rick Astley");
        assert_eq!(c[0].track.title, "Never Gonna Give You Up");
        assert_eq!(c[0].track.duration_ms, Some(213_000));
        assert_eq!(c[1].track.id, "9bZkp7q19f0");
        assert_eq!(parse_search(&json, 1).len(), 1);
    }
}

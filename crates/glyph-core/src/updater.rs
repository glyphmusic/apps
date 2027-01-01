//! "Check for updates" + auto-update from GitHub releases.
//!
//! * `GET https://api.github.com/repos/{repo}/releases`: highest SemVer
//!   non-draft; channel "stable" also skips pre-releases. GitHub's "Latest"
//!   flag is not used, so a pre-release wrongly marked Latest stays out.
//! * SemVer compare with `env!("CARGO_PKG_VERSION")`.
//! * Channel "stable" while running a newer "latest" build: the newest
//!   stable version is offered as `downgrade` (manual install only).
//! * Asset naming: `glyph-{version}-{target}.zip` (Windows) / `.tar.gz`
//!   (macOS, Linux), `glyph-{version}-android.apk` (Android),
//!   `glyph-{version}-ios.ipa` (iOS) plus
//!   a signed platform checksum list or the combined `SHA256SUMS.txt`. The
//!   signature must come from the Glyph release key and name this repository
//!   and tag (`glyph_protocol::release`); only then is the checksum trusted.
//!   Releases without a signature are shown but never installed.
//! * A Linux AppImage (`$APPIMAGE` set) updates to
//!   `glyph-{version}-linux-{x64|arm64}.AppImage`: the verified image
//!   replaces the image file, not the binary inside its temporary mount.
//!   A Flatpak (`FLATPAK_ID`, `/app`) is updated by Flatpak itself.
//! * Android cannot replace its own binary: the verified APK goes to the
//!   system package installer (`set_apk_installer`), which asks the user.
//! * Package-manager installs (under /usr, Homebrew Cellar, WinGet) give
//!   `UpdateStatus::Available` with `can_self_install = false`.
//! * At most one automatic check per 24 h (timestamp in the data dir).
//!
//! No telemetry: the only request is the GitHub API call itself.

use crate::config::UpdatesConfig;
use crate::paths;
use anyhow::{anyhow, bail, Context, Result};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// Automatic checks happen at most this often.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 3600;
const MAX_DOWNLOAD_BYTES: u64 = 400 * 1024 * 1024;
/// Whole update download. The shared client stops every request after 30 s,
/// which cut large packages off on slower connections.
const DOWNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// The download gives up when no data arrives for this long.
const STALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub html_url: String,
    pub asset_url: Option<String>,
    pub sha256_url: Option<String>,
    /// Signature paired with the selected checksum list.
    pub signature_url: Option<String>,
    /// `owner/repo` and tag the signature must name.
    pub repo: String,
    pub tag: String,
    pub can_self_install: bool,
    /// Channel "stable" while running a newer "latest" build: this is the
    /// newest stable version, older than the running one. Only offered,
    /// never installed automatically.
    pub downgrade: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UpdateStatus {
    UpToDate { current: String },
    Available(UpdateInfo),
    /// Automatic check skipped (checked less than 24 h ago).
    Skipped,
}

/// Rust target triple this binary was built for, used to pick the asset.
pub fn current_target() -> &'static str {
    env!("GLYPH_TARGET")
}

/// Version of the running app.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn parse_version(s: &str) -> Option<semver::Version> {
    semver::Version::parse(s.trim().trim_start_matches(['v', 'V'])).ok()
}

/// `true` if `candidate` is a newer SemVer than `current` (leading `v` allowed).
pub fn is_newer(current: &str, candidate: &str) -> bool {
    match (parse_version(current), parse_version(candidate)) {
        (Some(c), Some(n)) => n > c,
        _ => false,
    }
}

// ------------------------------------------------------- package managers

/// Installs managed by a package manager must be updated by it.
pub fn is_package_managed_path(path: &Path) -> bool {
    let p = path.to_string_lossy().replace('\\', "/");
    let lower = p.to_lowercase();
    let markers = [
        "/cellar/",
        "/homebrew/",
        "/linuxbrew/",
        "/microsoft/winget/",
        "/windowsapps/",
        "/scoop/apps/",
        "/chocolatey/",
        "/nix/store/",
        "/snap/",
        "/flatpak/",
    ];
    if markers.iter().any(|m| lower.contains(m)) {
        return true;
    }
    // Distro packages live under /usr (but /usr/local is a manual install).
    lower.starts_with("/usr/") && !lower.starts_with("/usr/local/") || lower.starts_with("/app/")
}

/// Glyph's own .deb / .rpm from a GitHub release: the package manager owns
/// the files, but new versions come as a download, not from a distro repository.
pub fn is_release_package() -> bool {
    cfg!(target_os = "linux") && Path::new("/usr/share/glyph/release-package").exists()
}

/// The AppImage file this process runs from (`$APPIMAGE`, set by the
/// AppImage runtime), if any.
pub fn appimage_path() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") || is_flatpak() {
        return None;
    }
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
}

/// Runs inside a Flatpak sandbox; Flatpak installs the updates.
pub fn is_flatpak() -> bool {
    cfg!(target_os = "linux") && (std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").exists())
}

/// The Linux architecture name used in package file names.
fn linux_arch(target: &str) -> Option<&'static str> {
    if !target.ends_with("-linux-gnu") {
        return None;
    }
    if target.starts_with("x86_64-") {
        Some("x64")
    } else if target.starts_with("aarch64-") {
        Some("arm64")
    } else {
        None
    }
}

fn exe_is_package_managed() -> bool {
    if is_flatpak() {
        return true;
    }
    if appimage_path().is_some() {
        return false;
    }
    std::env::current_exe()
        .ok()
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
        .map(|p| is_package_managed_path(&p))
        .unwrap_or(true) // unknown location: do not touch it
}

// ------------------------------------------------------------ GitHub parse

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Names accepted as the release asset for `version` + `target`.
pub fn asset_names(version: &str, target: &str) -> Vec<String> {
    asset_names_for(version, target, appimage_path().is_some(), android_apk_variant())
}

fn asset_names_for(version: &str, target: &str, appimage: bool, android_variant: Option<&str>) -> Vec<String> {
    let v = version.trim_start_matches(['v', 'V']);
    if target.ends_with("-android") {
        return match android_variant {
            Some(variant) if !variant.is_empty() => vec![format!("glyph-{v}-android-{variant}.apk")],
            _ => vec![format!("glyph-{v}-android.apk")],
        };
    }
    if target.contains("apple-ios") {
        return vec![format!("glyph-{v}-ios.ipa")];
    }
    if appimage {
        return linux_arch(target).map(|a| vec![format!("glyph-{v}-linux-{a}.AppImage")]).unwrap_or_default();
    }
    vec![format!("glyph-{v}-{target}.zip"), format!("glyph-{v}-{target}.tar.gz")]
}

static ANDROID_APK_VARIANT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
static SUGGESTED_ANDROID_VARIANT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Android: picks a variant APK (e.g. `"hyperos"` -> `glyph-{v}-android-hyperos.apk`)
/// so alternate package-ID builds only ever pull their own signed APK.
pub fn set_android_apk_variant(variant: &str) {
    let v = variant.trim();
    if !v.is_empty() {
        let _ = ANDROID_APK_VARIANT.set(v.to_string());
    }
}

fn android_apk_variant() -> Option<&'static str> {
    ANDROID_APK_VARIANT.get().map(String::as_str)
}

/// Android: when the installed APK does not match the device (e.g. standard APK
/// on a Xiaomi rear-screen phone, or HyperOS APK on a phone without one),
/// records the recommended variant (`"hyperos"` or `"standard"`).
pub fn set_suggested_android_variant(variant: &str) {
    let v = variant.trim();
    if !v.is_empty() {
        let _ = SUGGESTED_ANDROID_VARIANT.set(v.to_string());
    }
}

pub fn suggested_android_variant() -> Option<&'static str> {
    SUGGESTED_ANDROID_VARIANT.get().map(String::as_str)
}

type ApkInstaller = Box<dyn Fn(&Path) -> bool + Send + Sync>;
static APK_INSTALLER: std::sync::OnceLock<ApkInstaller> = std::sync::OnceLock::new();

/// Android: hands a downloaded, verified APK to the system installer
/// (`true` = the installer took it). Set once by the Android shell.
pub fn set_apk_installer(f: ApkInstaller) {
    let _ = APK_INSTALLER.set(f);
}

fn to_info(rel: &GhRelease, repo: &str, target: &str, can_self_install: bool) -> UpdateInfo {
    use glyph_protocol::release::{CHECKSUM_ASSET, SIGNATURE_ASSET};
    let version = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
    let names = asset_names(&version, target);
    let asset = rel.assets.iter().find(|a| names.contains(&a.name));
    // Both Android ABIs and all APK variants share one signed list.
    // Never mix a platform manifest with the combined signature or vice versa.
    let platform = if target.ends_with("-android") {
        "android"
    } else if target.contains("apple-ios") {
        "ios"
    } else {
        target
    };
    let list = format!("SHA256SUMS-{platform}.txt");
    let pair = |name: &str, sig: &str| {
        let sums = rel.assets.iter().find(|a| a.name == name)?;
        let signature = rel.assets.iter().find(|a| a.name == sig)?;
        Some((sums, signature))
    };
    let signed = asset.and_then(|_| pair(&list, &format!("{list}.minisig"))
        .or_else(|| pair(CHECKSUM_ASSET, SIGNATURE_ASSET)));
    UpdateInfo {
        version,
        notes: rel.body.clone().unwrap_or_default(),
        html_url: rel.html_url.clone(),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        sha256_url: signed.map(|(a, _)| a.browser_download_url.clone()),
        signature_url: signed.map(|(_, a)| a.browser_download_url.clone()),
        repo: repo.to_string(),
        tag: rel.tag_name.clone(),
        can_self_install: can_self_install && signed.is_some(),
        downgrade: false,
    }
}

/// The checksum of `filename` from a release's list, after its signature
/// passed (`glyph_protocol::release`).
pub fn verified_checksum(sums: &str, minisig: &str, repo: &str, tag: &str, filename: &str) -> Result<String> {
    glyph_protocol::release::verify_checksums(sums.as_bytes(), minisig, repo, tag)
        .map_err(|e| anyhow!("{e}; update refused"))?;
    glyph_protocol::checksum_for_asset(sums, filename)
        .ok_or_else(|| anyhow!("checksum manifest has no valid, unique entry for {filename}"))
}

/// The release the connected server's owner picked for each channel
/// (`/v1/health` `stable_app_version` / `latest_app_version`). Only picks
/// among the signed GitHub releases; unknown or missing: GitHub decides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pins {
    pub stable: Option<String>,
    pub latest: Option<String>,
}

#[cfg(test)]
fn evaluate(releases: Vec<GhRelease>, repo: &str, channel: &str, current: &str, target: &str, managed: bool) -> UpdateStatus {
    evaluate_pinned(releases, repo, channel, &Pins::default(), current, target, managed)
}

/// A partial release (e.g. Wear OS-only or Desktop-only) carries assets for
/// other platforms; ignore it on platforms that have no matching asset.
/// Releases with no assets at all stay eligible for manual-download fallback.
fn applies_to_target(rel: &GhRelease, target: &str) -> bool {
    if rel.assets.is_empty() {
        return true;
    }
    let version = rel.tag_name.trim_start_matches('v');
    let names = asset_names(version, target);
    rel.assets.iter().any(|a| names.contains(&a.name))
}

/// Pure decision logic: picks the release for the channel and compares versions.
fn evaluate_pinned(releases: Vec<GhRelease>, repo: &str, channel: &str, pins: &Pins, current: &str, target: &str, managed: bool) -> UpdateStatus {
    let prerelease_channel = channel.eq_ignore_ascii_case("prerelease");
    let pin = if prerelease_channel { pins.latest.as_deref() } else { pins.stable.as_deref() }.and_then(parse_version);
    let (pinned, rest): (Vec<GhRelease>, Vec<GhRelease>) = releases
        .into_iter()
        .filter(|r| !r.draft && applies_to_target(r, target))
        .partition(|r| pin.is_some() && parse_version(&r.tag_name) == pin);
    // The server's pick wins (even a GitHub pre-release called "stable");
    // a pick that is not among the releases falls back to the flags.
    let best = pinned.into_iter().next().or_else(|| {
        rest.into_iter()
            .filter(|r| prerelease_channel || !r.prerelease)
            .filter(|r| parse_version(&r.tag_name).is_some())
            .max_by(|a, b| parse_version(&a.tag_name).cmp(&parse_version(&b.tag_name)))
    });
    match best {
        Some(rel) if is_newer(current, &rel.tag_name) => {
            let self_install = !managed && !target.contains("apple-ios");
            UpdateStatus::Available(to_info(&rel, repo, target, self_install))
        }
        // Back on "stable" after a newer "latest" build: offer the newest
        // stable version. Android refuses to install an older APK over a
        // newer one, so there it is a manual download.
        Some(rel) if !prerelease_channel && is_newer(&rel.tag_name, current) => {
            let self_install = !managed && !target.ends_with("-android") && !target.contains("apple-ios");
            UpdateStatus::Available(UpdateInfo { downgrade: true, ..to_info(&rel, repo, target, self_install) })
        }
        _ => UpdateStatus::UpToDate { current: current.to_string() },
    }
}

fn last_check_path() -> PathBuf {
    paths::data_dir().join("update_check")
}

fn cached_update_path() -> PathBuf {
    paths::data_dir().join("update_cached.json")
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedUpdate {
    channel: String,
    info: UpdateInfo,
}

fn load_cached_update(channel: &str, current: &str) -> Option<UpdateInfo> {
    let raw = std::fs::read_to_string(cached_update_path()).ok()?;
    let c: CachedUpdate = serde_json::from_str(&raw).ok()?;
    if !c.channel.eq_ignore_ascii_case(channel) || c.info.downgrade || !is_newer(current, &c.info.version) {
        return None;
    }
    Some(c.info)
}

fn save_cached_update(channel: &str, status: &UpdateStatus) {
    let path = cached_update_path();
    match status {
        UpdateStatus::Available(info) if !info.downgrade => {
            if let Ok(bytes) = serde_json::to_vec(&CachedUpdate { channel: channel.to_string(), info: info.clone() }) {
                let _ = paths::write_atomic(&path, &bytes);
            }
        }
        UpdateStatus::UpToDate { .. } | UpdateStatus::Available(_) => {
            let _ = std::fs::remove_file(path);
        }
        UpdateStatus::Skipped => {}
    }
}

/// True when the server's `/v1/health` pin for `channel` names a version
/// newer than both the running app and any cached update; lets a freshly
/// published release bypass the 24 h GitHub check throttle.
fn pin_is_unseen(pins: &Pins, channel: &str, current: &str, cached: Option<&UpdateInfo>) -> bool {
    let pin = if channel.eq_ignore_ascii_case("prerelease") { pins.latest.as_deref() } else { pins.stable.as_deref() };
    let Some(pin) = pin else { return false };
    if !is_newer(current, pin) {
        return false;
    }
    match cached {
        Some(c) => is_newer(&c.version, pin),
        None => true,
    }
}

fn checked_recently() -> bool {
    std::fs::read_to_string(last_check_path())
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|t| paths::now_unix().saturating_sub(t) < CHECK_INTERVAL_SECS)
        .unwrap_or(false)
}

fn record_check() {
    let _ = paths::write_atomic(&last_check_path(), paths::now_unix().to_string().as_bytes());
}

/// Checks GitHub. With `automatic = true` the 24 h throttle and
/// `check_on_start` apply (`Skipped`, or the cached available update so
/// restarts within 24 h keep showing it); a newer server pin in `/v1/health`
/// bypasses the throttle. Manual checks always hit GitHub.
pub async fn check(http: &reqwest::Client, cfg: &UpdatesConfig, automatic: bool, pins: &Pins) -> Result<UpdateStatus> {
    if automatic && !cfg.check_on_start {
        return Ok(UpdateStatus::Skipped);
    }
    if automatic && checked_recently() {
        let cached = load_cached_update(&cfg.channel, current_version());
        if !pin_is_unseen(pins, &cfg.channel, current_version(), cached.as_ref()) {
            return Ok(match cached {
                Some(info) => UpdateStatus::Available(info),
                None => UpdateStatus::Skipped,
            });
        }
    }
    let repo = cfg.repo.trim();
    if repo.is_empty() || repo.starts_with("OWNER/") || repo.split('/').count() != 2 {
        bail!("updates.repo is not configured (expected `owner/repo` in config.toml)");
    }
    // Conditional fetch: GitHub does not count 304 answers against the
    // unauthenticated rate limit (60/h per IP), so repeat checks (About
    // button, restarts) revalidate with the saved ETag instead of spending
    // quota. The saved list body covers the 304 case.
    let etag_path = paths::data_dir().join("update_etag");
    let body_path = paths::data_dir().join("update_list.json");
    let saved_etag = if body_path.exists() {
        std::fs::read_to_string(&etag_path).ok().filter(|s| !s.trim().is_empty())
    } else {
        None
    };
    let get = |url: String, etag: &Option<String>| {
        let mut req = http
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .timeout(std::time::Duration::from_secs(15));
        if let Some(etag) = etag {
            req = req.header(reqwest::header::IF_NONE_MATCH, etag.trim());
        }
        req.send()
    };
    let direct = format!("https://api.github.com/repos/{repo}/releases?per_page=15");
    // The official repo is asked through the service domain first
    // (`glyph.my/updates/music`, which leads to the release list); GitHub
    // directly when that does not answer.
    let resp = if repo.eq_ignore_ascii_case(crate::config::RELEASES_REPO) {
        match get(glyph_protocol::service::url("/updates/music"), &saved_etag).await {
            Ok(r) if r.status().is_success() || r.status() == reqwest::StatusCode::NOT_MODIFIED => r,
            _ => get(direct, &saved_etag).await?,
        }
    } else {
        get(direct, &saved_etag).await?
    };
    record_check();
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        // No release published yet.
        let st = UpdateStatus::UpToDate { current: current_version().into() };
        save_cached_update(&cfg.channel, &st);
        return Ok(st);
    }
    let text = if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        std::fs::read_to_string(&body_path)?
    } else if resp.status().is_success() {
        let etag = resp.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let text = resp.text().await?;
        if let Some(etag) = etag {
            let _ = paths::write_atomic(&etag_path, etag.as_bytes());
            let _ = paths::write_atomic(&body_path, text.as_bytes());
        }
        text
    } else {
        bail!("GitHub answered HTTP {}", resp.status());
    };
    let releases: Vec<GhRelease> = serde_json::from_str(&text)?;
    let st = evaluate_pinned(releases, repo, &cfg.channel, pins, current_version(), current_target(), exe_is_package_managed());
    save_cached_update(&cfg.channel, &st);
    Ok(st)
}

// ---------------------------------------------------------------- install

/// Parses a `.sha256` file: `<hex>` or `<hex>  <filename>`.
pub fn parse_sha256_file(text: &str) -> Option<String> {
    let h = text.split_whitespace().next()?.to_lowercase();
    (h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).then_some(h)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn exe_file_name() -> &'static str {
    if cfg!(windows) {
        "glyph.exe"
    } else {
        "glyph"
    }
}

/// Extracts the `glyph` binary from a `.zip` / `.tar.gz` into `dest`. Only
/// that single entry is written (no path traversal possible).
pub fn extract_binary(archive: &Path, dest: &Path) -> Result<()> {
    let want = exe_file_name();
    let name = archive.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
    if name.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
        let mut best: Option<(usize, usize)> = None; // (depth, index)
        for i in 0..zip.len() {
            let f = zip.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            let Ok(n) = f.name() else { continue };
            let path = n.replace('\\', "/");
            if path.rsplit('/').next() == Some(want) {
                let depth = path.matches('/').count();
                if best.map(|b| depth < b.0).unwrap_or(true) {
                    best = Some((depth, i));
                }
            }
        }
        let (_, idx) = best.ok_or_else(|| anyhow!("archive does not contain `{want}`"))?;
        let mut f = zip.by_index(idx)?;
        let mut out = std::fs::File::create(dest)?;
        std::io::copy(&mut f, &mut out)?;
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        // Two passes: find the shallowest match, then extract it.
        let open = || -> Result<tar::Archive<flate2::read::GzDecoder<std::fs::File>>> {
            Ok(tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(archive)?)))
        };
        let mut best: Option<(usize, PathBuf)> = None;
        for entry in open()?.entries()? {
            let entry = entry?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let p = entry.path()?.into_owned();
            if p.file_name().and_then(|n| n.to_str()) == Some(want) {
                let depth = p.components().count();
                if best.as_ref().map(|b| depth < b.0).unwrap_or(true) {
                    best = Some((depth, p));
                }
            }
        }
        let (_, wanted) = best.ok_or_else(|| anyhow!("archive does not contain `{want}`"))?;
        for entry in open()?.entries()? {
            let mut entry = entry?;
            if entry.path()?.as_ref() == wanted.as_path() {
                let mut out = std::fs::File::create(dest)?;
                std::io::copy(&mut entry, &mut out)?;
                break;
            }
        }
    } else {
        bail!("unsupported archive type: {name}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Puts the verified `new` image in place of the running AppImage `image`:
/// copied next to it first, then renamed over it in one step. The running
/// process keeps its mount of the old file until it restarts.
fn replace_appimage(new: &Path, image: &Path) -> Result<()> {
    let image = std::fs::canonicalize(image).unwrap_or_else(|_| image.to_path_buf());
    let dir = image.parent().ok_or_else(|| anyhow!("AppImage has no folder"))?;
    let tmp = dir.join(format!(".{}.update", image.file_name().and_then(|n| n.to_str()).unwrap_or("glyph.AppImage")));
    let copy = || -> Result<()> {
        std::fs::copy(new, &tmp).with_context(|| format!("writing next to {}", image.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&tmp, &image).context("replacing the AppImage")?;
        Ok(())
    };
    let result = copy();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Downloads (with progress), verifies SHA-256, extracts and replaces the
/// running binary. Restart is up to the caller.
pub async fn install(
    http: &reqwest::Client,
    info: &UpdateInfo,
    progress: crate::flume_like::Sender<(u64, u64)>,
) -> Result<()> {
    if !info.can_self_install {
        bail!("this installation is managed by a package manager (or the release has no matching, signed asset); update it there");
    }
    let asset_url = info.asset_url.as_deref().ok_or_else(|| anyhow!("no asset for {}", current_target()))?;
    let sha_url = info.sha256_url.as_deref().ok_or_else(|| anyhow!("release has no checksum manifest; refusing to install"))?;
    let sig_url = info.signature_url.as_deref().ok_or_else(|| anyhow!("release is not signed; refusing to install"))?;
    for u in [asset_url, sha_url, sig_url] {
        if !u.starts_with("https://") {
            bail!("refusing non-HTTPS download URL");
        }
    }

    let checksum_text = http.get(sha_url).send().await?.error_for_status()?.text().await?;
    let signature = http.get(sig_url).send().await?.error_for_status()?.text().await?;
    let filename = asset_url.rsplit('/').next().ok_or_else(|| anyhow!("invalid asset URL"))?;
    let expected = verified_checksum(&checksum_text, &signature, &info.repo, &info.tag, filename)?;

    let work = paths::data_dir().join("update").join(&info.version);
    let _ = tokio::fs::remove_dir_all(&work).await;
    tokio::fs::create_dir_all(&work).await?;
    let file_name = asset_url.rsplit('/').next().unwrap_or("update.bin");
    let archive = work.join(file_name);

    let result = async {
        let resp = http.get(asset_url).timeout(DOWNLOAD_TIMEOUT).send().await?.error_for_status()?;
        let total = resp.content_length().unwrap_or(0);
        if total > MAX_DOWNLOAD_BYTES {
            bail!("update is unreasonably large");
        }
        let mut hasher = Sha256::new();
        let mut file = tokio::fs::File::create(&archive).await?;
        let mut stream = resp.bytes_stream();
        let mut done = 0u64;
        while let Some(chunk) = tokio::time::timeout(STALL_TIMEOUT, stream.next())
            .await
            .map_err(|_| anyhow!("update download stalled (no data for {} s)", STALL_TIMEOUT.as_secs()))?
        {
            let chunk = chunk?;
            done += chunk.len() as u64;
            if done > MAX_DOWNLOAD_BYTES {
                bail!("update is unreasonably large");
            }
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
            let _ = progress.send((done, total.max(done)));
        }
        file.flush().await?;
        drop(file);
        let actual = hex(&hasher.finalize());
        if actual != expected {
            bail!("SHA-256 mismatch (expected {expected}, got {actual}); update discarded");
        }
        if archive.extension().is_some_and(|e| e == "apk") {
            let install = APK_INSTALLER.get().ok_or_else(|| anyhow!("no package installer on this platform"))?;
            // The installer reads the file after this returns; it deletes it.
            if !install(&archive) {
                bail!("the package installer could not be opened");
            }
            return Ok(true);
        }
        if archive.extension().is_some_and(|e| e == "AppImage") {
            let image = appimage_path().ok_or_else(|| anyhow!("not running from an AppImage"))?;
            let a = archive.clone();
            tokio::task::spawn_blocking(move || replace_appimage(&a, &image)).await??;
            return Ok(false);
        }
        let new_bin = work.join(format!("new-{}", exe_file_name()));
        let (a, n) = (archive.clone(), new_bin.clone());
        tokio::task::spawn_blocking(move || -> Result<()> {
            extract_binary(&a, &n)?;
            self_replace::self_replace(&n).context("replacing the running binary")?;
            Ok(())
        })
        .await??;
        Ok(false)
    }
    .await;
    if !matches!(result, Ok(true)) {
        let _ = tokio::fs::remove_dir_all(&work).await;
    }
    result.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn semver_and_asset_names() {
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(is_newer("v1.9.9", "v1.10.0"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.2.0", "1.1.9"));
        assert!(is_newer("1.0.0-beta.1", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.0-rc.1"));
        assert!(is_newer("1.0.0-beta.2", "1.0.0-beta.10"));
        assert!(!is_newer("1.0.0", "garbage"));
        assert!(!is_newer("garbage", "1.0.0"));

        assert_eq!(asset_names_for("v1.2.3", "x86_64-unknown-linux-gnu", true, None), ["glyph-1.2.3-linux-x64.AppImage"]);
        assert_eq!(asset_names_for("1.2.3", "aarch64-unknown-linux-gnu", true, None), ["glyph-1.2.3-linux-arm64.AppImage"]);
        assert_eq!(asset_names_for("1.2.3", "x86_64-unknown-linux-gnu", false, None)[1], "glyph-1.2.3-x86_64-unknown-linux-gnu.tar.gz");
    }

    #[cfg(unix)]
    #[test]
    fn appimage_is_replaced_in_place() {
        let dir = std::env::temp_dir().join(format!("glyph-appimage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (old, new) = (dir.join("Glyph.AppImage"), dir.join("new.AppImage"));
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        replace_appimage(&new, &old).unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), b"new");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&old).unwrap().permissions().mode() & 0o777, 0o755);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_manager_detection() {
        for p in [
            "/usr/bin/glyph",
            "/opt/homebrew/Cellar/glyph/0.1.0/bin/glyph",
            "/usr/local/Cellar/glyph/0.1.0/bin/glyph",
            "/home/linuxbrew/.linuxbrew/bin/glyph",
            "C:\\Users\\me\\AppData\\Local\\Microsoft\\WinGet\\Packages\\Glyph\\glyph.exe",
            "C:\\Users\\me\\scoop\\apps\\glyph\\current\\glyph.exe",
            "/nix/store/abc-glyph/bin/glyph",
            "/snap/glyph/current/bin/glyph",
        ] {
            assert!(is_package_managed_path(Path::new(p)), "{p}");
        }
        for p in [
            "/home/me/.local/bin/glyph",
            "/usr/local/bin/glyph",
            "/Applications/Glyph.app/Contents/MacOS/glyph",
            "C:\\Users\\me\\AppData\\Local\\Glyph\\glyph.exe",
        ] {
            assert!(!is_package_managed_path(Path::new(p)), "{p}");
        }
    }

    fn release(tag: &str, pre: bool, draft: bool, assets: &[&str]) -> GhRelease {
        GhRelease {
            tag_name: tag.into(),
            body: Some("notes".into()),
            html_url: format!("https://github.com/o/glyph/releases/tag/{tag}"),
            draft,
            prerelease: pre,
            assets: assets
                .iter()
                .map(|n| GhAsset { name: n.to_string(), browser_download_url: format!("https://dl/{n}") })
                .collect(),
        }
    }

    #[test]
    fn evaluates_channels_and_platform_assets() {
        let t = "x86_64-unknown-linux-gnu";
        let rels = || {
            vec![
                release("v0.3.0-rc.1", true, false, &[]),
                release("v0.2.0", false, false, &["glyph-0.2.0-x86_64-unknown-linux-gnu.tar.gz", "SHA256SUMS.txt", "SHA256SUMS.txt.minisig"]),
                release("v0.9.0", false, true, &[]),
            ]
        };
        match evaluate(rels(), "o/glyph", "stable", "0.1.0", t, false) {
            UpdateStatus::Available(i) => {
                assert_eq!(i.version, "0.2.0");
                assert!(i.can_self_install);
                assert_eq!(i.sha256_url.as_deref(), Some("https://dl/SHA256SUMS.txt"));
                assert_eq!(i.signature_url.as_deref(), Some("https://dl/SHA256SUMS.txt.minisig"));
                assert_eq!((i.repo.as_str(), i.tag.as_str()), ("o/glyph", "v0.2.0"));
            }
            other => panic!("{other:?}"),
        }
        match evaluate(rels(), "o/glyph", "prerelease", "0.1.0", t, false) {
            UpdateStatus::Available(i) => {
                assert_eq!(i.version, "0.3.0-rc.1");
                assert!(!i.can_self_install, "no assets");
            }
            other => panic!("{other:?}"),
        }
        match evaluate(rels(), "o/glyph", "stable", "0.1.0", t, true) {
            UpdateStatus::Available(i) => assert!(!i.can_self_install, "package managed"),
            other => panic!("{other:?}"),
        }
        assert_eq!(evaluate(rels(), "o/glyph", "stable", "0.2.0", t, false), UpdateStatus::UpToDate { current: "0.2.0".into() });

        let apk = release("v0.6.0", false, false, &["glyph-0.6.0-aarch64-linux-android.tar.gz", "glyph-0.6.0-android.apk", "glyph-0.6.0-android-hyperos.apk", "SHA256SUMS.txt", "SHA256SUMS.txt.minisig"]);
        match evaluate(vec![apk], "o/glyph", "stable", "0.5.0", "aarch64-linux-android", false) {
            UpdateStatus::Available(i) => {
                assert_eq!(i.asset_url.as_deref(), Some("https://dl/glyph-0.6.0-android.apk"));
                assert!(i.can_self_install);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            asset_names_for("0.6.0", "aarch64-linux-android", false, Some("hyperos")),
            vec!["glyph-0.6.0-android-hyperos.apk"]
        );
        assert_eq!(
            asset_names_for("0.6.0", "aarch64-linux-android", false, None),
            vec!["glyph-0.6.0-android.apk"]
        );
        assert_eq!(
            asset_names_for("0.6.0", "aarch64-apple-ios", false, None),
            vec!["glyph-0.6.0-ios.ipa"]
        );

        // Partial release (e.g. Wear OS only) is ignored on desktop and Android.
        let partial = || {
            vec![
                release("v0.7.0", false, false, &["glyph-0.7.0-wearos.apk", "glyph-0.7.0-play-aab.zip", "SHA256SUMS.txt", "SHA256SUMS.txt.minisig"]),
                release("v0.6.0", false, false, &["glyph-0.6.0-x86_64-unknown-linux-gnu.tar.gz", "SHA256SUMS.txt", "SHA256SUMS.txt.minisig"]),
            ]
        };
        assert_eq!(evaluate(partial(), "o/glyph", "stable", "0.6.0", t, false), UpdateStatus::UpToDate { current: "0.6.0".into() });
        match evaluate(partial(), "o/glyph", "stable", "0.5.0", t, false) {
            UpdateStatus::Available(i) => assert_eq!(i.version, "0.6.0"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn pinned_releases_downgrades_and_throttle_bypass() {
        let t = "x86_64-unknown-linux-gnu";
        let rels = || {
            vec![
                release("v0.12.12", true, false, &[]),
                release("v0.12.11", true, false, &[]),
                release("v0.12.10", false, false, &[]),
            ]
        };
        let pins = Pins { stable: Some("0.12.11".into()), latest: Some("v0.12.11".into()) };
        match evaluate_pinned(rels(), "o/glyph", "stable", &pins, "0.12.10", t, false) {
            UpdateStatus::Available(i) => assert_eq!(i.version, "0.12.11"),
            other => panic!("{other:?}"),
        }
        match evaluate_pinned(rels(), "o/glyph", "prerelease", &pins, "0.12.10", t, false) {
            UpdateStatus::Available(i) => assert_eq!(i.version, "0.12.11"),
            other => panic!("{other:?}"),
        }
        let gone = Pins { stable: Some("0.99.0".into()), latest: None };
        match evaluate_pinned(rels(), "o/glyph", "stable", &gone, "0.12.0", t, false) {
            UpdateStatus::Available(i) => assert_eq!(i.version, "0.12.10"),
            other => panic!("{other:?}"),
        }
        match evaluate_pinned(rels(), "o/glyph", "prerelease", &gone, "0.12.0", t, false) {
            UpdateStatus::Available(i) => assert_eq!(i.version, "0.12.12"),
            other => panic!("{other:?}"),
        }

        let rels2 = || {
            vec![
                release("v0.13.1", true, false, &[]),
                release("v0.12.10", false, false, &["glyph-0.12.10-x86_64-unknown-linux-gnu.tar.gz", "SHA256SUMS.txt", "SHA256SUMS.txt.minisig"]),
            ]
        };
        match evaluate(rels2(), "o/glyph", "stable", "0.13.1", t, false) {
            UpdateStatus::Available(i) => {
                assert_eq!(i.version, "0.12.10");
                assert!(i.downgrade && i.can_self_install);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(evaluate(rels2(), "o/glyph", "prerelease", "0.13.1", t, false), UpdateStatus::UpToDate { current: "0.13.1".into() });
        match evaluate(rels2(), "o/glyph", "stable", "0.12.0", t, false) {
            UpdateStatus::Available(i) => assert!(!i.downgrade),
            other => panic!("{other:?}"),
        }
        let apk = vec![release("v0.12.10", false, false, &["glyph-0.12.10-android.apk", "SHA256SUMS.txt", "SHA256SUMS.txt.minisig"])];
        match evaluate(apk, "o/glyph", "stable", "0.13.1", "aarch64-linux-android", false) {
            UpdateStatus::Available(i) => assert!(i.downgrade && !i.can_self_install),
            other => panic!("{other:?}"),
        }

        let pins = Pins { stable: Some("0.16.0".into()), latest: Some("0.16.2".into()) };
        assert!(pin_is_unseen(&pins, "stable", "0.14.2", None));
        assert!(!pin_is_unseen(&pins, "stable", "0.16.0", None));
        assert!(pin_is_unseen(&pins, "prerelease", "0.16.0", None));
        let cached_160 = UpdateInfo {
            version: "0.16.0".into(),
            notes: String::new(),
            html_url: String::new(),
            asset_url: None,
            sha256_url: None,
            signature_url: None,
            repo: "glyphmusic/apps".into(),
            tag: "v0.16.0".into(),
            can_self_install: false,
            downgrade: false,
        };
        assert!(!pin_is_unseen(&pins, "stable", "0.14.2", Some(&cached_160)));
        assert!(pin_is_unseen(&pins, "prerelease", "0.14.2", Some(&cached_160)));
    }

    #[test]
    fn rolling_release_requires_a_complete_matching_signature_pair() {
        let apk = "glyph-1.2.3-android.apk";
        let sums = "SHA256SUMS-android.txt";
        let sig = "SHA256SUMS-android.txt.minisig";
        let info = |files: &[&str]| to_info(&release("v1.2.3", true, false, files),
            "glyphmusic/apps", "aarch64-linux-android", true);
        assert!(info(&[apk, sums, sig]).can_self_install);
        assert!(!info(&[apk, sums, "SHA256SUMS.txt.minisig"]).can_self_install);
        assert!(!info(&[apk, sums, "SHA256SUMS-x86_64-apple-darwin.txt.minisig"]).can_self_install);
        assert!(info(&[apk, sums, "SHA256SUMS.txt", "SHA256SUMS.txt.minisig"]).can_self_install);
    }

    #[test]
    fn unsigned_and_bad_checksum_releases_are_rejected() {
        let h = "a".repeat(64);
        assert_eq!(parse_sha256_file(&format!("{h}  glyph.zip\n")), Some(h.clone()));
        assert_eq!(parse_sha256_file(&h.to_uppercase()), Some(h.clone()));
        assert_eq!(parse_sha256_file("short"), None);

        let target = "x86_64-unknown-linux-gnu";
        for assets in [
            &["glyph-0.2.2-x86_64-unknown-linux-gnu.tar.gz", "SHA256SUMS.txt"][..],
            &["glyph-0.2.2-x86_64-unknown-linux-gnu.tar.gz", "glyph-0.2.2-x86_64-unknown-linux-gnu.tar.gz.sha256"][..],
        ] {
            let info = to_info(&release("v0.2.2", false, false, assets), "o/glyph", target, true);
            assert!(!info.can_self_install, "{assets:?}");
            assert_eq!(info.signature_url, None);
        }

        let sums = format!("{h}  glyph.zip\n");
        assert!(verified_checksum(&sums, "", "glyphmusic/apps", "v1.0.0", "glyph.zip").is_err());
        assert!(verified_checksum(&sums, "untrusted comment: x\nRUQ\ntrusted comment: y\nZZ\n", "glyphmusic/apps", "v1.0.0", "glyph.zip").is_err());
    }

    #[test]
    fn extracts_zip_and_targz() {
        let dir = tempfile::tempdir().unwrap();
        let exe = exe_file_name();
        // zip
        let zpath = dir.path().join("a.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zpath).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("other.txt", opts).unwrap();
            z.write_all(b"no").unwrap();
            z.start_file(format!("glyph-0.2.0/{exe}"), opts).unwrap();
            z.write_all(b"BINARY").unwrap();
            z.finish().unwrap();
        }
        let out = dir.path().join("out1");
        extract_binary(&zpath, &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"BINARY");

        // tar.gz
        let tpath = dir.path().join("a.tar.gz");
        {
            let gz = flate2::write::GzEncoder::new(std::fs::File::create(&tpath).unwrap(), flate2::Compression::fast());
            let mut tb = tar::Builder::new(gz);
            let data = b"TARBIN";
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            tb.append_data(&mut h, format!("glyph/{exe}"), &data[..]).unwrap();
            tb.into_inner().unwrap().finish().unwrap();
        }
        let out2 = dir.path().join("out2");
        extract_binary(&tpath, &out2).unwrap();
        assert_eq!(std::fs::read(&out2).unwrap(), b"TARBIN");

        assert!(extract_binary(&dir.path().join("x.rar"), &out2).is_err());
    }

    #[test]
    fn release_key_matches_the_published_file() {
        let file = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../release-key.pub")).unwrap();
        assert_eq!(glyph_protocol::release::PUBLIC_KEYS, [file.lines().nth(1).unwrap()]);
    }
}

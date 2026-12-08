//! Filesystem locations and small file helpers shared by the core modules.

use std::path::{Path, PathBuf};

/// `GLYPH_DEMO=1`: a throwaway profile in the temp dir (screenshots, demos),
/// never the user's library, account or settings.
pub fn demo_dir() -> Option<PathBuf> {
    std::env::var("GLYPH_DEMO").ok().filter(|v| !v.trim().is_empty() && v != "0").map(|_| std::env::temp_dir().join("glyph-demo"))
}

/// Folder name under the system data, cache and config dirs. Test builds
/// set `GLYPH_APP_DIR` at compile time (e.g. `glyph-test`), so they never
/// share data with the normal app.
pub const APP_DIR: &str = match option_env!("GLYPH_APP_DIR") {
    Some(d) => d,
    None => "glyph",
};

/// App data dir (`dirs::data_dir()/glyph`); `GLYPH_DATA_DIR` overrides (tests, portable installs).
pub fn data_dir() -> PathBuf {
    if let Some(d) = demo_dir() {
        return d.join("data");
    }
    if let Ok(p) = std::env::var("GLYPH_DATA_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join(APP_DIR)
}

/// Cache dir (`dirs::cache_dir()/glyph`) for covers.
pub fn cache_dir() -> PathBuf {
    if let Some(d) = demo_dir() {
        return d.join("cache");
    }
    if let Ok(p) = std::env::var("GLYPH_CACHE_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    dirs::cache_dir().unwrap_or_else(|| PathBuf::from(".")).join(APP_DIR)
}

/// Writes via a temp file + rename so a crash never leaves a half-written file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        // Windows cannot rename over an open file in some cases; fall back to copy.
        let r = std::fs::copy(&tmp, path).map(|_| ());
        let _ = std::fs::remove_file(&tmp);
        r.map_err(|_| e)?;
    }
    Ok(())
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?)
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Stable short hex hash (SHA-256 prefix) for cache file names.
pub fn hash_hex(s: &str) -> String {
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(s.as_bytes());
    d.iter().take(10).map(|b| format!("{b:02x}")).collect()
}

/// Runs a blocking OS-keyring operation safely off the caller thread on Linux
/// (`secret-service` uses a blocking wrapper over an async zbus runtime that
/// can stall or fail if invoked from the main UI thread or a Tokio worker).
#[cfg(any(windows, target_os = "macos", target_os = "ios", target_os = "linux"))]
pub(crate) fn run_keyring<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    #[cfg(target_os = "linux")]
    {
        match std::thread::Builder::new().name("glyph-keyring".into()).spawn(f) {
            Ok(handle) => match handle.join() {
                Ok(v) => v,
                Err(p) => std::panic::resume_unwind(p),
            },
            Err(e) => panic!("failed to spawn keyring helper thread: {e}"),
        }
    }
    #[cfg(not(target_os = "linux"))]
    f()
}

/// Serialises tests that touch process-wide environment variables.
#[cfg(test)]
pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

//! Filesystem locations and small file helpers shared by the core modules.

use std::io::{Read, Write};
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

/// Writes via a unique temp file + rename so a crash never leaves a half-written file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp{}-{seq}", std::process::id()));
    // A partial copy over the destination would destroy the last good save.
    let result = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(Into::into)
}

/// Writes a credential or key atomically with owner-only Unix permissions.
/// Ordinary media and cache files use [`write_atomic`] instead.
pub fn write_private_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    create_private_dir_all(parent)?;
    let mut tmp = tempfile::Builder::new().prefix(".glyph-private-").tempfile_in(parent)?;
    set_private_file_permissions(tmp.as_file())?;
    tmp.write_all(bytes)?;
    let tmp = tmp.into_temp_path();
    let tmp_path: &Path = tmp.as_ref();
    if let Err(e) = std::fs::rename(tmp_path, path) {
        // Windows cannot rename over an open file in some cases; fall back to copy.
        if copy_private(tmp_path, path).is_err() {
            return Err(e.into());
        }
    }
    set_private_path_permissions(path)?;
    Ok(())
}

fn create_private_dir_all(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let existed = path.exists();
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true).mode(0o700).create(path)?;
        if !existed {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(path)
}

fn copy_private(tmp: &Path, path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to copy a secret through a symlink",
            ));
        }
        Ok(metadata) if metadata.is_file() => set_private_path_permissions(path)?,
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let result = std::fs::copy(tmp, path).map(|_| ());
    let _ = std::fs::remove_file(tmp);
    result?;
    set_private_path_permissions(path)
}

fn set_private_file_permissions(file: &std::fs::File) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

fn set_private_path_permissions(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Reads a secret after repairing owner-only permissions on it and stale
/// atomic-write temporary siblings left by an older process.
pub fn read_private_to_string(path: &Path) -> std::io::Result<String> {
    repair_private_temps(path)?;
    let mut file = std::fs::File::open(path)?;
    set_private_file_permissions(&file)?;
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(text)
}

#[cfg(unix)]
fn repair_private_temps(path: &Path) -> std::io::Result<()> {
    let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(());
    };
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return Ok(());
    };
    let prefix = format!("{stem}.tmp");
    let entries = match std::fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(|name| name.starts_with(&prefix)) && entry.file_type()?.is_file() {
            set_private_path_permissions(&entry.path())?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn repair_private_temps(path: &Path) -> std::io::Result<()> {
    let _ = path;
    Ok(())
}

/// Repairs legacy credential and key fallbacks before startup can use them.
pub fn repair_private_data_files() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        repair_private_data_files_in(&data_dir())
    }
    #[cfg(not(unix))]
    {
        Ok(())
    }
}

#[cfg(unix)]
fn repair_private_data_files_in(dir: &Path) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    const PREFIXES: &[&str] = &[
        "account_token_",
        "data_key_",
        "device_key_",
        "discord_token",
        "server_access_",
        "settings_key_",
        "vault_key_",
    ];
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(|name| PREFIXES.iter().any(|prefix| name.starts_with(prefix)))
            && entry.file_type()?.is_file()
        {
            set_private_path_permissions(&entry.path())?;
        }
    }
    Ok(())
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    write_atomic(path, &serde_json::to_vec(value)?)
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
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let d = Sha256::digest(s.as_bytes());
    let mut out = String::with_capacity(20);
    for &b in d.iter().take(10) {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn private_atomic_write_and_copy_are_owner_only() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("new").join("account_token_device");
        write_private_atomic(&path, b"refresh").unwrap();
        assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

        let tmp = root.path().join("copy.tmp");
        std::fs::write(&tmp, b"replacement").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        copy_private(&tmp, &path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
    }

    #[test]
    fn startup_repairs_only_sensitive_fallbacks() {
        let root = tempfile::tempdir().unwrap();
        let secret = root.path().join("vault_key_account.tmp42");
        let ordinary = root.path().join("cover.jpg");
        for path in [&secret, &ordinary] {
            std::fs::write(path, b"value").unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        repair_private_data_files_in(root.path()).unwrap();
        assert_eq!(std::fs::metadata(secret).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(ordinary).unwrap().permissions().mode() & 0o777, 0o644);
    }

    #[test]
    fn private_read_repairs_file_and_legacy_temp() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("config.toml");
        let tmp = root.path().join("config.tmp42");
        for candidate in [&path, &tmp] {
            std::fs::write(candidate, b"secret").unwrap();
            std::fs::set_permissions(candidate, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert_eq!(read_private_to_string(&path).unwrap(), "secret");
        assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(tmp).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

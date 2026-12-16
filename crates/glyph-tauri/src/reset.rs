//! Run before Core opens any files, once the previous instance has exited.
use glyph_core::{paths, Config};
use std::path::PathBuf;
use tauri::Manager;

const RESET: &str = "GLYPH_RESET_ON_RESTART";

fn profile_dirs() -> Result<[PathBuf; 3], String> {
    let dirs = [paths::data_dir(), paths::cache_dir(), Config::dir()];
    // Portable overrides may name a shared directory or even a drive root.
    if ["GLYPH_DATA_DIR", "GLYPH_CACHE_DIR", "GLYPH_CONFIG"]
        .iter().any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
        || dirs.iter().any(|d| !d.is_absolute() || d.is_symlink() || !d.ends_with(paths::APP_DIR))
        || !matches!(paths::APP_DIR, "glyph" | "glyph-test")
    {
        return Err("Cannot reset a custom or linked Glyph profile".into());
    }
    Ok(dirs)
}

pub fn request(app: &tauri::AppHandle) -> Result<(), String> {
    profile_dirs()?;
    #[cfg(not(windows))]
    for window in app.webview_windows().values() {
        window.clear_all_browsing_data().map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    let _ = app;
    std::env::set_var(RESET, "1");
    Ok(())
}

fn remove(dir: PathBuf) -> std::io::Result<()> {
    for attempt in 0..50 {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if attempt < 49 => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

pub fn finish(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os(crate::RESTART_ENV).is_none() || std::env::var(RESET).as_deref() != Ok("1") {
        return Ok(());
    }
    std::env::remove_var(RESET);
    let dirs = profile_dirs()?;
    // In a user-selected music folder, delete only indexed Glyph downloads.
    if let Ok(config) = Config::load_from(&Config::path()) {
        if let Some(dir) = config.storage.download_dir {
            glyph_core::downloads::clear_indexed_downloads(dir.into())?;
        }
    }
    #[cfg(windows)]
    {
        let webview = app.path().app_local_data_dir()?.join("EBWebView");
        crate::wait_for_old_webview(&webview);
        remove(webview)?;
        if paths::APP_DIR == "glyph" {
            crate::uninstall::forget_credentials();
        }
    }
    #[cfg(not(windows))]
    let _ = app;
    for dir in dirs {
        remove(dir)?;
    }
    if paths::APP_DIR == "glyph" {
        crate::autostart::set(false)?;
    }
    Ok(())
}

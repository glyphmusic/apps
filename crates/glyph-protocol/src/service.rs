//! The service domain (`glyph.my` unless the user changes it in Settings >
//! Server): every link the app shows (share links, docs, X, issues, ...) and
//! the update check go through it. Its server decides where each link really
//! leads (`glyph.my/x` -> the X account), so nothing else is hardcoded.

use std::sync::RwLock;

/// True in a test build made with `GLYPH_DEBUG=1`: every official
/// `glyph.my` address then points at the test copy (`debug.glyph.my`, the
/// `server-debug` Worker), so nothing touches the live server.
pub const DEBUG_HOSTS: bool = option_env!("GLYPH_DEBUG").is_some();

/// The official service domain (`debug.glyph.my` in a test build).
pub const DEFAULT_DOMAIN: &str = if DEBUG_HOSTS { "debug.glyph.my" } else { "glyph.my" };

/// `https://<sub>.glyph.my<path>` (`https://<sub>.debug.glyph.my<path>` in a
/// test build), for official addresses that cannot go through [`url`].
#[macro_export]
macro_rules! glyph_origin {
    ($sub:literal) => {
        $crate::glyph_origin!($sub, "")
    };
    ($sub:literal, $path:literal) => {
        if $crate::service::DEBUG_HOSTS {
            concat!("https://", $sub, ".debug.glyph.my", $path)
        } else {
            concat!("https://", $sub, ".glyph.my", $path)
        }
    };
}

static DOMAIN: RwLock<String> = RwLock::new(String::new());

/// Cleans what the user typed (`https://Example.org/` -> `example.org`);
/// empty or invalid input means the official domain.
pub fn normalize(raw: &str) -> String {
    let s = raw.trim();
    let s = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let s = s.trim_end_matches('/').to_ascii_lowercase();
    let ok = !s.is_empty()
        && s.len() <= 253
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
        && !s.starts_with(['.', '-', ':']);
    if ok { s } else { DEFAULT_DOMAIN.into() }
}

/// Sets the domain from the config value (empty = official).
pub fn set_domain(raw: &str) {
    let d = normalize(raw);
    *DOMAIN.write().unwrap_or_else(|e| e.into_inner()) = d;
}

/// The current service domain (`glyph.my`).
pub fn domain() -> String {
    let d = DOMAIN.read().unwrap_or_else(|e| e.into_inner());
    if d.is_empty() { DEFAULT_DOMAIN.into() } else { d.clone() }
}

/// `https://<domain>` (`http://` for localhost while testing).
pub fn origin() -> String {
    let d = domain();
    let local = d.starts_with("localhost") || d.starts_with("127.0.0.1");
    format!("{}://{d}", if local { "http" } else { "https" })
}

/// `https://<domain><path>`; `path` starts with `/`.
pub fn url(path: &str) -> String {
    format!("{}{path}", origin())
}

/// True for the official domain or the configured one (`glyph.my`,
/// `www.glyph.my`, `example.org`): links from there are Glyph links.
pub fn is_service_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    let h = h.strip_prefix("www.").unwrap_or(&h);
    h == DEFAULT_DOMAIN || h == "glyph.my" || h == domain()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_builds_links() {
        assert_eq!(normalize(""), "glyph.my");
        assert_eq!(normalize(" https://Music.Example.org/ "), "music.example.org");
        assert_eq!(normalize("evil.com/path?x"), "glyph.my");
        assert_eq!(normalize("localhost:8787"), "localhost:8787");
        assert!(is_service_host("glyph.my") && is_service_host("WWW.glyph.my") && !is_service_host("glyph.my.evil"));
    }
}

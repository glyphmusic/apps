//! Parsing and handling incoming `glyph://` deep links and Android/OS share intents.

use crate::controller::Core;
use std::sync::Arc;

/// Marks text shared to Glyph (`MainActivity.takeLink`), not a URL.
pub const SHARED_PREFIX: &str = "glyph-shared:";
/// Marks audio files opened with Glyph (`MainActivity.takeLink` copied them
/// into the app's storage): one path per line.
pub const FILE_PREFIX: &str = "glyph-file:";

/// Normalized action derived from an incoming deep link or shared text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncomingAction {
    Jam(String),
    Plugin(String),
    Shared(String),
    Files(Vec<String>),
    /// A page of the app (a tapped notification): `{"settings": "about"}`,
    /// `{"album": {"artist", "title"}}` or `{}` (just open Glyph).
    Page(serde_json::Value),
    /// A voice assistant's request (`crate::voice`).
    Voice(crate::voice::Ask),
}

/// `glyph://update` (Settings > About), `glyph://album/<artist>/<title>`
/// and `glyph://open`: where the app's own notifications lead.
pub fn page_link(url: &str) -> Option<serde_json::Value> {
    use serde_json::json;
    let rest = url.trim().strip_prefix("glyph://")?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let dec = |s: &str| -> Option<String> {
        let bytes = s.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                let h = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        let s = String::from_utf8(out).ok()?;
        let s = s.trim();
        (!s.is_empty() && s.len() <= 300 && !s.chars().any(char::is_control)).then(|| s.to_string())
    };
    match rest {
        "update" => Some(json!({ "settings": "about" })),
        _ if rest.starts_with("profile/") => {
            let handle = dec(rest.strip_prefix("profile/")?)?;
            (!handle.contains('/')).then(|| json!({ "profile": handle }))
        }
        "open" => Some(json!({})),
        _ => {
            let parts: Vec<&str> = rest.strip_prefix("album/")?.split('/').collect();
            let [artist, title] = parts.as_slice() else { return None };
            Some(json!({ "album": { "artist": dec(artist)?, "title": dec(title)? } }))
        }
    }
}

/// Code of a shared-playlist invite: `glyph://invite/<code>`,
/// `https://glyph.my/i/<code>` or the configured service's `/i/<code>`.
pub fn invite_code(url: &str) -> Option<String> {
    let url = url.trim();
    let web = glyph_protocol::service::url("/i/");
    let rest = url
        .strip_prefix("glyph://invite/")
        .or_else(|| url.strip_prefix("https://glyph.my/i/"))
        .or_else(|| url.strip_prefix(web.as_str()))?;
    let code = rest.split(['?', '#', '/']).next()?;
    (code.len() >= 6 && code.len() <= 64 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then(|| code.to_string())
}

/// Maps a `glyph://` URL or `https://glyph.my/...` link to a request string
/// (`jam <code>`, `invite <code>`, `plugin <id>`, or `open <url>`).
pub fn request_for_url(url: &str) -> Option<String> {
    if url.starts_with(glyph_protocol::jam::APP_LINK_PREFIX) || glyph_protocol::jam::is_jam_text(url) {
        return glyph_protocol::jam::normalize_code(url).map(|code| format!("jam {code}"));
    }
    if let Some(code) = invite_code(url) {
        return Some(format!("invite {code}"));
    }
    if let Some(id) = plugin_id(url) {
        return Some(format!("plugin {id}"));
    }
    glyph_core::share::link_id(url).map(|id| format!("open {}", glyph_protocol::service::url(&format!("/p/{id}"))))
}

fn plugin_id(url: &str) -> Option<String> {
    let web = glyph_protocol::service::url("/plugins/");
    let rest = url
        .strip_prefix("glyph://plugin/")
        .or_else(|| url.strip_prefix("https://glyph.my/plugins/"))
        .or_else(|| url.strip_prefix(web.as_str()))?;
    let id = rest.split(['?', '#', '/']).next()?.to_ascii_lowercase();
    glyph_core::plugins::valid_id(&id).then_some(id)
}

/// Extracts a search/import query from OS share-sheet text (`SHARED_PREFIX` stripped).
pub fn shared_query(text: &str) -> Option<String> {
    let links: Vec<&str> = text
        .split_whitespace()
        .filter(|w| w.starts_with("https://") || w.starts_with("http://") || w.starts_with("spotify:"))
        .collect();
    let q = if links.is_empty() {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        links.join(" ")
    };
    let q: String = q.chars().take(2000).collect();
    (!q.is_empty()).then_some(q)
}

/// `text` is exactly one music link Glyph can add: a song or playlist of a
/// service (Spotify, YouTube, Deezer, ...) or a `glyph.my/p/..` link. The
/// trimmed link, else `None` (any other text, several links).
pub fn music_link(text: &str) -> Option<String> {
    let q = text.trim();
    if q.is_empty() || q.len() > 2000 || q.split_whitespace().count() != 1 {
        return None;
    }
    let known = glyph_core::Backend::is_song_link(q)
        || glyph_core::import::parse_url(q).is_some()
        || glyph_core::share::link_id(q).is_some();
    known.then(|| q.to_string())
}

fn is_plain_text(text: &str) -> bool {
    !text.contains("://") && !text.starts_with("spotify:") && crate::commands::search_paste_kind(text.to_string()).is_none()
}

/// Converts a raw Android `gpuiTakeOpenUrl()` payload (either `glyph-shared:...`
/// or a deep link URL) into an [`IncomingAction`].
pub fn parse_incoming(raw: &str) -> Option<IncomingAction> {
    if raw.starts_with(crate::voice::PREFIX) {
        return crate::voice::parse(raw).map(IncomingAction::Voice);
    }
    if let Some(text) = raw.strip_prefix(SHARED_PREFIX) {
        return shared_query(text).map(IncomingAction::Shared);
    }
    if let Some(list) = raw.strip_prefix(FILE_PREFIX) {
        let paths: Vec<String> = list.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
        return (!paths.is_empty()).then_some(IncomingAction::Files(paths));
    }
    if let Some(page) = page_link(raw) {
        return Some(IncomingAction::Page(page));
    }
    if let Some(code) = invite_code(raw) {
        return Some(IncomingAction::Page(serde_json::json!({ "invite": code })));
    }
    let req = request_for_url(raw)?;
    if let Some(code) = req.strip_prefix("jam ") {
        Some(IncomingAction::Jam(code.to_string()))
    } else if let Some(id) = req.strip_prefix("plugin ") {
        Some(IncomingAction::Plugin(id.to_string()))
    } else if let Some(text) = req.strip_prefix("open ").or_else(|| req.strip_prefix("shared ")) {
        Some(IncomingAction::Shared(text.to_string()))
    } else {
        None
    }
}

/// Applies an incoming link or share action to the running app controller.
pub fn apply(core: &Arc<Core>, raw: &str) -> bool {
    let Some(action) = parse_incoming(raw) else {
        return false;
    };
    match action {
        IncomingAction::Jam(code) => crate::jam::open_link(core, &code),
        IncomingAction::Plugin(id) => crate::plugins::open_plugin(core, &id),
        // A song name instead of a link or code: search for it.
        IncomingAction::Shared(text) if is_plain_text(&text) => core.emit("open_page", serde_json::json!({ "search": text })),
        IncomingAction::Shared(text) => core.emit("shared", text),
        IncomingAction::Page(page) => core.emit("open_page", page),
        IncomingAction::Voice(ask) => crate::voice::apply(core, ask),
        // The phone: the sheet asks whether to play, like or add them.
        IncomingAction::Files(paths) => {
            crate::opened::open_files(core, paths.into_iter().map(std::path::PathBuf::from).collect(), crate::opened::Then::Ask)
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_links_open_pages() {
        use serde_json::json;
        assert_eq!(page_link("glyph://update"), Some(json!({ "settings": "about" })));
        assert_eq!(page_link("glyph://profile/ida_m"), Some(json!({ "profile": "ida_m" })));
        assert_eq!(page_link("glyph://open/"), Some(json!({})));
        assert_eq!(page_link("glyph://album/AC%2FDC/Back%20in%20Black"), Some(json!({ "album": { "artist": "AC/DC", "title": "Back in Black" } })));
        assert_eq!(page_link("glyph://album/K%C3%A4ptn/Peng%21"), Some(json!({ "album": { "artist": "Käptn", "title": "Peng!" } })));
        for bad in ["glyph://album/x", "glyph://album/x/y/z", "glyph://album/%0A/y", "glyph://album/%ZZ/y", "glyph://nope", "https://glyph.my/update"] {
            assert_eq!(page_link(bad), None, "{bad}");
        }
        assert_eq!(parse_incoming("glyph://update"), Some(IncomingAction::Page(json!({ "settings": "about" }))));
        // Other glyph:// links keep working.
        assert_eq!(parse_incoming("glyph://jam/k7p2qx"), Some(IncomingAction::Jam("K7P2QX".into())));
    }

    #[test]
    fn links_and_invites_parse() {
        use serde_json::json;
        let want = Some(IncomingAction::Page(json!({ "invite": "Ab3_x-9KqZ" })));
        assert_eq!(parse_incoming("glyph://invite/Ab3_x-9KqZ"), want);
        assert_eq!(parse_incoming("https://glyph.my/i/Ab3_x-9KqZ"), want);
        assert_eq!(parse_incoming("https://glyph.my/i/Ab3_x-9KqZ?x=1"), want);
        assert_eq!(parse_incoming(&glyph_protocol::service::url("/i/Ab3_x-9KqZ")), want);
        assert_eq!(invite_code("glyph://invite/../x"), None);
        assert_eq!(invite_code("glyph://invite/"), None);
        assert_eq!(invite_code("https://example.com/i/Ab3_x-9KqZ"), None);

        assert_eq!(request_for_url("glyph://jam/k7p2qx").as_deref(), Some("jam K7P2QX"));
        assert_eq!(request_for_url("https://glyph.my/jam/K7P2QX").as_deref(), Some("jam K7P2QX"));
        assert_eq!(request_for_url("glyph://jam/nope"), None);
        assert_eq!(request_for_url("glyph://invite/Ab3_x-9KqZ").as_deref(), Some("invite Ab3_x-9KqZ"));
        assert_eq!(request_for_url("https://glyph.my/i/Ab3_x-9KqZ?x=1").as_deref(), Some("invite Ab3_x-9KqZ"));
        assert_eq!(request_for_url("glyph://invite/../x"), None);
        assert_eq!(request_for_url("glyph://p/AbC123xy").as_deref(), Some("open https://glyph.my/p/AbC123xy"));
        assert_eq!(request_for_url("https://example.com"), None);
        assert_eq!(request_for_url("glyph://plugin/sakura").as_deref(), Some("plugin sakura"));
        assert_eq!(request_for_url("https://glyph.my/plugins/sakura?ref=x").as_deref(), Some("plugin sakura"));
        assert_eq!(request_for_url("glyph://plugin/../x"), None);
        assert_eq!(
            parse_incoming("glyph-shared:listen https://open.spotify.com/track/123 now"),
            Some(IncomingAction::Shared("https://open.spotify.com/track/123".into()))
        );
        assert_eq!(
            parse_incoming("glyph-file:/data/opened/a.mp3\n/data/opened/b.flac\n"),
            Some(IncomingAction::Files(vec!["/data/opened/a.mp3".into(), "/data/opened/b.flac".into()]))
        );
        assert_eq!(parse_incoming("glyph-file:"), None);
    }
}

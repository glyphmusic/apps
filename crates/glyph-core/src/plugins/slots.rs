//! Slots: fixed places in Glyph where a plugin's code shows its own HTML
//! (`ui.slot`). The UI draws each one in a locked box: a sandboxed frame
//! with its own, empty origin (no access to Glyph's page, cookies, account
//! or network) whose only script is Glyph's small bridge. A press on an
//! element with `data-action` reaches the plugin as a `slot` event; the
//! plugin answers by sending new HTML. The checks here are a first wall;
//! the frame's sandbox and content policy are the real one.

use super::manifest::{valid_key, Text};
use serde::{Deserialize, Serialize};

/// Places a slot can be in.
pub const SLOT_PLACES: &[&str] = &[
    "home.top",
    "home.bottom",
    "shell.top",
    "shell.bottom",
    "queue",
    "list",
    "artist",
    "sidebar",
    "player",
    "now_playing",
    "search",
    "library",
    "page",
    "settings",
];

/// Most slots one plugin may have.
pub const MAX_SLOTS: usize = 8;
/// A slot's HTML at most this big.
pub const MAX_SLOT_HTML: usize = 64 * 1024;

/// One slot a plugin fills (manifest `slots`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotSpec {
    /// 1-40 of `a-z0-9_-`, unique in the plugin.
    pub id: String,
    /// One of [`SLOT_PLACES`].
    pub place: String,
    /// What the slot is, for screen readers and the plugin's details.
    #[serde(default, skip_serializing_if = "Text::is_empty")]
    pub title: Text,
}

/// Tallest a slot in `place` grows (CSS pixels); it is as tall as its content up to this.
pub fn slot_max_height(place: &str) -> u32 {
    match place {
        "player" => 56,
        "shell.top" | "shell.bottom" => 96,
        "queue" => 240,
        "sidebar" => 320,
        _ => 800,
    }
}

/// Things slot HTML may not have: anything that runs, loads, embeds,
/// navigates or submits by itself. Scripts and outside addresses are also
/// blocked by the frame itself.
const SLOT_BANNED: &[&str] = &[
    "<script", "<iframe", "<frame", "<object", "<embed", "<applet", "<link", "<meta", "<base", "<portal", "<form",
    "javascript:", "vbscript:", "@import", "http-equiv", "srcdoc",
];

/// Checks HTML a plugin puts into a slot (`ui.slot`).
pub fn check_slot_html(html: &str) -> Result<(), String> {
    if html.len() > MAX_SLOT_HTML {
        return Err(format!("html may have at most {} KB", MAX_SLOT_HTML / 1024));
    }
    let lower = html.to_ascii_lowercase();
    if let Some(b) = SLOT_BANNED.iter().find(|b| lower.contains(*b)) {
        return Err(format!("html may not use {b} (slots show HTML and CSS only; buttons talk to the plugin with data-action)"));
    }
    if html.contains('\0') {
        return Err("html may not contain NUL characters".into());
    }
    Ok(())
}

impl SlotSpec {
    pub(super) fn validate(&self, has_page: bool) -> Result<(), String> {
        if !valid_key(&self.id) {
            return Err(format!("slots: id \"{}\" must be 1-40 of a-z, 0-9, _ and -", self.id));
        }
        if self.place == "page" && !has_page {
            return Err(format!("slots: \"{}\" is on the plugin's page, which needs a \"page\"", self.id));
        }
        if self.title.longest() > 40 || !self.title.langs_ok() {
            return Err(format!("slots: the title of \"{}\" may have 40 characters and two-letter language codes", self.id));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_html_runs_and_loads_nothing() {
        assert!(check_slot_html("<style>.b{color:var(--accent)}</style><button data-action=\"save\">Save</button>").is_ok());
        for bad in [
            "<script>alert(1)</script>",
            "<SCRIPT src=x></SCRIPT>",
            "<iframe src=https://x>",
            "<meta http-equiv=refresh content=\"0;url=https://x\">",
            "<a href=\"javascript:alert(1)\">x</a>",
            "<style>@import url(https://x/a.css)</style>",
            "<form action=https://x><input></form>",
            "<base href=https://x/>",
            "<object data=x>",
        ] {
            assert!(check_slot_html(bad).is_err(), "{bad}");
        }
        assert!(check_slot_html(&"a".repeat(MAX_SLOT_HTML + 1)).is_err());
        assert_eq!(slot_max_height("player"), 56);
    }
}

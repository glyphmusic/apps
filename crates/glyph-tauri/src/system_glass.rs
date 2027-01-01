//! Lets the page use the glass of macOS 26 (`-apple-visual-effect`, see
//! glyph-ui/src/lib/glass/system.css). WebKit offers it only with a private
//! preference, and only when it is set before the webview exists.

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{msg_send, sel, MainThreadMarker};
use objc2_web_kit::WKWebViewConfiguration;

/// None: this WebKit has no such switch. The page then keeps its own glass.
pub fn configuration() -> Option<Retained<WKWebViewConfiguration>> {
    let mtm = MainThreadMarker::new()?;
    unsafe {
        let config = WKWebViewConfiguration::new(mtm);
        let preferences = config.preferences();
        if !preferences.respondsToSelector(sel!(_setUseSystemAppearance:)) {
            return None;
        }
        let _: () = msg_send![&*preferences, _setUseSystemAppearance: true];
        Some(config)
    }
}

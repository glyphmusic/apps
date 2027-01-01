//! iOS WKWebView shell entry point. Runs the shared `glyph-app` controller,
//! Tokio runtime, `glyph-core` and `glyph-audio`, while the Svelte UI lives
//! in the native app (`mobile/ios`).

#[cfg(not(target_os = "ios"))]
pub fn glyph_ios_host_only() {}

#[cfg(target_os = "ios")]
mod ios;

#[cfg(target_os = "ios")]
pub use ios::*;

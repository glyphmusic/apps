//! Maps internal `anyhow::Error` chains to canonical `GX-AREA-NNN` codes,
//! preserving explicit server codes (`ServerError::error_code`) over generic
//! client-side fallbacks.

use crate::provider::ProviderError;
use crate::server_client::ServerError;
use glyph_errors::{codes, GlyphError};

/// Resolves the most specific `GX-AREA-NNN` error code for an `anyhow::Error`.
///
/// Precedence:
/// 1. Explicit [`GlyphError`] in the error chain.
/// 2. Explicit [`ServerError`] (`error_code` returned by the server).
/// 3. Any `GX-AREA-NNN` already embedded in the error message.
/// 4. Typed lower-level errors (`reqwest::Error`, `std::io::Error`, `ProviderError`).
/// 5. Domain message matching for known Glyph error conditions.
/// 6. Caller-provided domain `fallback` code.
pub fn classify(err: &anyhow::Error, fallback: &'static str) -> String {
    if let Some(ge) = err.downcast_ref::<GlyphError>() {
        return ge.code().to_string();
    }
    if let Some(se) = err.downcast_ref::<ServerError>() {
        return se.error_code.clone();
    }
    let full = format!("{err:#}");
    if let Some(found) = glyph_errors::extract_code(&full) {
        return found;
    }
    if let Some(pe) = err.downcast_ref::<ProviderError>() {
        return match pe {
            ProviderError::Quota => codes::GX_SRC_006,
            ProviderError::Http(_) => codes::GX_SRC_005,
            ProviderError::NotFound => codes::GX_SRC_001,
            ProviderError::Timeout => codes::GX_NET_003,
            ProviderError::Unsupported | ProviderError::Other(_) => codes::GX_SRC_004,
        }
        .to_string();
    }
    if let Some(re) = err.downcast_ref::<reqwest::Error>() {
        if re.is_timeout() {
            return codes::GX_NET_003.to_string();
        }
        if re.is_connect() {
            return codes::GX_NET_002.to_string();
        }
        if re.status().is_some_and(|s| s.as_u16() == 429) {
            return codes::GX_NET_008.to_string();
        }
        return codes::GX_NET_010.to_string();
    }
    if let Some(io) = err.downcast_ref::<std::io::Error>() {
        use std::io::ErrorKind::*;
        let c = match io.kind() {
            NotFound => codes::GX_FS_001,
            PermissionDenied => codes::GX_FS_002,
            TimedOut => codes::GX_NET_003,
            ConnectionRefused | ConnectionReset | ConnectionAborted | NotConnected | BrokenPipe => {
                codes::GX_NET_010
            }
            WriteZero => codes::GX_FS_003,
            _ => codes::GX_FS_005,
        };
        return c.to_string();
    }
    classify_message(&full, fallback).to_string()
}

// The decoder and demuxer can wrap a failed read as an open or format error.
// Look for the inner transport failure before matching those outer messages.
fn audio_failure(m: &str) -> Option<&'static str> {
    let status = m.split_once("http ")
        .and_then(|(_, tail)| tail.split_whitespace().next()?.parse::<u16>().ok())
        .or_else(|| {
            if m.contains("403 forbidden") { Some(403) }
            else if m.contains("401 unauthorized") { Some(401) }
            else { None }
        });
    if let Some(status) = status {
        return Some(match status {
            401 => codes::GX_PLAY_025,
            403 => codes::GX_PLAY_026,
            404 | 410 => codes::GX_PLAY_027,
            408 => codes::GX_PLAY_034,
            416 => codes::GX_PLAY_030,
            429 => codes::GX_PLAY_028,
            500..=599 => codes::GX_PLAY_029,
            _ => codes::GX_PLAY_010,
        });
    }
    if m.contains("timed out") || m.contains("timeout") {
        return Some(codes::GX_PLAY_034);
    }
    if m.contains("incomplete full audio") || m.contains("incomplete audio byte range")
        || m.contains("interrupted audio byte range") || m.contains("audio response ended before")
        || m.contains("error decoding response body") || m.contains("end of file before message length")
    {
        return Some(codes::GX_PLAY_031);
    }
    if m.contains("content-range") || m.contains("audio length changed") || m.contains("wrong byte range") {
        return Some(codes::GX_PLAY_011);
    }
    if m.contains("unexpected audio response status") { return Some(codes::GX_PLAY_010); }
    if m.contains("unexpected end of audio") { return Some(codes::GX_PLAY_032); }
    if m.contains("stream ended before first audio packet") { return Some(codes::GX_PLAY_033); }
    if m.contains("cannot start decoder") { return Some(codes::GX_PLAY_035); }
    if m.contains("decoder reset required") { return Some(codes::GX_PLAY_004); }
    None
}

/// Classifies a plain error message string into a specific `GX-AREA-NNN` code.
pub fn classify_message(msg: &str, fallback: &'static str) -> &'static str {
    if let Some(code) = glyph_errors::extract_code(msg) {
        if let Some(spec) = glyph_errors::lookup(&code) {
            return spec.code;
        }
    }
    let m = msg.to_ascii_lowercase();

    if m.contains("github") { return codes::GX_UPD_003; }

    // Playback & audio
    if m.contains("no audio output device") { return codes::GX_PLAY_006; }
    if m.contains("output is not responding") { return codes::GX_PLAY_007; }
    if m.contains("audio output not available") { return codes::GX_PLAY_008; }
    if fallback.starts_with("GX-PLAY-") || m.contains("cannot open stream") || m.contains("stream error") {
        if let Some(code) = audio_failure(&m) {
            return code;
        }
    }
    if m.contains("unsupported audio format") { return codes::GX_PLAY_002; }
    if m.contains("unsupported codec") { return codes::GX_PLAY_003; }
    if m.contains("decode error") { return codes::GX_PLAY_004; }
    if m.contains("cannot open stream") { return codes::GX_PLAY_001; }
    if m.contains("stream error") || m.contains("read error") { return codes::GX_PLAY_005; }
    if m.contains("has no embed player") { return codes::GX_PLAY_016; }
    if m.contains("mini-player unavailable") { return codes::GX_PLAY_017; }
    if m.contains("embed error") { return codes::GX_PLAY_018; }
    if m.contains("no preview available") { return codes::GX_PLAY_019; }
    if m.contains("no playable mp4 video") { return codes::GX_PLAY_021; }

    // Sources & resolver
    if msg.contains(crate::ERR_NOT_ON_YOUTUBE) { return codes::GX_SRC_002; }
    if msg.contains(crate::ERR_YOUTUBE_FAILED) { return codes::GX_SRC_003; }
    if m.contains("yt-dlp did not respond") { return codes::GX_SRC_009; }
    if m.contains("yt-dlp returned no") || m.contains("yt-dlp selected no audio") { return codes::GX_SRC_010; }
    if m.contains("unexpected stream url") { return codes::GX_SRC_012; }
    if m.contains("native youtube search paused") { return codes::GX_SRC_013; }
    if m.contains("video unavailable") || m.contains("mismatched video id") || m.contains("invalid video id") {
        return codes::GX_SRC_019;
    }

    // Library & local files
    if m.contains("library file is corrupt") { return codes::GX_LIB_001; }
    if m.contains("not a glyph taste file") || m.contains("no taste data") { return codes::GX_LIB_010; }
    if m.contains("not an audio file") || m.contains("unsupported audio file") { return codes::GX_FS_004; }

    // Import & migration
    if m.contains("not a supported playlist link") { return codes::GX_IMP_001; }
    if m.contains("list is private") { return codes::GX_IMP_002; }
    if m.contains("does not exist") && m.contains("list") { return codes::GX_IMP_003; }
    if m.contains("not a glyph playlist code") || m.contains("playlist code too large") { return codes::GX_IMP_013; }
    if m.contains("unrecognised spotify json") || m.contains("empty csv") || m.contains("no track name column") {
        return codes::GX_IMP_012;
    }
    if m.contains("no songs found in text file") || m.contains("no song or playlist links found") {
        return codes::GX_IMP_017;
    }
    if m.contains("playlists may contain at most") { return codes::GX_IMP_009; }
    if m.contains("update the glyph server") { return codes::GX_IMP_010; }

    // Account / Sync / Auth
    if m.contains("no data key on this device") { return codes::GX_SYNC_005; }
    if m.contains("does not have the current data key") { return codes::GX_SYNC_006; }
    if m.contains("account refresh is taking too long") { return codes::GX_SYNC_009; }
    if m.contains("bad pairing message") { return codes::GX_AUTH_011; }
    if m.contains("protected servers require https") || m.contains("use https for a protected server") {
        return codes::GX_AUTH_022;
    }
    if m.contains("credential store") || m.contains("server credential") { return codes::GX_AUTH_023; }
    if m.contains("profile image") { return codes::GX_SYNC_011; }

    // Jam & Devices
    if m.contains("jam live:") { return codes::GX_JAM_012; }
    if m.contains("not a jam code") { return codes::GX_JAM_001; }
    if m.contains("your own jam") { return codes::GX_JAM_008; }
    if m.contains("playback live:") { return codes::GX_DEV_004; }
    if m.contains("did not confirm the command in time") { return codes::GX_DEV_002; }
    if m.contains("confirm support for acknowledgements") { return codes::GX_DEV_003; }
    if m.contains("airplay") && (m.contains("password") || m.contains("pairing")) { return codes::GX_DEV_008; }
    if m.contains("airplay") { return codes::GX_DEV_007; }
    if m.contains("cast device") || m.starts_with("cast:") { return codes::GX_DEV_009; }
    if m.contains("upnp error") { return codes::GX_DEV_010; }
    if m.contains("mpd") { return codes::GX_DEV_011; }

    // Downloads
    if m.contains("refusing non-https download") || m.contains("unusable source file") { return codes::GX_DL_006; }
    if m.contains("document instead of audio") || m.contains("download cut off") || m.contains("empty file") {
        return codes::GX_DL_007;
    }
    if m.contains("file too large") { return codes::GX_DL_008; }

    // Updates
    if m.contains("sha-256 mismatch") { return codes::GX_UPD_008; }
    if m.contains("release is not signed") || m.contains("no checksum manifest") { return codes::GX_UPD_007; }
    if m.contains("update refused") || m.contains("signature") { return codes::GX_UPD_009; }
    if m.contains("managed by a package manager") { return codes::GX_UPD_005; }
    if m.contains("no asset for ") { return codes::GX_UPD_006; }
    if m.contains("archive does not contain") { return codes::GX_UPD_011; }
    if m.contains("package installer") { return codes::GX_UPD_012; }
    if m.contains("github answered") { return codes::GX_UPD_003; }
    if m.contains("no update available") { return codes::GX_UPD_004; }
    if m.contains("update is unreasonably large") || m.contains("update download") { return codes::GX_UPD_010; }

    // Plugins & backgrounds
    if m.contains("github rate limit") { return codes::GX_PLG_002; }
    if m.contains("plugin catalog") { return codes::GX_PLG_001; }
    if m.contains("plugins not ready") { return codes::GX_PLG_003; }
    if m.contains("not a .zip") || m.contains("glyph-plugin.json") || m.contains("more than one plugin") {
        return codes::GX_PLG_004;
    }
    if m.contains("webassembly") || m.contains("plugin code is larger") { return codes::GX_PLG_005; }
    if m.contains("already uses the id") { return codes::GX_PLG_006; }
    if m.contains("plugin was stopped") { return codes::GX_PLG_007; }
    if m.contains("private or reserved network") || m.contains("belongs to a glyph server") {
        return codes::GX_PLG_009;
    }
    if m.contains("combined plugin call limit") { return codes::GX_PLG_010; }
    if m.contains("style sheet") || m.contains("theme.") { return codes::GX_PLG_011; }
    if m.contains("only png, jpeg and webp") || m.contains("picture must be smaller") || m.contains("at most") && m.contains("pictures") {
        return codes::GX_PLG_014;
    }

    // Config & network
    if m.contains("config.toml") { return codes::GX_CFG_001; }
    if m.contains("not glyph settings") || m.contains("settings from a newer") || m.contains("settings too large") {
        return codes::GX_CFG_003;
    }
    if m.contains("equalizer code") { return codes::GX_CFG_004; }
    if m.contains("not supported on this platform") || m.contains("desktop-only") || m.contains("not supported here") {
        return codes::GX_CFG_005;
    }
    if m.contains("unsupported link") { return codes::GX_CFG_007; }
    if m.contains("incompatible server protocol") { return codes::GX_NET_006; }
    if m.contains("dns") { return codes::GX_NET_004; }
    if m.contains("certificate") || m.contains("tls") { return codes::GX_NET_005; }
    if m.contains("timed out") || m.contains("timeout") { return codes::GX_NET_003; }
    if m.contains("backend_offline") { return codes::GX_NET_002; }

    fallback
}

/// Formats an `anyhow::Error` with its canonical `GX-AREA-NNN` code appended.
pub fn format_coded(err: &anyhow::Error, fallback: &'static str) -> String {
    let code = classify(err, fallback);
    glyph_errors::append_code(format!("{err:#}"), &code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_server_and_domain_errors() {
        let err = anyhow::Error::new(ServerError {
            status: 503,
            code: "provider_unavailable".into(),
            error_code: codes::GX_SRV_021.into(),
            message: "proxy failed".into(),
            retry_after_s: None,
        });
        assert_eq!(classify(&err, codes::GX_PLAY_012), codes::GX_SRV_021);
        assert_eq!(
            classify_message("SHA-256 mismatch; update discarded", codes::GX_UPD_001),
            codes::GX_UPD_008
        );
        assert_eq!(
            classify_message("no audio output device: none", codes::GX_PLAY_012),
            codes::GX_PLAY_006
        );
        for (detail, code) in [
            ("cannot open stream: HTTP 403 Forbidden", codes::GX_PLAY_026),
            ("stream error: HTTP 401 Unauthorized", codes::GX_PLAY_025),
            ("stream error: HTTP 401 Unauthorized (GX-AUTH-002)", codes::GX_AUTH_002),
            ("unsupported audio format: HTTP 502 (GX-CMP-009)", codes::GX_CMP_009),
            ("read error: incomplete audio byte range", codes::GX_PLAY_031),
            ("stream error: unexpected end of audio at 49s", codes::GX_PLAY_032),
            ("cannot open stream: audio request timed out", codes::GX_PLAY_034),
        ] {
            assert_eq!(classify_message(detail, codes::GX_PLAY_012), code, "{detail}");
        }
        assert_eq!(classify_message("HTTP 403 Forbidden", codes::GX_IMP_004), codes::GX_IMP_004);
        assert_eq!(
            classify_message("Song not found on YouTube.", codes::GX_SRC_004),
            codes::GX_SRC_002
        );
    }
}

//! Canonical Glyph error codes (`GX-AREA-NNN`) and the [`GlyphError`] type.
//!
//! All user-visible errors across Glyph apps, server, Companion, and r-dlp
//! share the catalog defined in `catalog.json` (compiled into [`CATALOG`]).

pub mod catalog;

use std::borrow::Cow;
use std::fmt;

pub use catalog::{codes, from_legacy_api_code, Area, ErrorSpec, CATALOG, DOCS_BASE_URL};

/// Structured Glyph error carrying a stable `GX-AREA-NNN` code and optional
/// diagnostic detail.
///
/// `Display` formats as `Title (GX-AREA-NNN)` so human-readable messages always
/// end with their code while keeping diagnostics separate in [`GlyphError::detail`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GlyphError {
    pub code: Cow<'static, str>,
    #[cfg_attr(feature = "serde", serde(default, skip_serializing_if = "Option::is_none"))]
    pub detail: Option<String>,
}

impl GlyphError {
    /// Creates a new error from a static catalog code (e.g. `codes::GX_PLAY_012`).
    pub fn new(code: &'static str) -> Self {
        Self {
            code: Cow::Borrowed(code),
            detail: None,
        }
    }

    /// Creates an error from a static code with an attached diagnostic detail.
    pub fn with_detail(code: &'static str, detail: impl Into<String>) -> Self {
        let d = detail.into();
        Self {
            code: Cow::Borrowed(code),
            detail: if d.trim().is_empty() { None } else { Some(d) },
        }
    }

    /// Creates an error from a dynamic code (for example, a `GX-*` code
    /// returned by a newer Glyph server).
    pub fn from_code(code: impl Into<String>, detail: Option<String>) -> Self {
        let raw = code.into();
        let norm = normalize_code(&raw).unwrap_or_else(|| codes::GX_NET_010.to_string());
        Self {
            code: Cow::Owned(norm),
            detail: detail.filter(|s| !s.trim().is_empty()),
        }
    }

    /// Returns the uppercase `GX-AREA-NNN` code.
    pub fn code(&self) -> &str {
        self.code.as_ref()
    }

    /// Returns the catalog specification if this code is known to this build.
    pub fn spec(&self) -> Option<&'static ErrorSpec> {
        lookup(self.code())
    }

    /// Returns the short human title from the catalog (or the detail / code if unknown).
    pub fn title(&self) -> &str {
        if let Some(s) = self.spec() {
            s.title
        } else if let Some(d) = self.detail.as_deref() {
            d
        } else {
            self.code()
        }
    }

    /// Returns the optional diagnostic detail.
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }

    /// Returns the documentation URL (`https://docs.glyph.my/help/error-codes#gx-...`).
    pub fn docs_url(&self) -> String {
        docs_url(self.code())
    }

    /// Formats title, detail (if any), and code for technical logs or detail panes.
    pub fn format_with_detail(&self) -> String {
        match self.detail.as_deref() {
            Some(d) if !d.is_empty() && d != self.title() => {
                format!("{}: {} ({})", self.title(), d, self.code())
            }
            _ => self.to_string(),
        }
    }
}

impl fmt::Display for GlyphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.title(), self.code())
    }
}

impl std::error::Error for GlyphError {}

impl From<std::io::Error> for GlyphError {
    fn from(err: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        let code = match err.kind() {
            NotFound => codes::GX_FS_001,
            PermissionDenied => codes::GX_FS_002,
            TimedOut => codes::GX_NET_003,
            ConnectionRefused | ConnectionReset | ConnectionAborted | NotConnected | BrokenPipe => {
                codes::GX_NET_010
            }
            WriteZero => codes::GX_FS_003,
            _ => codes::GX_FS_005,
        };
        Self::with_detail(code, err.to_string())
    }
}

#[cfg(feature = "serde_json")]
impl From<serde_json::Error> for GlyphError {
    fn from(err: serde_json::Error) -> Self {
        Self::with_detail(codes::GX_CFG_001, err.to_string())
    }
}

#[cfg(feature = "reqwest")]
impl From<reqwest::Error> for GlyphError {
    fn from(err: reqwest::Error) -> Self {
        let code = if err.is_timeout() {
            codes::GX_NET_003
        } else if err.is_connect() {
            codes::GX_NET_002
        } else if let Some(st) = err.status() {
            match st.as_u16() {
                429 => codes::GX_NET_008,
                401 => codes::GX_AUTH_001,
                403 => codes::GX_AUTH_019,
                404 => codes::GX_SRV_002,
                500..=599 => codes::GX_SRV_012,
                _ => codes::GX_NET_010,
            }
        } else {
            codes::GX_NET_010
        };
        Self::with_detail(code, err.to_string())
    }
}

/// Validates and normalizes a Glyph error code (`GX-AREA-NNN`) to uppercase.
pub fn normalize_code(input: &str) -> Option<String> {
    let s = input.trim();
    let bytes = s.as_bytes();
    if bytes.len() < 9 || bytes.len() > 11 {
        return None;
    }
    let upper = s.to_ascii_uppercase();
    let mut parts = upper.split('-');
    let prefix = parts.next()?;
    let area = parts.next()?;
    let num = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if prefix != "GX" {
        return None;
    }
    if !(2..=4).contains(&area.len()) || !area.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    if num.len() != 3 || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(upper)
}

/// Looks up an [`ErrorSpec`] by code (case-insensitive).
pub fn lookup(code: &str) -> Option<&'static ErrorSpec> {
    let norm = normalize_code(code)?;
    CATALOG.iter().find(|spec| spec.code == norm)
}

/// Formats a code in lowercase for UI display (`gx-play-012`).
pub fn display_code(code: &str) -> String {
    code.trim().to_ascii_lowercase()
}

/// Builds the documentation link (`https://docs.glyph.my/help/error-codes#gx-...`).
pub fn docs_url(code: &str) -> String {
    format!("{DOCS_BASE_URL}#{}", display_code(code))
}

/// Extracts the first `GX-AREA-NNN` code appearing inside an arbitrary message.
pub fn extract_code(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i + 9 <= len {
        let is_prefix = (bytes[i] == b'G' || bytes[i] == b'g')
            && (bytes[i + 1] == b'X' || bytes[i + 1] == b'x')
            && bytes[i + 2] == b'-';
        let boundary_before = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if is_prefix && boundary_before {
            // Try area lengths 2..=4 followed by '-' and 3 digits.
            for area_len in (2..=4).rev() {
                let end = i + 3 + area_len + 1 + 3;
                if end <= len {
                    let boundary_after = end == len || !bytes[end].is_ascii_alphanumeric();
                    if boundary_after {
                        if let Some(norm) = normalize_code(&text[i..end]) {
                            return Some(norm);
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Appends ` ({code})` to a message unless it already carries a `GX-*` code.
pub fn append_code(message: impl AsRef<str>, code: &str) -> String {
    let msg = message.as_ref().trim();
    if extract_code(msg).is_some() {
        return msg.to_string();
    }
    let norm = normalize_code(code).unwrap_or_else(|| code.trim().to_ascii_uppercase());
    if msg.is_empty() {
        norm
    } else {
        format!("{msg} ({norm})")
    }
}

/// Resolves a server HTTP status and `ApiError` fields into a canonical `GX-*` code.
///
/// Prefers an explicit `GX-*` code returned by the server (`explicit_gx` or `api_code`),
/// then maps known legacy snake_case server codes, then falls back to HTTP status.
pub fn from_api_error(
    status: u16,
    api_code: &str,
    explicit_gx: Option<&str>,
) -> Cow<'static, str> {
    if let Some(raw) = explicit_gx {
        if let Some(norm) = normalize_code(raw) {
            return Cow::Owned(norm);
        }
    }
    if let Some(norm) = normalize_code(api_code) {
        return Cow::Owned(norm);
    }
    if let Some(mapped) = from_legacy_api_code(api_code) {
        return Cow::Borrowed(mapped);
    }
    let fallback = match status {
        400 => codes::GX_SRV_001,
        401 => codes::GX_AUTH_001,
        403 => codes::GX_AUTH_019,
        404 => codes::GX_SRV_002,
        405 => codes::GX_SRV_003,
        413 => codes::GX_SRV_004,
        416 => codes::GX_SRV_022,
        426 => codes::GX_UPD_002,
        429 => codes::GX_SRV_005,
        501 => codes::GX_SRV_014,
        502 => codes::GX_SRV_011,
        503 => codes::GX_SRV_009,
        500..=599 => codes::GX_SRV_012,
        _ => codes::GX_NET_010,
    };
    Cow::Borrowed(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn catalog_has_no_duplicates_and_valid_schema() {
        let mut seen = HashSet::new();
        let mut last_num: HashMap<Area, u32> = HashMap::new();
        assert!(CATALOG.len() >= 150, "expected rich catalog");

        for spec in CATALOG {
            let norm = normalize_code(spec.code).expect("valid GX-AREA-NNN format");
            assert_eq!(norm, spec.code, "code must be uppercase");
            assert!(seen.insert(spec.code), "duplicate code {}", spec.code);

            let parts: Vec<&str> = spec.code.split('-').collect();
            assert_eq!(parts[1], spec.area.as_str(), "area mismatch on {}", spec.code);
            let num: u32 = parts[2].parse().expect("numeric code");
            let prev = last_num.get(&spec.area).copied().unwrap_or(0);
            assert!(num > prev, "codes in {:?} must be strictly sorted", spec.area);
            last_num.insert(spec.area, num);

            assert_eq!(spec.docs_anchor, spec.code.to_ascii_lowercase());
            assert!(!spec.title.is_empty());
            assert!(!spec.what_happened.is_empty());
            assert!(!spec.what_to_do.is_empty());
            assert!(!spec.when_to_report.is_empty());
            assert_eq!(lookup(spec.code), Some(spec));
            assert_eq!(lookup(&spec.code.to_ascii_lowercase()), Some(spec));
        }

        for area in Area::ALL {
            assert!(
                last_num.contains_key(area),
                "area {:?} has no codes in catalog",
                area
            );
        }
    }

    #[test]
    fn display_and_extract_roundtrip() {
        let err = GlyphError::with_detail(codes::GX_PLAY_012, "buffer underrun");
        assert_eq!(err.to_string(), "Song could not be loaded (GX-PLAY-012)");
        assert_eq!(
            err.format_with_detail(),
            "Song could not be loaded: buffer underrun (GX-PLAY-012)"
        );
        assert_eq!(
            err.docs_url(),
            "https://docs.glyph.my/help/error-codes#gx-play-012"
        );
        assert_eq!(
            extract_code(&err.to_string()).as_deref(),
            Some("GX-PLAY-012")
        );
        assert_eq!(
            extract_code("Something failed · gx-sync-003").as_deref(),
            Some("GX-SYNC-003")
        );
        assert_eq!(extract_code("no code here"), None);
    }

    #[test]
    fn api_error_resolution_prefers_explicit_server_code() {
        assert_eq!(
            from_api_error(503, "provider_unavailable", Some("GX-SRV-021")),
            "GX-SRV-021"
        );
        assert_eq!(
            from_api_error(426, "app_outdated", None),
            codes::GX_UPD_002
        );
        assert_eq!(
            from_api_error(409, "device_limit", None),
            codes::GX_AUTH_010
        );
        assert_eq!(
            from_api_error(500, "unknown_future_slug", None),
            codes::GX_SRV_012
        );
    }

    #[test]
    fn io_error_conversion() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "missing.toml");
        let ge: GlyphError = io_err.into();
        assert_eq!(ge.code(), codes::GX_FS_001);
        assert!(ge.detail().unwrap().contains("missing.toml"));
    }
}

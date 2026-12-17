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

    /// Returns the documentation URL (`https://errors.glyph.my/gx-...`).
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

/// Shared by the native command layer and direct conversions. Inspect the
/// platform error first where ErrorKind groups distinct failures together.
pub fn io_code(err: &std::io::Error) -> &'static str {
    #[cfg(windows)]
    match err.raw_os_error() {
        Some(39 | 112) => return codes::GX_FS_007,
        Some(1295) => return codes::GX_FS_008, // ERROR_DISK_QUOTA_EXCEEDED
        Some(19) => return codes::GX_FS_009,
        Some(32 | 33 | 1224) => return codes::GX_FS_010,
        Some(223) => return codes::GX_FS_011,
        Some(123 | 161 | 206) => return codes::GX_FS_012,
        Some(15 | 21 | 55 | 1167) => return codes::GX_FS_015,
        Some(4) => return codes::GX_FS_016,
        Some(8 | 14 | 1455) => return codes::GX_FS_017,
        _ => {}
    }
    #[cfg(unix)]
    match err.raw_os_error() {
        Some(6 | 19) => return codes::GX_FS_015,
        Some(23 | 24) => return codes::GX_FS_016,
        _ => {}
    }
    io_kind_code(err.kind())
}

fn io_kind_code(kind: std::io::ErrorKind) -> &'static str {
    use std::io::ErrorKind::*;
    match kind {
        NotFound => codes::GX_FS_001,
        PermissionDenied => codes::GX_FS_002,
        WriteZero => codes::GX_FS_003,
        StorageFull => codes::GX_FS_007,
        QuotaExceeded => codes::GX_FS_008,
        ReadOnlyFilesystem => codes::GX_FS_009,
        ResourceBusy | ExecutableFileBusy => codes::GX_FS_010,
        FileTooLarge => codes::GX_FS_011,
        InvalidFilename => codes::GX_FS_012,
        AlreadyExists => codes::GX_FS_013,
        NotADirectory | IsADirectory => codes::GX_FS_014,
        OutOfMemory => codes::GX_FS_017,
        DirectoryNotEmpty => codes::GX_FS_018,
        CrossesDevices => codes::GX_FS_019,
        TimedOut => codes::GX_NET_003,
        ConnectionRefused => codes::GX_NET_011,
        ConnectionReset | ConnectionAborted | NotConnected | BrokenPipe => codes::GX_NET_012,
        NetworkUnreachable | HostUnreachable | NetworkDown => codes::GX_NET_013,
        _ => codes::GX_FS_005,
    }
}

impl From<std::io::Error> for GlyphError {
    fn from(err: std::io::Error) -> Self {
        Self::with_detail(io_code(&err), err.to_string())
    }
}

#[cfg(feature = "serde_json")]
impl From<serde_json::Error> for GlyphError {
    fn from(err: serde_json::Error) -> Self {
        let code = err.io_error_kind().map(io_kind_code).unwrap_or(codes::GX_CFG_001);
        Self::with_detail(code, err.to_string())
    }
}

#[cfg(feature = "reqwest")]
pub fn request_code(err: &reqwest::Error) -> &'static str {
    use std::error::Error;
    if err.is_timeout() { return codes::GX_NET_003; }
    if err.is_redirect() { return codes::GX_NET_014; }
    if let Some(status) = err.status() {
        return match status.as_u16() {
            429 => codes::GX_NET_008,
            401 => codes::GX_AUTH_001,
            403 => codes::GX_AUTH_019,
            404 => codes::GX_SRV_002,
            408 => codes::GX_NET_003,
            409 => codes::GX_SRV_025,
            504 => codes::GX_SRV_023,
            507 => codes::GX_SRV_024,
            500..=599 => codes::GX_SRV_012,
            _ => codes::GX_NET_010,
        };
    }
    let mut cause = err.source();
    while let Some(e) = cause {
        let message = e.to_string().to_ascii_lowercase();
        if message.contains("dns") || message.contains("lookup address") {
            return codes::GX_NET_004;
        }
        if message.contains("certificate") || message.contains("tls") {
            return codes::GX_NET_005;
        }
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            let code = io_code(io);
            if code.starts_with("GX-NET-") { return code; }
        }
        cause = e.source();
    }
    if err.is_connect() { return codes::GX_NET_002; }
    if err.is_decode() { return codes::GX_NET_015; }
    codes::GX_NET_010
}

#[cfg(feature = "reqwest")]
impl From<reqwest::Error> for GlyphError {
    fn from(err: reqwest::Error) -> Self {
        Self::with_detail(request_code(&err), err.without_url().to_string())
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

/// Builds the documentation link (`https://errors.glyph.my/gx-...`).
pub fn docs_url(code: &str) -> String {
    format!("{DOCS_BASE_URL}/{}", display_code(code))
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
                        if let Some(norm) = text.get(i..end).and_then(normalize_code) {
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
        408 => codes::GX_NET_003,
        409 => codes::GX_SRV_025,
        413 => codes::GX_SRV_004,
        416 => codes::GX_SRV_022,
        426 => codes::GX_UPD_002,
        429 => codes::GX_SRV_005,
        501 => codes::GX_SRV_014,
        502 => codes::GX_SRV_011,
        503 => codes::GX_SRV_009,
        504 => codes::GX_SRV_023,
        507 => codes::GX_SRV_024,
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
            "https://errors.glyph.my/gx-play-012"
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
        use std::io::ErrorKind::*;
        for (kind, expected) in [
            (StorageFull, codes::GX_FS_007), (QuotaExceeded, codes::GX_FS_008),
            (ReadOnlyFilesystem, codes::GX_FS_009), (OutOfMemory, codes::GX_FS_017),
            (ConnectionReset, codes::GX_NET_012), (WriteZero, codes::GX_FS_003),
        ] {
            assert_eq!(io_code(&kind.into()), expected);
        }
        #[cfg(windows)]
        for (raw, expected) in [(112, codes::GX_FS_007), (32, codes::GX_FS_010), (1295, codes::GX_FS_008)] {
            assert_eq!(io_code(&std::io::Error::from_raw_os_error(raw)), expected);
        }
        assert_eq!(from_api_error(507, "", None), codes::GX_SRV_024);
        assert_eq!(from_api_error(507, "account_full", None), codes::GX_SYNC_002);
    }
}

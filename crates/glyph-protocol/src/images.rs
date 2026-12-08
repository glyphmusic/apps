//! Canonical 3-tier (`low`, `medium`, `high`) image URL derivation shared by
//! the server and native apps.
//!
//! Every image shown in Glyph (track covers, album covers, artist portraits,
//! artist banners) can be delivered across three quality tiers:
//! - `low`: fast tiny preview (~150-250 px; banners ~480 px) shown immediately
//!   and used exclusively when Data Saver is enabled.
//! - `medium`: crisp intermediate tier (~480-544 px; banners ~1060 px) loaded
//!   next for fast visual clarity before the full asset finishes decoding.
//! - `high`: full-resolution artwork (~1000 px covers/portraits, ~2560 px
//!   banners) swapped in seamlessly once decoded.

use serde::{Deserialize, Serialize};

/// A three-tier (`low` -> `medium` -> `high`) set of URLs for the same image.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImageVariants {
    pub low: String,
    #[serde(default)]
    pub medium: String,
    pub high: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tier {
    Low,
    Medium,
    High,
}

/// Returns the best available high-resolution URL for known music/image CDNs.
/// Unknown hosts are returned unchanged.
pub fn high_quality_url(url: &str) -> String {
    transform_maybe_upstream(url, |inner| transform_tier(inner, Tier::High, false))
}

/// Returns a medium-resolution (~480-544 px) URL for known music/image CDNs
/// (covers and portraits). Unknown hosts are returned unchanged.
pub fn medium_quality_url(url: &str) -> String {
    transform_maybe_upstream(url, |inner| transform_tier(inner, Tier::Medium, false))
}

/// Returns a medium-resolution (~1060 px wide) URL for wide artist banners.
pub fn medium_banner_url(url: &str) -> String {
    transform_maybe_upstream(url, |inner| transform_tier(inner, Tier::Medium, true))
}

/// Returns a small, fast-loading (~150-250 px) URL for known music/image CDNs
/// (covers and portraits). Unknown hosts are returned unchanged.
pub fn low_quality_url(url: &str) -> String {
    transform_maybe_upstream(url, |inner| transform_tier(inner, Tier::Low, false))
}

/// Returns a small, fast-loading (~480 px wide) URL for wide artist banners.
pub fn low_banner_url(url: &str) -> String {
    transform_maybe_upstream(url, |inner| transform_tier(inner, Tier::Low, true))
}

/// Returns all three quality tier URLs for a cover or artist portrait.
pub fn variants_for(url: &str) -> ImageVariants {
    ImageVariants {
        low: low_quality_url(url),
        medium: medium_quality_url(url),
        high: high_quality_url(url),
    }
}

/// Returns all three quality tier URLs for a wide artist banner.
pub fn banner_variants_for(url: &str) -> ImageVariants {
    ImageVariants {
        low: low_banner_url(url),
        medium: medium_banner_url(url),
        high: high_quality_url(url),
    }
}

/// Unwraps `/v1/upstream?url=...` if present, applies `f` to the inner target,
/// and re-encodes the `url` query parameter while keeping other query params.
fn transform_maybe_upstream(url: &str, f: impl Fn(&str) -> String) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return f(url);
    };
    if !base.ends_with("/v1/upstream") {
        return f(url);
    }
    let mut changed = false;
    let mut out_pairs = Vec::new();
    for pair in query.split('&') {
        if let Some(raw_val) = pair.strip_prefix("url=") {
            let decoded = percent_decode(raw_val);
            let next = f(&decoded);
            changed = true;
            out_pairs.push(format!("url={}", percent_encode(&next)));
        } else {
            out_pairs.push(pair.to_string());
        }
    }
    if changed {
        format!("{base}?{}", out_pairs.join("&"))
    } else {
        f(url)
    }
}

fn host_of(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.split('@').next_back()?;
    let host = host.split(':').next()?;
    (!host.is_empty()).then_some(host)
}

fn host_is(host: &str, suffix: &str) -> bool {
    host.eq_ignore_ascii_case(suffix)
        || (host.len() > suffix.len()
            && host[host.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
            && host.as_bytes()[host.len() - suffix.len() - 1] == b'.')
}

fn transform_tier(url: &str, tier: Tier, banner: bool) -> String {
    let Some(host) = host_of(url) else {
        return url.to_string();
    };

    // Deezer CDN: 250x250 (low) / 500x500 (medium) / 1000x1000 (high).
    if host_is(host, "dzcdn.net") || host_is(host, "deezer.com") {
        let target = match tier {
            Tier::Low => "250x250",
            Tier::Medium => "500x500",
            Tier::High => "1000x1000",
        };
        let mut u = url.to_string();
        for dim in ["56x56", "120x120", "250x250", "500x500", "1000x1000"] {
            if dim == target {
                continue;
            }
            let dash = format!("/{dim}-");
            if u.contains(&dash) {
                u = u.replace(&dash, &format!("/{target}-"));
                break;
            }
            let jpg = format!("/{dim}.jpg");
            if u.contains(&jpg) {
                u = u.replace(&jpg, &format!("/{target}.jpg"));
                break;
            }
        }
        return u;
    }

    // Spotify CDN:
    // - Albums: 300px (low/medium `00001e02`) / 640px (high `0000b273`).
    // - Artists: 160px (low `0000f178`) / 320px (medium `00005174`) / 640px (high `0000e5eb`).
    if host_is(host, "scdn.co") {
        let album_target = match tier {
            Tier::Low | Tier::Medium => "ab67616d00001e02",
            Tier::High => "ab67616d0000b273",
        };
        for code in ["ab67616d00004851", "ab67616d00001e02", "ab67616d0000b273"] {
            if url.contains(code) {
                return if code == album_target {
                    url.to_string()
                } else {
                    url.replace(code, album_target)
                };
            }
        }
        let artist_target = match tier {
            Tier::Low => "ab6761610000f178",
            Tier::Medium => "ab67616100005174",
            Tier::High => "ab6761610000e5eb",
        };
        for code in ["ab6761610000f178", "ab67616100005174", "ab6761610000e5eb"] {
            if url.contains(code) {
                return if code == artist_target {
                    url.to_string()
                } else {
                    url.replace(code, artist_target)
                };
            }
        }
        return url.to_string();
    }

    // Google / YouTube avatars & banners (yt3.ggpht.com, lh3.googleusercontent.com, ...).
    if host_is(host, "ggpht.com") || host_is(host, "googleusercontent.com") {
        return rewrite_google_size(url, tier, banner);
    }

    // YouTube video thumbnails: mqdefault (low) / hqdefault (medium & high).
    if host_is(host, "ytimg.com") || host_is(host, "youtube.com") {
        let mut u = url.to_string();
        match tier {
            Tier::Low => {
                for big in ["maxresdefault", "sddefault", "hqdefault"] {
                    if u.contains(big) {
                        u = u.replace(big, "mqdefault");
                        break;
                    }
                }
            }
            Tier::Medium | Tier::High => {
                for small in ["/mqdefault.", "/default."] {
                    if u.contains(small) {
                        u = u.replace(small, "/hqdefault.");
                        break;
                    }
                }
            }
        }
        return u;
    }

    // SoundCloud CDN: -t200x200 (low) / -t300x300 (medium) / -t500x500 (high).
    if host_is(host, "sndcdn.com") {
        let target = match tier {
            Tier::Low => "-t200x200.",
            Tier::Medium => "-t300x300.",
            Tier::High => "-t500x500.",
        };
        let mut u = url.to_string();
        for tok in [
            "-t500x500.",
            "-original.",
            "-t300x300.",
            "-t200x200.",
            "-large.",
            "-badge.",
            "-small.",
            "-tiny.",
        ] {
            if u.contains(tok) {
                if tok != target {
                    u = u.replace(tok, target);
                }
                break;
            }
        }
        return u;
    }

    // Apple / iTunes CDN: 200x200bb (low) / 500x500bb (medium) / 1000x1000bb (high).
    if host_is(host, "mzstatic.com") {
        return match tier {
            Tier::Low => rewrite_mzstatic(url, 200, SizeMode::Cap),
            Tier::Medium => rewrite_mzstatic(url, 500, SizeMode::Set),
            Tier::High => rewrite_mzstatic(url, 1000, SizeMode::Floor),
        };
    }

    // Cover Art Archive: /front-250 (low) / /front-500 (medium) / /front (high).
    if host_is(host, "coverartarchive.org") {
        let base = url
            .strip_suffix("/front-1200")
            .or_else(|| url.strip_suffix("/front-500"))
            .or_else(|| url.strip_suffix("/front-250"))
            .or_else(|| url.strip_suffix("/front"));
        if let Some(base) = base {
            return match tier {
                Tier::Low => format!("{base}/front-250"),
                Tier::Medium => format!("{base}/front-500"),
                Tier::High => format!("{base}/front"),
            };
        }
        return url.to_string();
    }

    // Jamendo: width=200 (low) / width=400 (medium) / width=600 (high).
    if host_is(host, "jamendo.com") {
        return match tier {
            Tier::Low => rewrite_query_int(url, "width", 200, SizeMode::Cap),
            Tier::Medium => rewrite_query_int(url, "width", 400, SizeMode::Set),
            Tier::High => rewrite_query_int(url, "width", 600, SizeMode::Floor),
        };
    }

    // Wikimedia Commons thumbnails: cap thumb width for low/medium.
    if host_is(host, "wikimedia.org") && url.contains("/thumb/") {
        return match tier {
            Tier::Low => rewrite_wikimedia_thumb(url, if banner { 480 } else { 240 }),
            Tier::Medium => rewrite_wikimedia_thumb(url, if banner { 960 } else { 500 }),
            // The app keeps at most 1920 px; a 3840 px original is ~2.5 MB.
            Tier::High => rewrite_wikimedia_thumb(url, 1920),
        };
    }

    // Audius (distributed content nodes, matched by filename suffix).
    let square_target = match tier {
        Tier::Low => "/150x150.jpg",
        Tier::Medium => "/480x480.jpg",
        Tier::High => "/1000x1000.jpg",
    };
    for suffix in ["/150x150.jpg", "/480x480.jpg", "/1000x1000.jpg"] {
        if url.ends_with(suffix) {
            return if suffix == square_target {
                url.to_string()
            } else {
                format!("{}{square_target}", &url[..url.len() - suffix.len()])
            };
        }
    }
    let banner_target = match tier {
        Tier::Low | Tier::Medium => "/640x.jpg",
        Tier::High => "/2000x.jpg",
    };
    for suffix in ["/640x.jpg", "/2000x.jpg"] {
        if url.ends_with(suffix) {
            return if suffix == banner_target {
                url.to_string()
            } else {
                format!("{}{banner_target}", &url[..url.len() - suffix.len()])
            };
        }
    }
    url.to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SizeMode {
    Cap,
    Set,
    Floor,
}

impl SizeMode {
    fn apply(self, cur: u32, target: u32) -> u32 {
        match self {
            Self::Cap => cur.min(target),
            Self::Set => target,
            Self::Floor => cur.max(target),
        }
    }
}

/// Rewrites `=s<N>`, `=w<W>-h<H>`, or `=w<W>` trailing parameters on Google image URLs.
fn rewrite_google_size(url: &str, tier: Tier, banner: bool) -> String {
    let (base_no_q, query) = match url.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (url, None),
    };
    let last_slash = base_no_q.rfind('/').map(|i| i + 1).unwrap_or(0);
    let Some(rel_eq) = base_no_q[last_slash..].find('=') else {
        return url.to_string();
    };
    let eq_idx = last_slash + rel_eq;
    let prefix = &base_no_q[..eq_idx + 1];
    let params = &base_no_q[eq_idx + 1..];
    let mut parts: Vec<String> = params.split('-').map(str::to_string).collect();
    let mut modified = false;

    let mut w_idx = None;
    let mut h_idx = None;
    let mut s_idx = None;
    for (i, p) in parts.iter().enumerate() {
        if p.starts_with('s') && p[1..].bytes().all(|b| b.is_ascii_digit()) && p.len() > 1 {
            s_idx = Some(i);
        } else if p.starts_with('w') && p[1..].bytes().all(|b| b.is_ascii_digit()) && p.len() > 1 {
            w_idx = Some(i);
        } else if p.starts_with('h') && p[1..].bytes().all(|b| b.is_ascii_digit()) && p.len() > 1 {
            h_idx = Some(i);
        }
    }

    if let Some(si) = s_idx {
        if let Ok(cur) = parts[si][1..].parse::<u32>() {
            let target = match tier {
                Tier::Low => cur.min(176),
                Tier::Medium => 480,
                Tier::High => cur.max(900),
            };
            if target != cur {
                parts[si] = format!("s{target}");
                modified = true;
            }
        }
    } else if let (Some(wi), Some(hi)) = (w_idx, h_idx) {
        if let (Ok(w), Ok(h)) = (parts[wi][1..].parse::<u32>(), parts[hi][1..].parse::<u32>()) {
            if w == h {
                let target = match tier {
                    Tier::Low => w.min(226),
                    Tier::Medium => 544,
                    Tier::High => w.max(1000),
                };
                if target != w {
                    parts[wi] = format!("w{target}");
                    parts[hi] = format!("h{target}");
                    modified = true;
                }
            }
        }
    } else if let Some(wi) = w_idx {
        if let Ok(cur) = parts[wi][1..].parse::<u32>() {
            let target = match tier {
                Tier::Low => if banner { cur.min(480) } else { cur.min(240) },
                Tier::Medium => if banner { 1060 } else { 544 },
                Tier::High => cur.max(2560),
            };
            if target != cur {
                parts[wi] = format!("w{target}");
                modified = true;
            }
        }
    }

    if !modified {
        return url.to_string();
    }
    let mut out = format!("{prefix}{}", parts.join("-"));
    if let Some(q) = query {
        out.push('?');
        out.push_str(q);
    }
    out
}

/// Rewrites `/<W>x<H>bb.<ext>` in Apple/iTunes `mzstatic.com` URLs.
fn rewrite_mzstatic(url: &str, target: u32, mode: SizeMode) -> String {
    let Some(slash) = url.rfind('/') else {
        return url.to_string();
    };
    let tail = &url[slash + 1..];
    let Some((dim, ext)) = tail.split_once("bb.") else {
        return url.to_string();
    };
    let Some((ws, hs)) = dim.split_once('x') else {
        return url.to_string();
    };
    let (Ok(w), Ok(h)) = (ws.parse::<u32>(), hs.parse::<u32>()) else {
        return url.to_string();
    };
    if w != h {
        return url.to_string();
    }
    let next = mode.apply(w, target);
    if next == w {
        return url.to_string();
    }
    format!("{}/{next}x{next}bb.{ext}", &url[..slash])
}

/// Widths Wikimedia makes thumbnails in; any other width answers 400, and the
/// fallback then downloads the full-size original.
const WIKIMEDIA_STEPS: [u32; 11] = [20, 40, 60, 120, 250, 330, 500, 960, 1280, 1920, 3840];

/// Rewrites `<N>px-` in the last path segment of a Wikimedia thumbnail URL to
/// the smallest allowed width of at least `want` px (never larger than now).
fn rewrite_wikimedia_thumb(url: &str, want: u32) -> String {
    let max_px = WIKIMEDIA_STEPS.iter().copied().find(|w| *w >= want).unwrap_or(3840);
    let Some(slash) = url.rfind('/') else {
        return url.to_string();
    };
    let tail = &url[slash + 1..];
    let Some((num, rest)) = tail.split_once("px-") else {
        return url.to_string();
    };
    let Ok(cur) = num.parse::<u32>() else {
        return url.to_string();
    };
    if cur <= max_px {
        return url.to_string();
    }
    format!("{}/{max_px}px-{rest}", &url[..slash])
}

/// Rewrites an integer query parameter like `width=200`.
fn rewrite_query_int(url: &str, key: &str, target: u32, mode: SizeMode) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return url.to_string();
    };
    let prefix = format!("{key}=");
    let mut changed = false;
    let parts: Vec<String> = query
        .split('&')
        .map(|p| {
            if let Some(val) = p.strip_prefix(&prefix) {
                if let Ok(cur) = val.parse::<u32>() {
                    let next = mode.apply(cur, target);
                    if next != cur {
                        changed = true;
                        return format!("{prefix}{next}");
                    }
                }
            }
            p.to_string()
        })
        .collect();
    if changed {
        format!("{base}?{}", parts.join("&"))
    } else {
        url.to_string()
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() + 16);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deezer_three_tier_variants() {
        let u = "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500-000000-80-0-0.jpg";
        let v = variants_for(u);
        assert_eq!(
            v.low,
            "https://e-cdns-images.dzcdn.net/images/cover/abc/250x250-000000-80-0-0.jpg"
        );
        assert_eq!(
            v.medium,
            "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500-000000-80-0-0.jpg"
        );
        assert_eq!(
            v.high,
            "https://e-cdns-images.dzcdn.net/images/cover/abc/1000x1000-000000-80-0-0.jpg"
        );
        let plain = "https://cdn-images.dzcdn.net/images/artist/abc/1000x1000.jpg";
        assert_eq!(low_quality_url(plain), "https://cdn-images.dzcdn.net/images/artist/abc/250x250.jpg");
        assert_eq!(medium_quality_url(plain), "https://cdn-images.dzcdn.net/images/artist/abc/500x500.jpg");
        assert_eq!(high_quality_url(plain), plain);
    }

    #[test]
    fn spotify_album_and_artist_three_tiers() {
        let album = "https://i.scdn.co/image/ab67616d00001e02deadbeef";
        assert_eq!(high_quality_url(album), "https://i.scdn.co/image/ab67616d0000b273deadbeef");
        assert_eq!(medium_quality_url("https://i.scdn.co/image/ab67616d0000b273deadbeef"), album);
        assert_eq!(low_quality_url("https://i.scdn.co/image/ab67616d0000b273deadbeef"), album);

        let artist = "https://i.scdn.co/image/ab6761610000f178deadbeef";
        assert_eq!(low_quality_url("https://i.scdn.co/image/ab6761610000e5ebdeadbeef"), artist);
        assert_eq!(
            medium_quality_url("https://i.scdn.co/image/ab6761610000e5ebdeadbeef"),
            "https://i.scdn.co/image/ab67616100005174deadbeef"
        );
        assert_eq!(high_quality_url(artist), "https://i.scdn.co/image/ab6761610000e5ebdeadbeef");
    }

    #[test]
    fn google_youtube_avatars_and_banners_three_tiers() {
        let av = "https://yt3.ggpht.com/abc=s176-c-k-c0x00ffffff-no-rj";
        assert_eq!(low_quality_url("https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj"), av);
        assert_eq!(
            medium_quality_url("https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj"),
            "https://yt3.ggpht.com/abc=s480-c-k-c0x00ffffff-no-rj"
        );
        assert_eq!(high_quality_url(av), "https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj");

        let ban = "https://yt3.ggpht.com/ban=w2560-fcrop64=1,0000-no-rj";
        let bv = banner_variants_for(ban);
        assert_eq!(bv.low, "https://yt3.ggpht.com/ban=w480-fcrop64=1,0000-no-rj");
        assert_eq!(bv.medium, "https://yt3.ggpht.com/ban=w1060-fcrop64=1,0000-no-rj");
        assert_eq!(bv.high, "https://yt3.ggpht.com/ban=w2560-fcrop64=1,0000-no-rj");

        let ytm = "https://lh3.googleusercontent.com/xyz=w1000-h1000-l90-rj";
        assert_eq!(low_quality_url(ytm), "https://lh3.googleusercontent.com/xyz=w226-h226-l90-rj");
        assert_eq!(medium_quality_url(ytm), "https://lh3.googleusercontent.com/xyz=w544-h544-l90-rj");
        assert_eq!(high_quality_url(ytm), ytm);
    }

    #[test]
    fn soundcloud_audius_itunes_caa_and_upstream_wrapper() {
        assert_eq!(
            low_quality_url("https://i1.sndcdn.com/art-t500x500.jpg"),
            "https://i1.sndcdn.com/art-t200x200.jpg"
        );
        assert_eq!(
            medium_quality_url("https://i1.sndcdn.com/art-t500x500.jpg"),
            "https://i1.sndcdn.com/art-t300x300.jpg"
        );
        assert_eq!(
            high_quality_url("https://i1.sndcdn.com/art-large.jpg"),
            "https://i1.sndcdn.com/art-t500x500.jpg"
        );
        assert_eq!(
            low_quality_url("https://node.audius.co/content/abc/1000x1000.jpg"),
            "https://node.audius.co/content/abc/150x150.jpg"
        );
        assert_eq!(
            medium_quality_url("https://node.audius.co/content/abc/1000x1000.jpg"),
            "https://node.audius.co/content/abc/480x480.jpg"
        );
        assert_eq!(
            high_quality_url("https://node.audius.co/content/abc/150x150.jpg"),
            "https://node.audius.co/content/abc/1000x1000.jpg"
        );
        assert_eq!(
            low_quality_url("https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg"),
            "https://is1-ssl.mzstatic.com/image/thumb/x/200x200bb.jpg"
        );
        assert_eq!(
            medium_quality_url("https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg"),
            "https://is1-ssl.mzstatic.com/image/thumb/x/500x500bb.jpg"
        );
        assert_eq!(
            high_quality_url("https://is1-ssl.mzstatic.com/image/thumb/x/100x100bb.jpg"),
            "https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg"
        );
        assert_eq!(
            low_quality_url("https://coverartarchive.org/release/123/front"),
            "https://coverartarchive.org/release/123/front-250"
        );
        assert_eq!(
            medium_quality_url("https://coverartarchive.org/release/123/front"),
            "https://coverartarchive.org/release/123/front-500"
        );
        assert_eq!(
            high_quality_url("https://coverartarchive.org/release/123/front-250"),
            "https://coverartarchive.org/release/123/front"
        );
        let proxied = "https://glyph.my/v1/upstream?url=https%3A%2F%2Fe-cdns-images.dzcdn.net%2Fimages%2Fcover%2Fx%2F500x500-000000-80-0-0.jpg";
        assert!(low_quality_url(proxied).contains("250x250"));
        assert!(medium_quality_url(proxied).contains("500x500"));
        assert!(high_quality_url(proxied).contains("1000x1000"));
    }

    #[test]
    fn wikimedia_thumbs_use_allowed_widths() {
        let big = "https://upload.wikimedia.org/wikipedia/commons/thumb/9/92/a.jpg/3840px-a.jpg";
        assert!(low_quality_url(big).ends_with("/250px-a.jpg"));
        assert!(low_banner_url(big).ends_with("/500px-a.jpg"));
        assert!(medium_quality_url(big).ends_with("/500px-a.jpg"));
        assert!(medium_banner_url(big).ends_with("/960px-a.jpg"));
        assert!(high_quality_url(big).ends_with("/1920px-a.jpg"));
        let small = "https://upload.wikimedia.org/wikipedia/commons/thumb/9/92/a.jpg/330px-a.jpg";
        assert_eq!(low_banner_url(small), small);
    }
}

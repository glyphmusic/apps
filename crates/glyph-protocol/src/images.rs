//! Canonical high- and low-quality image URL derivation shared by the server
//! and native apps.
//!
//! Every image shown in Glyph (track covers, album covers, artist portraits,
//! artist banners) can be delivered as a fast low-resolution preview plus a
//! full-resolution image. Data-saver clients only ever request the low variant;
//! standard clients display the low variant immediately and upgrade smoothly
//! to the high variant once loaded.

use serde::{Deserialize, Serialize};

/// A low/high pair of URLs for the same image asset.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImageVariants {
    pub low: String,
    pub high: String,
}

/// Returns the best available high-resolution URL for known music/image CDNs.
/// Unknown hosts are returned unchanged.
pub fn high_quality_url(url: &str) -> String {
    transform_maybe_upstream(url, |inner| transform_high(inner))
}

/// Returns a small, fast-loading (~176-300 px) URL for known music/image CDNs
/// (covers and portraits). Unknown hosts are returned unchanged.
pub fn low_quality_url(url: &str) -> String {
    transform_maybe_upstream(url, |inner| transform_low(inner, false))
}

/// Returns a small, fast-loading (~480 px wide) URL for wide artist banners.
pub fn low_banner_url(url: &str) -> String {
    transform_maybe_upstream(url, |inner| transform_low(inner, true))
}

/// Returns both low and high quality URLs for a cover or artist portrait.
pub fn variants_for(url: &str) -> ImageVariants {
    ImageVariants {
        low: low_quality_url(url),
        high: high_quality_url(url),
    }
}

/// Returns both low and high quality URLs for a wide artist banner.
pub fn banner_variants_for(url: &str) -> ImageVariants {
    ImageVariants {
        low: low_banner_url(url),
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

fn transform_high(url: &str) -> String {
    let Some(host) = host_of(url) else {
        return url.to_string();
    };

    // Deezer CDN: upgrade 56/120/250/500 to 1000x1000.
    if host_is(host, "dzcdn.net") || host_is(host, "deezer.com") {
        let mut u = url.to_string();
        for small in ["/56x56-", "/120x120-", "/250x250-", "/500x500-"] {
            if u.contains(small) {
                u = u.replace(small, "/1000x1000-");
                break;
            }
        }
        for small in ["/56x56.jpg", "/120x120.jpg", "/250x250.jpg", "/500x500.jpg"] {
            if u.contains(small) {
                u = u.replace(small, "/1000x1000.jpg");
                break;
            }
        }
        return u;
    }

    // Spotify CDN: upgrade album/artist hash prefixes to 640x640.
    if host_is(host, "scdn.co") {
        let mut u = url.to_string();
        for small in ["ab67616d00001e02", "ab67616d00004851"] {
            if u.contains(small) {
                u = u.replace(small, "ab67616d0000b273");
                return u;
            }
        }
        for small in ["ab6761610000f178", "ab67616100005174"] {
            if u.contains(small) {
                u = u.replace(small, "ab6761610000e5eb");
                return u;
            }
        }
        return u;
    }

    // Google / YouTube avatars & banners (yt3.ggpht.com, lh3.googleusercontent.com, ...).
    if host_is(host, "ggpht.com") || host_is(host, "googleusercontent.com") {
        return rewrite_google_size(url, true, false);
    }

    // YouTube video thumbnails: upgrade mqdefault/default to hqdefault (always exists).
    if host_is(host, "ytimg.com") || host_is(host, "youtube.com") {
        let mut u = url.to_string();
        for small in ["/mqdefault.", "/default."] {
            if u.contains(small) {
                u = u.replace(small, "/hqdefault.");
                break;
            }
        }
        return u;
    }

    // SoundCloud CDN: upgrade -large / -t200x200 / -t300x300 to -t500x500.
    if host_is(host, "sndcdn.com") {
        let mut u = url.to_string();
        for small in ["-large.", "-t200x200.", "-t300x300.", "-badge.", "-small.", "-tiny."] {
            if u.contains(small) {
                u = u.replace(small, "-t500x500.");
                break;
            }
        }
        return u;
    }

    // Apple / iTunes CDN: upgrade <W>x<H>bb to 1000x1000bb.
    if host_is(host, "mzstatic.com") {
        return rewrite_mzstatic(url, 1000, true);
    }

    // Cover Art Archive: upgrade /front-250 to /front.
    if host_is(host, "coverartarchive.org") {
        if let Some(base) = url.strip_suffix("/front-250") {
            return format!("{base}/front");
        }
        return url.to_string();
    }

    // Jamendo: upgrade width=<small> to width=600.
    if host_is(host, "jamendo.com") {
        return rewrite_query_int(url, "width", 600, true);
    }

    // Audius (distributed content nodes, matched by filename suffix).
    let mut u = url.to_string();
    for small in ["/150x150.jpg", "/480x480.jpg"] {
        if u.ends_with(small) {
            u = format!("{}/1000x1000.jpg", &u[..u.len() - small.len()]);
            return u;
        }
    }
    if u.ends_with("/640x.jpg") {
        u = format!("{}/2000x.jpg", &u[..u.len() - "/640x.jpg".len()]);
        return u;
    }
    u
}

fn transform_low(url: &str, banner: bool) -> String {
    let Some(host) = host_of(url) else {
        return url.to_string();
    };

    // Deezer CDN: 250x250.
    if host_is(host, "dzcdn.net") || host_is(host, "deezer.com") {
        let mut u = url.to_string();
        for big in ["/1000x1000-", "/500x500-"] {
            if u.contains(big) {
                u = u.replace(big, "/250x250-");
                break;
            }
        }
        for big in ["/1000x1000.jpg", "/500x500.jpg"] {
            if u.contains(big) {
                u = u.replace(big, "/250x250.jpg");
                break;
            }
        }
        return u;
    }

    // Spotify CDN: 300x300 for covers, 160x160 for artist portraits.
    if host_is(host, "scdn.co") {
        if url.contains("ab67616d0000b273") {
            return url.replace("ab67616d0000b273", "ab67616d00001e02");
        }
        for big in ["ab6761610000e5eb", "ab67616100005174"] {
            if url.contains(big) {
                return url.replace(big, "ab6761610000f178");
            }
        }
        return url.to_string();
    }

    // Google / YouTube avatars & banners.
    if host_is(host, "ggpht.com") || host_is(host, "googleusercontent.com") {
        return rewrite_google_size(url, false, banner);
    }

    // YouTube video thumbnails: mqdefault (320x180).
    if host_is(host, "ytimg.com") || host_is(host, "youtube.com") {
        let mut u = url.to_string();
        for big in ["maxresdefault", "sddefault", "hqdefault"] {
            if u.contains(big) {
                u = u.replace(big, "mqdefault");
                break;
            }
        }
        return u;
    }

    // SoundCloud CDN: -t200x200.
    if host_is(host, "sndcdn.com") {
        let mut u = url.to_string();
        for big in ["-t500x500.", "-original.", "-t300x300."] {
            if u.contains(big) {
                u = u.replace(big, "-t200x200.");
                break;
            }
        }
        return u;
    }

    // Apple / iTunes CDN: 200x200bb.
    if host_is(host, "mzstatic.com") {
        return rewrite_mzstatic(url, 200, false);
    }

    // Cover Art Archive: /front-250.
    if host_is(host, "coverartarchive.org") {
        if url.ends_with("/front") {
            return format!("{url}-250");
        }
        for big in ["/front-1200", "/front-500"] {
            if let Some(base) = url.strip_suffix(big) {
                return format!("{base}/front-250");
            }
        }
        return url.to_string();
    }

    // Jamendo: width=200.
    if host_is(host, "jamendo.com") {
        return rewrite_query_int(url, "width", 200, false);
    }

    // Wikimedia Commons thumbnails: cap thumb width.
    if host_is(host, "wikimedia.org") && url.contains("/thumb/") {
        let target = if banner { 480 } else { 240 };
        return rewrite_wikimedia_thumb(url, target);
    }

    // Audius covers / banners.
    let mut u = url.to_string();
    for big in ["/1000x1000.jpg", "/480x480.jpg"] {
        if u.ends_with(big) {
            u = format!("{}/150x150.jpg", &u[..u.len() - big.len()]);
            return u;
        }
    }
    if u.ends_with("/2000x.jpg") {
        u = format!("{}/640x.jpg", &u[..u.len() - "/2000x.jpg".len()]);
        return u;
    }
    u
}

/// Rewrites `=s<N>`, `=w<W>-h<H>`, or `=w<W>` trailing parameters on Google image URLs.
fn rewrite_google_size(url: &str, high: bool, banner: bool) -> String {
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

    // Check for paired w<N>-h<N> (square YouTube Music thumbnails).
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
            let target = if high { cur.max(900) } else { cur.min(176) };
            if target != cur {
                parts[si] = format!("s{target}");
                modified = true;
            }
        }
    } else if let (Some(wi), Some(hi)) = (w_idx, h_idx) {
        if let (Ok(w), Ok(h)) = (parts[wi][1..].parse::<u32>(), parts[hi][1..].parse::<u32>()) {
            if w == h {
                let target = if high { w.max(1000) } else { w.min(226) };
                if target != w {
                    parts[wi] = format!("w{target}");
                    parts[hi] = format!("h{target}");
                    modified = true;
                }
            }
        }
    } else if let Some(wi) = w_idx {
        if let Ok(cur) = parts[wi][1..].parse::<u32>() {
            let target = if high {
                cur.max(2560)
            } else if banner {
                cur.min(480)
            } else {
                cur.min(240)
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
fn rewrite_mzstatic(url: &str, target: u32, only_upgrade: bool) -> String {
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
    let next = if only_upgrade { w.max(target) } else { w.min(target) };
    if next == w {
        return url.to_string();
    }
    format!("{}/{next}x{next}bb.{ext}", &url[..slash])
}

/// Rewrites `<N>px-` in the last path segment of a Wikimedia thumbnail URL.
fn rewrite_wikimedia_thumb(url: &str, max_px: u32) -> String {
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
fn rewrite_query_int(url: &str, key: &str, target: u32, only_upgrade: bool) -> String {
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
                    let next = if only_upgrade { cur.max(target) } else { cur.min(target) };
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
    fn deezer_low_and_high_variants() {
        let u = "https://e-cdns-images.dzcdn.net/images/cover/abc/500x500-000000-80-0-0.jpg";
        assert_eq!(
            high_quality_url(u),
            "https://e-cdns-images.dzcdn.net/images/cover/abc/1000x1000-000000-80-0-0.jpg"
        );
        assert_eq!(
            low_quality_url(u),
            "https://e-cdns-images.dzcdn.net/images/cover/abc/250x250-000000-80-0-0.jpg"
        );
        let plain = "https://cdn-images.dzcdn.net/images/artist/abc/500x500.jpg";
        assert_eq!(high_quality_url(plain), "https://cdn-images.dzcdn.net/images/artist/abc/1000x1000.jpg");
        assert_eq!(low_quality_url(plain), "https://cdn-images.dzcdn.net/images/artist/abc/250x250.jpg");
    }

    #[test]
    fn spotify_album_and_artist_variants() {
        let album = "https://i.scdn.co/image/ab67616d00001e02deadbeef";
        assert_eq!(high_quality_url(album), "https://i.scdn.co/image/ab67616d0000b273deadbeef");
        assert_eq!(low_quality_url("https://i.scdn.co/image/ab67616d0000b273deadbeef"), album);

        let artist = "https://i.scdn.co/image/ab6761610000f178deadbeef";
        assert_eq!(high_quality_url(artist), "https://i.scdn.co/image/ab6761610000e5ebdeadbeef");
        assert_eq!(low_quality_url("https://i.scdn.co/image/ab6761610000e5ebdeadbeef"), artist);
    }

    #[test]
    fn google_youtube_avatars_and_banners() {
        let av = "https://yt3.ggpht.com/abc=s176-c-k-c0x00ffffff-no-rj";
        assert_eq!(high_quality_url(av), "https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj");
        assert_eq!(low_quality_url("https://yt3.ggpht.com/abc=s900-c-k-c0x00ffffff-no-rj"), av);

        let ban = "https://yt3.ggpht.com/ban=w1060-fcrop64=1,0000-no-rj";
        assert_eq!(high_quality_url(ban), "https://yt3.ggpht.com/ban=w2560-fcrop64=1,0000-no-rj");
        assert_eq!(low_banner_url(ban), "https://yt3.ggpht.com/ban=w480-fcrop64=1,0000-no-rj");

        let ytm = "https://lh3.googleusercontent.com/xyz=w544-h544-l90-rj";
        assert_eq!(high_quality_url(ytm), "https://lh3.googleusercontent.com/xyz=w1000-h1000-l90-rj");
        assert_eq!(low_quality_url(ytm), "https://lh3.googleusercontent.com/xyz=w226-h226-l90-rj");
    }

    #[test]
    fn soundcloud_audius_itunes_caa_and_upstream_wrapper() {
        assert_eq!(
            high_quality_url("https://i1.sndcdn.com/art-large.jpg"),
            "https://i1.sndcdn.com/art-t500x500.jpg"
        );
        assert_eq!(
            low_quality_url("https://i1.sndcdn.com/art-t500x500.jpg"),
            "https://i1.sndcdn.com/art-t200x200.jpg"
        );
        assert_eq!(
            high_quality_url("https://node.audius.co/content/abc/480x480.jpg"),
            "https://node.audius.co/content/abc/1000x1000.jpg"
        );
        assert_eq!(
            low_quality_url("https://node.audius.co/content/abc/1000x1000.jpg"),
            "https://node.audius.co/content/abc/150x150.jpg"
        );
        assert_eq!(
            high_quality_url("https://is1-ssl.mzstatic.com/image/thumb/x/100x100bb.jpg"),
            "https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg"
        );
        assert_eq!(
            low_quality_url("https://is1-ssl.mzstatic.com/image/thumb/x/1000x1000bb.jpg"),
            "https://is1-ssl.mzstatic.com/image/thumb/x/200x200bb.jpg"
        );
        assert_eq!(
            low_quality_url("https://coverartarchive.org/release/123/front"),
            "https://coverartarchive.org/release/123/front-250"
        );
        let proxied = "https://glyph.my/v1/upstream?url=https%3A%2F%2Fe-cdns-images.dzcdn.net%2Fimages%2Fcover%2Fx%2F500x500-000000-80-0-0.jpg";
        assert!(high_quality_url(proxied).contains("1000x1000"));
        assert!(low_quality_url(proxied).contains("250x250"));
    }
}

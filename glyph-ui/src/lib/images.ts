// Canonical high- and low-quality image URL derivation (mirrors
// glyph-protocol/src/images.rs). Used by the web player and UI components to
// display fast low-resolution previews immediately and seamlessly upgrade to
// full-resolution artwork when Data Saver is off.

export interface ImagePair {
  low: string | null;
  high: string | null;
}

function hostIs(host: string, suffix: string): boolean {
  const h = host.toLowerCase();
  const s = suffix.toLowerCase();
  return h === s || h.endsWith(`.${s}`);
}

function transformMaybeUpstream(url: string, fn: (inner: string) => string): string {
  try {
    const parsed = new URL(url, typeof location !== "undefined" ? location.origin : "https://glyph.my");
    if (parsed.pathname.endsWith("/v1/upstream")) {
      const inner = parsed.searchParams.get("url");
      if (inner) {
        parsed.searchParams.set("url", fn(inner));
        return parsed.toString();
      }
    }
  } catch {
    // Non-URL (e.g. asset/data/relative path): pass through.
  }
  return fn(url);
}

function rewriteGoogleSize(url: string, high: boolean, banner: boolean): string {
  const qIdx = url.indexOf("?");
  const base = qIdx >= 0 ? url.slice(0, qIdx) : url;
  const query = qIdx >= 0 ? url.slice(qIdx) : "";
  const lastSlash = base.lastIndexOf("/") + 1;
  const eqIdx = base.indexOf("=", lastSlash);
  if (eqIdx < 0) return url;
  const prefix = base.slice(0, eqIdx + 1);
  const parts = base.slice(eqIdx + 1).split("-");
  let sIdx = -1, wIdx = -1, hIdx = -1;
  for (let i = 0; i < parts.length; i++) {
    const p = parts[i];
    if (/^s\d+$/.test(p)) sIdx = i;
    else if (/^w\d+$/.test(p)) wIdx = i;
    else if (/^h\d+$/.test(p)) hIdx = i;
  }
  let modified = false;
  if (sIdx >= 0) {
    const cur = Number(parts[sIdx].slice(1));
    const target = high ? Math.max(cur, 900) : Math.min(cur, 176);
    if (target !== cur) { parts[sIdx] = `s${target}`; modified = true; }
  } else if (wIdx >= 0 && hIdx >= 0) {
    const w = Number(parts[wIdx].slice(1));
    const h = Number(parts[hIdx].slice(1));
    if (w === h) {
      const target = high ? Math.max(w, 1000) : Math.min(w, 226);
      if (target !== w) {
        parts[wIdx] = `w${target}`;
        parts[hIdx] = `h${target}`;
        modified = true;
      }
    }
  } else if (wIdx >= 0) {
    const cur = Number(parts[wIdx].slice(1));
    const target = high ? Math.max(cur, 2560) : banner ? Math.min(cur, 480) : Math.min(cur, 240);
    if (target !== cur) { parts[wIdx] = `w${target}`; modified = true; }
  }
  return modified ? `${prefix}${parts.join("-")}${query}` : url;
}

function transformHigh(url: string): string {
  if (!/^https?:\/\//i.test(url)) return url;
  let host: string;
  try { host = new URL(url).hostname; } catch { return url; }

  if (hostIs(host, "dzcdn.net") || hostIs(host, "deezer.com")) {
    return url
      .replace(/\/(?:56x56|120x120|250x250|500x500)-/, "/1000x1000-")
      .replace(/\/(?:56x56|120x120|250x250|500x500)\.jpg/, "/1000x1000.jpg");
  }
  if (hostIs(host, "scdn.co")) {
    return url
      .replace(/ab67616d(?:00001e02|00004851)/, "ab67616d0000b273")
      .replace(/ab676161(?:0000f178|00005174)/, "ab6761610000e5eb");
  }
  if (hostIs(host, "ggpht.com") || hostIs(host, "googleusercontent.com")) {
    return rewriteGoogleSize(url, true, false);
  }
  if (hostIs(host, "ytimg.com") || hostIs(host, "youtube.com")) {
    return url.replace(/\/(?:mqdefault|default)\./, "/hqdefault.");
  }
  if (hostIs(host, "sndcdn.com")) {
    return url.replace(/-(?:large|t200x200|t300x300|badge|small|tiny)\./, "-t500x500.");
  }
  if (hostIs(host, "mzstatic.com")) {
    return url.replace(/\/(\d+)x\1bb\.([a-z]+)$/i, (_, s, ext) => `/${Math.max(Number(s), 1000)}x${Math.max(Number(s), 1000)}bb.${ext}`);
  }
  if (hostIs(host, "coverartarchive.org")) {
    return url.replace(/\/front-250$/, "/front");
  }
  if (hostIs(host, "jamendo.com")) {
    return url.replace(/([?&]width=)(\d+)/, (_, p, n) => `${p}${Math.max(Number(n), 600)}`);
  }
  return url
    .replace(/\/(?:150x150|480x480)\.jpg$/, "/1000x1000.jpg")
    .replace(/\/640x\.jpg$/, "/2000x.jpg");
}

function transformLow(url: string, banner: boolean): string {
  if (!/^https?:\/\//i.test(url)) return url;
  let host: string;
  try { host = new URL(url).hostname; } catch { return url; }

  if (hostIs(host, "dzcdn.net") || hostIs(host, "deezer.com")) {
    return url
      .replace(/\/(?:1000x1000|500x500)-/, "/250x250-")
      .replace(/\/(?:1000x1000|500x500)\.jpg/, "/250x250.jpg");
  }
  if (hostIs(host, "scdn.co")) {
    return url
      .replace("ab67616d0000b273", "ab67616d00001e02")
      .replace(/ab676161(?:0000e5eb|00005174)/, "ab6761610000f178");
  }
  if (hostIs(host, "ggpht.com") || hostIs(host, "googleusercontent.com")) {
    return rewriteGoogleSize(url, false, banner);
  }
  if (hostIs(host, "ytimg.com") || hostIs(host, "youtube.com")) {
    return url.replace(/(?:maxresdefault|sddefault|hqdefault)/, "mqdefault");
  }
  if (hostIs(host, "sndcdn.com")) {
    return url.replace(/-(?:t500x500|original|t300x300)\./, "-t200x200.");
  }
  if (hostIs(host, "mzstatic.com")) {
    return url.replace(/\/(\d+)x\1bb\.([a-z]+)$/i, (_, s, ext) => `/${Math.min(Number(s), 200)}x${Math.min(Number(s), 200)}bb.${ext}`);
  }
  if (hostIs(host, "coverartarchive.org")) {
    if (url.endsWith("/front")) return `${url}-250`;
    return url.replace(/\/front-(?:1200|500)$/, "/front-250");
  }
  if (hostIs(host, "jamendo.com")) {
    return url.replace(/([?&]width=)(\d+)/, (_, p, n) => `${p}${Math.min(Number(n), 200)}`);
  }
  if (hostIs(host, "wikimedia.org") && url.includes("/thumb/")) {
    const cap = banner ? 480 : 240;
    return url.replace(/\/(\d+)px-([^/]+)$/, (_, n, rest) => `/${Math.min(Number(n), cap)}px-${rest}`);
  }
  return url
    .replace(/\/(?:1000x1000|480x480)\.jpg$/, "/150x150.jpg")
    .replace(/\/2000x\.jpg$/, "/640x.jpg");
}

export function highQualityUrl(url: string): string {
  return transformMaybeUpstream(url, transformHigh);
}

export function lowQualityUrl(url: string): string {
  return transformMaybeUpstream(url, (u) => transformLow(u, false));
}

export function lowBannerUrl(url: string): string {
  return transformMaybeUpstream(url, (u) => transformLow(u, true));
}

/**
 * Resolves a low/high pair for display. When `dataSaver` is true, `high` is
 * always `null` so Data Saver users only load low-quality images.
 */
export function imagePairFor(
  url: string | null | undefined,
  lowUrl: string | null | undefined,
  dataSaver: boolean,
  banner = false,
): ImagePair {
  const cleanHigh = url?.trim() || null;
  const cleanLow = lowUrl?.trim() || null;
  if (!cleanHigh && !cleanLow) return { low: null, high: null };
  const derivedLow = cleanLow ?? (cleanHigh ? (banner ? lowBannerUrl(cleanHigh) : lowQualityUrl(cleanHigh)) : null);
  if (dataSaver) {
    return { low: derivedLow ?? cleanHigh, high: null };
  }
  const high = cleanHigh ? highQualityUrl(cleanHigh) : null;
  return { low: derivedLow, high };
}

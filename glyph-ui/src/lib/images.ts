// Canonical 3-tier (low -> medium -> high) image URL derivation (mirrors
// glyph-protocol/src/images.rs). Used by the web player and UI components to
// display fast low-resolution previews immediately, sharpen to medium, and
// seamlessly upgrade to full-resolution artwork when Data Saver is off.

export interface ImagePair {
  low: string | null;
  medium?: string | null;
  high: string | null;
}

type Tier = "low" | "medium" | "high";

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

function rewriteGoogleSize(url: string, tier: Tier, banner: boolean): string {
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
    const target = tier === "high" ? Math.max(cur, 900) : tier === "medium" ? 480 : Math.min(cur, 176);
    if (target !== cur) { parts[sIdx] = `s${target}`; modified = true; }
  } else if (wIdx >= 0 && hIdx >= 0) {
    const w = Number(parts[wIdx].slice(1));
    const h = Number(parts[hIdx].slice(1));
    if (w === h) {
      const target = tier === "high" ? Math.max(w, 1000) : tier === "medium" ? 544 : Math.min(w, 226);
      if (target !== w) {
        parts[wIdx] = `w${target}`;
        parts[hIdx] = `h${target}`;
        modified = true;
      }
    }
  } else if (wIdx >= 0) {
    const cur = Number(parts[wIdx].slice(1));
    const target = tier === "high"
      ? Math.max(cur, 2560)
      : tier === "medium"
        ? (banner ? 1060 : 544)
        : (banner ? Math.min(cur, 480) : Math.min(cur, 240));
    if (target !== cur) { parts[wIdx] = `w${target}`; modified = true; }
  }
  return modified ? `${prefix}${parts.join("-")}${query}` : url;
}

function transformTier(url: string, tier: Tier, banner: boolean): string {
  if (!/^https?:\/\//i.test(url)) return url;
  let host: string;
  try { host = new URL(url).hostname; } catch { return url; }

  if (hostIs(host, "dzcdn.net") || hostIs(host, "deezer.com")) {
    const target = tier === "high" ? "1000x1000" : tier === "medium" ? "500x500" : "250x250";
    return url
      .replace(/\/(?:56x56|120x120|250x250|500x500|1000x1000)-/, `/${target}-`)
      .replace(/\/(?:56x56|120x120|250x250|500x500|1000x1000)\.jpg/, `/${target}.jpg`);
  }
  if (hostIs(host, "scdn.co")) {
    const albumTarget = tier === "high" ? "ab67616d0000b273" : "ab67616d00001e02";
    const artistTarget = tier === "high" ? "ab6761610000e5eb" : tier === "medium" ? "ab67616100005174" : "ab6761610000f178";
    return url
      .replace(/ab67616d(?:00004851|00001e02|0000b273)/, albumTarget)
      .replace(/ab676161(?:0000f178|00005174|0000e5eb)/, artistTarget);
  }
  if (hostIs(host, "ggpht.com") || hostIs(host, "googleusercontent.com")) {
    return rewriteGoogleSize(url, tier, banner);
  }
  if (hostIs(host, "ytimg.com") || hostIs(host, "youtube.com")) {
    return tier === "low"
      ? url.replace(/(?:maxresdefault|sddefault|hqdefault)/, "mqdefault")
      : url.replace(/\/(?:mqdefault|default)\./, "/hqdefault.");
  }
  if (hostIs(host, "sndcdn.com")) {
    const target = tier === "high" ? "-t500x500." : tier === "medium" ? "-t300x300." : "-t200x200.";
    return url.replace(/-(?:t500x500|original|t300x300|t200x200|large|badge|small|tiny)\./, target);
  }
  if (hostIs(host, "mzstatic.com")) {
    return url.replace(/\/(\d+)x\1bb\.([a-z]+)$/i, (_, s, ext) => {
      const n = Number(s);
      const next = tier === "high" ? Math.max(n, 1000) : tier === "medium" ? 500 : Math.min(n, 200);
      return `/${next}x${next}bb.${ext}`;
    });
  }
  if (hostIs(host, "coverartarchive.org")) {
    const base = url.replace(/\/front(?:-(?:1200|500|250))?$/, "");
    if (base !== url) {
      return tier === "high" ? `${base}/front` : tier === "medium" ? `${base}/front-500` : `${base}/front-250`;
    }
    return url;
  }
  if (hostIs(host, "jamendo.com")) {
    return url.replace(/([?&]width=)(\d+)/, (_, p, n) => {
      const cur = Number(n);
      const next = tier === "high" ? Math.max(cur, 600) : tier === "medium" ? 400 : Math.min(cur, 200);
      return `${p}${next}`;
    });
  }
  if (hostIs(host, "wikimedia.org") && url.includes("/thumb/")) {
    if (tier === "high") return url;
    const cap = tier === "medium" ? (banner ? 960 : 512) : (banner ? 480 : 240);
    return url.replace(/\/(\d+)px-([^/]+)$/, (_, n, rest) => `/${Math.min(Number(n), cap)}px-${rest}`);
  }
  const sq = tier === "high" ? "/1000x1000.jpg" : tier === "medium" ? "/480x480.jpg" : "/150x150.jpg";
  const ban = tier === "high" ? "/2000x.jpg" : "/640x.jpg";
  return url
    .replace(/\/(?:150x150|480x480|1000x1000)\.jpg$/, sq)
    .replace(/\/(?:640x|2000x)\.jpg$/, ban);
}

export function highQualityUrl(url: string): string {
  return transformMaybeUpstream(url, (u) => transformTier(u, "high", false));
}

export function mediumQualityUrl(url: string): string {
  return transformMaybeUpstream(url, (u) => transformTier(u, "medium", false));
}

export function mediumBannerUrl(url: string): string {
  return transformMaybeUpstream(url, (u) => transformTier(u, "medium", true));
}

export function lowQualityUrl(url: string): string {
  return transformMaybeUpstream(url, (u) => transformTier(u, "low", false));
}

export function lowBannerUrl(url: string): string {
  return transformMaybeUpstream(url, (u) => transformTier(u, "low", true));
}

/**
 * Resolves a 3-tier (low / medium / high) set for display. When `dataSaver` is
 * true, `medium` and `high` are always `null` so Data Saver users only load
 * low-quality images.
 */
export function imagePairFor(
  url: string | null | undefined,
  lowUrl: string | null | undefined,
  dataSaver: boolean,
  banner = false,
  mediumUrl?: string | null,
): ImagePair {
  const cleanHigh = url?.trim() || null;
  const cleanLow = lowUrl?.trim() || null;
  const cleanMed = mediumUrl?.trim() || null;
  if (!cleanHigh && !cleanMed && !cleanLow) return { low: null, medium: null, high: null };
  const base = cleanHigh ?? cleanMed ?? cleanLow;
  const derivedLow = cleanLow ?? (base ? (banner ? lowBannerUrl(base) : lowQualityUrl(base)) : null);
  if (dataSaver) {
    return { low: derivedLow ?? base, medium: null, high: null };
  }
  const derivedMed = cleanMed ?? (base ? (banner ? mediumBannerUrl(base) : mediumQualityUrl(base)) : null);
  const high = cleanHigh ? highQualityUrl(cleanHigh) : null;
  return { low: derivedLow, medium: derivedMed, high };
}

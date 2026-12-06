import { paletteFromImage, type Palette, type Rgb } from "../../glow";

// Links on a profile (Discord, website, GitHub, X, Instagram): icon, the
// address a click opens (Discord has none: the name is copied), and the text
// shown on the button. The server cleans the values (accounts/profile.rs).

export type LinkKind = "discord" | "website" | "github" | "x" | "instagram";

export const LINK_KINDS: { kind: LinkKind; icon: string; name: string }[] = [
  { kind: "discord", icon: "discord", name: "Discord" },
  { kind: "website", icon: "globe", name: "Website" },
  { kind: "github", icon: "github", name: "GitHub" },
  { kind: "x", icon: "x-logo", name: "X" },
  { kind: "instagram", icon: "instagram", name: "Instagram" },
];

export const linkIcon = (kind: string) => LINK_KINDS.find((l) => l.kind === kind)?.icon ?? "link-2";

/** Address to open, or null (Discord: copy the name instead). */
export function linkUrl(kind: string, value: string): string | null {
  const v = encodeURIComponent(value.replace(/^@/, ""));
  switch (kind) {
    case "website": return /^https?:\/\//i.test(value) ? value : null;
    case "github": return `https://github.com/${v}`;
    case "x": return `https://x.com/${v}`;
    case "instagram": return `https://instagram.com/${v}`;
    default: return null;
  }
}

/** Short text for the button: the host for a website, else the name. */
export function linkLabel(kind: string, value: string): string {
  if (kind === "website") {
    try { return new URL(value).host.replace(/^www\./, ""); } catch { return value; }
  }
  return value.replace(/^@/, "");
}

/** `#rrggbb` as a number for theme.ts (accentTile), or null. */
export function colorNum(c?: string | null): number | null {
  return c && /^#[0-9a-f]{6}$/i.test(c) ? parseInt(c.slice(1), 16) : null;
}

/** Colours the owner can pick (null = auto from banner / avatar / app accent). */
export const PROFILE_COLORS = ["#ff4fa3", "#ff6b4a", "#f0a030", "#e4d04a", "#3ccf7a", "#2bb3a3", "#3a9cff", "#7c5cff", "#c85cff"];

/** Picks the best accent `#rrggbb` from an image palette (vibrant and readable on dark surfaces). */
export function paletteAccentHex(pal: Palette): string {
  const score = (c: Rgb, bias: number) => {
    const mx = Math.max(c[0], c[1], c[2]);
    const mn = Math.min(c[0], c[1], c[2]);
    const s = mx > 0 ? (mx - mn) / mx : 0;
    const l = (mx + mn) / 2;
    const lumOk = l >= 0.22 && l <= 0.88 ? 0.15 : 0;
    return s + lumOk + bias;
  };
  let best = pal[1];
  let bestScore = score(pal[1], 0.08);
  for (const c of [pal[2], pal[0]]) {
    const sc = score(c, 0);
    if (sc > bestScore) { best = c; bestScore = sc; }
  }
  // Keep luminance in a legible accent range (like PROFILE_COLORS) without shifting hue.
  let [r, g, b] = best;
  const mx = Math.max(r, g, b);
  if (mx > 0 && mx < 0.72) {
    const k = Math.min(2.2, 0.82 / mx);
    r = Math.min(1, r * k);
    g = Math.min(1, g * k);
    b = Math.min(1, b * k);
  }
  const ch = (v: number) => Math.round(Math.min(1, Math.max(0, v)) * 255).toString(16).padStart(2, "0");
  return `#${ch(r)}${ch(g)}${ch(b)}`;
}

const imageColorCache = new Map<string, string | null>();
const imageColorPending = new Map<string, Promise<string | null>>();

/** Cached dominant accent `#rrggbb` extracted from a profile banner or avatar URL. */
export function imageAccentColor(url: string | null | undefined): Promise<string | null> {
  if (!url) return Promise.resolve(null);
  if (imageColorCache.has(url)) return Promise.resolve(imageColorCache.get(url) ?? null);
  const inflight = imageColorPending.get(url);
  if (inflight) return inflight;
  const p = paletteFromImage(url)
    .then((pal) => (pal ? paletteAccentHex(pal) : null))
    .catch(() => null)
    .then((hex) => {
      if (imageColorCache.size > 128) {
        const oldest = imageColorCache.keys().next().value;
        if (oldest !== undefined) imageColorCache.delete(oldest);
      }
      imageColorCache.set(url, hex);
      imageColorPending.delete(url);
      return hex;
    });
  imageColorPending.set(url, p);
  return p;
}


/** The site whose icon a link shows: the website's own host, else the service's domain. */
export function faviconHost(kind: string, value: string): string | null {
  switch (kind) {
    case "website":
      try { return new URL(value).hostname.toLowerCase(); } catch { return null; }
    case "discord": return "discord.com";
    case "github": return "github.com";
    case "x": return "x.com";
    case "instagram": return "instagram.com";
    default: return null;
  }
}

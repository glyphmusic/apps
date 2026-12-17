// Shared cover-derived palette cache for mobile NowPlayingSheet, MiniBar and PhoneListView.
import { backend } from "../api/backend";
import { sampleCover, paletteFromSeed, type CoverSample, type Palette, type Rgb } from "../glow";
import { trackKey, type Track } from "../api/types";

const cache = new Map<string, CoverSample>();
const pending = new Set<string>();
const version = $state({ n: 0 });
// Different editions of one recording can have different artwork and framing.
const artworkKey = (t: Track) => `${trackKey(t)}|${t.source}|${t.id}|${t.cover_url ?? ""}`;

export function rgbCss(c: Rgb): string {
  return `${Math.round(c[0] * 255)}, ${Math.round(c[1] * 255)}, ${Math.round(c[2] * 255)}`;
}

async function load(key: string, url: () => Promise<string | null>, seed: string) {
  if (cache.has(key) || pending.has(key)) return;
  pending.add(key);
  const sample = await url().then((u) => u ? sampleCover(u) : null).catch(() => null);
  if (cache.size >= 200) cache.delete(cache.keys().next().value!);
  cache.set(key, sample ?? { palette: paletteFromSeed(seed), zoom: 1 });
  pending.delete(key);
  version.n++;
}

/** Reactive read of a track's cached cover palette (pure; call ensureCoverPalette in an $effect). */
export function getCoverPalette(track: Track | null | undefined): Palette | null {
  void version.n;
  return track ? (cache.get(artworkKey(track))?.palette ?? null) : null;
}

export function getCoverZoom(track: Track): number {
  void version.n;
  return cache.get(artworkKey(track))?.zoom ?? 1;
}

/** Extracts and caches a track's cover palette once per session. */
export function ensureCoverPalette(track: Track | null | undefined): void {
  if (!track) return;
  const b = backend();
  void load(artworkKey(track), () => (b.coverLow ? b.coverLow(track) : b.cover(track)), trackKey(track));
}

/** Reactive read of a cached palette extracted directly from an image URL (e.g. custom playlist cover). */
export function getUrlPalette(url: string | null | undefined): Palette | null {
  void version.n;
  return url ? (cache.get(`url:${url}`)?.palette ?? null) : null;
}

/** Extracts and caches a palette from an image URL once per session. */
export function ensureUrlPalette(url: string | null | undefined, seed = ""): void {
  if (!url) return;
  void load(`url:${url}`, async () => url, seed || url);
}

/** Picks the most vibrant palette among a mosaic's tiles (with a small stability bias for tile 0). */
export function pickMosaicPalette(palettes: readonly (Palette | null)[]): Palette | null {
  let best: Palette | null = null;
  let bestScore = -1;
  for (let i = 0; i < palettes.length; i++) {
    const pal = palettes[i];
    if (!pal) continue;
    const c = pal[1];
    const mx = Math.max(c[0], c[1], c[2]);
    const mn = Math.min(c[0], c[1], c[2]);
    const s = mx > 0 ? (mx - mn) / mx : 0;
    const score = s + (i === 0 ? 0.08 : 0);
    if (score > bestScore) {
      bestScore = score;
      best = pal;
    }
  }
  return best;
}

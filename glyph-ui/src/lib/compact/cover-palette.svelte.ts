// Shared cover-derived palette cache for mobile NowPlayingSheet, MiniBar and PhoneListView.
import { backend } from "../api/backend";
import { paletteFromImage, paletteFromSeed, type Palette, type Rgb } from "../glow";
import { trackKey, type Track } from "../api/types";

const cache = new Map<string, Palette>();
const pending = new Map<string, Promise<Palette>>();
const version = $state({ n: 0 });

export function rgbCss(c: Rgb): string {
  return `${Math.round(c[0] * 255)}, ${Math.round(c[1] * 255)}, ${Math.round(c[2] * 255)}`;
}

function store(key: string, pal: Palette): Palette {
  if (cache.size > 200) cache.delete(cache.keys().next().value!);
  cache.set(key, pal);
  pending.delete(key);
  version.n++;
  return pal;
}

/** Reactive read of a track's cached cover palette (pure; call ensureCoverPalette in an $effect). */
export function getCoverPalette(track: Track | null | undefined): Palette | null {
  void version.n;
  return track ? (cache.get(trackKey(track)) ?? null) : null;
}

/** Extracts and caches a track's cover palette once per session. */
export function ensureCoverPalette(track: Track | null | undefined): void {
  if (!track) return;
  const key = trackKey(track);
  if (cache.has(key) || pending.has(key)) return;
  const p = backend()
    .cover(track)
    .then(async (u) => (u && (await paletteFromImage(u))) || paletteFromSeed(key))
    .catch(() => paletteFromSeed(key))
    .then((pal) => store(key, pal));
  pending.set(key, p);
}

/** Reactive read of a cached palette extracted directly from an image URL (e.g. custom playlist cover). */
export function getUrlPalette(url: string | null | undefined): Palette | null {
  void version.n;
  return url ? (cache.get(`url:${url}`) ?? null) : null;
}

/** Extracts and caches a palette from an image URL once per session. */
export function ensureUrlPalette(url: string | null | undefined, seed = ""): void {
  if (!url) return;
  const key = `url:${url}`;
  if (cache.has(key) || pending.has(key)) return;
  const p = paletteFromImage(url)
    .then((pal) => pal ?? paletteFromSeed(seed || url))
    .catch(() => paletteFromSeed(seed || url))
    .then((pal) => store(key, pal));
  pending.set(key, p);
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

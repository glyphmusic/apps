// Shared cover-derived palette cache for mobile NowPlayingSheet and MiniBar.
import { backend } from "../api/backend";
import { paletteFromImage, paletteFromSeed, type Palette, type Rgb } from "../glow";
import { trackKey, type Track } from "../api/types";

const cache = new Map<string, Palette>();
const pending = new Map<string, Promise<Palette>>();
const version = $state({ n: 0 });

export function rgbCss(c: Rgb): string {
  return `${Math.round(c[0] * 255)}, ${Math.round(c[1] * 255)}, ${Math.round(c[2] * 255)}`;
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
    .then((pal) => {
      if (cache.size > 200) cache.delete(cache.keys().next().value!);
      cache.set(key, pal);
      pending.delete(key);
      version.n++;
      return pal;
    });
  pending.set(key, p);
}

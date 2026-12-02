// Reactive Svelte 5 bridge for ASCII cover art rendering.
import { app } from "./state.svelte";
import { getCachedAsciiCover, renderAsciiCover } from "./ascii-cover";

const version = $state({ n: 0 });

/**
 * Returns the ASCII-rendered PNG data URL for `url` at `size` when
 * `visuals.ascii_covers` is enabled, or `url` directly when disabled or if
 * ASCII rendering is unavailable (e.g. CORS-restricted host).
 *
 * When `wait` is `true`, returns `null` while the first render is in flight so
 * callers can keep showing a skeleton instead of flashing the un-processed photo.
 */
export function asciiCoverSrc(url: string | null | undefined, size: number, wait = false): string | null {
  if (!url) return null;
  if (!app.config?.visuals?.ascii_covers) return url;
  void version.n;
  const cached = getCachedAsciiCover(url, size);
  if (cached !== undefined) return cached ?? url;
  void renderAsciiCover(url, size).then(() => {
    version.n++;
  });
  return wait ? null : url;
}

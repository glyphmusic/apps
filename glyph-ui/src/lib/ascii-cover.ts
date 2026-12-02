// Renders album/track cover art as colored ASCII art using the 5x7 bitmap font
// from glow.ts (ported from the original src/visuals/ascii.rs::cover_raster).
import { ASCII_FONT } from "./glow";

const CW = 6;
const CH = 8;
const RAMP_LEN = ASCII_FONT.length;
const MAX_CACHE = 512;

/** Computes the ASCII character grid dimensions for a square cover of `cssSize` px. */
export function asciiGridSize(cssSize: number): { cols: number; rows: number } {
  const px = Math.max(16, Math.round(cssSize * 2));
  const cols = Math.min(48, Math.max(10, Math.floor(px / 4)));
  const rows = Math.max(6, Math.floor((cols * CW) / CH));
  return { cols, rows };
}

/**
 * Rasterizes a `cols × rows` RGBA buffer into a `(cols * 6) × (rows * 8)` RGBA
 * image of colored 5×7 ASCII glyphs on a pure black background.
 */
export function rasterizeAsciiPixels(
  srcRgba: Uint8ClampedArray,
  cols: number,
  rows: number,
): { width: number; height: number; data: Uint8ClampedArray } {
  const count = cols * rows;
  const lumas = new Float32Array(count);
  let lo = 1.0;
  let hi = 0.0;
  for (let i = 0; i < count; i++) {
    const o = i * 4;
    const l = (0.2126 * srcRgba[o] + 0.7152 * srcRgba[o + 1] + 0.0722 * srcRgba[o + 2]) / 255;
    lumas[i] = l;
    if (l < lo) lo = l;
    if (l > hi) hi = l;
  }
  const span = Math.max(hi - lo, 0.08);
  const gw = cols * CW;
  const gh = rows * CH;
  const out = new Uint8ClampedArray(gw * gh * 4);
  for (let i = 3; i < out.length; i += 4) out[i] = 255;

  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const cell = r * cols + c;
      const l = Math.min(1, Math.max(0, (lumas[cell] - lo) / span));
      const idx = Math.round(Math.pow(l, 0.9) * (RAMP_LEN - 1));
      if (idx <= 0) continue;

      const o = cell * 4;
      const cr = srcRgba[o] / 255;
      const cg = srcRgba[o + 1] / 255;
      const cb = srcRgba[o + 2] / 255;
      // Lift dark-but-colored pixels so the hue stays visible through thin glyphs.
      const mx = Math.max(cr, cg, cb, 0.001);
      const k = Math.min(1.0, 0.35 + 0.65 * mx) / mx;
      const rr = Math.min(255, Math.round(cr * k * 255));
      const gg = Math.min(255, Math.round(cg * k * 255));
      const bb = Math.min(255, Math.round(cb * k * 255));

      const glyph = ASCII_FONT[idx];
      const ox = c * CW;
      const oy = r * CH;
      for (let ry = 0; ry < 7; ry++) {
        const bits = glyph[ry];
        if (!bits) continue;
        const rowOff = (oy + ry) * gw;
        for (let rx = 0; rx < 5; rx++) {
          if ((bits & (0b10000 >> rx)) !== 0) {
            const po = (rowOff + ox + rx) * 4;
            out[po] = rr;
            out[po + 1] = gg;
            out[po + 2] = bb;
          }
        }
      }
    }
  }
  return { width: gw, height: gh, data: out };
}

// LRU cache: string = rendered PNG data URL, null = failed/CORS-blocked.
const cache = new Map<string, string | null>();
const inflight = new Map<string, Promise<string | null>>();

function cacheKey(url: string, cssSize: number): string {
  const { cols } = asciiGridSize(cssSize);
  return `${url}|${cols}`;
}

function store(key: string, value: string | null) {
  cache.delete(key);
  cache.set(key, value);
  if (cache.size > MAX_CACHE) {
    const oldest = cache.keys().next().value;
    if (oldest !== undefined) cache.delete(oldest);
  }
}

/**
 * Synchronous cache lookup:
 * - `string`: rendered ASCII data URL
 * - `null`: known failure (e.g. CORS-blocked external URL)
 * - `undefined`: not yet rendered
 */
export function getCachedAsciiCover(url: string, cssSize: number): string | null | undefined {
  const key = cacheKey(url, cssSize);
  if (!cache.has(key)) return undefined;
  const v = cache.get(key)!;
  // Refresh LRU recency.
  cache.delete(key);
  cache.set(key, v);
  return v;
}

/** Clears cached ASCII covers (mainly for tests). */
export function clearAsciiCoverCache() {
  cache.clear();
  inflight.clear();
}

/**
 * Loads `url` with CORS, center-crops to square, renders through the ASCII
 * ramp, and caches a crisp PNG data URL. Returns `null` if the image cannot be
 * read (e.g. CORS-restricted host or non-DOM environment).
 */
export function renderAsciiCover(url: string, cssSize: number): Promise<string | null> {
  const key = cacheKey(url, cssSize);
  if (cache.has(key)) return Promise.resolve(cache.get(key)!);
  const existing = inflight.get(key);
  if (existing) return existing;

  const task = (async (): Promise<string | null> => {
    if (typeof document === "undefined" || typeof Image === "undefined") return null;
    let img: HTMLImageElement | null = null;
    let sampleCanvas: HTMLCanvasElement | null = null;
    let outCanvas: HTMLCanvasElement | null = null;
    try {
      img = new Image();
      if (!/^(?:data:|blob:)/i.test(url)) img.crossOrigin = "anonymous";
      img.decoding = "async";
      img.src = url;
      if (typeof img.decode === "function") {
        await img.decode();
      } else {
        await new Promise<void>((resolve, reject) => {
          img!.onload = () => resolve();
          img!.onerror = () => reject(new Error("img load failed"));
        });
      }
      const iw = img.naturalWidth || img.width;
      const ih = img.naturalHeight || img.height;
      if (!iw || !ih) {
        store(key, null);
        return null;
      }

      const { cols, rows } = asciiGridSize(cssSize);
      const side = Math.min(iw, ih);
      const sx = (iw - side) / 2;
      const sy = (ih - side) / 2;

      sampleCanvas = document.createElement("canvas");
      sampleCanvas.width = cols;
      sampleCanvas.height = rows;
      const sctx = sampleCanvas.getContext("2d", { willReadFrequently: true });
      if (!sctx) {
        store(key, null);
        return null;
      }
      sctx.drawImage(img, sx, sy, side, side, 0, 0, cols, rows);
      const srcData = sctx.getImageData(0, 0, cols, rows).data;

      const raster = rasterizeAsciiPixels(srcData, cols, rows);
      outCanvas = document.createElement("canvas");
      outCanvas.width = raster.width;
      outCanvas.height = raster.height;
      const octx = outCanvas.getContext("2d");
      if (!octx) {
        store(key, null);
        return null;
      }
      const imgData = octx.createImageData(raster.width, raster.height);
      imgData.data.set(raster.data);
      octx.putImageData(imgData, 0, 0);

      const dataUrl = outCanvas.toDataURL("image/png");
      store(key, dataUrl);
      return dataUrl;
    } catch {
      store(key, null);
      return null;
    } finally {
      if (img) {
        img.onload = null;
        img.onerror = null;
        img.src = "";
      }
      if (sampleCanvas) {
        sampleCanvas.width = 0;
        sampleCanvas.height = 0;
      }
      if (outCanvas) {
        outCanvas.width = 0;
        outCanvas.height = 0;
      }
    }
  })().finally(() => {
    inflight.delete(key);
  });

  inflight.set(key, task);
  return task;
}

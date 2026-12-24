// Adapted from rust-glass 0.4.0, src/gpu/glass.wgsl (bevel, lens and field).
// Copyright (c) 2026 Mohammad Amara. See public/rust-glass-MIT.txt.
function bevel(t: number) {
  const u = 1 - Math.min(1, Math.max(0, t));
  return 1 - Math.sqrt(1 - u * u);
}

// Encode the normal times the lens profile in R/G. The filter samples the
// live backdrop, so scroll, playback and slider changes need no new bitmap.
// material.rs: the outer bend is relative to the selected refraction.
const lenses = {
  surface: { depth: 13, rim: 3 / 17, rimDepth: 4 },
  panel:   { depth: 26, rim: 4 / 34, rimDepth: 5 },
  thumb:   { depth: 9.4, rim: 6 / 20, rimDepth: 1.6 },
  segment: { depth: 9.4 * .55, rim: 6 / 20, rimDepth: 1.6 },
  blob:    { depth: 8, rim: 0, rimDepth: 2 },
};
type Lens = keyof typeof lenses;

const LENS_CACHE_MAX = 64;
const lensCache = new Map<string, string>();

const SQUIRCLE_N = 2 ** 1.5;
const SQUIRCLE_INV_N = 1 / SQUIRCLE_N;
const SQUIRCLE_NM1 = SQUIRCLE_N - 1;

function lensMap(width: number, height: number, style: CSSStyleDeclaration, kind: Lens) {
  const profile = lenses[kind];
  const scale = Math.min(1, 960 / Math.max(width, height), Math.sqrt(160000 / (width * height)));
  const w = Math.max(1, Math.round(width * scale));
  const h = Math.max(1, Math.round(height * scale));
  const half = Math.min(width, height) / 2;
  const radius = (value: string) => Math.min(parseFloat(value) || 0, half);
  const top = radius(style.borderTopLeftRadius), bottom = radius(style.borderBottomLeftRadius);
  // Chrome reports every shape as superellipse(n). `round` is 1, not a squircle.
  const continuous = parseFloat(style.getPropertyValue("corner-top-left-shape").replace("superellipse(", "")) > 1;

  const key = `${w}x${h}:${Math.round(width)}x${Math.round(height)}:${Math.round(top * 2)}:${Math.round(bottom * 2)}:${continuous ? 1 : 0}:${kind}`;
  const cached = lensCache.get(key);
  if (cached !== undefined) {
    lensCache.delete(key);
    lensCache.set(key, cached);
    return cached;
  }

  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const pixels = ctx.createImageData(w, h);
  const data = pixels.data;
  // Pre-fill neutral displacement (R=128, G=128, B=0, A=255) so flat interior pixels can be skipped.
  new Uint32Array(data.buffer).fill(0xff008080);

  const invDepth = 1 / Math.min(half, profile.depth);
  const rimGain = profile.rim;
  const invRim = 1 / profile.rimDepth;
  // The lifted tab has a second, wider bend behind its edge (Material::BLOB).
  const depth = Math.min(half, kind === "blob" ? 26 : profile.depth);
  const halfW = width / 2;
  const halfH = height / 2;
  const sx = width / w;
  const sy = height / h;
  // Pixels beyond both bends have no displacement.
  const innerX = halfW - depth;
  const innerY = halfH - depth;

  for (let y = 0; y < h; y++) {
    const py = (y + 0.5) * sy - halfH;
    const apy = py < 0 ? -py : py;
    const r = py < 0 ? top : bottom;
    const dy = apy - halfH + r;
    const ySign = py < 0 ? -1 : py > 0 ? 1 : 0;
    const inInnerY = apy < innerY;
    const cornerBoundX = halfW - r;
    const rowOff = y * w;
    for (let x = 0; x < w; x++) {
      const px = (x + 0.5) * sx - halfW;
      const apx = px < 0 ? -px : px;
      // Only skip pixels outside the rounded corner box where inset is guaranteed >= depth.
      if (inInnerY && apx < innerX && (dy <= 0 || apx <= cornerBoundX)) continue;
      const dx = apx - halfW + r;
      let nx = dx > 0 ? dx : 0;
      let ny = dy > 0 ? dy : 0;
      let len = Math.sqrt(nx * nx + ny * ny);
      let inset = r - len - (dx > dy ? (dx < 0 ? dx : 0) : (dy < 0 ? dy : 0));
      if (continuous && dx > 0 && dy > 0) {
        // common.wgsl sd_squircle, simplified for equal x/y corner radii.
        const distance = (dx ** SQUIRCLE_N + dy ** SQUIRCLE_N) ** SQUIRCLE_INV_N;
        nx = dx ** SQUIRCLE_NM1;
        ny = dy ** SQUIRCLE_NM1;
        len = Math.sqrt(nx * nx + ny * ny);
        inset = (r - distance) * distance ** SQUIRCLE_NM1 / len;
      }
      if (inset >= depth) continue;
      let shift = rimGain * bevel(inset * invRim) - bevel(inset * invDepth);
      if (kind === "blob" && inset > 0) shift += (6 / 24) * Math.sin(Math.PI * inset / depth) ** 2;
      if (shift === 0) continue;
      const xSign = px < 0 ? -1 : px > 0 ? 1 : 0;
      const i = 4 * (rowOff + x);
      const s = 127 * shift;
      data[i] = 128 + s * xSign * (len ? nx / len : (dx > dy ? 1 : 0));
      data[i + 1] = 128 + s * ySign * (len ? ny / len : (dy >= dx ? 1 : 0));
    }
  }
  ctx.putImageData(pixels, 0, 0);
  const url = canvas.toDataURL();
  if (lensCache.size >= LENS_CACHE_MAX) {
    const oldest = lensCache.keys().next().value;
    if (oldest !== undefined) lensCache.delete(oldest);
  }
  lensCache.set(key, url);
  return url;
}

let nextId = 0;

// WebKit and Gecko support CSS blur but do not reliably sample an SVG
// displacement map in backdrop-filter.
export const canRefract = typeof CSS !== "undefined" && CSS.supports("backdrop-filter", "url(#lens)")
  && /Chrom(e|ium)\//.test(navigator.userAgent);

export function createLens(node: HTMLElement, kind: Lens) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("aria-hidden", "true");
  svg.style.cssText = "position:absolute;width:0;height:0;pointer-events:none";
  const filter = document.createElementNS(ns, "filter");
  filter.id = `glyph-lens-${++nextId}`;
  filter.setAttribute("color-interpolation-filters", "sRGB");
  filter.setAttribute("x", "0%");
  filter.setAttribute("y", "0%");
  filter.setAttribute("width", "100%");
  filter.setAttribute("height", "100%");
  const map = document.createElementNS(ns, "feImage");
  map.setAttribute("preserveAspectRatio", "none");
  map.setAttribute("result", "lens");
  const bend = document.createElementNS(ns, "feDisplacementMap");
  bend.setAttribute("in", "SourceGraphic");
  bend.setAttribute("in2", "lens");
  bend.setAttribute("xChannelSelector", "R");
  bend.setAttribute("yChannelSelector", "G");
  filter.append(map, bend);
  svg.append(filter);
  document.body.append(svg);

  let timer = 0;
  function paint() {
    const w = node.clientWidth, h = node.clientHeight;
    if (!w || !h) return;
    const src = lensMap(w, h, getComputedStyle(node), kind);
    if (!src) return;
    map.setAttribute("href", src);
    node.style.setProperty("--lens", `url(#${filter.id})`);
  }
  const observer = new ResizeObserver(() => {
    // Stretch the previous map while a panel slides open or is resized.
    clearTimeout(timer);
    if (map.hasAttribute("href")) timer = window.setTimeout(paint, 100);
    else paint();
  });
  observer.observe(node);
  return {
    setStrength(px: number) { bend.setAttribute("scale", String(2 * px)); },
    destroy() {
      observer.disconnect();
      clearTimeout(timer);
      svg.remove();
      node.style.removeProperty("--lens");
    },
  };
}

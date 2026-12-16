// Adapted from rust-glass 0.4.0, src/gpu/glass.wgsl (bevel, lens and field).
// Copyright (c) 2026 Mohammad Amara. See public/rust-glass-MIT.txt.
function bevel(t: number) {
  const u = 1 - Math.min(1, Math.max(0, t));
  return 1 - Math.sqrt(1 - u * u);
}

// Encode the normal times the lens profile in R/G. The filter samples the
// live backdrop, so scroll, playback and slider changes need no new bitmap.
type Lens = "surface" | "thumb" | "segment";

function lensMap(width: number, height: number, style: CSSStyleDeclaration, kind: Lens) {
  const thumb = kind !== "surface";
  const canvas = document.createElement("canvas");
  const scale = Math.min(1, 960 / Math.max(width, height), Math.sqrt(160000 / (width * height)));
  const w = canvas.width = Math.max(1, Math.round(width * scale));
  const h = canvas.height = Math.max(1, Math.round(height * scale));
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const pixels = ctx.createImageData(w, h);
  const half = Math.min(width, height) / 2;
  const radius = (value: string) => Math.min(parseFloat(value) || 0, half);
  const top = radius(style.borderTopLeftRadius), bottom = radius(style.borderBottomLeftRadius);
  const continuous = style.getPropertyValue("corner-top-left-shape").startsWith("superellipse(");
  const depth = Math.min(half, thumb ? 9.4 * (kind === "segment" ? 0.55 : 1) : 13);
  for (let y = 0; y < h; y++) {
    const py = (y + 0.5) * height / h - height / 2;
    const r = py < 0 ? top : bottom;
    const dy = Math.abs(py) - height / 2 + r;
    for (let x = 0; x < w; x++) {
      const px = (x + 0.5) * width / w - width / 2;
      const dx = Math.abs(px) - width / 2 + r;
      let nx = Math.max(dx, 0), ny = Math.max(dy, 0);
      let len = Math.sqrt(nx * nx + ny * ny);
      let inset = r - len - Math.min(Math.max(dx, dy), 0);
      if (continuous && dx > 0 && dy > 0) {
        // common.wgsl sd_squircle, simplified for equal x/y corner radii.
        const n = 2 ** 1.5;
        const distance = (dx ** n + dy ** n) ** (1 / n);
        nx = dx ** (n - 1);
        ny = dy ** (n - 1);
        len = Math.sqrt(nx * nx + ny * ny);
        inset = (r - distance) * distance ** (n - 1) / len;
      }
      const shift = (thumb ? 6 / 20 : 3 / 17) * bevel(inset / (thumb ? 1.6 : 4)) - bevel(inset / depth);
      const i = 4 * (y * w + x);
      pixels.data[i] = 128 + 127 * shift * Math.sign(px) * (len ? nx / len : Number(dx > dy));
      pixels.data[i + 1] = 128 + 127 * shift * Math.sign(py) * (len ? ny / len : Number(dy >= dx));
      pixels.data[i + 3] = 255;
    }
  }
  ctx.putImageData(pixels, 0, 0);
  return canvas.toDataURL();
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

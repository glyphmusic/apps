// The app's own icons (glyph-apps/assets/icons/ui, see docs/ICONS.md).
// Rendered via CSS `mask-image` with opaque `#fff` SVG geometry so overlapping
// strokes composite to a uniform silhouette before `currentColor` (including
// translucent tokens like `--dim` or `--faint`) is applied.
const files = import.meta.glob("$assets/icons/ui/*.svg", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const filledFiles = import.meta.glob("$assets/icons/ui-filled/*.svg", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** `src` without `<!-- … -->` comments; an unclosed one cuts off the rest.
 *  Repeats until none is left, so joined pieces cannot form a new one. */
function stripComments(src: string): string {
  let s = src;
  while (s.includes("<!--")) s = stripOnce(s);
  return s;
}

function stripOnce(src: string): string {
  let out = "";
  let i = 0;
  for (;;) {
    const start = src.indexOf("<!--", i);
    if (start < 0) return out + src.slice(i);
    out += src.slice(i, start);
    const end = src.indexOf("-->", start + 4);
    if (end < 0) return out;
    i = end + 3;
  }
}

const rawOutline: Record<string, string> = {};
const rawFilled: Record<string, string> = {};
for (const [path, src] of Object.entries(files)) {
  rawOutline[path.split("/").pop()!.replace(/\.svg$/, "")] = src;
}
for (const [path, src] of Object.entries(filledFiles)) {
  rawFilled[path.split("/").pop()!.replace(/\.svg$/, "")] = src;
}

// "Filled" style: icons without a filled variant get a thicker stroke instead.
const BOLD_STROKE = "2.6";

const icons: Record<string, string> = {};
const masks: Record<string, string> = {};
const filledIcons: Record<string, string> = {};
const filledMasks: Record<string, string> = {};

function sourceFor(name: string, filled: boolean): string | undefined {
  if (filled) {
    const direct = rawFilled[name];
    if (direct !== undefined) return direct;
    const base = rawOutline[name];
    return base !== undefined ? base.replace(/stroke-width="2"/g, `stroke-width="${BOLD_STROKE}"`) : undefined;
  }
  return rawOutline[name];
}

function buildSvg(src: string): string {
  const clean = stripComments(src).trim();
  // Size only the outer <svg>; rects inside keep their width / height.
  return clean.replace(/<svg\b[^>]*>/, (tag) =>
    tag.replace(/\s(width|height|class)="[^"]*"/g, "").replace("<svg", '<svg aria-hidden="true" width="100%" height="100%"'),
  );
}

function buildMask(src: string): string {
  const clean = stripComments(src).trim();
  const solid = clean.replace(/currentColor/g, "#fff").replace(/\s+/g, " ").replace(/>\s+</g, "><");
  return `url("data:image/svg+xml,${encodeURIComponent(solid)}")`;
}

/** SVG markup of icon `name` (empty when unknown). */
export function iconSvg(name: string, filled = false): string {
  const cache = filled ? filledIcons : icons;
  const hit = cache[name];
  if (hit !== undefined) return hit;
  const src = sourceFor(name, filled);
  const val = src !== undefined ? buildSvg(src) : "";
  cache[name] = val;
  return val;
}

/** CSS `mask-image` URL for icon `name` (empty when unknown). */
export function iconMask(name: string, filled = false): string {
  const cache = filled ? filledMasks : masks;
  const hit = cache[name];
  if (hit !== undefined) return hit;
  const src = sourceFor(name, filled);
  const val = src !== undefined ? buildMask(src) : "";
  cache[name] = val;
  return val;
}

/** Toggle icons that have a filled "on" variant (widgets/buttons.rs has_fill). */
export function hasFill(name: string): boolean {
  return ["heart", "list-music", "picture-in-picture-2", "layout-split", "thumbs-up", "pin"].includes(name);
}

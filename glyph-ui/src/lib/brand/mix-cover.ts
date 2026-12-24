// Brand cover for generated lists (docs/BRAND.md): an ASCII character field in
// the list's hue on a dark tint of it. Same seed, same cover. The mark and
// the label sit on top in markup (MixCard).

const hash = (s: string) => {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return (h >>> 0) % 2147483646 + 1;
};

export const mixBg = (hue: number, sat = 1) => `hsl(${hue} ${42 * sat}% 9%)`;

// These covers are up to 196 letters each. Home and the library draw several
// at once, again on every visit, so keep the last few pictures.
const FIELDS_MAX = 16;
const fields = new Map<string, HTMLCanvasElement>();
type Paint = (ctx: CanvasRenderingContext2D) => void;
function drawField(cv: HTMLCanvasElement, size: number, id: string, paint: Paint) {
  const dpr = Math.min(2, devicePixelRatio || 1);
  const px = Math.round(size * dpr);
  if (cv.width !== px) { cv.width = px; cv.height = px; }
  const ctx = cv.getContext("2d");
  if (!ctx) return;
  // The key changes once the web font is there, so the letters are redrawn.
  const key = `${px}|${id}|${document.fonts?.check('600 12px "JetBrains Mono"')}`;
  let field = fields.get(key);
  if (field) fields.delete(key);
  else {
    field = document.createElement("canvas");
    field.width = field.height = px;
    const c = field.getContext("2d");
    if (!c) return;
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    paint(c);
  }
  fields.set(key, field);
  if (fields.size > FIELDS_MAX) fields.delete(fields.keys().next().value!);
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.globalAlpha = 1;
  ctx.clearRect(0, 0, px, px);
  ctx.drawImage(field, 0, 0);
}

export function drawMixCover(cv: HTMLCanvasElement, size: number, hue: number, seed: string, sat = 1) {
  drawField(cv, size, ["mix", size, hue, seed, sat].join("|"), (ctx) => paintMixCover(ctx, size, hue, seed, sat));
}

function paintMixCover(ctx: CanvasRenderingContext2D, size: number, hue: number, seed: string, sat: number) {
  let s = hash(seed);
  const r = () => (s = (s * 16807) % 2147483647) / 2147483647;
  const blobs = Array.from({ length: 3 }, () => ({ x: 0.15 + r() * 0.8, y: r() * 0.6, w: 0.14 + r() * 0.18 }));
  // ASCII field: each cell gets a character, denser where the colour is
  // stronger. Monospace grid so the columns line up.
  const ramp = ".:-=+*#%@";
  const n = 14;
  const step = size / n;
  ctx.fillStyle = `hsl(${hue} ${70 * sat}% 64%)`;
  ctx.font = `600 ${step * 0.9}px ui-monospace, "JetBrains Mono", Consolas, monospace`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  for (let gy = 0; gy < n; gy++) {
    for (let gx = 0; gx < n; gx++) {
      const x = (gx + 0.5) / n, y = (gy + 0.5) / n;
      let v = 0;
      for (const b of blobs) v += Math.exp(-((x - b.x) ** 2 + (y - b.y) ** 2) / (b.w * b.w));
      // fade out towards the bottom so the label stays readable
      v = Math.min(1, v * 0.85) * (1 - 0.8 * Math.max(0, (y - 0.55) / 0.45));
      if (v < 0.06) continue;
      ctx.globalAlpha = 0.3 + v * 0.6;
      ctx.fillText(ramp[Math.min(ramp.length - 1, Math.floor(v * ramp.length))], (gx + 0.5) * step, (gy + 0.5) * step);
    }
  }
  ctx.globalAlpha = 1;
}

/** Short cover label that says what is in the mix: its genre or mood tag,
 *  else its name without "mix" ("Morning Mix" -> "morning"), else its first
 *  artist. Lowercase like the brand cover. */
export function mixLabel(mix: { title: string; tags?: string[]; tracks: { artist: string }[] }): string {
  const tag = mix.tags?.find((t) => t && t.toLowerCase() !== "fresh");
  const name = mix.title.replace(/\bdaily\b|\bmix\b|\d+/gi, "").replace(/\s+/g, " ").trim();
  const artist = mix.tracks[0]?.artist.split(/,|\s+&\s+| feat\.? | x /i)[0].trim();
  return (tag || name || artist || "mix").toLowerCase();
}

export type TileShape = "liked" | "recent" | "downloads" | "smart" | "playlist" | "album" | "folder" | "track";

/** Extract HSL hue (0..360) and saturation (0..1) from a packed 0xRRGGBB theme accent. */
export function accentHueSat(accent: number): { hue: number; sat: number } {
  const rr = ((accent >> 16) & 255) / 255, gg = ((accent >> 8) & 255) / 255, bb = (accent & 255) / 255;
  const mx = Math.max(rr, gg, bb), mn = Math.min(rr, gg, bb), d = mx - mn;
  let h = 0;
  if (d) h = mx === rr ? ((gg - bb) / d) % 6 : mx === gg ? (bb - rr) / d + 2 : (rr - gg) / d + 4;
  const s = mx === 0 ? 0 : d / (1 - Math.abs(mx + mn - 1));
  return { hue: Math.round(h * 60 + 360) % 360, sat: Math.min(1, s) };
}

/** ASCII background for library and fallback tiles; the real icon sits on top.
 *  Each kind gets characters that fit it, dimmed behind the centred icon. */
export function drawTileField(cv: HTMLCanvasElement, size: number, kind: TileShape, hue: number, sat = 1, seed?: string, iconSize?: number) {
  drawField(cv, size, [kind, size, hue, sat, seed, iconSize].join("|"), (ctx) => paintTileField(ctx, size, kind, hue, sat, seed, iconSize));
}

function paintTileField(ctx: CanvasRenderingContext2D, size: number, kind: TileShape, hue: number, sat: number, seed?: string, iconSize?: number) {
  const n = size < 48 ? 8 : size < 100 ? 12 : 14;
  // Exact clearance radius (icon box + half a glyph cell + margin) so ASCII
  // characters never touch or bleed behind the centred icon at any tile size.
  const safeR = ((iconSize ?? size * 0.36) * 0.68) / size + 0.55 / n + 0.02;
  if (safeR >= 0.48) return;
  let s = hash(seed ? `${kind}:${seed}` : kind);
  const motif = s % 4;
  const r = () => (s = (s * 16807) % 2147483647) / 2147483647;
  const step = size / n;
  ctx.fillStyle = `hsl(${hue} ${70 * sat}% 64%)`;
  ctx.font = `600 ${step * 0.9}px ui-monospace, "JetBrains Mono", Consolas, monospace`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  const heads = Array.from({ length: n }, () => Math.floor(r() * n));
  const bars = Array.from({ length: n }, () => 0.18 + r() * 0.72);
  const phase = r() * Math.PI * 2;
  const freq = 1.4 + r() * 1.1;
  for (let gy = 0; gy < n; gy++) {
    let pair = -2;
    const indent = (gy * 3 + Math.floor(r() * 2)) % Math.max(3, Math.floor(n / 2));
    for (let gx = 0; gx < n; gx++) {
      const u = (gx + 0.5) / n, v = (gy + 0.5) / n;
      const dx = u - 0.5, dy = v - 0.5;
      const dist = Math.hypot(dx, dy);
      if (dist < safeR) continue;
      const mid = Math.min(1, (dist - safeR) / 0.14);
      let ch = "", a = 0;
      if (kind === "liked") {
        if (gx === pair + 1) ch = "3";
        else if (gx < n - 1 && r() < 0.28) { ch = "<"; pair = gx; } else if (r() < 0.25) ch = ".";
        a = 0.2 + r() * 0.35;
      } else if (kind === "recent") {
        ch = gx % 3 === 1 ? ":" : String(Math.floor(r() * 10));
        a = 0.14 + r() * 0.3;
      } else if (kind === "downloads") {
        const d = gy - heads[gx];
        if (d === 0) { ch = "v"; a = 0.85; } else if (d < 0 && d > -5) { ch = r() < 0.5 ? "0" : "1"; a = 0.55 + d * 0.1; }
        else if (r() < 0.3) { ch = r() < 0.5 ? "0" : "1"; a = 0.12; }
      } else if (kind === "smart") {
        // The rule ID fixes the motif, orientation and texture across renames.
        const angle = Math.atan2(dy, dx);
        const wave = motif === 0 ? Math.cos(angle * 5 + phase + dist * 9)
          : motif === 1 ? Math.cos((dx + dy) * 8 * freq + phase)
          : motif === 2 ? Math.cos((Math.abs(dx) + Math.abs(dy)) * 30 + phase)
          : Math.cos(dy * 22 + Math.sin(dx * 9 + phase) * 2);
        const ramp = [".:+*#", ".:/%#", ".:<>+", ".:~=*"][motif];
        const strength = (wave + 1) * 0.4 + r() * 0.2;
        ch = ramp[Math.floor(strength * ramp.length)];
        a = 0.12 + strength * 0.64;
      } else if (kind === "playlist") {
        // Equalizer columns rising from the bottom
        const h = 1 - v;
        if (h <= bars[gx]) {
          const top = bars[gx] - h < 1 / n;
          ch = top ? "-" : h > bars[gx] * 0.55 ? ":" : "|";
          a = top ? 0.52 : 0.16 + (1 - h / bars[gx]) * 0.26;
        } else if (r() < 0.16) {
          ch = ".";
          a = 0.12;
        }
      } else if (kind === "album") {
        // Concentric vinyl grooves around the centre
        const ring = Math.sin(dist * 26);
        if (ring > 0.25 && dist > 0.12) {
          const ax = Math.abs(dx), ay = Math.abs(dy);
          if (ax > ay * 1.7) ch = dx < 0 ? "(" : ")";
          else if (ay > ax * 1.7) ch = "-";
          else ch = (dx * dy > 0) ? "\\" : "/";
          a = 0.16 + 0.24 * ((ring - 0.25) / 0.75);
        } else if (r() < 0.12) {
          ch = ".";
          a = 0.1;
        }
      } else if (kind === "folder") {
        // Directory tree branches
        if (gx === indent && gy % 2 === 0) { ch = gy % 4 === 0 ? "├" : "└"; a = 0.42; }
        else if (gx === indent + 1 && gy % 2 === 0) { ch = "─"; a = 0.32; }
        else if (gx === indent + 2 && gy % 2 === 0) { ch = "/"; a = 0.28; }
        else if (gx === 0 || (gx === 4 && gy % 2 === 1)) { ch = "│"; a = 0.2; }
        else if (r() < 0.2) { ch = r() < 0.4 ? "/" : "."; a = 0.14; }
      } else {
        // Track fallback: gentle seeded audio waveform
        const wave = 0.5 + 0.24 * Math.sin(u * Math.PI * 2 * freq + phase) * Math.cos(u * Math.PI + phase * 0.5);
        const wd = Math.abs(v - wave);
        if (wd < 0.08) { ch = "~"; a = 0.45; }
        else if (wd < 0.19) { ch = "-"; a = 0.26; }
        else if (wd < 0.32 && r() < 0.5) { ch = ":"; a = 0.16; }
        else if (r() < 0.16) { ch = "."; a = 0.11; }
      }
      if (!ch) continue;
      ctx.globalAlpha = Math.max(0.05, a * (0.2 + 0.8 * mid));
      ctx.fillText(ch, (gx + 0.5) * step, (gy + 0.5) * step);
    }
  }
  ctx.globalAlpha = 1;
}

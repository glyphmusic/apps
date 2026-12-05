// Brand cover for generated lists (docs/BRAND.md): an ASCII character field in
// the list's hue on a dark tint of it. Same seed, same cover. The mark and
// the label sit on top in markup (MixCard).

const hash = (s: string) => {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return (h >>> 0) % 2147483646 + 1;
};

export const mixBg = (hue: number) => `hsl(${hue} 42% 9%)`;

export function drawMixCover(cv: HTMLCanvasElement, size: number, hue: number, seed: string) {
  const dpr = Math.min(2, devicePixelRatio || 1);
  const px = Math.round(size * dpr);
  if (cv.width !== px) { cv.width = px; cv.height = px; }
  const ctx = cv.getContext("2d");
  if (!ctx) return;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, size, size);
  let s = hash(seed);
  const r = () => (s = (s * 16807) % 2147483647) / 2147483647;
  const blobs = Array.from({ length: 3 }, () => ({ x: 0.15 + r() * 0.8, y: r() * 0.6, w: 0.14 + r() * 0.18 }));
  // ASCII field: each cell gets a character, denser where the colour is
  // stronger. Monospace grid so the columns line up.
  const ramp = ".:-=+*#%@";
  const n = 14;
  const step = size / n;
  ctx.fillStyle = `hsl(${hue} 70% 64%)`;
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
  const artist = mix.tracks[0]?.artist.split(/,|&| feat\.? | x /i)[0].trim();
  return (tag || name || artist || "mix").toLowerCase();
}

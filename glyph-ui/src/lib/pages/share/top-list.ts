// Top songs and artists as a picture: number one large (songs) or the first
// three on a podium (artists), the others below with their cover or photo. The
// picture of number one, blurred, colours the background.
import type { ListRow } from "./chart-card";

type Text = (s: string, x: number, y: number, size: number, o?: { weight?: number; fill?: string; align?: CanvasTextAlign; max?: number }) => void;
export interface TopListArea { ctx: CanvasRenderingContext2D; text: Text; accent: string; width: number; height: number; pad: number }

const SOFT = "rgba(255,255,255,.68)";
const COVER = 300, ROW = 70, PIC = 54, GAP = 28;
const PODIUM = 330;

export function topListHeight(rows: ListRow[], round: boolean): number {
  const rest = Math.max(0, rows.length - (round ? 3 : 1));
  return (round ? PODIUM : COVER) + (rest ? GAP + rest * ROW : 0);
}

/** The first address that loads and may be drawn into a picture. */
async function load(find: ListRow["image"], large: boolean): Promise<HTMLImageElement | null> {
  const urls = await find?.(large).catch(() => []);
  for (const url of new Set(urls ?? [])) {
    if (!url) continue;
    const im = new Image();
    if (!/^(?:data:|blob:)/i.test(url)) im.crossOrigin = "anonymous";
    const ok = new Promise<boolean>((done) => {
      im.onload = () => done(im.naturalWidth > 0);
      im.onerror = () => done(false);
      setTimeout(() => done(false), 6000);
    });
    im.src = url;
    if (await ok) return im;
  }
  return null;
}

export function topListImages(rows: ListRow[], round: boolean) {
  return Promise.all(rows.map((r, i) => load(r.image, i < (round ? 3 : 1))));
}

/** Middle square of `im` as a square of `size`. */
function square(ctx: CanvasRenderingContext2D, im: HTMLImageElement, x: number, y: number, size: number) {
  const side = Math.min(im.naturalWidth, im.naturalHeight);
  ctx.drawImage(im, (im.naturalWidth - side) / 2, (im.naturalHeight - side) / 2, side, side, x, y, size, size);
}

/** Soft colours of `im` over the whole picture (canvas blur is missing in Safari's engine). */
export function drawBackdrop({ ctx, width, height }: TopListArea, im: HTMLImageElement | null) {
  if (im) {
    let from: HTMLCanvasElement | null = null;
    for (const size of [64, 16, 6, 16, 48]) {
      const c = document.createElement("canvas");
      c.width = c.height = size;
      const g = c.getContext("2d")!;
      g.imageSmoothingQuality = "high";
      if (from) g.drawImage(from, 0, 0, size, size);
      else square(g, im, 0, 0, size);
      from = c;
    }
    ctx.imageSmoothingQuality = "high";
    const side = Math.max(width, height);
    ctx.drawImage(from!, (width - side) / 2, 0, side, side);
  }
  const shade = ctx.createLinearGradient(0, 0, 0, height);
  shade.addColorStop(0, "rgba(14,14,16,.5)");
  shade.addColorStop(0.45, "rgba(14,14,16,.72)");
  shade.addColorStop(1, "rgba(14,14,16,.92)");
  ctx.fillStyle = shade;
  ctx.fillRect(0, 0, width, height);
}

export function drawTopList(area: TopListArea, rows: ListRow[], round: boolean, images: (HTMLImageElement | null)[], top: number) {
  const { ctx, text, accent, width, pad } = area;

  /** Cover or round photo; without one a tile with the first letter. */
  function picture(i: number, x: number, y: number, size: number) {
    const r = round ? size / 2 : size * 0.07 + 3;
    ctx.save();
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.arcTo(x + size, y, x + size, y + size, r);
    ctx.arcTo(x + size, y + size, x, y + size, r);
    ctx.arcTo(x, y + size, x, y, r);
    ctx.arcTo(x, y, x + size, y, r);
    ctx.closePath();
    ctx.clip();
    const im = images[i];
    if (im) square(ctx, im, x, y, size);
    else {
      const name = rows[i].name;
      ctx.fillStyle = `hsl(${[...name].reduce((h, ch) => (h * 31 + ch.codePointAt(0)!) % 360, 7)} 32% 26%)`;
      ctx.fillRect(x, y, size, size);
      text(([...name].find((ch) => /[\p{L}\p{N}]/u.test(ch)) ?? "?").toUpperCase(), x + size / 2, y + size * 0.65, size * 0.42, { weight: 700, align: "center" });
    }
    ctx.restore();
  }
  /** Breaks `s` into at most `max` lines; what does not fit ends in "…". */
  function lines(s: string, size: number, room: number, max: number): string[] {
    ctx.font = `700 ${size}px ${getComputedStyle(document.body).fontFamily}`;
    const out: string[] = [];
    for (const word of s.split(/\s+/)) {
      const longer = out.length ? `${out[out.length - 1]} ${word}` : word;
      if (out.length && (ctx.measureText(longer).width <= room || out.length === max)) out[out.length - 1] = longer;
      else out.push(word);
    }
    return out;
  }

  if (round) {
    // Second, first, third: the winner stands in the middle and higher.
    const places = [{ i: 0, x: width / 2, size: 230, y: top }, { i: 1, x: pad + 104, size: 170, y: top + 60 }, { i: 2, x: width - pad - 104, size: 170, y: top + 60 }];
    for (const p of places) {
      const row = rows[p.i];
      if (!row) continue;
      picture(p.i, p.x - p.size / 2, p.y, p.size);
      const r = p.i ? 20 : 25, by = p.y + p.size - r * 0.5;
      ctx.beginPath();
      ctx.arc(p.x, by, r, 0, Math.PI * 2);
      ctx.fillStyle = p.i ? "#f2f2f2" : accent;
      ctx.fill();
      text(String(p.i + 1), p.x, by + r * 0.38, r * 1.1, { weight: 700, fill: "#000", align: "center" });
      const line = p.y + p.size + (p.i ? 42 : 48);
      // A long name gets smaller before it is cut.
      const room = p.i ? 208 : 262, full = p.i ? 20 : 25;
      ctx.font = `700 ${full}px ${getComputedStyle(document.body).fontFamily}`;
      const size = Math.max(15, Math.min(full, (full * room) / ctx.measureText(row.name).width - 0.1));
      text(row.name, p.x, line, size, { weight: 700, align: "center", max: room });
      const small = row.note ?? row.sub;
      if (small) text(small, p.x, line + 24, 16, { fill: SOFT, align: "center", max: p.i ? 208 : 262 });
    }
  } else if (rows[0]) {
    const x = pad + COVER + 32, room = width - pad - x;
    picture(0, pad, top, COVER);
    const name = lines(rows[0].name, 34, room, 3);
    let y = top + (COVER - (70 + name.length * 40 + 64)) / 2 + 56;
    text("1", x, y, 74, { weight: 700, fill: accent });
    y += 14;
    for (const l of name) text(l, x, (y += 40), 34, { weight: 700, max: room });
    if (rows[0].sub) text(rows[0].sub, x, (y += 32), 20, { max: room });
    if (rows[0].note) text(rows[0].note, x, y + 30, 17, { fill: SOFT, max: room });
  }

  const first = round ? 3 : 1, from = top + (round ? PODIUM : COVER) + GAP;
  rows.slice(first).forEach((row, k) => {
    const i = k + first, mid = from + k * ROW + ROW / 2, x = pad + 40 + PIC + 18;
    text(String(i + 1), pad + 12, mid + 7, 20, { weight: 700, fill: SOFT, align: "center" });
    picture(i, pad + 40, mid - PIC / 2, PIC);
    const room = width - pad - x - (row.note ? 190 : 0);
    text(row.name, x, mid + (row.sub ? -3 : 7), 20, { weight: 600, max: room });
    if (row.sub) text(row.sub, x, mid + 20, 16, { fill: SOFT, max: room });
    if (row.note) text(row.note, width - pad, mid + 6, 16, { fill: SOFT, align: "right", max: 180 });
  });
}

// A chart (stats, taste, server dashboard) as a picture to save or share. Drawn on its own
// canvas, so it looks the same from a phone and from a wide window.
import { getLang } from "../../i18n.svelte";
import { drawBackdrop, drawTopList, topListHeight, topListImages, type TopListArea } from "./top-list";

/** `share` 0..1 is named as a percentage; `fill` 0..1 is the bar's length when it differs. */
export interface BarRow { name: string; share: number | null; fill?: number; note?: string }
/** `alpha`: a step of the same colour. */
export interface RingSlice { label: string; value: number; color: string; alpha?: number }
/** `image`: addresses of the cover or photo, best first (`large`: for a big place). */
export interface ListRow { name: string; sub?: string; note?: string; image?: (large: boolean) => Promise<(string | null | undefined)[]> }
export type Chart =
  | { kind: "line"; days: string[]; values: number[]; fmt: (v: number) => string }
  /** `whole`: what the full ring stands for (default: all slices). `fmt`: also name each value. */
  | { kind: "ring"; slices: RingSlice[]; total: string; whole?: number; fmt?: (v: number) => string }
  | { kind: "bars"; rows: BarRow[] }
  /** Top songs (covers) or, `round`, top artists (photos). */
  | { kind: "list"; rows: ListRow[]; round?: boolean }
  /** 24-hour clock, midnight on top. */
  | { kind: "hours"; values: number[]; middle: string }
  | { kind: "radar"; axes: { name: string; value: number; note: string }[] };
export interface ChartCard { title: string; value?: string; sub?: string; chart: Chart }

const W = 800, PAD = 44, SCALE = 2;
const TEXT = "#f2f2f2", DIM = "#9a9aa2", TRACK = "rgba(255,255,255,.09)";
const LINE_H = 300, RING = 240, RING_ROW = 38, BAR_ROW = 48, ROUND = 460;

function chartHeight(c: Chart): number {
  if (c.kind === "line") return LINE_H;
  if (c.kind === "ring") return Math.max(RING, c.slices.length * RING_ROW);
  if (c.kind === "hours" || c.kind === "radar") return ROUND;
  if (c.kind === "list") return topListHeight(c.rows, !!c.round);
  return c.rows.length * BAR_ROW;
}

export async function chartImage(card: ChartCard): Promise<File> {
  const family = getComputedStyle(document.body).fontFamily;
  const accent = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() || "#ff5fd2";
  const color = (c: string) => (c === "var(--accent)" ? accent : c);
  const list = card.chart.kind === "list" ? card.chart : null;
  const images = list ? await topListImages(list.rows, !!list.round) : [];
  await Promise.all([500, 600, 700].map((w) => document.fonts.load(`${w} 18px ${family}`, card.title).catch(() => [])));

  const top = PAD + (list ? 44 : 28) + (card.value ? 74 : 0) + (card.sub ? 28 : 0) + 24;
  const bottom = top + chartHeight(card.chart);
  const height = bottom + 82;
  const canvas = document.createElement("canvas");
  canvas.width = W * SCALE;
  canvas.height = height * SCALE;
  const ctx = canvas.getContext("2d")!;
  ctx.scale(SCALE, SCALE);
  ctx.fillStyle = "#141416";
  ctx.fillRect(0, 0, W, height);

  /** One line of text; longer than `max` it ends in "…". */
  function text(s: string, x: number, y: number, size: number, o: { weight?: number; fill?: string; align?: CanvasTextAlign; max?: number } = {}) {
    ctx.font = `${o.weight ?? 500} ${size}px ${family}`;
    ctx.fillStyle = o.fill ?? TEXT;
    ctx.textAlign = o.align ?? "left";
    let out = s;
    if (o.max) while (out.length > 1 && ctx.measureText(out).width > o.max) out = `${out.replace(/…$/, "").slice(0, -1)}…`;
    ctx.fillText(out, x, y);
  }
  function stroke(x1: number, y1: number, x2: number, y2: number, style: string, width: number, cap: CanvasLineCap = "butt") {
    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.strokeStyle = style;
    ctx.lineWidth = width;
    ctx.lineCap = cap;
    ctx.stroke();
  }

  const area: TopListArea = { ctx, text, accent, width: W, height, pad: PAD };
  if (list) drawBackdrop(area, images[0]);

  let y = PAD + (list ? 28 : 18);
  text(card.title, PAD, y, list ? 36 : 22, { weight: list ? 700 : 600, fill: card.value ? DIM : TEXT, max: W - 2 * PAD });
  if (card.value) text(card.value, PAD, (y += 70), 64, { weight: 700 });
  if (card.sub) text(card.sub, PAD, y + 34, 18, { fill: list ? "rgba(255,255,255,.68)" : DIM, max: W - 2 * PAD });

  const c = card.chart;
  if (c.kind === "line") {
    const max = Math.max(1, ...c.values), n = c.values.length;
    const marks = [0, 0.5, 1].map((k) => ({ k, label: c.fmt(Math.round(max * k)) }));
    ctx.font = `500 15px ${family}`;
    const left = PAD + Math.max(...marks.map((m) => ctx.measureText(m.label).width)) + 14;
    const right = W - PAD - 6, base = bottom - 34;
    const px = (i: number) => left + (n > 1 ? i / (n - 1) : 0) * (right - left);
    const py = (v: number) => base - (v / max) * (base - top - 10);
    for (const m of marks) {
      stroke(left, py(max * m.k), right, py(max * m.k), "rgba(255,255,255,.07)", 1);
      text(m.label, left - 14, py(max * m.k) + 5, 15, { fill: DIM, align: "right" });
    }
    // "2026-03-14", or "2026-03" for a whole month.
    const day = (d: string) => new Date(`${d.length === 7 ? `${d}-01` : d}T00:00:00Z`).toLocaleDateString(getLang(),
      d.length === 7 ? { month: "short", year: "numeric", timeZone: "UTC" } : { day: "numeric", month: "short", timeZone: "UTC" });
    for (const i of new Set([0, Math.floor((n - 1) / 2), n - 1])) {
      text(day(c.days[i]), px(i), bottom - 4, 15, { fill: DIM, align: i === 0 ? "left" : i === n - 1 ? "right" : "center" });
    }
    const line = new Path2D();
    c.values.forEach((v, i) => (i ? line.lineTo(px(i), py(v)) : line.moveTo(px(i), py(v))));
    const area = new Path2D(line);
    area.lineTo(px(n - 1), base);
    area.lineTo(px(0), base);
    area.closePath();
    const fill = ctx.createLinearGradient(0, top, 0, base);
    fill.addColorStop(0, accent);
    fill.addColorStop(1, "rgba(20,20,22,0)");
    ctx.globalAlpha = 0.24;
    ctx.fillStyle = fill;
    ctx.fill(area);
    ctx.globalAlpha = 1;
    ctx.strokeStyle = accent;
    ctx.lineWidth = 3;
    ctx.lineJoin = ctx.lineCap = "round";
    ctx.stroke(line);
    ctx.beginPath();
    ctx.arc(px(n - 1), py(c.values[n - 1]), 5, 0, Math.PI * 2);
    ctx.fillStyle = accent;
    ctx.fill();
  } else if (c.kind === "ring") {
    const mid = (top + bottom) / 2, cx = PAD + RING / 2, r = RING / 2 - 14;
    const sum = c.whole ?? c.slices.reduce((a, s) => a + Math.max(0, s.value), 0);
    const gap = c.slices.filter((s) => s.value > 0).length > 1 ? 3 / r : 0;
    ctx.lineCap = "butt";
    ctx.lineWidth = 28;
    ctx.beginPath();
    ctx.arc(cx, mid, r, 0, Math.PI * 2);
    ctx.strokeStyle = TRACK;
    ctx.stroke();
    let at = -Math.PI / 2;
    const x = PAD + RING + 40;
    c.slices.forEach((s, i) => {
      const len = sum > 0 ? (Math.max(0, s.value) / sum) * Math.PI * 2 : 0;
      if (len > 0) {
        ctx.beginPath();
        ctx.arc(cx, mid, r, at, at + Math.max(len / 2, len - gap));
        ctx.strokeStyle = color(s.color);
        ctx.lineWidth = 28;
        ctx.globalAlpha = s.alpha ?? 1;
        ctx.stroke();
        ctx.globalAlpha = 1;
      }
      at += len;
      const row = mid + (i - (c.slices.length - 1) / 2) * RING_ROW;
      ctx.beginPath();
      ctx.arc(x + 6, row, 6, 0, Math.PI * 2);
      ctx.fillStyle = color(s.color);
      ctx.globalAlpha = s.alpha ?? 1;
      ctx.fill();
      ctx.globalAlpha = 1;
      const share = sum > 0 ? (Math.max(0, s.value) / sum) * 100 : 0;
      text(s.label, x + 26, row + 6, 18, { max: c.fmt ? 262 : 340 });
      if (c.fmt) text(c.fmt(s.value), W - PAD - 66, row + 6, 18, { weight: 600, align: "right" });
      text(share > 0 && share < 1 ? "<1%" : `${Math.round(share)}%`, W - PAD, row + 6, 16, { fill: DIM, align: "right" });
    });
    text(c.total, cx, mid + 11, 32, { weight: 700, align: "center" });
  } else if (c.kind === "list") {
    drawTopList(area, c.rows, !!c.round, images, top);
  } else if (c.kind === "hours") {
    const cx = W / 2, cy = (top + bottom) / 2, inner = 124, outer = 218;
    const max = Math.max(1, ...c.values), peak = c.values.indexOf(max);
    ctx.beginPath();
    ctx.arc(cx, cy, outer + 10, 0, Math.PI * 2);
    ctx.strokeStyle = "rgba(255,255,255,.06)";
    ctx.lineWidth = 1;
    ctx.stroke();
    c.values.forEach((v, h) => {
      const a = (h / 24) * Math.PI * 2 - Math.PI / 2, k = v / max, r = inner + 4 + (outer - inner - 4) * k;
      ctx.globalAlpha = h === peak ? 1 : 0.2 + 0.55 * k;
      stroke(cx + Math.cos(a) * inner, cy + Math.sin(a) * inner, cx + Math.cos(a) * r, cy + Math.sin(a) * r, accent, 17, "round");
      ctx.globalAlpha = 1;
      if (h % 6 === 0) text(String(h).padStart(2, "0"), cx + Math.cos(a) * 94, cy + Math.sin(a) * 94 + 6, 16, { fill: DIM, align: "center" });
    });
    text(c.middle, cx, cy + 12, 34, { weight: 700, align: "center" });
  } else if (c.kind === "radar") {
    const cx = W / 2, cy = (top + bottom) / 2, r = 165, n = c.axes.length;
    const max = Math.max(0.0001, ...c.axes.map((a) => a.value));
    const at = (i: number, d: number) => {
      const a = (i / n) * Math.PI * 2 - Math.PI / 2;
      return [cx + Math.cos(a) * d, cy + Math.sin(a) * d] as const;
    };
    const shape = (d: (i: number) => number) => {
      ctx.beginPath();
      for (let i = 0; i < n; i++) ctx.lineTo(...at(i, d(i)));
      ctx.closePath();
    };
    const far = (i: number) => r * Math.max(0.15, Math.sqrt(c.axes[i].value / max));
    ctx.lineJoin = "round";
    ctx.lineWidth = 1;
    ctx.strokeStyle = "rgba(255,255,255,.1)";
    for (const k of [0.33, 0.66, 1]) { shape(() => r * k); ctx.stroke(); }
    c.axes.forEach((_, i) => stroke(cx, cy, ...at(i, r), "rgba(255,255,255,.08)", 1));
    shape(far);
    ctx.globalAlpha = 0.28;
    ctx.fillStyle = accent;
    ctx.fill();
    ctx.globalAlpha = 1;
    ctx.strokeStyle = accent;
    ctx.lineWidth = 3;
    ctx.stroke();
    c.axes.forEach((axis, i) => {
      ctx.beginPath();
      ctx.arc(...at(i, far(i)), 5, 0, Math.PI * 2);
      ctx.fillStyle = accent;
      ctx.fill();
      const [x, y] = at(i, r + 24);
      const side = Math.abs(x - cx) < 20 ? "center" : x > cx ? "left" : "right";
      const up = side !== "center" ? 0 : y < cy ? -12 : 12;
      text(axis.name, x, y + up, 18, { weight: 600, align: side, max: 190 });
      text(axis.note, x, y + up + 19, 15, { fill: DIM, align: side });
    });
  } else {
    const notes = c.rows.some((row) => row.note);
    c.rows.forEach((row, i) => {
      const mid = top + i * BAR_ROW + BAR_ROW / 2;
      const x = PAD + 200, end = W - PAD - (notes ? 190 : 66), r = 6;
      text(row.name, PAD, mid + 6, 18, { max: 184 });
      stroke(x + r, mid, end - r, mid, TRACK, 2 * r, "round");
      const fill = row.fill ?? row.share;
      if (fill) stroke(x + r, mid, Math.max(x + r, x + (end - x) * Math.min(1, fill) - r), mid, accent, 2 * r, "round");
      if (row.share != null) text(`${Math.round(row.share * 100)}%`, end + 66, mid + 6, 18, { weight: 600, align: "right" });
      if (row.note) text(row.note, W - PAD, mid + 6, 16, { fill: DIM, align: "right", max: row.share == null ? 180 : 116 });
    });
  }

  text("Glyph", PAD, height - 30, 18, { weight: 700 });
  text(new Date().toLocaleDateString(getLang(), { dateStyle: "medium" }), W - PAD, height - 30, 16, { fill: list ? "rgba(255,255,255,.68)" : DIM, align: "right" });

  const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/png"));
  if (!blob) throw new Error("PNG encoding failed");
  const now = new Date(), two = (v: number) => String(v).padStart(2, "0");
  const stamp = `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}-${two(now.getHours())}${two(now.getMinutes())}${two(now.getSeconds())}`;
  return new File([blob], `glyph-${stamp}.png`, { type: "image/png" });
}

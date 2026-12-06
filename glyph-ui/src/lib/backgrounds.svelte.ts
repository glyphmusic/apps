// Background pictures (Settings › Appearance › Background): the user's own
// and those plugins' looks bring (glyph_app::backgrounds). The one picked is
// `config.visuals.bg_image`; Background.svelte draws it instead of the glow.
import { backend } from "./api/backend";
import { app } from "./state.svelte";
import { t, tf } from "./i18n.svelte";
import { errText } from "./settings/util";

export interface BgItem { id: string; url: string; plugin: string | null; kind?: "image" | "video" }

/** Longest side a static picture is stored with (sharp on 4K screens). */
const MAX_SIDE = 3840;
/** Static pictures smaller than this (and not wider than MAX_SIDE) are stored as they are. */
const KEEP_BYTES = 3 * 1024 * 1024;
/** Maximum size for any stored background (matches Rust & browser store). */
const MAX_BYTES = 12 * 1024 * 1024;

export const bgs = $state({ items: [] as BgItem[], loaded: false, adding: false });

let loading: Promise<void> | null = null;

/** Reads the list (again after plugins changed). */
export function loadBackgrounds(): Promise<void> {
  loading ??= backend()
    .call<{ items: BgItem[] } | undefined>("backgrounds_list")
    .then((r) => { bgs.items = r?.items ?? []; bgs.loaded = true; })
    .catch(() => { bgs.loaded = true; })
    .finally(() => { loading = null; });
  return loading;
}

/** Item for background `id`, if it is (still) there. */
export function bgItem(id: string | undefined | null): BgItem | null {
  if (!id) return null;
  return bgs.items.find((b) => b.id === id) ?? null;
}

/** Address of background `id`, if it is (still) there. */
export function bgUrl(id: string | undefined | null): string | null {
  return bgItem(id)?.url ?? null;
}

/** True when a background item is a looping video (MP4/WebM) rather than an image or GIF. */
export function isVideoBg(item: BgItem | null | undefined): boolean {
  if (!item) return false;
  if (item.kind === "video") return true;
  if (item.kind === "image") return false;
  return /\.(mp4|webm)(\?|#|$)/i.test(item.id) || /\.(mp4|webm)(\?|#|$)/i.test(item.url);
}

export function setBackground(id: string) {
  return app.setConfig((c) => { c.visuals.bg_image = id; });
}

/** Lets the user pick an image, GIF, or small video file, stores it and shows it at once. */
export function pickBackground() {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = "image/png,image/jpeg,image/webp,image/gif,video/mp4,video/webm";
  input.onchange = () => {
    const f = input.files?.[0];
    if (f) void addBackground(f);
  };
  input.click();
}

export async function addBackground(file: File) {
  if (bgs.adding) return;
  bgs.adding = true;
  try {
    const data = await toBase64(await prepareBackground(file));
    const id = await backend().call<string>("background_add", { data });
    await loadBackgrounds();
    if (id) await setBackground(id);
  } catch (e) {
    app.toastProblem(errText(e) || t("bg.add_failed"));
  }
  bgs.adding = false;
}

/** Deletes one of the user's own backgrounds; the glow comes back if it was shown. */
export async function removeBackground(id: string) {
  if (app.config.visuals.bg_image === id) await setBackground("");
  try {
    await backend().call("background_remove", { id });
  } catch (e) {
    app.toastProblem(errText(e));
  }
  await loadBackgrounds();
}

/** True when a WebP file contains an ANIM chunk (animated WebP must not be rasterized to a still frame). */
async function isAnimatedWebp(file: File): Promise<boolean> {
  if (file.type !== "image/webp" && !/\.webp$/i.test(file.name)) return false;
  const head = new Uint8Array(await file.slice(0, 4096).arrayBuffer());
  for (let i = 12; i + 4 <= head.length; i++) {
    if (head[i] === 0x41 && head[i + 1] === 0x4e && head[i + 2] === 0x49 && head[i + 3] === 0x4d) return true;
  }
  return false;
}

/** Keeps GIFs, animated WebPs, and small videos untouched; scales down large static pictures. */
async function prepareBackground(file: File): Promise<Blob> {
  const isVideo = file.type === "video/mp4" || file.type === "video/webm" || /\.(mp4|webm)$/i.test(file.name);
  const isGif = file.type === "image/gif" || /\.gif$/i.test(file.name);
  if (isVideo || isGif || (await isAnimatedWebp(file))) {
    if (file.size === 0) throw new Error(t("bg.not_picture"));
    if (file.size > MAX_BYTES) throw new Error(tf("bg.too_large", { mb: MAX_BYTES / (1024 * 1024) }));
    return file;
  }
  return shrink(file);
}

/** The picture scaled down to MAX_SIDE (WebP, else JPEG), or as it is when already small. */
async function shrink(file: File): Promise<Blob> {
  let bmp: ImageBitmap;
  try {
    bmp = await createImageBitmap(file);
  } catch {
    throw new Error(t("bg.not_picture"));
  }
  const scale = Math.min(1, MAX_SIDE / Math.max(bmp.width, bmp.height));
  const ok = ["image/png", "image/jpeg", "image/webp"].includes(file.type);
  if (scale === 1 && ok && file.size <= KEEP_BYTES) { bmp.close(); return file; }
  const w = Math.max(1, Math.round(bmp.width * scale)), h = Math.max(1, Math.round(bmp.height * scale));
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const x = c.getContext("2d")!;
  x.imageSmoothingQuality = "high";
  x.drawImage(bmp, 0, 0, w, h);
  bmp.close();
  const enc = (type: string, q: number) => new Promise<Blob | null>((r) => c.toBlob(r, type, q));
  const webp = await enc("image/webp", 0.9);
  // Some engines write PNG when they can't write WebP: JPEG is smaller then.
  if (webp?.type === "image/webp") return webp;
  const jpg = await enc("image/jpeg", 0.9);
  if (!jpg) throw new Error(t("bg.add_failed"));
  return jpg;
}

async function toBase64(b: Blob): Promise<string> {
  const bytes = new Uint8Array(await b.arrayBuffer());
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

/** Average brightness (0..1) of an image, GIF, or video frame; null when it can't be read. */
export async function pictureLuma(url: string, video = false): Promise<number | null> {
  try {
    const c = document.createElement("canvas");
    c.width = c.height = 24;
    const x = c.getContext("2d", { willReadFrequently: true })!;
    if (video) {
      const v = document.createElement("video");
      v.crossOrigin = "anonymous";
      v.muted = true;
      v.playsInline = true;
      v.preload = "auto";
      v.src = url;
      await new Promise<void>((resolve, reject) => {
        const done = () => { cleanup(); resolve(); };
        const fail = () => { cleanup(); reject(new Error("video load failed")); };
        const cleanup = () => {
          v.removeEventListener("loadeddata", done);
          v.removeEventListener("error", fail);
        };
        v.addEventListener("loadeddata", done, { once: true });
        v.addEventListener("error", fail, { once: true });
      });
      x.drawImage(v, 0, 0, 24, 24);
      v.removeAttribute("src");
      v.load();
    } else {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.src = url;
      await img.decode();
      x.drawImage(img, 0, 0, 24, 24);
    }
    const d = x.getImageData(0, 0, 24, 24).data;
    let sum = 0;
    for (let i = 0; i < d.length; i += 4) sum += (0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2]) / 255;
    return sum / (d.length / 4);
  } catch {
    return null;
  }
}

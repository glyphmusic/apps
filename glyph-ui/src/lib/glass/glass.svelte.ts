import { MediaQuery } from "svelte/reactivity";
import { fx } from "../ui.svelte";
import { app } from "../state.svelte";
import { syncNativeGlass } from "./native";
import { canRefract, createLens } from "./lens";

// rust-glass Material::{CLEAR, REGULAR, THICK}, with a darker face for
// Glyph's light text. Keep the device preference independent of account sync.
export const presets = {
  clear:   { blur: 0.5, refraction: 24, tint: 34, rim: 85, saturation: 1.25 },
  regular: { blur: 4.2, refraction: 17, tint: 54, rim: 75, saturation: 1.45 },
  thick:   { blur: 11,  refraction: 34, tint: 72, rim: 75, saturation: 1.6 },
};
export const limits = { blur: 24, refraction: 40, tint: 100, rim: 100, saturation: 2, liquidity: 100 };
// iOS 26 and macOS 26 draw the material themselves (system.css). Only the
// tint and the motion are ours then.
export const systemGlass = typeof CSS !== "undefined" && CSS.supports("-apple-visual-effect", "-apple-system-glass-material");
export type Parameter = keyof typeof limits;
const storageKey = "glyph.glass";

function load() {
  const values = { enabled: false, musicStyle: false, liquidity: 50, ...presets.regular };
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey) ?? "null");
    if (typeof saved?.enabled === "boolean") values.enabled = saved.enabled;
    if (typeof saved?.musicStyle === "boolean") values.musicStyle = saved.musicStyle;
    for (const key of Object.keys(limits) as Parameter[]) {
      const n = saved?.[key];
      if (Number.isFinite(n)) values[key] = Math.max(0, Math.min(n, limits[key]));
    }
  } catch { /* Storage may be disabled in a private WebView. */ }
  return values;
}

export const glass = $state(load());
// ThumbFlex::liquid in rust-glass. Keep the middle at the original tuning,
// with a rigid lower stop and up to 60% more stretch above the midpoint.
export function glassFlex() {
  const t = glass.liquidity / 50;
  return t <= 1 ? t : 1 + .6 * (t - 1);
}
const reduced = new MediaQuery("(prefers-reduced-transparency: reduce), (forced-colors: active)");
export function glassPaused() {
  return fx.still || reduced.current;
}

export function glassActive() {
  return glass.enabled && !glassPaused();
}

// Blurring a full-width sheet is the most expensive thing a phone draws here.
// Phones with little memory, and those that drop frames while sheets slide,
// get a nearly opaque material without the blur for the rest of the session.
const SLOW_FRAME_MS = 24;
const memory = (globalThis.navigator as (Navigator & { deviceMemory?: number }) | undefined)?.deviceMemory;
const budget = $state({ lite: memory !== undefined && memory <= 4 });
let slow = 0, steady = 0;
export function watchSlide(duration: number) {
  if (budget.lite || steady > 2 || !app.compact || !glassActive()) return;
  const times: number[] = [];
  const start = performance.now();
  requestAnimationFrame(function frame(now) {
    times.push(now);
    if (performance.now() - start < duration) return void requestAnimationFrame(frame);
    // The first frames still mount the sheet. That is not the blur's fault.
    const gaps = times.slice(3).map((t, i) => t - times[i + 2]).sort((a, b) => a - b);
    if (gaps.length < 4 || document.hidden) return;
    if (gaps[gaps.length >> 1] <= SLOW_FRAME_MS) { steady++; slow = 0; }
    else if (++slow > 1) budget.lite = true;
  });
}

// Tauri's mini player is a separate WebView. Keep the two local
// preferences in sync without changing account or plugin configuration.
export function watchGlass() {
  const update = (event: StorageEvent) => {
    if (event.key === storageKey || event.key === null) Object.assign(glass, load());
  };
  window.addEventListener("storage", update);
  return () => window.removeEventListener("storage", update);
}

export function applyGlass(music: boolean) {
  const root = document.documentElement;
  const active = glassActive();
  syncNativeGlass(active);
  root.classList.toggle("liquid-glass", active);
  root.classList.toggle("system-glass", active && systemGlass);
  root.classList.toggle("system-glass-clear", glass.blur <= presets.clear.blur);
  root.classList.toggle("music-style", music);
  root.classList.toggle("glass-lite", active && app.compact && budget.lite);
  root.style.setProperty("--glass-blur", `${glass.blur}px`);
  root.style.setProperty("--glass-saturation", String(glass.saturation));
  root.style.setProperty("--glass-tint", String(glass.tint / 100));
  root.style.setProperty("--glass-rim", String(glass.rim / 100));
  const flex = fx.reduce ? 0 : glassFlex();
  root.style.setProperty("--rg-flex", String(flex));
  root.style.setProperty("--rg-settle", `${.16 + .16 * flex}s cubic-bezier(.34, ${1 + .4 * flex}, .64, 1)`);
  try {
    const value = JSON.stringify(glass);
    if (localStorage.getItem(storageKey) !== value) localStorage.setItem(storageKey, value);
  } catch {}
}

// Only the raised thumb needs a lens (widgets/thumb.rs). On phones the bars
// and sheets skip it: bending the edge of a moving sheet runs a displacement
// filter over all of it in every frame, behind a tint that hides the result.
export function liftThumb(node: HTMLElement, kind: "thumb" | "blob" = "thumb") {
  if (!canRefract || !glassActive()) return;
  const lens = createLens(node, kind);
  lens.setStrength(kind === "blob" ? glass.refraction * (24 / 17) * (1 - .55 * glass.tint / 100) : glass.refraction);
  return lens.destroy;
}

// A separate backdrop layer keeps text crisp and fixed-position menus
// anchored to the viewport even inside a glass surface.
export function liquid(node: HTMLElement, kind: "bar" | "panel" | "rail" | "thumb" | false = "bar") {
  $effect(() => {
    if (!kind || !glassActive()) return;
    node.dataset.liquid = kind;
    const profile = kind === "thumb" ? "segment" : kind === "panel" ? "panel" : "surface";
    const lens = canRefract && !app.compact && node.dataset.part !== "settings" ? createLens(node, profile) : null;
    if (lens) $effect(() => lens.setStrength(kind === "thumb" ? glass.refraction * 0.72 : glass.refraction));
    return () => {
      lens?.destroy();
      delete node.dataset.liquid;
    };
  });
}

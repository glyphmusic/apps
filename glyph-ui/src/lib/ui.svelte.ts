// Small UI runtimes shared by the widgets (src/ui/widgets.rs UI_RT):
// tooltips, ASCII reveal, adaptive ink, press / pop feedback.
import type { Glow } from "./glow";
import { animateFrames, animationFps } from "./animation-frames";
import { tipFor } from "./i18n.svelte";
import { holdingStill } from "./motion";
import { scrolledLately } from "./scroll-intent";

// ---- tooltips (widgets/tooltip.rs) --------------------------------------
// Next to their button (below, or above near the bottom edge), never at the
// mouse. One at a time; the first waits 500 ms, the next opens at once while
// the mouse moves on within 0.8 s. A click hides it until the mouse leaves.
export const tipState = $state<{ label: string; rect: DOMRect | null; wrap: boolean; side: "below" | "above" | "right" | "left"; shown: boolean }>({ label: "", rect: null, wrap: false, side: "below", shown: false });
let tipTimer = 0;
let tipLast = 0;
let tipEl: HTMLElement | null = null;

export function tipsWarm() { return tipState.shown || performance.now() - tipLast < 800; }

function showTip(el: HTMLElement, label: string, opts: { instant?: boolean; wrap?: boolean; side?: "right" | "left" }) {
  clearTimeout(tipTimer);
  tipEl = el;
  const open = () => {
    if (tipEl !== el || !el.isConnected) return;
    const r = el.getBoundingClientRect();
    tipState.label = label; tipState.rect = r; tipState.wrap = !!opts.wrap;
    // Long wrapped tips need more room under the element before they go below.
    tipState.side = opts.side ?? (r.bottom > innerHeight - (opts.wrap ? 180 : 90) ? "above" : "below");
    tipState.shown = true;
  };
  if (opts.instant || tipsWarm()) open(); else tipTimer = window.setTimeout(open, 500);
}
function hideTip(el: HTMLElement) {
  if (tipEl !== el) return;
  clearTimeout(tipTimer);
  if (tipState.shown) tipLast = performance.now();
  tipState.shown = false; tipEl = null;
}
export function tipClosed() { tipLast = performance.now(); }

/** `use:tip={"Label"}` or `use:tip={{ label, wrap, instant, side, tap }}`; `use:tip={iconTip("heart")}`.
 *  Touch screens have no hover: there a tap on an explaining tip (`wrap`,
 *  or `tap: true`, like the (i) next to a setting) shows it at once; the
 *  next tap anywhere, a scroll or 5 s close it again. */
let tapTimer = 0;
let tapOff: (() => void) | null = null;
function closeTapTip() {
  clearTimeout(tapTimer);
  tapOff?.(); tapOff = null;
  if (tipEl) hideTip(tipEl);
}
export function tip(el: HTMLElement, arg: string | undefined | { label?: string; wrap?: boolean; instant?: boolean; side?: "right" | "left"; tap?: boolean }) {
  let a = typeof arg === "string" || arg == null ? { label: arg } : arg;
  const mouse = (e: PointerEvent) => e.pointerType === "mouse";
  const tappable = () => !!a.label && (a.tap ?? !!a.wrap);
  const enter = (e: PointerEvent) => { if (mouse(e) && a.label) showTip(el, a.label, a); };
  const leave = (e: PointerEvent) => { if (mouse(e)) hideTip(el); };
  const down = (e: PointerEvent) => { if (mouse(e) && tipEl === el) { clearTimeout(tipTimer); tipState.shown = false; } };
  const tap = (e: PointerEvent) => {
    if (mouse(e) || !tappable()) return;
    e.preventDefault();
    e.stopPropagation();
    const again = tipEl === el && tipState.shown;
    closeTapTip();
    if (again) return;
    showTip(el, a.label!, { ...a, instant: true });
    // Closes on the next tap or scroll (from the next frame, so this tap does not count).
    requestAnimationFrame(() => {
      const off = () => closeTapTip();
      addEventListener("pointerdown", off, { capture: true, once: true });
      addEventListener("scroll", off, { capture: true, once: true, passive: true });
      tapOff = () => { removeEventListener("pointerdown", off, { capture: true }); removeEventListener("scroll", off, { capture: true }); };
    });
    tapTimer = window.setTimeout(closeTapTip, 5000);
  };
  el.addEventListener("pointerenter", enter);
  el.addEventListener("pointerleave", leave);
  el.addEventListener("pointerdown", down);
  el.addEventListener("pointerup", tap);
  return {
    update(n: typeof arg) {
      a = typeof n === "string" || n == null ? { label: n } : n;
      if (tipEl === el && tipState.shown && a.label) tipState.label = a.label;
    },
    destroy() {
      if (tipEl === el) closeTapTip();
      el.removeEventListener("pointerenter", enter); el.removeEventListener("pointerleave", leave);
      el.removeEventListener("pointerdown", down); el.removeEventListener("pointerup", tap);
    },
  };
}
export const iconTip = (name: string) => tipFor(name);

// ---- ASCII reveal (widgets/indicators.rs) -------------------------------
/** `ascii`: ASCII effects on; `still`: performance mode (placeholder
 *  characters stand still, no decode effects); `reduce`: reduced motion. */
export const fx = $state({ ascii: true, still: false, reduce: false, t: 0 });
export const pageChrome = $state({ stickyTop: false });

/** Follow changes to the effects setting without restarting a running animation. */
export function animateUi(draw: FrameRequestCallback) {
  return animateFrames(draw, () => fx.still);
}

// ---- Motion: "system" follows the device, "reduce" / "full" override it ----
export type MotionPref = "system" | "reduce" | "full";
function readMotion(): MotionPref {
  try {
    const v = localStorage.getItem("glyph.motion");
    if (v === "reduce" || v === "full") return v;
  } catch {}
  return "system";
}
/** Per device (not synced): what one device needs says nothing about another. */
export const motion = $state({ pref: readMotion() });
let motionQuery: MediaQueryList | null = null;
function syncMotion() {
  fx.reduce = motion.pref === "reduce" || (motion.pref === "system" && !!motionQuery?.matches);
  // The classes drive the CSS (app.css) and every "is motion reduced?" check.
  const root = document.documentElement;
  root.classList.toggle("reduce-motion", fx.reduce);
  root.classList.toggle("full-motion", !fx.reduce);
}
/** Starts following the device setting; call once at start. */
export function watchMotion() {
  if (!motionQuery && typeof matchMedia !== "undefined") {
    motionQuery = matchMedia("(prefers-reduced-motion: reduce)");
    motionQuery.addEventListener("change", syncMotion);
  }
  syncMotion();
}
export function setMotion(pref: MotionPref) {
  motion.pref = pref;
  try {
    if (pref === "system") localStorage.removeItem("glyph.motion");
    else localStorage.setItem("glyph.motion", pref);
  } catch {}
  syncMotion();
}
/** Reduced motion, as picked in Settings > Appearance or by the device. */
export const reducedMotion = () =>
  typeof document !== "undefined" && document.documentElement.classList.contains("reduce-motion");
function initialSortDirs(): Record<string, "asc" | "desc"> {
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem("glyph:list-sort-dir") : null;
    const parsed = raw ? JSON.parse(raw) : null;
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}
export const listSortDirs = $state<Record<string, "asc" | "desc">>(initialSortDirs());
const reveals = new Map<string, number>();
const DECODE_RAMP = "#%&*+=-:.@$0X";

let stopReveal: (() => void) | undefined;
let revealUntil = 0;
function ensureRevealClock() {
  if (stopReveal || fx.still || fx.reduce || typeof requestAnimationFrame === "undefined" || (typeof document !== "undefined" && document.hidden)) return;
  stopReveal = animateFrames(() => {
    fx.t = performance.now();
    if (fx.t >= revealUntil || document.hidden || fx.still || fx.reduce) {
      stopReveal?.();
      stopReveal = undefined;
    }
  });
}

/** Keeps the ASCII reveal timestamp cache bounded across route changes. */
export function trimReveals(limit = 128): void {
  if (limit <= 0) {
    reveals.clear();
    return;
  }
  while (reveals.size > limit) {
    const oldest = reveals.keys().next();
    if (oldest.done) break;
    reveals.delete(oldest.value);
  }
}

/** Progress 0..1 of the reveal under `key` (starts the first time asked). */
export function revealK(key: string, dur = 0.9): number {
  if (!fx.ascii || fx.still || fx.reduce) return 1;
  void fx.t;
  let at = reveals.get(key);
  const now = performance.now();
  if (at == null) {
    at = now;
    reveals.set(key, at);
    if (reveals.size > 512) trimReveals(256);
  }
  const end = at + dur * 1000 + 80;
  if (now < end && (!stopReveal || end > revealUntil)) {
    revealUntil = Math.max(end, revealUntil);
    ensureRevealClock();
  }
  return Math.min(1, (now - at) / 1000 / dur);
}
export function revealRestart(key: string) {
  const now = performance.now();
  reveals.set(key, now);
  revealUntil = Math.max(revealUntil, now + 1200);
  ensureRevealClock();
}
export function resetReveals(prefix: string) { for (const k of [...reveals.keys()]) if (k.startsWith(prefix)) reveals.delete(k); }

/** `text` part-way decoded: the first `k` share is real, the rest flickers. */
export function decode(text: string, k: number): string {
  if (k >= 1 || fx.still || fx.reduce) return text;
  const chars = [...text], done = Math.floor(Math.max(0, k) * chars.length), tick = Math.floor(performance.now() / 1000 * animationFps());
  return chars.map((c, i) => (i < done || /\s/.test(c) ? c : DECODE_RAMP[(((Math.imul(i, 2654435761) ^ Math.imul(tick, 40503)) >>> 7) >>> 0) % DECODE_RAMP.length])).join("");
}

// Start the reveal clock only if an active reveal window is still open.
export function startRevealClock() {
  if (performance.now() < revealUntil) ensureRevealClock();
}

// ---- adaptive ink (theme.rs adaptive) -----------------------------------
// Text right on the glow turns dark where the glow under it is bright.
let glow: Glow | null = null;
const inked = new Set<HTMLElement>();
let inkTimer = 0;
let staticDarkInk = false;
let contrastMode: "auto" | "light" | "dark" = "auto";

function applyRootInk() {
  const rootDark = contrastMode === "dark" ? true : contrastMode === "light" ? false : (!glow && staticDarkInk);
  if (typeof document !== "undefined") {
    document.documentElement.classList.toggle("ink-dark", rootDark);
  }
  if (contrastMode !== "auto" || !glow) {
    for (const el of inked) el.classList.toggle("ink-dark", rootDark);
  }
}

export function setContrastMode(mode: string | undefined) {
  contrastMode = mode === "light" || mode === "dark" ? mode : "auto";
  applyRootInk();
  if (contrastMode === "auto" && glow) {
    updateInks();
  }
}
const glowSuspensions = new Set<string>();
const uiResumeListeners = new Set<() => void>();
let glowSuspendTimer = 0;
let glowTransient = false;

function syncGlowSuspension() {
  glow?.setSuspended(glowSuspensions.size > 0 || glowTransient);
}

/** True while an interactive layout resize (e.g. sidebar sash drag) is active. */
export function isUiSuspended(): boolean {
  return glowSuspensions.size > 0;
}

/** Suspends background canvas drawing and heavy layout observers while a UI interaction (e.g. sidebar resize) is active. */
export function setUiSuspended(key: string, suspended: boolean) {
  const was = glowSuspensions.size > 0;
  if (suspended) glowSuspensions.add(key);
  else glowSuspensions.delete(key);
  syncGlowSuspension();
  if (was && glowSuspensions.size === 0) {
    for (const cb of uiResumeListeners) cb();
  }
}

/** Temporarily pauses background canvas drawing while UI panels or views finish changing. */
export function suspendBackground(ms = 240) {
  glowTransient = true;
  syncGlowSuspension();
  clearTimeout(glowSuspendTimer);
  glowSuspendTimer = window.setTimeout(() => {
    glowSuspendTimer = 0;
    glowTransient = false;
    syncGlowSuspension();
  }, ms);
}

export function setGlow(g: Glow | null, solidDarkInk = false) {
  glow = g;
  staticDarkInk = g ? false : solidDarkInk;
  clearInterval(inkTimer);
  inkTimer = 0;
  applyRootInk();
  if (g) {
    syncGlowSuspension();
    inkTimer = window.setInterval(updateInks, 450);
  }
}
function updateInks() {
  if (contrastMode !== "auto") return;
  // Not while a page scrolls: reading where the text sits would cost the
  // scroll a frame; the next check comes a moment later.
  if (!glow || document.hidden || glow.isPaused() || holdingStill() || scrolledLately() || inked.size === 0) return;
  // Batch all layout reads before class writes to avoid forced synchronous reflows.
  const updates: [HTMLElement, boolean][] = [];
  for (const el of inked) {
    const lum = glow.lumAt(el.getBoundingClientRect());
    if (lum == null) continue;
    const v = Math.min(1, Math.max(0, lum)), lin = v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    updates.push([el, lin > 0.22]);
  }
  for (let i = 0; i < updates.length; i++) {
    updates[i][0].classList.toggle("ink-dark", updates[i][1]);
  }
}
/** `use:ink` on text that sits on the background. */
export function ink(el: HTMLElement) {
  inked.add(el);
  el.style.transition = "color .3s ease-out";
  if (contrastMode !== "auto" || !glow) {
    const dark = contrastMode === "dark" ? true : contrastMode === "light" ? false : staticDarkInk;
    el.classList.toggle("ink-dark", dark);
  }
  return { destroy() { inked.delete(el); } };
}

// ---- haptics (phone) --------------------------------------------------------
/** A short vibration on the phone: "tick" when a swipe passes the point where
 *  it acts, "confirm" when it did something, "hold" when a long press opens a
 *  menu. The Android app uses the system's touch feedback (follows the phone's
 *  vibration setting); a browser falls back to `navigator.vibrate`. */
export function haptic(kind: "tick" | "confirm" | "hold" = "tick") {
  try {
    const br = (window as unknown as { __GLYPH_ANDROID__?: { haptic?: (k: string) => void } }).__GLYPH_ANDROID__;
    if (typeof br?.haptic === "function") { br.haptic(kind); return; }
    navigator.vibrate?.(kind === "tick" ? 8 : kind === "hold" ? 14 : 18);
  } catch { /* no vibration here */ }
}

// ---- press / pop feedback (widgets::press, toggle pop) -------------------
/** `use:press`: holds the pressed peak while the pointer is down inside the
 *  element, and springs back on release or pointer leave. Quick clicks keep
 *  the peak for a brief minimum duration so the motion always reads clearly. */
export function press(el: HTMLElement, cls = "pressing") {
  const MIN_PEAK_MS = 100;
  let downAt = 0;
  let timer = 0;
  let active = false;

  const clearTimer = () => {
    if (timer) {
      clearTimeout(timer);
      timer = 0;
    }
  };
  const detachWin = () => {
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onLeave);
  };
  const releaseNow = () => {
    clearTimer();
    detachWin();
    active = false;
    el.classList.remove(cls);
  };
  const onLeave = () => {
    if (active) releaseNow();
  };
  const onUp = () => {
    if (!active) return;
    detachWin();
    active = false;
    const remain = MIN_PEAK_MS - (performance.now() - downAt);
    if (remain <= 0) {
      el.classList.remove(cls);
    } else {
      clearTimer();
      timer = window.setTimeout(() => {
        timer = 0;
        el.classList.remove(cls);
      }, remain);
    }
  };
  const onDown = (e: PointerEvent) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    clearTimer();
    downAt = performance.now();
    active = true;
    el.classList.add(cls);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onLeave);
  };

  el.addEventListener("pointerdown", onDown);
  el.addEventListener("pointerleave", onLeave);
  el.addEventListener("blur", onLeave);
  return {
    destroy() {
      releaseNow();
      el.removeEventListener("pointerdown", onDown);
      el.removeEventListener("pointerleave", onLeave);
      el.removeEventListener("blur", onLeave);
    },
  };
}

/** Buttons inside a song row handle their own Enter key. */
export function rowEnter(e: KeyboardEvent, activate?: () => void) {
  if (e.key !== "Enter" || e.target !== e.currentTarget || e.defaultPrevented) return;
  e.stopPropagation();
  activate?.();
}

/** Keyboard-initiated clicks have no pointer coordinates. */
export function menuPoint(e: MouseEvent) {
  if (e.detail === 0 && e.clientX === 0 && e.clientY === 0 && e.currentTarget instanceof HTMLElement) {
    const r = e.currentTarget.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  }
  return { x: e.clientX, y: e.clientY };
}

/** Press and hold (touch, pen) runs `fn` like a right-click, for buttons the
 *  phone's own hold handler (compact/cstate) leaves out. Mouse right-clicks
 *  keep going through `oncontextmenu`. No `fn`: does nothing. */
export function holdMenu(el: HTMLElement, fn: ((e: MouseEvent) => void) | undefined, { delayMs = 420, tolerancePx = 10 } = {}) {
  let handler = fn;
  let timer = 0, sx = 0, sy = 0, firedAt = -1e9;
  const mark = () => { if (handler) el.setAttribute("data-no-longpress", ""); else el.removeAttribute("data-no-longpress"); };
  const clear = () => { clearTimeout(timer); timer = 0; };
  const down = (e: PointerEvent) => {
    if (!handler || e.pointerType === "mouse") return;
    clear();
    sx = e.clientX; sy = e.clientY;
    timer = window.setTimeout(() => {
      timer = 0;
      firedAt = performance.now();
      haptic("hold");
      handler?.(new MouseEvent("contextmenu", { cancelable: true, clientX: sx, clientY: sy }));
    }, delayMs);
  };
  const move = (e: PointerEvent) => { if (timer && Math.hypot(e.clientX - sx, e.clientY - sy) > tolerancePx) clear(); };
  // The tap that ends the hold, and the system's own long-press menu, are swallowed.
  const recent = () => performance.now() - firedAt < 800;
  const click = (e: MouseEvent) => { if (recent()) { e.preventDefault(); e.stopImmediatePropagation(); firedAt = -1e9; } };
  const ctx = (e: MouseEvent) => { if (e.isTrusted && recent()) { e.preventDefault(); e.stopImmediatePropagation(); } };
  mark();
  el.addEventListener("pointerdown", down);
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", clear);
  el.addEventListener("pointercancel", clear);
  el.addEventListener("click", click, true);
  el.addEventListener("contextmenu", ctx, true);
  return {
    update(f: ((e: MouseEvent) => void) | undefined) { handler = f; mark(); },
    destroy() {
      clear();
      el.removeEventListener("pointerdown", down);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", clear);
      el.removeEventListener("pointercancel", clear);
      el.removeEventListener("click", click, true);
      el.removeEventListener("contextmenu", ctx, true);
    },
  };
}

/** Closes on a click outside `el` or on Escape. */
export function outside(el: HTMLElement, close: () => void) {
  const down = (e: PointerEvent) => { if (!el.contains(e.target as Node)) close(); };
  const key = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
  setTimeout(() => { addEventListener("pointerdown", down, true); addEventListener("keydown", key); });
  return { destroy() { removeEventListener("pointerdown", down, true); removeEventListener("keydown", key); } };
}

// ---- scroll edge fades (widgets/track_row.rs fade_edges) -----------------
export interface FadeEdgesOpts {
  /** Scroll axis ("y" default, or "x" for horizontal rows). */
  axis?: "x" | "y";
  /** Fade size in px for both edges when start/end aren't set separately. */
  size?: number;
  /** Start edge (top / left) fade size in px. */
  start?: number;
  /** End edge (bottom / right) fade size in px. */
  end?: number;
  /** Convenience aliases for `start` / `end` on vertical or horizontal frames. */
  top?: number;
  bottom?: number;
  left?: number;
  right?: number;
  /** Minimum overflow (px) before edges start fading. */
  minOverflow?: number;
  /** Disable temporarily (e.g. collapsed bio or desktop wrapper inside compact). */
  active?: boolean;
}

// Reading a size after a style change makes the browser lay the page out
// right away. Elements that each measured and then styled themselves did that
// once per element. Here all of them measure first and write after that.
type Measure = () => (() => void) | undefined;
const measureJobs = new Set<Measure>();
let measureFrame = 0;
function runMeasureJobs() {
  measureFrame = 0;
  const jobs = [...measureJobs];
  measureJobs.clear();
  const writes = jobs.map((measure) => measure());
  for (const write of writes) write?.();
}
/** Runs `measure` before the next paint, together with all others. It only
 *  reads and returns what to write. */
export function measureNext(measure: Measure) {
  measureJobs.add(measure);
  if (!measureFrame) measureFrame = requestAnimationFrame(runMeasureJobs);
}
export function dropMeasure(measure: Measure) {
  measureJobs.delete(measure);
}

/**
 * `use:fadeEdges`: applies a scroll-aware CSS `mask-image` fade to the start
 * and end edges of a scroll container whenever there is more content beyond
 * that edge, avoiding hard cutoffs and dark overlay seams against the glow.
 */
export function fadeEdges(el: HTMLElement, initial: FadeEdgesOpts = {}) {
  let opts = initial;
  let lastMask = "";
  const setMask = (mask: string) => {
    if (mask === lastMask) return;
    lastMask = mask;
    return () => {
      el.style.maskImage = mask;
      el.style.webkitMaskImage = mask;
    };
  };

  const update = () => {
    const axis = opts.axis ?? "y";
    const active = opts.active ?? true;
    if (!active) return setMask("");
    const total = axis === "y" ? el.clientHeight : el.clientWidth;
    const scrollTotal = axis === "y" ? el.scrollHeight : el.scrollWidth;
    const pos = axis === "y" ? el.scrollTop : el.scrollLeft;
    const max = scrollTotal - total;
    const minOverflow = opts.minOverflow ?? 32;

    let startK = 0;
    let endK = 0;
    if (total > 0 && max >= minOverflow) {
      const ramp = Math.min(40, Math.max(8, max * 0.5));
      startK = Math.min(1, Math.max(0, (pos - 2) / ramp));
      endK = Math.min(1, Math.max(0, (max - pos - 2) / ramp));
    }

    let mask = "";
    if (startK > 0.001 || endK > 0.001) {
      let s = opts.start ?? (axis === "y" ? opts.top : opts.left) ?? opts.size ?? 18;
      let e = opts.end ?? (axis === "y" ? opts.bottom : opts.right) ?? opts.size ?? 18;
      const cap = total * 0.85;
      if (s + e > cap && s + e > 0) {
        const scale = cap / (s + e);
        s *= scale;
        e *= scale;
      }
      const stops: string[] = [];
      if (startK > 0.001 && s > 1) {
        const pad = Math.min(2, s * 0.1);
        const span = s - pad;
        stops.push(
          `rgba(0,0,0,${(1 - startK).toFixed(3)}) 0px`,
          `rgba(0,0,0,${(1 - startK).toFixed(3)}) ${pad.toFixed(1)}px`,
          `rgba(0,0,0,${(1 - startK * 0.844).toFixed(3)}) ${(pad + span * 0.25).toFixed(1)}px`,
          `rgba(0,0,0,${(1 - startK * 0.5).toFixed(3)}) ${(pad + span * 0.5).toFixed(1)}px`,
          `rgba(0,0,0,${(1 - startK * 0.156).toFixed(3)}) ${(pad + span * 0.75).toFixed(1)}px`,
          `#000 ${s.toFixed(1)}px`,
        );
      } else {
        stops.push("#000 0px");
      }
      if (endK > 0.001 && e > 1) {
        const pad = Math.min(2, e * 0.1);
        const span = e - pad;
        stops.push(
          `#000 calc(100% - ${e.toFixed(1)}px)`,
          `rgba(0,0,0,${(1 - endK * 0.156).toFixed(3)}) calc(100% - ${(pad + span * 0.75).toFixed(1)}px)`,
          `rgba(0,0,0,${(1 - endK * 0.5).toFixed(3)}) calc(100% - ${(pad + span * 0.5).toFixed(1)}px)`,
          `rgba(0,0,0,${(1 - endK * 0.844).toFixed(3)}) calc(100% - ${(pad + span * 0.25).toFixed(1)}px)`,
          `rgba(0,0,0,${(1 - endK).toFixed(3)}) calc(100% - ${pad.toFixed(1)}px)`,
          `rgba(0,0,0,${(1 - endK).toFixed(3)}) 100%`,
        );
      } else {
        stops.push("#000 100%");
      }
      mask = `linear-gradient(${axis === "y" ? "to bottom" : "to right"}, ${stops.join(", ")})`;
    }

    return setMask(mask);
  };

  let later = 0;
  const schedule = () => {
    if (isUiSuspended()) return;
    // A sheet slides: fix the fade once it stands (a new mask would make
    // the phone draw the moving sheet again).
    if (holdingStill()) {
      if (!later) later = window.setTimeout(() => { later = 0; schedule(); }, 120);
      return;
    }
    measureNext(update);
  };

  uiResumeListeners.add(schedule);
  const ro = new ResizeObserver(schedule);
  const observeChildren = () => {
    ro.disconnect();
    ro.observe(el);
    for (const child of el.children) ro.observe(child);
  };
  observeChildren();

  const mo = new MutationObserver(() => {
    observeChildren();
    schedule();
  });
  mo.observe(el, { childList: true });

  // Worked out at the start of the next frame, not inside the scroll event:
  // reading the page size there forced the browser to lay the page out early.
  const onScroll = () => measureNext(update);
  el.addEventListener("scroll", onScroll, { passive: true });
  // Measure after the list has mounted, alongside the resize observer.
  schedule();

  return {
    update(next: FadeEdgesOpts = {}) {
      opts = next;
      schedule();
    },
    destroy() {
      dropMeasure(update);
      clearTimeout(later);
      uiResumeListeners.delete(schedule);
      el.removeEventListener("scroll", onScroll);
      ro.disconnect();
      mo.disconnect();
      if (lastMask) {
        el.style.maskImage = "";
        el.style.webkitMaskImage = "";
      }
    },
  };
}

/**
 * Closing a sheet or dialog on pointerdown removes its backdrop before the
 * tap ends, so the rest of that tap (mousedown/mouseup/click, which phones
 * send after the finger lifts) would land on whatever is underneath, e.g.
 * start a song. Call this when a backdrop tap closes something: the rest of
 * that one tap is swallowed.
 */
export function eatTap(ms = 600): void {
  if (typeof window === "undefined") return;
  const types = ["mousedown", "mouseup", "click", "dblclick", "contextmenu"] as const;
  const stop = (e: Event) => { e.preventDefault(); e.stopPropagation(); e.stopImmediatePropagation(); if (e.type === "click") off(); };
  const off = () => { clearTimeout(timer); for (const t of types) window.removeEventListener(t, stop, true); };
  for (const t of types) window.addEventListener(t, stop, true);
  const timer = setTimeout(off, ms);
}

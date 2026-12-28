import { smart } from "../smart-library.svelte";
import { app } from "../state.svelte";
import { announcements, dismissAnnouncement } from "../announcements.svelte";
import { collab } from "../collab.svelte";
import { jam } from "../jam.svelte";
import { fx, haptic, holdMenu, suspendBackground } from "../ui.svelte";
import type { ListKey, Track } from "../api/types";
import type { SongCredits } from "../api/song-credits";
import { holdStill } from "../motion";
import { pwa } from "../pwa.svelte";
import { cornerK } from "../corners";
import { watchSlide } from "../glass/glass.svelte";
import { cancelWarning, closeDetail, pl } from "../settings/plugins-state.svelte";
import { back as migrateBack, mg } from "../settings/migrate-state.svelte";
import { setup } from "../settings/account-setup.svelte";
import { crop, cancelCrop } from "../pages/profile/crop.svelte";
import { ac } from "../settings/account-state.svelte";
import { statsState } from "../pages/stats/stats.svelte";
import { admin } from "../admin/admin.svelte";
import { offline } from "../offline.svelte";

// Phone layout state (compact.rs / compact/now_playing.rs): Now Playing is a
// sheet over the page (it never enters the back history), lyrics open full
// screen, the queue and Connect are bottom sheets, the profile menu is a
// drawer from the left, settings a full screen list.
export const phone = $state({
  npOpen: false,
  /** Includes the interactive pull and the closing animation. */
  npMounted: false,
  /** How far Now Playing is pulled up from the mini bar (px) while the
   *  finger is still down: the sheet follows the finger, then opens or
   *  falls back on release. */
  npRise: 0,
  /** Height of the bottom stack (mini player + tabs), for bars that sit above it. */
  bottomH: 120,
  lyricsOpen: false,
  videoPickerOpen: false,
  songCredits: null as { track: Track; credits: SongCredits } | null,
  drawerOpen: false,
  settingsInPage: false,
  settingsSub: 0,
  /** Settings search bar open (top right of the settings list) + its text. */
  settingsSearch: false,
  settingsQuery: "",
  libFilter: 0,
  /** Library search bar open (grows from the search button up to the profile picture) + its text. */
  libSearch: false,
  libQuery: "",
  /** How far the page is scrolled (px): the list cover shrinks, the artist photo zooms. */
  scroll: 0,
  /** Resting scrollTop of PhoneListView's pull-to-reveal search/sort threshold. */
  listRevealH: 0,
  /** Open profile handle + avatar for the collapsed mobile top bar. */
  profileHandle: null as string | null,
  profileAvatar: null as string | null,
  profilePreview: null as "avatar" | "banner" | null,
  coverPreview: null as { src: string | ListKey; label: string } | null,
});

/** Reuse the artwork already displayed, including local and data-saver images.
 *  A playlist mosaic needs the whole list instead of just its first tile. */
export function holdCover(el: HTMLElement, options: { label: string; list?: ListKey }) {
  const hold = holdMenu(el, () => {
    if (claimedPointers.size) return;
    const { label, list } = options;
    const root = list ? el : el.querySelector(".current");
    const image = root?.querySelector<HTMLImageElement>("img:not(.hidden):last-of-type");
    const src = list && root?.querySelector(".mo") ? list : image?.naturalWidth && image.currentSrc;
    if (src) phone.coverPreview = { src, label };
  }, { delayMs: 1500, tolerancePx: 4 });
  const release = (e: TouchEvent) => {
    if (phone.coverPreview && e.cancelable) e.preventDefault();
  };
  el.addEventListener("touchend", release, { passive: false });
  return {
    update(next: typeof options) { options = next; },
    destroy() {
      hold.destroy();
      el.removeEventListener("touchend", release);
    },
  };
}

/** The browser moves scroll-linked effects itself (on its own thread, in
 *  step with the finger), so they never stutter when the page is busy.
 *  Older WebViews fall back to updating them from the scroll position. */
export const scrollFx = typeof CSS !== "undefined" && typeof CSS.supports === "function" && CSS.supports("animation-timeline: scroll()");

/** Constants of compact.rs. */
export const MINI_H = 64, TABS_H = 42, HEADER_H = 60, EDGE = 16, SIDE = 24, SWIPE_ACT = 72;

/** Elements that own their own pointer/touch drag gestures inside sheets.
 *  Because Svelte 5 delegates `onpointerdown` to the document root, calling
 *  `e.stopPropagation()` inside a delegated handler runs AFTER native
 *  `addEventListener("pointerdown", ...)` on ancestor sheets. Checking for
 *  these descendants up front stops outer sheet drags from hijacking them. */
const DRAG_IGNORE = "[data-drag-own], [data-no-sheet-drag], [role='slider'], input, textarea, select, [contenteditable='true']";

/** Active pointer IDs currently claimed by a `drag()` instance, so nested
 *  `use:drag` handlers (e.g. a horizontal row swipe inside a vertical sheet)
 *  never compete for the same gesture. */
const claimedPointers = new Map<number, HTMLElement>();

function ignoredByChild(target: EventTarget | null, host: HTMLElement): boolean {
  const node = target && typeof (target as Element).closest === "function" ? (target as Element) : null;
  const hit = node?.closest(DRAG_IGNORE);
  return !!hit && hit !== host && host.contains(hit);
}

function nestedScrollNotAtTop(target: EventTarget | null, host: HTMLElement): boolean {
  let node = target && "parentElement" in (target as object) ? (target as HTMLElement) : null;
  while (node && node !== host) {
    if (node.scrollTop > 0) {
      const oy = typeof getComputedStyle === "function" ? getComputedStyle(node).overflowY : (node.style?.overflowY ?? "");
      if (oy === "auto" || oy === "scroll" || oy === "overlay") return true;
    }
    node = node.parentElement;
  }
  return false;
}

/**
 * A finger drag on `el`: `move(dx, dy)` while dragging, `end(dx, dy, vx, vy)` on
 * release (velocities in px/ms). `axis` claims only drags along it (the other axis scrolls).
 */
export function drag(el: HTMLElement, opts: {
  axis?: "x" | "y" | "any";
  move?: (dx: number, dy: number) => void;
  end?: (dx: number, dy: number, vx: number, vy: number) => void;
  onlyAtTop?: () => boolean;
  tapOnRelease?: string;
}) {
  let o = opts;
  const directTap = !!opts.tapOnRelease && app.platform === "android";
  let start: { x: number; y: number; id: number; lx: number; ly: number; lt: number; vx: number; vy: number } | null = null;
  let touchStart: { x: number; y: number } | null = null;
  let claimed = false;
  let suppressClick = 0;
  // Moves are applied once per frame: a phone sends pointer moves faster
  // than it paints, and each one re-renders the sheet (Android lag).
  let pending: [number, number] | null = null;
  let raf = 0;
  const frames = typeof requestAnimationFrame === "function";
  const flush = () => {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    const p = pending; pending = null;
    if (p) o.move?.(p[0], p[1]);
  };
  const releaseClaim = (id?: number) => {
    if (id !== undefined) {
      if (claimedPointers.get(id) === el) claimedPointers.delete(id);
      return;
    }
    for (const [pid, owner] of claimedPointers) {
      if (owner === el) claimedPointers.delete(pid);
    }
  };
  const down = (e: PointerEvent) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    if (ignoredByChild(e.target, el)) { start = null; return; }
    if (o.axis === "y" && o.onlyAtTop && nestedScrollNotAtTop(e.target, el)) { start = null; return; }
    const owner = claimedPointers.get(e.pointerId);
    if (owner && owner !== el) { start = null; return; }
    suppressClick = 0;
    const now = performance.now();
    start = { x: e.clientX, y: e.clientY, id: e.pointerId, lx: e.clientX, ly: e.clientY, lt: now, vx: 0, vy: 0 };
    claimed = false;
  };
  const move = (e: PointerEvent) => {
    if (!start || e.pointerId !== start.id) return;
    if (phone.coverPreview) return;
    const owner = claimedPointers.get(e.pointerId);
    if (owner && owner !== el) { start = null; touchStart = null; return; }
    const dx = e.clientX - start.x, dy = e.clientY - start.y;
    const now = performance.now();
    const dt = Math.max(1, now - start.lt);
    const ivx = (e.clientX - start.lx) / dt, ivy = (e.clientY - start.ly) / dt;
    start.vx = start.vx * 0.35 + ivx * 0.65;
    start.vy = start.vy * 0.35 + ivy * 0.65;
    start.lx = e.clientX; start.ly = e.clientY; start.lt = now;
    if (!claimed) {
      if (Math.hypot(dx, dy) < 5) return;
      const horiz = Math.abs(dx) > Math.abs(dy) * 1.2;
      const vert = Math.abs(dy) > Math.abs(dx) * 1.2;
      const axis = o.axis ?? "any";
      if ((axis === "x" && !horiz) || (axis === "y" && !vert)) { start = null; touchStart = null; return; }
      if (axis === "y" && o.onlyAtTop && (!o.onlyAtTop() || dy < 0)) { start = null; touchStart = null; return; }
      claimed = true;
      claimedPointers.set(e.pointerId, el);
      try { el.setPointerCapture(e.pointerId); } catch { /* ignore */ }
    }
    e.preventDefault();
    e.stopPropagation();
    pending = [dx, dy];
    if (!frames) flush();
    else if (!raf) raf = requestAnimationFrame(flush);
  };
  const tstart = (e: TouchEvent) => {
    if (e.touches.length !== 1) { touchStart = null; return; }
    if (ignoredByChild(e.target, el)) { touchStart = null; return; }
    if (o.axis === "y" && o.onlyAtTop && nestedScrollNotAtTop(e.target, el)) { touchStart = null; return; }
    touchStart = { x: e.touches[0].clientX, y: e.touches[0].clientY };
  };
  const tmove = (e: TouchEvent) => {
    if (claimed) { e.preventDefault(); e.stopPropagation(); return; }
    if (claimedPointers.size > 0) return;
    if (!touchStart || e.touches.length !== 1) return;
    const dx = e.touches[0].clientX - touchStart.x, dy = e.touches[0].clientY - touchStart.y;
    if (Math.hypot(dx, dy) < 2) return;
    const horiz = Math.abs(dx) > Math.abs(dy) * 1.2;
    const vert = Math.abs(dy) > Math.abs(dx) * 1.2;
    const axis = o.axis ?? "any";
    if (axis === "x" && horiz) e.preventDefault();
    else if (axis === "y" && vert && (!o.onlyAtTop || (o.onlyAtTop() && dy > 0))) e.preventDefault();
    else if (axis === "any") e.preventDefault();
  };
  const tend = (e: TouchEvent) => {
    const first = touchStart;
    touchStart = null;
    // WebView can queue synthesized mouse events behind several draws.
    // Send a stationary tap through the normal click and long-press guards.
    if (!directTap || !o.tapOnRelease || !first || e.type !== "touchend" || e.touches.length ||
        !e.cancelable || e.defaultPrevented || !(e.target instanceof Element)) return;
    const button = e.target.closest("button");
    const last = e.changedTouches[0];
    if (!button?.matches(o.tapOnRelease) || !last || Math.hypot(last.clientX - first.x, last.clientY - first.y) >= 5) return;
    e.preventDefault();
    button.click();
  };
  const up = (e: PointerEvent) => {
    if (!start || e.pointerId !== start.id) return;
    const cancel = e.type === "pointercancel";
    const dx = cancel ? 0 : e.clientX - start.x, dy = cancel ? 0 : e.clientY - start.y;
    const stale = cancel || performance.now() - start.lt > 85;
    const vx = stale ? 0 : start.vx, vy = stale ? 0 : start.vy;
    const was = claimed;
    if (cancel || was) touchStart = null;
    start = null; claimed = false;
    releaseClaim(e.pointerId);
    if (was) {
      if (cancel) {
        if (raf) cancelAnimationFrame(raf);
        raf = 0;
        pending = null;
      } else {
        flush();
        suppressClick = performance.now();
      }
      o.end?.(dx, dy, vx, vy);
      e.preventDefault();
    }
  };
  const click = (e: MouseEvent) => {
    if (claimed || (suppressClick > 0 && performance.now() - suppressClick < 350)) {
      suppressClick = 0;
      e.stopPropagation();
      e.preventDefault();
    }
  };
  el.addEventListener("pointerdown", down);
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", up);
  // Smooth scrolling: a blocking touchmove listener makes the browser wait
  // for this page's code before every scroll step (stutter on Android, most
  // of all on song rows, which are everywhere). So the browser is told up
  // front which way it may scroll here (touch-action), and only drags that
  // must decide per move (pull down a sheet only when its list is at the
  // top) keep a blocking listener.
  const ta = o.axis === "x" ? "pan-y" : o.axis === "y" && !o.onlyAtTop ? "pan-x" : o.axis === "any" || !o.axis ? "none" : "";
  el.addEventListener("touchstart", tstart, { passive: true });
  const listenMove = () => el.addEventListener("touchmove", tmove, { passive: false });
  // Finish mounting the list before reading styles. Otherwise every song
  // row forces a fresh layout while its siblings are still being inserted.
  let destroyed = false;
  if (!ta) listenMove();
  else queueMicrotask(() => {
    if (destroyed) return;
    const cur = typeof getComputedStyle === "function" ? getComputedStyle(el).touchAction : "";
    if (!cur || cur === "auto") el.style.touchAction = ta;
    else if (cur !== ta && cur !== "none") listenMove();
  });
  el.addEventListener("touchend", tend, { passive: !directTap });
  el.addEventListener("touchcancel", tend, { passive: true });
  el.addEventListener("click", click, true);
  return {
    update(n: typeof opts) { o = n; },
    destroy() {
      destroyed = true;
      if (raf) cancelAnimationFrame(raf);
      releaseClaim();
      el.removeEventListener("pointerdown", down); el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up); el.removeEventListener("pointercancel", up);
      el.removeEventListener("touchstart", tstart); el.removeEventListener("touchmove", tmove);
      el.removeEventListener("touchend", tend); el.removeEventListener("touchcancel", tend);
      el.removeEventListener("click", click, true);
    },
  };
}

/** Velocity-aware dismiss check: fast return flick cancels close even when past threshold. */
export function shouldClose(dist: number, vel: number, threshold = SWIPE_ACT): boolean {
  if (vel < -0.3) return false;
  if (vel > 0.45 && dist > 18) return true;
  return dist > threshold;
}

/** While a sheet moves, the moving background and loading shimmer wait. */
export function quietWhileMoving(ms: number) {
  if (ms <= 1) return;
  holdStill(ms + 60);
  suspendBackground(ms + 60);
}

// Svelte keeps the sheet mounted for the transition duration. Use one native
// animation from the first paint, without a gap between a delay and a slide.
// Svelte can reuse a transition after a reversal. Return factories below
// so each direction samples the current position again.
const sheetSlides = new WeakMap<HTMLElement, Animation>();

// A fresh sheet waits below the screen for two frames before it slides: its
// first paint and the observers right after it (edge fades, measured sizes)
// then run before the slide instead of in its first frames, which made the
// first opening of a sheet stall halfway on phones.
const SHEET_LEAD_MS = 34;

function slideSheet(node: HTMLElement, from: string, to: string, duration: number, opening: boolean, round = false, lead = false) {
  sheetSlides.get(node)?.cancel();
  sheetSlides.delete(node);
  // Keep the sheet on its own layer until it is removed. When the slide
  // ended it moved into a new layer together with the backdrop, and Android
  // WebView showed one frame without both (the sheet flickered). Only for
  // sheets that keep a transform at rest anyway (pull to close), so fixed
  // children keep the same containing block.
  if (node.style.transform) node.style.willChange = "transform";
  if (duration) {
    quietWhileMoving(duration);
    if (opening) watchSlide(duration);
    // Keep exit corners constant and release them if the slide reverses.
    const r = round ? `${(22 * cornerK("dialogs")).toFixed(1)}px` : "";
    const corners = round ? { borderRadius: `${r} ${r} 0 0` } : {};
    const slide = node.animate([{ ...corners, transform: from }, { ...corners, transform: to }], {
      duration,
      easing: opening ? "cubic-bezier(.32,.72,0,1)" : "cubic-bezier(.33,1,.67,1)",
      // Release the transform to dragging at rest. On exit, stay offscreen
      // until the backdrop and any nested transitions have also finished.
      fill: opening ? "backwards" : "both",
    });
    sheetSlides.set(node, slide);
    if (lead) {
      slide.pause();
      requestAnimationFrame(() => requestAnimationFrame(() => {
        if (sheetSlides.get(node) === slide && slide.playState === "paused") slide.play();
      }));
      // Svelte keeps the sheet's intro running until the slide has ended.
      return { duration: duration + SHEET_LEAD_MS };
    }
  }
  return { duration };
}

export function sheetIn(node: HTMLElement, opts: { axis?: "x" | "y"; dir?: 1 | -1; duration?: number } = {}) {
  return () => {
    const axis = opts.axis === "x" ? "X" : "Y";
    const dir = opts.dir ?? 1;
    const duration = fx.reduce ? 0 : (opts.duration ?? 340);
    const previous = sheetSlides.get(node);
    const reversing = !!previous && previous.playState !== "idle";
    const from = reversing ? getComputedStyle(node).transform : `translate${axis}(${dir * 100}%)`;
    // A reversal keeps moving at once from where the sheet is.
    return slideSheet(node, from, `translate${axis}(0%)`, duration, true, false, !reversing);
  };
}

export function sheetOut(node: HTMLElement, opts: { axis?: "x" | "y"; dir?: 1 | -1; duration?: number; radius?: boolean } = {}) {
  return () => {
    const axis = opts.axis === "x" ? "X" : "Y";
    const dir = opts.dir ?? 1;
    const cs = getComputedStyle(node);
    const m = new DOMMatrix(cs.transform);
    const start = axis === "X" ? m.m41 : m.m42;
    const end = dir * ((axis === "X" ? node.offsetWidth : node.offsetHeight) || (axis === "X" ? innerWidth : innerHeight));
    // Already pulled most of the way down: the rest takes less time, so a
    // flicked sheet keeps its speed instead of slowing down.
    const left = end ? Math.min(1, Math.max(0, (end - start) / end)) : 1;
    const duration = fx.reduce ? 0 : Math.round((opts.duration ?? 220) * (0.45 + 0.55 * left));
    return slideSheet(node, `translate${axis}(${start}px)`, `translate${axis}(${end}px)`, duration, false, opts.radius);
  };
}

/** Opens context menus on long press in compact layout (touch + mouse hold) with press/bounce feedback. */
export function installCompactLongPress(holdMs = 360): () => void {
  let holdTimer = 0;
  let fireTimer = 0;
  let popTimer = 0;
  let sx = 0, sy = 0, pid = -1, suppressedPid = -1;
  let target: HTMLElement | null = null;
  let host: HTMLElement | null = null;
  let firedAt = -1000;
  let suppressUntil = 0;

  const findHost = (el: HTMLElement) =>
    el.closest(".row, .card[role='button'], .c, .lr, .it, .ar, .tile, .rc, .ac, .lcard, .mini, .q-row, .now-row, .arow, .grow, button.link") as HTMLElement | null;

  const clearHold = () => {
    clearTimeout(holdTimer); holdTimer = 0;
    clearTimeout(fireTimer); fireTimer = 0;
    host?.classList.remove("lp-hold");
    pid = -1; target = null; host = null;
  };

  const onDown = (e: PointerEvent) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    const t = e.target as HTMLElement | null;
    if (!t || t.closest("input, textarea, select, [data-no-longpress], .bs-panel, .bs-dim, .ctx, .sheet, .mini .acts, .row .b, .it .x, .grip")) return;
    clearHold();
    suppressedPid = -1;
    const h = findHost(t);
    if (!h) return;
    sx = e.clientX; sy = e.clientY; pid = e.pointerId; target = t;
    host = h;
    // Keep the zoom's origin fixed. A returning press scale changes the
    // measured thumbnail size between touch release and the first frame.
    if (!h.matches(".mini")) holdTimer = window.setTimeout(() => { h.classList.add("lp-hold"); }, 85);
    fireTimer = window.setTimeout(() => {
      const el = target, popEl = host, x = sx, y = sy, activePid = pid;
      clearHold();
      const hit = el?.isConnected ? el : popEl?.isConnected ? popEl : null;
      if (!hit) return;
      firedAt = performance.now();
      haptic("hold");
      suppressedPid = activePid;
      suppressUntil = firedAt + 5000;
      if (popEl?.isConnected) {
        popEl.classList.remove("lp-pop");
        void popEl.offsetWidth;
        popEl.classList.add("lp-pop");
        clearTimeout(popTimer);
        popTimer = window.setTimeout(() => popEl.classList.remove("lp-pop"), 360);
      }
      hit.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, view: window, clientX: x, clientY: y }));
    }, holdMs);
  };
  const onMove = (e: PointerEvent) => {
    if (!fireTimer || e.pointerId !== pid) return;
    // Once the mini player starts following a drag, it cannot also be a hold.
    const distance = Math.hypot(e.clientX - sx, e.clientY - sy);
    if (distance > 12 || (distance >= 5 && host?.matches(".mini"))) clearHold();
  };
  const onUp = (e: PointerEvent) => {
    if (e.pointerId === pid) clearHold();
    if (e.pointerId === suppressedPid) {
      suppressUntil = performance.now() + 400;
      suppressedPid = -1;
    }
  };
  const onScroll = (e: Event) => {
    if (target && (e.target === document || (e.target instanceof Node && e.target.contains(target)))) clearHold();
  };
  const onClick = (e: MouseEvent) => {
    if (performance.now() < suppressUntil) {
      if (suppressedPid < 0) suppressUntil = 0;
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  };
  const onCtx = (e: MouseEvent) => {
    if (e.isTrusted && performance.now() - firedAt < 600) { e.preventDefault(); e.stopImmediatePropagation(); }
  };

  addEventListener("pointerdown", onDown, true);
  addEventListener("pointermove", onMove, true);
  addEventListener("pointerup", onUp, true);
  addEventListener("pointercancel", onUp, true);
  addEventListener("scroll", onScroll, true);
  addEventListener("click", onClick, true);
  addEventListener("contextmenu", onCtx, true);
  return () => {
    clearHold();
    clearTimeout(popTimer);
    removeEventListener("pointerdown", onDown, true);
    removeEventListener("pointermove", onMove, true);
    removeEventListener("pointerup", onUp, true);
    removeEventListener("pointercancel", onUp, true);
    removeEventListener("scroll", onScroll, true);
    removeEventListener("click", onClick, true);
    removeEventListener("contextmenu", onCtx, true);
  };
}

/**
 * One step back in phone settings, for the arrow and Android back alike:
 * the install warning, then a plugin's page, then a migrate step, then the
 * settings page, then settings.
 */
export function settingsBack() {
  const inPage = phone.settingsInPage;
  if (inPage && app.settingsPage === "account" && ac.inApp) { ac.inApp = false; ac.login = { kind: "idle" }; return; }
  if (inPage && app.settingsPage === "plugins" && pl.confirm) { cancelWarning(); return; }
  if (inPage && app.settingsPage === "plugins" && pl.detail && pl.detailPage && phone.settingsSub < 2) { pl.detailPage = null; return; }
  if (inPage && app.settingsPage === "plugins" && pl.detail && phone.settingsSub < 2) { closeDetail(); return; }
  if (inPage && app.settingsPage === "migrate" && mg.step !== "pick" && mg.step !== "running") { migrateBack(); return; }
  if (!inPage && phone.settingsSearch) { phone.settingsSearch = false; phone.settingsQuery = ""; return; }
  if (inPage) phone.settingsInPage = false; else app.settingsOpen = false;
}

/** Handles Android hardware/gesture back before backgrounding the activity. */
export function installAndroidBack() {
  (window as unknown as { __glyphBack?: () => boolean }).__glyphBack = () => {
    if (announcements.open) { dismissAnnouncement(); return true; }
    if (phone.coverPreview) { phone.coverPreview = null; return true; }
    if (phone.profilePreview) { phone.profilePreview = null; return true; }
    if (setup.back) { if (crop.dlg) cancelCrop(); else setup.back(); return true; }
    if (pwa.sheetOpen) { pwa.sheetOpen = false; return true; }
    if (app.changelogOpen) { app.backFromChangelog(); return true; }
    if (app.feedbackOpen) { app.feedbackOpen = false; return true; }
    if (app.playbackHelp) { app.playbackHelp = false; return true; }
    if (app.tastePickerOpen) { app.tastePickerOpen = false; return true; }
    if (app.featureGuide) { app.featureGuide = false; return true; }
    if (app.wrongSong) { app.wrongSong = null; return true; }
    if (app.confirm) { app.confirm = null; return true; }
    if (app.shareSheet) { app.shareSheet = null; return true; }
    if (app.pickSongs) { app.pickSongs = null; return true; }
    if (smart.draft) { smart.draft = null; return true; }
    if (app.nameDialog) { app.nameDialog = null; return true; }
    if (app.identifyOpen) { app.identifyOpen = false; return true; }
    if (app.playlistCheckId) { app.playlistCheckId = null; return true; }
    if (app.timelinePlays) { app.timelinePlays = null; return true; }
    if (app.chartCard) { app.chartCard = null; return true; }
    if (app.artistAbout) { app.artistAbout = null; return true; }
    if (app.addSongs) { app.addSongs = null; return true; }
    if (collab.accept) { collab.accept = null; return true; }
    if (jam.accept) { jam.accept = null; return true; }
    if (app.sharedPreview?.prompt) { app.sharedPreview = { ...app.sharedPreview, prompt: false }; return true; }
    if (app.sharedPreview) { app.sharedPreview = null; return true; }
    if (app.onboarding) { app.onboarding = false; return true; }
    if (app.ctx || app.controlMenu) { app.closeMenus(); return true; }
    if (app.jamOpen) { app.jamOpen = false; return true; }
    if (offline.sheetOpen) { offline.sheetOpen = false; return true; }
    if (phone.drawerOpen) { phone.drawerOpen = false; return true; }
    if (phone.lyricsOpen) { phone.lyricsOpen = false; return true; }
    if (phone.videoPickerOpen) { phone.videoPickerOpen = false; return true; }
    if (phone.songCredits) { phone.songCredits = null; return true; }
    if (app.settingsOpen) { settingsBack(); return true; }
    if (app.nerdStats) { app.nerdStats = false; return true; }
    if (app.showQueue) { app.showQueue = false; return true; }
    if (app.showDevices) { app.showDevices = false; return true; }
    if (phone.npOpen) { phone.npOpen = false; return true; }
    if (app.view === "list" && app.picking) { app.stopPicking(); return true; }
    if (app.view === "library" && phone.libSearch) { phone.libSearch = false; phone.libQuery = ""; return true; }
    if (app.view === "library" && app.libraryFolder) { app.libraryFolder = null; return true; }
    if (app.view === "stats" && statsState.recap) { statsState.recap = null; return true; }
    if (app.view === "server" && admin.back()) return true;
    if (app.history.length > 0) { app.back(); return true; }
    if (app.view !== "home") { app.navigate("home"); return true; }
    return false;
  };
}

// Active track-list keyboard navigation registry (↑ / ↓ / Enter / Delete).
// Pages with playable track lists register their active handler while mounted.

export interface ListNavHandler {
  /** Number of navigable track rows currently rendered. */
  count: () => number;
  /** Plays (or activates) row `index`. */
  play: (index: number) => void;
  /** Optional removal on Delete/Backspace (only on editable lists). */
  remove?: (index: number) => void;
  /** Optional selection toggle when pick mode is active. */
  togglePick?: (index: number, shift: boolean) => void;
  /** True while the list is in multi-select mode. */
  isPicking?: () => boolean;
  /** Scrolls `#main-scroll` so row `index` is comfortably visible. */
  scrollTo?: (index: number) => void;
}

let activeHandler: ListNavHandler | null = null;

export function registerListNav(handler: ListNavHandler): () => void {
  activeHandler = handler;
  return () => {
    if (activeHandler === handler) activeHandler = null;
  };
}

export function currentListNav(): ListNavHandler | null {
  return activeHandler;
}

/**
 * Computes the next `selectedRow` index for an Up/Down step, or `null` if empty.
 */
export function stepRowIndex(current: number | null, delta: 1 | -1, count: number): number | null {
  if (count <= 0) return null;
  if (current == null || current < 0 || current >= count) {
    return delta > 0 ? 0 : count - 1;
  }
  return Math.max(0, Math.min(count - 1, current + delta));
}

/**
 * Computes the vertical position (in px from the top of `#main-scroll`'s
 * content) of a virtualized row at `index * pitch` inside `listEl`.
 */
export function virtualRowTop(listEl: HTMLElement | undefined, index: number, pitch = 56): number | null {
  const sc = typeof document !== "undefined" ? document.getElementById("main-scroll") : null;
  if (!sc || !listEl || index < 0) return null;
  const scRect = sc.getBoundingClientRect();
  const listRect = listEl.getBoundingClientRect();
  return listRect.top - scRect.top + sc.scrollTop + index * pitch;
}

/**
 * Computes the proportional `0..1` position of a virtualized row inside `#main-scroll`
 * for the scrollbar marker, or `null` when the container isn't scrollable.
 */
export function virtualRowMarkerRatio(listEl: HTMLElement | undefined, index: number, pitch = 56): number | null {
  const sc = typeof document !== "undefined" ? document.getElementById("main-scroll") : null;
  if (!sc || !listEl || index < 0) return null;
  const sh = sc.scrollHeight;
  const ch = sc.clientHeight;
  if (sh <= ch + 1 || sh <= 0) return null;
  const rowTop = virtualRowTop(listEl, index, pitch);
  if (rowTop == null) return null;
  return Math.min(1, Math.max(0, (rowTop + pitch / 2) / sh));
}

/**
 * Scrolls `#main-scroll` so a virtualized row at `index * pitch` inside `listEl`
 * stays comfortably inside the viewport (respecting sticky header headroom).
 */
export function scrollVirtualRowIntoView(listEl: HTMLElement | undefined, index: number, pitch = 56, topMargin = 104, bottomMargin = 32) {
  const sc = typeof document !== "undefined" ? document.getElementById("main-scroll") : null;
  if (!sc || !listEl) return;
  const rowTop = virtualRowTop(listEl, index, pitch);
  if (rowTop == null) return;
  const rowBottom = rowTop + pitch;
  const viewTop = sc.scrollTop + topMargin;
  const viewBottom = sc.scrollTop + sc.clientHeight - bottomMargin;
  if (rowTop < viewTop) {
    sc.scrollTo({ top: Math.max(0, rowTop - topMargin), behavior: "instant" as ScrollBehavior });
  } else if (rowBottom > viewBottom) {
    sc.scrollTo({ top: Math.max(0, rowBottom - sc.clientHeight + bottomMargin), behavior: "instant" as ScrollBehavior });
  }
}

export interface CenterScrollOpts {
  /** Reserved top chrome height (sticky header / mobile bar) in px. */
  topInset?: number;
  /** Reserved bottom chrome height (mini player / tab bar) in px. */
  bottomInset?: number;
  /** Minimum target scrollTop (e.g. mobile pull-to-reveal resting threshold). */
  minScrollTop?: number;
  /** Use smooth scrolling when motion is allowed. */
  smooth?: boolean;
}

/**
 * Smoothly scrolls `#main-scroll` so the virtualized row at `index * pitch`
 * lands centred in the visible area between top and bottom chrome.
 */
export function scrollVirtualRowToCenter(
  listEl: HTMLElement | undefined,
  index: number,
  pitch = 56,
  opts: CenterScrollOpts = {},
): boolean {
  const sc = typeof document !== "undefined" ? document.getElementById("main-scroll") : null;
  if (!sc || !listEl || index < 0) return false;
  const rowTop = virtualRowTop(listEl, index, pitch);
  if (rowTop == null) return false;
  const topInset = opts.topInset ?? 104;
  const bottomInset = opts.bottomInset ?? 32;
  const visibleH = Math.max(pitch, sc.clientHeight - topInset - bottomInset);
  const maxScroll = Math.max(0, sc.scrollHeight - sc.clientHeight);
  const minTop = Math.min(maxScroll, Math.max(0, opts.minScrollTop ?? 0));
  const rawTop = rowTop - topInset - (visibleH - pitch) / 2;
  const targetTop = Math.min(maxScroll, Math.max(minTop, rawTop));
  sc.scrollTo({ top: targetTop, behavior: opts.smooth === false ? ("instant" as ScrollBehavior) : "smooth" });
  return true;
}

/** Scrolls a non-virtualized row element matching `[data-nav-row="i"]` into view. */
export function scrollDomRowIntoView(container: HTMLElement | undefined, index: number) {
  const el = container?.querySelector<HTMLElement>(`[data-nav-row="${index}"]`);
  el?.scrollIntoView({ block: "nearest" });
}

/** Smoothly centres a non-virtualized row matching `[data-nav-row="i"]` in `#main-scroll`. */
export function scrollDomRowToCenter(
  container: HTMLElement | undefined,
  index: number,
  opts: CenterScrollOpts = {},
): boolean {
  const sc = typeof document !== "undefined" ? document.getElementById("main-scroll") : null;
  const el = container?.querySelector<HTMLElement>(`[data-nav-row="${index}"]`);
  if (!sc || !el) return false;
  const scRect = sc.getBoundingClientRect();
  const elRect = el.getBoundingClientRect();
  const rowTop = elRect.top - scRect.top + sc.scrollTop;
  const rowH = elRect.height || 56;
  const topInset = opts.topInset ?? 104;
  const bottomInset = opts.bottomInset ?? 32;
  const visibleH = Math.max(rowH, sc.clientHeight - topInset - bottomInset);
  const maxScroll = Math.max(0, sc.scrollHeight - sc.clientHeight);
  const minTop = Math.min(maxScroll, Math.max(0, opts.minScrollTop ?? 0));
  const targetTop = Math.min(maxScroll, Math.max(minTop, rowTop - topInset - (visibleH - rowH) / 2));
  sc.scrollTo({ top: targetTop, behavior: opts.smooth === false ? ("instant" as ScrollBehavior) : "smooth" });
  return true;
}

/**
 * Shared state linking the currently open playlist/list view with the page
 * scrollframe (playing-song marker), mobile top bar, and list context menu.
 */
export const playlistScroll = $state<{
  /** True when the currently open list contains the playing song. */
  hasPlaying: boolean;
  /** Proportional `0..1` position of the playing row in `#main-scroll`. */
  marker: number | null;
  /** Jumps smoothly to the playing song in the open list. */
  jump: (() => void) | null;
  /** Active highlight flash target track key after jumping. */
  flashKey: string | null;
  /** Monotonic counter so clicking again re-triggers the flash animation. */
  flashSeq: number;
}>({
  hasPlaying: false,
  marker: null,
  jump: null,
  flashKey: null,
  flashSeq: 0,
});

let flashTimer = 0;

/** Triggers a brief accent highlight pulse on the target track row. */
export function triggerPlayingFlash(trackKey: string | null, durationMs = 1200) {
  if (typeof window !== "undefined") clearTimeout(flashTimer);
  if (!trackKey) {
    playlistScroll.flashKey = null;
    return;
  }
  playlistScroll.flashKey = trackKey;
  playlistScroll.flashSeq += 1;
  if (typeof window !== "undefined") {
    flashTimer = window.setTimeout(() => {
      if (playlistScroll.flashKey === trackKey) playlistScroll.flashKey = null;
    }, durationMs);
  }
}

export function clearPlaylistScroll() {
  playlistScroll.hasPlaying = false;
  playlistScroll.marker = null;
  playlistScroll.jump = null;
}

/**
 * Restores a scroll container to `target` px (e.g. when navigating Back/Forward).
 * Applies immediately to avoid flashing at 0; if the container isn't tall enough yet
 * (async content or layout still settling), retries across frames / ResizeObserver
 * until reached or cancelled by user scroll input or timeout.
 */
export function restoreScrollPosition(
  sc: HTMLElement,
  target: number,
  onApply?: (scrollTop: number) => void,
  timeoutMs = 1200,
): () => void {
  const goal = Math.max(0, Math.round(target));
  let cancelled = false;
  let raf = 0;
  let timer = 0;
  let ro: ResizeObserver | null = null;

  const apply = (): boolean => {
    if (cancelled) return true;
    sc.scrollTop = goal;
    onApply?.(sc.scrollTop);
    return goal <= 0 || sc.scrollTop >= goal - 1;
  };

  if (apply()) return () => {};

  const stop = () => {
    if (cancelled) return;
    cancelled = true;
    if (raf && typeof cancelAnimationFrame === "function") cancelAnimationFrame(raf);
    raf = 0;
    if (timer) clearTimeout(timer);
    timer = 0;
    ro?.disconnect();
    ro = null;
    sc.removeEventListener("touchstart", stop);
    sc.removeEventListener("wheel", stop);
    sc.removeEventListener("pointerdown", stop);
  };

  const retry = () => {
    if (cancelled) return;
    if (apply()) stop();
  };

  sc.addEventListener("touchstart", stop, { passive: true });
  sc.addEventListener("wheel", stop, { passive: true });
  sc.addEventListener("pointerdown", stop, { passive: true });

  if (typeof ResizeObserver !== "undefined") {
    ro = new ResizeObserver(retry);
    ro.observe(sc);
    if (sc.firstElementChild) ro.observe(sc.firstElementChild);
  }
  if (typeof requestAnimationFrame === "function") {
    raf = requestAnimationFrame(() => {
      raf = 0;
      retry();
      if (!cancelled && typeof requestAnimationFrame === "function") {
        raf = requestAnimationFrame(() => {
          raf = 0;
          retry();
        });
      }
    });
  }
  if (typeof window !== "undefined") {
    timer = window.setTimeout(stop, timeoutMs);
  }
  return stop;
}

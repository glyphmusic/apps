// Scroll direction memory. After scrolling up or down, a new scroll that
// starts within HOLD ms (touch) or WHEEL_Y_HOLD ms (mouse wheel) keeps going
// up or down, even when it starts on a row that scrolls sideways (home card
// rows, artist rows): the row does not catch it. After scrolling a row
// sideways, that row keeps the sideways direction for the same short time so
// hitting its start/end edge does not yank the page vertically.
// Mouse wheel: `sideScroll` turns up/down wheel into accumulated, smooth
// sideways scrolling (without Shift) when the page was not just wheel-scrolled.
// Touch: classes on the root and the row switch the rows' touch-action
// (app.css), set while scrolling, so they are in place before the next touch.

const HOLD = 800;
const WHEEL_Y_HOLD = 260;
const WHEEL_X_HOLD = 350;
type Axis = "x" | "y";

let axis: Axis | null = null;
let at = 0;
let xEl: Element | null = null;
let timer = 0;
let yWheelAt = -Infinity;
let xWheelEl: Element | null = null;
let xWheelAt = 0;
const last = new WeakMap<Element, { l: number; t: number }>();

// Leave frame time for scrolling before drawing the next background or
// loading effect. This is sampled by the effects, never reactive per frame.
export const SCROLL_QUIET = 160;
let scrollAt = -Infinity;
export function scrolledLately() {
  return performance.now() - scrollAt < SCROLL_QUIET;
}

function release() {
  timer = 0;
  axis = null;
  document.documentElement.classList.remove("scroll-y");
  xEl?.classList.remove("scroll-x");
  xEl = null;
}

function note(a: Axis, el: Element) {
  axis = a;
  at = performance.now();
  document.documentElement.classList.toggle("scroll-y", a === "y");
  const nx = a === "x" ? el : null;
  if (xEl !== nx) {
    xEl?.classList.remove("scroll-x");
    nx?.classList.add("scroll-x");
    xEl = nx;
  }
  clearTimeout(timer);
  timer = window.setTimeout(release, HOLD);
}

function onScroll(e: Event) {
  scrollAt = performance.now();
  // Only touch-action needs the axis classes. Reading both offsets and
  // restyling the root during mouse scrolling can force layout in WebView2.
  if (!globalThis.navigator?.maxTouchPoints) return;
  const el = e.target instanceof Element ? e.target : document.scrollingElement;
  if (!el) return;
  const p = last.get(el) ?? { l: 0, t: 0 };
  const l = el.scrollLeft, t = el.scrollTop;
  last.set(el, { l, t });
  const dx = Math.abs(l - p.l), dy = Math.abs(t - p.t);
  if (dx === dy) return;
  note(dx > dy ? "x" : "y", el);
}

function canScrollY(target: EventTarget | null, dy: number): boolean {
  let node = target instanceof Element ? target : null;
  while (node) {
    if (node.scrollHeight > node.clientHeight + 1) {
      const ov = getComputedStyle(node).overflowY;
      if (ov === "auto" || ov === "scroll") {
        return dy < 0 ? node.scrollTop > 0 : node.scrollTop < node.scrollHeight - node.clientHeight - 1;
      }
    }
    node = node.parentElement;
  }
  return false;
}

function onDocWheel(e: WheelEvent) {
  if (e.defaultPrevented || e.ctrlKey || e.shiftKey) return;
  if (Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
  // Use input times even if a busy frame delayed dispatch. Once the wheel
  // is moving the page, crossing a card needs no further layout reads.
  const when = e.timeStamp;
  if (when - yWheelAt < WHEEL_Y_HOLD) {
    // At the top or bottom, further notches must not keep the row locked.
    if (scrollAt >= yWheelAt) yWheelAt = when;
  } else if (canScrollY(e.target, e.deltaY)) {
    yWheelAt = when;
  }
}

if (typeof document !== "undefined") {
  document.addEventListener("scroll", onScroll, { capture: true, passive: true });
  document.addEventListener("wheel", onDocWheel, { passive: true });
}

/** The direction scrolled last, if that was less than HOLD ms ago:
 *  "y" for up/down anywhere, "x" only for sideways scrolling of `el`. */
export function recentAxis(el: Element): Axis | null {
  if (!axis || performance.now() - at >= HOLD) return null;
  if (axis === "x") return xEl === el ? "x" : null;
  return "y";
}

/** Reset internal state (for tests). */
export function _resetScrollIntent() {
  clearTimeout(timer);
  release();
  at = 0;
  yWheelAt = scrollAt = -Infinity;
  xWheelEl = null;
  xWheelAt = 0;
}

function normalizeDeltaY(e: WheelEvent, page: number): number {
  if (e.deltaMode === 1) return e.deltaY * 40;
  if (e.deltaMode === 2) return e.deltaY * (page || 400);
  return e.deltaY;
}

function reduceMotion(): boolean {
  return typeof document !== "undefined" && document.documentElement.classList.contains("reduce-motion");
}

/**
 * `use:sideScroll` on a row that scrolls sideways: the up/down mouse wheel
 * scrolls it sideways with accumulated smooth animation, unless the page was
 * just wheel-scrolled up or down (then the page goes on) or the row is at its
 * end outside an active sideways gesture (then the page scrolls). Also marks
 * the row for the touch rules in app.css.
 */
export function sideScroll(el: HTMLElement) {
  el.dataset.hscroll = "";
  let raf = 0;
  let target = 0;
  let pos = 0;
  let lastT = 0;

  const stopAnim = () => {
    if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
    }
  };

  const step = (t: number) => {
    // Yield immediately if something else (scrollbar drag, Shift+wheel, touch) moved scrollLeft.
    // Allow browser rounding. The browser also clamps to a resized row's
    // new end, so no need to measure its full width on every frame.
    if (Math.abs(el.scrollLeft - pos) > 2) {
      raf = 0;
      return;
    }
    const dt = Math.min(0.05, Math.max(0.001, (t - lastT) / 1000));
    lastT = t;
    const diff = target - pos;
    xWheelEl = el;
    xWheelAt = t;
    if (Math.abs(diff) <= 0.5) {
      el.scrollLeft = target;
      raf = 0;
      return;
    }
    pos += diff * (1 - Math.exp(-16 * dt));
    el.scrollLeft = pos;
    raf = requestAnimationFrame(step);
  };

  const wheel = (e: WheelEvent) => {
    if (e.defaultPrevented || e.ctrlKey) return;
    // Native horizontal scroll (Shift+wheel or trackpad horizontal swipe): let browser handle it.
    if (e.shiftKey || Math.abs(e.deltaY) <= Math.abs(e.deltaX)) {
      stopAnim();
      return;
    }
    if (e.timeStamp - yWheelAt < WHEEL_Y_HOLD) return;

    const width = el.clientWidth;
    const max = el.scrollWidth - width;
    if (max <= 0) return;
    const dx = normalizeDeltaY(e, width);
    if (dx === 0) return;

    const now = performance.now();
    const left = el.scrollLeft;
    // Accumulate in the same direction only. Reversing must move back
    // from the visible position, even with several notches still queued.
    if (raf && (Math.abs(left - pos) > 2 || (target - pos) * dx < 0)) stopAnim();
    const base = raf ? target : left;
    const atEdge = (dx < 0 && base <= 0.5) || (dx > 0 && base >= max - 0.5);
    if (atEdge) {
      // Absorb the tail of the gesture, but do not renew the hold with
      // every blocked notch or the page can get stuck here indefinitely.
      if (raf || (xWheelEl === el && now - xWheelAt < WHEEL_X_HOLD)) e.preventDefault();
      return;
    }

    e.preventDefault();
    xWheelEl = el;
    xWheelAt = now;

    const next = Math.max(0, Math.min(max, base + dx));
    const direct = reduceMotion() || (e.deltaMode === 0 && Math.abs(e.deltaY) < 50);
    if (direct) {
      stopAnim();
      el.scrollLeft = next;
      return;
    }

    target = next;
    if (!raf) {
      pos = left;
      lastT = now;
      raf = requestAnimationFrame(step);
    }
  };

  el.addEventListener("wheel", wheel, { passive: false });
  el.addEventListener("pointerdown", stopAnim, { passive: true });
  el.addEventListener("touchstart", stopAnim, { passive: true });
  return {
    destroy() {
      stopAnim();
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("pointerdown", stopAnim);
      el.removeEventListener("touchstart", stopAnim);
      if (xEl === el) xEl = null;
      if (xWheelEl === el) xWheelEl = null;
    },
  };
}

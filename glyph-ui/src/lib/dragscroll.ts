// While something is dragged near the top or bottom edge of its list, the
// list scrolls by itself: the closer to the edge, the faster. Call `move`
// with every pointer position and `stop` when the drag ends. `onscroll` runs
// after each step, so the drop slot follows even with a still pointer.

const EDGE = 72;
const MAX = 900; // px per second

/** The nearest ancestor (or the element itself) that scrolls up and down. */
function scroller(el: HTMLElement | null | undefined): HTMLElement | null {
  for (; el; el = el.parentElement) {
    if (el.scrollHeight > el.clientHeight && /auto|scroll/.test(getComputedStyle(el).overflowY)) return el;
  }
  return null;
}

/** `top`: height of a header pinned over the list's upper edge. */
export function dragScroll(from: HTMLElement | null | undefined, onscroll: () => void, top = 0) {
  const el = scroller(from);
  let y: number | null = null;
  let raf = 0;
  let last = 0;
  let rest = 0;
  const tick = (now: number) => {
    raf = 0;
    if (!el || y == null) return;
    const r = el.getBoundingClientRect();
    const head = Math.max(r.top, 0) + top, foot = Math.min(r.bottom, innerHeight);
    const edge = Math.min(EDGE, (foot - head) / 3);
    const near = y < head + edge ? -Math.min(1, (head + edge - y) / edge)
      : y > foot - edge ? Math.min(1, (y - foot + edge) / edge)
      : 0;
    if (!near) return;
    rest += near * (0.25 + 0.75 * Math.abs(near)) * MAX * Math.min(0.05, (now - last) / 1000);
    last = now;
    const step = Math.trunc(rest);
    rest -= step;
    const before = el.scrollTop;
    if (step) el.scrollBy({ top: step, behavior: "instant" });
    if (el.scrollTop !== before) onscroll();
    raf = requestAnimationFrame(tick);
  };
  return {
    move(clientY: number) {
      y = clientY;
      if (!raf) { last = performance.now(); raf = requestAnimationFrame(tick); }
    },
    stop() {
      y = null;
      cancelAnimationFrame(raf);
      raf = 0;
    },
  };
}

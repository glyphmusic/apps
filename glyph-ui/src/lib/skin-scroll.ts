/** A look can opt any scroll container into motion signals. Sample the container
 * once per frame, independent of how many descendants consume the offsets. */
const delays = [40, 80, 120];
const maxDelay = Math.max(...delays);
type Sample = { time: number; x: number; y: number };

export function watchSkinScroll() {
  const running = new Map<HTMLElement, { history: Sample[]; movedAt: number }>();
  const last = new WeakMap<HTMLElement, Sample>();
  let frame = 0;

  function clear(el: HTMLElement) {
    running.delete(el);
    el.removeAttribute("data-scrolling");
    for (const ms of delays) {
      el.style.removeProperty(`--glyph-trail-x-${ms}`);
      el.style.removeProperty(`--glyph-trail-y-${ms}`);
    }
  }

  function scroll(event: Event) {
    const el = event.target === document ? document.documentElement : event.target;
    if (!(el instanceof HTMLElement) || running.has(el)) return;
    if (getComputedStyle(el).getPropertyValue("--glyph-scroll-motion").trim() !== "1") return;
    const previous = last.get(el);
    const now = performance.now();
    running.set(el, { history: previous ? [{ ...previous, time: now - 16 }] : [], movedAt: now });
    if (!frame) frame = requestAnimationFrame(tick);
  }

  function tick(now: number) {
    frame = 0;
    const reduced = document.documentElement.classList.contains("reduce-motion");
    for (const [el, state] of running) {
      const { history } = state;
      if (!el.isConnected || reduced) {
        last.delete(el);
        clear(el);
        continue;
      }
      const sample = { time: now, x: el.scrollLeft, y: el.scrollTop };
      last.set(el, sample);
      const prev = history.at(-1);
      if (!prev || prev.x !== sample.x || prev.y !== sample.y) state.movedAt = now;
      if (now - state.movedAt >= maxDelay) {
        clear(el);
        continue;
      }
      history.push(sample);
      while (history.length > 1 && history[1].time <= now - maxDelay) history.shift();
      if (!el.hasAttribute("data-scrolling")) el.setAttribute("data-scrolling", "");
      for (const ms of delays) {
        const time = now - ms;
        const i = history.findIndex(s => s.time >= time);
        const b = history[i];
        const a = i === 0 ? b : history[i - 1];
        const t = a === b ? 0 : (time - a.time) / (b.time - a.time);
        for (const axis of ["x", "y"] as const) {
          const delta = sample[axis] - (a[axis] + (b[axis] - a[axis]) * t);
          el.style.setProperty(`--glyph-trail-${axis}-${ms}`, `${delta.toFixed(2)}px`);
        }
      }
    }
    if (running.size) frame = requestAnimationFrame(tick);
  }

  document.addEventListener("scroll", scroll, { capture: true, passive: true });
  return () => {
    document.removeEventListener("scroll", scroll, true);
    cancelAnimationFrame(frame);
    for (const el of running.keys()) clear(el);
  };
}

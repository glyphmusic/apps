// Pull to refresh (phones): at the very top of a page, pulling further down
// draws the page after the finger (more and more slowly) and shows a round
// refresh mark; let go past ARM and the page loads anew while the mark
// spins, then everything glides back. Listeners are passive, so normal
// scrolling is never held up.
import { haptic } from "../ui.svelte";

/** How far (px) the page must be pulled to refresh on release. */
export const ARM = 64;
/** Where the page rests while it refreshes. */
export const HOLD = 52;
const MAX = 110;
/** The refresh mark stays at least this long, so a fast answer still reads as done. */
const MIN_SPIN = 600;

export const pull = $state({ y: 0, dragging: false, busy: false });

type Opts = { enabled: boolean; refresh: () => Promise<unknown> | unknown };

export function pullRefresh(el: HTMLElement, initial: Opts) {
  let opts = initial;
  let startX = 0, startY = 0, active = false, decided = false, armed = false;

  const reset = () => { active = false; decided = false; pull.dragging = false; };

  const start = (e: TouchEvent) => {
    if (!opts.enabled || pull.busy || e.touches.length !== 1 || el.scrollTop > 0) return;
    startX = e.touches[0].clientX;
    startY = e.touches[0].clientY;
    active = true;
    decided = false;
    armed = false;
  };

  const move = (e: TouchEvent) => {
    if (!active) return;
    const dx = e.touches[0].clientX - startX, dy = e.touches[0].clientY - startY;
    if (!decided) {
      if (Math.abs(dx) < 6 && Math.abs(dy) < 6) return;
      // Sideways (a card row) or upwards: a normal scroll, not a pull.
      if (Math.abs(dx) > Math.abs(dy) || dy < 0) { reset(); return; }
      decided = true;
      pull.dragging = true;
    }
    // The page started to scroll after all (finger went back up): let it.
    if (el.scrollTop > 0) { pull.y = 0; reset(); return; }
    const d = Math.max(0, dy);
    // Slower the further it goes, like a rubber band.
    pull.y = MAX * (1 - Math.exp(-d / (MAX * 1.6)));
    const nowArmed = pull.y >= ARM;
    if (nowArmed && !armed) haptic("tick");
    armed = nowArmed;
  };

  const end = () => {
    if (!active) return;
    const go = decided && pull.y >= ARM;
    reset();
    if (!go) { pull.y = 0; return; }
    pull.busy = true;
    pull.y = HOLD;
    const since = performance.now();
    Promise.resolve()
      .then(() => opts.refresh())
      .catch(() => {})
      .then(() => new Promise((r) => setTimeout(r, Math.max(0, MIN_SPIN - (performance.now() - since)))))
      .then(() => { pull.busy = false; pull.y = 0; });
  };

  el.addEventListener("touchstart", start, { passive: true });
  el.addEventListener("touchmove", move, { passive: true });
  el.addEventListener("touchend", end, { passive: true });
  el.addEventListener("touchcancel", end, { passive: true });

  return {
    update(next: Opts) {
      opts = next;
      if (!opts.enabled && !pull.busy) { pull.y = 0; reset(); }
    },
    destroy() {
      el.removeEventListener("touchstart", start);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", end);
      el.removeEventListener("touchcancel", end);
      if (!pull.busy) pull.y = 0;
      reset();
    },
  };
}

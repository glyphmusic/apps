import { Spring } from "./popup.svelte";
import { glassFlex, liftThumb } from "./glass.svelte";
import { installGlassHover } from "./hover";
import { app } from "../state.svelte";

// rust-glass widgets/press.rs. Capture the original bounds once so the
// stretched surface doesn't feed its movement back into the pointer math.
function rubberBand(delta: number, limit: number) {
  return Math.sign(delta) * limit * (1 - 1 / (1 + Math.abs(delta) * .55 / limit));
}

function press(button: HTMLElement, start: PointerEvent, done: () => void) {
  const bounds = button.getBoundingClientRect();
  const { width, height } = bounds;
  if (!width || !height) return;
  const limit = Math.max(8, Math.min(18, height * .42));
  const flex = glassFlex();
  const swell = new Spring(), x = new Spring(), y = new Spring(), glow = new Spring();
  const events = new AbortController();
  const options = { capture: true, passive: true, signal: events.signal };
  const style = button.style;
  const started = performance.now();
  let time = started, frame = 0;
  let pointer = start, held = true, cancelled = false;
  const releaseLens = app.compact || button.closest('[data-liquid], [role="dialog"]') ? undefined : liftThumb(button);

  function clear() {
    if (events.signal.aborted) return;
    events.abort();
    cancelAnimationFrame(frame);
    releaseLens?.();
    delete button.dataset.glassPress;
    for (const key of ["--rg-scale", "--rg-offset", "--rg-light"]) style.removeProperty(key);
    done();
  }
  function draw(now: number) {
    frame = 0;
    if (!button.isConnected || !document.documentElement.matches(".liquid-glass.full-motion")) return clear();
    const dt = Math.max(0, now - time) / 1000;
    time = now;
    // Keep quick taps visible, but cancel immediately when scrolling wins.
    const down = held || (!cancelled && now - started < 85);
    const px = pointer.clientX - bounds.left, py = pointer.clientY - bounds.top;
    const inside = px >= 0 && px <= width && py >= 0 && py <= height;
    const amount = down ? (inside ? 1 : .55) : 0;
    const dx = down ? rubberBand(pointer.clientX - start.clientX, limit) * flex : 0;
    const dy = down ? rubberBand(pointer.clientY - start.clientY, limit) * flex : 0;
    swell.step(amount, dt, down ? .24 : .24 + .16 * flex, 1 - (down ? .22 : .20) * flex);
    x.step(dx, dt, down ? .16 : .25 + .17 * flex, 1 - .38 * flex);
    y.step(dy, dt, down ? .16 : .25 + .17 * flex, 1 - .38 * flex);
    glow.step(Number(down), dt, down ? .16 : .55, 1);
    const grow = Math.min(height * .16, 7) * Math.max(0, swell.value) * flex;
    const ax = Math.abs(x.value), ay = Math.abs(y.value);
    const sx = 1 + (grow + ax * .55 - ay * .22) / width;
    const sy = 1 + (grow + ay * .55 - ax * .22) / height;
    const cx = Math.max(0, Math.min(width, px)), cy = Math.max(0, Math.min(height, py));
    style.setProperty("--rg-scale", `${sx} ${sy}`);
    style.setProperty("--rg-offset", `${x.value / 2}px ${y.value / 2}px`);
    style.setProperty("--rg-light", `radial-gradient(circle ${height}px at ${cx}px ${cy}px, rgb(255 255 255 / ${.15 * glow.value}), transparent)`);
    if (swell.value !== amount || x.value !== dx || y.value !== dy || glow.value !== Number(down) || (!held && down)) {
      frame = requestAnimationFrame(draw);
    } else if (!held) clear();
  }
  function update(e: PointerEvent) {
    if (e.pointerId !== start.pointerId || !held) return;
    if (e.type === "pointermove") pointer = e;
    else {
      cancelled = e.type === "pointercancel";
      held = false;
    }
    if (!frame) {
      time = performance.now();
      frame = requestAnimationFrame(draw);
    }
  }
  button.dataset.glassPress = "";
  frame = requestAnimationFrame(draw);
  window.addEventListener("pointermove", update, options);
  window.addEventListener("pointerup", update, options);
  window.addEventListener("pointercancel", update, options);
  window.addEventListener("blur", clear, { signal: events.signal });
  return clear;
}

// One passive listener covers virtualized lists and portalled controls.
// The app still handles click, hold menus, gestures and pointer capture.
export function installGlassPress() {
  const removeHover = installGlassHover();
  let stop: (() => void) | undefined;
  function down(e: PointerEvent) {
    if (!e.isPrimary || e.button !== 0 || !(e.target instanceof Element)) return;
    stop?.();
    if (!document.documentElement.matches(".liquid-glass.full-motion")) return;
    const button = e.target.closest<HTMLElement>('button, [role="button"], a');
    if (!button || button.matches(':disabled, [aria-disabled="true"]')) return;
    if (!getComputedStyle(button).getPropertyValue("--rg-button")) return;
    stop = press(button, e, () => { stop = undefined; });
  }
  window.addEventListener("pointerdown", down, { capture: true, passive: true });
  if (import.meta.hot) import.meta.hot.dispose(() => {
    removeHover();
    window.removeEventListener("pointerdown", down, true);
    stop?.();
  });
}

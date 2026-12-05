import { cubicOut } from "svelte/easing";
import type { TransitionConfig } from "svelte/transition";

// While a sheet slides in or out, small background work waits (the loading
// shimmer, ...): each redraw there would make the phone draw the moving
// sheet again, and the slide stutters.

let quietUntil = 0;

/** Keeps background redraws still for `ms` (a sheet moves meanwhile). */
export function holdStill(ms: number) {
  quietUntil = Math.max(quietUntil, performance.now() + ms);
}

/** True while a sheet moves: skip redraws that can wait. */
export function holdingStill(): boolean {
  return performance.now() < quietUntil;
}

// Popups that open under something (search dropdown, titlebar cards) drop
// down a bit, grow from the top and fade in.

export function drop(_node: Element, { duration = 200, y = -6, from = 0.96 } = {}): TransitionConfig {
  return {
    duration,
    easing: cubicOut,
    css: (k) => `opacity:${k}; transform:translateY(${(1 - k) * y}px) scale(${from + (1 - from) * k}); transform-origin:top center`,
  };
}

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

/** svelte's `fade` for elements that rest at full opacity. The original reads
 *  the computed opacity first, which lays the page out in the middle of
 *  building it. */
export function fadeIn(_node: Element, { delay = 0, duration = 400 } = {}): TransitionConfig {
  return { delay, duration, css: (k) => `opacity:${k}` };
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

export interface SmoothSizeOpts {
  /** Which dimension(s) to animate when content changes. Default: "x". */
  axis?: "x" | "y" | "both";
  /** Animation duration in ms. Default: 260. */
  duration?: number;
  /** Clip overflow while animating (restored on finish). Default: true. */
  clip?: boolean;
}

/** Smoothly animates a container's width and/or height whenever its content
 *  changes (e.g. floating toolbars, pills, popovers and menus) so size changes
 *  never jump in a single frame. */
export function smoothSize(node: HTMLElement, opts: SmoothSizeOpts = {}) {
  let axis = opts.axis ?? "x";
  let duration = opts.duration ?? 260;
  let clip = opts.clip ?? true;

  const reduced = () =>
    typeof document === "undefined" ||
    !!document.querySelector(".reduce-motion");

  let lastW = node.getBoundingClientRect().width;
  let lastH = node.getBoundingClientRect().height;
  let anim: Animation | undefined;
  let savedOverflow = "";
  let clipping = false;
  let pending = false;

  function endClip() {
    if (!clipping) return;
    node.style.overflow = savedOverflow;
    clipping = false;
  }

  function measure() {
    pending = false;
    if (!node.isConnected) return;
    if (typeof node.animate !== "function" || reduced()) {
      const r = node.getBoundingClientRect();
      lastW = r.width;
      lastH = r.height;
      return;
    }

    // Read current visual size (mid-animation if one is running, otherwise last settled size).
    const cur = anim ? node.getBoundingClientRect() : null;
    const fromW = cur ? cur.width : lastW;
    const fromH = cur ? cur.height : lastH;

    if (anim) {
      anim.cancel();
      anim = undefined;
      endClip();
    }

    const rect = node.getBoundingClientRect();
    const toW = rect.width;
    const toH = rect.height;
    lastW = toW;
    lastH = toH;

    const doX = (axis === "x" || axis === "both") && fromW > 0 && toW > 0 && Math.abs(toW - fromW) > 0.5;
    const doY = (axis === "y" || axis === "both") && fromH > 0 && toH > 0 && Math.abs(toH - fromH) > 0.5;
    if (!doX && !doY) return;

    const fromKf: Keyframe = {};
    const toKf: Keyframe = {};
    if (doX) { fromKf.width = `${fromW}px`; toKf.width = `${toW}px`; }
    if (doY) { fromKf.height = `${fromH}px`; toKf.height = `${toH}px`; }

    if (clip) {
      savedOverflow = node.style.overflow;
      node.style.overflow = "hidden";
      clipping = true;
    }

    const a = node.animate([fromKf, toKf], { duration, easing: "cubic-bezier(.22, 1, .36, 1)" });
    anim = a;
    const done = () => {
      if (anim === a) anim = undefined;
      endClip();
    };
    a.onfinish = done;
    a.oncancel = done;
  }

  function schedule() {
    if (pending) return;
    pending = true;
    queueMicrotask(measure);
  }

  const mo = new MutationObserver(schedule);
  mo.observe(node, { childList: true, subtree: true, characterData: true });

  const onResize = () => {
    if (!anim) {
      const r = node.getBoundingClientRect();
      lastW = r.width;
      lastH = r.height;
    }
  };
  window.addEventListener("resize", onResize);

  return {
    update(next: SmoothSizeOpts = {}) {
      axis = next.axis ?? "x";
      duration = next.duration ?? 260;
      clip = next.clip ?? true;
    },
    destroy() {
      mo.disconnect();
      window.removeEventListener("resize", onResize);
      anim?.cancel();
      endClip();
    },
  };
}

/** A list row that goes away: fades, slides a bit to the side and folds its
 *  height shut so the rows below move up smoothly instead of jumping. */
export function leave(
  node: Element,
  { duration = 220, x = 16, axis = "y" as "x" | "y" } = {},
): TransitionConfig {
  const el = node as HTMLElement;
  if (axis === "x") {
    // Cards in a row: shrink a little, fade and fold the width shut (the
    // gap after it too) so the next cards slide over.
    const w = el.offsetWidth;
    const gap = parseFloat(getComputedStyle(el.parentElement ?? el).columnGap) || 0;
    return {
      duration,
      easing: cubicOut,
      css: (k) => `opacity:${k}; transform:scale(${0.9 + 0.1 * k}); width:${k * w}px; margin-right:${(k - 1) * gap}px; overflow:hidden; flex:none`,
    };
  }
  const h = el.offsetHeight;
  return {
    duration,
    easing: cubicOut,
    css: (k) => `opacity:${k}; transform:translateX(${(1 - k) * x}px); height:${k * h}px; overflow:hidden`,
  };
}

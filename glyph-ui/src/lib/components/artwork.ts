// Shared observers: covers load about a screen before they are seen, and
// thumbnails scrolled far away unload again to bound memory.
import { scrolledLately } from "../scroll-intent";

type Seen = (visible: boolean, onScreen: boolean) => void;

/** One observer for many elements. rootMargin alone stops at the nested page
 *  and shelf clips; WebViews with scrollMargin look past those as well. */
function sharedObserver(margin: string) {
  const callbacks = new WeakMap<Element, Seen>();
  let observer: IntersectionObserver | null = null;
  return (el: Element, cb: Seen): () => void => {
    if (typeof IntersectionObserver === "undefined") {
      cb(true, true);
      return () => {};
    }
    observer ??= new IntersectionObserver((entries) => {
      for (const e of entries) {
        const r = e.boundingClientRect;
        const onScreen = r.bottom > 0 && r.right > 0 && r.top < window.innerHeight && r.left < window.innerWidth;
        callbacks.get(e.target)?.(e.isIntersecting, onScreen);
      }
    }, { rootMargin: margin, scrollMargin: margin } as IntersectionObserverInit);
    callbacks.set(el, cb);
    observer.observe(el);
    return () => {
      callbacks.delete(el);
      observer?.unobserve(el);
    };
  };
}

/** Rows about to be seen. Tells at once when they leave again. */
export const observeNear = sharedObserver("120px 160px");
const observeAhead = sharedObserver("800px 400px");

// Loaded covers stay for a while after they left, so scrolling back does not
// build, fetch and decode them again. Oldest first in the map.
const KEEP_MS = 60_000;
const KEEP_MAX = 120;
const parked = new Map<Element, { at: number; release: () => void }>();
let sweepTimer: ReturnType<typeof setTimeout> | undefined;

function sweepLater(ms: number) {
  sweepTimer ??= setTimeout(sweep, ms);
}

function sweep() {
  sweepTimer = undefined;
  // Unloading touches the page: wait for scrolling to stop, unless a long
  // list flew past and far too many covers are kept.
  const max = scrolledLately() ? KEEP_MAX * 2 : KEEP_MAX;
  const old = scrolledLately() ? -Infinity : performance.now() - KEEP_MS;
  for (const [el, p] of parked) {
    if (parked.size <= max && p.at > old) break;
    parked.delete(el);
    p.release();
  }
  if (parked.size) sweepLater(1000);
}

/**
 * Calls `cb(true)` shortly before `el` can be seen (`onScreen`: it already
 * is) and `cb(false)` when its picture should go. While `loaded()` is true
 * that happens some time after it left; unfinished pictures go at once, so
 * their requests make room for the ones in view.
 */
export function observeArtwork(el: Element, cb: Seen, loaded: () => boolean): () => void {
  // A cover known from elsewhere counts as loaded before it was ever shown,
  // so remember whether this one is.
  let shown = false;
  const hide = () => {
    shown = false;
    cb(false, false);
  };
  const stop = observeAhead(el, (visible, onScreen) => {
    if (visible) {
      parked.delete(el);
      if (shown) return;
      shown = true;
      cb(true, onScreen);
    } else if (shown && loaded()) {
      parked.set(el, { at: performance.now(), release: hide });
      sweepLater(1000);
    } else {
      hide();
    }
  });
  return () => {
    parked.delete(el);
    stop();
  };
}

// Choose a tier using physical pixels, including high-density displays.
export function artworkTier(size: number) {
  const pixels = size * (typeof window === "undefined" ? 1 : Math.min(3, window.devicePixelRatio || 1));
  return pixels <= 220 ? "low" : pixels <= 560 ? "med" : "high";
}

// Shared observer so offscreen covers do not decode until near the viewport,
// and scrolled-far-away thumbnails unload cleanly to bound memory.
const callbacks = new WeakMap<Element, (visible: boolean) => void>();
let observer: IntersectionObserver | null = null;

export function observeArtwork(el: Element, cb: (visible: boolean) => void): () => void {
  if (typeof IntersectionObserver === "undefined") {
    cb(true);
    return () => {};
  }
  if (!observer) {
    // rootMargin alone stops at the nested page and shelf clips. WebViews
    // with scrollMargin can start a cover just before it enters either.
    const options = { rootMargin: "120px 160px", scrollMargin: "120px 160px" };
    observer = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          callbacks.get(e.target)?.(e.isIntersecting);
        }
      },
      options,
    );
  }
  callbacks.set(el, cb);
  observer.observe(el);
  return () => {
    callbacks.delete(el);
    observer?.unobserve(el);
  };
}

// Choose a tier using physical pixels, including high-density displays.
export function artworkTier(size: number) {
  const pixels = size * (typeof window === "undefined" ? 1 : Math.min(3, window.devicePixelRatio || 1));
  return pixels <= 220 ? "low" : pixels <= 560 ? "med" : "high";
}

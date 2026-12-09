// Every picture fades in out of a soft blur the first time it loads, instead of
// popping in. Pictures that were already shown once appear at once. Images
// with their own reveal (song covers, progressive images, hero photos,
// banners) are left alone. Performance mode fades without the blur; off with
// reduced motion.
import { fx } from "./ui.svelte";

const SKIP = ".cv img, img.pi, img.photo, img.ban, img.no-fade";
const seen = new Set<string>();

export function installImgFade() {
  document.addEventListener(
    "load",
    (e) => {
      const img = e.target;
      if (!(img instanceof HTMLImageElement)) return;
      const src = img.currentSrc || img.src;
      if (!src || img.matches(SKIP)) return;
      const first = !seen.has(src);
      seen.add(src);
      if (seen.size > 3000) seen.delete(seen.values().next().value!);
      if (!first || fx.reduce) return;
      // Performance mode: a plain fade (cheap), not the blur.
      const cls = fx.still ? "img-in-flat" : "img-in";
      // Restarting a running fade needs a layout pass; a fresh picture (the
      // usual case, many while a list scrolls) does not, so it gets none.
      if (img.classList.contains(cls)) {
        img.classList.remove(cls);
        void img.offsetWidth;
      }
      img.classList.add(cls);
      img.addEventListener("animationend", () => img.classList.remove(cls), { once: true });
    },
    true,
  );
}

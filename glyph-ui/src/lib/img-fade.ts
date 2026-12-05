// Every picture fades in out of a soft blur the first time it loads, instead of
// popping in. Pictures that were already shown once appear at once. Images
// with their own reveal (song covers, progressive images, hero photos,
// banners) are left alone. Off in performance mode and reduced motion.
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
      if (!first || fx.still || fx.reduce) return;
      img.classList.remove("img-in");
      void img.offsetWidth;
      img.classList.add("img-in");
      img.addEventListener("animationend", () => img.classList.remove("img-in"), { once: true });
    },
    true,
  );
}

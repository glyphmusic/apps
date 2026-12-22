// ui/ytdlp.rs prefetch_on_hover: after a short rest on a song it is looked up,
// so a click plays at once. Pressing the mouse button starts it right away:
// the click itself only counts when the button comes up again.
import { backend } from "./api/backend";
import type { Track } from "./api/types";
import { netDown } from "./net.svelte";

const REST_MS = 250;

/** `off`: the song cannot play here or already does. */
export interface WarmSong { track: Track; off?: boolean }

export function warmSong(node: HTMLElement, opts: WarmSong) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const warm = () => {
    clearTimeout(timer);
    if (!opts.off && !netDown()) void Promise.resolve(backend().call("prefetch_hover", { track: opts.track })).catch(() => {});
  };
  const enter = (e: PointerEvent) => {
    // A finger that scrolls past is no interest in the song.
    if (e.pointerType === "touch" || opts.off) return;
    clearTimeout(timer);
    timer = setTimeout(warm, REST_MS);
  };
  const leave = () => clearTimeout(timer);
  const down = (e: PointerEvent) => {
    if (e.pointerType !== "mouse" || e.button !== 0) return;
    const inner = (e.target as Element | null)?.closest("button, a, input");
    if (!inner || !node.contains(inner)) warm();
  };
  node.addEventListener("pointerenter", enter);
  node.addEventListener("pointerleave", leave);
  node.addEventListener("pointerdown", down);
  return {
    update(next: WarmSong) { opts = next; },
    destroy() {
      clearTimeout(timer);
      node.removeEventListener("pointerenter", enter);
      node.removeEventListener("pointerleave", leave);
      node.removeEventListener("pointerdown", down);
    },
  };
}

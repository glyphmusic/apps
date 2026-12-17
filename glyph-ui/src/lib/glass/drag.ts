import { liftThumb } from "./glass.svelte";

// The same horizontal gesture drives rust-glass toggles and segmented
// controls. Keep the original click paths for taps, keyboard and accessibility.
export function dragThumb(node: HTMLElement) {
  let drag: { id: number; x: number; start: number; track: HTMLElement; options: HTMLElement[] } | undefined;
  let moved = false;
  let release: (() => void) | undefined;

  function down(e: PointerEvent) {
    if (!e.isPrimary || e.button !== 0) return;
    moved = false;
    if (!document.documentElement.classList.contains("liquid-glass")) return;
    if (node.getAttribute("aria-disabled") === "true") return;
    if (node.dataset.part === "tab-bar" && !(e.target as Element).closest("[data-item]")) return;
    const track = (e.target as HTMLElement).closest<HTMLElement>("[data-switch-track]");
    const options = track ? [] : Array.from(node.querySelectorAll<HTMLElement>("[role=radio], [data-item]"));
    const selected = options.find(o => o.matches('[aria-checked="true"], [aria-current="page"]'));
    if (!track && (!selected || options.some(o => o.offsetTop !== selected.offsetTop))) return;
    const start = selected ? selected.offsetLeft + selected.offsetWidth / 2
      : node.getAttribute("aria-checked") === "true" ? 20 : 0;
    if (track?.firstElementChild instanceof HTMLElement && !track.dataset.rustGlass) release = liftThumb(track.firstElementChild);
    if (node.dataset.part === "tab-bar" && !node.dataset.rustGlass && document.documentElement.classList.contains("full-motion")) {
      const drop = node.querySelector<HTMLElement>(".drop");
      if (drop) release = liftThumb(drop, "blob");
    }
    drag = { id: e.pointerId, x: e.clientX, start, track: track ?? node, options };
    // Capture on the pressed button so a tap still activates that button.
    ((e.target as HTMLElement).closest("button") ?? node).setPointerCapture(e.pointerId);
  }

  function move(e: PointerEvent) {
    if (!drag || drag.id !== e.pointerId) return;
    const { x, start, track, options } = drag;
    const dx = e.clientX - x;
    if (!moved && Math.abs(dx) <= 4) return;
    moved = true;
    track.classList.add("sliding");
    if (!options.length) {
      const px = Math.max(0, Math.min(20, start + dx));
      track.style.setProperty("--thumb-x", `${px}px`);
      track.style.setProperty("--thumb-fill", `${px * 5}%`);
      return (px > 10) !== (node.getAttribute("aria-checked") === "true") ? node : null;
    }
    const center = (o: HTMLElement) => o.offsetLeft + o.offsetWidth / 2;
    const cx = Math.max(center(options[0]), Math.min(center(options[options.length - 1]), start + dx));
    const near = options.reduce((a, b) => Math.abs(center(a) - cx) < Math.abs(center(b) - cx) ? a : b);
    const inset = node.dataset.part === "tab-bar" ? 4.5 : 0;
    track.style.setProperty("--thumb-x", `${cx - near.offsetWidth / 2 - inset}px`);
    track.style.setProperty("--thumb-w", `${near.offsetWidth}px`);
    return near;
  }

  function cancel(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.id) return;
    drag.track.classList.remove("sliding");
    for (const prop of ["--thumb-x", "--thumb-w", "--thumb-fill"]) drag.track.style.removeProperty(prop);
    release?.();
    release = undefined;
    drag = undefined;
  }
  function up(e: PointerEvent) {
    const target = move(e);
    cancel(e);
    if (target && (target === node || target.getAttribute("aria-checked") !== "true")) target.click();
  }
  function click(e: MouseEvent) {
    if (moved && e.detail) {
      e.preventDefault();
      e.stopImmediatePropagation();
      moved = false;
    }
  }

  function key(e: KeyboardEvent) {
    if (!document.documentElement.classList.contains("liquid-glass") || !["ArrowLeft", "ArrowRight"].includes(e.key)) return;
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const items = Array.from(node.querySelectorAll<HTMLButtonElement>("button[role=radio], button[data-item]"));
    const index = items.indexOf(e.target as HTMLButtonElement);
    if (index < 0) return;
    e.preventDefault();
    e.stopPropagation();
    const next = items[index + (e.key === "ArrowLeft" ? -1 : 1)];
    next?.focus();
    next?.click();
  }
  const events = new AbortController();
  const signal = events.signal;
  node.addEventListener("keydown", key, { signal });
  node.addEventListener("pointerdown", down, { signal });
  node.addEventListener("pointermove", move, { signal });
  node.addEventListener("pointerup", up, { signal });
  node.addEventListener("lostpointercapture", cancel, { signal });
  node.addEventListener("pointercancel", cancel, { signal });
  node.addEventListener("click", click, { capture: true, signal });
  return { destroy() { events.abort(); release?.(); } };
}

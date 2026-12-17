import { Spring } from "./popup.svelte";
import { glassFlex } from "./glass.svelte";

// Keep the highlight on the surface, behind the label. Only the current
// control and those still fading out need a frame (press.rs, Tuning::SNAP).
export function installGlassHover() {
  const lights = new Map<HTMLElement, { spring: Spring; x: number; y: number }>();
  let current: HTMLElement | null = null;
  let pointer: PointerEvent;
  let frame = 0, last = 0;
  const enabled = () => document.documentElement.matches(".liquid-glass.full-motion");

  function clear(node: HTMLElement) {
    node.style.removeProperty("--rg-sheen");
    delete node.dataset.glassHover;
    lights.delete(node);
  }

  function draw(now: number) {
    frame = 0;
    const dt = Math.max(0, now - last) / 1000;
    last = now;
    if (current && (!enabled() || !current.isConnected || current.matches(':disabled, [aria-disabled="true"]'))) current = null;
    if (current) {
      const rect = current.getBoundingClientRect();
      const light = lights.get(current)!;
      light.x = Math.round(pointer.clientX - rect.left);
      light.y = Math.round(pointer.clientY - rect.top);
    }
    let moving = false;
    const response = .14 + .08 * glassFlex();
    for (const [node, light] of lights) {
      const target = Number(current === node);
      light.spring.step(target, dt, response, 1);
      const alpha = light.spring.value;
      if (!node.isConnected || (!target && alpha < .002)) {
        clear(node);
        continue;
      }
      if (!node.hasAttribute("data-glass-hover")) node.dataset.glassHover = "";
      node.style.setProperty("--rg-sheen", `radial-gradient(ellipse 96px 46px at ${light.x}px ${light.y}px, rgb(255 255 255 / ${.13 * alpha}), transparent)`);
      moving ||= Math.abs(alpha - target) >= .002;
    }
    if (moving) frame = requestAnimationFrame(draw);
  }

  function schedule() {
    if (frame) return;
    last = performance.now();
    frame = requestAnimationFrame(draw);
  }
  function leave() {
    if (!current) return;
    current = null;
    schedule();
  }
  function over(e: PointerEvent) {
    if (e.pointerType === "touch" || !e.isPrimary || !enabled() || !(e.target instanceof Element)) return;
    const node = e.target.closest<HTMLElement>('button, a, [role="button"], [role^="menuitem"], [role="option"]');
    if (node === current) return;
    leave();
    if (!node || node.matches(':disabled, [aria-disabled="true"]')) return;
    const style = getComputedStyle(node);
    if (!style.getPropertyValue("--rg-button") && !style.getPropertyValue("--rg-row")) return;
    current = node;
    pointer = e;
    if (!lights.has(node)) lights.set(node, { spring: new Spring(), x: 0, y: 0 });
    schedule();
  }
  const events = new AbortController();
  const options = { capture: true, passive: true, signal: events.signal };
  window.addEventListener("pointerover", over, options);
  window.addEventListener("pointermove", e => {
    if (!current || e.pointerId !== pointer.pointerId) return;
    pointer = e;
    schedule();
  }, options);
  window.addEventListener("pointerout", e => {
    if (current && e.pointerId === pointer.pointerId && !(e.relatedTarget instanceof Node && current.contains(e.relatedTarget))) leave();
  }, options);
  window.addEventListener("blur", leave, { signal: events.signal });
  return () => {
    events.abort();
    cancelAnimationFrame(frame);
    lights.forEach((_, node) => clear(node));
  };
}

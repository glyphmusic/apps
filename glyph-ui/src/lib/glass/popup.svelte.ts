import { onDestroy } from "svelte";
import { fx } from "../ui.svelte";

// rust-glass animation.rs and widgets/popup.rs. The exact spring step
// keeps velocity on reversal and stays stable across dropped frames.
export class Spring {
  value = $state(0);
  velocity = 0;

  snap(value: number) {
    this.value = value;
    this.velocity = 0;
  }

  step(target: number, dt: number, response: number, damping: number) {
    const w = 2 * Math.PI / response;
    const decay = damping * w;
    const freq = w * Math.sqrt(1 - damping * damping);
    const e = Math.exp(-decay * dt);
    const c = Math.cos(freq * dt);
    const s = freq ? Math.sin(freq * dt) / freq : dt;
    const x = this.value - target;
    const v = this.velocity;
    this.value = target + e * (x * c + (v + decay * x) * s);
    this.velocity = e * (v * c - (decay * v + w * w * x) * s);
    if (Math.abs(this.value - target) < .0005 && Math.abs(this.velocity) < .01) this.snap(target);
  }
}

function smoothstep(from: number, to: number, value: number) {
  const x = Math.max(0, Math.min(1, (value - from) / (to - from)));
  return x * x * (3 - 2 * x);
}

export function popupMotion() {
  const position = new Spring();
  const size = new Spring();
  const fade = new Spring();
  let frame = 0;
  let last = 0;
  let open = $state(false);
  onDestroy(() => cancelAnimationFrame(frame));

  function snap(value: number, width = value) {
    cancelAnimationFrame(frame);
    frame = 0;
    position.snap(value);
    size.snap(width);
    fade.snap(value);
  }

  function tick(now: number) {
    const dt = Math.max(0, now - last) / 1000;
    last = now;
    const target = Number(open);
    // Stagger the lift, leading edge and content like SplitButton's drops.
    const response = open ? .62 : .52;
    position.step(target, dt, response, open ? .80 : .95);
    size.step(target, dt, response + .055, open ? .72 : .90);
    fade.step(target, dt, response + .11, 1);
    if (fx.reduce || (!open && size.value < .005)) snap(target);
    else if ([position, size, fade].some(s => s.value !== target || s.velocity)) frame = requestAnimationFrame(tick);
    else frame = 0;
  }

  return {
    get open() { return open; },
    get visible() { return open || size.value > 0; },
    get lift() {
      // Clear the tabs early, before the bubble reaches its full width.
      const y = position.value;
      return 1 - (1 - y) ** 2;
    },
    get width() { return size.value * smoothstep(.08, .58, size.value); },
    // SplitButton in widgets/button.rs. The 22px join thins as the
    // trailing part clears the button, then disappears at rest.
    get fuse() {
      const lead = Math.max(position.value, size.value);
      const tail = Math.min(position.value, size.value);
      return 22 * smoothstep(0, .25, lead) * (1 - smoothstep(.55, .96, tail));
    },
    // Crossfade while the two covers still overlap, in either direction.
    get presence() { return smoothstep(0, .06, size.value); },
    get content() { return smoothstep(.30, .85, fade.value) * smoothstep(.38, .78, size.value); },
    set(next: boolean, instant = false) {
      open = next;
      if (instant || fx.reduce) return snap(Number(open));
      if (!frame) {
        last = performance.now();
        frame = requestAnimationFrame(tick);
      }
    },
    pull(amount: number) {
      // Keep short pulls mostly vertical. A released drag resumes from here.
      if (!fx.reduce) {
        // Invert the lift curve to track the finger one to one.
        const drop = Math.sqrt(amount);
        snap(1 - drop, 1 - amount * amount);
      }
    },
  };
}

import { Spring } from "./popup.svelte";

function smooth(from: number, to: number, value: number) {
  const x = Math.max(0, Math.min(1, (value - from) / (to - from)));
  return x * x * (3 - 2 * x);
}

// widgets/popup.rs. Clip the full-size rows while the glass grows from
// the button. Resizing the actual scroll area would move the selected row.
// The panel around both stays untouched: with a clip or an opacity of its own
// the browser would drop the blur until the last frame (glass.css, --rg-inset).
export function comboPopup(node: HTMLElement, button: HTMLElement, reduce: boolean) {
  // Zero-duration outros run synchronously inside Svelte's render phase.
  if (reduce) return { duration: 0 };
  const anchor = button.getBoundingClientRect();
  const panel = node.querySelector<HTMLElement>(".list")!;
  const rows = panel.querySelector<HTMLElement>(".list-in")!;
  const bar = panel.querySelector<HTMLElement>(".osb");
  const full = panel.getBoundingClientRect();
  const cx = anchor.left - full.left + (anchor.width - full.width) / 2;
  const cy = anchor.top - full.top + (anchor.height - full.height) / 2;
  const center = new Spring(), size = new Spring(), fade = new Spring();
  let last = Number(node.inert);
  for (const spring of [center, size, fade]) spring.snap(last);
  const duration = node.inert ? 300 : 450;
  return {
    duration,
    tick(t: number) {
      const dt = Math.abs(t - last) * duration / 1000;
      last = t;
      const target = Number(!node.inert);
      center.step(target, dt, target ? .36 : .30, target ? .80 : .95);
      size.step(target, dt, target ? .40 : .30, target ? .72 : .95);
      fade.step(target, dt, target ? .30 : .24, 1);
      if (t === target) {
        // Keep the trigger hidden until the first closing frame takes over.
        button.style.opacity = target ? "0" : "";
        for (const key of ["--rg-inset", "--rg-round", "--rg-enter", "--rg-depth-shadow"]) panel.style.removeProperty(key);
        rows.style.filter = rows.style.translate = rows.style.opacity = rows.style.clipPath = "";
        if (bar) bar.style.opacity = "";
        return;
      }
      const x = cx * (1 - center.value), y = cy * (1 - center.value);
      const w = (full.width - anchor.width) * (1 - size.value) / 2;
      const h = (full.height - anchor.height) * (1 - size.value) / 2;
      const radius = 22 + (anchor.height / 2 - 22) * (1 - fade.value);
      const presence = smooth(0, .4, fade.value);
      button.style.opacity = String(1 - presence);
      const tx = x * .6, ty = y * .6;
      panel.style.setProperty("--rg-enter", String(presence));
      panel.style.setProperty("--rg-inset", `${h+y}px ${w-x}px ${h-y}px ${w+x}px`);
      panel.style.setProperty("--rg-round", `${radius}px`);
      // The shadow belongs to the full-size panel. Bring it in as the glass gets there.
      panel.style.setProperty("--rg-depth-shadow", `0 14px 34px rgb(0 0 0 / ${.26 * smooth(.7, 1, size.value)})`);
      if (bar) bar.style.opacity = "0";
      rows.style.translate = `${tx}px ${ty}px`;
      rows.style.clipPath = `inset(${h+y-ty}px ${w-x+tx}px ${h-y+ty}px ${w+x-tx}px round ${radius}px)`;
      rows.style.opacity = String(smooth(.30, .85, fade.value));
      const blur = 10 * (1 - smooth(.30, .95, fade.value));
      rows.style.filter = blur > .5 ? `blur(${blur}px)` : "";
    },
  };
}

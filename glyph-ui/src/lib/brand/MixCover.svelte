<script lang="ts">
  // Brand mix cover (docs/BRAND.md): ASCII field in the mix hue, the small
  // ASCII mark top left, "mix 1" bottom left. Same look at every size
  // (Home card, mix page, search row); below 96 px only the mark shows.
  import BrandMark from "./BrandMark.svelte";
  import { drawMixCover, mixBg } from "./mix-cover";
  let { size, hue, id, label = "", radius = 8 }: { size: number; hue: number; id: string; label?: string; radius?: number | string } = $props();
  const k = $derived(size / 176);
  function paint(cv: HTMLCanvasElement, key: { s: number; hue: number; id: string }) {
    drawMixCover(cv, key.s, key.hue, key.id);
    return { update: (n: typeof key) => drawMixCover(cv, n.s, n.hue, n.id) };
  }
</script>

<span class="mc" style:width="{size}px" style:height="{size}px" style:border-radius={typeof radius === "number" ? `${radius}px` : radius} style:background={mixBg(hue)} style:--k2={k}>
  <canvas use:paint={{ s: size, hue, id }} aria-hidden="true"></canvas>
  <span class="bmk"><BrandMark small size="{Math.max(12, 22 * k)}px" /></span>
  {#if label && size >= 96}<span class="lbl trunc">{label}</span>{/if}
</span>

<style>
  .mc { position: relative; display: block; flex: none; overflow: hidden; }
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; }
  .bmk { position: absolute; left: calc(12px * var(--k2)); top: calc(12px * var(--k2)); opacity: .9; color: #fff; --glint: #fff; line-height: 0; pointer-events: none; }
  .lbl { position: absolute; left: calc(12px * var(--k2)); right: calc(52px * var(--k2)); bottom: calc(10px * var(--k2)); font: 700 calc(22px * var(--k2))/1.1 var(--font); letter-spacing: -0.03em; color: #fff; pointer-events: none; }
</style>

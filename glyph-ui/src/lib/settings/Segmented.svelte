<script lang="ts" generics="T extends string | number | boolean">
  // controls.rs segmented: one pill (p 3, gap 2, radius 9, white 5 % so it shows on cards too),
  // the selected option filled (#2c2c2c, medium); others white 60 % and
  // #222222 on hover. Options h 28, px 12, control corners, 13 px.
  // The fill is one shape that slides to the picked option (and resizes to
  // it); it appears without a slide the first time.
  import { dragThumb } from "../glass/drag";
  import { rustWidget } from "../glass/widgets.svelte";
  import { glassActive, liquid } from "../glass/glass.svelte";
  import { onMount, tick } from "svelte";
  let { value, options, onpick, stretch = false, fill = false }: { value: T | null; options: { value: T; label: string }[]; onpick: (v: T) => void; stretch?: boolean; fill?: boolean } = $props();

  let box: HTMLDivElement | undefined = $state();
  let pos = $state<{ x: number; y: number; w: number; h: number } | null>(null);
  /** Slides only after the first measure, so it does not fly in on open. */
  let ready = $state(false);
  let singleRow = $state(false);

  function measure() {
    singleRow = !!box && box.offsetHeight === 34;
    const el = box?.querySelector<HTMLElement>(".o.on");
    if (!el) { pos = null; return; }
    pos = { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight };
  }
  $effect(() => {
    void value; void options; glassActive();
    void tick().then(() => {
      measure();
      if (!ready && pos) requestAnimationFrame(() => (ready = true));
    });
  });
  onMount(() => {
    if (!box || typeof ResizeObserver === "undefined") return;
    // Labels change width (language, text size, the box gets wider): follow.
    const ro = new ResizeObserver(() => measure());
    ro.observe(box);
    return () => ro.disconnect();
  });
</script>

<div class="seg" class:stretch class:fill class:slid={!!pos} role="radiogroup" bind:this={box} use:dragThumb
  use:rustWidget={() => singleRow && !!pos && options.some(o => o.value === value)
    && { kind: "segments", value: options.findIndex(o => o.value === value), labels: options.map(o => o.label), fit: !stretch && !fill }}>
  {#if pos}
    <span class="ind" use:liquid={"thumb"} class:ready aria-hidden="true" style:width="var(--thumb-w, {pos.w}px)" style:height="{pos.h}px" style:translate="var(--thumb-x, {pos.x}px) {pos.y}px"></span>
  {/if}
  {#each options as o (String(o.value))}
    <button class="o" class:on={o.value === value} role="radio" aria-checked={o.value === value} onclick={() => onpick(o.value)}><span class="l">{o.label}</span></button>
  {/each}
</div>

<style>
  .seg { position: relative; display: flex; flex-wrap: wrap; padding: 3px; gap: 2px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .05); max-width: 100%; }
  .seg.stretch { width: 100%; margin-bottom: 4px; }
  /* fill: all options share one row in equal parts (never wrap to a second row). */
  .seg.fill { width: 100%; flex-wrap: nowrap; }
  .ind { position: absolute; left: 0; top: 0; border-radius: var(--corner-control); background: #2c2c2c; pointer-events: none; }
  .ind.ready { transition: translate .28s var(--ease), width .28s var(--ease), height .28s var(--ease); }
  .o { position: relative; height: 28px; padding: 0 12px; display: flex; align-items: center; border-radius: var(--corner-control); font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .6); white-space: nowrap; transition: background-color .15s ease-out, color .2s ease-out; }
  .seg.stretch .o { flex: 1; justify-content: center; height: 30px; }
  .seg.fill .o { flex: 1 1 0; min-width: 0; justify-content: center; padding: 0 6px; }
  .l { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .o:hover { background: #222222; color: #fff; }
  .o.on { background: #2c2c2c; color: #fff; font-weight: 500; }
  /* With the sliding fill the picked option itself stays clear. */
  .seg.slid .o.on, .seg.slid .o.on:hover { background: transparent; }
  :global(.reduce-motion) .ind.ready { transition: none; }
  /* rust-glass segmented.rs: a 34px track, one pixel inset and a lifted lens. */
  :global(.liquid-glass) .seg { padding: 1px; gap: 0; border-radius: var(--corner-md); background: rgb(255 255 255 / .13); touch-action: pan-y; }
  :global(.liquid-glass) .seg .o { height: 32px; border-radius: var(--corner-control); justify-content: center; padding-inline: 16px; }
  :global(.liquid-glass) .seg.fill .o { padding-inline: 6px; }
  :global(.liquid-glass) .seg .o:is(:hover,:focus-visible) { color: white; }
  :global(.liquid-glass) .seg:not(:active) .o:not(.on):is(:hover,:focus-visible) { background-color: rgb(255 255 255 / .07); }
  :global(.liquid-glass) .seg:active .o:hover { background: transparent; }
  :global(.liquid-glass) .seg .o.on { font-weight: 600; }
  :global(.liquid-glass) .ind { border-radius: var(--corner-control); }
  :global(.liquid-glass) .ind.ready { transition: translate .28s var(--ease), width .28s var(--ease), scale var(--rg-settle); }
  :global(.liquid-glass.full-motion) .seg:active .ind { scale: calc(1 + .02 * var(--rg-flex)) calc(1 + .13 * var(--rg-flex)); }
  :global(.liquid-glass) .seg:global(.sliding) .ind { transition: scale var(--rg-settle); }
</style>

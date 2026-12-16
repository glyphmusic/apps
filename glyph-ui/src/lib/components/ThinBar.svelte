<script lang="ts">
  // widgets/bars.rs thin_bar: 14 px hit height, 4 px track white 18 %, fill
  // in text colour. Hover / drag: 5 px, accent fill, 11 px white knob, value
  // label above. Seek bars (`live` false) seek on release; volume applies
  // while dragging. The wheel steps by `step` (or calls `onwheelstep`).
  import { untrack } from "svelte";
  import { fly, scale } from "svelte/transition";
  import { sliderKey, type SliderProps } from "./slider";
  import { glassActive, liftThumb } from "../glass/glass.svelte";
  import { haptic } from "../ui.svelte";
  let {
    width = 340, value, onpick, onhold, live = true, label, step = 0.05, onwheelstep, vertical = false,
    ariaLabel, valueText, keyStep = step, disabled = false,
  }: SliderProps & {
    width?: number | string; value: number; onpick: (f: number) => void; onhold?: (f: number) => void; live?: boolean; label?: (f: number) => string;
    step?: number; onwheelstep?: (n: number) => void; vertical?: boolean;
  } = $props();
  let el: HTMLDivElement;
  const glass = $derived(glassActive());
  let knob: HTMLDivElement | undefined = $state();
  $effect(() => {
    const thumb = knob;
    if (heldDown && thumb) return untrack(() => liftThumb(thumb));
  });
  let grab = 0;
  let drag = $state<number | null>(null);
  const heldDown = $derived(drag != null);
  let hoverAt = $state<number | null>(null);
  let holdTimer = 0;
  let holdX = 0, holdY = 0;
  let held = false;
  function clearHold() { if (holdTimer) { clearTimeout(holdTimer); holdTimer = 0; } }
  const shown = $derived(Math.min(1, Math.max(0, drag ?? value)));
  let focused = $state(false);
  const hot = $derived(!disabled && (drag != null || hoverAt != null || focused));
  const at = $derived(Math.min(1, Math.max(0, drag ?? hoverAt ?? shown)));
  const len = $derived(typeof width === "number" ? `${width}px` : width);
  function frac(e: PointerEvent, pressed = false) {
    const r = el.getBoundingClientRect();
    const length = vertical ? r.height : r.width;
    const px = vertical ? r.bottom - e.clientY : e.clientX - r.left;
    if (!glass) return Math.min(1, Math.max(0, px / length));
    // slider.rs: the thumb travels inside the track. Preserve where it was grabbed.
    const half = Math.min((length - 1) / 2, ((vertical ? knob?.offsetHeight : knob?.offsetWidth) ?? 0) / 2);
    const travel = Math.max(1, length - 2 * half);
    if (pressed) {
      const offset = px - half - shown * travel;
      grab = Math.abs(offset) <= half ? offset : 0;
    }
    return Math.min(1, Math.max(0, (px - half - (pressed || drag != null ? grab : 0)) / travel));
  }
  function down(e: PointerEvent) {
    if (disabled || e.button !== 0) return;
    e.stopPropagation();
    el.setPointerCapture(e.pointerId);
    const f = frac(e, true);
    drag = f;
    held = false;
    clearHold();
    if (onhold) {
      holdX = e.clientX;
      holdY = e.clientY;
      holdTimer = window.setTimeout(() => {
        holdTimer = 0;
        if (drag == null) return;
        held = true;
        drag = null;
        haptic("hold");
        onhold(f);
      }, 450);
    }
    if (live) onpick(drag);
  }
  function move(e: PointerEvent) {
    const f = frac(e);
    hoverAt = f;
    if (holdTimer && Math.hypot(e.clientX - holdX, e.clientY - holdY) > 8) clearHold();
    if (drag != null) { drag = f; if (live) onpick(f); }
  }
  function up(e: PointerEvent) {
    clearHold();
    if (held) { held = false; return; }
    if (drag == null) return;
    const f = frac(e);
    drag = null;
    onpick(f);
  }
  function cancel() { clearHold(); held = false; drag = null; }
  let rest = 0;
  function wheel(e: WheelEvent) {
    if (disabled) return;
    e.preventDefault();
    e.stopPropagation();
    let n = 0;
    if (e.deltaMode === 1 || Math.abs(e.deltaY) >= 50) n = -Math.sign(e.deltaY);
    else { rest += -e.deltaY; n = Math.trunc(rest / 40); rest -= n * 40; }
    if (!n) return;
    if (onwheelstep) onwheelstep(n); else onpick(Math.min(1, Math.max(0, value + n * step)));
  }
</script>

<div class="thin" class:glass class:held={drag != null} class:hot class:vertical data-drag-own bind:this={el} style:width={vertical ? undefined : len} style:height={vertical ? len : undefined}
  onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={cancel} onpointerleave={() => (hoverAt = null)} onwheel={wheel}
  onfocus={() => (focused = el.matches(":focus-visible"))} onblur={() => (focused = false)}
  onkeydown={(e) => !disabled && sliderKey(e, shown, keyStep, onpick)}
  role="slider" aria-label={ariaLabel} aria-orientation={vertical ? "vertical" : "horizontal"}
  aria-valuenow={Math.round(shown * 100)} aria-valuetext={valueText ?? label?.(shown) ?? `${Math.round(shown * 100)}%`}
  aria-disabled={disabled} tabindex={disabled ? -1 : 0}>
  <div data-part="slider-track" class="track"><div data-part="slider-fill" class="fill" class:seek={!live && !vertical} style:transform={vertical ? undefined : `translateX(${(shown - 1) * 100}%)`} style:height={vertical ? `${shown * 100}%` : undefined}></div></div>
  {#if glass}
    <div data-part="slider-thumb" class="knob" bind:this={knob} style:--fraction={shown}></div>
  {:else if hot}
    <div data-part="slider-thumb" class="knob" transition:scale={{ duration: 120, start: 0.6 }} style:left={vertical ? undefined : `calc(${shown * 100}% - 5.5px)`} style:bottom={vertical ? `calc(${shown * 100}% - 5.5px)` : undefined}></div>
  {/if}
  {#if hot && label && !vertical}<div class="lbl mono" transition:fly={{ y: 4, duration: 120 }} style:left="{at * 100}%">{label(at)}</div>{/if}
</div>

<style>
  .thin { position: relative; flex: none; height: 14px; cursor: pointer; touch-action: none; }
  .thin[aria-disabled="true"] { cursor: default; }
  .thin::before { content: ""; position: absolute; inset: -4px; }
  .track { position: absolute; left: 0; right: 0; top: 5px; height: 4px; border-radius: 2px; background: rgba(var(--ink), .22); overflow: hidden; transition: height .14s var(--ease), top .14s var(--ease), width .14s var(--ease), left .14s var(--ease); }
  .fill { height: 100%; background: var(--text); border-radius: inherit; transition: background-color .14s ease-out; }
  .fill.seek { will-change: transform; }
  .hot .track { top: 4.5px; height: 5px; border-radius: 2.5px; }
  .hot .fill { background: var(--accent); }
  .knob { position: absolute; top: 1.5px; width: 11px; height: 11px; border-radius: 50%; background: var(--text); pointer-events: none; }
  .lbl { position: absolute; bottom: 21px; transform: translateX(-50%); height: 19px; padding: 0 6px; border-radius: 5px; background: rgba(31, 31, 31, .98); color: rgba(255, 255, 255, .95); font-size: calc(11px * var(--k)); line-height: 19px; white-space: nowrap; pointer-events: none; z-index: 5; }
  .vertical { width: 14px; }
  .vertical .track { left: 5px; right: auto; top: 0; bottom: 0; width: 4px; height: auto; display: flex; align-items: flex-end; }
  .vertical .fill { width: 100%; }
  .vertical.hot .track { left: 4.5px; width: 5px; top: 0; height: auto; }
  .vertical .knob { left: 1.5px; top: auto; }
  /* The 37 x 24 slider from rust-glass, scaled down in transport controls. */
  .glass { --thumb: 20px; --cross: 13px; --line: 4px; cursor: grab; }
  :global([data-part="settings"]) .glass:not(.vertical), :global([data-part="settings-screen"]) .glass:not(.vertical) {
    --thumb: 37px; --cross: 24px; --line: 7.2px; height: 32px;
  }
  .glass:not(.vertical) .track { height: var(--line); top: calc(50% - var(--line) / 2); border-radius: 99px; }
  .glass .track { background: var(--rg-strong); }
  .glass .fill { border-radius: 99px; background: var(--accent); }
  .glass .knob {
    --lens: saturate(1);
    width: var(--thumb); height: var(--cross); top: calc(50% - var(--cross) / 2);
    left: calc((100% - var(--thumb)) * var(--fraction)); border-radius: 99px;
    background: #f5f5f5; box-shadow: var(--rg-shadow);
    transition: scale .2s var(--ease-spring), background-color .15s, box-shadow .15s;
  }
  .glass.vertical .knob {
    height: var(--thumb); width: var(--cross); top: auto; left: calc(50% - var(--cross) / 2);
    bottom: calc((100% - var(--thumb)) * var(--fraction));
  }
  .glass.held { cursor: grabbing; }
  .glass.held .knob { background: rgb(255 255 255 / calc(.08 + .18 * var(--glass-tint))); box-shadow: var(--rg-edge), var(--rg-shadow); backdrop-filter: saturate(var(--glass-saturation)) var(--lens); }
  :global(.full-motion) .glass.held .knob { scale: 1.36 1.44; }
  .glass .lbl { bottom: calc(100% + 6px); border-radius: 99px; }
</style>

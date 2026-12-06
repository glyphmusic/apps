<script lang="ts">
  // Flat icon from Glyph's own set (widgets.rs icon, docs/ICONS.md): size in px, colour = currentColor.
  // When `name` changes on a mounted icon, the old glyph morphs smoothly into the new one.
  import { untrack } from "svelte";
  import { iconMask } from "../icons";
  import { iconOv } from "../icon-overrides.svelte";

  let {
    name,
    size = 16,
    color,
    morph = true,
    class: cls = "",
    style = "",
  }: {
    name: string;
    size?: number;
    color?: string;
    morph?: boolean;
    class?: string;
    style?: string;
  } = $props();

  // A plugin's look may replace the icon (icon-overrides.svelte.ts).
  const mask = $derived(iconOv.masks[name] ?? iconMask(name, iconOv.style === "filled"));

  let curEl: HTMLSpanElement | undefined = $state();
  let leaving = $state<{ id: number; mask: string; rot: number; scale: number; blur: number } | null>(null);
  let prevName: string | undefined;
  let prevMask = "";
  let seq = 0;
  let clearTimer: ReturnType<typeof setTimeout> | undefined;
  let curAnim: Animation | undefined;

  function reducedMotion(): boolean {
    if (typeof document === "undefined") return true;
    return !!document.querySelector(".reduce-motion") || (typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches);
  }

  function perfMode(): boolean {
    return typeof document !== "undefined" && document.documentElement.classList.contains("perf");
  }

  $effect(() => {
    const nextName = name;
    const nextMask = mask;
    const canMorph = morph;

    untrack(() => {
      if (prevName === undefined) {
        prevName = nextName;
        prevMask = nextMask;
        return;
      }
      if (nextName === prevName || nextMask === prevMask) {
        prevName = nextName;
        prevMask = nextMask;
        return;
      }

      const oldName = prevName;
      const oldMask = prevMask;
      prevName = nextName;
      prevMask = nextMask;

      if (!canMorph || !oldMask || !nextMask || reducedMotion()) return;

      const sameShape = `${oldName}-fill` === nextName || `${nextName}-fill` === oldName;
      const dir = oldName < nextName ? 1 : -1;
      const rot = sameShape ? 0 : 22 * dir;
      const scale = sameShape ? 0.8 : 0.42;
      const blur = perfMode() ? 0 : sameShape ? 1.5 : 2.4;

      if (clearTimer) clearTimeout(clearTimer);
      leaving = { id: ++seq, mask: oldMask, rot: -rot, scale, blur };
      clearTimer = setTimeout(() => {
        leaving = null;
        clearTimer = undefined;
      }, 220);

      if (curEl && typeof curEl.animate === "function") {
        curAnim?.cancel();
        const fromFilter = blur ? `blur(${blur}px)` : "none";
        const toFilter = blur ? "blur(0px)" : "none";
        curAnim = curEl.animate(
          [
            { opacity: 0, transform: `scale(${scale}) rotate(${rot}deg)`, filter: fromFilter },
            { opacity: 1, transform: "scale(1) rotate(0deg)", filter: toFilter },
          ],
          { duration: 260, easing: "cubic-bezier(.22, 1, .36, 1)" },
        );
      }
    });
  });

  $effect(() => () => {
    if (clearTimer) clearTimeout(clearTimer);
    curAnim?.cancel();
  });
</script>

<span class="ic {cls}" style:width="{size}px" style:height="{size}px" style:color={color} {style} aria-hidden="true">
  {#if leaving}
    {#key leaving.id}
      <span
        class="g out"
        style:-webkit-mask-image={leaving.mask}
        style:mask-image={leaving.mask}
        style:--ic-rot="{leaving.rot}deg"
        style:--ic-scale={leaving.scale}
        style:--ic-blur="{leaving.blur}px"
      ></span>
    {/key}
  {/if}
  {#if mask}<span class="g" bind:this={curEl} style:-webkit-mask-image={mask} style:mask-image={mask}></span>{/if}
</span>

<style>
  .ic { position: relative; display: inline-grid; place-items: center; flex: none; line-height: 0; }
  .g {
    grid-area: 1 / 1;
    width: 100%;
    height: 100%;
    display: block;
    background-color: currentColor;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    -webkit-mask-position: center;
    mask-position: center;
    -webkit-mask-size: contain;
    mask-size: contain;
    transform-origin: center;
  }
  .g.out {
    pointer-events: none;
    animation: ic-morph-out .2s cubic-bezier(.4, 0, .2, 1) forwards;
  }
  @keyframes ic-morph-out {
    from { opacity: 1; transform: scale(1) rotate(0deg); filter: blur(0px); }
    to { opacity: 0; transform: scale(var(--ic-scale, .42)) rotate(var(--ic-rot, -22deg)); filter: blur(var(--ic-blur, 2.4px)); }
  }
</style>

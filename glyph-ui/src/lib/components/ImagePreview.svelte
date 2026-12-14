<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../i18n.svelte";
  import type { ListKey } from "../api/types";
  import Icon from "./Icon.svelte";
  import ListCover from "./ListCover.svelte";

  let { src, label, close }: { src: string | ListKey; label: string; close: () => void } = $props();
  let dialog: HTMLDialogElement;
  let image: HTMLImageElement | undefined = $state();
  let side = $state(0);
  let scale = $state(1), x = $state(0), y = $state(0);
  const points = new Map<number, PointerEvent>();
  let tap: PointerEvent | null = null;
  let width = 0, height = 0, fitWidth = 0, fitHeight = 0;

  function measure() {
    width = dialog.clientWidth;
    height = dialog.clientHeight;
    side = Math.min(width, height);
    if (image?.naturalWidth) {
      const fit = Math.min(width / image.naturalWidth, height / image.naturalHeight);
      fitWidth = image.naturalWidth * fit;
      fitHeight = image.naturalHeight * fit;
    } else {
      fitWidth = fitHeight = side;
    }
    constrain();
  }

  function constrain() {
    const maxX = Math.max(0, (fitWidth * scale - width) / 2);
    const maxY = Math.max(0, (fitHeight * scale - height) / 2);
    x = Math.max(-maxX, Math.min(maxX, x));
    y = Math.max(-maxY, Math.min(maxY, y));
  }

  onMount(() => {
    dialog.showModal();
    const observer = new ResizeObserver(measure);
    observer.observe(dialog);
    return () => { observer.disconnect(); dialog.close(); };
  });

  function down(e: PointerEvent) {
    if (e.button !== 0 || points.size >= 2) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    points.set(e.pointerId, e);
    tap = points.size === 1 ? e : null;
  }

  function move(e: PointerEvent) {
    const prev = points.get(e.pointerId);
    if (!prev) return;
    const other = [...points.values()].find(point => point !== prev);
    points.set(e.pointerId, e);
    if (tap && Math.hypot(e.clientX - tap.clientX, e.clientY - tap.clientY) > 6) tap = null;
    if (other) {
      // Keep the image point between the fingers under their moving midpoint.
      const distance = (p: PointerEvent) => Math.max(1, Math.hypot(p.clientX - other.clientX, p.clientY - other.clientY));
      const next = Math.min(8, Math.max(1, scale * distance(e) / distance(prev)));
      const ratio = next / scale;
      x = (e.clientX + other.clientX - width) / 2 + (x - (prev.clientX + other.clientX - width) / 2) * ratio;
      y = (e.clientY + other.clientY - height) / 2 + (y - (prev.clientY + other.clientY - height) / 2) * ratio;
      scale = next;
    } else {
      x += e.clientX - prev.clientX;
      y += e.clientY - prev.clientY;
    }
    constrain();
  }

  function end(e: PointerEvent) {
    if (!points.delete(e.pointerId)) return;
    if (tap && e.type === "pointerup") {
      if (scale > 1) { scale = 1; x = y = 0; }
      else close();
    }
    tap = null;
  }
</script>

<dialog bind:this={dialog} aria-label={label} onclose={close}>
  <button class="photo" aria-label={label} onpointerdown={down} onpointermove={move}
    onpointerup={end} onpointercancel={end} onlostpointercapture={end}
    onclick={(e) => { if (!e.detail) close(); }}>
    <span class="content" style:transform="translate3d({x}px, {y}px, 0) scale({scale})">
      {#if typeof src === "string"}
        <img bind:this={image} {src} alt="" draggable="false" onload={measure} />
      {:else if side}
        <ListCover list={src} size={side} />
      {/if}
    </span>
  </button>
  <button class="close" aria-label={t("common.close")} onclick={close}>
    <Icon name="x" size={22} color="#fff" />
  </button>
</dialog>

<style>
  dialog { width: 100%; height: 100%; max-width: none; max-height: none; padding: 0; border: 0; overflow: hidden; background: transparent; }
  dialog::backdrop { background: rgba(0, 0, 0, .9); backdrop-filter: blur(14px); }
  .photo { display: block; width: 100%; height: 100%; touch-action: none; overflow: hidden; }
  .photo:focus-visible { outline: none; }
  .content { display: flex; align-items: center; justify-content: center; width: 100%; height: 100%; pointer-events: none; }
  img { display: block; width: 100%; height: 100%; object-fit: contain; }
  .close { position: absolute; top: calc(var(--safe-top, env(safe-area-inset-top, 0px)) + 12px); right: 16px; width: 40px; height: 40px; display: grid; place-items: center; border-radius: 50%; background: rgba(0,0,0,.58); border: 1px solid rgba(255,255,255,.22); }
</style>

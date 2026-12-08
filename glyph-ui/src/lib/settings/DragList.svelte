<script lang="ts" generics="T">
  // DESIGN.md "Pattern: drag to reorder": the real row is picked up and
  // follows the cursor (flat lighter surface, no shadow), its place stays
  // empty, the rows between the old and the new place glide one row aside
  // (150 ms ease-out) to open a gap, dropping moves it, letting go on the
  // same slot puts it back. Rows have a fixed height `pitch`.
  import type { Snippet } from "svelte";
  import { dragScroll } from "../dragscroll";
  let { items, pitch, onmove, row, key }: { items: T[]; pitch: number; onmove: (from: number, to: number) => void; row: Snippet<[T, number]>; key: (x: T) => string } = $props();
  let from = $state<number | null>(null);
  let slot = $state(0);
  let dy = $state(0);
  let startY = 0;
  let startTop = 0;
  let lastY = 0;
  let list: HTMLDivElement | undefined = $state();
  let auto: ReturnType<typeof dragScroll> | undefined;

  function down(e: PointerEvent, i: number) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("[data-nodrag]")) return;
    from = i; slot = i; dy = 0; startY = lastY = e.clientY;
    startTop = list!.getBoundingClientRect().top;
    auto = dragScroll(list, place);
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (from == null) return;
    lastY = e.clientY;
    place();
    if (Math.abs(lastY - startY) > 4) auto?.move(lastY);
  }
  /** The row follows the pointer, also while the page scrolls under it. */
  function place() {
    if (from == null || !list) return;
    const moved = lastY - startY + startTop - list.getBoundingClientRect().top;
    dy = Math.max(-from * pitch, Math.min((items.length - 1 - from) * pitch, moved));
    slot = Math.min(items.length - 1, Math.max(0, Math.round(from + dy / pitch)));
  }
  function cancel() { auto?.stop(); from = null; dy = 0; }
  $effect(() => () => auto?.stop());
  function up() {
    auto?.stop();
    if (from == null) return;
    const f = from, s = slot;
    from = null; dy = 0;
    if (f !== s) onmove(f, s);
  }
  function shift(i: number): number {
    if (from == null) return 0;
    if (i === from) return dy;
    if (from < i && i <= slot) return -pitch;
    if (slot <= i && i < from) return pitch;
    return 0;
  }
</script>

<div class="dl" bind:this={list}>
  {#each items as it, i (key(it))}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="r" class:lift={from === i} data-drag-own style:height="{pitch}px" style:transform="translateY({shift(i)}px)"
      onpointerdown={(e) => down(e, i)} onpointermove={move} onpointerup={up} onpointercancel={cancel}>
      {@render row(it, i)}
    </div>
  {/each}
</div>

<style>
  .dl { display: flex; flex-direction: column; }
  .r { position: relative; flex: none; border-radius: 8px; cursor: grab; touch-action: none; transition: transform .15s var(--ease), background-color .12s; }
  .r:hover { background: rgba(255, 255, 255, .03); }
  .r.lift { z-index: 3; transition: none; cursor: grabbing; background: rgba(48, 48, 52, .98); }
</style>

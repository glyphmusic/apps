<script lang="ts">
  // One full-width cover of the full-bleed player carousel. Its left and
  // right edges fade out so neighbouring covers blend instead of meeting hard.
  import { untrack } from "svelte";
  import Cover, { cachedCover, cachedHighCover, rememberHighCover } from "../components/Cover.svelte";
  import { backend } from "../api/backend";
  import { getCoverZoom } from "./cover-palette.svelte";
  import type { Track } from "../api/types";

  let { track, width, height, off = 0 }: { track: Track; width: number; height: number; off?: number } = $props();

  let url = $state<string | null>(untrack(() => cachedCover(track)));
  $effect(() => {
    const tr = track;
    const hiCached = cachedHighCover(tr);
    if (hiCached) { url = hiCached; return; }
    const anyCached = cachedCover(tr);
    if (anyCached) url = anyCached;
    const b = backend();
    let alive = true;
    void (b.coverHigh ? b.coverHigh(tr).catch(() => null) : Promise.resolve(null))
      .then((hi) => hi ?? (anyCached ? null : b.cover(tr).catch(() => null)))
      .then((u) => {
        if (!alive || !u) return;
        if (u === url) { rememberHighCover(tr, u); return; }
        const im = new Image();
        im.decoding = "async";
        im.src = u;
        void im.decode().catch(() => {}).then(() => {
          if (!alive) return;
          rememberHighCover(tr, u);
          url = u;
        });
      })
      .catch(() => {});
    return () => { alive = false; };
  });

  const side = $derived(Math.max(width, height));
  const edge = $derived(width > 0 ? Math.min(1, Math.abs(off) / (width * 0.4)) : 0);
  const swiping = $derived(edge > 0.005);
</script>

<div class="hs" style:--e={edge}>
  <div class="mk" class:feathered={swiping}>
    <div class="crop" style:width="{side}px" style:height="{side}px" style:transform="scale({getCoverZoom(track)})">
      {#if url}
        <img class="no-fade" src={url} alt="" decoding="async" draggable="false" onerror={() => (url = null)} />
      {:else}
        <Cover {track} size={side} radius={0} />
      {/if}
    </div>
  </div>
  <!-- Edge strips blur and darken the sides only while swiping; idle slides pay no backdrop-filter cost. -->
  {#if swiping}
    <i class="ed l" aria-hidden="true"></i>
    <i class="ed r" aria-hidden="true"></i>
  {/if}
</div>

<style>
  .hs { position: relative; width: 100%; height: 100%; overflow: hidden; }
  .mk { width: 100%; height: 100%; display: grid; place-content: center; }
  .mk.feathered {
    -webkit-mask-image: linear-gradient(90deg, transparent 0, #000 calc(var(--e, 0) * 120px), #000 calc(100% - var(--e, 0) * 120px), transparent 100%);
    mask-image: linear-gradient(90deg, transparent 0, #000 calc(var(--e, 0) * 120px), #000 calc(100% - var(--e, 0) * 120px), transparent 100%);
  }
  img { width: 100%; height: 100%; object-fit: cover; object-position: center; display: block; }
  .ed {
    position: absolute; top: 0; bottom: 0; width: 90px; opacity: var(--e, 0); pointer-events: none;
    transition: opacity .2s linear;
    -webkit-backdrop-filter: blur(7px);
    backdrop-filter: blur(7px);
  }
  .ed.l {
    left: 0;
    background: linear-gradient(90deg, rgba(8, 8, 10, .15), rgba(8, 8, 10, 0));
    -webkit-mask-image: linear-gradient(90deg, #000 0%, #000 35%, transparent 100%);
    mask-image: linear-gradient(90deg, #000 0%, #000 35%, transparent 100%);
  }
  .ed.r {
    right: 0;
    background: linear-gradient(270deg, rgba(8, 8, 10, .15), rgba(8, 8, 10, 0));
    -webkit-mask-image: linear-gradient(270deg, #000 0%, #000 35%, transparent 100%);
    mask-image: linear-gradient(270deg, #000 0%, #000 35%, transparent 100%);
  }
</style>

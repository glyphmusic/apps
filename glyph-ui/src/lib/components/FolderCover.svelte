<script lang="ts">
  // Library folder picture: a card (radius like ListCover) holding one
  // picture per playlist (its own picture, else its first song's cover) for
  // the first four, in a 2x2 grid; empty cells stay faint. An empty folder
  // shows the folder icon. `open`: drop target hover.
  import Icon from "./Icon.svelte";
  import Cover from "./Cover.svelte";
  import { app } from "../state.svelte";
  import { cornerPx } from "../corners";
  import { asciiCoverSrc } from "../ascii-cover.svelte";
  import { themeColors } from "../theme";
  import { accentHueSat, drawTileField } from "../brand/mix-cover";
  let { id, size = 36, open = false }: { id: string; size?: number; open?: boolean } = $props();
  const r = $derived(Math.min(12, Math.max(6, size * 0.06)));
  const lists = $derived(app.folderPlaylists(id).slice(0, 4));
  const pad = $derived(Math.max(4, Math.round(size * 0.07)));
  const gap = $derived(Math.max(2, Math.round(size * 0.04)));
  const cell = $derived(Math.floor((size - pad * 2 - gap) / 2));
  const cr = $derived(Math.min(8, Math.max(2, cell * 0.08)));
  const isz = $derived(Math.min(72, Math.max(16, Math.round(size * 0.28 + 7))));
  const tone = $derived(accentHueSat(themeColors(app.config?.visuals.theme ?? "glyph").accent));
  function paintFolder(cv: HTMLCanvasElement, k: { s: number; hue: number; sat: number; seed: string; isz: number }) {
    drawTileField(cv, k.s, "folder", k.hue, k.sat, k.seed, k.isz);
    return { update: (n: typeof k) => drawTileField(cv, n.s, "folder", n.hue, n.sat, n.seed, n.isz) };
  }
</script>

<div class="fc" class:open style:width="{size}px" style:height="{size}px" style:border-radius={cornerPx(r)} style:--pad="{pad}px" style:--gap="{gap}px">
  {#if lists.length}
    <div class="grid">
      {#each [0, 1, 2, 3] as i (i)}
        {@const p = lists[i]}
        {#if p?.cover}
          <img src={asciiCoverSrc(p.cover, cell) ?? p.cover} alt="" decoding="async" style:width="{cell}px" style:height="{cell}px" style:border-radius={cornerPx(cr)} />
        {:else if p?.tracks[0]}
          <Cover track={p.tracks[0]} size={cell} radius={cr} />
        {:else}
          <span class="empty" style:width="{cell}px" style:height="{cell}px" style:border-radius={cornerPx(cr)}>
            {#if p && cell >= 32}<Icon name="list-music" size={Math.round(cell * 0.36)} color="rgba(255,255,255,.4)" />{/if}
          </span>
        {/if}
      {/each}
    </div>
  {:else}
    <canvas class="bg" use:paintFolder={{ s: size, hue: tone.hue, sat: open ? tone.sat : 0, seed: id, isz }} aria-hidden="true"></canvas>
    <span class="ic"><Icon name={open ? "folder-open" : "folder"} size={isz} color={open ? "var(--accent)" : "rgba(255,255,255,.6)"} /></span>
  {/if}
</div>

<style>
  .fc { position: relative; overflow: hidden; flex: none; display: grid; place-items: center; background: var(--card); transition: background-color .14s ease-out, transform .16s var(--ease); }
  .fc.open { background: color-mix(in srgb, var(--accent) 22%, var(--card)); transform: scale(1.03); }
  .fc .bg { position: absolute; inset: 0; width: 100%; height: 100%; }
  .fc .ic { position: relative; display: grid; place-items: center; }
  .grid { display: grid; grid-template-columns: auto auto; gap: var(--gap); padding: var(--pad); }
  .grid img { display: block; object-fit: cover; }
  .empty { display: grid; place-items: center; background: rgba(255, 255, 255, .04); }
</style>

<script lang="ts">
  // The small facts after the artist in a song row: "· E" (explicit, "?"
  // when unknown) and "· 5.1" (a real surround version, spatial.svelte.ts).
  // Nothing at all for a clean stereo song.
  import type { Rating, Track } from "../api/types";
  import { tip } from "../ui.svelte";
  import { t, tf } from "../i18n.svelte";
  import { spatialLabel, spatialOf } from "../spatial.svelte";
  import Icon from "./Icon.svelte";
  let { track, rating = "clean" }: { track: Track; rating?: Rating } = $props();
  const spatial = $derived(spatialOf(track));
  const surround = $derived(spatial && spatial.channels > 2 ? spatial : null);
  const eTip = $derived(t(rating === "explicit" ? "tip.explicit" : "tip.explicit_unknown"));
  const spTip = $derived(surround ? tf(surround.alternative ? "tip.spatial_alt" : "tip.spatial", { channels: surround.channels }) : "");
  // A tap on a badge explains it (touch screens have no hover) and does not
  // play the song or open the row.
  const keep = (e: Event) => e.stopPropagation();
</script>

{#if rating !== "clean" || surround}
  <span class="sb">
    <span class="dot">·</span>
    {#if rating !== "clean"}
      <button type="button" class="e" class:unk={rating === "unknown"} aria-label={eTip} use:tip={{ label: eTip, tap: true }} onclick={keep} oncontextmenu={keep}>{rating === "explicit" ? "E" : "?"}</button>
    {/if}
    {#if surround}
      <button type="button" class="sp" aria-label={spTip} use:tip={{ label: spTip, tap: true }} onclick={keep} oncontextmenu={keep}><Icon name="orbit" size={11} />{spatialLabel(surround.channels)}</button>
    {/if}
  </span>
{/if}

<style>
  .sb { flex: none; display: inline-flex; align-items: center; gap: 5px; animation: sb-in .3s ease; }
  @keyframes sb-in { from { opacity: 0; } }
  .dot { color: var(--faint); }
  /* Buttons only so a tap can explain them: they look like plain badges, with
     a bigger invisible hit area for fingers. */
  button { position: relative; border: 0; margin: 0; cursor: default; }
  .e { padding: 0; }
  button::before { content: ""; position: absolute; inset: -8px -4px; }
  .e { flex: none; width: 14px; height: 14px; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .4); color: rgba(0, 0, 0, .85); font: 700 calc(9px * var(--k))/14px var(--font); text-align: center; font-style: normal; }
  .e.unk { background: rgba(255, 255, 255, .12); color: rgba(255, 255, 255, .6); }
  .sp { flex: none; display: inline-flex; align-items: center; gap: 3px; height: 15px; padding: 0 5px; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .1); color: rgba(255, 255, 255, .8); font: 500 calc(10.5px * var(--k))/15px var(--font); font-style: normal; }
</style>

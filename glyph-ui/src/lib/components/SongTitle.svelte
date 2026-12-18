<script lang="ts">
  // widgets/indicators.rs song_title + explicit_badge: the "E" box (white
  // 22 %, black 85 % text) or "?" (unknown) in front of the title.
  import type { Snippet } from "svelte";
  // Spatial: an orbit icon when the song has a real 5.1 / 7.1 version
  // (spatial.svelte.ts); nothing for plain stereo songs.
  import type { Rating, Track } from "../api/types";
  import { tip } from "../ui.svelte";
  import { t, tf } from "../i18n.svelte";
  import { spatialOf } from "../spatial.svelte";
  import Icon from "./Icon.svelte";
  // `badges={false}`: a song row shows them after the artist instead (SongBadges).
  let { rating = "clean", track, badges = true, children, class: cls = "" }: { rating?: Rating; track?: Track | null; badges?: boolean; children: Snippet; class?: string } = $props();
  const spatial = $derived(badges ? spatialOf(track) : undefined);
</script>

<span class="st {cls}">
  {#if badges && rating !== "clean"}
    <i class="e" class:unk={rating === "unknown"} use:tip={t(rating === "explicit" ? "tip.explicit" : "tip.explicit_unknown")}>{rating === "explicit" ? "E" : "?"}</i>
  {/if}
  {#if spatial && spatial.channels > 2}
    <i class="sp" use:tip={tf(spatial.alternative ? "tip.spatial_alt" : "tip.spatial", { channels: spatial.channels })}><Icon name="orbit" size={13} /></i>
  {/if}
  <span class="trunc">{@render children()}</span>
</span>

<style>
  .st { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .e { flex: none; width: 15px; height: 15px; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .22); color: rgba(0, 0, 0, .85); font: 700 calc(9.5px * var(--k))/15px var(--font); text-align: center; font-style: normal; }
  .sp { flex: none; display: inline-flex; color: rgba(255, 255, 255, .6); animation: sp-in .3s ease; }
  @keyframes sp-in { from { opacity: 0; } }
  .e.unk { background: rgba(255, 255, 255, .12); color: rgba(255, 255, 255, .6); }
</style>

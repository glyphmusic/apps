<script lang="ts">
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { splitArtists, trackKey, type Track } from "../../api/types";
  import { isUnavailable } from "../../unavailable.svelte";
  import { audioSimilarity } from "../../audio-intelligence.svelte";
  import { useInsights } from "../taste/insights.svelte";
  import { buildShelves, rememberShelf } from "./shelves";
  import HomeSection from "./HomeSection.svelte";
  import HScroll from "./HScroll.svelte";
  import SongCard from "./SongCard.svelte";
  import { press } from "../../ui.svelte";

  let { recent, candidates, popular }: { recent: Track[]; candidates: Track[]; popular: Track[] } = $props();
  const stats = useInsights(false);
  const hidden = $derived(new Set((app.library.hidden_artists ?? []).map((a) => a.trim().toLowerCase())));
  const allowed = (track: Track) => app.allowed(track) && !app.isSnoozed(track) && !app.isDislikedTrack(track)
    && !isUnavailable(track) && !splitArtists(track.artist).some((a) => hidden.has(a.toLowerCase()));
  const shelves = $derived(buildShelves(stats.data, app.library.liked, recent, candidates,
    new Set(popular.map(trackKey)), allowed, audioSimilarity));
  let selection = $state("");
  const active = $derived(shelves.find((s) => s.key === selection) ?? shelves[0]);
  $effect(() => rememberShelf(active));
  function show() {
    if (active) app.openSection({ title: t(active.key), icon: "sparkles", tracks: active.tracks });
  }
</script>

{#if active}
  <HomeSection section="personalized" icon="sparkles" title={t(shelves.length > 1 ? "shelf.title" : active.key)} more={show}>
    {#if shelves.length > 1}
      <div class="choices">
        {#each shelves as shelf (shelf.key)}
          <button use:press aria-pressed={shelf === active} onclick={() => selection = shelf.key}>{t(shelf.key)}</button>
        {/each}
      </div>
    {/if}
    {#if active.detail}<span class="detail trunc">{active.detail}</span>{/if}
    {#key active.key}
      <HScroll>
        {#each active.tracks as track, i (trackKey(track))}
          <SongCard {track} onplay={() => app.play(active.tracks, i)} />
        {/each}
      </HScroll>
    {/key}
  </HomeSection>
{/if}

<style>
  .choices { display: flex; gap: 6px; overflow-x: auto; padding: 6px 0; scrollbar-width: thin; }
  button { flex: none; padding: 0 11px; height: 30px; border-radius: 8px; color: var(--dim); background: var(--hover);
    font-size: var(--sm); transition: transform .18s var(--ease), background .18s, color .18s; }
  button:hover { color: var(--text); background: var(--active); }
  button[aria-pressed=true] { color: #000; background: var(--text); }
  button:global(.pressing) { transform: scale(.96); }
  .detail { color: var(--dim); font-size: var(--sm); margin: 3px 0; }
</style>

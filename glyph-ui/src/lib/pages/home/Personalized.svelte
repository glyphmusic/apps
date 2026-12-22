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
  import { loadChoice, saveChoice } from "./choices";

  let { recent, candidates, popular }: { recent: Track[]; candidates: Track[]; popular: Track[] } = $props();
  const stats = useInsights(false);
  const hidden = $derived(new Set((app.library.hidden_artists ?? []).map((a) => a.trim().toLowerCase())));
  const allowed = (track: Track) => app.allowed(track) && !app.isSnoozed(track) && !app.isDislikedTrack(track)
    && !isUnavailable(track) && !splitArtists(track.artist).some((a) => hidden.has(a.toLowerCase()));
  const shelves = $derived(buildShelves(stats.data, app.library.liked, recent, candidates,
    new Set(popular.map(trackKey)), allowed, audioSimilarity, (track) => app.isLiked(track)));
  const icons: Record<string, string> = {
    "taste.period.night": "clock", "shelf.continue": "radio", "shelf.repeat": "repeat", "shelf.gems": "sparkles",
    "shelf.shift": "music-2", "shelf.outside": "globe", "shelf.rediscover": "history",
  };
  let selection = $state(loadChoice("picks"));
  const active = $derived(shelves.find((s) => s.key === selection) ?? shelves.find((s) => s.key === "shelf.repeat") ?? shelves[0]);
  $effect(() => rememberShelf(active));
  function show() {
    if (active) app.openSection({ title: t(active.key), icon: "sparkles", tracks: active.tracks });
  }
</script>

{#if active}
  <HomeSection section="personalized" icon="sparkles" title={t(shelves.length === 1 ? active.key : active.key === "taste.period.night" ? "shelf.for" : "shelf.title")}
    picker={shelves.length > 1 ? {
      value: active.key,
      options: shelves.map(({ key }) => ({ value: key, label: t(key), icon: icons[key] })),
      onpick: (key) => { selection = key; saveChoice("picks", key); },
    } : undefined} more={show}>
    {#if shelves.some(shelf => shelf.detail)}<span class="detail trunc">{active.detail ?? ""}</span>{/if}
    {#key active.key}
      <HScroll total={active.tracks.length}>
        {#snippet children(n)}
          {#each active.tracks.slice(0, n) as track, i (trackKey(track))}
            <SongCard {track} onplay={() => app.play(active.tracks, i)} />
          {/each}
        {/snippet}
      </HScroll>
    {/key}
  </HomeSection>
{/if}

<style>
  .detail { color: var(--dim); font-size: var(--sm); min-height: 1lh; margin: 3px 0; }
</style>

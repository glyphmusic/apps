<script lang="ts">
  import { artistLine, watchArtists } from "../../state/track-artists.svelte";
  import type { Snippet } from "svelte";
  import { app } from "../../state.svelte";
  import { backend } from "../../api/backend";
  import { fansOf, primaryArtist, type ChartTarget, type DiscoveredProfile, type Track } from "../../api/types";
  import { imageOf } from "../../collab.svelte";
  import { t, tf } from "../../i18n.svelte";
  import ArtistAvatar from "../../components/ArtistAvatar.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import ExpandableRows from "../../components/ExpandableRows.svelte";
  import Cover from "../../components/Cover.svelte";
  import Icon from "../../components/Icon.svelte";
  import Avatar from "../profile/Avatar.svelte";
  import HomeSection from "./HomeSection.svelte";
  import People from "./People.svelte";
  import { loadChoice, saveChoice } from "./choices";

  let { hot, played, liked, showArtists, showPeople, sections }: {
    hot: Track[]; played: Track[]; liked: Track[]; showArtists: boolean; showPeople: boolean;
    sections: Snippet<[Snippet, Snippet]>;
  } = $props();
  type Row = ChartTarget & { count?: number; track?: Track };
  const stats = $derived(app.home.chart_stats);
  const hidden = $derived(new Set((app.library.hidden_artists ?? []).map((s) => s.trim().toLowerCase())));
  const artists = $derived(showArtists ? (stats?.artists ?? [])
    .map(({ artist, count }) => ({ artist: primaryArtist(artist), count }))
    .filter((a) => !hidden.has(a.artist.toLowerCase())) : []);
  const options = $derived([
    { value: "hot", label: t("discover.hot"), icon: "flame", size: hot.length },
    { value: "artists", label: t("stats.top_artists"), icon: "chart-column", size: artists.length },
    { value: "played", label: t("discover.played"), icon: "headphones", size: played.length },
    { value: "liked", label: t("discover.loved"), icon: "heart", size: liked.length },
  ].filter((o) => o.size));
  let selection = $state(loadChoice("charts"));
  const mode = $derived(options.find((o) => o.value === selection)?.value ?? options[0]?.value);
  let expanded = $state(false);
  const tracks = $derived(mode === "hot" ? hot : mode === "liked" ? liked : played);
  const rows = $derived.by<Row[]>(() => {
    if (mode === "artists") return artists;
    const counts = mode === "hot" ? stats?.hot : mode === "liked" ? stats?.liked : stats?.played;
    return tracks.map((track) => ({
      artist: track.artist, title: track.title, track,
      count: counts?.find((c) => c.artist === track.artist && c.title === track.title)?.count,
    }));
  });
  const PREVIEW = 4;
  const LIMIT = 20;
  const count = $derived(Math.min(rows.length, LIMIT));
  // One request covers all chart previews. Only expanded lists need a different batch.
  const keyOf = ({ artist, title }: ChartTarget) => JSON.stringify([artist, title]);
  const waitingForCharts = $derived(!options.length && app.home.loading);
  const request = $derived.by(() => {
    const entries = expanded ? rows.slice(0, LIMIT)
      : [hot, artists, played, liked].flatMap<ChartTarget>((list) => list.slice(0, PREVIEW + 1));
    const unique = new Map(entries.map(({ artist, title }: ChartTarget) => [keyOf({ artist, title }), { artist, title }]));
    return JSON.stringify([...unique.values()]);
  });
  const online = $derived(showPeople && !!app.account && app.backendState.kind !== "offline");
  let discovery = $state.raw<{ targets: ChartTarget[]; profiles: DiscoveredProfile[] }>();
  let people = $state<People>();
  let revision = $state(0);
  const targets = $derived(discovery?.targets ?? []);
  const profiles = $derived(discovery?.profiles ?? []);

  // Keep the indices paired with the exact request that produced them. The parent
  // keys this component by viewer. Never persist these results in the home cache.
  $effect(() => {
    void app.pageRefresh;
    void revision;
    void app.discoveryRevision;
    if (!online || document.hidden) {
      discovery = undefined;
      return;
    }
    if (waitingForCharts) return;
    const batch: ChartTarget[] = JSON.parse(request);
    let active = true;
    backend().call<DiscoveredProfile[]>("profile_discover", { targets: batch })
      .then((hits) => {
        if (active) discovery = { targets: batch, profiles: Array.isArray(hits) ? hits : [] };
      })
      .catch(() => {
        // Older servers still support handle search. Discard any stale permissions.
        if (active) discovery = { targets: [], profiles: [] };
      });
    return () => { active = false; };
  });

  function select(key: string) {
    if (!options.some((o) => o.value === key && o.size > PREVIEW)) expanded = false;
    selection = key;
    saveChoice("charts", key);
  }
</script>

<svelte:document onvisibilitychange={() => revision++} />

{@render sections(chartSection, peopleSection)}

{#snippet chartSection()}
  {#if options.length || waitingForCharts}
    <div class="charts">
      <HomeSection section="community_played" title={options.length === 1 ? options[0].label : t("discover.charts")} icon="chart-column"
        loadingPicker={waitingForCharts} picker={options.length > 1 ? { value: mode, options, onpick: select } : undefined}>
        {#if waitingForCharts}
          <div class="period"><Skeleton w={96} h={16} id="chart-period" /></div>
          <div class="ranking" aria-hidden="true">
            {#each Array(PREVIEW + 1) as _, i}
              <div class="main">
                <span class="rank">{i + 1}</span>
                <Skeleton w={44} h={44} round id="chart-photo-{i}" />
                <Skeleton w={94 + i * 12} h={14} id="chart-name-{i}" />
              </div>
            {/each}
          </div>
        {:else}
          {#if stats}
            <div class="period">
              <span class:reserve={mode === "liked" || mode === "hot"} aria-hidden={mode === "liked" || mode === "hot"}>{t("admin.history")}</span>
              {#if hot.length}
                <span class:reserve={mode !== "hot"} aria-hidden={mode !== "hot"}>{t("discover.hot_period")}</span>
              {/if}
              {#if liked.length}
                <span class:reserve={mode !== "liked"} aria-hidden={mode !== "liked"}>{t("discover.saved")}</span>
              {/if}
            </div>
          {/if}
          {#key mode}
            <div class="ranking">
              <ExpandableRows {count} preview={PREVIEW} bind:expanded moreLabel={t("home.show_all")}>
                {#snippet row(i)}
                  {@const row = rows[i]}
                  {@const index = targets.findIndex((t) => keyOf(t) === keyOf(row))}
                  {@const fans = fansOf(profiles, index)}
                  <div class="row">
                    <button class="main" onclick={() => row.track ? app.play(tracks, i) : app.openArtistPage(row.artist)}>
                      <span class="rank">{i + 1}</span>
                      {#if row.track}
                        <Cover track={row.track} size={44} radius={7} />
                      {:else}
                        <ArtistAvatar name={row.artist} size={44} />
                      {/if}
                      <span class="text">
                        <span class="trunc">{row.title ?? row.artist}</span>
                        <span class="sub trunc" use:watchArtists={row.track}>
                          {row.track ? artistLine(row.track) : row.title ? row.artist : ""}
                          {#if row.count != null}
                            {row.title ? " · " : ""}{tf(mode === "hot" ? "np.listeners" : mode === "liked" ? "discover.saves" : "discover.plays", { n: row.count.toLocaleString() })}
                          {/if}
                        </span>
                      </span>
                    </button>
                    {#if online && fans.length}
                      <button class="fans" aria-label={tf("discover.fans", { name: row.title ?? row.artist })} onclick={() => people?.meet(index)}>
                        <span class="pile">
                          {#each fans.slice(0, 3) as fan (fan.handle)}
                            <Avatar src={imageOf(fan.handle, fan.avatar)} size={26} />
                          {/each}
                        </span>
                        <span class="meet">{t("discover.meet")}</span>
                        <Icon name="chevron-right" size={14} color="currentColor" />
                      </button>
                    {/if}
                  </div>
                {/snippet}
              </ExpandableRows>
            </div>
          {/key}
        {/if}
      </HomeSection>
    </div>
  {/if}
{/snippet}

{#snippet peopleSection()}
  {#if online}
    <People bind:this={people} {profiles} pending={!discovery} {targets} refresh={() => revision++} />
  {/if}
{/snippet}

<style>
  .charts { min-width: 0; }
  .period, .sub { font-size: var(--sm); color: var(--dim); }
  .period { display: grid; margin: 4px 0; min-height: 1.25em; }
  .period span { grid-area: 1 / 1; }
  .reserve { visibility: hidden; }
  .ranking { margin: 4px -8px 0; }
  .row, .main, button, .pile { display: flex; align-items: center; }
  .row { border-radius: 10px; transition: background .16s; }
  .row:hover { background: var(--hover); }
  .main { flex: 1; min-width: 0; gap: 12px; text-align: left; padding: 8px; }
  .rank { width: 18px; text-align: center; color: var(--dim); font-variant-numeric: tabular-nums; }
  .text { min-width: 0; display: grid; gap: 2px; font-size: var(--md); font-weight: 600; }
  .sub { font-weight: 500; }
  .fans { animation: fade-in .2s var(--ease) both; flex: none; gap: 7px; color: var(--dim); font-size: var(--sm); min-height: 44px; padding: 0 8px; }
  .fans:hover { color: var(--accent); }
  .pile :global(.av-wrap + .av-wrap) { margin-left: -7px; }
  :global(html.compact) .meet { display: none; }
  :global(html.compact) .main { gap: 8px; }
  :global(html.compact) .fans { gap: 3px; }
</style>

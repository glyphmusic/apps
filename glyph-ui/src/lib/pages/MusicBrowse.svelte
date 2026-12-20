<script lang="ts">
  import ArtistLinks from "../components/ArtistLinks.svelte";
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  import { useWideMusic } from "../glass/music";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { trackKey } from "../api/types";
  import { uniqBy } from "../fmt";
  import { isReleaseHidden } from "../notifications.svelte";
  import { songRadio, songRadioKey } from "./lists/actions";
  import SongRow from "../components/SongRow.svelte";
  import ReleaseCard from "./home/ReleaseCard.svelte";
  import SongCard from "./home/SongCard.svelte";
  import Cover from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";

  import { homeSections } from "./home/sections.svelte";
  let { home = false }: { home?: boolean } = $props();
  const wide = useWideMusic();
  const radio = $derived(!home && app.view === "radio");
  const releases = $derived(home && !homeSections.visible.includes("new_releases") ? [] : uniqBy(app.home.new_releases, r => r.id).filter(r => !isReleaseHidden(r)));
  const charts = $derived(uniqBy([...app.home.trending, ...(app.home.community_hot ?? [])].filter(tr => app.allowed(tr)), trackKey));
  const recs = $derived(app.config.ui.recommendations === false ? [] : uniqBy(app.home.recs.filter(tr => app.allowed(tr)), trackKey));
  const songs = $derived(home ? (homeSections.visible.includes("recs") ? recs : []) : charts.length ? charts : recs);
  // The Mac view opens with a single row of picks, then a compact song list.
  // The narrower showcase layout uses the whole cover grid.
  const picks = $derived(wide() ? (releases.length ? 0 : home ? 5 : 3) : songs.length);
  const shown = $derived(songs.slice(0, picks));
  const stations = $derived(uniqBy([
    ...(app.player.current ? [app.player.current] : []),
    ...app.library.recent.flatMap(r => r.kind === "song" ? [r.track] : []),
    ...app.library.liked, ...recs, ...charts,
  ].filter(tr => app.allowed(tr)), trackKey).slice(0, 24));
</script>

<div class="browse">
  {#if !app.compact && (wide() || radio)}
    <h1>{t(home ? "nav.home" : radio ? "nav.radio" : "nav.new")}</h1>
  {/if}
  {#if radio}
    <div class="stations">
      {#each stations as track (trackKey(track))}
        {@const key = songRadioKey(track)}
        {@const active = app.isRadioOn(key)}
        {@const loading = app.isRadioLoading(key)}
        <button class="station" class:active aria-busy={loading} disabled={loading}
          aria-label={[active ? t(app.playing ? "common.pause" : "common.play") : t("ctx.radio"), track.title, artistLine(track)].join(", ")}
          onclick={() => active ? app.togglePlay() : songRadio(track)}>
          <div class="art">
            <Cover {track} size={192} radius={14} />
            <span class="listen">
              {#if active || loading}
                <PlayGlyph {loading} playing={active && app.playing} size={20} button={40} color="white" />
              {:else}
                <Icon name="rg-wifi" size={23} />
              {/if}
            </span>
          </div>
          <strong class="trunc">{tf("queue.radio_from", { title: track.title })}</strong>
          <ArtistLinks track={track} class="artist" />
        </button>
      {/each}
    </div>
  {:else}
    {#if releases.length}
      <section>
        <h2>{t("home.new_releases")}</h2>
        <div class="grid">
          {#each releases as release (release.id)}<ReleaseCard {release} />{/each}
        </div>
      </section>
    {/if}
    {#if shown.length}
      <section>
        <h2>{t(!home && charts.length ? "home.trending" : "home.recs")}</h2>
        <div class="grid" class:featured={wide() && !home} class:picks={wide() && home}>
          {#each shown as track, i (trackKey(track))}
            <SongCard {track} onplay={() => app.play(songs, i)} />
          {/each}
        </div>
      </section>
    {/if}
    {#if songs.length > picks}
      <section>
        {#if !shown.length}<h2>{t(!home && charts.length ? "home.trending" : "home.recs")}</h2>{/if}
        <div class="songs">
          {#each songs.slice(picks, picks + 12) as track, i (trackKey(track))}
            <SongRow tracks={songs} index={picks + i} album={false} />
          {/each}
        </div>
        {#if songs.length > picks + 12}
          <div class="grid more">
            {#each songs.slice(picks + 12) as track, i (trackKey(track))}
              <SongCard {track} onplay={() => app.play(songs, picks + 12 + i)} />
            {/each}
          </div>
        {/if}
      </section>
    {/if}
  {/if}
  {#if !home && (radio ? !stations.length : !songs.length && !releases.length)}
    <p>{t(app.home.loading ? "common.loading" : "artist.empty")}</p>
    {#if !app.home.loading}<button class="search" onclick={() => app.navigate("search")}>{t("nav.search")}</button>{/if}
  {/if}
</div>

<style>
  .browse { container-type: inline-size; }
  .browse:empty { display: none; }
  h1, h2 { font-size: calc(24px * var(--k)); line-height: 1.15; font-weight: 650; margin: 0 0 14px; }
  :global(.musicWide) h1 { font-size: calc(34px * var(--k)); font-weight: 720; margin-bottom: 20px; }
  :global(.musicWide) h2 { font-size: calc(19px * var(--k)); margin-bottom: 12px; }
  .songs { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 0 24px; --song-inset: 0; --song-gap: 10px; }
  .songs :global([data-part="song-row"]) { border-top: 1px solid rgb(160 160 170 / .12); border-radius: 0; }
  .songs :global([data-part="song-index"]), .songs :global([data-part="song-duration"]) { display: none; }
  .more { margin-top: 22px; }
  section + section { margin-top: 24px; }
  .grid, .stations { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 14px 20px; }
  @container (width < 950px) { .grid, .stations { grid-template-columns: repeat(4, minmax(0, 1fr)); } }
  @container (width < 760px) { .grid, .stations { grid-template-columns: repeat(3, minmax(0, 1fr)); } }
  @container (width < 570px) { .grid, .stations { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  .grid.picks { grid-template-columns: repeat(5, minmax(0, 1fr)); }
  .grid.featured { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .grid.featured :global([data-part="card-art"]) { aspect-ratio: 1.5; order: 1; margin-top: 6px; }
  .grid > :global(.card), .station { min-width: 0; width: auto; padding: 0; }
  .grid :global(.card:hover) { background: transparent; }
  .grid :global([data-part="card-title"]) { padding-top: 5px; font-size: calc(14px * var(--k)); font-weight: 550; }
  .grid :global([data-part="card-subtitle"]) { font-size: calc(14px * var(--k)); }
  .grid :global(.k.mono) { display: none; }
  .grid :global([data-part="card-art"]), .art { position: relative; width: 100%; height: auto; aspect-ratio: 1; }
  .grid :global(.cv), .station :global(.cv) { width: 100% !important; height: 100% !important; border-radius: 14px !important; }
  .station { display: flex; flex-direction: column; border-radius: 14px; text-align: left; }
  .station:hover { background: var(--hover); }
  .station strong { margin-top: 7px; font-size: var(--md); font-weight: 600; }
  .station.active strong, .search { color: var(--accent); }
  .station .trunc { max-width: 100%; }
  .listen { position: absolute; bottom: 10px; right: 10px; display: grid; place-items: center; width: 40px; height: 40px; border-radius: 50%; color: white; background: rgb(12 12 14 / .82); }
  :global(.liquid-glass) .listen { backdrop-filter: var(--rg-filter); box-shadow: var(--rg-edge); }
</style>

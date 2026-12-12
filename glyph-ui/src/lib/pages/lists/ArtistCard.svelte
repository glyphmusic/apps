<script lang="ts">
  // lists/artist.rs similar_artist_card (also the library's followed-artist
  // tiles): w 184, p 8, radius 10, gap 4, hover white 5 %; round 168 px
  // picture (progressive low->high artist photo, else a known song's cover,
  // else user-round icon), name md medium + verified badge, "Artist" sm dim.
  import Icon from "../../components/Icon.svelte";
  import Cover from "../../components/Cover.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import ProgressiveImg from "../../components/ProgressiveImg.svelte";
  import ArtistName from "./ArtistName.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { artistTrack } from "./actions";
  import { primaryArtist } from "../../api/types";
  let { name, fluid = false }: { name: string; fluid?: boolean } = $props();
  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  const pair = $derived(app.artistPhotoPair(name));
  const hasPhoto = $derived(Boolean(pair.low || pair.medium || pair.high));
  const loading = $derived(!hasPhoto && app.artistPhotoLoading(name));
  const tr = $derived(hasPhoto || loading ? null : artistTrack(name));
  function menu(e: MouseEvent) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: null, artist: primaryArtist(name) });
  }
</script>

<button data-part="artist-card" class="ac" class:fluid onclick={() => app.openArtistPage(name)} oncontextmenu={menu}>
  {#if hasPhoto}<ProgressiveImg class="lac-ph" low={pair.low} medium={pair.medium} high={pair.high} {dataSaver} onerror={(u) => app.dropArtistPhoto(name, u)} />
  {:else if loading}<span class="none sk-wrap"><Skeleton w="100%" h="100%" radius={999} id="lac-{name.toLowerCase()}" /></span>
  {:else if tr}<Cover track={tr} size={168} round />
  {:else}<span class="none"><Icon name="user-round" size={48} color="rgba(255,255,255,.5)" /></span>{/if}
  <span data-part="card-title" class="nm"><ArtistName {name} /></span>
  <span data-part="card-subtitle" class="kd">{t("search.kind.artist")}</span>
</button>

<style>
  .ac { flex: none; width: 184px; padding: 8px; border-radius: 10px; display: flex; flex-direction: column; gap: 4px; transition: background-color .12s ease-out; }
  .ac:hover { background: rgba(255, 255, 255, .05); }
  .ac :global(.lac-ph), .none { width: 168px; height: 168px; border-radius: 50%; flex: none; }
  .ac :global(.lac-ph) { object-fit: cover; display: block; }
  .none { display: grid; place-items: center; background: var(--card); }
  .sk-wrap { overflow: hidden; }
  .nm { padding-top: 6px; font-size: var(--md); font-weight: 500; color: var(--text); min-width: 0; }
  .kd { font-size: var(--sm); color: var(--dim); }
  /* fluid: fills a grid cell (phones: two per row), the picture stays round. */
  .ac.fluid { width: auto; min-width: 0; }
  .ac.fluid :global(.lac-ph), .ac.fluid .none, .ac.fluid :global(.cv) { width: 100% !important; height: auto !important; aspect-ratio: 1; }
</style>

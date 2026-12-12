<script lang="ts">
  // views.rs recent_row (RecentItem::Artist): same card as a song, but the
  // picture is round (radius 88 of 176): the artist's photo (progressive
  // low->high, or low-only under Data Saver), else the cover of the song
  // played from the artist, else a user-round icon.
  import Cover from "../../components/Cover.svelte";
  import Icon from "../../components/Icon.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import ProgressiveImg from "../../components/ProgressiveImg.svelte";
  import ArtistName from "../lists/ArtistName.svelte";
  import CardPlay from "./CardPlay.svelte";
  import CardSave from "./CardSave.svelte";
  import { artistTrack } from "../lists/actions";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { primaryArtist, type Track } from "../../api/types";
  let { name, track = null }: { name: string; track?: Track | null } = $props();
  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  const pair = $derived(app.artistPhotoPair(name));
  const hasPhoto = $derived(Boolean(pair.low || pair.medium || pair.high));
  const loading = $derived(!hasPhoto && app.artistPhotoLoading(name));
  const fallbackTrack = $derived(hasPhoto || loading ? null : (track ?? artistTrack(name)));
  const here = $derived(!!app.player.current && app.queue.context === primaryArtist(name));
  function menu(e: MouseEvent) { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: null, artist: name }); }
</script>

<div data-part="artist-card" class="card" onclick={() => app.openArtistPage(name)} oncontextmenu={menu} onkeydown={(e) => e.key === "Enter" && app.openArtistPage(name)} role="button" tabindex="-1">
  <div data-part="card-art" class="art">
    {#if hasPhoto}
      <ProgressiveImg class="hac-pic" low={pair.low} medium={pair.medium} high={pair.high} {dataSaver} onerror={(u) => app.dropArtistPhoto(name, u)} />
    {:else if loading}
      <Skeleton w={176} h={176} radius={88} id="hac-{name.toLowerCase()}" />
    {:else if fallbackTrack}
      <Cover track={fallbackTrack} size={176} radius={88} />
    {:else}
      <div class="ph"><Icon name="user-round" size={56} color="rgba(255,255,255,.55)" /></div>
    {/if}
    <CardSave on={app.follows(name)} onclick={() => app.toggleFollow(name)} label={t(app.follows(name) ? "artist.unfollow" : "artist.follow")} icon="user-round" onIcon="check" />
    <CardPlay {here} onplay={() => app.playArtist(name)} />
  </div>
  <div data-part="card-title" class="t"><ArtistName {name} badge={14} /></div>
  <div data-part="card-subtitle" class="a">{t("search.kind.artist")}</div>
</div>

<style>
  .card { flex: none; width: 192px; padding: 8px; border-radius: 10px; display: flex; flex-direction: column; gap: 4px; cursor: pointer; transition: background-color .24s ease-out; }
  .card:hover { background: rgba(255, 255, 255, .05); transition-duration: .12s; }
  .card :global(.hac-pic), .ph { flex: none; width: 176px; height: 176px; border-radius: 50%; }
  .card :global(.hac-pic) { display: block; object-fit: cover; background: var(--card); }
  .art { position: relative; width: 176px; height: 176px; }
  .ph { background: var(--card); display: grid; place-items: center; }
  .t { padding-top: 4px; font-size: var(--md); font-weight: 500; min-width: 0; }
  .a { font-size: var(--sm); color: var(--dim); }
</style>

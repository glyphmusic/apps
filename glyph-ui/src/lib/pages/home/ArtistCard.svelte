<script lang="ts">
  // views.rs recent_row (RecentItem::Artist): same card as a song, but the
  // picture is round (radius 88 of 176): the artist's photo, else the cover
  // of the song played from the artist (until the photo is in), else the
  // card colour with a user-round icon 56, white 55 %. Name md medium,
  // "Artist" sm dim.
  import Cover from "../../components/Cover.svelte";
  import Icon from "../../components/Icon.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import ArtistName from "../lists/ArtistName.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import type { Track } from "../../api/types";
  let { name, track = null }: { name: string; track?: Track | null } = $props();
  const photo = $derived(app.artistPhoto(name));
  const loading = $derived(!photo && app.artistPhotoLoading(name));
  function menu(e: MouseEvent) { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: null, artist: name }); }
</script>

<div class="card" onclick={() => app.openArtistPage(name)} oncontextmenu={menu} onkeydown={(e) => e.key === "Enter" && app.openArtistPage(name)} role="button" tabindex="-1">
  {#if photo}
    <img class="pic" src={photo} alt="" draggable="false" onerror={() => app.dropArtistPhoto(name)} />
  {:else if loading}
    <Skeleton w={176} h={176} radius={88} id="hac-{name.toLowerCase()}" />
  {:else if track}
    <Cover {track} size={176} radius={88} />
  {:else}
    <div class="ph"><Icon name="user-round" size={56} color="rgba(255,255,255,.55)" /></div>
  {/if}
  <div class="t"><ArtistName {name} badge={14} /></div>
  <div class="a">{t("search.kind.artist")}</div>
</div>

<style>
  .card { flex: none; width: 192px; padding: 8px; border-radius: 10px; display: flex; flex-direction: column; gap: 4px; cursor: pointer; transition: background-color .24s ease-out; }
  .card:hover { background: rgba(255, 255, 255, .05); transition-duration: .12s; }
  .pic, .ph { flex: none; width: 176px; height: 176px; border-radius: 50%; }
  .pic { display: block; object-fit: cover; background: var(--card); }
  .ph { background: var(--card); display: grid; place-items: center; }
  .t { padding-top: 4px; font-size: var(--md); font-weight: 500; min-width: 0; }
  .a { font-size: var(--sm); color: var(--dim); }
</style>

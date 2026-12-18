<script lang="ts">
  import { rowEnter } from "../../ui.svelte";
  // views.rs cover_row_with / recent_row (song card): flex none, w 192,
  // p 8, radius 10, gap 4, hover white 5 %; cover 176 radius 8, title md
  // medium (pt 4, E badge), artist sm dim (link). Hidden explicit songs are
  // dimmed (opacity .4) and do not play. Right click = song menu.
  import ArtistHoverLink from "../../components/ArtistHoverLink.svelte";
  import Cover from "../../components/Cover.svelte";
  import SongTitle from "../../components/SongTitle.svelte";
  import SongBadges from "../../components/SongBadges.svelte";
  import CardPlay from "./CardPlay.svelte";
  import CardSave from "./CardSave.svelte";
  import { app } from "../../state.svelte";
  import { primaryArtist, rating, type ListKey, type Track } from "../../api/types";
  import { t } from "../../i18n.svelte";
  import { isUnavailable, checkUnavailable } from "../../unavailable.svelte";
  import { isElsewhere, checkLocalHere, elsewhereLabel } from "../../local-here.svelte";
  let { track, onplay, from = null }: { track: Track; onplay: () => void; from?: { list: ListKey; index: number } | null } = $props();
  // A local song whose file is on another device: never plays here.
  const elsewhere = $derived(isElsewhere(track));
  $effect(() => { checkLocalHere(track); });
  const blocked = $derived(!app.allowed(track) || elsewhere);
  const unavailable = $derived(!app.isDownloaded(track) && isUnavailable(track));
  $effect(() => { checkUnavailable(track); });
  function menu(e: MouseEvent) { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track, from }); }
  function artistMenu(e: MouseEvent) { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: null, artist: primaryArtist(track.artist) }); }
</script>

<div class="card" data-part="song-card" class:off={blocked || unavailable} class:menu={app.ctx?.track === track} title={elsewhere ? t("tip.local_elsewhere") : unavailable && !blocked ? t("tip.track_unavailable") : undefined} onclick={() => !elsewhere && onplay()} oncontextmenu={menu} onkeydown={(e) => rowEnter(e, () => !elsewhere && onplay())} role="button" tabindex="-1">
  <div class="art" data-part="card-art">
    <Cover {track} size={176} radius={8} />
    {#if !blocked}
      <CardSave on={app.isLiked(track)} onclick={() => app.toggleLike(track)} label={t(app.isLiked(track) ? "ctx.unlike" : "ctx.like")} />
      <CardPlay here={app.isCurrent(track)} {onplay} />
    {/if}
  </div>
  <div class="t" data-part="card-title"><SongTitle badges={false} rating={rating(track)} track={track}>{track.title}</SongTitle></div>
  <div class="a" data-part="card-subtitle">
    {#if elsewhere}<span class="trunc">{elsewhereLabel(track)}</span>{:else}<ArtistHoverLink name={track.artist} {track} trunc delay={300} oncontextmenu={artistMenu} />{/if}
    <SongBadges track={track} rating={rating(track)} />
  </div>
</div>

<style>
  .card { flex: none; width: 192px; padding: 8px; border-radius: var(--corner-md); display: flex; flex-direction: column; gap: 2px; cursor: pointer; transition: background-color .24s ease-out; }
  .card:hover, .card.menu { background: rgba(255, 255, 255, .05); transition-duration: .12s; }
  .card.off { opacity: .4; }
  .art { position: relative; width: 176px; height: 176px; }
  .t { padding-top: 3px; min-width: 0; font-size: var(--md); font-weight: 500; }
  .a { display: flex; align-items: center; gap: 5px; min-width: 0; font-size: var(--sm); color: var(--dim); }
</style>

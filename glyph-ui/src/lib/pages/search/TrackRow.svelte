<script lang="ts">
  import { menuPoint, rowEnter } from "../../ui.svelte";
  // widgets/track_row.rs track_row: quiet track row, gap 14, py 6, pl 6, pr 10,
  // radius 8, hover card colour. Cover 44 radius 6 → [bars] [E] title md
  // (playing: pink + semibold) over "artist · album" sm dim → kind chip
  // "Song" (search only) → [DZ] source badges → play next / add to queue /
  // copy link (visible on hover) → heart (pink) → duration mono sm faint
  // (44 px). Search results decode in (ASCII, 0.9 s). The selected row
  // (clicked last) has a flat white 10 % fill (no outline). Hidden explicit
  // songs are dimmed and do not play.
  import ArtistHoverLink from "../../components/ArtistHoverLink.svelte";
  import Icon from "../../components/Icon.svelte";
  import Cover from "../../components/Cover.svelte";
  import SongTitle from "../../components/SongTitle.svelte";
  import SongBadges from "../../components/SongBadges.svelte";
  import Badges from "../../components/Badges.svelte";
  import Chip from "../../components/Chip.svelte";
  import PlayingBars from "../../components/PlayingBars.svelte";
  import ToggleButton from "../../components/ToggleButton.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import Decode from "../../components/Decode.svelte";
  import { app } from "../../state.svelte";
  import { saveMenu } from "../lists/actions";
  import { t } from "../../i18n.svelte";
  import { fmtMs } from "../../fmt";
  import { primaryArtist, rating, trackKey, type ListKey, type Track } from "../../api/types";
  import { isUnavailable, checkUnavailable } from "../../unavailable.svelte";
  import { isElsewhere, checkLocalHere, elsewhereLabel, noArtist } from "../../local-here.svelte";
  let {
    tracks, index, kind = "section", from = null, context, lyric = null, chip,
  }: {
    tracks: Track[]; index: number; kind?: "search" | "section"; from?: ListKey | null; context?: string;
    lyric?: string | null; chip?: string;
  } = $props();
  const tr = $derived(tracks[index]);
  const key = $derived(trackKey(tr));
  const playing = $derived(app.isCurrent(tr));
  const liked = $derived(app.isLiked(tr));
  const blocked = $derived(!app.allowed(tr));
  // A local song whose file is on another device: never plays here.
  const elsewhere = $derived(isElsewhere(tr));
  $effect(() => { checkLocalHere(tr); });
  const unavailable = $derived(!app.isDownloaded(tr) && isUnavailable(tr));
  $effect(() => { checkUnavailable(tr); });
  const selId = $derived(lyric != null ? -(index + 1) : index);
  const selected = $derived(app.selectedRow === selId);
  const reveal = $derived(kind === "search" ? `search:${key}` : undefined);

  function play() {
    app.selectedRow = selId;
    if (blocked) return app.toastProblem(t("toast.explicit_blocked"));
    if (elsewhere) return app.toastProblem(t("local.elsewhere_play"));
    if (kind === "search") app.noteSearchPick(tr);
    app.play(tracks, index, context);
  }
  function menu(e: MouseEvent) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ ...menuPoint(e), track: tr, from: from ? { list: from, index } : null });
  }
  function artistMenu(e: MouseEvent) { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: null, artist: primaryArtist(tr.artist) }); }
  const stop = (f: () => void) => (e: MouseEvent) => { e.stopPropagation(); f(); };
</script>

<div data-part="song-row" class="row" class:lyrics={!!lyric} class:off={blocked || unavailable || elsewhere} class:sel={selected} class:menu={app.ctx?.track === tr} title={elsewhere ? t("tip.local_elsewhere") : unavailable && !blocked ? t("tip.track_unavailable") : undefined} data-nav-row={selId} onclick={play} oncontextmenu={menu} onkeydown={(e) => rowEnter(e, play)} role="row" tabindex="-1">
  <Cover track={tr} size={44} />
  <div data-part="song-meta" class="tx">
    <div data-part="song-title" class="tl" class:on={playing}>
      {#if playing}<PlayingBars size={13} />{/if}
      <SongTitle rating={rating(tr)} track={tr} badges={false}><Decode text={tr.title} key={reveal} /></SongTitle>
    </div>
    <div data-part="song-artist" class="ar">
      {#if app.compact && (chip || kind === "search")}
        <span class="kind-txt">{chip ?? t("search.kind.song")}</span>
        <span class="dot">·</span>
      {/if}
      {#if elsewhere}<span class="trunc">{elsewhereLabel(tr)}</span>{:else if !noArtist(tr.artist, tr)}<ArtistHoverLink name={tr.artist} track={tr} trunc delay={320} oncontextmenu={artistMenu}><Decode text={tr.artist} key={reveal} /></ArtistHoverLink>{/if}
      <SongBadges track={tr} rating={rating(tr)} />
      {#if tr.album && !app.compact}
        <span class="dot">·</span>
        <button data-part="song-album" class="link trunc al" onclick={stop(() => app.openAlbum(tr.album!, tr.artist, [], tr))}>{tr.album}</button>
      {/if}
    </div>
    {#if lyric}<div class="ly trunc">{"„"}{lyric}{"“"}</div>{/if}
  </div>
  {#if !app.compact}
    {#if chip || kind === "search"}<Chip kind="kind">{chip ?? t("search.kind.song")}</Chip>{/if}
    <Badges track={tr} />
    <div class="acts">
      <IconButton name="list-start" size={15} onclick={(e) => { e.stopPropagation(); app.queueAdd([tr], true); }} />
      <IconButton name="list-plus" size={15} onclick={(e) => { e.stopPropagation(); app.queueAdd([tr], false); }} />
      <IconButton name="link-2" size={15} onclick={(e) => { e.stopPropagation(); app.share({ track: tr }); }} />
    </div>
    <ToggleButton name="heart" size={15} on={liked} accent="var(--accent)" onclick={() => app.toggleLike(tr)} oncontextmenu={saveMenu(tr)} />
    <span data-part="song-duration" class="du mono">{fmtMs(tr.duration_ms)}</span>
  {:else}
    <div class="m-acts">
      <ToggleButton name="heart" size={18} on={liked} accent="var(--accent)" notip onclick={() => app.toggleLike(tr)} oncontextmenu={saveMenu(tr)} />
      <button class="mb more" type="button" aria-label={t("tip.ellipsis-vertical")} onclick={menu}>
        <Icon name="ellipsis-vertical" size={18} color="var(--dim)" />
      </button>
    </div>
  {/if}
</div>

<style>
  .row { position: relative; display: flex; align-items: center; gap: 14px; padding: 6px 10px 6px 6px; border-radius: var(--corner-control); cursor: pointer; transition: background-color .24s ease-out; }
  .row.lyrics { padding: 8px 10px 8px 6px; }
  .row:hover, .row.menu { background: var(--card); transition-duration: .12s; }
  .row.sel { background: rgba(255, 255, 255, .1); }
  .row.off { opacity: .4; }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .tl { display: flex; align-items: center; gap: 6px; min-width: 0; font-size: var(--md); color: var(--text); }
  .tl.on { color: var(--accent); font-weight: 600; }
  .ar { display: flex; min-width: 0; font-size: var(--sm); color: var(--dim); }
  .ly { margin-top: 2px; font-size: var(--xs); font-style: italic; color: var(--faint); min-width: 0; }
  .dot { flex: none; white-space: pre; }
  .dot::before, .dot::after { content: " "; }
  .link { min-width: 0; max-width: 100%; }
  .al { flex: 0 1 auto; }
  .link:hover { color: var(--text); text-decoration: underline; }
  .acts { flex: none; display: flex; gap: 2px; opacity: 0; transition: opacity .12s ease-out; }
  .row:hover .acts, .row.menu .acts, .acts:focus-within { opacity: 1; }
  .kind-txt { flex: none; }
  .m-acts { flex: none; display: flex; align-items: center; gap: 2px; }
  .mb { flex: none; width: 38px; height: 38px; display: grid; place-items: center; border-radius: var(--corner-control); }
  .mb:active { background: rgba(255, 255, 255, .08); }
  :global(html.compact) .row { gap: 12px; padding: 6px 4px; }
  .du { flex: none; width: 44px; font-size: var(--sm); color: var(--faint); }
</style>

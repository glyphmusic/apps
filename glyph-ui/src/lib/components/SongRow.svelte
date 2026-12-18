<script lang="ts" module>
  import { backend as getBackend } from "../api/backend";
  import { trackKey as keyOfTrack, type Track as TrackItem } from "../api/types";
  import { netDown as offlineNow } from "../net.svelte";

  // Songs without an album look it up once they show (one or two at a time).
  // The core remembers every answer on disk (album_names.rs), so the next
  // time the album is there at once; a found album is put on the row right
  // away instead of waiting for the library event.
  const attemptedAlbums = new Set<string>();
  const albumQueue: { track: TrackItem; signal: AbortSignal }[] = [];
  const ALBUM_WORKERS = 2;
  let albumBusy = 0;

  function scheduleAlbumBackfill(track: TrackItem, signal: AbortSignal) {
    if (track.album?.trim() || !track.title?.trim() || !track.artist?.trim()) return;
    const k = keyOfTrack(track);
    if (attemptedAlbums.has(k)) return;
    if (albumQueue.some((x) => keyOfTrack(x.track) === k)) return;
    albumQueue.push({ track, signal });
    while (albumBusy < ALBUM_WORKERS && albumBusy < albumQueue.length) void drainAlbumQueue();
  }

  async function drainAlbumQueue() {
    albumBusy++;
    try {
      while (albumQueue.length > 0) {
        const next = albumQueue.shift()!;
        if (next.signal.aborted) continue;
        const k = keyOfTrack(next.track);
        if (attemptedAlbums.has(k) || next.track.album?.trim()) continue;
        // Offline: asked again once the row shows with a connection.
        if (offlineNow()) continue;
        attemptedAlbums.add(k);
        if (attemptedAlbums.size > 4000) attemptedAlbums.clear();
        try {
          const album = await getBackend().call<string | null>("track_album", { track: next.track });
          if (album?.trim() && !next.track.album?.trim()) next.track.album = album.trim();
        } catch {
          /* transient/offline ignored */
        }
        if (albumQueue.length > 0) {
          await new Promise((r) => setTimeout(r, 60));
        }
      }
    } finally {
      albumBusy--;
    }
  }
</script>

<script lang="ts">
  // lists/rows.rs song_row: h 56, px 10, gap 14, radius 8, hover white 5 %.
  // Number (playing bars while it plays; a play icon on hover) → cover 40
  // → title / artist (download badge) → album 200 (only when the row is at
  // least 700 px wide) → heart (on hover unless liked) → duration 40 → ⋮.
  // Click plays the list from this row; right click / ⋮ opens the menu.
  import ArtistHoverLink from "./ArtistHoverLink.svelte";
  import Icon from "./Icon.svelte";
  import Cover from "./Cover.svelte";
  import SongTitle from "./SongTitle.svelte";
  import SongBadges from "./SongBadges.svelte";
  import DownloadCorner from "./DownloadCorner.svelte";
  import ToggleButton from "./ToggleButton.svelte";
  import PlayingBars from "./PlayingBars.svelte";
  import DownloadBadge from "./DownloadBadge.svelte";
  import SongDeco from "./SongDeco.svelte";
  import { decoOf, reportShown } from "../plugin-songs.svelte";
  import { app } from "../state.svelte";
  import { rowLocated } from "../state/list-nav.svelte";
  import { saveMenu } from "../pages/lists/actions";
  import { fmtMs } from "../fmt";
  import { rating, trackKey, type ListKey, type Track } from "../api/types";
  import { menuPoint, rowEnter, tip } from "../ui.svelte";
  import { t, tf } from "../i18n.svelte";
  import { backend } from "../api/backend";
  import { net, netDown, checkOffline } from "../net.svelte";
  import { isUnavailable, checkUnavailable } from "../unavailable.svelte";
  import { isElsewhere, checkLocalHere, elsewhereLabel } from "../local-here.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { avatarOf } from "../collab.svelte";
  import type { Person } from "../api/types";
  let {
    tracks, index, fromIndex, from = null, album = true, context, selected = false, draggable = false, ondragstart, number, picking = false, picked = false, onpick, lifted = false,
    by = undefined,
  }: {
    tracks: Track[]; index: number; fromIndex?: number; from?: ListKey | null; album?: boolean; context?: string; selected?: boolean;
    draggable?: boolean; ondragstart?: (e: PointerEvent) => void; number?: number;
    /** Select mode: a click picks the row instead of playing it. */
    picking?: boolean; picked?: boolean; onpick?: (e: MouseEvent) => void;
    /** Lifted drag preview: flat lighter surface, grip handle in place of the number. */
    lifted?: boolean;
    /** A playlist made together: who added the song (`undefined` = no column). */
    by?: Person | null;
  } = $props();
  const tr = $derived(tracks[index]);
  // What plugins put on this song (badge, tag, own texts, HTML).
  const deco = $derived(lifted ? null : decoOf(tr));
  $effect(() => { if (!lifted) reportShown(tr); });
  const playing = $derived(app.isCurrent(tr));
  const liked = $derived(app.isLiked(tr));
  const key = $derived(trackKey(tr));
  const located = $derived(!lifted && rowLocated(key, from, index));
  // No internet: only songs saved on the device (or still in the play cache) can play.
  const saved = $derived(app.isDownloaded(tr) || net.keys.has(key));
  const unreachable = $derived(netDown() && !saved);
  $effect(() => { if (netDown() && !app.isDownloaded(tr)) checkOffline(tr); });
  $effect(() => { if (!lifted && !netDown()) checkUnavailable(tr); });
  const unavailable = $derived(!saved && isUnavailable(tr));
  // A local song whose file is on another device: never plays here.
  const elsewhere = $derived(!lifted && isElsewhere(tr));
  $effect(() => { if (!lifted) checkLocalHere(tr); });
  const blocked = $derived(!app.allowed(tr) || unreachable || elsewhere);
  const dimmed = $derived(blocked || unavailable);
  const dl = $derived(app.isDownloaded(tr) ? "done" : key in app.downloading ? "busy" : "none");
  // ui/lists/rows.rs download_tip_one: the phase and, while bytes flow, how far it is.
  const dlTip = $derived.by(() => {
    if (dl === "done") return t("tip.dl_song_done");
    const p = app.downloading[key];
    const status = p == null ? t("tip.dl_song_prepare") : p >= 0.995 ? t("tip.dl_song_finish") : tf("tip.dl_song_busy", { pct: Math.round(p * 100) });
    return `${status} · ${t("ctx.cancel_download")}`;
  });
  // ui/ytdlp.rs prefetch_on_hover: after a short rest on a row the song is looked up, so a click plays at once.
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;
  function hoverIn() {
    if (lifted || blocked || unavailable || playing || netDown() || app.platform === "android" || app.platform === "ios") return;
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => { void backend().call("prefetch_hover", { track: tr }); }, 250);
  }
  function hoverOut() { clearTimeout(hoverTimer); }
  $effect(() => {
    if (lifted || !album || tr.album?.trim() || netDown()) return;
    const ac = new AbortController();
    const timer = setTimeout(() => scheduleAlbumBackfill(tr, ac.signal), 120);
    return () => { clearTimeout(timer); ac.abort(); };
  });
  function play(e?: MouseEvent) {
    if (picking) {
      if (onpick && e) onpick(e);
      else app.togglePicked(tr);
      return;
    }
    app.selectedRow = index;
    if (!blocked) app.play(tracks, index, context);
  }
  function menu(e: MouseEvent) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ ...menuPoint(e), track: tr, from: from ? { list: from, index: fromIndex ?? index } : null });
  }
</script>

<div data-part="song-row" data-current={playing} data-selected={picking ? picked : selected} class="row {deco?.class ?? ''}" class:gone={deco?.hide && !picking} class:deco-row={!!deco?.html?.row} class:lifted class:located class:off={(dimmed || deco?.dim) && !picking} style:--deco-tint={deco?.tint} class:sel={selected && !picking && !lifted} class:picking class:picked class:menu={!lifted && app.ctx?.track === tr} title={elsewhere ? t("tip.local_elsewhere") : unavailable && !blocked ? t("tip.track_unavailable") : undefined} data-nav-row={index} onclick={play} oncontextmenu={menu}
  onpointerenter={hoverIn} onpointerleave={hoverOut}
  onpointerdown={(e) => draggable && !picking && e.button === 0 && ondragstart?.(e)} onkeydown={(e) => rowEnter(e, play)} role="row" tabindex="-1" aria-selected={picking ? picked : undefined}>
  <span data-part="song-index" class="num">
    {#if lifted}
      <span class="grip"><Icon name="grip-vertical" size={14} color="var(--text)" /></span>
    {:else if picking}
      <span class="ck"><Icon name={picked ? "circle-check" : "circle"} size={18} color={picked ? "var(--accent)" : "var(--faint)"} /></span>
    {:else}
      <span class="n">{#if playing}<PlayingBars size={14} />{:else}<span class="mono">{number ?? index + 1}</span>{/if}</span>
      <span class="p"><Icon name="play" size={13} color="var(--text)" /></span>
    {/if}
  </span>
  <span data-part="song-cover" class="cvw">
    <Cover track={tr} size={40} />
    {#if dl === "done"}<DownloadCorner label={dlTip} />{/if}
    {#if deco}<SongDeco {deco} part="cover" />{/if}
  </span>
  <span data-part="song-meta" class="tx">
    <span data-part="song-title" class="tl" class:on={playing}><SongTitle rating={rating(tr)} track={tr} badges={false}>{deco?.title ?? tr.title}</SongTitle>{#if deco}<SongDeco {deco} part="title" />{/if}</span>
    <span data-part="song-artist" class="ar">
      {#if dl === "busy"}
        <button
          type="button"
          class="dl dl-cancel"
          use:tip={dlTip}
          aria-label={t("ctx.cancel_download")}
          onpointerdown={(e) => e.stopPropagation()}
          onclick={(e) => { e.stopPropagation(); app.cancelDownloads([tr]); }}
        >
          <DownloadBadge state="busy" progress={app.downloading[key] ?? null} size={14} cancellable />
        </button>
      {/if}
      {#if elsewhere}<span class="trunc">{elsewhereLabel(tr)}</span>{:else if deco?.subtitle}<span class="trunc">{deco.subtitle}</span>{:else}<ArtistHoverLink name={tr.artist} track={tr} trunc delay={320} preview={!lifted} />{/if}
      <SongBadges track={tr} rating={rating(tr)} />
    </span>
  </span>
  {#if album}
    <span data-part="song-album" class="al trunc">{#if tr.album}<button class="link trunc" onclick={(e) => { e.stopPropagation(); app.openAlbum(tr.album!, tr.artist, [], tr); }}>{tr.album}</button>{/if}</span>
  {/if}
  {#if by !== undefined}
    <span class="by" use:tip={by ? tf("collab.added_by", { who: `@${by.handle}` }) : undefined}>{#if by}<Avatar src={avatarOf(by)} size={22} flat />{/if}</span>
  {/if}
  <span data-part="song-like" class="like" class:keep={liked}><ToggleButton name="heart" size={15} on={liked} accent="var(--accent)" onclick={() => app.toggleLike(tr)} oncontextmenu={saveMenu(tr)} /></span>
  {#if deco?.html?.row}<SongDeco {deco} part="row" />{/if}
  <span data-part="song-duration" class="du mono">{fmtMs(app.songDurationMs(tr))}</span>
  <button data-part="song-more" class="more" aria-label={t("tip.ellipsis-vertical")} onclick={menu}><Icon name="ellipsis-vertical" size={16} color="var(--dim)" /></button>
</div>

<style>
  .row { container-type: inline-size; display: flex; align-items: center; gap: var(--song-gap, 14px); height: 56px; padding: 0 var(--song-inset, 10px); border-radius: var(--corner-control); cursor: pointer; transition: background-color .12s ease-out; min-width: 0; }
  .row:not(.lifted):hover, .row.menu { background: rgba(255, 255, 255, .05); transition-duration: .12s; }
  .row:not(:hover) { transition-duration: .24s; }
  .row.lifted { background: hsl(0 0% 18%); cursor: grabbing; }
  .row.sel { background: rgba(255, 255, 255, .1); }
  .row.off { opacity: .4; }
  .row.gone { display: none; }
  /* A plugin's row HTML takes its room from the title, not the album column. */
  .row.deco-row .al { flex-shrink: 0; }
  .row[style*="--deco-tint"] { box-shadow: inset 2px 0 0 var(--deco-tint); }
  .cvw { position: relative; flex: none; display: flex; border-radius: var(--corner-control); }
  .row.picked { background: color-mix(in srgb, var(--accent) 12%, transparent); }
  :global(.reduce-motion) .row.located { background: color-mix(in srgb, var(--accent) 18%, transparent); }
  .row.located { animation: row-locate 1.15s var(--ease); }
  @keyframes row-locate {
    0% { background: color-mix(in srgb, var(--accent) 26%, transparent); }
    35% { background: color-mix(in srgb, var(--accent) 18%, transparent); }
    100% { background: transparent; }
  }
  .ck, .grip { position: absolute; inset: 0; display: grid; place-items: center; }
  .num { position: relative; flex: none; width: 26px; height: 20px; }
  .n, .p { position: absolute; inset: 0; display: grid; place-items: center; transition: opacity .12s; }
  .n .mono { font-size: var(--sm); color: var(--faint); }
  .p { opacity: 0; }
  .row:hover .n { opacity: 0; }
  .row:hover .p { opacity: 1; }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .tl { display: flex; align-items: center; gap: 6px; font-size: var(--md); color: var(--text); min-width: 0; }
  .tl.on { color: var(--accent); font-weight: 600; }
  .ar { display: flex; align-items: center; gap: 6px; min-width: 0; font-size: var(--sm); color: var(--dim); }
  .dl { flex: none; width: 16px; height: 16px; display: grid; place-items: center; }
  .dl-cancel { width: 18px; height: 18px; margin: -1px; border-radius: var(--corner-sm); cursor: pointer; transition: background-color .12s ease-out; }
  .dl-cancel:hover { background: rgba(255, 255, 255, .14); }
  .dl-cancel:active { background: rgba(255, 255, 255, .22); }
  .link { min-width: 0; max-width: 100%; }
  .link:hover { color: var(--text); text-decoration: underline; }
  .al { flex: 0 1 200px; width: 200px; min-width: 0; display: flex; font-size: var(--sm); color: var(--faint); }
  @container (max-width: 699px) { .al { display: none; } }
  .by { flex: none; width: 22px; display: inline-flex; }
  .like { flex: none; opacity: 0; transition: opacity .12s; }
  .like.keep, .row:hover .like, .like:focus-within { opacity: 1; }
  .du { flex: none; width: 40px; font-size: var(--sm); color: var(--faint); }
  .more { flex: none; width: 28px; height: 28px; display: grid; place-items: center; border-radius: var(--corner-control); }
  .more:hover { background: rgba(255, 255, 255, .08); }
  @container (max-width: 360px) { .num { width: 20px; } .du { display: none; } }
</style>

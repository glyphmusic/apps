<script lang="ts">
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  // compact.rs song_row: h 56, gap 12, cover 48 (radius 4), title 15 (accent
  // while it plays), artist 12.5 dim with a downloaded mark; a pink heart
  // when liked; ⋮ 44 px. Swipe right adds it to the queue.
  import { fade, scale } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import Cover from "../components/Cover.svelte";
  import SongTitle from "../components/SongTitle.svelte";
  import SongBadges from "../components/SongBadges.svelte";
  import DownloadCorner from "../components/DownloadCorner.svelte";
  import DownloadBadge from "../components/DownloadBadge.svelte";
  import SongDeco from "../components/SongDeco.svelte";
  import { decoOf, reportShown } from "../plugin-songs.svelte";
  import { app } from "../state.svelte";
  import { rowLocated } from "../state/list-nav.svelte";
  import { saveMenu } from "../pages/lists/actions";
  import { haptic, holdMenu } from "../ui.svelte";
  import { rating, trackKey, type ListKey, type Track } from "../api/types";
  import { t } from "../i18n.svelte";
  import { drag, SWIPE_ACT } from "./cstate.svelte";
  import { isUnavailable, checkUnavailable } from "../unavailable.svelte";
  import { isElsewhere, checkLocalHere, elsewhereLabel, noArtist } from "../local-here.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { avatarOf } from "../collab.svelte";
  import type { Person } from "../api/types";
  let { tracks, index, from = null, context, number, by = null }: {
    tracks: Track[]; index: number; from?: ListKey | null; context?: string; number?: number;
    /** A playlist made together: who added the song. */
    by?: Person | null;
  } = $props();
  const tr = $derived(tracks[index]);
  const key = $derived(trackKey(tr));
  // What plugins put on this song (badge, tag, own texts, HTML).
  const deco = $derived(decoOf(tr));
  $effect(() => { reportShown(tr); });
  const dlBusy = $derived(key in app.downloading && !app.isDownloaded(tr));
  const now = $derived(app.isCurrent(tr));
  const located = $derived(rowLocated(key, from, index));
  const unavailable = $derived(!app.isDownloaded(tr) && isUnavailable(tr));
  $effect(() => { checkUnavailable(tr); });
  // A local song whose file is on another device: never plays here.
  const elsewhere = $derived(isElsewhere(tr));
  $effect(() => { checkLocalHere(tr); });
  // Select mode of this list: a tap picks the row (check over the cover).
  const picking = $derived(!!from && app.isPicking(from));
  const picked = $derived(picking && app.isPicked(tr));
  function tap() {
    if (picking) { app.togglePicked(tr); return; }
    if (app.allowed(tr) && !elsewhere) app.play(tracks, index, context);
  }
  let sx = $state(0);
  const armed = $derived(sx >= SWIPE_ACT);
  // A tick when the swipe passes the point where letting go adds the song.
  let wasArmed = false;
  $effect(() => { if (armed && !wasArmed) haptic("tick"); wasArmed = armed; });
  function dampSwipe(dx: number): number {
    if (dx <= 0) return 0;
    if (dx <= SWIPE_ACT) return dx;
    return Math.min(124, SWIPE_ACT + (dx - SWIPE_ACT) * 0.35);
  }
  function menu(e: MouseEvent) { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: tr, from: from ? { list: from, index } : null }); }
</script>

<div class="wrap" class:swiping-wrap={sx > 0}>
  {#if sx > 0}
    <div class="under" class:armed out:fade|local={{ duration: 180 }} style:opacity={Math.min(1, sx / 22)}>
      <span class="u-ic" class:pop={armed}><Icon name="list-plus" size={21} color={armed ? "#0d0d0d" : "var(--accent)"} /></span>
    </div>
  {/if}
  <div data-part="song-row" class="row {deco?.class ?? ''}" class:gone={deco?.hide && !picking} style:--deco-tint={deco?.tint} class:located class:off={(!app.allowed(tr) || unavailable || elsewhere || deco?.dim) && !picking} class:picked class:swiping={sx > 0} style:transform={sx ? `translateX(${sx}px)` : undefined} class:settle={sx === 0}
    onclick={tap} oncontextmenu={(e) => (picking ? e.preventDefault() : menu(e))} onkeydown={() => {}} role="row" tabindex="-1" aria-selected={picking ? picked : undefined}
    use:drag={{ axis: "x", move: (dx) => (sx = picking ? 0 : dampSwipe(dx)), end: (dx, _dy, vx) => { if (!picking && (dx >= SWIPE_ACT || (vx > 0.5 && dx > 28))) { haptic("confirm"); app.queueAdd([tr], false); } sx = 0; } }}>
    {#if number !== undefined}<span data-part="song-index" class="num mono">{number}</span>{/if}
    <span data-part="song-cover" class="cvw">
      <Cover track={tr} size={48} radius={4} />
      {#if app.isDownloaded(tr) && !picking}<DownloadCorner radius={4} />{/if}
      {#if deco && !picking}<SongDeco {deco} part="cover" />{/if}
      {#if picking}<span class="ck" class:on={picked} in:scale|local={{ duration: 150, start: 0.7 }}><Icon name={picked ? "check" : "circle"} size={picked ? 20 : 22} color={picked ? "#000" : "rgba(255,255,255,.9)"} /></span>{/if}
    </span>
    <span data-part="song-meta" class="tx">
      <span data-part="song-title" class="t" class:on={now}><SongTitle rating={rating(tr)} track={tr} badges={false}>{deco?.title ?? tr.title}</SongTitle>{#if deco}<SongDeco {deco} part="title" />{/if}</span>
      <span data-part="song-artist" class="a" use:watchArtists={tr}>
        {#if by}<span class="by" aria-label={`@${by.handle}`}><Avatar src={avatarOf(by)} size={16} flat /></span>{/if}
        <span class="trunc">{elsewhere ? elsewhereLabel(tr) : deco?.subtitle ?? (noArtist(tr.artist, tr) ? "" : artistLine(tr))}</span>
        <SongBadges track={tr} rating={rating(tr)} />
      </span>
    </span>
    {#if deco?.html?.row && !picking}<SongDeco {deco} part="row" />{/if}
    {#if dlBusy && !picking}
      <button type="button" class="b" aria-label={t("ctx.cancel_download")} onpointerdown={(e) => e.stopPropagation()} onclick={(e) => { e.stopPropagation(); app.cancelDownloads([tr]); }}>
        <DownloadBadge state="busy" progress={app.downloading[key] ?? null} size={18} arrow="x" />
      </button>
    {/if}
    {#if app.isLiked(tr) && !picking}
      <button class="b" aria-label={t("tip.heart")} onpointerdown={(e) => e.stopPropagation()} onclick={(e) => { e.stopPropagation(); app.toggleLike(tr); }} oncontextmenu={saveMenu(tr)} use:holdMenu={saveMenu(tr)}><Icon name="heart-fill" size={18} color="var(--accent)" /></button>
    {/if}
    {#if !picking}<button class="b more" aria-label={t("tip.ellipsis-vertical")} onpointerdown={(e) => e.stopPropagation()} onclick={menu}><Icon name="ellipsis-vertical" size={18} color="var(--dim)" /></button>{/if}
  </div>
</div>

<style>
  .wrap { position: relative; margin: 0 calc(var(--row-bleed, 8px) * -1); border-radius: 10px; }
  .wrap.swiping-wrap { overflow: hidden; }
  .under {
    position: absolute;
    inset: 0;
    border-radius: 10px;
    padding: 0 16px;
    display: flex;
    align-items: center;
    gap: 8px;
    background: color-mix(in srgb, var(--accent) 16%, #141416);
    color: var(--accent);
    pointer-events: none;
    transition: background-color .16s ease-out, color .16s ease-out;
  }
  .under.armed { background: var(--accent); color: #0d0d0d; }
  .u-ic { width: 38px; height: 38px; border-radius: 8px; display: grid; place-items: center; transition: transform .18s var(--ease); }
  .u-ic.pop { transform: scale(1.18); }
  .row { position: relative; height: 56px; padding: 0 8px; display: flex; align-items: center; gap: 12px; touch-action: pan-y; background: transparent; border-radius: 10px; transition: background-color .12s var(--ease), transform .16s var(--ease); }
  .row.swiping { transition: background-color .12s ease-out; background: #141416; }
  .row.settle { transition: transform .22s var(--ease); }
  .row:active:not(:has(.b:active)) { background: rgba(255, 255, 255, .05); transform: scale(.982); }
  .row.off { opacity: .4; }
  .row.gone { display: none; }
  .row[style*="--deco-tint"] { box-shadow: inset 2px 0 0 var(--deco-tint); }
  .row.picked { background: color-mix(in srgb, var(--accent) 14%, transparent); }
  :global(.reduce-motion) .row.located { background: color-mix(in srgb, var(--accent) 18%, transparent); }
  .row.located { animation: phone-row-locate 1.15s var(--ease); }
  @keyframes phone-row-locate {
    0% { background: color-mix(in srgb, var(--accent) 28%, transparent); }
    35% { background: color-mix(in srgb, var(--accent) 18%, transparent); }
    100% { background: transparent; }
  }
  .cvw { position: relative; flex: none; display: block; border-radius: 4px; }
  .ck { position: absolute; inset: 0; display: grid; place-items: center; border-radius: 4px; background: rgba(0, 0, 0, .45); }
  .ck.on { background: color-mix(in srgb, var(--accent) 88%, transparent); }
  .num { flex: none; width: 20px; text-align: center; font-size: calc(13px * var(--k)); color: var(--dim); }
  .by { flex: none; display: inline-flex; }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .t { display: flex; align-items: center; gap: 6px; font-size: calc(15px * var(--k)); color: var(--text); min-width: 0; }
  .t.on { color: var(--accent); }
  .a { display: flex; align-items: center; gap: 5px; min-width: 0; font-size: calc(12.5px * var(--k)); color: var(--dim); }
  .b { flex: none; width: 40px; height: 40px; display: grid; place-items: center; border-radius: 10px; }
  .b:active { background: rgba(255, 255, 255, .08); }
</style>

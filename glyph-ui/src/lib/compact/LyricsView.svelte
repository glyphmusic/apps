<script lang="ts">
  import ArtistLinks from "../components/ArtistLinks.svelte";
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  // compact/now_playing.rs lyrics_view: full screen on the accent tile;
  // header (chevron, title / artist), the synced lyrics following the song
  // (tap a line to jump there), seek and transport at the bottom. Pull down
  // to close.
  import { scrim } from "../glass/transitions";
  import { onDestroy, untrack } from "svelte";
  import { activity } from "../window-activity.svelte";
  import { seekSlider } from "../components/slider";
  import ThinBar from "../components/ThinBar.svelte";
  import IconButton from "../components/IconButton.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import IconAction from "./IconAction.svelte";
  import LyricsOptions from "../pages/nowplaying/LyricsOptions.svelte";
  import { isRtlLyrics, lineLookup, wordFill } from "../pages/nowplaying/lyric-timing";
  import { syncKey } from "../pages/nowplaying/lyrics-state.svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { fmtTime } from "../fmt";
  import { accentTile, themeColors } from "../theme";
  import { animateUi, eatTap, fadeEdges, fx } from "../ui.svelte";
  import { cornerPx } from "../corners";
  import { phone, drag, sheetIn, sheetOut, shouldClose } from "./cstate.svelte";
  let pull = $state(0);
  let optsOpen = $state(false);
  let optsPull = $state(0);
  let box: HTMLDivElement | undefined = $state();
  let manual = $state(false);
  let resumeTimer = 0;
  function touched() {
    manual = true;
    clearTimeout(resumeTimer);
    resumeTimer = window.setTimeout(() => { manual = false; }, 3000);
  }
  onDestroy(() => clearTimeout(resumeTimer));
  const cur = $derived(app.player.current!);
  const ly = $derived(app.lyrics.lyrics);
  const rtl = $derived(isRtlLyrics(ly?.lines ?? []));
  const dur = $derived(app.player.duration ?? 0);
  $effect(() => { void app.lyrics.key; syncKey(); optsOpen = false; optsPull = 0; });
  $effect(() => { if (!ly || app.lyrics.loading) { optsOpen = false; optsPull = 0; } });
  const lookup = $derived(ly?.synced ? lineLookup(ly.lines, 0) : null);
  const active = $derived(lookup ? lookup(app.position * 1000 + (ly?.offset_ms ?? 0)) : -1);
  let placed = false;
  $effect(() => {
    if (!box || app.lyrics.loading || !lookup) { placed = false; return; }
    if (manual) return;
    const i = active;
    if (i < 0) return;
    const el = box.children[i] as HTMLElement | undefined;
    if (!el) return;
    // Only scroll the lyrics, and open on the current line even late in a song.
    const top = el.offsetTop - (box.clientHeight - el.offsetHeight) / 2;
    box.scrollTo({ top, behavior: !placed || fx.reduce ? "instant" : "smooth" });
    placed = true;
  });
  // Word-synced lines: each word fills left to right while it is sung (same
  // sweep as desktop), driven by rAF straight on the spans, no re-render.
  let wordsHost: HTMLSpanElement | undefined = $state();
  $effect(() => {
    const host = wordsHost, i = active, l = ly;
    const words = l && i >= 0 ? l.lines[i]?.words : undefined;
    if (!host || !words?.length || activity.hidden) return;
    const smooth = activity.focused;
    const off = l?.offset_ms ?? 0;
    const fill = wordFill(words);
    const step = () => fill(host, app.positionMsNow() + off);
    untrack(step);
    if (smooth && app.playing) return animateUi(step);
  });
  const closeOpts = () => { optsOpen = false; optsPull = 0; };
  const close = () => { closeOpts(); phone.lyricsOpen = false; };
  function onKey(e: KeyboardEvent) {
    if (optsOpen && e.key === "Escape") { e.stopPropagation(); closeOpts(); }
  }
</script>

<svelte:window onkeydown={onKey} />

<div data-part="lyrics" data-expanded class="lv" style:background={accentTile(0.24, 0.5, themeColors(app.config.visuals.theme).accent)} style:transform="translateY({pull}px)" style:border-radius={pull > 0 ? `${cornerPx(Math.min(22, 10 + pull * 0.3))} ${cornerPx(Math.min(22, 10 + pull * 0.3))} 0 0` : undefined} class:settle={pull === 0}
  in:sheetIn|global={{ duration: 360 }} out:sheetOut|global={{ duration: 230, radius: true }}
  onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")}>
  <div class="hd" use:drag={{ axis: "y", move: (_, dy) => { if (!optsOpen) pull = Math.max(0, dy); }, end: (_, dy, _vx, vy) => { if (optsOpen) { pull = 0; return; } if (shouldClose(dy, vy)) { close(); return; } pull = 0; } }}>
    <IconAction name="chevron-down" onclick={close} />
    <div class="c"><b class="trunc">{cur.title}</b><ArtistLinks track={cur} /></div>
    {#if ly && !app.lyrics.loading}
      <span class="opt-btn" class:on={optsOpen} data-no-sheet-drag>
        <IconAction name="sliders-horizontal" label={t("lyrics.source")} onclick={(e) => { e.stopPropagation(); if (optsOpen) closeOpts(); else { optsPull = 0; optsOpen = true; } }} />
      </span>
    {:else}
      <span class="sp"></span>
    {/if}
  </div>
  {#if optsOpen && ly && !app.lyrics.loading}
    <div
      class="bs-dim"
      transition:scrim|global={{ duration: 180 }}
      onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")}
      onpointerdown={(e) => { e.stopPropagation(); eatTap(); closeOpts(); }}
      role="presentation"
    >
      <div
        class="bs-panel"
        style:transform="translateY({optsPull}px)"
        class:settle={optsPull === 0}
        in:sheetIn|global={{ duration: 320 }}
        out:sheetOut|global={{ duration: 200 }}
        onpointerdown={(e) => e.stopPropagation()}
        role="dialog"
        tabindex="-1"
        data-no-sheet-drag
      >
        <div
          class="bs-grab"
          use:drag={{
            axis: "y",
            move: (_, dy) => (optsPull = Math.max(0, dy)),
            end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) { closeOpts(); return; } optsPull = 0; },
          }}
        >
          <span class="hdl"></span>
        </div>
        <LyricsOptions l={ly} sheet />
      </div>
    </div>
  {/if}
  <div data-part="lyrics-scroll" data-has-active={active >= 0} class="scroll lines" bind:this={box} use:fadeEdges={{ top: 32, bottom: 32 }} onwheel={touched} ontouchmove={touched} role="presentation">
    {#if app.lyrics.loading}
      {#each [0.62, 0.48, 0.7, 0.4, 0.56, 0.66, 0.44] as w}<div class="sk"><Skeleton w="{w * 100}%" h={24} radius={6} /></div>{/each}
    {:else if ly?.lines.length}
      {#each ly.lines as l, i}
        <button data-part="lyrics-line" data-offset={active >= 0 ? i - active : undefined} class="l" class:rtl={rtl} data-active={i === active} class:on={i === active} class:past={ly.synced && i < active} onclick={() => l.time_ms != null && app.seek(Math.max(0, (l.time_ms - (ly.offset_ms ?? 0)) / 1000))}>
          {#if i === active && l.words && l.words.length > 0}
            <span bind:this={wordsHost}>{#each l.words as w}<span class="mw" style:--wp={0}>{w.text}</span>{/each}</span>
          {:else}
            {l.text.trim() || "♪"}
          {/if}
        </button>
      {/each}
    {:else}
      <p class="none">{t("lyrics.none.title")}</p>
    {/if}
  </div>
  <div class="ctl">
    <ThinBar {...seekSlider(dur, dur ? app.position / dur : 0, (s) => app.seek(s))} width="100%" live={false} />
    <div data-part="player-time" class="times mono"><span>{fmtTime(app.position)}</span><span>{dur ? fmtTime(dur) : ""}</span></div>
    <div data-part="transport" class="tr">
      <IconButton control="previous" name="skip-back" size={24} box={48} color="var(--text)" notip onclick={() => app.previous()} />
      <button data-control="play" class="play" onclick={() => app.togglePlay()} aria-label={t(app.playing ? "common.pause" : "common.play")}><PlayGlyph loading={app.loading} playing={app.playing} size={21} button={56} /></button>
      <IconButton control="next" name="skip-forward" size={24} box={48} color="var(--text)" notip onclick={() => app.next()} />
    </div>
  </div>
</div>

<style>
  .lv { position: fixed; inset: 0; z-index: 45; padding: var(--safe-top, env(safe-area-inset-top)) 0 calc(var(--safe-bottom, env(safe-area-inset-bottom)) + 16px); display: flex; flex-direction: column; overflow: hidden; }
  .lv.settle { transition: transform .24s var(--ease), border-radius .22s var(--ease); }
  .hd { flex: none; height: 52px; padding: 0 4px; display: flex; align-items: center; gap: 4px; touch-action: none; }
  .c { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: center; }
  .c b { max-width: 100%; font-size: calc(14px * var(--k)); color: #fff; }
  .c :global(.byline) { max-width: 100%; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .7); }
  .sp { width: 40px; flex: none; }
  .opt-btn { flex: none; border-radius: 10px; transition: background-color .14s ease-out; }
  .opt-btn.on { background: rgba(255, 255, 255, .14); }
  .bs-dim { position: fixed; inset: 0; z-index: 60; background: rgba(0, 0, 0, .55); }
  .bs-panel { position: absolute; left: 0; right: 0; bottom: 0; max-width: var(--sheet-max); margin-inline: auto; border-radius: 16px 16px 0 0; background: hsl(0 0% 8%); padding-bottom: max(12px, var(--safe-bottom, env(safe-area-inset-bottom))); display: flex; flex-direction: column; overflow: hidden; }
  .bs-panel.settle { transition: transform .24s var(--ease); }
  .bs-grab { flex: none; touch-action: none; padding: 10px 0 6px; display: flex; justify-content: center; }
  .hdl { display: block; width: 36px; height: 4px; border-radius: 2px; background: rgba(255, 255, 255, .25); }
  .lines { position: relative; flex: 1; min-height: 0; padding: 12px 20px 40vh; display: flex; flex-direction: column; gap: 14px; }
  .l { font-size: calc(24px * var(--k)); line-height: 1.25; font-weight: 700; color: rgba(255, 255, 255, .45); text-align: left; transition: color .3s; }
  .l.past { color: rgba(255, 255, 255, .7); }
  .l.on { color: #fff; }
  .l.rtl { direction: rtl; text-align: right; }
  .mw {
    white-space: pre-wrap;
    color: transparent;
    -webkit-background-clip: text;
    background-clip: text;
    background-image: linear-gradient(90deg, #fff calc(var(--wp, 0) * 1.1% - 10%), rgba(255, 255, 255, .42) calc(var(--wp, 0) * 1.1%), rgba(255, 255, 255, .42) 100%);
  }
  .l.rtl .mw { background-image: linear-gradient(270deg, #fff calc(var(--wp, 0) * 1.1% - 10%), rgba(255, 255, 255, .42) calc(var(--wp, 0) * 1.1%), rgba(255, 255, 255, .42) 100%); }
  .sk { height: 24px; }
  .none { color: rgba(255, 255, 255, .7); }
  .ctl { flex: none; padding: 8px 24px 0; display: flex; flex-direction: column; gap: 6px; }
  .times { display: flex; justify-content: space-between; font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .6); }
  .tr { display: flex; align-items: center; justify-content: center; gap: 28px; }
  .play { width: 56px; height: 56px; border-radius: 50%; background: #fff; display: grid; place-items: center; }
</style>

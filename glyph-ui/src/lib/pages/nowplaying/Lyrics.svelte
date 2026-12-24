<script lang="ts">
  // Synced lyrics view: zero-reflow GPU-scaled active line, true word/syllable
  // highlighting when word timings are available (LyricsPlus / lrc.red / Enhanced LRC),
  // the whole line lights up for line-synced LRC, and a critically damped
  // scroll spring. Only measure when the line or layout changes.
  import { onDestroy } from "svelte";
  import Button from "../../components/Button.svelte";
  import EmptyState from "../../components/EmptyState.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import LyricsSource from "./LyricsSource.svelte";
  import LyricsEditor from "./LyricsEditor.svelte";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { animateUi, fadeEdges, fx } from "../../ui.svelte";
  import { Spring } from "../../glass/popup.svelte";
  import { activity } from "../../window-activity.svelte";
  import { lyr, syncKey, loadAlternatives, pick, offset } from "./lyrics-state.svelte";
  import { isRtlLyrics, lineLookup, wordFill } from "./lyric-timing";
  import type { LyricLine } from "../../api/types";

  let { compact = false }: { compact?: boolean } = $props();
  const centered = $derived(app.lyricsOnly);
  const l = $derived(app.lyrics.lyrics);
  const off = $derived(offset());
  let frame: HTMLDivElement | undefined = $state();
  let frameH = $state(600), frameW = $state(600);
  const lineEls = $state<(HTMLElement | undefined)[]>([]);
  let activeLineHost: HTMLSpanElement | undefined = $state();
  let resumeTimer = 0;

  $effect(() => { void app.lyrics.key; syncKey(); });

  // ---- active line ----
  const posMs = $derived(app.position * 1000 + off);
  const lines = $derived<LyricLine[]>(l?.lines ?? []);
  const rtl = $derived(isRtlLyrics(lines));
  const synced = $derived(!!l?.synced && lines.some((x) => x.time_ms != null));
  const lookup = $derived(lineLookup(lines));
  const active = $derived.by(() => {
    if (!synced) return null;
    const index = lookup(posMs);
    return index < 0 ? null : index;
  });
  const fill = $derived.by(() => {
    const line = active == null ? null : lines[active];
    return line?.words?.length ? wordFill(line.words) : null;
  });

  // One animation loop for word fill and the scroll spring.
  const scroll = new Spring();
  let lastT = 0;
  let cachedLine = -1, cachedFrameH = -1, cachedFrameW = -1, cachedTarget = 0, scrollInit = false;

  // Non-reactive snapshot read by rAF so switching lines never tears down the loop.
  const rt = {
    frame: undefined as HTMLDivElement | undefined,
    synced: false,
    active: null as number | null,
    playing: false,
    fill: null as ReturnType<typeof wordFill> | null,
    off: 0,
    frameH: 600,
    frameW: 600,
    poke: () => {},
  };

  $effect(() => {
    // A font scale change can reflow every line without resizing the frame.
    void app.config.ui.text_scale;
    void lines;
    void frame;
    cachedLine = -1;
    rt.poke();
  });

  $effect(() => {
    rt.frame = frame;
    rt.synced = synced;
    rt.active = active;
    rt.playing = app.playing;
    rt.fill = fill;
    rt.off = off;
    rt.frameH = frameH;
    rt.frameW = frameW;
    rt.poke();
  });

  onDestroy(() => clearTimeout(resumeTimer));

  $effect(() => {
    if (app.view !== "now_playing") {
      scrollInit = false;
      clearTimeout(resumeTimer);
      resumeTimer = lastT = 0;
      return;
    }
    if (activity.hidden) return;
    const focused = activity.focused;
    const instant = !focused || fx.reduce;
    let stop: (() => void) | undefined;
    const sleep = () => {
      stop?.();
      stop = undefined;
    };
    const schedule = () => {
      if (!document.hidden) stop ??= animateUi(step);
    };
    rt.poke = schedule;

    const computeTarget = (f: HTMLDivElement, a: number) => {
      const el = lineEls[a];
      if (!el) return;
      const vh = f.clientHeight;
      if (!vh) return;
      const max = Math.max(0, f.scrollHeight - vh);
      cachedTarget = Math.min(max, Math.max(0, el.offsetTop + el.offsetHeight / 2 - vh * 0.5));
      if (!scrollInit || instant) {
        lastT = 0;
        f.scrollTop = cachedTarget;
        scroll.snap(cachedTarget);
      } else if (!lastT) {
        scroll.snap(f.scrollTop);
      }
      scrollInit = true;
    };

    const step = (now: number) => {
      if (document.hidden) return sleep();
      const f = rt.frame;
      const a = rt.active;
      if (!f || !rt.synced || a == null) {
        lastT = 0;
        scrollInit = false;
        return sleep();
      }

      if (!resumeTimer && (!scrollInit || a !== cachedLine || rt.frameH !== cachedFrameH || rt.frameW !== cachedFrameW)) {
        cachedLine = a;
        cachedFrameH = rt.frameH;
        cachedFrameW = rt.frameW;
        // Wrapping changes the target even when the frame height stays fixed.
        computeTarget(f, a);
      }

      // Keep fractional movement in the spring even when scrollTop rounds it
      // away. Preserve velocity if the next line arrives mid-animation.
      if (!resumeTimer && scrollInit && (scroll.value !== cachedTarget || scroll.velocity)) {
        const dt = lastT ? Math.min(.05, (now - lastT) / 1000) : 1 / 60;
        scroll.step(cachedTarget, dt, .4, 1);
        if (Math.abs(scroll.value - cachedTarget) < .3 && Math.abs(scroll.velocity) < 5) scroll.snap(cachedTarget);
        f.scrollTop = scroll.value;
        lastT = scroll.value === cachedTarget && !scroll.velocity ? 0 : now;
      }

      // Finish scrolling before dirtying styles for the word sweep.
      if (rt.fill && activeLineHost) rt.fill(activeLineHost, app.positionMsNow() + rt.off);
      if (!lastT && !(focused && rt.fill && rt.playing)) sleep();
    };

    schedule();
    return () => {
      lastT = 0;
      cachedLine = -1;
      rt.poke = () => {};
      sleep();
    };
  });

  function resume() {
    clearTimeout(resumeTimer);
    resumeTimer = 0;
    cachedLine = -1;
    rt.poke();
  }
  function touched() {
    lastT = 0;
    clearTimeout(resumeTimer);
    resumeTimer = window.setTimeout(resume, 4000);
  }
  function seekTo(ms: number) {
    resume();
    app.seek(Math.max(0, (ms - off) / 1000));
  }

  const alpha = (i: number) => {
    const a = active;
    if (a == null) return 0.42;
    if (i === a) return 1;
    return i > a ? Math.max(0.24, 0.52 - 0.06 * (i - a - 1)) : Math.max(0.32, 0.62 - 0.08 * (a - i - 1));
  };
  const SK = [0.62, 0.48, 0.7, 0.4, 0.56, 0.66, 0.44];
  const half = $derived(Math.max(120, frameH / 2 - 30));
</script>

<div data-part="lyrics" class="ly">
  {#if compact}
    <div class="info">
      <span class="fl"></span>
      <LyricsSource />
    </div>
  {/if}

  {#if lyr.editing}
    <LyricsEditor />
  {:else if app.lyrics.loading}
    <div class="sk">
      {#each SK as w, i}<div style:width="{w * 100}%"><Skeleton w="100%" h={24} radius={6} id="lyr-sk-{i}" /></div>{/each}
    </div>
  {:else if !l}
    <div class="none">
      <EmptyState title={t("lyrics.none.title")} sub={lyr.error ?? t("lyrics.none.sub")} />
      <div class="find">
        {#if !lyr.loaded || lyr.alts.length > 0}
          {#if lyr.alts.length}<Button onclick={() => pick(0)}>{tf("lyrics.alts.found", { n: lyr.alts.length })}</Button>
          {:else if lyr.loading}<span class="note">{t("lyrics.alts.loading")}</span>
          {:else}<Button onclick={loadAlternatives}>{t("lyrics.alts.find")}</Button>{/if}
        {/if}
        {#if app.player.current}
          <Button kind="text" onclick={() => (lyr.editing = true)}>{t("lyrics.edit")}</Button>
        {/if}
      </div>
    </div>
  {:else}
    <div data-part="lyrics-scroll" data-has-active={active != null} class="frame scroll" class:centered class:synced bind:this={frame} bind:clientHeight={frameH} bind:clientWidth={frameW}
      use:fadeEdges={{ top: 32, bottom: 32, active: !synced }}
      style:padding-top="{synced ? half : 12}px" style:padding-bottom="{synced ? half : 24}px"
      onwheel={touched} ontouchmove={touched} onpointerdown={touched} role="presentation">
      {#if synced}
        {#each lines as ln, i (i)}
          {@const on = i === active}
          <div
            data-part="lyrics-line" data-offset={active != null ? i - active : undefined} class="line"
            class:on class:rtl={rtl} data-active={on}
            class:compact
            bind:this={lineEls[i]}
            style:--a={alpha(i)}
            onclick={() => ln.time_ms != null && seekTo(ln.time_ms)}
            onkeydown={(e) => e.key === "Enter" && ln.time_ms != null && seekTo(ln.time_ms)}
            role="button"
            tabindex="-1"
          >
            {#if on && ln.words && ln.words.length > 0}
              <span class="words" bind:this={activeLineHost}>
                {#each ln.words as w, wi (wi)}<span class="w" style:--wp={0}>{w.text}</span>{/each}
              </span>
            {:else}
              {ln.text.trim() ? ln.text : "♪"}
            {/if}
          </div>
        {/each}
      {:else}
        <div data-part="lyrics-plain" class="plain" class:centered>
          {#each lines as ln}<div>{ln.text}</div>{/each}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .ly { position: relative; flex: 1; min-width: 0; min-height: 0; height: 100%; display: flex; flex-direction: column; }
  .info { flex: none; z-index: 20; padding: 12px 0 8px; display: flex; align-items: center; gap: 8px; }
  .fl { flex: 1; }
  .frame { position: relative; container-type: inline-size; flex: 1; min-height: 0; display: flex; flex-direction: column; padding-right: 12px; scrollbar-width: none; }
  .frame::-webkit-scrollbar { display: none; width: 0; height: 0; }
  .frame.synced { -webkit-mask-image: linear-gradient(transparent, #000 96px, #000 calc(100% - 96px), transparent); mask-image: linear-gradient(transparent, #000 96px, #000 calc(100% - 96px), transparent); }
  .frame.centered { align-items: center; padding-right: 0; }
  /* GPU-composited scale instead of animating font-size/line-height/padding: zero layout reflow on line switch. */
  .line {
    flex: none;
    width: 92%;
    min-width: 0;
    overflow-wrap: anywhere;
    padding: 13px 0;
    cursor: pointer;
    font-weight: 700;
    font-size: calc(clamp(20px, 8cqi, 31px) * var(--k) * var(--np-s, 1));
    line-height: 1.32;
    color: rgba(var(--ink), var(--a));
    transform-origin: left center;
    transition: color .28s ease-out, transform .3s var(--ease);
  }
  .line.compact { font-size: calc(24px * var(--k) * var(--np-s, 1)); }
  .centered .line { text-align: center; transform-origin: center center; }
  .line.rtl { direction: rtl; text-align: right; transform-origin: right center; }
  .centered .line.rtl { text-align: center; transform-origin: center center; }
  .line:not(.on):hover { color: rgba(var(--ink), .82); }
  .line.on { transform: scale(1.08); color: rgb(var(--ink)); }
  .line.on.compact { transform: scale(1.06); }
  .words { display: inline; }
  .w {
    white-space: pre-wrap;
    color: transparent;
    -webkit-background-clip: text;
    background-clip: text;
    background-image: linear-gradient(
      90deg,
      rgb(var(--ink)) calc(var(--wp, 0) * 1.1% - 10%),
      rgba(var(--ink), .38) calc(var(--wp, 0) * 1.1%),
      rgba(var(--ink), .38) 100%
    );
  }
  .line.rtl .w { background-image: linear-gradient(270deg, rgb(var(--ink)) calc(var(--wp, 0) * 1.1% - 10%), rgba(var(--ink), .38) calc(var(--wp, 0) * 1.1%), rgba(var(--ink), .38) 100%); }
  .plain { overflow-wrap: anywhere; margin: auto 0; display: flex; flex-direction: column; gap: .45em; font-size: calc(18px * var(--k) * var(--np-s, 1)); color: var(--dim); }
  .plain.centered { align-items: center; text-align: center; }
  .sk { padding-top: 24px; display: flex; flex-direction: column; gap: 26px; }
  .none { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; padding-top: 0; }
  .none :global(.es) { align-self: center; }
  .find { padding-left: 0; display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
  .note { font-size: var(--sm); color: var(--dim); }
</style>

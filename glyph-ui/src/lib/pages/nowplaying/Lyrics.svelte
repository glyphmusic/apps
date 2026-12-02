<script lang="ts">
  // Synced lyrics view: zero-reflow GPU-scaled active line, true word/syllable
  // highlighting when word timings are available (LyricsPlus / Enhanced LRC),
  // smooth line-sweep fallback for line-synced LRC, and a critically damped
  // scroll spring that never thrashes layout or mutates Svelte state in rAF.
  import Button from "../../components/Button.svelte";
  import EmptyState from "../../components/EmptyState.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import LyricsSource from "./LyricsSource.svelte";
  import LyricsEditor from "./LyricsEditor.svelte";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { fadeEdges } from "../../ui.svelte";
  import { lyr, syncKey, loadAlternatives, pick, offset } from "./lyrics-state.svelte";
  import type { LyricLine } from "../../api/types";

  let { compact = false }: { compact?: boolean } = $props();
  const centered = $derived(app.lyricsOnly);
  const l = $derived(app.lyrics.lyrics);
  const off = $derived(offset());
  let frame: HTMLDivElement | undefined = $state();
  let frameH = $state(600);
  let lineEls: (HTMLElement | undefined)[] = [];
  let sweepEl: HTMLSpanElement | undefined = $state();
  let activeLineHost: HTMLSpanElement | undefined = $state();
  let userAt = -1e9;

  $effect(() => { void app.lyrics.key; syncKey(); });

  // ---- active line ----
  const posMs = $derived(app.position * 1000 + off);
  const lines = $derived<LyricLine[]>(l?.lines ?? []);
  const synced = $derived(!!l?.synced && lines.some((x) => x.time_ms != null));
  const nextMs = $derived.by(() => {
    const out = new Array<number>(lines.length);
    let nextTime = 0;
    for (let i = lines.length - 1; i >= 0; i--) {
      const tm = lines[i].time_ms;
      const explicitEnd = lines[i].end_ms;
      if (explicitEnd != null && tm != null && explicitEnd > tm) {
        out[i] = nextTime > 0 ? Math.min(explicitEnd, nextTime) : explicitEnd;
      } else {
        out[i] = nextTime > 0 ? nextTime : (tm != null ? tm + 4000 : 4000);
      }
      if (tm != null) nextTime = tm;
    }
    return out;
  });
  const active = $derived.by(() => {
    if (!synced) return null;
    let a: number | null = null;
    for (let i = 0; i < lines.length; i++) {
      const tm = lines[i].time_ms;
      if (tm != null && tm <= posMs) a = i;
      else if (tm != null) break;
    }
    return a;
  });

  // ---- persistent, zero-reflow rAF loop for word/line fill + scroll spring ----
  let fillV = 0, fillLine = -1, lastPct = -1;
  let vel = 0, lastT = 0;
  let cachedLine = -1, cachedFrameH = -1, cachedTarget = 0, curScroll = 0, scrollInit = false;

  // Non-reactive snapshot read by rAF so switching lines never tears down the loop.
  const rt = {
    frame: undefined as HTMLDivElement | undefined,
    synced: false,
    active: null as number | null,
    playing: false,
    lines: [] as LyricLine[],
    off: 0,
    nextMs: [] as number[],
    frameH: 600,
    poke: () => {},
  };

  $effect(() => {
    rt.frame = frame;
    rt.synced = synced;
    rt.active = active;
    rt.playing = app.playing;
    rt.lines = lines;
    rt.off = off;
    rt.nextMs = nextMs;
    rt.frameH = frameH;
    rt.poke();
  });

  $effect(() => {
    let raf = 0;
    let alive = true;

    const schedule = () => {
      if (alive && !raf && !document.hidden) {
        raf = requestAnimationFrame(step);
      }
    };
    rt.poke = schedule;

    const computeTarget = (f: HTMLDivElement, a: number) => {
      const el = lineEls[a];
      if (!el) return;
      const vh = f.clientHeight;
      const max = Math.max(0, f.scrollHeight - vh);
      cachedTarget = Math.min(max, Math.max(0, el.offsetTop + el.offsetHeight / 2 - vh * 0.5));
      if (!scrollInit) {
        curScroll = f.scrollTop;
        scrollInit = true;
      }
    };

    const step = () => {
      raf = 0;
      if (!alive || document.hidden) return;
      const f = rt.frame;
      const a = rt.active;
      if (!f || !rt.synced || a == null) {
        fillV = 0;
        fillLine = -1;
        lastPct = -1;
        vel = 0;
        scrollInit = false;
        return;
      }

      const now = performance.now();
      const line = rt.lines[a];
      const t0 = line?.time_ms;
      const nowSongMs = app.positionMsNow() + rt.off;

      if (a !== cachedLine || rt.frameH !== cachedFrameH) {
        cachedLine = a;
        cachedFrameH = rt.frameH;
        // Measure once per line/height change (no layout thrashing inside spring ticks).
        computeTarget(f, a);
        curScroll = f.scrollTop;
        lastT = 0;
      }

      let fillBusy = false;
      if (t0 != null) {
        const words = line.words;
        if (words && words.length > 0) {
          // True word-by-word / syllable-by-syllable fill directly on word spans.
          const host = activeLineHost;
          if (host) {
            const spans = host.children;
            const len = Math.min(spans.length, words.length);
            for (let wi = 0; wi < len; wi++) {
              const w = words[wi];
              const el = spans[wi] as HTMLElement;
              let wp: number;
              if (nowSongMs >= w.end_ms) {
                wp = 100;
              } else if (nowSongMs <= w.time_ms) {
                wp = 0;
              } else {
                const dur = Math.max(1, w.end_ms - w.time_ms);
                wp = Math.round(((nowSongMs - w.time_ms) / dur) * 200) / 2;
              }
              const prev = el.dataset.wp;
              const next = String(wp);
              if (prev !== next) {
                el.dataset.wp = next;
                el.style.setProperty("--wp", next);
              }
            }
          }
          fillLine = a;
          fillBusy = rt.playing;
        } else {
          // Line-synced smooth sweep fallback.
          const pNow = (nowSongMs - t0) / Math.max(1, rt.nextMs[a] - t0);
          const p = Math.min(1, Math.max(0, pNow));
          const lineChanged = fillLine !== a;
          const nextFill = lineChanged || p < fillV - 0.2 ? p : fillV + (p - fillV) * 0.35;
          fillV = nextFill;
          fillLine = a;
          const pct = Math.round(fillV * 200) / 2;
          if (lineChanged || Math.abs(pct - lastPct) >= 0.5) {
            lastPct = pct;
            if (sweepEl) sweepEl.style.setProperty("--p", String(pct));
          }
          fillBusy = rt.playing || Math.abs(p - fillV) > 0.005;
        }
      }

      let scrollBusy = false;
      if (now - userAt >= 4000) {
        const dt = Math.min(0.05, lastT ? (now - lastT) / 1000 : 0.016);
        lastT = now;
        const w = 9;
        const x = curScroll - cachedTarget;
        vel += (-w * w * x - 2 * w * vel) * dt;
        let next = curScroll + vel * dt;
        if (Math.abs(next - cachedTarget) < 0.4 && Math.abs(vel) < 4) {
          next = cachedTarget;
          vel = 0;
        } else {
          scrollBusy = true;
        }
        if (Math.abs(next - curScroll) > 0.05) {
          curScroll = next;
          f.scrollTop = next;
        }
      } else {
        vel = 0;
        lastT = now;
        curScroll = f.scrollTop;
      }

      if (fillBusy || scrollBusy) {
        raf = requestAnimationFrame(step);
      }
    };

    const onVis = () => { if (!document.hidden) schedule(); };
    document.addEventListener("visibilitychange", onVis);
    schedule();
    return () => {
      alive = false;
      cancelAnimationFrame(raf);
      document.removeEventListener("visibilitychange", onVis);
    };
  });

  const touched = () => (userAt = performance.now());
  function seekTo(ms: number) {
    userAt = -1e9;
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
  const n = $derived(Math.max(1, (lines[active ?? 0]?.text ?? "").length));
</script>

<div class="ly">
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
    <div class="frame scroll" class:centered class:synced bind:this={frame} bind:clientHeight={frameH}
      use:fadeEdges={{ top: 32, bottom: 32, active: !synced }}
      style:padding-top="{synced ? half : 12}px" style:padding-bottom="{synced ? half : 24}px"
      onwheel={touched} ontouchmove={touched} onpointerdown={touched} role="presentation">
      {#if synced}
        {#each lines as ln, i (i)}
          {@const on = i === active}
          <div
            class="line"
            class:on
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
            {:else if on}
              <span class="sweep" bind:this={sweepEl} style:--p={0} style:--e={(3 / n) * 50} style:--rest={0.42}>{ln.text.trim() ? ln.text : "♪"}</span>
            {:else}
              {ln.text.trim() ? ln.text : "♪"}
            {/if}
          </div>
        {/each}
      {:else}
        <div class="plain" class:centered>
          {#each lines as ln}<div>{ln.text}</div>{/each}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .ly { position: relative; flex: 1; min-width: 0; height: 100%; display: flex; flex-direction: column; }
  .info { flex: none; z-index: 20; padding: 12px 0 8px; display: flex; align-items: center; gap: 8px; }
  .fl { flex: 1; }
  .frame { position: relative; flex: 1; min-height: 0; display: flex; flex-direction: column; padding-right: 12px; }
  .frame.synced { -webkit-mask-image: linear-gradient(transparent, #000 96px, #000 calc(100% - 96px), transparent); mask-image: linear-gradient(transparent, #000 96px, #000 calc(100% - 96px), transparent); }
  .frame.centered { align-items: center; padding-right: 0; }
  /* GPU-composited scale instead of animating font-size/line-height/padding: zero layout reflow on line switch. */
  .line {
    flex: none;
    width: 92%;
    padding: 13px 0;
    cursor: pointer;
    font-weight: 700;
    font-size: calc(31px * var(--k));
    line-height: 1.32;
    color: rgba(var(--ink), var(--a));
    transform-origin: left center;
    transform: scale(1);
    transition: color .28s ease-out, transform .3s var(--ease);
    will-change: transform;
  }
  .line.compact { font-size: calc(24px * var(--k)); }
  .centered .line { text-align: center; transform-origin: center center; }
  .line:not(.on):hover { color: rgba(var(--ink), .82); }
  .line.on { transform: scale(1.08); color: rgb(var(--ink)); }
  .line.on.compact { transform: scale(1.06); }
  .sweep {
    color: transparent;
    -webkit-background-clip: text;
    background-clip: text;
    background-image: linear-gradient(
      90deg,
      rgb(var(--ink)) 0,
      rgb(var(--ink)) calc(var(--p) * 1% - var(--e) * 1%),
      rgba(var(--ink), var(--rest)) calc(var(--p) * 1% + var(--e) * 1%),
      rgba(var(--ink), var(--rest)) 100%
    );
  }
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
  .plain { display: flex; flex-direction: column; gap: 8px; font-size: calc(18px * var(--k)); color: var(--dim); }
  .plain.centered { align-items: center; text-align: center; }
  .sk { padding-top: 24px; display: flex; flex-direction: column; gap: 26px; }
  .none { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; padding-top: 0; }
  .none :global(.es) { align-self: center; }
  .find { padding-left: 0; display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
  .note { font-size: var(--sm); color: var(--dim); }
</style>

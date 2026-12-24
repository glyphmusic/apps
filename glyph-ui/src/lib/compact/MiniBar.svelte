<script lang="ts">
  import ArtistLinks from "../components/ArtistLinks.svelte";
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  // compact.rs mini_bar: h 64, radius 12, hsla(0 0 6% / .94), cover 48,
  // title md medium / artist sm dim, like toggle + plain play icon,
  // and a 2 px progress line along the bottom. Swipe sideways to reveal &
  // skip to prev/next track, up (or tap) to open Now Playing.
  import { cornerPx } from "../corners";
  import { liquid } from "../glass/glass.svelte";
  import { onDestroy, untrack } from "svelte";
  import Cover from "../components/Cover.svelte";
  import SongTitle from "../components/SongTitle.svelte";
  import SongBadges from "../components/SongBadges.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import ToggleButton from "../components/ToggleButton.svelte";
  import IconButton from "../components/IconButton.svelte";
  import { app } from "../state.svelte";
  import { saveMenu } from "../pages/lists/actions";
  import { fx, haptic, press } from "../ui.svelte";
  import { rating, trackKey, type Track } from "../api/types";
  import { phone, drag, quietWhileMoving, shouldClose, SWIPE_ACT } from "./cstate.svelte";
  import { ensureCoverPalette, getCoverPalette, rgbCss } from "./cover-palette.svelte";
  import { carouselSlides, inferTrackSlideDir, makeSlideSnapshot, nextTrack, prevTrack, type TrackSlideSnapshot } from "./track-slide";

  // stacked: the side rail of the sideways phone layout. The song sits on
  // top, like / play / next get their own row below it.
  // asleep: folded away behind the cover button, but ready to unfold.
  let { stacked = false, asleep = false, prepare, fold }: {
    stacked?: boolean;
    asleep?: boolean;
    prepare: () => void;
    fold?: (distance: number, close?: boolean) => void;
  } = $props();

  type Slides = { prev: Track | null; cur: Track; next: Track | null };
  type Frozen = Slides & { fromKey: string; fromIdx: number | null; doneAt: number; auto?: boolean; arrived?: boolean };
  const MINI_ANIM_MS = 220;
  const glassRadius = 22;
  // The 48px artwork sits 8px inside the 64px bar on three sides.
  const coverRadius = $derived(fold ? glassRadius - 8 : 6);

  let sx = $state(0);
  let ow = $state(240);
  let settling = $state(false);
  let frozen = $state<Frozen | null>(null);
  let stripEl: HTMLElement | undefined = $state();
  let dirLock: "x" | "y" | "down" | null = null;
  let dragging = false;
  let timer = 0;
  let animRaf = 0;
  let last: TrackSlideSnapshot | null = null;

  const cur = $derived(app.player.current!);
  const idx = $derived(app.queue.index);
  const prev = $derived(prevTrack(app.queue, app.player.repeat));
  const next = $derived(nextTrack(app.upcoming(1), app.queue, app.player.repeat));
  const progress = () => app.duration ? Math.min(1, app.position / app.duration) : 0;
  const frac = $derived(asleep || (phone.npMounted && phone.npOpen) ? untrack(progress) : progress());
  const viewPrev = $derived(frozen ? frozen.prev : prev);
  const viewCur = $derived(frozen ? frozen.cur : cur);
  const viewNext = $derived(frozen ? frozen.next : next);
  // Cross-fade while sliding: the current song fades out as the other fades in.
  const fade = $derived(Math.min(1, Math.abs(sx) / Math.max(120, ow)));
  const useCoverColor = $derived(app.config.ui.np_cover_color !== false);
  function miniTintOf(pal: ReturnType<typeof getCoverPalette>): string {
    if (!pal) return "";
    const dark = rgbCss(pal[0]);
    const mid = rgbCss(pal[1]);
    return `linear-gradient(105deg, rgba(${mid}, .34) 0%, rgba(${dark}, .42) 55%, rgba(${dark}, .24) 100%)`;
  }
  const coverPal = $derived(useCoverColor ? getCoverPalette(viewCur) : null);
  $effect(() => {
    if (!useCoverColor) return;
    ensureCoverPalette(cur);
    if (asleep) return;
    if (prev) ensureCoverPalette(prev);
    if (next) ensureCoverPalette(next);
  });
  const miniTint = $derived(miniTintOf(coverPal));
  const peekTrack = $derived(sx < 0 ? viewNext : sx > 0 ? viewPrev : null);
  const rawPeekTint = $derived(useCoverColor && peekTrack ? miniTintOf(getCoverPalette(peekTrack)) : "");
  let lastPeekTint = $state("");
  $effect(() => {
    if (rawPeekTint) lastPeekTint = rawPeekTint;
    else if (!useCoverColor) lastPeekTint = "";
  });
  const peekTint = $derived(useCoverColor ? (rawPeekTint || (settling ? lastPeekTint : "")) : "");
  const peekSpan = $derived(Math.max(120, Math.min(ow, 180)));
  const peekK = $derived(rawPeekTint ? Math.min(1, Math.abs(sx) / peekSpan) : 0);
  let tintSlots = $state<[string, string]>(["", ""]);
  let tintSlot = $state<0 | 1>(0);
  $effect(() => {
    const bg = miniTint;
    untrack(() => {
      if (!bg) return;
      if (!tintSlots[0] && !tintSlots[1]) {
        tintSlots = [bg, ""];
        tintSlot = 0;
        return;
      }
      if (tintSlots[tintSlot] === bg) return;
      const nextSlot: 0 | 1 = tintSlot === 0 ? 1 : 0;
      const copy: [string, string] = [tintSlots[0], tintSlots[1]];
      copy[nextSlot] = bg;
      tintSlots = copy;
      tintSlot = nextSlot;
    });
  });

  function finishSlide() {
    timer = 0;
    const nextBg = useCoverColor ? miniTintOf(getCoverPalette(cur)) : "";
    if (nextBg) {
      const copy: [string, string] = [tintSlots[0], tintSlots[1]];
      copy[tintSlot] = nextBg;
      tintSlots = copy;
    }
    settling = false;
    sx = 0;
    frozen = null;
  }

  function cancelAnim() {
    if (animRaf) cancelAnimationFrame(animRaf);
    animRaf = 0;
    clearTimeout(timer);
    timer = 0;
  }

  function startAutoSlide(oldCur: Track, incoming: Track, dir: -1 | 1) {
    cancelAnim();
    const w = Math.max(120, ow);
    frozen = {
      prev: dir === 1 ? incoming : null,
      cur: oldCur,
      next: dir === -1 ? incoming : null,
      fromKey: trackKey(oldCur),
      fromIdx: null,
      doneAt: performance.now() + MINI_ANIM_MS,
      auto: true,
    };
    settling = false;
    sx = 0;
    animRaf = requestAnimationFrame(() => {
      animRaf = 0;
      if (!frozen?.auto) return;
      void stripEl?.offsetWidth;
      settling = true;
      sx = dir * w;
      timer = window.setTimeout(finishSlide, MINI_ANIM_MS + 30);
    });
  }

  $effect(() => {
    const c = cur;
    const q = app.queue;
    const p = prev;
    const n = next;
    const cKey = trackKey(c);
    const qIdx = q.index;
    const snap = makeSlideSnapshot(c, q, p, n);

    untrack(() => {
      if (!last) {
        last = snap;
        return;
      }

      const f = frozen;
      if (f && !f.auto && !f.arrived && (cKey !== f.fromKey || qIdx !== f.fromIdx)) {
        f.arrived = true;
        last = snap;
        cancelAnim();
        const wait = Math.max(0, f.doneAt - performance.now());
        timer = window.setTimeout(finishSlide, wait);
        return;
      }

      if (cKey !== last.curKey) {
        const prevSnap = last;
        last = snap;
        const hidden = asleep || phone.npMounted;
        const dir = !fx.reduce && !dragging && !hidden
          ? inferTrackSlideDir(prevSnap, { curKey: cKey, idx: snap.idx, len: snap.len }, app.recentSkipDir())
          : 0;
        if (dir !== 0) {
          startAutoSlide(prevSnap.cur, c, dir);
        } else if (f) {
          cancelAnim();
          settling = false;
          sx = 0;
          frozen = null;
        }
        return;
      }

      if (snap.idx != null) last = snap;
    });
  });

  onDestroy(() => {
    cancelAnim();
    phone.npRise = 0;
  });

  function move(dx: number, dy: number) {
    if (!dirLock) dirLock = Math.abs(dx) > Math.abs(dy) ? "x" : fold && dy > 0 ? "down" : "y";
    if (dirLock === "down") {
      fold?.(Math.max(0, dy));
      return;
    }
    if (dirLock !== "x") {
      // Pulling up: Now Playing comes up with the finger.
      phone.npRise = Math.max(0, -dy);
      return;
    }
    dragging = true;
    cancelAnim();
    if (frozen) frozen = null;
    settling = false;
    const damp = (dx > 0 && !prev) || (dx < 0 && !next);
    sx = damp ? dx * 0.35 : dx;
  }

  function end(dx: number, dy: number, vx: number, vy: number) {
    const lock = dirLock;
    dirLock = null;
    dragging = false;
    if (lock === "down") {
      fold?.(dy, shouldClose(dy, vy, 24));
      return;
    }
    if (lock === "x" || (lock === null && Math.abs(dx) > Math.abs(dy))) {
      phone.npRise = 0;
      const goNext = dx <= -SWIPE_ACT || (vx < -0.4 && dx < -18);
      const goPrev = !!prev && (dx >= SWIPE_ACT || (vx > 0.4 && dx > 18));
      if ((goNext && next) || goPrev) {
        const w = Math.max(120, ow);
        const ms = fx.reduce ? 0 : MINI_ANIM_MS;
        cancelAnim();
        frozen = { prev, cur, next, fromKey: trackKey(cur), fromIdx: idx, doneAt: performance.now() + ms };
        settling = !fx.reduce;
        sx = goNext ? -w : w;
        timer = window.setTimeout(finishSlide, 1800);
        haptic("tick");
        if (goNext) app.next();
        else app.previousSong();
        return;
      }
      // Without a preview, keep the current cover until Next resolves.
      if (goNext) app.next();
      cancelAnim();
      settling = !fx.reduce;
      sx = 0;
      if (!fx.reduce) timer = window.setTimeout(() => { timer = 0; settling = false; }, MINI_ANIM_MS + 20);
    } else if (dy < -SWIPE_ACT * 0.5 || (vy < -0.35 && dy < -14)) {
      phone.npOpen = true;
      phone.npRise = 0;
    } else {
      phone.npRise = 0;
    }
  }
</script>

{#snippet slide(tr: Track, pos: number, op: number)}
  <span class="in" class:current={pos === 0} style:transform="translateX({pos * 100}%)" style:opacity={op}>
    <Cover track={tr} size={48} radius={coverRadius} />
    <span class="tx">
      <span data-part="player-title" class="t"><SongTitle badges={false} rating={rating(tr)} track={tr}>{tr.title}</SongTitle></span>
      <span data-part="player-artist" class="a" style="display: flex; align-items: center; gap: 5px; min-width: 0"><ArtistLinks track={tr} /><SongBadges track={tr} rating={rating(tr)} /></span>
    </span>
  </span>
{/snippet}

<div class="mini" class:stacked data-part="mini-bar" use:liquid role="group"
  style:border-radius={fold ? cornerPx(glassRadius) : undefined}
  use:drag={{ axis: "any", move, end, tapOnRelease: '[data-part="player-open"]' }}
  oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: cur }); }}>
  <span data-part="player-tint" class="tint" style:opacity={miniTint || peekTint ? 1 : 0}>
    <span class="tint-base" class:settling class:instant={fx.reduce} style:opacity={1 - peekK}>
      <i class="tint-l" class:on={tintSlot === 0 && !!tintSlots[0]} class:instant={fx.reduce} style:background={tintSlots[0]}></i>
      <i class="tint-l" class:on={tintSlot === 1 && !!tintSlots[1]} class:instant={fx.reduce} style:background={tintSlots[1]}></i>
    </span>
    <i class="tint-peek" class:settling class:instant={fx.reduce} style:opacity={peekK} style:background={peekTint}></i>
  </span>
  <button data-part="player-open" class="open" bind:clientWidth={ow}
    onpointerdown={(e) => {
      if (!e.isPrimary || e.button !== 0 || fx.reduce) return;
      if (app.platform === "android") quietWhileMoving(200);
      prepare();
    }}
    onclick={() => (phone.npOpen = true)}>
    <span class="strip" bind:this={stripEl} class:settling style:transform="translateX({sx}px)">
      {#each carouselSlides(viewPrev, viewCur, viewNext, sx) as s (s.id)}
        {@render slide(
          s.track,
          s.pos,
          s.pos === 0 ? 1 - fade : (s.pos === -1 ? sx > 0 : sx < 0) ? fade : 0,
        )}
      {/each}
    </span>
  </button>
  {#if stacked}
    <span data-part="timeline" class="prog"><i style:transform="scaleX({frac})"></i></span>
    <div class="acts row">
      <ToggleButton control="like" name="heart" size={22} on={app.isLiked(cur)} accent="var(--accent)" notip onclick={() => app.toggleLike(cur)} oncontextmenu={saveMenu(cur)} />
      <button data-control="play" class="play big" use:press onclick={() => app.togglePlay()} aria-label="Play">
        <i><PlayGlyph loading={app.loading} playing={app.playing} size={20} button={48} color="#0a0a0a" /></i>
      </button>
      <IconButton name="skip-forward" size={22} box={44} color="var(--text)" notip onclick={() => app.next()} />
    </div>
  {:else}
  <div class="acts">
    <ToggleButton control="like" name="heart" size={20} on={app.isLiked(cur)} accent="var(--accent)" notip onclick={() => app.toggleLike(cur)} oncontextmenu={saveMenu(cur)} />
    <button data-control="play" class="play" use:press onclick={() => app.togglePlay()} aria-label="Play">
      <i><PlayGlyph loading={app.loading} playing={app.playing} size={20} button={34} color="var(--text)" /></i>
    </button>
  </div>
  <span data-part="timeline" class="prog"><i style:transform="scaleX({frac})"></i></span>
  {/if}
</div>

<style>
  .mini { position: relative; height: 64px; padding: 0 8px; display: flex; align-items: center; gap: 8px; border-radius: 12px; background: #141414; overflow: hidden; touch-action: none; transition: transform .16s var(--ease); }
  :global(.liquid-glass) .mini:not(.stacked) .prog { left: 22px; right: 22px; }
  /* Move the artwork with the rounded leading edge. Text and buttons
     keep their resting dimensions while the glass unfolds around them. */
  :global(.glass-mini.forming) .open { transform: translateX(calc((100cqw - 64px) * var(--mini-fold))); }
  :global(.glass-mini.forming) .mini { --rg-depth-shadow: none !important; }
  :global(.glass-mini.forming) .tx {
    flex: 1;
    clip-path: inset(0 calc((100cqw - 64px) * var(--mini-fold)) 0 0);
  }
  :global(.glass-mini.forming) .prog { clip-path: inset(0 0 0 calc((100cqw - 64px) * var(--mini-fold))); }
  :global(.glass-mini.forming) .in :global(.cv) { clip-path: inset(0 round calc(14px + 10px * var(--mini-fold))); }
  :global(.glass-mini.forming) :is(.tx, .acts, .prog) { opacity: var(--mini-reveal); }
  :global(.glass-mini.forming) :is(.tx, .acts) {
    transform: translateY(calc(6px * (1 - var(--mini-reveal))));
  }
  :global(.glass-mini.forming) :is(.open, .acts) { will-change: transform, opacity; }
  .mini:not(.stacked) { will-change: opacity; }
  /* That hint turns the blur of the glass off. A transform gives it a layer as well. */
  :global(.liquid-glass) .mini:not(.stacked) { will-change: transform; }
  .tint { position: absolute; inset: 0; pointer-events: none; clip-path: inset(var(--rg-inset, 0) round var(--rg-round, 0px)); transition: opacity .35s ease-out; }
  .tint-base, .tint-peek { position: absolute; inset: 0; will-change: opacity; }
  .tint-base.settling, .tint-peek.settling { transition: opacity .22s var(--ease); }
  .tint-base.instant, .tint-peek.instant { transition: none; }
  .tint-l { position: absolute; inset: 0; opacity: 0; transition: opacity .48s ease-out; will-change: opacity; }
  .tint-l.on { opacity: 1; }
  .tint-l.instant { transition: none; }
  .open { position: relative; z-index: 1; flex: 1; min-width: 0; height: 100%; overflow: hidden; text-align: left; }
  .strip { position: relative; display: block; width: 100%; height: 100%; will-change: transform; }
  .strip.settling { transition: transform .22s var(--ease); }
  .strip.settling .in { transition: opacity .22s var(--ease); }
  .in { position: absolute; inset: 0; display: flex; align-items: center; gap: 12px; padding-right: 8px; min-width: 0; }
  .tx { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .t { font-size: var(--md); font-weight: 500; min-width: 0; }
  .a { font-size: var(--sm); color: var(--dim); }
  .acts { position: relative; z-index: 1; flex: none; display: flex; align-items: center; gap: 2px; }
  .play { flex: none; width: 40px; height: 44px; display: grid; place-items: center; }
  .play i { display: grid; place-items: center; transition: transform .26s var(--ease-spring); }
  .play:global(.pressing) i { transform: scale(.86); transition-duration: .09s; transition-timing-function: var(--ease); }
  .prog { position: absolute; z-index: 1; left: 8px; right: 8px; bottom: 0; height: 2px; border-radius: 1px; background: rgba(255, 255, 255, .12); }
  .prog i { display: block; transform-origin: left; will-change: transform; height: 100%; border-radius: inherit; background: #fff; }
  /* Side rail: song on top, progress line, then like / play / next in a row. */
  .mini.stacked { height: auto; flex-direction: column; align-items: stretch; gap: 0; padding: 0 8px 8px; }
  .stacked .open { flex: none; height: 64px; }
  .stacked .prog { position: relative; z-index: 1; left: 0; right: 0; bottom: auto; flex: none; margin: 0 2px 6px; }
  .acts.row { justify-content: space-around; gap: 0; height: 52px; }
  .play.big { width: 48px; height: 48px; border-radius: 50%; background: #fff; }
</style>

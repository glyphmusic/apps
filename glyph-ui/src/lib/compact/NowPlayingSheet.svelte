<script lang="ts">
  // compact/now_playing.rs sheet: slides up over the page, follows the
  // finger down to close. Header (chevron, "Playing from", ⋮) turns into a
  // small bar with cover / like / play once scrolled past the controls.
  // Cover carousel (swipe to skip), current lyric line, title 21 bold +
  // artist, like 24, seek, transport (68 px play), device / share / queue,
  // then the lyrics card (accent tile), artist card, "Next in queue", and
  // song info card.
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { fade } from "svelte/transition";
  import Cover from "../components/Cover.svelte";
  import HeroSlide from "./HeroSlide.svelte";
  import Decode from "../components/Decode.svelte";
  import { cornerK, cornerPx } from "../corners";
  import SongTitle from "../components/SongTitle.svelte";
  import SongBadges from "../components/SongBadges.svelte";
  import { seekSlider } from "../components/slider";
  import ThinBar from "../components/ThinBar.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import ToggleButton from "../components/ToggleButton.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import CoachMark from "../components/CoachMark.svelte";
  import IconAction from "./IconAction.svelte";
  import NpArtistCards from "./NpArtistCards.svelte";
  import VideoPlayer from "../pages/nowplaying/VideoPlayer.svelte";
  import { app } from "../state.svelte";
  import { audioFx } from "../audio-fx.svelte";
  import { saveMenu } from "../pages/lists/actions";
  import { jam } from "../jam.svelte";
  import { thisIcon, thisName } from "../connect";
  import { activeOutput, loadAudioOutputs, outputIcon, outputLabel } from "../outputs.svelte";
  import { t } from "../i18n.svelte";
  import { fmtTime } from "../fmt";
  import { accentTile, themeColors } from "../theme";
  import { ensureCoverPalette, getCoverPalette, rgbCss } from "./cover-palette.svelte";
  import { rating, splitArtists, trackKey, type Track } from "../api/types";
  import { fadeEdges, fx, haptic, press } from "../ui.svelte";
  import { phone, drag, holdCover, quietWhileMoving, shouldClose, SIDE, SWIPE_ACT } from "./cstate.svelte";
  import { carouselSlides, inferTrackSlideDir, makeSlideSnapshot, nextTrack, prevTrack, type TrackSlideSnapshot } from "./track-slide";
  import { isUnavailable, checkUnavailable } from "../unavailable.svelte";

  type CarSlides = { prev: Track | null; cur: Track; next: Track | null };
  type CarFrozen = CarSlides & { fromKey: string; fromIdx: number | null; doneAt: number; auto?: boolean; arrived?: boolean };
  const CAR_ANIM_MS = 280;
  const OPEN_MS = 420;
  const CLOSE_MS = 390;
  const DOCK = 0.045;
  const CLOSE_EASE = "cubic-bezier(.82,0,.76,1)";

  let vw = $state(typeof window !== "undefined" ? innerWidth : 390);
  let bodyH = $state(typeof window !== "undefined" ? Math.max(300, innerHeight - (app.npBgMode === "artist" ? 0 : 52)) : 700);
  let safeBottom = $state(0);
  let scroller: HTMLDivElement | undefined = $state();
  let contentEl: HTMLDivElement | undefined = $state();
  let lyBox: HTMLDivElement | undefined = $state();
  let carStrip: HTMLDivElement | undefined = $state();
  let scrolled = $state(0);
  let pull = $state(0);
  let ax = $state(0);
  let carSettling = $state(false);
  let carFrozen = $state<CarFrozen | null>(null);
  let carDragging = false;
  let carTimer = 0;
  let carRaf = 0;
  let carLast: TrackSlideSnapshot | null = null;
  let metaGen = $state(0);
  let metaDir = $state<-1 | 0 | 1>(0);
  let lyCur = $state<{ id: number; idx: number; text: string; dir: 1 | -1; anim: boolean } | null>(null);
  let lyOut = $state<{ id: number; text: string; dir: 1 | -1 } | null>(null);
  let lyTrackKey = "";
  let lySeq = 0;
  let lyTimer = 0;
  let vh = $state(innerHeight);
  // Animate the transform directly. A framework intro/outro would wait for
  // a preliminary animation to finish before starting the actual slide.
  let sheet: HTMLDivElement;
  let viewport: HTMLDivElement;
  let motion: Animation | undefined;
  let canReverse = false;
  let startFrame = 0;
  const expansion: Animation[] = [];

  function cancelExpansion() {
    cancelAnimationFrame(startFrame);
    viewport?.classList.remove("folding");
    for (const animation of expansion) animation.cancel();
    expansion.length = 0;
  }
  let offset = innerHeight;
  let moving = $state(true);
  let settled = $state(false);
  // Let the first visible card paint before mounting the rest of the
  // scroll content. A swipe or scroll takes priority over background work.
  let artistReady = $state(false);
  let queueReady = $state(false);
  let neighborsReady = $state(false);
  $effect(() => {
    if (!settled || !phone.npOpen || neighborsReady) return;
    if (scrolled > 0 || fx.reduce) {
      artistReady = queueReady = neighborsReady = true;
      return;
    }
    let frame = requestAnimationFrame(() => {
      artistReady = true;
      frame = requestAnimationFrame(() => {
        queueReady = true;
        frame = requestAnimationFrame(() => { neighborsReady = true; });
      });
    });
    return () => cancelAnimationFrame(frame);
  });
  let decorationsReady = $state(false);
  $effect(() => {
    if (!settled) return;
    // Restore the theme's own transitions after the initial fade.
    const timer = window.setTimeout(() => { decorationsReady = true; }, 400);
    return () => clearTimeout(timer);
  });
  const dragY = $derived(phone.npOpen ? pull || null
    : phone.npRise > 0 ? Math.max(0, vh - 64 - phone.npRise) : null);
  const translate = (px: number) => `translate3d(0, ${px}px, 0)`;

  let measured = $state(false);
  onMount(() => {
    phone.npMounted = true;
    // The safe insets and measured body height change the cover geometry.
    // Wait for that layout to reach the DOM before taking either endpoint.
    // The size bindings report after the next layout, not after tick().
    // Keep the sheet below the screen until then.
    sheet.style.transform = translate(innerHeight);
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => { void tick().then(() => { measured = true; }); });
    });
    return () => {
      cancelAnimationFrame(frame);
      motion?.cancel();
      cancelExpansion();
      motion = undefined;
      phone.npMounted = false;
    };
  });

  // Measure the resting artwork and the mini bar for both directions.
  function animateMiniBar(timing: KeyframeAnimationOptions, release: number) {
    const mini = document.querySelector<HTMLElement>('[data-part="mini-bar"]:not(.stacked)');
    if (!mini) return;
    const bar = mini.getBoundingClientRect();
    if (!bar.height || bar.top < 0 || bar.bottom > innerHeight + 1) return;
    const radius = getComputedStyle(mini).borderTopLeftRadius;
    const car = sheet.querySelector<HTMLElement>(".car, .bleed-hero");
    // The previous slide comes first in the DOM, one bar width offscreen.
    const thumb = mini.querySelector<HTMLElement>('[data-part="player-open"] .current .cv');
    // Finish the geometry before revealing the live bar. Offsets are in
    // eased progress, with the compact end at zero in both directions.
    const dock = DOCK;
    const round = 22 * cornerK();
    // Only a tap needs a short vertical lead-in. After a drag the sheet
    // is already at the release position, ready to fold into the bar.
    const leadIn = fullBleed && timing.direction === "reverse" && release === 0;
    const artworkSpan = 0.8;
    let bleedMotion: Animation | undefined;
    function animateArtwork(el: HTMLElement, frames: Keyframe[]) {
      if (leadIn) {
        for (const frame of frames) {
          if (typeof frame.offset === "number" && frame.offset > dock) {
            frame.offset = lerp(dock, frame.offset, artworkSpan);
          }
        }
        frames.push({ ...frames[frames.length - 1], offset: 1 });
      }
      expansion.push(el.animate(frames, timing));
    }
    let top = 0;
    if (car && thumb && !low && !scrolled && thumb.clientWidth && car.clientWidth) {
      const small = thumb.getBoundingClientRect();
      // During a track change the outgoing slide can already be leaving.
      if (small.left < bar.left || small.right > bar.right) return;
      const large = car.getBoundingClientRect();
      top = Math.max(0, large.top - (small.top - bar.top));
      const dx = small.left + small.width / 2 - (large.left + large.width / 2);
      const scaleX = small.width / large.width;
      const scaleY = small.height / large.height;
      const insetY = small.top - bar.top - (large.top - top);
      const steps = [0, 0.04, 0.08, 0.16, 0.25, 0.4, 0.55, 0.75, 1];
      if (fullBleed) {
        // A moving overflow edge reveals the controls without rasterizing
        // a full-screen clip-path every frame. Counter the offset inside
        // the scaled viewport so the cover follows the same path throughout.
        const span = leadIn ? artworkSpan : 1;
        const hidden = innerHeight - large.height;
        const windowFrames: Keyframe[] = [];
        const contentFrames: Keyframe[] = [];
        function frame(k: number, cut: number, progress = span * k) {
          const offset = lerp(dock, 1, progress);
          const x = dx * (1 - k), y = lerp(small.top, release, progress);
          const sx = lerp(scaleX, 1, k), sy = lerp(scaleY, 1, k);
          windowFrames.push({
            offset,
            transform: `translate3d(${x}px, ${y}px, 0) scale(${sx}, ${sy}) translateY(${-cut}px)`,
          });
          contentFrames.push({ offset, transform: translate(cut) });
        }
        frame(0, hidden);
        frame(0.35, hidden);
        frame(0.6, 0);
        frame(1, 0);
        if (leadIn) frame(1, 0, 1);
        viewport.classList.add("folding");
        expansion.push(sheet.animate([{ ...contentFrames[0], offset: 0 }, ...contentFrames], timing));
        bleedMotion = viewport.animate([{ ...windowFrames[0], offset: 0 }, ...windowFrames], timing);
        // Blend a narrow strip of the backdrop over the cover. Masking
        // the entire moving carousel needs a second full artwork texture.
        const fade = car.querySelector<HTMLElement>(".fold-fade");
        if (fade) animateArtwork(fade, [
          { opacity: 0 }, { opacity: 0, offset: 0.35 },
          { opacity: 1, offset: 0.6 }, { opacity: 1, offset: 1 },
        ]);
        const image = car.querySelector<HTMLElement>(".hc.current .crop");
        if (image) {
          const side = Math.max(large.width, large.height);
          const crop = steps.map(k => {
            const sx = lerp(scaleX, 1, k), sy = lerp(scaleY, 1, k);
            const zoom = Math.max(large.width * sx, large.height * sy) / side;
            return {
              offset: lerp(dock, 1, k),
              transform: `scale(${zoom / sx}, ${zoom / sy})`,
            };
          });
          animateArtwork(image, [{ ...crop[0], offset: 0 }, ...crop]);
        }
      } else {
        const compactCover = {
          transform: `translate3d(${dx}px, ${insetY}px, 0) scale(${scaleX}, ${scaleY})`,
        };
        animateArtwork(car, [
          compactCover,
          { ...compactCover, offset: dock },
          { transform: "translate3d(0, 0, 0) scale(1, 1)", offset: 1 },
        ]);
        const cover = car.querySelector<HTMLElement>(".current .cv");
        if (cover) {
          const smallR = parseFloat(getComputedStyle(thumb).borderTopLeftRadius);
          const largeR = parseFloat(getComputedStyle(cover).borderTopLeftRadius);
          // A rounded clip can follow the scale without repainting the
          // cover texture for every intermediate border radius.
          const corners = steps.map(k => ({
            offset: lerp(dock, 1, k),
            clipPath: `inset(0px round ${lerp(smallR, largeR, k) / lerp(scaleX, 1, k)}px)`,
          }));
          animateArtwork(cover, [{ ...corners[0], offset: 0 }, ...corners]);
        }
      }
      // Keep the title and controls directly below the growing artwork.
      const info = sheet.querySelector<HTMLElement>('[data-part="now-playing-meta"]');
      if (info && fullBleed) {
        animateArtwork(info, [
          { opacity: 0 }, { opacity: 0, offset: 0.55 }, { opacity: 1, offset: 1 },
        ]);
      } else if (info) animateArtwork(info, [
        { transform: translate(insetY + small.height - large.height), opacity: 0 },
        { opacity: 0, offset: 0.14 },
        { opacity: 1, offset: 0.34 },
        { transform: translate(0), opacity: 1, offset: 1 },
      ]);
    }
    const header = sheet.querySelector<HTMLElement>(".hdr");
    if (header) expansion.push(header.animate([
      { opacity: 0 }, { opacity: 0, offset: 0.55 }, { opacity: 1 },
    ], timing));
    const right = innerWidth - bar.right;
    const bottom = innerHeight - top - bar.height;
    expansion.push(sheet.animate([
      { opacity: 0 }, { opacity: 1, offset: dock }, { opacity: 1 },
    ], timing));
    if (bleedMotion) return bleedMotion;
    const compact = {
      transform: translate(bar.top - top),
      clipPath: `inset(${top}px ${right}px ${bottom}px ${bar.left}px round ${radius})`,
    };
    const frames: Keyframe[] = [compact, { ...compact, offset: dock }];
    return sheet.animate([
      ...frames,
      {
        transform: translate(release),
        clipPath: `inset(0px round ${round}px ${round}px 0px 0px)`,
      },
    ], timing);
  }

  function parkSheet() {
    offset = innerHeight;
    sheet.style.transform = translate(offset);
    phone.npMounted = false;
    pull = scrolled = 0;
    if (scroller) scroller.scrollTop = 0;
  }

  function moveSheet(open: boolean, drag: number | null, reduce: boolean) {
    if (open || drag !== null) {
      if (!phone.npMounted) offset = innerHeight;
      phone.npMounted = true;
    }
    if (motion) {
      if (canReverse && drag === null && !reduce) {
        cancelAnimationFrame(startFrame);
        // reverse() at time zero jumps to the far end of the animation.
        if (!open && motion.currentTime === 0 && motion.effect?.getTiming().direction === "normal") {
          motion.cancel();
          motion = undefined;
          cancelExpansion();
          parkSheet();
          return;
        }
        // A second tap should retrace the current frame, including the clip and cover.
        motion.reverse();
        for (const animation of expansion) animation.reverse();
        quietWhileMoving(OPEN_MS);
        return;
      }
      // Sample only on reversal, never during the per-frame drag path.
      offset = sheet.getBoundingClientRect().top;
      motion.cancel();
      cancelExpansion();
      motion = undefined;
    }
    moving = true;
    // Keep the entire player under the finger. Only a committed dismissal
    // moves the artwork toward the thumbnail, starting at the release offset.
    if (drag !== null) {
      offset = drag;
      sheet.style.transform = translate(drag);
      return;
    }
    if (!open) pull = 0;
    const from = offset;
    offset = open ? 0 : innerHeight;
    // Measure the cover in the sheet's resting coordinates in either direction.
    sheet.style.transform = translate(0);
    const finish = () => {
      if (phone.npOpen) {
        offset = 0;
        sheet.style.transform = translate(0);
        moving = false;
        settled = true;
      } else {
        parkSheet();
      }
    };
    const distance = Math.min(1, Math.abs(offset - from) / innerHeight);
    if (reduce || !distance || !sheet.animate) { finish(); return; }
    // A tap starts from rest. Keep the momentum of a swipe or reversal.
    const tap = open && distance === 1;
    // Even near the bar the cover still has to shrink to a thumbnail.
    const minDuration = !open && settled ? 260 : 0;
    const duration = Math.max(minDuration, Math.round((tap ? OPEN_MS : open ? 300 : CLOSE_MS) * Math.sqrt(distance)));
    const easing = tap ? "cubic-bezier(.32,0,.26,1)" : "cubic-bezier(.25,.5,.5,1)";
    quietWhileMoving(duration);
    // Let the browser start the slide when ready so mounting cannot skip frames.
    const timing: KeyframeAnimationOptions = { duration, fill: "both", easing };
    const collapse = !open && settled;
    const morph = tap ? animateMiniBar(timing, 0) : collapse ? animateMiniBar({
      ...timing, direction: "reverse",
      // Reversed playback mirrors the curve too. Ease into the mini bar.
      easing: CLOSE_EASE,
    }, from) : undefined;
    canReverse = !!morph && (tap || from === 0);
    const slide = morph || sheet.animate(
      [{ transform: translate(from) }, { transform: translate(offset) }],
      timing,
    );
    motion = slide;
    if (morph && tap) {
      const parts = [slide, ...expansion];
      for (const part of parts) {
        part.pause();
        part.currentTime = 0;
      }
      // Decode the big artwork first (capped), so the first frames of the
      // slide do not wait on the image. Then paint the sheet at its source
      // before starting the clock.
      const images = [...sheet.querySelectorAll<HTMLImageElement>(".car .current img, .hc.current img")];
      const decoded = Promise.all(images.map((img) => img.decode?.().catch(() => {})));
      void Promise.race([decoded, new Promise((done) => setTimeout(done, 160))]).then(() => {
        if (motion !== slide) return;
        startFrame = requestAnimationFrame(() => {
          startFrame = requestAnimationFrame(() => {
            if (motion !== slide) return;
            for (const part of parts) if (part.playState === "paused") part.play();
          });
        });
      });
    }
    slide.onfinish = slide.oncancel = () => {
      if (motion !== slide) return;
      motion = undefined;
      slide.cancel();
      cancelExpansion();
      finish();
    };
  }

  $effect(() => {
    if (!measured) return;
    const open = phone.npOpen, drag = dragY, reduce = fx.reduce;
    if (!open && drag === null && !untrack(() => phone.npMounted)) return;
    untrack(() => moveSheet(open, drag, reduce));
  });
  const cur = $derived(app.player.current!);
  const metaKey = $derived(metaGen > 0 ? `np-meta:${metaGen}:${trackKey(cur)}` : "");
  const lines = $derived(app.lyrics.lyrics?.synced ? app.lyrics.lyrics.lines : []);
  const showLyricLine = $derived(app.config.ui.np_lyric_line !== false);
  const active = $derived.by(() => {
    const ms = app.position * 1000 + (app.lyrics.lyrics?.offset_ms ?? 0);
    let a = -1;
    for (let i = 0; i < lines.length; i++) if ((lines[i].time_ms ?? 0) <= ms) a = i; else break;
    return a;
  });
  const lerp = (a: number, b: number, k: number) => a + (b - a) * k;
  const availH = $derived(Math.max(240, bodyH - safeBottom));
  const c = $derived(Math.min(1, Math.max(0, (660 - availH) / 220)));
  // Low screens (phone turned sideways): the cover moves to the left and the
  // song, seek bar and buttons sit next to it instead of below.
  const low = $derived(bodyH < 470 && vw > bodyH * 1.2);
  const bgMode = $derived(app.npBgMode);
  const fullBleed = $derived(bgMode === "artist" && !app.videoMode && !low);
  const basePadTop = $derived(Math.round(lerp(12, 6, c)));
  const baseLineMt = $derived(Math.round(lerp(18, 8, c)));
  const baseTitleGapNoLine = $derived(Math.round(lerp(24, 12, c)));
  const titleGapWithLine = $derived(Math.round(lerp(10, 6, c)));
  const baseSeekMt = $derived(Math.round(fullBleed ? lerp(20, 10, c) : lerp(16, 8, c)));
  const baseTrMt = $derived(Math.round(fullBleed ? lerp(14, 6, c) : lerp(10, 4, c)));
  const playBtn = $derived(Math.round(lerp(56, 46, c)));
  const baseToolsMt = $derived(Math.round(fullBleed ? lerp(10, 4, c) : lerp(6, 2, c)));
  const hasLyrics = $derived(app.lyrics.loading || lines.length > 0 || (app.lyrics.lyrics?.lines.length ?? 0) > 0);
  const upcoming = $derived(app.upcoming(4));
  const hasNextCard = $derived(!app.videoMode || upcoming.length > 0);
  const baseCardMt = $derived(Math.round(fullBleed ? (hasLyrics ? lerp(24, 12, c) : lerp(16, 10, c)) : (hasLyrics ? lerp(22, 10, c) : lerp(12, 8, c))));
  const peek = $derived(Math.round(hasNextCard ? lerp(56, 42, c) : lerp(16, 8, c)));
  const lineShown = $derived(!app.videoMode && showLyricLine && !!lyCur);
  const lineReserve = $derived(showLyricLine && lines.length > 0 ? baseLineMt + 22 + titleGapWithLine - baseTitleGapNoLine : 0);
  const baseOverhead = $derived(
    (fullBleed ? 0 : basePadTop) + baseTitleGapNoLine + 52 + lineReserve + baseSeekMt + 34 + baseTrMt + playBtn + baseToolsMt + 40 + (hasNextCard ? baseCardMt : 0) + peek
  );
  const art = $derived(low
    ? Math.max(120, Math.min(Math.round(vw * 0.42), availH - basePadTop - 28))
    : Math.max(96, Math.min(vw - SIDE * 2, availH - baseOverhead)));
  const bleedHeroH = $derived(Math.max(260, Math.min(Math.round(availH * 0.56), Math.round(vw * 1.35), availH - baseOverhead + 38)));
  // Leave more of the artist banner visible when it follows the controls.
  const actualLineDelta = $derived(lineShown ? 0 : lineReserve);
  const extraH = $derived(
    low || app.videoMode
      ? 0
      : fullBleed
        ? Math.max(0, availH - baseOverhead - (bleedHeroH - 38) + actualLineDelta)
        : Math.max(0, availH - baseOverhead - art + actualLineDelta)
  );
  const breatheH = $derived(Math.min(extraH, hasLyrics ? 96 : 48));
  const extraPadTop = $derived(fullBleed ? 0 : Math.round(breatheH * 0.22));
  const extraCoverGap = $derived(Math.round(breatheH * (fullBleed ? 0.22 : 0.20)));
  const extraSeek = $derived(Math.round(breatheH * 0.18));
  const extraTr = $derived(Math.round(breatheH * 0.16));
  const extraTools = $derived(Math.round(breatheH * 0.10));
  const extraCard = $derived(Math.max(0, breatheH - extraPadTop - extraCoverGap - extraSeek - extraTr - extraTools));

  const padTop = $derived(basePadTop + extraPadTop);
  const lineMt = $derived(baseLineMt + extraCoverGap);
  const titleMt = $derived(lineShown ? titleGapWithLine : baseTitleGapNoLine + extraCoverGap);
  const seekMt = $derived(baseSeekMt + extraSeek);
  const trMt = $derived(baseTrMt + extraTr);
  const toolsMt = $derived(baseToolsMt + extraTools);
  const cardMt = $derived(baseCardMt + extraCard);
  const sk = $derived(Math.min(1, Math.max(0, (scrolled - art - (180 - Math.round(c * 24))) / 40)));
  const dur = $derived(app.duration ?? 0);
  const frac = $derived(dur ? Math.min(1, app.position / dur) : 0);
  // Mobile A-B section loop: tap the A-B button to set A at the current
  // moment, tap again to set B. The ends can then be dragged on the bar.
  let seekWrap: HTMLDivElement | undefined = $state();
  const loopA = $derived(app.player.loop_a);
  const loopB = $derived(app.player.loop_b);
  const loopSaved = $derived(app.loopSaved(cur));
  const laPct = $derived(dur && loopA != null ? Math.min(100, Math.max(0, (loopA / dur) * 100)) : null);
  const lbPct = $derived(dur && loopB != null ? Math.min(100, Math.max(0, (loopB / dur) * 100)) : null);
  function tapLoop() {
    if (!dur) return;
    const pos = app.position;
    haptic("tick");
    if (loopA == null) { app.setLoop(pos, null); return; }
    if (Math.abs(pos - loopA) < 1) return;
    app.setLoop(Math.min(loopA, pos), Math.max(loopA, pos));
  }
  function dragLoop(start: boolean) {
    return (e: PointerEvent) => {
      e.stopPropagation();
      const el = e.currentTarget as HTMLElement;
      el.setPointerCapture(e.pointerId);
      const move = (ev: PointerEvent) => {
        if (!seekWrap || !dur) return;
        const r = seekWrap.getBoundingClientRect();
        const pos = Math.min(1, Math.max(0, (ev.clientX - r.left) / r.width)) * dur;
        if (start) app.setLoop(Math.min(pos, app.player.loop_b ?? dur), app.player.loop_b ?? null);
        else app.setLoop(app.player.loop_a ?? null, Math.max(pos, app.player.loop_a ?? 0));
      };
      el.addEventListener("pointermove", move);
      el.addEventListener("pointerup", () => {
        el.removeEventListener("pointermove", move);
        // A saved section follows the new ends.
        if (app.loopSaved(cur)) app.saveLoop(cur, true, true);
      }, { once: true });
    };
  }
  const prev =$derived(prevTrack(app.queue, app.player.repeat));
  const next = $derived(nextTrack(upcoming, app.queue, app.player.repeat));
  const viewPrev = $derived(carFrozen ? carFrozen.prev : prev);
  const viewCur = $derived(carFrozen ? carFrozen.cur : cur);
  const viewNext = $derived(carFrozen ? carFrozen.next : next);
  const showSides = $derived(neighborsReady || ax !== 0 || !!carFrozen);
  const slides = $derived(carouselSlides(showSides ? viewPrev : null, viewCur, showSides ? viewNext : null, ax));
  const remote = $derived(app.devices.find((d) => d.active && d.kind !== "this"));
  // Android: where this phone plays (speaker, Bluetooth box, headphones).
  if (app.platform === "android") void loadAudioOutputs();
  // The phone speaker alone stays "This phone"; a box or headphones show their name.
  const localOut = $derived.by(() => {
    const o = app.platform === "android" ? activeOutput(app.config.audio.output_device) : null;
    return o && (o.kind !== "speaker" || app.config.audio.output_device) ? o : null;
  });
  const tile = $derived(accentTile(0.24, 0.5, themeColors(app.config.visuals.theme).accent));
  // Side covers start fully off screen (a safe gap so no edge peeks in).
  const slideStep = $derived(fullBleed ? vw : Math.max(art + SIDE, Math.ceil((vw + art) / 2)) + 16);

  // Both artwork modes reuse the mini bar palette. A second full-screen
  // copy of the image with a live blur is expensive to slide on Android.
  const useCoverColor = $derived(bgMode === "cover" || fullBleed);
  function coverGlowOf(pal: ReturnType<typeof getCoverPalette>): string {
    if (!pal) return "";
    const dark = rgbCss(pal[0]);
    const mid = rgbCss(pal[1]);
    return [
      `radial-gradient(ellipse 95% 62% at 50% 30%, rgba(${mid}, .48) 0%, rgba(${dark}, .28) 44%, transparent 78%)`,
      `linear-gradient(180deg, rgba(${dark}, .42) 0%, rgba(${mid}, .16) 36%, transparent 72%)`,
    ].join(", ");
  }
  const coverPal = $derived(useCoverColor ? getCoverPalette(viewCur) : null);
  $effect(() => {
    if (!useCoverColor) return;
    ensureCoverPalette(cur);
    if (!neighborsReady) return;
    if (prev) ensureCoverPalette(prev);
    if (next) ensureCoverPalette(next);
  });
  const coverGlow = $derived(coverGlowOf(coverPal));
  const peekTrack = $derived(ax < 0 ? viewNext : ax > 0 ? viewPrev : null);
  const rawPeekGlow = $derived(useCoverColor && peekTrack ? coverGlowOf(getCoverPalette(peekTrack)) : "");
  let lastPeekGlow = $state("");
  $effect(() => {
    if (rawPeekGlow) lastPeekGlow = rawPeekGlow;
    else if (!useCoverColor) lastPeekGlow = "";
  });
  const peekGlow = $derived(useCoverColor ? (rawPeekGlow || (carSettling ? lastPeekGlow : "")) : "");
  const peekSpan = $derived(Math.max(140, Math.min(slideStep, vw * 0.72)));
  const peekK = $derived(rawPeekGlow ? Math.min(1, Math.abs(ax) / peekSpan) : 0);
  let glowSlots = $state<[string, string]>(["", ""]);
  let glowSlot = $state<0 | 1>(0);
  $effect(() => {
    const g = coverGlow;
    untrack(() => {
      if (!g) return;
      if (!glowSlots[0] && !glowSlots[1]) {
        glowSlots = [g, ""];
        glowSlot = 0;
        return;
      }
      if (glowSlots[glowSlot] === g) return;
      const nextSlot: 0 | 1 = glowSlot === 0 ? 1 : 0;
      const copy: [string, string] = [glowSlots[0], glowSlots[1]];
      copy[nextSlot] = g;
      glowSlots = copy;
      glowSlot = nextSlot;
    });
  });

  function finishCarSlide() {
    carTimer = 0;
    const nextBg = useCoverColor ? coverGlowOf(getCoverPalette(cur)) : "";
    if (nextBg) {
      const copy: [string, string] = [glowSlots[0], glowSlots[1]];
      copy[glowSlot] = nextBg;
      glowSlots = copy;
    }
    carSettling = false;
    ax = 0;
    carFrozen = null;
  }
  // Minimizing keeps video mode active so playback continues in the background.
  const close = () => {
    phone.videoPickerOpen = false;
    phone.npOpen = false;
  };
  const fromTarget = $derived(app.playingFromTarget());

  function setVideoMode(on: boolean) {
    if (app.videoMode === on) return;
    if (!on) {
      phone.videoPickerOpen = false;
    }
    app.videoMode = on;
  }

  function cancelCarAnim() {
    if (carRaf) cancelAnimationFrame(carRaf);
    carRaf = 0;
    clearTimeout(carTimer);
    carTimer = 0;
  }

  function startCarAutoSlide(oldCur: Track, incoming: Track, dir: -1 | 1) {
    cancelCarAnim();
    const step = slideStep;
    carFrozen = {
      prev: dir === 1 ? incoming : null,
      cur: oldCur,
      next: dir === -1 ? incoming : null,
      fromKey: trackKey(oldCur),
      fromIdx: null,
      doneAt: performance.now() + CAR_ANIM_MS,
      auto: true,
    };
    carSettling = false;
    ax = 0;
    carRaf = requestAnimationFrame(() => {
      carRaf = 0;
      if (!carFrozen?.auto) return;
      void carStrip?.offsetWidth;
      carSettling = true;
      ax = dir * step;
      carTimer = window.setTimeout(finishCarSlide, CAR_ANIM_MS + 30);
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
      if (!carLast) {
        carLast = snap;
        return;
      }

      const f = carFrozen;
      if (f && !f.auto && !f.arrived && (cKey !== f.fromKey || qIdx !== f.fromIdx)) {
        f.arrived = true;
        carLast = snap;
        metaDir = ax < 0 ? -1 : ax > 0 ? 1 : 0;
        metaGen += 1;
        cancelCarAnim();
        const wait = Math.max(0, f.doneAt - performance.now());
        carTimer = window.setTimeout(finishCarSlide, wait);
        return;
      }

      if (cKey !== carLast.curKey) {
        const prevSnap = carLast;
        carLast = snap;
        const dir = !fx.reduce && !carDragging && !app.videoMode
          ? inferTrackSlideDir(prevSnap, { curKey: cKey, idx: snap.idx, len: snap.len }, app.recentSkipDir())
          : 0;
        metaDir = dir;
        metaGen += 1;
        if (dir !== 0) {
          startCarAutoSlide(prevSnap.cur, c, dir);
        } else if (f) {
          cancelCarAnim();
          carSettling = false;
          ax = 0;
          carFrozen = null;
        }
        return;
      }

      if (snap.idx != null) carLast = snap;
    });
  });

  // Elevator transition for the single lyric line below the cover.
  $effect(() => {
    const cKey = trackKey(cur);
    const i = active;
    const text = i >= 0 ? (lines[i]?.text ?? "") : "";
    untrack(() => {
      if (cKey !== lyTrackKey) {
        lyTrackKey = cKey;
        clearTimeout(lyTimer);
        lyTimer = 0;
        lyOut = null;
        lyCur = i >= 0 ? { id: ++lySeq, idx: i, text, dir: 1, anim: false } : null;
        return;
      }
      if (i < 0) {
        clearTimeout(lyTimer);
        lyTimer = 0;
        lyOut = null;
        lyCur = null;
        return;
      }
      if (!lyCur) {
        lyCur = { id: ++lySeq, idx: i, text, dir: 1, anim: !fx.reduce };
        return;
      }
      if (i === lyCur.idx && text === lyCur.text) return;
      const dir: 1 | -1 = i < lyCur.idx ? -1 : 1;
      clearTimeout(lyTimer);
      if (fx.reduce) {
        lyOut = null;
        lyCur = { id: ++lySeq, idx: i, text, dir, anim: false };
        return;
      }
      lyOut = { id: lyCur.id, text: lyCur.text, dir };
      lyCur = { id: ++lySeq, idx: i, text, dir, anim: true };
      lyTimer = window.setTimeout(() => {
        lyTimer = 0;
        lyOut = null;
      }, 320);
    });
  });

  onDestroy(() => {
    cancelCarAnim();
    clearTimeout(lyTimer);
    phone.videoPickerOpen = false;
  });
  // Measured right away (before the first picture): sizes that arrive a
  // frame later would change the cover size while the sheet slides up.
  $effect(() => {
    if (!scroller) return;
    vw = scroller.clientWidth || vw;
    bodyH = scroller.clientHeight || bodyH;
  });
  $effect(() => {
    void bodyH;
    if (!contentEl) return;
    const pb = parseFloat(getComputedStyle(contentEl).paddingBottom);
    if (Number.isFinite(pb)) safeBottom = Math.max(0, pb - 32);
  });
  // The first time straight to the line (no scroll animation while the
  // card fades in), later lines glide.
  let lyPlaced: HTMLDivElement | undefined;
  $effect(() => {
    const i = active;
    if (!phone.npMounted) { lyPlaced = undefined; return; }
    if (i < 0 || !lyBox) return;
    const el = lyBox.children[i] as HTMLElement | undefined;
    if (!el) return;
    const first = lyPlaced !== lyBox;
    lyPlaced = lyBox;
    lyBox.scrollTo({ top: Math.max(0, el.offsetTop - (lyBox.clientHeight - el.offsetHeight) * 0.42), behavior: first ? "instant" : "smooth" });
  });
  function carouselMove(dx: number) {
    carDragging = true;
    cancelCarAnim();
    if (carFrozen) carFrozen = null;
    carSettling = false;
    ax = (dx > 0 && !prev) || (dx < 0 && !next) ? dx * 0.35 : dx;
  }

  function carouselEnd(dx: number, _dy: number, vx: number) {
    carDragging = false;
    const goNext = dx <= -SWIPE_ACT || (vx < -0.4 && dx < -18);
    const goPrev = !!prev && (dx >= SWIPE_ACT || (vx > 0.4 && dx > 18));
    if ((goNext && next) || goPrev) {
      const ms = fx.reduce ? 0 : CAR_ANIM_MS;
      cancelCarAnim();
      carFrozen = { prev, cur, next, fromKey: trackKey(cur), fromIdx: app.queue.index, doneAt: performance.now() + ms };
      carSettling = !fx.reduce;
      ax = goNext ? -slideStep : slideStep;
      carTimer = window.setTimeout(finishCarSlide, 1800);
      haptic("tick");
      if (goNext) app.next();
      else app.previousSong();
      return;
    }
    // Without a preview, keep the current cover until Next resolves.
    if (goNext) app.next();
    cancelCarAnim();
    carSettling = !fx.reduce;
    ax = 0;
    if (!fx.reduce) carTimer = window.setTimeout(() => { carTimer = 0; carSettling = false; }, CAR_ANIM_MS + 20);
  }
  $effect(() => { if (queueReady) for (const u of upcoming) checkUnavailable(u.track); });
</script>

<svelte:window bind:innerHeight={vh} />

<div class="viewport" bind:this={viewport} class:parked={!phone.npMounted && !phone.npOpen && !phone.npRise}>
<div class="sheet" bind:this={sheet} class:bleed={fullBleed} class:moving data-part="now-playing"
  class:entering={!settled} class:revealing={settled && !decorationsReady && !fx.reduce}
  inert={!phone.npOpen} style:border-radius={moving && (!fullBleed || pull > 0 || phone.npRise > 0) ? `${cornerPx(22)} ${cornerPx(22)} 0 0` : undefined}>
  <div class="glow" style:opacity={coverGlow || peekGlow ? (app.videoMode ? 0.3 : Math.max(0.16, 1 - sk * 0.84)) : 0}>
    <div class="glow-base" class:settle={carSettling} class:instant={fx.reduce} style:opacity={1 - peekK}>
      <div class="glow-l" class:on={glowSlot === 0 && !!glowSlots[0]} class:instant={fx.reduce} style:background={glowSlots[0]}></div>
      <div class="glow-l" class:on={glowSlot === 1 && !!glowSlots[1]} class:instant={fx.reduce} style:background={glowSlots[1]}></div>
    </div>
    <div class="glow-peek" class:settle={carSettling} class:instant={fx.reduce} style:opacity={peekK} style:background={peekGlow}></div>
  </div>
  <div class="hdr" class:bleed-hdr={fullBleed} style:background="rgba(15,15,15,{0.94 * sk})"
    use:drag={{ axis: "y", move: (_, dy) => (pull = Math.max(0, dy)), end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) { close(); return; } pull = 0; } }}>
    {#if sk < 0.5}
      <div class="normal" style:opacity={1 - sk * 2}>
        {#if fullBleed}
          <button type="button" class="bleed-btn" aria-label={t("nav.back")} onclick={close}>
            <Icon name="chevron-down" size={20} color="#fff" />
          </button>
          {#if app.queue.context && fromTarget}
            <button class="from link bleed-from" onclick={() => { if (app.openPlayingFrom()) close(); }}>
              <span class="pf">{t("np.playing_from")}</span>
              <span class="pn-row"><span class="pn trunc">{app.queue.context}</span><Icon name="chevron-right" size={13} color="rgba(255,255,255,.78)" /></span>
            </button>
          {:else}
            <div class="from bleed-from">
              {#if app.queue.context}<span class="pf">{t("np.playing_from")}</span><span class="pn trunc">{app.queue.context}</span>
              {:else}<span class="pn">{t("nav.now_playing")}</span>{/if}
            </div>
          {/if}
          <button type="button" class="bleed-btn" data-guide="np-menu" aria-label={t("tip.ellipsis-vertical")} onclick={(e) => app.openCtx({ x: e.clientX, y: e.clientY, track: cur, nowPlaying: true })}>
            <Icon name="ellipsis-vertical" size={18} color="#fff" />
          </button>
        {:else}
          <IconAction name="chevron-down" onclick={close} />
          {#if app.queue.context && fromTarget}
            <!-- "Playing from": a tap opens that playlist, album or artist. -->
            <button class="from link" onclick={() => { if (app.openPlayingFrom()) close(); }}>
              <span class="pf">{t("np.playing_from")}</span>
              <span class="pn-row"><span class="pn trunc">{app.queue.context}</span><Icon name="chevron-right" size={13} color="var(--dim)" /></span>
            </button>
          {:else}
            <div class="from">
              {#if app.queue.context}<span class="pf">{t("np.playing_from")}</span><span class="pn trunc">{app.queue.context}</span>
              {:else}<span class="pn">{t("nav.now_playing")}</span>{/if}
            </div>
          {/if}
          <span data-guide="np-menu" style="display: inline-flex"><IconAction name="ellipsis-vertical" onclick={(e) => app.openCtx({ x: e.clientX, y: e.clientY, track: cur, nowPlaying: true })} /></span>
        {/if}
      </div>
    {:else}
      <button class="mb" style:opacity={sk * 2 - 1} onclick={() => scroller?.scrollTo({ top: 0, behavior: "smooth" })}>
        <Cover track={cur} size={40} radius={4} />
        <span class="mt"><span class="t"><SongTitle badges={false} rating={rating(cur)} track={cur}><Decode text={cur.title} key={metaKey} dur={0.48} /></SongTitle></span>
          {#if remote}<span class="dev"><Icon name="cast" size={12} color="var(--accent)" />{remote.name}</span>{:else}<span class="a" style="display: flex; align-items: center; gap: 5px; min-width: 0"><span class="trunc"><Decode text={cur.artist} key={metaKey} dur={0.56} /></span><SongBadges track={cur} rating={rating(cur)} /></span>{/if}</span>
        <ToggleButton name="heart" size={20} on={app.isLiked(cur)} accent="var(--accent)" onclick={() => app.toggleLike(cur)} oncontextmenu={saveMenu(cur)} />
        <span class="p34" onclick={(e) => { e.stopPropagation(); app.togglePlay(); }} onkeydown={() => {}} role="button" tabindex="-1"><PlayGlyph loading={app.loading} playing={app.playing} size={13} button={34} /></span>
        <span class="prog"><i style:transform="scaleX({frac})"></i></span>
      </button>
    {/if}
  </div>

  <div data-part="now-playing-body" class="scroll body" bind:this={scroller} bind:clientWidth={vw} bind:clientHeight={bodyH} use:fadeEdges={{ active: settled && (!fullBleed || scrolled > 0), top: fullBleed ? 0 : 18, bottom: 18 }} onscroll={() => (scrolled = scroller?.scrollTop ?? 0)}
    use:drag={{ axis: "y", onlyAtTop: () => (scroller?.scrollTop ?? 0) <= 0, move: (_, dy) => (pull = Math.max(0, dy)), end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) { close(); return; } pull = 0; } }}>
    <div class="content" class:bleed-content={fullBleed} bind:this={contentEl} style:padding-top={fullBleed ? "0px" : `${padTop}px`}>
      <div class="hero" class:low>
      <div data-part="now-playing-cover" class="art">
      {#if app.videoMode}
        <div class="vstage">
          <VideoPlayer compact={true} onOpenPicker={() => (phone.videoPickerOpen = true)} />
        </div>
      {:else if fullBleed}
        <div class="bleed-hero" style:height="{bleedHeroH}px" use:holdCover={{ label: viewCur.title }} use:drag={{ axis: "x", move: carouselMove, end: carouselEnd }}>
          <div class="art-fade">
            <div class="hz" style:transform="scale({1 + Math.min(1, Math.max(0, scrolled / 320)) * 0.28})">
              <div class="strip" bind:this={carStrip} class:settle={carSettling} style:transform="translateX({ax}px)">
                {#each slides as s (s.id)}
                  <span class="hc" class:current={s.pos === 0} style:left="{s.pos * slideStep}px">
                    <HeroSlide track={s.track} width={vw} height={bleedHeroH} off={ax ? s.pos * slideStep + ax : 0} />
                  </span>
                {/each}
              </div>
            </div>
          </div>
          <div class="fold-fade" style:background-image={coverGlow || "none"}
            style:background-size="100% {vh}px" style:background-position="0 {-bleedHeroH * 0.66}px"></div>
        </div>
      {:else}
        <div class="car" style:width="{art}px" style:height="{art}px" use:holdCover={{ label: viewCur.title }} use:drag={{ axis: "x", move: carouselMove, end: carouselEnd }}>
          <div class="strip" bind:this={carStrip} class:settle={carSettling} style:transform="translateX({ax}px)">
            {#each slides as s (s.id)}
              <span class="c" class:current={s.pos === 0} style:left="{s.pos * slideStep}px"><Cover track={s.track} size={art} radius={8} /></span>
            {/each}
          </div>
        </div>
      {/if}
      </div>
      <div data-part="now-playing-meta" class="info">
      {#if !app.videoMode && showLyricLine && lyCur}
        <button class="line" transition:fade={{ duration: 150 }} style:margin-top="{lineMt}px" onclick={() => (phone.lyricsOpen = true)}>
          {#if lyOut}
            {#key lyOut.id}
              <span class="line-tx trunc" class:out-up={lyOut.dir === 1} class:out-down={lyOut.dir === -1} aria-hidden="true">{lyOut.text}</span>
            {/key}
          {/if}
          {#key lyCur.id}
            <span class="line-tx trunc" class:in-up={lyCur.anim && lyCur.dir === 1} class:in-down={lyCur.anim && lyCur.dir === -1}>{lyCur.text}</span>
          {/key}
        </button>
      {/if}
      <div class="title" style:margin-top="{app.videoMode ? 16 : titleMt}px">
        {#key !fx.ascii && !fx.reduce ? metaGen : 0}
          <span class="tc" class:meta-next={!fx.ascii && !fx.reduce && metaGen > 0 && metaDir === -1} class:meta-prev={!fx.ascii && !fx.reduce && metaGen > 0 && metaDir === 1} class:meta-fade={!fx.ascii && !fx.reduce && metaGen > 0 && metaDir === 0}>
            <span data-part="player-title" class="tt"><SongTitle badges={false} rating={rating(cur)} track={cur}><Decode text={cur.title} key={metaKey} dur={0.48} /></SongTitle></span>
            <span style="display: flex; align-items: center; gap: 6px; min-width: 0; max-width: 100%">
            <button data-part="player-artist" class="ar trunc" onclick={() => {
              const list = splitArtists(cur.artist);
              if (list.length > 1) app.openCtx({ x: 0, y: 0, track: cur, artists: list });
              else { app.openArtistPage(list[0] ?? cur.artist); close(); }
            }}><Decode text={cur.artist} key={metaKey} dur={0.56} /></button>
            <SongBadges track={cur} rating={rating(cur)} />
            </span>
          </span>
        {/key}
        <ToggleButton name="heart" size={24} on={app.isLiked(cur)} accent="var(--accent)" onclick={() => app.toggleLike(cur)} oncontextmenu={saveMenu(cur)} />
      </div>
      {#if app.videoMode}
        <div class="vactions">
          <button type="button" class="vact" onclick={() => (phone.videoPickerOpen = true)}>
            <Icon name="search" size={14} />{t("video.switch")}
          </button>
          <button type="button" class="vact ghost" onclick={() => setVideoMode(false)}>
            <Icon name="music-2" size={14} />{t("video.back_to_song")}
          </button>
        </div>
      {:else}
        <div data-part="timeline" class="seek" style:margin-top="{seekMt}px">
          <div class="seek-bar" bind:this={seekWrap} data-no-longpress>
            <ThinBar {...seekSlider(dur, frac, (s) => app.seek(s))} width="100%" live={false} />
            {#if laPct != null && lbPct != null}<span class="loop-band" transition:fade={{ duration: 140 }} style:left="{laPct}%" style:width="{Math.max(0, lbPct - laPct)}%"></span>{/if}
            {#if laPct != null}<span class="lh" transition:fade={{ duration: 140 }} style:left="calc({laPct}% - 10px)" onpointerdown={dragLoop(true)} role="slider" aria-valuenow={Math.round(laPct)} tabindex="-1"><i></i></span>{/if}
            {#if lbPct != null}<span class="lh" transition:fade={{ duration: 140 }} style:left="calc({lbPct}% - 10px)" onpointerdown={dragLoop(false)} role="slider" aria-valuenow={Math.round(lbPct)} tabindex="-1"><i></i></span>{/if}
          </div>
          <div data-part="player-time" class="times mono">
            <span>{fmtTime(app.position)}</span>
            {#if loopA != null}
            <span class="loop" transition:fade={{ duration: 160 }}>
              {#if loopB != null}
                <button type="button" class="loop-pill on" class:saved={loopSaved} onclick={() => app.saveLoop(cur, !loopSaved)} aria-pressed={loopSaved} aria-label={t("loop.save")}>
                  <Icon name={loopSaved ? "pin-fill" : "pin"} size={12} color={loopSaved ? "var(--accent)" : "var(--dim)"} />
                  <span>{fmtTime(loopA)} · {fmtTime(loopB)}</span>
                </button>
                <button type="button" class="loop-x" onclick={() => app.clearLoop()} aria-label={t("sp.keys.loop_clear")}><Icon name="x" size={13} color="var(--accent)" /></button>
              {:else}
                <button type="button" class="loop-pill on" onclick={tapLoop}><span>A {fmtTime(loopA)} · {t("loop.set_b")}</span></button>
                <button type="button" class="loop-x" onclick={() => app.setLoop(null, null)} aria-label={t("sp.keys.loop_clear")}><Icon name="x" size={13} color="var(--accent)" /></button>
              {/if}
            </span>
            {/if}
            <span>{dur ? fmtTime(dur) : ""}</span>
          </div>
        </div>
        <div data-part="transport" class="transport" style:margin-top="{trMt}px">
          <button data-control="shuffle" class="side" use:press onclick={() => app.toggleShuffle()} aria-label={t("tip.shuffle")}><Icon name="shuffle" size={19} color={app.player.shuffle ? "var(--accent)" : "var(--dim)"} /></button>
          <IconButton control="previous" name="skip-back" size={22} box={46} color="var(--text)" notip onclick={() => app.previous()} />
          <button data-control="play" class="big" use:press style:width="{playBtn}px" style:height="{playBtn}px" onclick={() => app.togglePlay()} aria-label={t(app.playing ? "common.pause" : "common.play")}><PlayGlyph loading={app.loading} playing={app.playing} size={Math.round(playBtn * 0.39)} button={playBtn} /></button>
          <IconButton control="next" name="skip-forward" size={22} box={46} color="var(--text)" notip onclick={() => app.next()} />
          <button data-control="repeat" class="side" use:press onclick={() => app.cycleRepeat()} aria-label={t("tip.repeat")}><Icon name={app.player.repeat === "one" ? "repeat-1" : "repeat"} size={19} color={app.player.repeat !== "off" ? "var(--accent)" : "var(--dim)"} /></button>
        </div>
      {/if}
      <div data-part="player-tools" class="tools" style:margin-top="{toolsMt}px">
        <button data-control="devices" class="dv" class:on={!!remote || app.showDevices || app.jamOpen || !!jam.state} onclick={() => (app.showDevices = true)}><Icon name={jam.state ? "users" : remote ? "cast" : localOut ? outputIcon(localOut.kind) : thisIcon()} size={16} /><span class="trunc">{remote?.name ?? (localOut ? outputLabel(localOut.name) : (app.config.audio.output_device ?? thisName()))}</span></button>
        <IconButton control="effects" name="sliders-horizontal" size={20} box={40} color={audioFx.active || !!audioFx.menu ? "var(--accent)" : undefined} notip onclick={(e) => { app.closeMenus(); audioFx.openMenu(e.clientX, e.clientY); }} />
        <IconButton control="share" name="share-2" size={20} box={40} notip onclick={() => app.share({ track: cur })} />
        <IconButton control="queue" name="list-music" size={20} box={40} color={app.showQueue ? "var(--accent)" : undefined} notip onclick={() => (app.showQueue = true)} />
      </div>
      </div>
      </div>
      {#if settled && !app.videoMode && hasLyrics}
        <div data-part="lyrics" class="card ly" transition:fade={{ duration: 180 }} style:margin-top="{cardMt}px" style:background={tile} onclick={() => (phone.lyricsOpen = true)} onkeydown={() => {}} role="button" tabindex="-1">
          <div class="ch"><b>{t("np.mode.lyrics")}</b><span class="ex"><Icon name="maximize-2" size={15} color="#fff" /></span></div>
          <div data-part="lyrics-scroll" data-has-active={active >= 0} class="ly-scroll scroll" bind:this={lyBox} use:fadeEdges={{ top: 20, bottom: 20, minOverflow: 8 }}>
            {#if app.lyrics.loading}
              {#each [0.62, 0.48, 0.7, 0.4] as w}<Skeleton w="{w * 100}%" h={24} radius={6} />{/each}
            {:else if lines.length}
              {#each lines as l, i}
                <div data-part="lyrics-line" data-offset={active >= 0 ? i - active : undefined} class="ll" data-active={i === active} class:on={i === active} class:past={i < active}>{l.text.trim() || "♪"}</div>
              {/each}
            {:else}
              <div class="plain">{app.lyrics.lyrics?.lines.map((l) => l.text).join("\n")}</div>
            {/if}
          </div>
        </div>
      {/if}
      {#if !app.videoMode && (!hasLyrics || artistReady)}
        <NpArtistCards track={cur} onopen={close} part="about" marginTop={!hasLyrics ? cardMt : undefined} />
      {/if}
      {#if (app.videoMode ? settled : queueReady) && upcoming.length}
        <div data-part="queue-group" class="card q" transition:fade={{ duration: 180 }} style:margin-top={app.videoMode ? `${cardMt}px` : undefined}>
          <div class="ch"><b>{t("queue.next")}</b><button class="oq" onclick={() => (app.showQueue = true)}>{t("np.open_queue")}<Icon name="chevron-right" size={14} /></button></div>
          {#each upcoming as u}
            {@const unavail = !app.isDownloaded(u.track) && isUnavailable(u.track)}
            <button class="up" class:off={!app.allowed(u.track) || unavail} onclick={() => app.queueJump(u.index)}>
              <Cover track={u.track} size={44} radius={4} />
              <span class="ut"><span class="trunc">{u.track.title}</span><span class="trunc ua">{u.track.artist}</span></span>
            </button>
          {/each}
        </div>
      {/if}
      {#if queueReady && !app.videoMode}
        <NpArtistCards track={cur} onopen={close} part="credits" />
      {/if}
    </div>
  </div>
  {#if fullBleed && scrolled <= 0}<div class="bottom-fade"></div>{/if}
  {#if settled && phone.npOpen && !phone.lyricsOpen}
    <CoachMark
      storageKey="glyph.guide.mobile_np_v2"
      delay={550}
      steps={[
        { selector: ".sheet .hd", titleKey: "guide.mobile.np.close.title", bodyKey: "guide.mobile.np.close.body", placement: "bottom" },
        { selector: '.sheet [data-guide="np-menu"]', titleKey: "guide.mobile.np.loop.title", bodyKey: "guide.mobile.np.loop.body", placement: "bottom" },
        { selector: ".sheet .line, .sheet .card.ly", titleKey: "guide.mobile.np.lyrics.title", bodyKey: "guide.mobile.np.lyrics.body", placement: "top" },
      ]}
    />
  {/if}
</div>
</div>

<style>
  .sheet { position: fixed; inset: 0; z-index: 40; display: flex; flex-direction: column; overflow: hidden; background: #080808; }
  .sheet.bleed .hdr.bleed-hdr { position: absolute; left: 0; right: 0; top: 0; z-index: 5; }
  .bleed-btn {
    width: 38px;
    height: 38px;
    margin: 0 10px;
    border-radius: 8px;
    background: rgba(24, 24, 28, .54);
    display: grid;
    place-items: center;
    transition: transform .16s var(--ease), background-color .14s ease-out;
  }
  .bleed-btn:active { transform: scale(.92); background: rgba(24, 24, 28, .66); }
  .bleed-from { text-shadow: 0 1px 8px rgba(0, 0, 0, .72); }
  .bleed-from .pf { color: rgba(255, 255, 255, .78); }
  .bleed-from .pn { color: #fff; }
  .sheet.bleed .hdr.bleed-hdr::before {
    content: "";
    position: absolute;
    inset: 0 0 -18px;
    background: linear-gradient(180deg, rgba(8, 8, 10, .54) 0%, rgba(8, 8, 10, .2) 62%, transparent 100%);
    pointer-events: none;
  }
  .bleed-hero {
    position: relative;
    margin: 0 -24px -38px;
    overflow: hidden;
    touch-action: pan-y;
    user-select: none;
    -webkit-user-select: none;
  }
  /* Theme decorations can extend beyond the hero. Keep the artwork mask
     on its own clipped box so its top cannot repeat at the lower edge. */
  .art-fade {
    position: absolute; inset: 0; overflow: hidden;
    -webkit-mask: linear-gradient(#000 66%, rgba(0, 0, 0, .55) 84%, transparent 99%) no-repeat;
    mask: linear-gradient(#000 66%, rgba(0, 0, 0, .55) 84%, transparent 99%) no-repeat;
  }
  .fold-fade { display: none; }
  .viewport:global(.folding) .art-fade { mask-image: none; }
  .viewport:global(.folding) .fold-fade {
    display: block; position: absolute; inset: 66% 0 0; pointer-events: none;
    background-color: #080808; background-repeat: no-repeat;
    /* Inverse of the last 34% of the resting cover mask. */
    mask-image: linear-gradient(transparent, rgba(0, 0, 0, .45) 53%, #000 97%);
  }
  .hz { position: absolute; inset: 0; transform-origin: 50% 40%; }
  .hc { position: absolute; top: 0; width: 100%; height: 100%; }
  .viewport { display: contents; }
  .viewport.parked .sheet { visibility: hidden; }
  .viewport:global(.folding) {
    display: block; position: fixed; inset: 0; z-index: 40; overflow: hidden;
    pointer-events: none; transform-origin: 50% 0; border-radius: 0 0 22px 22px;
  }
  .viewport:global(.folding) .sheet:not([inert]) { pointer-events: auto; }
  .viewport:global(.folding) .sheet { position: absolute; border-radius: 22px 22px 0 0; }
  .bottom-fade {
    position: absolute; inset: auto 0 0; height: 18px; z-index: 2;
    pointer-events: none; background: linear-gradient(transparent, #080808);
  }
  .sheet.moving { will-change: transform; }
  .sheet.moving .car { transform-origin: 50% 0; }
  .sheet.moving::before, .sheet.moving::after { animation-play-state: paused; }
  /* Paused snow still needs a full sheet texture. Skip painting theme
     overlays until the first opening settles. Keep them on later pulls. */
  .sheet.entering::before, .sheet.entering::after,
  .sheet.entering .art::before, .sheet.entering .car::before,
  .sheet.entering .bleed-hero::before {
    opacity: 0 !important;
    will-change: auto;
    transition: none !important;
  }
  /* Fade to each decoration's own opacity, including translucent snow. */
  .sheet.revealing::before, .sheet.revealing::after,
  .sheet.revealing .art::before, .sheet.revealing .car::before,
  .sheet.revealing .bleed-hero::before {
    transition: opacity .36s ease-in-out !important;
  }
  .sheet.bleed .glow { height: 100%; }
  .glow { position: absolute; inset: 0 0 auto; height: 78%; pointer-events: none; transition: opacity .45s ease-out; }
  .glow-base, .glow-peek { position: absolute; inset: 0; }
  .glow-base.settle, .glow-peek.settle { transition: opacity .28s var(--ease); }
  .glow-base.instant, .glow-peek.instant { transition: none; }
  .glow-l { position: absolute; inset: 0; opacity: 0; transition: opacity .52s ease-out; }
  .glow-l.on { opacity: 1; }
  .glow-l.instant { transition: none; }
  .hdr { position: relative; z-index: 1; flex: none; height: calc(52px + var(--safe-top, env(safe-area-inset-top))); padding-top: var(--safe-top, env(safe-area-inset-top)); touch-action: none; }
  .normal { position: absolute; inset: var(--safe-top, env(safe-area-inset-top)) 0 0; padding: 0 4px; display: flex; align-items: center; gap: 4px; }
  .from { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: center; }
  .pf { font-size: calc(11.5px * var(--k)); color: var(--dim); }
  .pn { max-width: 100%; font-size: calc(13.5px * var(--k)); font-weight: 700; color: var(--text); }
  .from.link { padding: 2px 8px; border-radius: 8px; transition: background-color .12s ease-out, transform .14s var(--ease); }
  .from.link:active { background: rgba(255, 255, 255, .08); transform: scale(.97); }
  .pn-row { max-width: 100%; min-width: 0; display: flex; align-items: center; gap: 2px; }
  .mb { position: absolute; inset: var(--safe-top, env(safe-area-inset-top)) 0 0; padding: 0 8px 0 16px; display: flex; align-items: center; gap: 10px; text-align: left; }
  .mt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .mt .t { font-size: var(--md); font-weight: 500; min-width: 0; }
  .a { font-size: var(--sm); color: var(--dim); }
  .dev { display: flex; align-items: center; gap: 5px; font-size: calc(12px * var(--k)); color: var(--accent); }
  .p34 { flex: none; width: 34px; height: 34px; border-radius: 50%; background: #fff; display: grid; place-items: center; }
  .prog { position: absolute; left: 16px; right: 16px; bottom: 0; height: 2px; border-radius: 1px; background: rgba(255, 255, 255, .12); }
  .prog i { display: block; transform-origin: left; will-change: transform; height: 100%; background: #fff; border-radius: inherit; }
  .body { position: relative; z-index: 1; flex: 1; min-height: 0; overscroll-behavior-y: contain; }
  .content { padding: 12px 24px calc(var(--safe-bottom, env(safe-area-inset-bottom)) + 32px); display: flex; flex-direction: column; }
  .vstage { margin: 2px -8px 0; }
  /* Tall screens: the wrappers do nothing. Low screens: cover left, the rest right. */
  .hero, .art { display: contents; }
  .info { display: flex; flex-direction: column; min-width: 0; }
  .hero.low { display: flex; align-items: center; gap: 28px; }
  .low .art { display: block; flex: none; }
  .low .art:has(.vstage) { flex: 0 0 50%; }
  .sheet.moving .car { overflow: hidden; }
  .low .car { overflow: hidden; border-radius: 8px; }
  .low .info { flex: 1; }
  .low .info > :first-child { margin-top: 0 !important; }
  .vactions {
    margin-top: 12px;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .vact {
    flex: 1;
    height: 36px;
    padding: 0 12px;
    border-radius: 9px;
    background: #1b1b20;
    color: var(--text);
    font-size: calc(13px * var(--k));
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    transition: background-color .14s ease-out;
  }
  .vact:active { background: #26262c; }
  .vact.ghost { background: #141417; color: var(--dim); }
  .car { position: relative; flex: none; align-self: center; overflow: visible; touch-action: pan-y; user-select: none; -webkit-user-select: none; }
  .strip { position: absolute; inset: 0; }
  .strip.settle { transition: transform .28s var(--ease); }
  .c { position: absolute; top: 0; }
  .line { position: relative; margin-top: 18px; height: 22px; width: 100%; overflow: hidden; font-size: calc(15px * var(--k)); font-weight: 700; color: #fff; text-align: left; }
  .line-tx { position: absolute; inset: 0; line-height: 22px; will-change: transform, opacity; }
  .line-tx.in-up { animation: ly-in-up .32s var(--ease) both; }
  .line-tx.out-up { pointer-events: none; animation: ly-out-up .28s var(--ease) both; }
  .line-tx.in-down { animation: ly-in-down .32s var(--ease) both; }
  .line-tx.out-down { pointer-events: none; animation: ly-out-down .28s var(--ease) both; }
  @keyframes ly-in-up { from { transform: translateY(100%); opacity: 0; } to { transform: translateY(0); opacity: 1; } }
  @keyframes ly-out-up { from { transform: translateY(0); opacity: 1; } to { transform: translateY(-100%); opacity: 0; } }
  @keyframes ly-in-down { from { transform: translateY(-100%); opacity: 0; } to { transform: translateY(0); opacity: 1; } }
  @keyframes ly-out-down { from { transform: translateY(0); opacity: 1; } to { transform: translateY(100%); opacity: 0; } }
  .title { display: flex; align-items: center; gap: 12px; }
  .tc { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .tc.meta-next { animation: np-meta-next .26s var(--ease) both; }
  .tc.meta-prev { animation: np-meta-prev .26s var(--ease) both; }
  .tc.meta-fade { animation: np-meta-fade .22s var(--ease) both; }
  @keyframes np-meta-next { from { transform: translateX(14px); opacity: 0; } to { transform: translateX(0); opacity: 1; } }
  @keyframes np-meta-prev { from { transform: translateX(-14px); opacity: 0; } to { transform: translateX(0); opacity: 1; } }
  @keyframes np-meta-fade { from { opacity: 0; } to { opacity: 1; } }
  .tt { font-size: calc(21px * var(--k)); font-weight: 700; min-width: 0; }
  .ar { align-self: flex-start; max-width: 100%; font-size: calc(15px * var(--k)); color: var(--dim); text-align: left; }
  .ar:active { color: var(--text); }
  .seek { margin-top: 16px; display: flex; flex-direction: column; gap: 4px; }
  .seek-bar { position: relative; }
  .loop-band { position: absolute; top: 4px; height: 6px; border-radius: 3px; background: color-mix(in srgb, var(--accent) 32%, transparent); pointer-events: none; }
  .lh { position: absolute; top: -12px; width: 20px; height: 38px; display: grid; place-items: center; touch-action: none; }
  .lh::before { content: ""; position: absolute; inset: 0 -8px; }
  .lh i { width: 3px; height: 14px; border-radius: 2px; background: var(--accent); }
  .times { display: flex; align-items: center; justify-content: space-between; font-size: calc(11.5px * var(--k)); color: var(--faint); }
  .loop { display: inline-flex; align-items: center; gap: 2px; min-width: 0; }
  .loop-pill { display: inline-flex; align-items: center; gap: 5px; height: 26px; padding: 0 10px; border-radius: 8px; background: rgba(255, 255, 255, .06); color: var(--dim); font-size: calc(11px * var(--k)); font-weight: 600; white-space: nowrap; transition: background .18s, color .18s; }
  .loop-pill.on { background: color-mix(in srgb, var(--accent) 18%, rgba(255, 255, 255, .06)); color: var(--accent); }
  .loop-pill.saved { background: color-mix(in srgb, var(--accent) 30%, rgba(255, 255, 255, .06)); }
  .loop-pill:active, .loop-x:active { opacity: .7; }
  .loop-x { width: 28px; height: 26px; display: grid; place-items: center; border-radius: 8px; }
  .transport { margin-top: 10px; display: flex; align-items: center; justify-content: space-between; }
  .side { width: 40px; height: 40px; display: grid; place-items: center; transition: transform .26s var(--ease-spring); }
  .side:global(.pressing) { transform: scale(.86); transition-duration: .09s; transition-timing-function: var(--ease); }
  .big { width: 56px; height: 56px; border-radius: 50%; background: #fff; display: grid; place-items: center; transition: transform .26s var(--ease-spring); }
  .big:global(.pressing) { transform: scale(.88); transition-duration: .09s; transition-timing-function: var(--ease); }
  .tools { margin-top: 6px; display: flex; align-items: center; gap: 4px; }
  .tools :global(.ib:last-child) { margin-right: -8px; }
  .dv { flex: 1; min-width: 0; height: 40px; display: flex; align-items: center; gap: 8px; font-size: calc(12.5px * var(--k)); font-weight: 500; color: var(--dim); }
  .dv.on { color: var(--accent); }
  .card { margin-top: 16px; padding: 16px; border-radius: 12px; background: rgba(255, 255, 255, .07); display: flex; flex-direction: column; gap: 10px; }
  .card.ly { margin-top: 22px; height: 252px; gap: 6px; overflow: hidden; }
  .card.q { gap: 4px; }
  .ch { flex: none; display: flex; align-items: center; justify-content: space-between; }
  .ch b { font-size: calc(16px * var(--k)); color: #fff; }
  .ex { width: 32px; height: 32px; border-radius: 8px; background: rgba(0, 0, 0, .25); display: grid; place-items: center; }
  .ly-scroll { position: relative; flex: 1; min-height: 0; padding: 12px 0 36px; display: flex; flex-direction: column; gap: 10px; scrollbar-width: none; }
  .ly-scroll::-webkit-scrollbar { display: none; }
  .ll { font-size: calc(19px * var(--k)); line-height: 1.28; font-weight: 700; color: rgba(255, 255, 255, .4); transition: color .24s; }
  .ll.past { color: rgba(255, 255, 255, .62); }
  .ll.on { color: #fff; }
  .plain { white-space: pre-line; font-size: calc(17px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .8); }
  .oq { height: 32px; padding-left: 10px; display: flex; align-items: center; gap: 2px; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .6); }
  .up { margin: 0 -8px; padding: 8px; border-radius: 8px; display: flex; align-items: center; gap: 12px; text-align: left; }
  .up.off { opacity: .4; }
  .up:active { background: rgba(255, 255, 255, .06); }
  .ut { flex: 1; min-width: 0; display: flex; flex-direction: column; font-size: calc(14px * var(--k)); color: #fff; }
  .ua { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .6); }
</style>

<script lang="ts">
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  // compact/now_playing.rs sheet: slides up over the page, follows the
  // finger down to close. Header (chevron, "Playing from", ⋮) turns into a
  // small bar with cover / like / play once scrolled past the controls.
  // Cover carousel (swipe to skip), current lyric line, title 21 bold +
  // artist, like 24, seek, transport (68 px play), device / share / queue,
  // then the lyrics card (accent tile), artist card, "Next in queue", and
  // song info card.
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { fadeIn } from "../motion";
  import Cover from "../components/Cover.svelte";
  import HeroSlide from "./HeroSlide.svelte";
  import Decode from "../components/Decode.svelte";
  import { cornerK, cornerPx } from "../corners";
  import SongTitle from "../components/SongTitle.svelte";
  import SongBadges from "../components/SongBadges.svelte";
  import { seekSlider } from "../components/slider";
  import ThinBar from "../components/ThinBar.svelte";
  import LoopHandles from "../components/LoopHandles.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import ToggleButton from "../components/ToggleButton.svelte";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import CoachMark from "../components/CoachMark.svelte";
  import IconAction from "./IconAction.svelte";
  import NpArtistCards from "./NpArtistCards.svelte";
  import VideoPlayer from "../pages/nowplaying/VideoPlayer.svelte";
  import { lineLookup } from "../pages/nowplaying/lyric-timing";
  import { app } from "../state.svelte";
  import { audioFx } from "../audio-fx.svelte";
  import { saveMenu } from "../pages/lists/actions";
  import { jam } from "../jam.svelte";
  import { thisIcon, thisName } from "../connect";
  import { activeOutput, loadAudioOutputs, outputIcon, outputLabel } from "../outputs.svelte";
  import { t } from "../i18n.svelte";
  import { fmtTime } from "../fmt";
  import { accentTile, themeColors } from "../theme";
  import { ensureCoverPalette, getCoverPalette, getCoverZoom, rgbCss } from "./cover-palette.svelte";
  import { rating, splitArtists, trackKey, type Track } from "../api/types";
  import { fadeEdges, fx, haptic, press } from "../ui.svelte";
  import { phone, drag, holdCover, quietWhileMoving, shouldClose, SIDE, SWIPE_ACT } from "./cstate.svelte";
  import { carouselSlides, inferTrackSlideDir, makeSlideSnapshot, nextTrack, prevTrack, type TrackSlideSnapshot } from "./track-slide";
  import { isUnavailable, checkUnavailable } from "../unavailable.svelte";

  let { standby }: { standby: boolean } = $props();

  type CarSlides = { prev: Track | null; cur: Track; next: Track | null };
  type CarFrozen = CarSlides & { fromKey: string; fromIdx: number | null; doneAt: number; auto?: boolean; arrived?: boolean };
  const CAR_ANIM_MS = 280;
  const OPEN_MS = 360;
  const CLOSE_MS = 390;
  const REVEAL_CONTROLS = 0.22;
  const COVER_ALIGNED = 0.66;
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
  let motionTimeout = 0;
  const expansion: Animation[] = [];
  let openingCover: HTMLCanvasElement | undefined = $state();
  let paintedSource = "";

  function cancelExpansion() {
    clearTimeout(motionTimeout);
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
  // The rest waits until the last frame of the opening is on screen. Mounting
  // it in the frame the slide ends made the end of the opening stutter on
  // phones. A scroll asks for it at once.
  let rested = $state(false);
  $effect(() => {
    if (!settled || rested) return;
    if (scrolled > 0 || fx.reduce) {
      rested = true;
      return;
    }
    let timer = 0;
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        frame = 0;
        timer = window.setTimeout(() => { rested = true; }, 120);
      });
    });
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  });
  $effect(() => {
    if (!rested || !phone.npOpen || neighborsReady) return;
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
  // When the short reopen window expires, discard the long scroll content
  // and neighboring artwork. Only the first screen stays prepared.
  $effect(() => {
    if (!standby) return;
    settled = rested = artistReady = queueReady = neighborsReady = decorationsReady = false;
  });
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
  const parked = $derived(!measured || (!phone.npMounted && !phone.npOpen && !phone.npRise));
  // Sample on entry and resume live updates when the zoom finishes. The
  // hidden sheet and the moving controls need no per-tick layout or paint.
  const position = $derived(parked || moving ? untrack(() => app.position) : app.position);
  const playerMotion = $derived(app.platform === "android" && !fx.reduce && !parked && moving);
  $effect(() => {
    if (!playerMotion) return;
    // The JavaScript interface crosses processes synchronously. Let the
    // compositor receive the animation before asking Android for a boost.
    const perf = fx.still;
    const bridge = (window as Window & {
      __GLYPH_ANDROID__?: { playerMotion?: (active: boolean, performance: boolean) => void };
    }).__GLYPH_ANDROID__;
    let requested = false;
    const timer = window.setTimeout(() => {
      if (!bridge?.playerMotion) return;
      bridge.playerMotion(true, perf);
      requested = true;
    }, 0);
    return () => {
      clearTimeout(timer);
      if (requested) bridge?.playerMotion?.(false, false);
    };
  });
  onMount(() => {
    // A prepared sheet must not block taps or pause the page underneath.
    phone.npMounted = phone.npOpen || phone.npRise > 0;
    // The effects below read the actual scroller and safe insets during
    // mount. Flush their layout changes before measuring the two covers.
    sheet.style.transform = translate(0);
    let alive = true, frame = 0;
    void tick().then(() => {
      if (!alive) return;
      // When a tap beats the idle callback, let WebView paint the player
      // once at full resolution before starting its animation clock.
      if (app.platform === "android" && !fx.reduce && !phone.npRise && !app.videoMode) {
        frame = requestAnimationFrame(() => {
          frame = requestAnimationFrame(() => { measured = true; });
        });
      } else measured = true;
    });
    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      motion?.cancel();
      cancelExpansion();
      motion = undefined;
      phone.npMounted = false;
    };
  });

  // Only the moving preview uses a smaller texture in performance mode.
  // The full-size hero is already underneath it and stays sharp at rest.
  const previewSize = $derived(Math.ceil(vw * (fx.still ? Math.min(1.5, devicePixelRatio) : devicePixelRatio)));

  // Keep one square texture for both directions. Reuse an already decoded
  // cover and avoid rasterizing larger copies partway through the zoom.
  function paintCover(source: HTMLImageElement) {
    const canvas = openingCover;
    if (!canvas || !source.naturalWidth || !source.naturalHeight) return false;
    const src = source.currentSrc || source.src;
    const side = Math.min(source.naturalWidth, source.naturalHeight);
    const size = Math.min(side, previewSize);
    if (paintedSource === src && canvas.width === size && canvas.height === size) return true;
    const ctx = canvas.getContext("2d");
    if (!ctx || !size) return false;
    canvas.width = canvas.height = size;
    ctx.drawImage(source, (source.naturalWidth - side) / 2, (source.naturalHeight - side) / 2,
      side, side, 0, 0, size, size);
    paintedSource = src;
    return true;
  }

  // Resizing or switching quality doesn't fire another image load. Refresh
  // the prepared texture now so the next tap can use it without resampling.
  $effect(() => {
    if (!openingCover || (!parked && moving)) return;
    void previewSize;
    const hero = sheet.querySelector<HTMLImageElement>(".hc.current .crop img");
    if (hero?.complete) paintCover(hero);
  });

  function prepareArtwork(e: Event) {
    if (openingCover && (parked || !moving) && e.target instanceof HTMLImageElement && e.target.matches(".hc.current .crop img")) {
      paintCover(e.target);
    }
  }

  // Reveal the gradient once the images have the same centre and crop.
  function animateCoverFrame(car: HTMLElement, thumb: HTMLElement, large: DOMRect, timing: KeyframeAnimationOptions) {
    if (!openingCover?.parentElement) return;
    const hero = car.querySelector<HTMLImageElement>(".hc.current .crop img");
    const source = hero?.naturalWidth ? hero : thumb.querySelector<HTMLImageElement>("img");
    if (!source || !paintCover(source)) return;
    const side = Math.max(large.width, large.height) * getCoverZoom(viewCur);
    // Keep the copied artwork concentric with the mini bar at either end.
    const radius = parseFloat(getComputedStyle(thumb).borderTopLeftRadius);
    openingCover.style.borderRadius = `${100 * radius / thumb.clientWidth}%`;
    const square = { transform: "translateY(0px) scale(1)", opacity: 1 };
    const cropped = { transform: `translateY(${(large.height - large.width) / 2}px) scale(${side / large.width})` };
    expansion.push(openingCover.animate([
      square, { ...square, offset: REVEAL_CONTROLS, easing: "ease-in-out" },
      { ...cropped, opacity: 1, offset: COVER_ALIGNED, easing: "ease-in-out" },
      { ...cropped, opacity: 0 },
    ], timing));
    // The taller image underneath would otherwise peek out below the square.
    expansion.push(car.animate([
      { opacity: 0 }, { opacity: 0, offset: REVEAL_CONTROLS },
      { opacity: 1, offset: COVER_ALIGNED }, { opacity: 1 },
    ], timing));
    // Only hide the original once its moving copy is ready.
    expansion.push(thumb.animate([{ opacity: 0 }, { opacity: 0 }], timing));
    return openingCover.parentElement;
  }

  // Measure the resting artwork and the mini bar for both directions.
  function animateMiniBar(timing: KeyframeAnimationOptions, release: number) {
    const mini = document.querySelector<HTMLElement>('[data-part="mini-bar"]:not(.stacked)');
    if (!mini) return;
    const bar = mini.getBoundingClientRect();
    if (!bar.height || bar.top < 0 || bar.bottom > innerHeight + 1) return;
    const car = sheet.querySelector<HTMLElement>(".car, .bleed-hero");
    // The previous slide comes first in the DOM, one bar width offscreen.
    const thumb = mini.querySelector<HTMLElement>('[data-part="player-open"] .current .cv');
    // Finish the geometry before revealing the live bar. Offsets are in
    // eased progress, with the compact end at zero in both directions.
    const dock = fullBleed ? 0 : DOCK;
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
      if (androidZoom) {
        const artwork = animateCoverFrame(car, thumb, large, timing);
        expansion.push(mini.animate([
          { opacity: 1 }, { opacity: 0, offset: REVEAL_CONTROLS }, { opacity: 0 },
        ], timing));
        // Keep the bottom edge at the foot of the square while the whole
        // thumbnail is visible, then uncover the controls as the frame recedes.
        const edge = small.bottom - innerHeight;
        const y = small.top - large.top * scaleX - edge;
        const reveal = REVEAL_CONTROLS;
        const cut = (innerHeight - release - large.width) * reveal;
        expansion.push(viewport.animate([
          { transform: translate(edge) },
          { transform: translate(edge * (1 - reveal) - cut), offset: reveal },
          { transform: translate(0) },
        ], timing));
        const path: Keyframe[] = [
          { transform: `translate3d(${dx}px, ${y}px, 0) scale(${scaleX})` },
          { transform: `translate3d(${dx * (1 - reveal)}px, ${lerp(y, release, reveal) + cut}px, 0) scale(${lerp(scaleX, 1, reveal)})`, offset: reveal },
          { transform: `${translate(release)} scale(1)` },
        ];
        if (artwork) {
          // Keep the mini cover's rounded corners while the square player
          // fades in behind it. A moving clip would repaint on every frame.
          expansion.push(artwork.animate(path, timing));
          // At zero Chromium defers rasterizing the entire sheet until
          // the second moving frame, stalling the first zoom.
          path[0].opacity = 0.01;
          path[1].opacity = path[2].opacity = 1;
        }
        return sheet.animate(path, timing);
      }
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
        expansion.push(sheet.animate(contentFrames, timing));
        bleedMotion = viewport.animate(windowFrames, timing);
        const image = car.querySelector<HTMLElement>(".hc.current .crop");
        if (image) {
          const side = Math.max(large.width, large.height);
          const fullZoom = getCoverZoom(viewCur);
          const crop = steps.map(k => {
            const sx = lerp(scaleX, 1, k), sy = lerp(scaleY, 1, k);
            const zoom = Math.max(large.width * sx, large.height * sy) / side * lerp(1, fullZoom, k);
            return {
              offset: lerp(dock, 1, k),
              transform: `scale(${zoom / sx}, ${zoom / sy})`,
            };
          });
          animateArtwork(image, crop);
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
    // A scrolled player no longer has a visible cover to zoom.
    if (androidZoom) return;
    const header = sheet.querySelector<HTMLElement>(".hdr");
    if (header) expansion.push(header.animate([
      { opacity: 0 }, { opacity: 0, offset: 0.55 }, { opacity: 1 },
    ], timing));
    // The full-bleed viewport already starts clipped to the thumbnail.
    // Fading the entire sheet from zero makes WebView raster it mid-slide.
    if (bleedMotion) return bleedMotion;
    const radius = getComputedStyle(mini).borderTopLeftRadius;
    const round = 22 * cornerK();
    const right = innerWidth - bar.right;
    const bottom = innerHeight - top - bar.height;
    expansion.push(sheet.animate([
      { opacity: 0 }, { opacity: 1, offset: dock }, { opacity: 1 },
    ], timing));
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
    sheet.style.transform = translate(0);
    phone.npMounted = false;
    pull = scrolled = 0;
    if (scroller) scroller.scrollTop = 0;
  }

  // WebView can suspend animation events while the activity is hidden.
  // Never leave an invisible, clipped sheet blocking the page on return.
  function guardMotion(slide: Animation, duration: number) {
    clearTimeout(motionTimeout);
    const fallback = () => window.setTimeout(() => finishMotion(slide), duration + 180);
    motionTimeout = fallback();
    // A cold GPU can delay the start. Give a running animation its whole
    // duration, but keep the fallback if WebView never starts it.
    void slide.ready.then(() => {
      if (slide !== motion) return;
      clearTimeout(motionTimeout);
      motionTimeout = fallback();
    }, () => {});
  }

  function finishMotion(slide?: Animation) {
    if (slide !== motion) return;
    motion = undefined;
    slide?.cancel();
    cancelExpansion();
    if (!phone.npOpen) {
      parkSheet();
      return;
    }
    offset = 0;
    sheet.style.transform = translate(0);
    moving = false;
    settled = true;
  }

  function moveSheet(open: boolean, drag: number | null, reduce: boolean) {
    if (open || drag !== null) {
      if (!phone.npMounted) offset = innerHeight;
      phone.npMounted = true;
    }
    if (motion) {
      if (canReverse && drag === null && !reduce) {
        // reverse() at time zero jumps to the far end of the animation.
        if (motion.currentTime === 0) {
          finishMotion(motion);
          return;
        }
        // A second tap should retrace the current frame, including the clip and cover.
        motion.reverse();
        for (const animation of expansion) animation.reverse();
        const duration = Math.max(OPEN_MS, CLOSE_MS);
        guardMotion(motion, duration);
        quietWhileMoving(duration);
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
    const distance = Math.min(1, Math.abs(offset - from) / innerHeight);
    if (reduce || !distance || !sheet.animate) { finishMotion(); return; }
    // A tap starts from rest. Keep the momentum of a swipe or reversal.
    const tap = open && distance === 1;
    // Even near the bar the cover still has to shrink to a thumbnail.
    const minDuration = !open && settled ? 260 : 0;
    const duration = Math.max(minDuration, Math.round((tap ? OPEN_MS : open ? 300 : CLOSE_MS) * Math.sqrt(distance)));
    const openEase = androidZoom ? "cubic-bezier(.28,.18,.58,.96)" : "cubic-bezier(.36,.08,.38,1)";
    const easing = tap ? openEase : "cubic-bezier(.25,.5,.5,1)";
    quietWhileMoving(duration);
    const timing: KeyframeAnimationOptions = { duration, fill: "both", easing };
    const collapse = !open && settled;
    const morph = tap ? animateMiniBar(timing, 0) : collapse ? animateMiniBar({
      ...timing, direction: "reverse",
      // Reversed playback mirrors the curve too. Ease into the mini bar.
      easing: androidZoom ? "cubic-bezier(.48,0,.62,1)" : CLOSE_EASE,
    }, from) : undefined;
    canReverse = !!morph && (tap || from === 0);
    const slide = morph || sheet.animate(
      [{ transform: translate(from) }, { transform: translate(offset) }],
      timing,
    );
    motion = slide;
    slide.onfinish = slide.oncancel = () => finishMotion(slide);
    guardMotion(slide, duration);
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
  const lookup = $derived(lineLookup(lines, 0));
  // The full lyrics view follows playback itself. Keep the covered card still.
  const active = $derived.by(() => {
    const time = phone.lyricsOpen ? untrack(() => position) : position;
    return lookup(time * 1000 + (app.lyrics.lyrics?.offset_ms ?? 0));
  });
  const lerp = (a: number, b: number, k: number) => a + (b - a) * k;
  const availH = $derived(Math.max(240, bodyH - safeBottom));
  const c = $derived(Math.min(1, Math.max(0, (660 - availH) / 220)));
  // Low screens (phone turned sideways): the cover moves to the left and the
  // song, seek bar and buttons sit next to it instead of below.
  const low = $derived(bodyH < 470 && vw > bodyH * 1.2);
  const bgMode = $derived(app.npBgMode);
  const fullBleed = $derived(bgMode === "artist" && !app.videoMode && !low);
  const androidZoom = $derived(fullBleed && app.platform === "android");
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
  // The cover takes the free height, so the controls sit low with even gaps.
  // Always keep room for the lyric line and card: the cover must not change
  // its size when the lyrics arrive.
  const bleedOverhead = $derived(
    baseTitleGapNoLine + 52 + (showLyricLine ? baseLineMt + 22 + titleGapWithLine - baseTitleGapNoLine : 0)
      + baseSeekMt + 34 + baseTrMt + playBtn + baseToolsMt + 40 + Math.round(lerp(24, 12, c)) + peek
  );
  const bleedHeroH = $derived(Math.max(260, Math.min(Math.round(vw * 1.35), availH - bleedOverhead + 38)));
  // Leave more of the artist banner visible when it follows the controls.
  const actualLineDelta = $derived(lineShown ? 0 : lineReserve);
  const extraH = $derived(
    low || app.videoMode
      ? 0
      : fullBleed
        ? Math.max(0, availH - baseOverhead - (bleedHeroH - 38) + actualLineDelta)
        : Math.max(0, availH - baseOverhead - art + actualLineDelta)
  );
  const breatheH = $derived(Math.min(extraH, fullBleed ? 40 : hasLyrics ? 96 : 48));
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
  const frac = $derived(dur ? Math.min(1, position / dur) : 0);
  // Mobile A-B section loop: hold the seek bar to set A there, hold again to
  // set B (or "A-B loop" in the menu, then the button under the bar). Later
  // holds move the nearer end. The ends can also be dragged on the bar.
  const loopA = $derived(app.player.loop_a);
  const loopB = $derived(app.player.loop_b);
  const loopSaved = $derived(app.loopSaved(cur));
  function setLoopAt(at: number) {
    const a = app.player.loop_a, b = app.player.loop_b;
    if (a == null) { app.setLoop(at, null); return; }
    if (b == null) {
      if (Math.abs(at - a) < 1) return;
      app.setLoop(Math.min(a, at), Math.max(a, at));
      return;
    }
    const saved = app.loopSaved(cur);
    if (Math.abs(at - a) <= Math.abs(at - b)) app.setLoop(Math.min(at, b - 1), b);
    else app.setLoop(a, Math.max(at, a + 1));
    if (saved && cur) app.saveLoop(cur, true, true);
  }
  function tapLoop() {
    if (!dur) return;
    haptic("tick");
    setLoopAt(app.position);
  }
  function holdLoop(f: number) {
    if (dur) setLoopAt(Math.min(dur, Math.max(0, f * dur)));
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
  $effect(() => {
    if (app.platform === "android" && phone.npOpen && !moving) void loadAudioOutputs();
  });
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

  // A lyric line wider than the screen glides sideways to its end while it is
  // sung. `end`: the leaving copy stays where the glide stopped.
  function glide(node: HTMLElement, o: { end?: boolean; idx?: number }) {
    const tx = node.firstElementChild as HTMLElement;
    const over = tx.offsetWidth - node.clientWidth;
    if (over <= 0) return;
    node.classList.add("long");
    if (fx.reduce) return;
    const i = o.idx ?? 0;
    const at = lines[i]?.time_ms ?? 0;
    const ms = Math.min(12000, Math.max(1200, (lines[i + 1]?.time_ms ?? at + 5000) - at));
    const opts: KeyframeAnimationOptions = o.end
      ? { duration: 0, fill: "forwards" }
      : { delay: ms * 0.2, duration: ms * 0.55, easing: "ease-in-out", fill: "forwards" };
    const anims = [
      tx.animate([{ transform: "none" }, { transform: `translateX(${-over}px)` }], opts),
      node.animate([{ maskPosition: "-16px 0" }, { maskPosition: "0 0" }], opts),
    ];
    return { destroy: () => anims.forEach((a) => a.cancel()) };
  }

  // Elevator transition for the single lyric line below the cover.
  $effect(() => {
    if (phone.lyricsOpen) {
      lyTrackKey = "";
      return;
    }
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
        lyCur = { id: ++lySeq, idx: i, text, dir: 1, anim: !fx.reduce && !moving };
        return;
      }
      if (i === lyCur.idx && text === lyCur.text) return;
      const dir: 1 | -1 = i < lyCur.idx ? -1 : 1;
      clearTimeout(lyTimer);
      if (fx.reduce || moving || !phone.npMounted) {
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
    if (!phone.npMounted || moving || phone.lyricsOpen) { lyPlaced = undefined; return; }
    if (i < 0 || !lyBox) return;
    const el = lyBox.children[i] as HTMLElement | undefined;
    if (!el) return;
    const first = lyPlaced !== lyBox;
    lyPlaced = lyBox;
    lyBox.scrollTo({ top: Math.max(0, el.offsetTop - (lyBox.clientHeight - el.offsetHeight) * 0.42), behavior: first || fx.reduce ? "instant" : "smooth" });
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

<div class="viewport" bind:this={viewport} class:zoom={androidZoom} class:parked inert={parked} class:closing={!phone.npOpen && !parked}>
<div class="sheet" bind:this={sheet} class:bleed={fullBleed} class:moving data-part="now-playing"
  class:entering={!settled} class:revealing={settled && !decorationsReady && !fx.reduce}
  style:border-radius={moving && (!fullBleed || pull > 0 || phone.npRise > 0) ? `${cornerPx(22)} ${cornerPx(22)} 0 0` : undefined}>
  <div class="glow" style:opacity={coverGlow || peekGlow ? (app.videoMode ? 0.3 : Math.max(0.16, 1 - sk * 0.84)) : 0}>
    <div class="glow-base" class:settle={carSettling} class:instant={fx.reduce} style:opacity={1 - peekK}>
      <div class="glow-l" class:on={glowSlot === 0 && !!glowSlots[0]} class:instant={fx.reduce} style:background={glowSlots[0]}></div>
      <div class="glow-l" class:on={glowSlot === 1 && !!glowSlots[1]} class:instant={fx.reduce} style:background={glowSlots[1]}></div>
    </div>
    <div class="glow-peek" class:settle={carSettling} class:instant={fx.reduce} style:opacity={peekK} style:background={peekGlow}></div>
  </div>
  <div class="hdr" class:bleed-hdr={fullBleed} style:background="rgba(15,15,15,{0.94 * sk})"
    use:drag={{ axis: "y", tapOnRelease: ".normal > button:first-child", move: (_, dy) => (pull = Math.max(0, dy)), end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) { close(); return; } pull = 0; } }}>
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
          {#if remote}<span class="dev"><Icon name="cast" size={12} color="var(--accent)" />{remote.name}</span>{:else}<span class="a" style="display: flex; align-items: center; gap: 5px; min-width: 0"><span class="trunc"><Decode text={artistLine(cur)} key={metaKey} dur={0.56} /></span><SongBadges track={cur} rating={rating(cur)} /></span>{/if}</span>
        <ToggleButton name="heart" size={20} on={app.isLiked(cur)} accent="var(--accent)" onclick={() => app.toggleLike(cur)} oncontextmenu={saveMenu(cur)} />
        <span class="p34" onclick={(e) => { e.stopPropagation(); app.togglePlay(); }} onkeydown={() => {}} role="button" tabindex="-1"><PlayGlyph loading={app.loading} playing={app.playing} size={13} button={34} /></span>
        <span class="prog"><i style:transform="scaleX({frac})"></i></span>
      </button>
    {/if}
  </div>

  <div data-part="now-playing-body" class="scroll body" bind:this={scroller} bind:clientWidth={vw} bind:clientHeight={bodyH} use:fadeEdges={{ active: rested && (!fullBleed || scrolled > 0), top: fullBleed ? 0 : 18, bottom: 18 }} onscroll={() => (scrolled = scroller?.scrollTop ?? 0)}
    use:drag={{ axis: "y", onlyAtTop: () => (scroller?.scrollTop ?? 0) <= 0, move: (_, dy) => (pull = Math.max(0, dy)), end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) { close(); return; } pull = 0; } }}>
    <div class="content" class:bleed-content={fullBleed} bind:this={contentEl} style:padding-top={fullBleed ? "0px" : `${padTop}px`}>
      <div class="hero" class:low>
      <div data-part="now-playing-cover" class="art">
      {#if app.videoMode}
        <div class="vstage">
          <VideoPlayer compact={true} onOpenPicker={() => (phone.videoPickerOpen = true)} />
        </div>
      {:else if fullBleed}
        <div class="bleed-hero" style:height="{bleedHeroH}px" onloadcapture={prepareArtwork} use:holdCover={{ label: viewCur.title }} use:drag={{ axis: "x", move: carouselMove, end: carouselEnd }}>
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
        <button class="line" transition:fadeIn={{ duration: 150 }} style:margin-top="{lineMt}px" onclick={() => (phone.lyricsOpen = true)}>
          {#if lyOut}
            {#key lyOut.id}
              <span class="line-tx" use:glide={{ end: true }} class:out-up={lyOut.dir === 1} class:out-down={lyOut.dir === -1} aria-hidden="true"><span>{lyOut.text}</span></span>
            {/key}
          {/if}
          {#key lyCur.id}
            <span class="line-tx" use:glide={{ idx: lyCur.idx }} class:in-up={lyCur.anim && lyCur.dir === 1} class:in-down={lyCur.anim && lyCur.dir === -1}><span>{lyCur.text}</span></span>
          {/key}
        </button>
      {/if}
      <div class="title" style:margin-top="{app.videoMode ? 16 : titleMt}px">
        {#key !fx.ascii && !fx.reduce ? metaGen : 0}
          <span class="tc" class:meta-next={!fx.ascii && !fx.reduce && metaGen > 0 && metaDir === -1} class:meta-prev={!fx.ascii && !fx.reduce && metaGen > 0 && metaDir === 1} class:meta-fade={!fx.ascii && !fx.reduce && metaGen > 0 && metaDir === 0}>
            <span data-part="player-title" class="tt"><SongTitle badges={false} rating={rating(cur)} track={cur}><Decode text={cur.title} key={metaKey} dur={0.48} /></SongTitle></span>
            <span style="display: flex; align-items: center; gap: 6px; min-width: 0; max-width: 100%">
            <button data-part="player-artist" use:watchArtists={cur} class="ar trunc" onclick={() => {
              const list = splitArtists(artistLine(cur));
              if (list.length > 1) app.openCtx({ x: 0, y: 0, track: cur, artists: list });
              else { app.openArtistPage(list[0] ?? cur.artist); close(); }
            }}><Decode text={artistLine(cur)} key={metaKey} dur={0.56} /></button>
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
          <div class="seek-bar" data-no-longpress>
            <ThinBar {...seekSlider(dur, frac, (s) => app.seek(s))} width="100%" live={false} onhold={holdLoop} />
            <LoopHandles touch />
          </div>
          <div data-part="player-time" class="times mono">
            <span>{fmtTime(position)}</span>
            {#if loopA != null}
            <span class="loop" transition:fadeIn={{ duration: 160 }}>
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
      {#if rested && !app.videoMode && hasLyrics}
        <div data-part="lyrics" class="card ly" transition:fadeIn={{ duration: 180 }} style:margin-top="{cardMt}px" style:background={tile} onclick={() => (phone.lyricsOpen = true)} onkeydown={() => {}} role="button" tabindex="-1">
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
      {#if !app.videoMode && (artistReady || (rested && !hasLyrics))}
        <NpArtistCards track={cur} onopen={close} part="about" marginTop={!hasLyrics ? cardMt : undefined} />
      {/if}
      {#if (app.videoMode ? rested : queueReady) && upcoming.length}
        <div data-part="queue-group" class="card q" transition:fadeIn={{ duration: 180 }} style:margin-top={app.videoMode ? `${cardMt}px` : undefined}>
          <div class="ch"><b>{t("queue.next")}</b><button class="oq" onclick={() => (app.showQueue = true)}>{t("np.open_queue")}<Icon name="chevron-right" size={14} /></button></div>
          {#each upcoming as u}
            {@const unavail = !app.isDownloaded(u.track) && isUnavailable(u.track)}
            <button class="up" class:off={!app.allowed(u.track) || unavail} onclick={() => app.queueJump(u.index)}>
              <Cover track={u.track} size={44} radius={4} />
              <span class="ut"><span class="trunc">{u.track.title}</span><span class="trunc ua" use:watchArtists={u.track}>{artistLine(u.track)}</span></span>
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
  {#if rested && phone.npOpen && !phone.lyricsOpen}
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
{#if androidZoom && !fx.reduce}
  <div class="opening-artwork" aria-hidden="true" style:height="{Math.max(vw, bleedHeroH)}px">
    <canvas bind:this={openingCover}></canvas>
  </div>
{/if}
</div>

<style>
  /* Keeps its own layer from the slide into rest, so the end of an opening
     does not paint the whole player into a new layer. */
  .sheet { position: absolute; inset: 0; z-index: 40; display: flex; flex-direction: column; overflow: hidden; background: #080808; will-change: transform; }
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
    inset: 0 0 -42px;
    background: linear-gradient(180deg, rgba(8, 8, 10, .54), rgba(8, 8, 10, .4) 60%, transparent);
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
  /* Some releases have a solid frame baked into the cover. Blend inside
     that frame at both ends, including during the opening and track swipes. */
  .art-fade {
    position: absolute; inset: 0; overflow: hidden;
    --art-mask: linear-gradient(rgba(0,0,0,.08), rgba(0,0,0,.16) 13%, rgba(0,0,0,.86) 22%,
      #000 28%, #000 70%, rgba(0,0,0,.88) 77%, rgba(0,0,0,.12) 94%, transparent 99%);
    -webkit-mask: var(--art-mask) no-repeat;
    mask: var(--art-mask) no-repeat;
  }
  .hz { position: absolute; inset: 0; transform-origin: 50% 40%; }
  .hc { position: absolute; top: 0; width: 100%; height: 100%; }
  /* Always a real box. Switching it between display: contents and a fixed
     box (or the sheet between fixed and absolute) at the start and the end
     of every opening rebuilt the whole player's layout and layers, so the
     last frames stuttered on phones. Folding only adds the rounded clip. */
  .viewport { position: fixed; inset: 0; z-index: 40; pointer-events: none; transform-origin: 50% 0; }
  /* WebView skips painting children of a transparent parent. Apply the
     filter after paint so it can prepare the artwork while idle. */
  .viewport.parked { filter: opacity(0); }
  .viewport.zoom { overflow: clip; will-change: transform; }
  .zoom .sheet, .opening-artwork { transform-origin: 50% 0; }
  .opening-artwork { position: absolute; inset: 0 0 auto; z-index: 41; overflow: hidden; pointer-events: none; }
  .opening-artwork canvas { display: block; width: 100%; aspect-ratio: 1; opacity: 0; }
  .parked .opening-artwork canvas { opacity: 1; will-change: transform, opacity; }
  .viewport:global(.folding) { overflow: clip; border-radius: 0 0 22px 22px; }
  /* Block taps above the closing player without changing its children. */
  .viewport.closing::after { content: ""; position: absolute; inset: 0; z-index: 41; pointer-events: auto; touch-action: none; }
  .sheet { pointer-events: auto; }
  .viewport:global(.folding) .sheet { border-radius: 22px 22px 0 0; }
  .bottom-fade {
    position: absolute; inset: auto 0 0; height: 18px; z-index: 2;
    pointer-events: none; background: linear-gradient(transparent, #080808);
  }
  /* Keep the same layers when the zoom hands off to the resting player. */
  .sheet:not(.bleed) .car { transform-origin: 50% 0; will-change: transform; }
  .sheet:not(.bleed) .info { will-change: transform, opacity; }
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
  /* Avoid rasterizing the entire scroll surface as the player scales.
     Overflow hidden retains scrollTop for a cancelled dismissal. */
  .sheet.bleed.moving .body { overflow: hidden; }
  .sheet:not(.bleed).moving .body { touch-action: none; }
  .content { padding: 12px 24px calc(var(--safe-bottom, env(safe-area-inset-bottom)) + 32px); display: flex; flex-direction: column; }
  .vstage { margin: 2px -8px 0; }
  /* Give the cover and controls a real layout box across close/reopen.
     In landscape the same group lays out as a row. */
  .hero, .art { display: flex; flex: none; flex-direction: column; min-width: 0; }
  .info { display: flex; flex-direction: column; min-width: 0; }
  .hero.low { flex-direction: row; align-items: center; gap: 28px; }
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
  .line-tx { position: absolute; inset: 0; overflow: hidden; white-space: nowrap; line-height: 22px; will-change: transform, opacity; }
  .line-tx > span { display: inline-block; }
  .line-tx:global(.long) { mask: linear-gradient(90deg, transparent, #000 16px, #000 calc(100% - 16px), transparent) -16px 0 / calc(100% + 16px) 100% no-repeat; }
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

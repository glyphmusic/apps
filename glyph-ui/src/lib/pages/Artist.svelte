<script lang="ts" module>
  // Remembers the best loaded hero URL per artist across mount/unmount so
  // leaving and re-entering an artist page renders the hero on Frame 0.
  const knownHero = new Map<string, string>();
  function rememberHero(key: string, url: string) {
    knownHero.delete(key);
    knownHero.set(key, url);
    if (knownHero.size > 64) {
      const oldest = knownHero.keys().next().value;
      if (oldest !== undefined) knownHero.delete(oldest);
    }
  }
</script>

<script lang="ts">
  import PluginSlot from "../components/PluginSlot.svelte";
  // lists/artist.rs artist_view (desktop). Column gap 22:
  // Hero: full bleed (mx -24, mt -12), h 420, rounded top 14; the photo (or
  // the top song's cover once the info is in) fills it, fading out at the
  // bottom (ascii.rs photo_fade: 80 % brightness, alpha falls from 60 % of
  // the height), rising out of an ASCII shimmer over 0.8 s. Back pill at
  // 20 / 32. Bottom-left (left 32, bottom 40): `[ARTIST]` mono 11 / 14 white
  // 55 % → name 46 / 52 bold white + verified 24 (pt 2, gap 12) → `[ 05
  // SONGS · 12K FANS ]` mono 11.5 white 60 % (pt 6) → actions (pt 18, gap
  // 10): round play 48 (mr 6), shuffle, radio, Follow, more. About card
  // bottom-right (w 340, p 14, radius 12, black 60 %, 1 px white 10 %).
  // Then popular songs (5, "Show more") beside "Liked songs" (w 300, gap
  // 32), releases (one sideways row, "Show all"), similar artists.
  import Icon from "../components/Icon.svelte";
  import SongRow from "../components/SongRow.svelte";
  import PhoneSongRow from "../compact/PhoneSongRow.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import SectionTitle from "../components/SectionTitle.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import SkeletonSwap from "../components/SkeletonSwap.svelte";
  import Button from "../components/Button.svelte";
  import Decode from "../components/Decode.svelte";
  import VerifiedBadge from "./lists/VerifiedBadge.svelte";
  import RoundPlay from "./lists/RoundPlay.svelte";
  import HeroIcon from "./lists/HeroIcon.svelte";
  import FollowButton from "./lists/FollowButton.svelte";
  import ArtistCard from "./lists/ArtistCard.svelte";
  import ReleaseCard from "./lists/ReleaseCard.svelte";
  import SkeletonRows from "./lists/SkeletonRows.svelte";
  import { app } from "../state.svelte";
  import { offline } from "../offline.svelte";
  import { registerListNav, scrollDomRowIntoView } from "../state/list-nav.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import { fx, revealK, fadeEdges, setUiSuspended, suspendBackground, tip } from "../ui.svelte";
  import { fade } from "svelte/transition";
  import { themeColors } from "../theme";
  import { artistRadio, artistRadioKey, compactCount, groupAlbums, playListTracks, playingFrom, releaseKind, toggleListShuffle } from "./lists/actions";
  import { albumLabel } from "./lists/albumMeta.svelte";
  import type { ListKey, Release, Track } from "../api/types";
  import { uniqBy } from "../fmt";
  import { phone, scrollFx } from "../compact/cstate.svelte";
  import { sideScroll } from "../scroll-intent";
  import { heroExpandBounds, heroPhotoScale, heroPullDelta, heroShouldFull } from "./artist-hero";
  import { untrack } from "svelte";
  import { lowBannerUrl, mediumBannerUrl } from "../images";

  const ROW = 6; // ARTIST_ALBUM_ROW
  const name = $derived(app.openArtist ?? "");
  const page = $derived(app.artists[name.toLowerCase()]);
  const tracks = $derived(page?.tracks ?? []);
  const loading = $derived(page?.loading ?? true);
  const info = $derived(page?.info ?? null);
  const infoLoading = $derived(page?.info_loading ?? (loading && !info));
  const compact = $derived(app.compact);
  // Phones: scrolling down zooms into the photo (up to 125 % over 400 px)
  // and lets it lag a little behind the page, so it feels deeper.
  const heroZoom = $derived.by(() => {
    if (!compact || scrollFx) return undefined;
    const y = Math.min(400, Math.max(0, phone.scroll));
    return y > 0 ? `translateY(${(y * 0.3).toFixed(1)}px) scale(${(1 + y * 0.000625).toFixed(4)})` : undefined;
  });
  // Phones: pulling down at the top of the page stretches the photo; let go
  // past the mark and it opens almost full screen (the name stays at its
  // bottom). Pulling up or a tap closes it again.
  // All movement runs on GPU-composited transforms (stage translate + photo
  // scale + body translate) so the layout height never reflows mid-gesture.
  const HERO_ANIM_MS = 380;
  let pulling = $state(false);
  let heroAnim = $state(false);
  let full = $state(false);
  let heroEl: HTMLElement | undefined = $state();
  let stageEl: HTMLDivElement | undefined = $state();
  let photoScaleEl: HTMLDivElement | undefined = $state();
  let bodyEl: HTMLDivElement | undefined = $state();
  let heroBaseH = 0;
  let heroFullH = 0;
  let heroMaxDelta = 0;
  let currentDelta = 0;
  let animTimer = 0;
  let suppressClickUntil = 0;

  function measureHeroBounds() {
    if (!compact || !heroEl) return;
    const sc = heroEl.closest<HTMLElement>(".main");
    const b = heroExpandBounds(heroEl.offsetHeight, sc?.clientHeight ?? innerHeight, phone.bottomH);
    heroBaseH = b.baseH;
    heroFullH = b.fullH;
    heroMaxDelta = b.maxDelta;
    if (b.fullH > 0) heroEl.style.setProperty("--hero-full-h", `${b.fullH}px`);
  }

  function setHeroNoTransition(noTrans: boolean) {
    const v = noTrans ? "none" : "";
    if (stageEl) stageEl.style.transition = v;
    if (photoScaleEl) photoScaleEl.style.transition = v;
    if (bodyEl) bodyEl.style.transition = v;
  }

  function applyHeroTransform(delta: number) {
    const d = Math.max(0, Math.min(heroMaxDelta, delta));
    currentDelta = d;
    const s = heroPhotoScale(heroBaseH, d);
    const ty = `translate3d(0, ${d.toFixed(2)}px, 0)`;
    if (stageEl) stageEl.style.transform = ty;
    if (photoScaleEl) photoScaleEl.style.transform = `scale(${s.toFixed(5)})`;
    if (bodyEl) {
      bodyEl.style.transform = ty;
      const fadeSpan = Math.max(1, heroMaxDelta * 0.65);
      const op = Math.max(0, 1 - d / fadeSpan);
      bodyEl.style.opacity = op.toFixed(3);
    }
  }

  function clearHeroTransform() {
    currentDelta = 0;
    if (stageEl) stageEl.style.transform = "";
    if (photoScaleEl) photoScaleEl.style.transform = "";
    if (bodyEl) {
      bodyEl.style.transform = "";
      bodyEl.style.opacity = "";
    }
  }

  function readLiveDelta(): number {
    if (!stageEl || typeof getComputedStyle !== "function") return currentDelta;
    const tf = getComputedStyle(stageEl).transform;
    if (!tf || tf === "none") return 0;
    const m3d = tf.match(/matrix3d\(([^)]+)\)/);
    if (m3d) {
      const y = parseFloat(m3d[1].split(",")[13] ?? "0");
      return Number.isFinite(y) ? Math.max(0, Math.min(heroMaxDelta, y)) : currentDelta;
    }
    const m2d = tf.match(/matrix\(([^)]+)\)/);
    if (m2d) {
      const y = parseFloat(m2d[1].split(",")[5] ?? "0");
      return Number.isFinite(y) ? Math.max(0, Math.min(heroMaxDelta, y)) : currentDelta;
    }
    return currentDelta;
  }

  function finishHeroAnim() {
    clearTimeout(animTimer);
    animTimer = 0;
    heroAnim = false;
    setHeroNoTransition(false);
    if (!full) clearHeroTransform();
  }

  function resetHeroInstant() {
    clearTimeout(animTimer);
    animTimer = 0;
    pulling = false;
    heroAnim = false;
    full = false;
    setUiSuspended("artist-hero", false);
    setHeroNoTransition(true);
    clearHeroTransform();
    setHeroNoTransition(false);
  }

  function animateHeroTo(targetDelta: number, nextFull: boolean) {
    clearTimeout(animTimer);
    animTimer = 0;
    pulling = false;
    full = nextFull;
    setUiSuspended("artist-hero", false);
    if (Math.abs(targetDelta - currentDelta) < 0.5) {
      heroAnim = false;
      setHeroNoTransition(false);
      if (nextFull) applyHeroTransform(targetDelta);
      else clearHeroTransform();
      return;
    }
    heroAnim = true;
    suspendBackground(HERO_ANIM_MS + 60);
    setHeroNoTransition(false);
    // Commit current transform before launching the GPU transition so it never snaps.
    void stageEl?.offsetWidth;
    applyHeroTransform(targetDelta);
    animTimer = window.setTimeout(finishHeroAnim, HERO_ANIM_MS + 60);
  }

  function onStageTransitionEnd(e: TransitionEvent) {
    if (heroAnim && e.target === stageEl && e.propertyName === "transform") finishHeroAnim();
  }

  function onHeroClick() {
    if (!compact && deskOpen) { deskOpen = false; return; }
    if (!compact || !full) return;
    if (performance.now() < suppressClickUntil) return;
    measureHeroBounds();
    animateHeroTo(0, false);
  }

  $effect(() => { void name; resetHeroInstant(); });
  $effect(() => { if (!compact) resetHeroInstant(); });

  // Desktop: a button grows the photo to fill the page (like pulling it open
  // on phones); the button again, a click on the photo or Esc closes it.
  let deskOpen = $state(false);
  $effect(() => { void name; deskOpen = false; });
  $effect(() => { if (compact) deskOpen = false; });
  function toggleDeskHero(e: MouseEvent) {
    e.stopPropagation();
    if (!deskOpen && heroEl) {
      setDeskOpenH();
      heroScroller()?.scrollTo({ top: 0, behavior: fx.reduce ? "auto" : "smooth" });
    }
    deskOpen = !deskOpen;
  }
  function heroScroller() {
    return heroEl?.closest<HTMLElement>(".page-scroll") ?? heroEl?.closest<HTMLElement>(".main");
  }
  // The open photo fills the visible page: kept in step with the window size.
  function setDeskOpenH() {
    if (!heroEl) return;
    const h = Math.max(320, (heroScroller()?.clientHeight ?? innerHeight) - 12);
    heroEl.style.setProperty("--hero-open-h", `${h}px`);
  }
  $effect(() => {
    if (!deskOpen) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); deskOpen = false; } };
    addEventListener("keydown", onKey, true);
    // Scrolling down the page closes the big photo again. The smooth scroll
    // to the top when it opens only goes up, so it never closes it.
    const sc = heroScroller();
    let last = sc?.scrollTop ?? 0;
    let resizing = 0;
    const onScroll = () => {
      const y = sc?.scrollTop ?? 0;
      if (!resizing && y > last + 2) deskOpen = false;
      last = Math.min(last, y);
    };
    const onWheel = (e: WheelEvent) => { if (e.deltaY > 0) deskOpen = false; };
    sc?.addEventListener("scroll", onScroll, { passive: true });
    sc?.addEventListener("wheel", onWheel, { passive: true });
    // Window resized: the photo grows or shrinks with it and stays at the top.
    let first = true;
    const ro = new ResizeObserver(() => {
      // The first call comes right away; skip it so the smooth scroll up on open runs.
      if (first) { first = false; return; }
      setDeskOpenH();
      clearTimeout(resizing);
      resizing = window.setTimeout(() => { resizing = 0; last = sc?.scrollTop ?? 0; }, 150);
      if (sc && sc.scrollTop !== 0) sc.scrollTop = 0;
    });
    if (sc) ro.observe(sc);
    return () => {
      ro.disconnect();
      clearTimeout(resizing);
      removeEventListener("keydown", onKey, true);
      sc?.removeEventListener("scroll", onScroll);
      sc?.removeEventListener("wheel", onWheel);
    };
  });
  $effect(() => {
    if (!compact || !heroEl) return;
    void phone.bottomH;
    measureHeroBounds();
    if (full && !pulling && !heroAnim) {
      setHeroNoTransition(true);
      applyHeroTransform(heroMaxDelta);
      setHeroNoTransition(false);
    } else if (!full && !pulling && !heroAnim) {
      clearHeroTransform();
    }
    const sc = heroEl.closest<HTMLElement>(".main");
    const ro = new ResizeObserver(() => {
      if (pulling || heroAnim) return;
      measureHeroBounds();
      if (full) {
        setHeroNoTransition(true);
        applyHeroTransform(heroMaxDelta);
        setHeroNoTransition(false);
      }
    });
    ro.observe(heroEl);
    if (sc) ro.observe(sc);
    return () => ro.disconnect();
  });
  $effect(() => {
    if (compact && full && !pulling && !heroAnim && phone.scroll > 4) {
      animateHeroTo(0, false);
    }
  });

  function heroPull(el: HTMLElement) {
    let sx = 0, sy = 0, on = false, dir = 0, dragged = false;
    let startDelta = 0, lastY = 0, lastT = 0, vy = 0;
    let pendingDelta: number | null = null;
    let dragRaf = 0;
    const scroller = () => el.closest<HTMLElement>(".main");
    const flushDrag = () => {
      dragRaf = 0;
      const d = pendingDelta;
      pendingDelta = null;
      if (d != null) applyHeroTransform(d);
    };
    const cancelDragRaf = () => {
      if (dragRaf) {
        cancelAnimationFrame(dragRaf);
        dragRaf = 0;
      }
      pendingDelta = null;
    };
    const start = (e: TouchEvent) => {
      on = false;
      dragged = false;
      if (!app.compact || e.touches.length !== 1) return;
      if (!full && !heroAnim && (scroller()?.scrollTop ?? 0) > 0) return;
      measureHeroBounds();
      if (heroMaxDelta <= 0) return;
      const t = e.touches[0];
      sx = t.clientX; sy = t.clientY;
      lastY = sy; lastT = performance.now(); vy = 0;
      dir = 0;
      startDelta = heroAnim ? readLiveDelta() : (full ? heroMaxDelta : 0);
      on = true;
    };
    const move = (e: TouchEvent) => {
      if (!on) return;
      const t = e.touches[0];
      const dx = t.clientX - sx, dy = t.clientY - sy;
      const now = performance.now();
      const dt = Math.max(1, now - lastT);
      const ivy = (t.clientY - lastY) / dt;
      vy = vy * 0.35 + ivy * 0.65;
      lastY = t.clientY; lastT = now;
      if (!dir) {
        if (Math.hypot(dx, dy) < 6) return;
        dir = Math.abs(dy) > Math.abs(dx) * 1.2 ? 1 : -1;
        if (dir < 0) { on = false; return; }
      }
      if (!full && startDelta <= 0 && !dragged && dy <= 0) { on = false; return; }
      e.preventDefault();
      if (!dragged) {
        dragged = true;
        clearTimeout(animTimer);
        animTimer = 0;
        heroAnim = false;
        pulling = true;
        setUiSuspended("artist-hero", true);
        setHeroNoTransition(true);
        applyHeroTransform(startDelta);
      }
      const nextDelta = heroAnim || (startDelta > 0 && startDelta < heroMaxDelta)
        ? Math.max(0, Math.min(heroMaxDelta, startDelta + dy))
        : heroPullDelta(dy, full, heroMaxDelta);
      pendingDelta = nextDelta;
      if (!dragRaf) dragRaf = requestAnimationFrame(flushDrag);
    };
    const end = (e: TouchEvent) => {
      if (!on) return;
      on = false;
      if (!dragged) return;
      const canceled = e.type === "touchcancel";
      const stale = canceled || performance.now() - lastT > 85;
      if (pendingDelta != null) {
        cancelAnimationFrame(dragRaf);
        dragRaf = 0;
        applyHeroTransform(pendingDelta);
        pendingDelta = null;
      } else {
        cancelDragRaf();
      }
      suppressClickUntil = performance.now() + 350;
      const nextFull = canceled ? full : heroShouldFull(currentDelta, full, heroMaxDelta, stale ? 0 : vy);
      animateHeroTo(nextFull ? heroMaxDelta : 0, nextFull);
    };
    el.addEventListener("touchstart", start, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", end, { passive: true });
    el.addEventListener("touchcancel", end, { passive: true });
    return { destroy() {
      cancelDragRaf();
      resetHeroInstant();
      el.removeEventListener("touchstart", start);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", end);
      el.removeEventListener("touchcancel", end);
    } };
  }
  const has = $derived(tracks.length > 0);
  const isOffline = $derived(offline.shown || app.backendState.kind === "offline" || (typeof navigator !== "undefined" && navigator.onLine === false));
  const totalSongs = $derived(Math.max(info?.total_songs ?? 0, tracks.length));
  const fans = $derived(info?.fans && info.fans > 0 ? info.fans : null);
  const compactMeta = $derived.by(() => {
    const parts: string[] = [];
    if (fans) parts.push(tf("artist.fans", { n: compactCount(fans) }));
    if (totalSongs > 0) parts.push(tf("common.n_songs", { n: totalSongs }));
    return parts.join(" · ");
  });
  const verified = $derived(info && typeof info.verified === "boolean" ? info.verified : app.isVerifiedArtist(name));
  const POP_COLLAPSED = 5;
  const POP_MAX = 10;
  let songsExpanded = $state(false);
  let aboutOpen = $state(false);
  /** The closed bio is cut off (more text than its three lines): only then "Show more". */
  let aboutCut = $state(false);
  $effect(() => {
    void name;
    songsExpanded = false;
    aboutOpen = false;
  });
  const shownCount = $derived(Math.min(songsExpanded ? POP_MAX : POP_COLLAPSED, tracks.length));
  const baseCount = $derived(Math.min(POP_COLLAPSED, tracks.length));
  const extraTracks = $derived(tracks.slice(POP_COLLAPSED + 1, POP_MAX));
  const hasMoreSongs = $derived(tracks.length > POP_COLLAPSED);
  function measureCut(el: HTMLElement, _text: string | null) {
    let raf = 0;
    const check = () => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => { if (!el.classList.contains("open")) aboutCut = el.scrollHeight > el.clientHeight + 2; });
    };
    const ro = new ResizeObserver(check);
    ro.observe(el);
    check();
    return { update: check, destroy() { cancelAnimationFrame(raf); ro.disconnect(); } };
  }

  // Hero picture: progressive 3-tier (low -> medium -> high) banner/photo,
  // falling back cleanly through banner -> photo -> top song cover when any
  // source fails (e.g. offline). Under Data Saver, only low quality loads.
  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  let failedHeroUrls = $state<Set<string>>(new Set());
  let failedForArtist = $state("");
  $effect(() => {
    const who = name;
    if (failedForArtist !== who) {
      failedForArtist = who;
      failedHeroUrls = new Set();
    }
  });
  function markHeroFailed(url: string) {
    if (!url || failedHeroUrls.has(url)) return;
    const next = new Set(failedHeroUrls);
    next.add(url);
    failedHeroUrls = next;
    // The picture on screen broke: any other one may take its place.
    if (loaded === url) shownRank = 0;
    const k = name.toLowerCase();
    if (knownHero.get(k) === url) knownHero.delete(k);
  }
  function liveUrl(u: string | null | undefined): string | null {
    const s = u?.trim() || "";
    return s && !failedHeroUrls.has(s) ? s : null;
  }

  const hasArtistArt = $derived(
    Boolean(
      liveUrl(info?.banner) ||
      liveUrl(info?.banner_medium) ||
      liveUrl(info?.banner_low) ||
      liveUrl(info?.photo) ||
      liveUrl(info?.photo_medium) ||
      liveUrl(info?.photo_low),
    ),
  );
  let coverLowUrl = $state<string | null>(null);
  let coverMedUrl = $state<string | null>(null);
  let coverHighUrl = $state<string | null>(null);
  $effect(() => {
    const first = tracks[0];
    const ds = dataSaver;
    coverLowUrl = null;
    coverMedUrl = null;
    coverHighUrl = null;
    if (!first || hasArtistArt || infoLoading) return;
    let alive = true;
    const b = backend();
    void (b.coverLow ? b.coverLow(first) : b.cover(first)).then((u) => { if (alive) coverLowUrl = u; });
    if (!ds) {
      if (b.coverMedium) void b.coverMedium(first).then((u) => { if (alive) coverMedUrl = u; });
      void (b.coverHigh ? b.coverHigh(first) : b.cover(first)).then((u) => { if (alive) coverHighUrl = u; });
    }
    return () => { alive = false; };
  });
  const lowSrc = $derived.by(() => {
    const bLow = liveUrl(info?.banner_low);
    if (bLow) return bLow;
    const bRaw = liveUrl(info?.banner);
    if (bRaw) {
      const derived = /^https?:\/\//i.test(bRaw) ? lowBannerUrl(bRaw) : bRaw;
      if (!failedHeroUrls.has(derived)) return derived;
      return bRaw;
    }
    const pLow = liveUrl(info?.photo_low);
    if (pLow) return pLow;
    const pRaw = liveUrl(info?.photo);
    if (pRaw) {
      const derived = /^https?:\/\//i.test(pRaw) ? lowBannerUrl(pRaw) : pRaw;
      if (!failedHeroUrls.has(derived)) return derived;
      return pRaw;
    }
    return !infoLoading ? liveUrl(coverLowUrl) : null;
  });
  const medSrc = $derived.by(() => {
    if (dataSaver) return null;
    const bMed = liveUrl(info?.banner_medium);
    if (bMed) return bMed;
    const bRaw = liveUrl(info?.banner);
    if (bRaw) {
      const derived = /^https?:\/\//i.test(bRaw) ? mediumBannerUrl(bRaw) : bRaw;
      if (!failedHeroUrls.has(derived)) return derived;
    }
    const pMed = liveUrl(info?.photo_medium);
    if (pMed) return pMed;
    const pRaw = liveUrl(info?.photo);
    if (pRaw) {
      const derived = /^https?:\/\//i.test(pRaw) ? mediumBannerUrl(pRaw) : pRaw;
      if (!failedHeroUrls.has(derived)) return derived;
    }
    return !infoLoading ? liveUrl(coverMedUrl) : null;
  });
  const isLocalAsset = (u: string | null) =>
    Boolean(u && (!/^https?:\/\//i.test(u) || /^https?:\/\/(?:asset\.localhost|127\.0\.0\.1|localhost)(?::\d+)?\//i.test(u)));
  const highSrc = $derived.by(() => {
    const candidate = liveUrl(info?.banner) ?? liveUrl(info?.photo) ?? (!infoLoading ? liveUrl(coverHighUrl) : null);
    if (dataSaver) {
      // Under Data Saver, still display locally cached high-res files (0 network bytes).
      return candidate && isLocalAsset(candidate) ? candidate : null;
    }
    return candidate;
  });
  const src = $derived(highSrc ?? medSrc ?? lowSrc);
  const initialWarmHero = untrack(() => {
    const k = name.toLowerCase();
    const remembered = knownHero.get(k) ?? null;
    const candidates = [highSrc, medSrc, lowSrc].filter((u): u is string => Boolean(u));
    for (const c of candidates) {
      if (c === remembered || app.isImageWarm(c)) return c;
    }
    return null;
  });
  let loaded = $state<string | null>(initialWarmHero);
  let loadedArtist = $state(untrack(() => name));
  let heroInstant = $state(Boolean(initialWarmHero));
  // How sharp the picture on screen is (1 low, 2 medium, 3 high): a new link
  // never swaps it for a blurrier one.
  let shownRank = 0;
  $effect(() => {
    const who = name;
    const k = who.toLowerCase();
    if (loadedArtist !== who) {
      loadedArtist = who;
      const remembered = knownHero.get(k) ?? null;
      const candidates = [highSrc, medSrc, lowSrc].filter((u): u is string => Boolean(u));
      const warm = candidates.find((c) => c === remembered || app.isImageWarm(c)) ?? null;
      loaded = warm;
      shownRank = !warm ? 0 : warm === highSrc ? 3 : warm === medSrc ? 2 : 1;
      heroInstant = Boolean(warm);
    }
    const low = lowSrc;
    const med = medSrc && medSrc !== low && medSrc !== highSrc ? medSrc : null;
    const high = highSrc;
    if (!low && !med && !high) {
      loaded = null;
      shownRank = 0;
      return;
    }
    if (high && (app.isImageWarm(high) || knownHero.get(k) === high)) {
      loaded = high;
      shownRank = 3;
      rememberHero(k, high);
      return;
    }
    if (med && (app.isImageWarm(med) || knownHero.get(k) === med) && loaded !== high && shownRank <= 2) {
      loaded = med;
      shownRank = 2;
    } else if (low && (app.isImageWarm(low) || knownHero.get(k) === low) && loaded !== high && loaded !== med && shownRank <= 1) {
      loaded = low;
      shownRank = 1;
    }
    let active = true;
    let lowIm: HTMLImageElement | null = null;
    let medIm: HTMLImageElement | null = null;
    let highIm: HTMLImageElement | null = null;
    let medDone = loaded === med || loaded === high;
    let highDone = loaded === high;

    if (low && loaded !== high && loaded !== med && loaded !== low && shownRank < 1) {
      lowIm = new Image();
      lowIm.decoding = "async";
      lowIm.onload = () => {
        if (active && !medDone && !highDone && shownRank <= 1) {
          app.markImageWarm(low);
          rememberHero(k, low);
          loaded = low;
          shownRank = 1;
        }
      };
      lowIm.onerror = () => {
        if (active) markHeroFailed(low);
      };
      lowIm.src = low;
    }

    if (med && !medDone && !highDone) {
      medIm = new Image();
      medIm.decoding = "async";
      const promoteMed = () => {
        if (!active || highDone || shownRank > 2) return;
        medDone = true;
        app.markImageWarm(med);
        rememberHero(k, med);
        loaded = med;
        shownRank = 2;
      };
      medIm.onload = () => {
        if (medIm && typeof medIm.decode === "function") medIm.decode().then(promoteMed, promoteMed);
        else promoteMed();
      };
      medIm.onerror = () => {
        if (active) markHeroFailed(med);
      };
      medIm.src = med;
    }

    if (high && !highDone) {
      highIm = new Image();
      highIm.decoding = "async";
      const promoteHigh = () => {
        if (!active) return;
        highDone = true;
        app.markImageWarm(high);
        rememberHero(k, high);
        loaded = high;
        shownRank = 3;
      };
      highIm.onload = () => {
        if (highIm && typeof highIm.decode === "function") highIm.decode().then(promoteHigh, promoteHigh);
        else promoteHigh();
      };
      highIm.onerror = () => {
        if (active) {
          markHeroFailed(high);
          if (!low && !med) { loaded = null; shownRank = 0; }
        }
      };
      highIm.src = high;
    }

    return () => {
      active = false;
      if (lowIm) { lowIm.onload = null; lowIm.onerror = null; lowIm.src = ""; }
      if (medIm) { medIm.onload = null; medIm.onerror = null; medIm.src = ""; }
      if (highIm) { highIm.onload = null; highIm.onerror = null; highIm.src = ""; }
    };
  });
  // The picture on screen stays while a sharper one (or the cached copy of the
  // same one) loads, so the hero never drops back to the skeleton.
  const heroReady = $derived(!!loaded && loadedArtist === name && !failedHeroUrls.has(loaded));
  const stillLoading = $derived(!heroReady && (!!src || infoLoading || loading));
  const heroE = $derived.by(() => {
    if (!heroReady) return 0;
    if (heroInstant) return 1;
    const k = revealK(`artist:hero:${name}`, 0.8);
    return 1 - (1 - k) * (1 - k);
  });

  const meta = $derived.by(() => {
    const parts: string[] = [];
    if (totalSongs > 0) parts.push(tf("common.n_songs", { n: totalSongs }));
    if (fans) parts.push(tf("artist.fans", { n: compactCount(fans) }));
    return parts.join(" · ");
  });
  // One of this artist's songs is on: the button pauses / resumes it.
  const here = $derived(!!app.player.current && (app.player.current.artist.toLowerCase() === name.toLowerCase() || playingFrom(tracks)));
  const radioOn = $derived(app.isRadioOn(artistRadioKey(name)));
  function play() { playListTracks(tracks, name, here); }
  function more(e: PointerEvent) {
    e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: tracks[0] ?? null, artist: name });
  }

  const about = $derived(info?.bio?.trim() ? info.bio : null);
  const tags = $derived((info?.tags ?? []).filter((g) => g.trim().length > 0).slice(0, 5));
  const links = $derived((info?.links ?? []).filter((x) => x.url?.trim()));
  const wiki = $derived(links.find((x) => /wikipedia/i.test(x.url) || /wikipedia/i.test(x.label))?.url ?? links[0]?.url ?? "");
  const aboutK = $derived.by(() => (about ? revealK(`artist:about:${wiki || name}`, 0.5) : 1));
  const slimAbout = $derived(!about && !tags.length && !infoLoading && links.length > 0);
  const showAbout = $derived(!!about || links.length > 0 || tags.length > 0 || infoLoading);

  // Your liked songs by this artist.
  const likedList = $derived<ListKey>({ kind: "artist_liked", artist: name });
  const liked = $derived(app.listTracks(likedList));
  const accent = $derived(themeColors(app.config?.visuals.theme ?? "glyph").accent);

  // The catalog's discography when known, else the songs found grouped.
  const releases = $derived(uniqBy(page?.releases ?? [], (r) => r.id));
  const grouped = $derived(releases.length ? [] : groupAlbums(tracks));
  const seed = (r: Release): Track => ({ id: r.id, source: "deezer", title: r.title, artist: r.artist, album: r.title, cover_url: r.cover_url ?? undefined });
  const similar = $derived(page?.similar ?? []);

  let popRowsEl: HTMLDivElement | undefined = $state();
  $effect(() => {
    if (compact) return;
    return registerListNav({
      count: () => shownCount,
      play: (i) => {
        const tr = tracks[i];
        if (tr && app.allowed(tr)) app.play(tracks, i, name);
      },
      scrollTo: (i) => scrollDomRowIntoView(popRowsEl, i),
    });
  });

  function listMenu(e: MouseEvent) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: liked[0] ?? null, list: likedList });
  }
</script>

{#snippet aboutCard(mobile: boolean)}
  <!-- Only links (no bio, no tags): just the links as a small chip, no card. -->
  {#if slimAbout}
    <div data-part="artist-about" class="about slim" class:mob={mobile}>
      <div class="alinks">
        {#each links as lnk (lnk.url)}
          <button class="wiki" onclick={() => backend().call("open_url", { url: lnk.url }).catch(() => {})}>{lnk.label}<Icon name="external-link" size={11} /></button>
        {/each}
      </div>
    </div>
  {:else}
  <div data-part="artist-about" class="about" class:mob={mobile}>
    <div class="at">{t("artist.about")}</div>
    <SkeletonSwap loading={!about && !links.length && !tags.length && infoLoading}>
      {#snippet skeleton()}
        <Skeleton w="100%" h={64} radius={6} id="about-sk-{name}" />
      {/snippet}
      {#if tags.length}
        <div class="atags">
          {#each tags as g (g)}<span class="atag">{g}</span>{/each}
        </div>
      {/if}
      {#if about}
        <div class="ab scroll" class:open={aboutOpen} style:opacity={0.15 + 0.85 * aboutK} use:measureCut={about} use:fadeEdges={{ top: 16, bottom: 16, minOverflow: 8, active: aboutOpen }}>{about}</div>
      {/if}
      {#if aboutCut || aboutOpen || links.length}
        <div class="af">
          {#if aboutCut || aboutOpen}<button class="more" onclick={() => (aboutOpen = !aboutOpen)}>{aboutOpen ? t("artist.less") : t("artist.more")}</button>{:else}<span></span>{/if}
          {#if links.length}
            <div class="alinks">
              {#each links as lnk (lnk.url)}
                <button class="wiki" onclick={() => backend().call("open_url", { url: lnk.url }).catch(() => {})}>{lnk.label}<Icon name="external-link" size={11} /></button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </SkeletonSwap>
  </div>
  {/if}
{/snippet}

<div class="ap" data-part="artist" class:mob={compact} class:hero-full={compact && full} class:hero-pulling={compact && pulling} class:hero-animating={compact && heroAnim} use:heroPull>
  <div class="hero-wrap" data-part="artist-header" class:has-about={showAbout && !compact} class:open={deskOpen}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <section
      class="hero"
      class:mob={compact}
      class:full={compact && full}
      class:pulling={compact && pulling}
      class:animating={compact && heroAnim}
      class:open={deskOpen}
      style:--hero-bottom={compact ? `${phone.bottomH + 4}px` : undefined}
      bind:this={heroEl}
      onclick={onHeroClick}
    >
      <div class="hero-stage" bind:this={stageEl} ontransitionend={onStageTransitionEnd}>
        <div class="pmask" class:mob={compact}>
          <div class="photo-scale" bind:this={photoScaleEl}>
            {#if heroReady}
              <!-- The fade at the bottom sits on a still frame, so it stays at the hero's edge while the photo zooms. -->
              <img data-part="artist-photo" class="photo" in:fade={{ duration: !heroInstant && !fx.reduce && (fx.still || !fx.ascii) ? 350 : 0 }} class:mob={compact} class:sd={compact && scrollFx} src={loaded} alt="" style:opacity={0.1 + 0.9 * heroE} style:transform={heroZoom} onerror={() => { if (loaded) markHeroFailed(loaded); }} />
            {/if}
          </div>
          {#if heroReady && heroE < 1}<div class="sk" style:opacity={1 - heroE}><Skeleton w="100%" h="100%" radius={compact ? 0 : 14} id="hero-rv-{name}" /></div>{/if}
          {#if stillLoading}<div class="sk" out:fade={{ duration: 200 }}><Skeleton w="100%" h="100%" radius={compact ? 0 : 14} id="hero-sk-{name}" /></div>{/if}
          {#if compact}<div class="dim-veil"></div>{/if}
        </div>
        {#if compact}<div class="scrim-bot"></div>{/if}
        <div data-part="artist-info" class="hinfo" class:mob={compact}>
          <div class="nrow">
            <h1 data-part="artist-name" class="name" class:trunc={!compact}><Decode text={name} key="artist:name:{name}" dur={0.7} /></h1>
            {#if verified}<VerifiedBadge size={compact ? 20 : 24} />{/if}
          </div>
          {#if !compact}
            <!-- Whole photo open: only the name stays; this part folds away. -->
            <div class="hextra"><div class="hextra-in">
            {#if meta}<span data-part="artist-meta" class="hmeta">{meta}</span>{/if}
            <div class="hacts" data-part="artist-actions">
              {#if has}
                <span class="pl"><RoundPlay size={48} playing={here && app.playing} loading={here && app.loading} onclick={play} /></span>
                <HeroIcon name="shuffle" color={app.player.shuffle ? "var(--accent)" : "rgba(255,255,255,.72)"} pressed={app.player.shuffle} onclick={() => toggleListShuffle(tracks, name, here)} />
                <HeroIcon name="radio" color={radioOn ? "var(--accent)" : undefined} pressed={radioOn} loading={app.isRadioLoading(artistRadioKey(name))} onclick={() => artistRadio(name)} />
                <FollowButton {name} />
                <HeroIcon name="ellipsis-vertical" onpointerdown={more} />
              {:else}
                <FollowButton {name} />
              {/if}
            </div>
            </div></div>
          {/if}
        </div>
      </div>
      {#if compact}<div class="scrim-top"></div>{/if}
      {#if !compact && heroReady}
        <button class="hero-exp" transition:fade={{ duration: fx.reduce ? 0 : 200 }} aria-label={deskOpen ? t("artist.banner.close") : t("artist.banner.open")} aria-pressed={deskOpen} use:tip={deskOpen ? t("artist.banner.close") : t("artist.banner.open")} onclick={toggleDeskHero}>
          <Icon name={deskOpen ? "minimize-2" : "maximize-2"} size={16} color="#fff" />
        </button>
      {/if}
    </section>
    {#if showAbout && !compact}
      {@render aboutCard(false)}
    {/if}
  </div>

  <div class="ap-body" data-part="artist-body" bind:this={bodyEl}>
    <PluginSlot place="artist" />
  {#if compact}
    <div class="mob-bar">
      {#if compactMeta}<div data-part="artist-meta" class="mob-meta">{compactMeta}</div>{/if}
      <div data-part="artist-actions" class="mob-acts">
        <FollowButton {name} h={34} />
        {#if has}
          <HeroIcon name="radio" color={radioOn ? "var(--accent)" : undefined} pressed={radioOn} loading={app.isRadioLoading(artistRadioKey(name))} onclick={() => artistRadio(name)} />
          <span class="flex1"></span>
          <HeroIcon name="shuffle" color={app.player.shuffle ? "var(--accent)" : "rgba(255,255,255,.72)"} pressed={app.player.shuffle} onclick={() => toggleListShuffle(tracks, name, here)} />
          <RoundPlay size={48} accent playing={here && app.playing} loading={here && app.loading} onclick={play} />
        {/if}
      </div>
    </div>
  {/if}

  <div class="top" class:mob={compact}>
    <div data-part="artist-popular" class="pop">
      <SectionTitle title={t("artist.popular")} accent={t("hl.popular")} />
      <SkeletonSwap loading={!has && loading}>
        {#snippet skeleton()}
          <SkeletonRows prefix="artist" n={5} />
        {/snippet}
        {#if !has}
          <EmptyState
            icon={isOffline ? "wifi-off" : "music-2"}
            title={isOffline ? t("offline.bar") : t("artist.empty")}
            sub={isOffline ? t("artist.offline.sub") : t("artist.empty.sub")}
          >
            <Button onclick={() => app.retryArtist(name)}>{t("common.retry")}</Button>
          </EmptyState>
        {:else}
          <div data-part="artist-tracks" class="pop-list">
            <div class="rows rise-list" bind:this={popRowsEl}>
              {#each tracks.slice(0, baseCount) as _, i (i)}
                {#if compact}
                  <PhoneSongRow {tracks} index={i} context={name} number={i + 1} />
                {:else}
                  <SongRow {tracks} index={i} context={name} selected={app.selectedRow === i} />
                {/if}
              {/each}
              {#if hasMoreSongs}
                <div class="pop-peek" class:expanded={songsExpanded}>
                  <div class="peek-row" aria-hidden={!songsExpanded} inert={!songsExpanded}>
                    {#if compact}
                      <PhoneSongRow {tracks} index={POP_COLLAPSED} context={name} number={POP_COLLAPSED + 1} />
                    {:else}
                      <SongRow {tracks} index={POP_COLLAPSED} context={name} selected={songsExpanded && app.selectedRow === POP_COLLAPSED} />
                    {/if}
                  </div>
                  <div class="peek-btn" aria-hidden={songsExpanded} inert={songsExpanded}>
                    <Button onclick={() => (songsExpanded = true)}>{t("artist.show_more_n")}</Button>
                  </div>
                </div>
                <div class="pop-more" class:open={songsExpanded} aria-hidden={!songsExpanded} inert={!songsExpanded}>
                  <div class="pop-more-in">
                    {#each extraTracks as _, j (j)}
                      {@const idx = POP_COLLAPSED + 1 + j}
                      <div class="extra-row" style:--i={j}>
                        {#if compact}
                          <PhoneSongRow {tracks} index={idx} context={name} number={idx + 1} />
                        {:else}
                          <SongRow {tracks} index={idx} context={name} selected={songsExpanded && app.selectedRow === idx} />
                        {/if}
                      </div>
                    {/each}
                    <div class="all">
                      <Button onclick={() => (songsExpanded = false)}>{t("artist.show_less")}</Button>
                    </div>
                  </div>
                </div>
              {/if}
            </div>
          </div>
        {/if}
      </SkeletonSwap>
    </div>
    {#if liked.length}
      <div class="liked rise-list" class:mob={compact}>
        {#if !compact}<SectionTitle title={t("artist.liked")} accent={t("hl.liked")} />{/if}
        <button data-part="artist-liked" class="lcard" class:mob={compact} onclick={() => app.openListView(likedList)} oncontextmenu={listMenu}>
          <span class="l-av">
            <ArtistAvatar {name} size={compact ? 48 : 56} />
            <span class="l-badge"><Icon name="heart-fill" size={compact ? 11 : 12} color="#0a0a0a" /></span>
          </span>
          <span class="ltx">
            <span class="ln">{compact ? t("artist.liked") : tf("artist.liked_n", { n: liked.length })}</span>
            <span class="lb trunc">{compact ? `${tf("common.n_songs", { n: liked.length })} · ${name}` : tf("artist.by", { name })}</span>
          </span>
          {#if compact}<span class="flex1"></span><Icon name="chevron-right" size={18} color="var(--dim)" />{/if}
        </button>
      </div>
    {/if}
  </div>

  {#if releases.length || grouped.length}
    <div data-part="artist-releases" class="sect albums">
      <div class="sh">
        <SectionTitle title={t("artist.albums")} />
        <span class="flex1"></span>
        <Button kind="text" onclick={() => app.navigate("releases")}>{t("artist.show_all")}</Button>
      </div>
      <div class="side rise-list" use:sideScroll use:fadeEdges={{ axis: "x", size: 28, minOverflow: 16 }}>
        {#if releases.length}
          {#each releases.slice(0, ROW) as r (r.id)}
            <ReleaseCard title={r.title} artist={r.artist} tracks={[seed(r)]} label={r.year ? `${r.year} · ${releaseKind(r.kind)}` : releaseKind(r.kind)} onopen={() => app.openAlbum(r.title, r.artist, [], seed(r), { kind: r.kind, tracks: r.tracks })} />
          {/each}
        {:else}
          {#each grouped.slice(0, ROW) as g (g.title)}
            <ReleaseCard title={g.title} artist={name} tracks={g.tracks} label={albumLabel(g.title, name, g.tracks.length)} onopen={() => app.openListView({ kind: "album", title: g.title, artist: name, tracks: g.tracks })} />
          {/each}
        {/if}
      </div>
    </div>
  {/if}

  {#if similar.length}
    <div data-part="artist-similar" class="sect sim">
      <div class="sh">
        <SectionTitle title={t("artist.similar")} accent={t("hl.similar")} />
        <span class="flex1"></span>
        <Button kind="text" onclick={() => app.navigate("similar")}>{t("artist.show_all")}</Button>
      </div>
      <div class="side rise-list" use:sideScroll use:fadeEdges={{ axis: "x", size: 28, minOverflow: 16 }}>
        {#each similar as n (n)}<ArtistCard name={n} />{/each}
      </div>
    </div>
  {/if}

  {#if compact && showAbout}
    {@render aboutCard(true)}
  {/if}
  </div>
</div>

<style>
  .ap { display: flex; flex-direction: column; gap: 22px; padding-bottom: 20px; min-width: 0; }
  /* No icon in front of section titles, so they are bigger (like Home). */
  .ap :global(h2.sec) { font-size: calc(var(--lg) + 4px * var(--k)); font-weight: 700; }
  .ap:not(.mob) { container: artist / inline-size; }
  .ap.mob { gap: 12px; }
  .ap-body { display: flex; flex-direction: column; gap: 22px; min-width: 0; }
  .ap.mob .ap-body { position: relative; z-index: 1; gap: 12px; transition: transform .38s var(--ease), opacity .32s var(--ease); }
  .ap.mob.hero-full .ap-body { opacity: 0; pointer-events: none; }
  .ap.mob.hero-pulling .ap-body { transition: none; }
  .ap.mob.hero-pulling .ap-body,
  .ap.mob.hero-animating .ap-body { will-change: transform, opacity; }
  .hero-wrap { position: relative; display: flex; flex-direction: column; min-width: 0; }
  .ap.mob .hero-wrap { z-index: 2; }
  .hero { position: relative; margin: -12px calc(-1 * var(--page-x)) 0; height: 480px; border-radius: 14px 14px 0 0; overflow: hidden; flex: none; transition: height .42s var(--ease); }
  /* Desktop "whole photo": the hero grows to the page height, the bottom fade
     gets short and the name, buttons and About card fade away. */
  .hero.open { height: var(--hero-open-h, 80vh); cursor: zoom-out; }
  .hero-exp { position: absolute; top: 24px; right: 20px; z-index: 3; width: 34px; height: 34px; border-radius: 8px; display: grid; place-items: center; background: rgba(0, 0, 0, .45); transition: background-color .15s ease-out; }
  .hero-exp:hover { background: rgba(0, 0, 0, .65); }
  .about { transition: opacity .3s var(--ease); }
  .hero-wrap.open .about { opacity: 0; pointer-events: none; }
  /* Open: the fans line and buttons fold away, so the name slides down to the
     bottom left (like on phones). */
  .hextra { display: grid; grid-template-rows: 1fr; transition: grid-template-rows .42s var(--ease), opacity .3s var(--ease); }
  .hextra-in { min-height: 0; overflow: hidden; display: flex; flex-direction: column; padding-bottom: 6px; margin-bottom: -6px; }
  .hero.open .hextra { grid-template-rows: 0fr; opacity: 0; pointer-events: none; }
  /* Phones: the photo also fills the status bar strip (Compact.svelte .bleed), so it is that much taller. */
  .hero.mob {
    --hero-base-h: max(calc(240px + var(--safe-top, env(safe-area-inset-top, 0px))), calc(min(320px, 44vh) + var(--safe-top, env(safe-area-inset-top, 0px))));
    --hero-full-h: calc(var(--app-h, 100dvh) - var(--hero-bottom, 124px));
    margin: calc(-1 * var(--page-top, 8px)) calc(-1 * var(--page-x, 16px)) 0;
    height: var(--hero-base-h);
    border-radius: 0;
    overflow: visible;
  }
  .hero-stage { position: absolute; inset: 0; }
  .photo-scale { position: absolute; inset: 0; }
  /* Pulled open on phones: stage and body translate while the resting-height
     photo frame scales around its bottom edge, keeping y=0 pinned with zero
     layout reflow or mask re-rasterization. */
  .hero.mob .hero-stage {
    top: auto;
    bottom: 0;
    height: var(--hero-full-h);
    pointer-events: none;
    transition: transform .38s var(--ease);
  }
  .hero.mob.full .hero-stage { pointer-events: auto; }
  .hero.mob .photo-scale {
    top: auto;
    bottom: 0;
    height: var(--hero-base-h);
    overflow: hidden;
    transform-origin: 50% 100%;
    transition: transform .38s var(--ease);
  }
  .hero.mob.pulling .hero-stage,
  .hero.mob.pulling .photo-scale { transition: none; }
  .hero.mob.pulling .hero-stage,
  .hero.mob.animating .hero-stage,
  .hero.mob.pulling .photo-scale,
  .hero.mob.animating .photo-scale { will-change: transform; }
  /* ascii.rs photo_fade: crop at 30 % from the top, 80 % brightness, alpha
     fades (smoothstep) from 60 % of the height to the bottom. */
  .pmask { --fs: 60%; position: absolute; inset: 0; overflow: hidden; border-radius: 14px 14px 0 0; transition: --fs .42s var(--ease);
    -webkit-mask-image: linear-gradient(#000 var(--fs), rgba(0,0,0,.84) calc(var(--fs) + (100% - var(--fs)) * .2), rgba(0,0,0,.5) calc(var(--fs) + (100% - var(--fs)) * .5), rgba(0,0,0,.16) calc(var(--fs) + (100% - var(--fs)) * .8), transparent);
    mask-image: linear-gradient(#000 var(--fs), rgba(0,0,0,.84) calc(var(--fs) + (100% - var(--fs)) * .2), rgba(0,0,0,.5) calc(var(--fs) + (100% - var(--fs)) * .5), rgba(0,0,0,.16) calc(var(--fs) + (100% - var(--fs)) * .8), transparent); }
  .hero.open .pmask { --fs: 88%; }
  @property --fs { syntax: "<percentage>"; inherits: true; initial-value: 60%; }
  .pmask.mob {
    border-radius: 0;
    -webkit-mask-image: linear-gradient(to top, transparent 0px, rgba(0,0,0,.16) 24px, rgba(0,0,0,.5) 58px, rgba(0,0,0,.84) 94px, #000 130px);
    mask-image: linear-gradient(to top, transparent 0px, rgba(0,0,0,.16) 24px, rgba(0,0,0,.5) 58px, rgba(0,0,0,.84) 94px, #000 130px);
  }
  .photo { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; object-position: center 30%; filter: brightness(.8); transition: filter .42s var(--ease); }
  .hero.open .photo { filter: none; }
  .photo.mob { object-position: center 22%; filter: none; transform-origin: 50% 22%; will-change: transform; }
  /* Same zoom as heroZoom, run by the browser along the phone page scroll. */
  .photo.sd { animation: hero-zoom linear both; animation-timeline: --page; animation-range: 0px 400px; }
  @keyframes hero-zoom { from { transform: none; } to { transform: translateY(120px) scale(1.25); } }
  .dim-veil { position: absolute; inset: 0; pointer-events: none; background: rgba(0, 0, 0, .1); transition: opacity .38s var(--ease); }
  .hero.full .dim-veil { opacity: 0; }
  .scrim-top { position: absolute; top: 0; left: 0; right: 0; height: 112px; pointer-events: none; background: linear-gradient(to bottom, rgba(0,0,0,.32), transparent); }
  .scrim-bot { position: absolute; left: 0; right: 0; bottom: 0; height: 210px; pointer-events: none; background: linear-gradient(to top, transparent 0px, rgba(0,0,0,.48) 54px, rgba(0,0,0,.34) 114px, transparent 210px); }
  .sk { position: absolute; inset: 0; }
  .hinfo { position: absolute; left: 32px; right: 32px; bottom: 40px; display: flex; flex-direction: column; min-width: 0; }
  .hero-wrap.has-about .hinfo { right: 400px; }
  .hinfo.mob { left: var(--page-x, 16px); right: var(--page-x, 16px); bottom: 6px; transition: transform .38s var(--ease); }
  .hero.full .hinfo.mob { transform: translate3d(0, -12px, 0); }
  .nrow { padding-top: 2px; display: flex; align-items: center; gap: 12px; min-width: 0; }
  .name { margin: 0; font-size: calc(46px * var(--k)); line-height: 52px; font-weight: 700; color: #fff; }
  .hinfo.mob .name { font-size: clamp(28px, 8.5vw, 38px); line-height: 1.22; display: -webkit-box; line-clamp: 2; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .hmeta { padding-top: 6px; font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .65); }
  .hacts { padding-top: 18px; display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .mob-bar { display: flex; flex-direction: column; gap: 8px; }
  .mob-meta { font-size: calc(13px * var(--k)); color: var(--dim); font-weight: 500; }
  .mob-acts { display: flex; align-items: center; gap: 12px; }
  .pl { margin-right: 6px; display: flex; }
  .about { position: absolute; right: 8px; bottom: 40px; z-index: 2; width: 340px; padding: 14px; border-radius: 12px; background: rgba(0, 0, 0, .6); display: flex; flex-direction: column; gap: 8px; }
  .about.mob { position: static; width: 100%; background: var(--card); border-color: rgba(255, 255, 255, .07); }
  .about.slim { width: auto; padding: 7px 12px; border-radius: 8px; }
  .about.slim.mob { align-self: flex-start; width: auto; }
  .about.slim .wiki { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .6); }
  .at { font-size: calc(14px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .ab { font-size: calc(12.5px * var(--k)); line-height: 18px; color: rgba(255, 255, 255, .72); max-height: 72px; overflow: hidden; user-select: text; transition: max-height .25s var(--ease); white-space: pre-line; }
  .ab.open { max-height: 198px; overflow-y: auto; }
  .af { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .atags { display: flex; flex-wrap: wrap; gap: 5px; }
  .atag { height: 22px; padding: 0 8px; border-radius: 999px; background: rgba(255, 255, 255, .09); color: rgba(255, 255, 255, .78); font-size: calc(11px * var(--k)); font-weight: 500; display: inline-flex; align-items: center; }
  .alinks { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .more { font-size: calc(12px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .6); transition: color .12s; }
  .more:hover { color: rgba(255, 255, 255, .95); }
  .wiki { display: flex; align-items: center; gap: 4px; font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .45); transition: color .12s; }
  .wiki:hover { color: rgba(255, 255, 255, .85); }
  .top { display: flex; align-items: flex-start; gap: 32px; min-width: 0; }
  .top.mob { flex-direction: column; align-items: stretch; gap: 14px; }
  .pop { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 8px; }
  .pop-list { display: flex; flex-direction: column; min-width: 0; }
  .rows { display: flex; flex-direction: column; min-width: 0; }
  @property --peek-top { syntax: "<number>"; inherits: true; initial-value: 0.65; }
  @property --peek-mid { syntax: "<number>"; inherits: true; initial-value: 0.28; }
  @property --peek-bot { syntax: "<number>"; inherits: true; initial-value: 0; }
  .pop-peek { position: relative; min-width: 0; }
  .peek-row {
    --peek-top: 0.65;
    --peek-mid: 0.28;
    --peek-bot: 0;
    pointer-events: none;
    user-select: none;
    -webkit-mask-image: linear-gradient(to bottom, rgba(0, 0, 0, var(--peek-top)) 0%, rgba(0, 0, 0, var(--peek-mid)) 48%, rgba(0, 0, 0, var(--peek-bot)) 94%);
    mask-image: linear-gradient(to bottom, rgba(0, 0, 0, var(--peek-top)) 0%, rgba(0, 0, 0, var(--peek-mid)) 48%, rgba(0, 0, 0, var(--peek-bot)) 94%);
    transition: --peek-top .32s var(--ease), --peek-mid .32s var(--ease), --peek-bot .32s var(--ease);
  }
  .pop-peek.expanded .peek-row {
    --peek-top: 1;
    --peek-mid: 1;
    --peek-bot: 1;
    pointer-events: auto;
    user-select: auto;
  }
  .peek-btn {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: opacity .22s ease-out .08s, transform .28s var(--ease) .08s;
  }
  .pop-peek.expanded .peek-btn {
    opacity: 0;
    transform: scale(.92);
    pointer-events: none;
    transition: opacity .16s ease-out, transform .2s var(--ease);
  }
  .pop-more {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    transition: grid-template-rows .34s var(--ease), opacity .24s ease-out;
  }
  .pop-more.open {
    grid-template-rows: 1fr;
    opacity: 1;
    transition: grid-template-rows .38s var(--ease), opacity .28s ease-out;
  }
  .pop-more-in {
    overflow: hidden;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .extra-row {
    min-width: 0;
    opacity: 0;
    transform: translateY(-6px);
    transition: opacity .2s ease-out, transform .26s var(--ease);
  }
  .pop-more.open .extra-row {
    opacity: 1;
    transform: none;
    transition: opacity .26s ease-out, transform .34s var(--ease);
    transition-delay: calc(var(--i, 0) * 32ms);
  }
  .all {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 8px 0 4px;
    opacity: 0;
    transform: translateY(-4px);
    transition: opacity .18s ease-out, transform .22s var(--ease);
  }
  .pop-more.open .all {
    opacity: 1;
    transform: none;
    transition: opacity .26s ease-out .1s, transform .32s var(--ease) .1s;
  }
  .liked { flex: none; width: 300px; display: flex; flex-direction: column; gap: 12px; min-width: 0; }
  .liked.mob { order: -1; width: 100%; }
  .lcard { display: flex; align-items: center; gap: 14px; padding: 10px; border-radius: 8px; background: var(--card); transition: background-color .12s ease-out; width: 100%; min-width: 0; }
  .lcard.mob { padding: 8px 10px; border-radius: 10px; }
  .l-av { position: relative; flex: none; }
  .l-badge { position: absolute; right: -3px; bottom: -3px; width: 20px; height: 20px; border-radius: 6px; background: var(--accent); border: 2px solid #0e0e0e; display: grid; place-items: center; }
  .lcard:hover { background: linear-gradient(rgba(255, 255, 255, .04), rgba(255, 255, 255, .04)), var(--card); }
  .ltx { min-width: 0; flex: 1; display: flex; flex-direction: column; gap: 2px; }
  .ln { font-size: var(--md); font-weight: 500; color: rgba(255, 255, 255, .95); }
  .lb { font-size: var(--sm); color: rgba(255, 255, 255, .55); }
  .sect { display: flex; flex-direction: column; }
  .albums { gap: 12px; }
  .sim { gap: 10px; }
  .sh { display: flex; align-items: center; }
  .sh :global(.text) { font-size: var(--sm); font-weight: 500; }
  .side { display: flex; gap: 4px; margin: 0 calc(-1 * var(--page-x)) 0 -8px; padding-right: var(--page-x); overflow-x: auto; overflow-y: hidden; scrollbar-width: none; overscroll-behavior-x: contain; }
  .ap.mob .side { margin: 0 calc(-1 * var(--page-x)); padding: 0 var(--page-x); }
  .side::-webkit-scrollbar { display: none; }

  /* Cramped desktop (e.g. narrow window or right side panel open): move About below hero and stack Liked songs below Popular songs. */
  @container artist (max-width: 780px) {
    .hero-wrap.has-about { gap: 16px; }
    .hero { height: 400px; }
    .hero-wrap.has-about .hinfo { right: 32px; }
    .hero-wrap > .about { position: static; width: 100%; background: var(--card); }
    .top { flex-direction: column; align-items: stretch; gap: 20px; }
    .liked { width: 100%; }
  }
  @container artist (max-width: 560px) {
    .hero { height: 360px; }
    .hinfo, .hero-wrap.has-about .hinfo { left: 20px; right: 20px; bottom: 24px; }
    .name { font-size: clamp(26px, 8cqi, 40px); line-height: 1.22; }
  }
</style>

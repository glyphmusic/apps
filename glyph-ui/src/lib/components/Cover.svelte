<script lang="ts" module>
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { trackKey, type Track } from "../api/types";
  import { scrolledLately } from "../scroll-intent";
  import { artworkTier, observeArtwork } from "./artwork";
  /**
   * Low-, medium-, and high-resolution covers already shown once (kept
   * separately so a low/medium preview never prevents upgrading to high).
   */
  const knownLow = new Map<string, string>();
  const knownMed = new Map<string, string>();
  const knownHigh = new Map<string, string>();
  function rememberIn(map: Map<string, string>, sig: string, url: string) {
    map.delete(sig);
    map.set(sig, url);
    if (map.size > 1500) map.delete(map.keys().next().value!);
  }
  const sigOf = (t: Track) => `${app.coverGeneration}|${trackKey(t)}|${t.source}|${t.id}|${t.cover_url ?? ""}`;
  /** Cached cover URL for `t` (highest tier already known), or null. */
  export function cachedCover(t: Track | null | undefined): string | null {
    if (!t) return null;
    const sig = sigOf(t);
    return knownHigh.get(sig) ?? knownMed.get(sig) ?? knownLow.get(sig) ?? null;
  }
  /** Cached high-resolution cover URL for `t`, or null. */
  export function cachedHighCover(t: Track | null | undefined): string | null {
    if (!t) return null;
    return knownHigh.get(sigOf(t)) ?? null;
  }
  /** Stores a decoded high-resolution cover URL so sheets reuse it immediately. */
  export function rememberHighCover(t: Track, url: string) {
    rememberIn(knownHigh, sigOf(t), url);
    markPainted(url);
  }
  const warming = new Set<string>();
  /** Cover URLs whose picture really loaded once (a URL alone is not enough:
   *  a cover shown "ready" before its picture loaded popped in without a fade). */
  const painted = new Set<string>();
  function markPainted(u: string | null | undefined) {
    if (!u) return;
    painted.delete(u);
    painted.add(u);
    if (painted.size > 3000) painted.delete(painted.values().next().value!);
  }
  /**
   * Fetches and decodes these songs' covers ahead of time (e.g. the next
   * songs of the queue), so a sheet that shows them later has them at once.
   * Only the first `high` songs get the large picture Now Playing shows, the
   * rest the small one of the queue rows. Skipped when Data Saver is enabled.
   */
  export function warmCovers(tracks: Track[], high = 3) {
    if (app.config?.storage?.data_saver) return;
    const b = backend();
    for (const [i, t] of tracks.entries()) {
      const sig = sigOf(t);
      const large = i < high;
      if (knownHigh.has(sig) || (!large && (knownLow.has(sig) || knownMed.has(sig)))) continue;
      // One key per size: a song that moves up still gets its large picture.
      const job = `${large ? "high" : "low"}|${sig}`;
      if (warming.has(job)) continue;
      warming.add(job);
      const known = large ? knownHigh : knownLow;
      const ask = large ? (b.coverHigh ? b.coverHigh(t) : b.cover(t)) : (b.coverLow ? b.coverLow(t) : b.cover(t));
      void ask.then((u) => {
        if (!u) return;
        const im = new Image();
        im.decoding = "async";
        im.src = u;
        return im.decode().then(() => { rememberIn(known, sig, u); markPainted(u); }, () => {});
      }).catch(() => {}).finally(() => warming.delete(job));
    }
  }
</script>

<script lang="ts">
  // widgets/cover.rs: the song's cover; shimmer while it loads, then fade in.
  // Shows low quality immediately so the user never waits on a blank card,
  // then upgrades seamlessly to high quality once decoded (skipped under Data Saver).
  import { untrack } from "svelte";
  import { netDown } from "../net.svelte";
  import Icon from "./Icon.svelte";
  import Skeleton from "./Skeleton.svelte";
  import { fx } from "../ui.svelte";
  import { cornerPx } from "../corners";
  import { asciiCoverSrc } from "../ascii-cover.svelte";
  import { drawTileField } from "../brand/mix-cover";
  let { track, size = 40, radius = 6, round = false, localOnly = false }: { track: Track | null | undefined; size?: number; radius?: number; round?: boolean; localOnly?: boolean } = $props();
  const r = $derived(round ? size / 2 : radius);
  const key = $derived(track ? `${app.coverGeneration}:${trackKey(track)}` : "");
  const loadSig = $derived(track ? sigOf(track) : "");
  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  // Use a larger cached tier only if the thumbnail is missing.
  const maxTier = $derived(artworkTier(size));
  let errSig = $state("");
  let stripCoverForSig = $state("");

  const knownHighUrl = $derived(loadSig && loadSig !== errSig ? (knownHigh.get(loadSig) ?? null) : null);
  const knownMedUrl = $derived(!dataSaver && loadSig && loadSig !== errSig ? (knownMed.get(loadSig) ?? null) : null);
  const knownLowUrl = $derived(loadSig && loadSig !== errSig ? (knownLow.get(loadSig) ?? null) : null);
  const isLocalAsset = (u: string | null) => Boolean(u && !/^https?:\/\//i.test(u)) || Boolean(u && /^https?:\/\/(?:asset\.localhost|127\.0\.0\.1|localhost)(?::\d+)?\//i.test(u));

  function pick(low: string | null, med: string | null, high: string | null) {
    // Data Saver can reuse full-size local art without a network request.
    if (dataSaver) {
      if (maxTier !== "low" && isLocalAsset(high)) return high;
      return low ?? (isLocalAsset(high) ? high : null);
    }
    if (maxTier === "low") return low ?? med ?? high;
    if (maxTier === "med") return med ?? high ?? low;
    return high ?? med ?? low;
  }
  const knownUrl = $derived(pick(knownLowUrl, knownMedUrl, knownHighUrl));
  const knownReady = $derived(!!knownUrl && painted.has(knownUrl));

  let lowUrl = $state<string | null>(untrack(() => knownLowUrl));
  let medUrl = $state<string | null>(untrack(() => knownMedUrl));
  let highUrl = $state<string | null>(untrack(() => knownHighUrl));
  let phase = $state<"loading" | "ready" | "none">(untrack(() => (knownReady ? "ready" : "loading")));
  let unveiling = $state(false);
  let loadedKey = $state(untrack(() => (knownReady ? key : "")));
  let box: HTMLDivElement | undefined = $state();
  let near = $state(false);
  // Decoding a cover that is not on screen yet must not hold up scrolling.
  let ahead = $state(false);

  const displayUrl = $derived.by(() => {
    if (!near || !track) return null;
    if (key !== loadedKey) return knownUrl;
    return pick(knownLowUrl ?? lowUrl, knownMedUrl ?? medUrl, knownHighUrl ?? highUrl);
  });
  const asciiMode = $derived(Boolean(app.config?.visuals?.ascii_covers));
  const renderSrc = $derived.by(() => {
    if (!displayUrl) return null;
    if (!asciiMode) return displayUrl;
    const direct = asciiCoverSrc(displayUrl, size, true);
    if (direct) return direct;
    // While an upgraded tier (medium/high) is rendering to ASCII, keep the
    // already-rendered lower tier visible so there is no skeleton flash.
    const med = knownMedUrl ?? (key === loadedKey ? medUrl : null);
    if (med && med !== displayUrl) {
      const m = asciiCoverSrc(med, size, true);
      if (m) return m;
    }
    const low = knownLowUrl ?? (key === loadedKey ? lowUrl : null);
    if (low && low !== displayUrl) {
      const l = asciiCoverSrc(low, size, true);
      if (l) return l;
    }
    return null;
  });
  const displayPhase = $derived<"loading" | "ready" | "none">(
    !track ? "none"
    : knownReady ? "ready"
    : key === loadedKey ? phase
    : "loading"
  );
  const showUnveil = $derived(!knownReady && unveiling);

  let timedOut = $state(false);
  // Fast thumbnails often finish before a shimmer has painted a useful
  // frame. Avoid allocating an animated layer and blur for each cache hit.
  const waiting = $derived(near && ((displayPhase === "loading" && !timedOut)
    || (asciiMode && !!displayUrl && !renderSrc)));
  let showLoader = $state(false);
  $effect(() => {
    void key;
    showLoader = waiting && size > 220;
    if (!waiting || size > 220) return;
    const timer = setTimeout(() => { showLoader = true; }, 150);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (!box) return;
    return observeArtwork(box, (visible, onScreen) => {
      ahead = !onScreen;
      near = visible;
      if (!visible) {
        loadedKey = "";
        lowUrl = null;
        medUrl = null;
        highUrl = null;
        phase = "loading";
        timedOut = false;
        unveiling = false;
      }
    }, () => phase === "ready");
  });

  $effect(() => {
    void loadSig;
    const ds = dataSaver;
    const tier = maxTier;
    // Back online: a cover that could not load offline is asked again.
    void netDown();
    const t = untrack(() => track);
    const k = key;
    if (!t) {
      loadedKey = "";
      lowUrl = null;
      medUrl = null;
      highUrl = null;
      phase = "none";
      timedOut = false;
      unveiling = false;
      return;
    }
    if (!near) return;
    const sig = untrack(() => loadSig);
    const useStripped = stripCoverForSig === sig && Boolean(t.cover_url);
    const reqTrack: Track = useStripped ? { ...t, cover_url: undefined } : t;
    const seenHigh = !ds && !useStripped ? knownHigh.get(sig) ?? null : null;
    const seenMed = !ds && !useStripped ? knownMed.get(sig) ?? null : null;
    const seenLow = !useStripped ? knownLow.get(sig) ?? null : null;

    // Updating loadedKey below must not restart this effect and issue the
    // same local lookup twice before the first response arrives.
    const sameTrack = untrack(() => k === loadedKey);
    if (!sameTrack) {
      loadedKey = k;
      lowUrl = seenLow;
      medUrl = seenMed;
      highUrl = seenHigh;
      phase = painted.has(untrack(() => pick(seenLow, seenMed, seenHigh)) ?? "") ? "ready" : "loading";
      timedOut = false;
      unveiling = false;
    } else if (ds) {
      medUrl = null;
      highUrl = null;
      if (seenLow && !lowUrl) lowUrl = seenLow;
    } else {
      if (seenHigh && !highUrl) highUrl = seenHigh;
      if (seenMed && !medUrl) medUrl = seenMed;
      if (seenLow && !lowUrl) lowUrl = seenLow;
    }

    // Already have what we need for the current mode!
    if (ds && (seenLow || (sameTrack && untrack(() => lowUrl !== null)))) {
      if (painted.has(untrack(() => displayUrl) ?? "")) phase = "ready";
      return;
    }
    if (!ds && (seenHigh || (sameTrack && untrack(() => highUrl !== null)))) {
      if (painted.has(untrack(() => displayUrl) ?? "")) phase = "ready";
      return;
    }
    if (!ds && tier === "low" && (seenMed || seenLow || (sameTrack && untrack(() => lowUrl !== null || medUrl !== null)))) {
      if (painted.has(untrack(() => displayUrl) ?? "")) phase = "ready";
      return;
    }
    if (!ds && tier === "med" && b0Medium() && (seenMed || (sameTrack && untrack(() => medUrl !== null)))) {
      if (painted.has(untrack(() => displayUrl) ?? "")) phase = "ready";
      return;
    }

    let alive = true;
    const ac = new AbortController();
    const late = setTimeout(() => { if (alive && phase === "loading") timedOut = true; }, 7000);
    let again: ReturnType<typeof setTimeout> | undefined;
    let medImg: HTMLImageElement | null = null;
    let highImg: HTMLImageElement | null = null;
    const b = backend();
    // What this size still needs from the network.
    const wantMed = !ds && tier !== "low" && Boolean(b.coverMedium);
    const wantHigh = !ds && (tier === "high" || (tier === "med" && !b.coverMedium));

    const promote = (tier: "med" | "high", u: string, onFail?: () => void) => {
      if (!alive || ds) return;
      const commit = () => {
        if (!alive) return;
        markPainted(u);
        if (tier === "high") {
          highUrl = u;
          rememberIn(knownHigh, sig, u);
        } else {
          medUrl = u;
          rememberIn(knownMed, sig, u);
        }
        if (phase === "none") { phase = "loading"; timedOut = true; }
      };
      if (typeof Image === "undefined") {
        commit();
        if (phase !== "ready") phase = "ready";
        return;
      }
      const im = new Image();
      if (tier === "high") highImg = im;
      else medImg = im;
      im.decoding = "async";
      im.onload = () => {
        if (typeof im.decode === "function") im.decode().then(commit, commit);
        else commit();
      };
      im.onerror = () => {
        if (alive) onFail?.();
      };
      im.src = u;
    };

    const ask = (retry: boolean) => {
      const fetchLow = () => (b.coverLow ? b.coverLow(reqTrack, ac.signal) : b.cover(reqTrack, ac.signal));
      const fetchMed = () => (b.coverMedium ? b.coverMedium(reqTrack, ac.signal) : Promise.resolve(null));
      const fetchHigh = () => (b.coverHigh ? b.coverHigh(reqTrack, ac.signal) : b.cover(reqTrack, ac.signal));

      const startNetwork = (hasLocalLow: boolean, hasLocalMed: boolean) => {
        if (!alive) return;
        if (localOnly) {
          clearTimeout(late);
          if (!hasLocalLow && !hasLocalMed) phase = "none";
          return;
        }
        let lowDone = hasLocalLow;
        let medDone = !wantMed || hasLocalMed;
        let highDone = !wantHigh;
        let anyFound = hasLocalLow || hasLocalMed;
        const finishCheck = () => {
          if (!alive || !lowDone || !medDone || !highDone || anyFound) return;
          clearTimeout(late);
          phase = "none";
          if (!retry) again = setTimeout(() => { if (alive) ask(true); }, 16_000);
        };

        if (!hasLocalLow) {
          void fetchLow().then((u) => {
            if (!alive) return;
            lowDone = true;
            if (u) {
              anyFound = true;
              if (phase === "none") { phase = "loading"; timedOut = true; }
              lowUrl = u;
              rememberIn(knownLow, sig, u);
            }
            finishCheck();
          }).catch(() => {
            lowDone = true;
            finishCheck();
          });
        }

        if (wantMed && !hasLocalMed) {
          void fetchMed().then((u) => {
            if (!alive) return;
            medDone = true;
            if (u && !highUrl) {
              anyFound = true;
              if (u === lowUrl) {
                medUrl = u;
                rememberIn(knownMed, sig, u);
              } else {
                promote("med", u, () => {
                  if (!lowUrl && !medUrl && !highUrl) {
                    anyFound = false;
                    finishCheck();
                  }
                });
              }
            }
            finishCheck();
          }).catch(() => {
            medDone = true;
            finishCheck();
          });
        }

        if (wantHigh) {
          void fetchHigh().then((u) => {
            if (!alive) return;
            highDone = true;
            if (u) {
              anyFound = true;
              if (u === lowUrl || u === medUrl) {
                highUrl = u;
                rememberIn(knownHigh, sig, u);
              } else {
                promote("high", u, () => {
                  if (!lowUrl && !medUrl && !highUrl) {
                    anyFound = false;
                    finishCheck();
                  }
                });
              }
            }
            finishCheck();
          }).catch(() => {
            highDone = true;
            finishCheck();
          });
        }
      };

      // Check local cache synchronously/without network first (Tauri/Android).
      if (b.coverLocalPair && !useStripped && !seenLow && !seenMed && !seenHigh) {
        void b.coverLocalPair(reqTrack).then((pair) => {
          if (!alive) return;
          if (pair.high) {
            highUrl = pair.high;
            rememberIn(knownHigh, sig, pair.high);
            if (pair.medium) { medUrl = pair.medium; rememberIn(knownMed, sig, pair.medium); }
            if (pair.low) { lowUrl = pair.low; rememberIn(knownLow, sig, pair.low); }
            return;
          }
          if (!ds && pair.medium) {
            medUrl = pair.medium;
            rememberIn(knownMed, sig, pair.medium);
            if (pair.low) { lowUrl = pair.low; rememberIn(knownLow, sig, pair.low); }
            if (!wantHigh) return;
            startNetwork(true, true);
            return;
          }
          if (pair.low) {
            lowUrl = pair.low;
            rememberIn(knownLow, sig, pair.low);
            if (!wantMed && !wantHigh) return;
            startNetwork(true, false);
            return;
          }
          startNetwork(false, false);
        }).catch(() => startNetwork(false, false));
      } else {
        startNetwork(Boolean(seenLow || lowUrl), Boolean(seenMed || medUrl));
      }
    };

    ask(false);
    return () => {
      alive = false;
      ac.abort();
      clearTimeout(late);
      clearTimeout(again);
      clearTimeout(veilTimer);
      if (medImg) { medImg.onload = null; medImg.onerror = null; medImg.src = ""; medImg = null; }
      if (highImg) { highImg.onload = null; highImg.onerror = null; highImg.src = ""; highImg = null; }
    };
  });

  function b0Medium() {
    return Boolean(backend().coverMedium);
  }

  // A sharper tier replaces the shown one: the old picture stays below while
  // the new one fades in out of a blur, so the cover sharpens instead of jumping.
  let under = $state<string | null>(null);
  let swap = $state(0);
  let prevSrc: string | null = null;
  let prevKey = "";
  let underTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const src = renderSrc;
    const k = key;
    untrack(() => {
      // The same crossfade works for an upgrade and a cached track change.
      // Skip the extra image and blur when covers arrive mid-scroll.
      if (src && prevSrc && src !== prevSrc && (k !== prevKey || !unveiling)
        && displayPhase === "ready" && !fx.still && !fx.reduce && !scrolledLately()) {
        under = prevSrc;
        swap++;
        clearTimeout(underTimer);
        underTimer = setTimeout(() => { under = null; }, 520);
      } else if (!src || k !== prevKey) {
        clearTimeout(underTimer);
        under = null;
      }
      prevSrc = src;
      prevKey = k;
    });
  });
  $effect(() => () => clearTimeout(underTimer));

  let veilTimer: ReturnType<typeof setTimeout> | undefined;
  function onImgLoad() {
    // A cached image can finish after a page or a look has removed its card.
    if (!box?.isConnected) return;
    markPainted(untrack(() => displayUrl));
    // A known cover or an in-place low->high upgrade was already visible: no shimmer, no fade.
    if (phase === "ready") return;
    phase = "ready";
    timedOut = false;
    clearTimeout(veilTimer);
    if (showLoader && !fx.reduce && !scrolledLately()) {
      unveiling = true;
      veilTimer = setTimeout(() => { unveiling = false; }, 480);
    } else {
      unveiling = false;
    }
  }
  function onImgError() {
    if (!box?.isConnected) return;
    const sig = untrack(() => loadSig);
    const failed = displayUrl;
    errSig = sig;
    // A cached file can disappear. Keep any other usable tier, even
    // when several tiers pointed at the same local file.
    if (failed) {
      if (failed === lowUrl) { knownLow.delete(sig); lowUrl = null; }
      if (failed === medUrl) { knownMed.delete(sig); medUrl = null; }
      if (failed === highUrl) { knownHigh.delete(sig); highUrl = null; }
      if (pick(lowUrl, medUrl, highUrl)) return;
    }
    knownLow.delete(sig);
    knownMed.delete(sig);
    knownHigh.delete(sig);
    lowUrl = null;
    medUrl = null;
    highUrl = null;
    timedOut = false;
    unveiling = false;
    // If the track carried a stale/broken cover_url, retry once without it so the
    // server/core searches a fresh working cover instead of showing a blank icon.
    if (track?.cover_url && stripCoverForSig !== sig) {
      stripCoverForSig = sig;
      phase = "loading";
      return;
    }
    phase = "none";
  }
  const phIconSize = $derived(Math.min(64, Math.max(14, size * 0.36)));
  function paintPh(cv: HTMLCanvasElement, k: { s: number; seed: string; isz: number }) {
    drawTileField(cv, k.s, "track", 0, 0, k.seed, k.isz);
    return { update: (n: typeof k) => drawTileField(cv, n.s, "track", 0, 0, n.seed, n.isz) };
  }
</script>

<div class="cv" bind:this={box} data-artwork={r >= size / 2 ? "round" : "cover"}
  style:width="{size}px" style:height="{size}px" style:--cv-corner={round ? `${r}px` : cornerPx(r)}
  style:border-radius="calc(var(--cv-corner) * var(--cv-extent, 1))" style:--cv-blur="{Math.round(Math.min(14, Math.max(3, size * 0.08)))}px">
  {#if near && (showLoader || showUnveil)}
    <Skeleton w={size} h={size} radius={r} id={key} />
  {:else if near && (displayPhase === "none" || (displayPhase === "loading" && timedOut))}
    <div class="ph">
      {#if size >= 28}<canvas use:paintPh={{ s: size, seed: key || track?.title || "track", isz: phIconSize }} aria-hidden="true"></canvas>{/if}
      <span class="ic"><Icon name="music-2" size={phIconSize} color="var(--faint)" /></span>
    </div>
  {/if}
  {#if under && renderSrc && displayPhase === "ready"}
    <img src={under} alt="" draggable="false" decoding="sync" />
  {/if}
  {#if renderSrc && displayPhase !== "none"}
    {#key swap}
      <img src={renderSrc} alt="" draggable="false" decoding={knownUrl && !ahead ? "sync" : "async"} class:hidden={displayPhase !== "ready"} class:reveal={displayPhase === "ready" && !fx.reduce && showUnveil} class:flat={fx.still} class:sharpen={swap > 0 && under !== null} onload={onImgLoad} onerror={onImgError} />
    {/key}
  {/if}
</div>

<style>
  .cv { position: relative; flex: none; overflow: hidden; background: var(--card); }
  img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  img.hidden { opacity: 0; }
  /* Loaded: comes out of a blur instead of popping in. */
  img.reveal { animation: cv-in .46s cubic-bezier(.22, 1, .36, 1) both; }
  @keyframes cv-in {
    from { opacity: 0; filter: blur(var(--cv-blur)); transform: scale(1.06); }
    60% { opacity: 1; }
    to { opacity: 1; filter: blur(0); transform: none; }
  }
  /* Performance mode: a plain fade, no blur or zoom (cheap to draw). */
  img.reveal.flat { animation: cv-fade .3s ease-out both; }
  @keyframes cv-fade { from { opacity: 0; } to { opacity: 1; } }
  /* Sharper tier over the old one: a short un-blur, no jump. */
  img.sharpen { animation: cv-sharpen .5s cubic-bezier(.22, 1, .36, 1) both; }
  @keyframes cv-sharpen {
    from { opacity: 0; filter: blur(calc(var(--cv-blur) * .6)); }
    to { opacity: 1; filter: blur(0); }
  }
  .ph { position: relative; width: 100%; height: 100%; display: grid; place-items: center; }
  .ph canvas { position: absolute; inset: 0; width: 100%; height: 100%; }
  .ph .ic { position: relative; display: grid; place-items: center; }
</style>

<script lang="ts" module>
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { trackKey, type Track } from "../api/types";
  // Shared observer so offscreen covers do not decode until near the viewport,
  // and scrolled-far-away thumbnails unload cleanly to bound memory.
  const callbacks = new WeakMap<Element, (visible: boolean) => void>();
  let observer: IntersectionObserver | null = null;
  /**
   * Low- and high-resolution covers already shown once (kept separately so a
   * low preview or Data Saver fetch never prevents upgrading to high quality).
   */
  const knownLow = new Map<string, string>();
  const knownHigh = new Map<string, string>();
  function rememberIn(map: Map<string, string>, sig: string, url: string) {
    map.delete(sig);
    map.set(sig, url);
    if (map.size > 1500) map.delete(map.keys().next().value!);
  }
  const sigOf = (t: Track) => `${trackKey(t)}|${t.source}|${t.id}|${t.cover_url ?? ""}`;
  const warming = new Set<string>();
  /**
   * Fetches and decodes these songs' covers ahead of time (e.g. the next
   * songs of the queue), so a sheet that shows them later has them at once.
   * Skipped when Data Saver is enabled.
   */
  export function warmCovers(tracks: Track[]) {
    if (app.config?.storage?.data_saver) return;
    const b = backend();
    for (const t of tracks) {
      const sig = sigOf(t);
      if (knownHigh.has(sig) || warming.has(sig)) continue;
      warming.add(sig);
      const ask = b.coverHigh ? b.coverHigh(t) : b.cover(t);
      void ask.then((u) => {
        if (!u) return;
        const im = new Image();
        im.decoding = "async";
        im.src = u;
        return im.decode().then(() => rememberIn(knownHigh, sig, u), () => {});
      }).catch(() => {}).finally(() => warming.delete(sig));
    }
  }
  function observeVisibility(el: Element, cb: (visible: boolean) => void): () => void {
    if (typeof IntersectionObserver === "undefined") {
      cb(true);
      return () => {};
    }
    if (!observer) {
      observer = new IntersectionObserver(
        (entries) => {
          for (const e of entries) {
            callbacks.get(e.target)?.(e.isIntersecting);
          }
        },
        { rootMargin: "120px 160px" },
      );
    }
    callbacks.set(el, cb);
    observer.observe(el);
    return () => {
      callbacks.delete(el);
      observer?.unobserve(el);
    };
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
  let { track, size = 40, radius = 6, round = false }: { track: Track | null | undefined; size?: number; radius?: number; round?: boolean } = $props();
  const r = $derived(round ? size / 2 : radius);
  const key = $derived(track ? trackKey(track) : "");
  const loadSig = $derived(track ? sigOf(track) : "");
  const dataSaver = $derived(Boolean(app.config?.storage?.data_saver));
  let errSig = $state("");

  const knownHighUrl = $derived(!dataSaver && loadSig && loadSig !== errSig ? (knownHigh.get(loadSig) ?? null) : null);
  const knownLowUrl = $derived(loadSig && loadSig !== errSig ? (knownLow.get(loadSig) ?? null) : null);
  const knownUrl = $derived(knownHighUrl ?? knownLowUrl);

  let lowUrl = $state<string | null>(untrack(() => knownLowUrl));
  let highUrl = $state<string | null>(untrack(() => knownHighUrl));
  let phase = $state<"loading" | "ready" | "none">(untrack(() => (knownUrl ? "ready" : "loading")));
  let unveiling = $state(false);
  let loadedKey = $state(untrack(() => (knownUrl ? key : "")));
  let box: HTMLDivElement | undefined = $state();
  let near = $state(untrack(() => !!knownUrl));

  const displayUrl = $derived.by(() => {
    if (!track) return null;
    if (dataSaver) {
      return knownLowUrl ?? (key === loadedKey ? lowUrl : null);
    }
    if (knownHighUrl) return knownHighUrl;
    if (key === loadedKey && highUrl) return highUrl;
    return knownLowUrl ?? (key === loadedKey ? lowUrl : null);
  });
  const displayPhase = $derived<"loading" | "ready" | "none">(
    !track ? "none"
    : knownUrl ? "ready"
    : key === loadedKey ? phase
    : "loading"
  );
  const showUnveil = $derived(!knownUrl && unveiling);

  let timedOut = $state(false);
  $effect(() => {
    if (!track) { near = false; return; }
    if (size >= 180) { near = true; return; }
    if (!box) return;
    return observeVisibility(box, (visible) => {
      near = visible;
      if (!visible) {
        loadedKey = "";
        lowUrl = null;
        highUrl = null;
        phase = "loading";
        timedOut = false;
        unveiling = false;
      }
    });
  });

  $effect(() => {
    void loadSig;
    const ds = dataSaver;
    // Back online: a cover that could not load offline is asked again.
    void netDown();
    const t = untrack(() => track);
    const k = key;
    if (!t) {
      loadedKey = "";
      lowUrl = null;
      highUrl = null;
      phase = "none";
      timedOut = false;
      unveiling = false;
      return;
    }
    if (!near) return;
    const sig = untrack(() => loadSig);
    const seenHigh = !ds ? knownHigh.get(sig) ?? null : null;
    const seenLow = knownLow.get(sig) ?? null;

    const sameTrack = k === loadedKey;
    if (!sameTrack) {
      loadedKey = k;
      lowUrl = seenLow;
      highUrl = seenHigh;
      phase = (seenHigh || seenLow) ? "ready" : "loading";
      timedOut = false;
      unveiling = false;
    } else if (ds) {
      highUrl = null;
      if (seenLow && !lowUrl) lowUrl = seenLow;
    } else {
      if (seenHigh && !highUrl) highUrl = seenHigh;
      if (seenLow && !lowUrl) lowUrl = seenLow;
    }

    // Already have what we need for the current mode!
    if (ds && (seenLow || (sameTrack && untrack(() => lowUrl !== null)))) {
      phase = "ready";
      return;
    }
    if (!ds && (seenHigh || (sameTrack && untrack(() => highUrl !== null)))) {
      phase = "ready";
      return;
    }

    let alive = true;
    const ac = new AbortController();
    const late = setTimeout(() => { if (alive && phase === "loading") timedOut = true; }, 7000);
    let again: ReturnType<typeof setTimeout> | undefined;
    let highImg: HTMLImageElement | null = null;
    const b = backend();

    const promoteHigh = (u: string) => {
      if (!alive || ds) return;
      if (typeof Image === "undefined") {
        highUrl = u;
        rememberIn(knownHigh, sig, u);
        if (phase !== "ready") phase = "ready";
        return;
      }
      const im = new Image();
      highImg = im;
      im.decoding = "async";
      const commit = () => {
        if (!alive) return;
        highUrl = u;
        rememberIn(knownHigh, sig, u);
        if (phase === "none") { phase = "loading"; timedOut = true; }
      };
      im.onload = () => {
        if (typeof im.decode === "function") im.decode().then(commit, commit);
        else commit();
      };
      im.onerror = () => {
        // Keep low preview visible if high fails to decode.
      };
      im.src = u;
    };

    const ask = (retry: boolean) => {
      const fetchLow = () => (b.coverLow ? b.coverLow(t, ac.signal) : b.cover(t, ac.signal));
      const fetchHigh = () => (b.coverHigh ? b.coverHigh(t, ac.signal) : b.cover(t, ac.signal));

      const startNetwork = (hasLocalLow: boolean) => {
        if (!alive) return;
        let lowDone = hasLocalLow;
        let highDone = ds;
        let anyFound = hasLocalLow;
        const finishCheck = () => {
          if (!alive || !lowDone || !highDone || anyFound) return;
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

        if (!ds) {
          void fetchHigh().then((u) => {
            if (!alive) return;
            highDone = true;
            if (u) {
              anyFound = true;
              if (u === lowUrl) {
                highUrl = u;
                rememberIn(knownHigh, sig, u);
              } else {
                promoteHigh(u);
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
      if (b.coverLocalPair && !seenLow && !seenHigh) {
        void b.coverLocalPair(t).then((pair) => {
          if (!alive) return;
          if (!ds && pair.high) {
            highUrl = pair.high;
            rememberIn(knownHigh, sig, pair.high);
            if (pair.low) { lowUrl = pair.low; rememberIn(knownLow, sig, pair.low); }
            return;
          }
          if (pair.low) {
            lowUrl = pair.low;
            rememberIn(knownLow, sig, pair.low);
            if (ds) return;
            startNetwork(true);
            return;
          }
          startNetwork(false);
        }).catch(() => startNetwork(false));
      } else {
        startNetwork(Boolean(seenLow || lowUrl));
      }
    };

    ask(false);
    return () => {
      alive = false;
      ac.abort();
      clearTimeout(late);
      clearTimeout(again);
      clearTimeout(veilTimer);
      if (highImg) { highImg.onload = null; highImg.onerror = null; highImg.src = ""; highImg = null; }
    };
  });

  let veilTimer: ReturnType<typeof setTimeout> | undefined;
  function onImgLoad() {
    // A known cover or an in-place low->high upgrade was already visible: no shimmer, no fade.
    if (phase === "ready") return;
    phase = "ready";
    timedOut = false;
    clearTimeout(veilTimer);
    if (!fx.still && !fx.reduce) {
      unveiling = true;
      veilTimer = setTimeout(() => { unveiling = false; }, 300);
    } else {
      unveiling = false;
    }
  }
  function onImgError() {
    const sig = untrack(() => loadSig);
    if (displayUrl && displayUrl === highUrl && lowUrl && lowUrl !== highUrl) {
      knownHigh.delete(sig);
      highUrl = null;
      return;
    }
    knownLow.delete(sig);
    knownHigh.delete(sig);
    errSig = sig;
    lowUrl = null;
    highUrl = null;
    phase = "none";
    timedOut = false;
    unveiling = false;
  }
</script>

<div class="cv" bind:this={box} style:width="{size}px" style:height="{size}px" style:border-radius={round ? `${r}px` : cornerPx(r)}>
  {#if (displayPhase === "loading" && !timedOut) || showUnveil}
    <Skeleton w={size} h={size} radius={r} id={key} />
  {:else if displayPhase === "none" || (displayPhase === "loading" && timedOut)}
    <div class="ph"><Icon name="music-2" size={Math.min(64, Math.max(14, size * 0.36))} color="var(--faint)" /></div>
  {/if}
  {#if displayUrl && displayPhase !== "none"}
    <img src={displayUrl} alt="" draggable="false" decoding={knownUrl ? "sync" : "async"} class:hidden={displayPhase !== "ready"} class:reveal={displayPhase === "ready" && !fx.still && !fx.reduce && showUnveil} onload={onImgLoad} onerror={onImgError} />
  {/if}
</div>

<style>
  .cv { position: relative; flex: none; overflow: hidden; background: var(--card); }
  img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  img.hidden { opacity: 0; }
  img.reveal { animation: cv-in .26s cubic-bezier(.22, 1, .36, 1) both; }
  @keyframes cv-in { from { opacity: 0; } to { opacity: 1; } }
  .ph { width: 100%; height: 100%; display: grid; place-items: center; }
</style>

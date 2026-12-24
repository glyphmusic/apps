<script lang="ts">
  // Keep the layout box while offscreen. Only decode tiers the visible
  // portrait can use, with larger files as fallback for missing previews.
  import { artworkTier, observeArtwork } from "./artwork";
  import { app } from "../state.svelte";
  import { untrack } from "svelte";
  import { fx } from "../ui.svelte";

  let {
    low = null,
    medium = null,
    high = null,
    dataSaver = false,
    class: className = "",
    style = "",
    alt = "",
    draggable = false,
    onerror,
  }: {
    low?: string | null;
    medium?: string | null;
    high?: string | null;
    dataSaver?: boolean;
    class?: string;
    style?: string;
    alt?: string;
    draggable?: boolean;
    onerror?: (failedUrl: string) => void;
  } = $props();

  let el: HTMLImageElement | undefined = $state();
  let width = $state(0);
  let near = $state(false);
  let ahead = $state(false);
  $effect(() => {
    if (el) return observeArtwork(el, (visible, onScreen) => { ahead = !onScreen; near = visible; }, () => seen);
  });
  let readyMedium = $state<string | null>(null);
  let readyHigh = $state<string | null>(null);
  let failedLow = $state<string | null>(null);
  let failedMedium = $state<string | null>(null);

  const tier = $derived(artworkTier(width));
  const preview = $derived(near && low !== failedLow ? low : null);
  const targetMedium = $derived.by(() => {
    if (!near || dataSaver || (tier === "low" && preview)) return null;
    return medium !== preview && medium !== failedLow && medium !== failedMedium ? medium : null;
  });
  const targetHigh = $derived.by(() => {
    if (!near || dataSaver || high === failedLow || high === failedMedium) return null;
    if (tier !== "high" && (targetMedium || (tier === "low" && preview))) return null;
    return high !== preview && high !== targetMedium ? high : null;
  });

  $effect(() => {
    const m = targetMedium;
    const h = targetHigh;
    if (!m || (h && (readyHigh === h || app.isImageWarm(h)))) {
      if (!m) readyMedium = null;
      return;
    }
    if (app.isImageWarm(m)) {
      readyMedium = m;
      return;
    }
    if (readyMedium !== m) readyMedium = null;
    if (typeof Image === "undefined") {
      readyMedium = m;
      return;
    }
    let alive = true;
    const im = new Image();
    im.decoding = "async";
    const promote = () => {
      if (!alive) return;
      app.markImageWarm(m);
      readyMedium = m;
    };
    im.onload = () => {
      if (typeof im.decode === "function") im.decode().then(promote, promote);
      else promote();
    };
    im.onerror = () => {
      if (alive) {
        failedMedium = m;
        if (!preview && !high) onerror?.(m);
      }
    };
    im.src = m;
    return () => {
      alive = false;
      im.onload = null;
      im.onerror = null;
      im.src = "";
    };
  });

  $effect(() => {
    const h = targetHigh;
    if (!h) {
      readyHigh = null;
      return;
    }
    if (app.isImageWarm(h)) {
      readyHigh = h;
      return;
    }
    if (readyHigh !== h) readyHigh = null;
    if (typeof Image === "undefined") {
      readyHigh = h;
      return;
    }
    let alive = true;
    const im = new Image();
    im.decoding = "async";
    const promote = () => {
      if (!alive) return;
      app.markImageWarm(h);
      readyHigh = h;
    };
    im.onload = () => {
      if (typeof im.decode === "function") im.decode().then(promote, promote);
      else promote();
    };
    im.onerror = () => {
      if (alive && !preview && !targetMedium) onerror?.(h);
    };
    im.src = h;
    return () => {
      alive = false;
      im.onload = null;
      im.onerror = null;
      im.src = "";
    };
  });

  const activeSrc = $derived.by(() => {
    if (!near) return null;
    if (targetHigh && (readyHigh === targetHigh || app.isImageWarm(targetHigh))) return targetHigh;
    if (targetMedium && (readyMedium === targetMedium || app.isImageWarm(targetMedium))) return targetMedium;
    return preview ?? targetMedium ?? targetHigh;
  });

  // First picture fades in. Sharper tiers replace it in place.
  let seen = $state(false);
  let look = $state<"" | "in" | "sharpen">("");
  let lastSrc: string | null = null;
  const still = $derived(fx.still || fx.reduce);
  $effect(() => {
    const src = activeSrc;
    untrack(() => {
      // A sharper tier is decoded ahead (warm): un-blur in place. A picture
      // not loaded yet is another one: hide it and fade it in once it loads.
      if (!src || !lastSrc) {
        seen = !!src && app.isImageWarm(src);
        look = "";
      } else if (src !== lastSrc && seen) {
        if (app.isImageWarm(src)) { if (!still) look = "sharpen"; }
        else { seen = false; look = ""; }
      }
      lastSrc = src;
    });
  });
  $effect(() => {
    // Loaded before the handler was attached (cache): show it.
    if (activeSrc && el && el.complete && el.naturalWidth > 0 && !seen) {
      seen = true;
      if (!fx.reduce) look = "in";
    }
  });

  function handleLoad(event: Event) {
    if (!(event.currentTarget as HTMLImageElement).isConnected) return;
    if (activeSrc) app.markImageWarm(activeSrc);
    if (!seen) {
      seen = true;
      if (!fx.reduce) look = "in";
    }
  }

  function handleError(event: Event) {
    if (!(event.currentTarget as HTMLImageElement).isConnected) return;
    if (!activeSrc) return;
    const failed = activeSrc;
    if (failed === low && !dataSaver) {
      failedLow = low;
      if (targetMedium || targetHigh) return;
    }
    if (failed === targetMedium && !dataSaver) {
      failedMedium = targetMedium;
      if (targetHigh) return;
    }
    onerror?.(failed);
  }
</script>

{#if low || medium || high}
  <img
    bind:this={el}
    bind:clientWidth={width}
    class="{className} pi"
    class:pi-wait={!seen && !fx.reduce}
    class:pi-in={look === "in"}
    class:pi-flat={look === "in" && fx.still}
    class:pi-sharpen={look === "sharpen"}
    onanimationend={() => (look = "")}
    {style}
    src={activeSrc ?? undefined}
    {alt}
    {draggable}
    decoding={app.isImageWarm(activeSrc) && !ahead ? "sync" : "async"}
    onload={handleLoad}
    onerror={handleError}
  />
{/if}

<style>
  .pi-wait { opacity: 0; }
  .pi-in { animation: pi-in .46s cubic-bezier(.22, 1, .36, 1) both; }
  /* Performance mode: a plain fade, no blur. */
  .pi-in.pi-flat { animation: pi-flat .3s ease-out both; }
  @keyframes pi-flat { from { opacity: 0; } to { opacity: 1; } }
  .pi-sharpen { animation: pi-sharpen .45s cubic-bezier(.22, 1, .36, 1) both; }
  @keyframes pi-in {
    from { opacity: 0; filter: blur(12px); }
    60% { opacity: 1; }
    to { opacity: 1; filter: blur(0); }
  }
  @keyframes pi-sharpen { from { filter: blur(5px); } to { filter: blur(0); } }
</style>

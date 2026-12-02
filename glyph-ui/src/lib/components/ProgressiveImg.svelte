<script lang="ts">
  // Progressive 3-tier image (low -> medium -> high): paints `low` immediately
  // so the user never waits on a blank frame, sharpens to `medium`, and swaps
  // cleanly to `high` with zero flicker once decoded. Under Data Saver
  // (`dataSaver = true`), `medium` and `high` are never requested.
  import { app } from "../state.svelte";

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

  const targetHigh = $derived(!dataSaver && high && high !== low ? high : null);
  const targetMedium = $derived(!dataSaver && medium && medium !== low && medium !== targetHigh ? medium : null);
  let readyMedium = $state<string | null>(null);
  let readyHigh = $state<string | null>(null);
  let failedLow = $state<string | null>(null);
  let failedMedium = $state<string | null>(null);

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
        if (!low && !h) onerror?.(m);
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
      if (alive && !low && !targetMedium) onerror?.(h);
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
    if (!dataSaver) {
      if (targetHigh && (readyHigh === targetHigh || app.isImageWarm(targetHigh))) return targetHigh;
      if (targetMedium && targetMedium !== failedMedium && (readyMedium === targetMedium || app.isImageWarm(targetMedium))) return targetMedium;
      if (low && low !== failedLow) return low;
      if (targetMedium && targetMedium !== failedMedium) return targetMedium;
      return high ?? medium ?? low;
    }
    return low ?? medium ?? high;
  });

  function handleLoad() {
    if (activeSrc) app.markImageWarm(activeSrc);
  }

  function handleError() {
    if (!activeSrc) return;
    if (activeSrc === low && !dataSaver) {
      failedLow = low;
      if (targetMedium || high) return;
    }
    if (activeSrc === targetMedium && !dataSaver) {
      failedMedium = targetMedium;
      if (high) return;
    }
    onerror?.(activeSrc);
  }
</script>

{#if activeSrc}
  <img
    class={className}
    {style}
    src={activeSrc}
    {alt}
    {draggable}
    decoding={app.isImageWarm(activeSrc) ? "sync" : "async"}
    onload={handleLoad}
    onerror={handleError}
  />
{/if}

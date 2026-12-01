<script lang="ts">
  // Progressive dual-quality image: paints `low` immediately so the user never
  // waits on a blank frame, then decodes `high` in the background and swaps
  // cleanly with zero flicker once ready. Under Data Saver (`dataSaver = true`),
  // `high` is never requested and only `low` is rendered.
  import { app } from "../state.svelte";

  let {
    low = null,
    high = null,
    dataSaver = false,
    class: className = "",
    style = "",
    alt = "",
    draggable = false,
    onerror,
  }: {
    low?: string | null;
    high?: string | null;
    dataSaver?: boolean;
    class?: string;
    style?: string;
    alt?: string;
    draggable?: boolean;
    onerror?: (failedUrl: string) => void;
  } = $props();

  const targetHigh = $derived(!dataSaver && high && high !== low ? high : null);
  let readyHigh = $state<string | null>(null);
  let lowFailed = $state<string | null>(null);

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
      if (alive && !low) onerror?.(h);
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
      if (low && low !== lowFailed) return low;
      return high ?? low;
    }
    return low ?? high;
  });

  function handleLoad() {
    if (activeSrc) app.markImageWarm(activeSrc);
  }

  function handleError() {
    if (!activeSrc) return;
    if (activeSrc === low && !dataSaver && high && high !== low) {
      lowFailed = low;
      return;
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

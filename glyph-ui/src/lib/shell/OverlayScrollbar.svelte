<script lang="ts">
  // Overlay vertical scrollbar / scrollframe rendered on top of the page frame
  // so hero gradients, banners and full-bleed rows extend seamlessly behind it.
  // Supports a subtle playlist rail (`framed`), touch-friendly compact mode,
  // and an optional accent marker showing where the playing song sits.
  import { tip } from "../ui.svelte";

  let {
    el,
    top = 16,
    bottom = 12,
    framed = false,
    compact = false,
    marker = null,
    markerLabel,
    onmarkerclick,
  }: {
    el: HTMLElement | undefined;
    top?: number | string;
    bottom?: number | string;
    framed?: boolean;
    compact?: boolean;
    marker?: number | null;
    markerLabel?: string;
    onmarkerclick?: () => void;
  } = $props();

  let trackEl: HTMLDivElement | undefined = $state();
  let canScroll = $state(false);
  let thumbH = $state(0);
  let thumbTop = $state(0);
  let trackH = $state(0);
  let dragging = $state(false);
  let scrolling = $state(false);
  let hover = $state(false);

  let raf = 0;
  let scrollIdleTimer = 0;
  let maxScroll = 0;
  let maxThumbTop = 0;

  const topCss = $derived(typeof top === "number" ? `${top}px` : top);
  const bottomCss = $derived(typeof bottom === "number" ? `${bottom}px` : bottom);
  const markerY = $derived.by(() => {
    if (marker == null || !canScroll || trackH <= 0) return null;
    const clamped = Math.min(1, Math.max(0, marker));
    return Math.round(clamped * Math.max(0, trackH - 8)) + 4;
  });

  function sync() {
    raf = 0;
    if (!el || !trackEl) {
      canScroll = false;
      return;
    }
    const ch = el.clientHeight;
    const sh = el.scrollHeight;
    const st = el.scrollTop;
    const th = trackEl.clientHeight;
    trackH = th;
    maxScroll = Math.max(0, sh - ch);
    if (ch <= 0 || th <= 0 || maxScroll <= 1) {
      canScroll = false;
      thumbH = 0;
      thumbTop = 0;
      maxThumbTop = 0;
      return;
    }
    const h = Math.max(32, Math.min(th, Math.round((ch / sh) * th)));
    maxThumbTop = Math.max(0, th - h);
    thumbH = h;
    thumbTop = maxThumbTop > 0 ? Math.min(maxThumbTop, Math.max(0, (st / maxScroll) * maxThumbTop)) : 0;
    canScroll = true;
  }

  function schedule() {
    if (!raf) raf = requestAnimationFrame(sync);
  }

  function onScroll() {
    sync();
    scrolling = true;
    clearTimeout(scrollIdleTimer);
    scrollIdleTimer = window.setTimeout(() => {
      scrolling = false;
    }, 900);
  }

  $effect(() => {
    void [topCss, bottomCss];
    schedule();
  });

  $effect(() => {
    const target = el;
    const track = trackEl;
    if (!target || !track) {
      canScroll = false;
      return;
    }
    const ro = new ResizeObserver(schedule);
    const observeAll = () => {
      ro.disconnect();
      ro.observe(target);
      ro.observe(track);
      for (const child of target.children) ro.observe(child);
    };
    observeAll();

    const mo = new MutationObserver(() => {
      observeAll();
      schedule();
    });
    mo.observe(target, { childList: true });

    target.addEventListener("scroll", onScroll, { passive: true });
    sync();
    schedule();

    return () => {
      cancelAnimationFrame(raf);
      raf = 0;
      clearTimeout(scrollIdleTimer);
      scrolling = false;
      target.removeEventListener("scroll", onScroll);
      ro.disconnect();
      mo.disconnect();
    };
  });

  function beginDrag(e: PointerEvent, startScrollTop: number) {
    if (!el) return;
    const target = el;
    const startY = e.clientY;
    const pid = e.pointerId;
    const captureEl = trackEl;
    dragging = true;
    try { captureEl?.setPointerCapture(pid); } catch { /* ignore */ }
    const move = (ev: PointerEvent) => {
      if (maxThumbTop <= 0 || maxScroll <= 0) return;
      const dy = ev.clientY - startY;
      target.scrollTop = Math.min(maxScroll, Math.max(0, startScrollTop + (dy / maxThumbTop) * maxScroll));
    };
    const up = () => {
      dragging = false;
      try { captureEl?.releasePointerCapture(pid); } catch { /* ignore */ }
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", up);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", up);
  }

  function onThumbDown(e: PointerEvent) {
    if (e.button !== 0 || !el || !canScroll) return;
    e.preventDefault();
    e.stopPropagation();
    beginDrag(e, el.scrollTop);
  }

  function onTrackDown(e: PointerEvent) {
    if (e.button !== 0 || !el || !trackEl || !canScroll) return;
    e.preventDefault();
    e.stopPropagation();
    const rect = trackEl.getBoundingClientRect();
    const clickY = e.clientY - rect.top;
    const nextTop = Math.min(maxThumbTop, Math.max(0, clickY - thumbH / 2));
    const nextScroll = maxThumbTop > 0 ? (nextTop / maxThumbTop) * maxScroll : 0;
    el.scrollTop = nextScroll;
    sync();
    beginDrag(e, nextScroll);
  }

  function onMarkerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    onmarkerclick?.();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="osb"
  class:show={canScroll}
  class:framed
  class:compact
  class:active={hover || dragging}
  class:scrolling
  class:drag={dragging}
  style:top={topCss}
  style:bottom={bottomCss}
  bind:this={trackEl}
  onpointerenter={() => (hover = true)}
  onpointerleave={() => (hover = false)}
  onpointerdown={onTrackDown}
  aria-hidden="true"
  data-part="playlist-scrollframe"
>
  {#if framed}
    <div class="rail"></div>
  {/if}
  {#if markerY != null}
    <button
      type="button"
      class="marker"
      tabindex="-1"
      style:transform="translateY({markerY}px)"
      aria-label={markerLabel}
      use:tip={compact ? undefined : { label: markerLabel, side: "left" }}
      onpointerdown={onMarkerDown}
    ></button>
  {/if}
  <div
    class="thumb"
    style:height="{thumbH}px"
    style:transform="translateY({thumbTop}px)"
    onpointerdown={onThumbDown}
  ></div>
</div>

<style>
  .osb {
    position: absolute;
    right: 3px;
    width: 14px;
    z-index: 30;
    opacity: 0;
    pointer-events: none;
    touch-action: none;
    transition: opacity .22s ease-out;
  }
  .osb.compact {
    right: 1px;
    width: 18px;
    z-index: 4;
  }
  .osb.show {
    opacity: 1;
    pointer-events: auto;
  }
  /* Compact playlists keep the scrollframe unobtrusive while idle,
     then brighten cleanly when scrolling or dragging. */
  .osb.compact.show:not(.scrolling):not(.active):not(.drag) {
    opacity: .62;
  }

  .rail {
    position: absolute;
    top: 0;
    bottom: 0;
    right: 4px;
    width: 4px;
    border-radius: 99px;
    background: rgba(255, 255, 255, .055);
    transition: width .14s ease-out, background-color .16s ease-out;
    pointer-events: none;
  }
  .osb.compact .rail {
    right: 3px;
    width: 3px;
    background: rgba(255, 255, 255, .07);
  }
  .osb.active .rail,
  .osb.drag .rail {
    width: 6px;
    background: rgba(255, 255, 255, .10);
  }
  .osb.compact.drag .rail {
    width: 5px;
  }

  .thumb {
    position: absolute;
    top: 0;
    right: 4px;
    width: 4px;
    border-radius: 99px;
    background: rgba(255, 255, 255, .24);
    will-change: transform;
    transition: width .14s ease-out, background-color .14s ease-out;
  }
  .osb.compact .thumb {
    right: 3px;
    width: 3px;
    background: rgba(255, 255, 255, .32);
  }
  .osb.scrolling .thumb {
    background: rgba(255, 255, 255, .36);
  }
  .osb.compact.scrolling .thumb {
    background: rgba(255, 255, 255, .48);
  }
  .osb.active .thumb {
    width: 6px;
    background: rgba(255, 255, 255, .42);
  }
  .osb.drag .thumb {
    width: 6px;
    background: rgba(255, 255, 255, .56);
  }
  .osb.compact.drag .thumb {
    width: 5px;
    background: rgba(255, 255, 255, .64);
  }

  /* Subtle accent tick showing where the currently playing song sits on the rail. */
  .marker {
    position: absolute;
    top: -4px;
    right: 1px;
    z-index: 2;
    width: 10px;
    height: 10px;
    display: grid;
    place-items: center;
    cursor: pointer;
  }
  .marker::after {
    content: "";
    width: 6px;
    height: 4px;
    border-radius: 99px;
    background: var(--accent);
    opacity: .9;
    transition: transform .14s var(--ease), opacity .14s ease-out;
  }
  .osb.compact .marker {
    right: 0;
    width: 10px;
  }
  .osb.compact .marker::after {
    width: 5px;
    height: 4px;
  }
  .marker:hover::after {
    transform: scale(1.25);
    opacity: 1;
  }
</style>

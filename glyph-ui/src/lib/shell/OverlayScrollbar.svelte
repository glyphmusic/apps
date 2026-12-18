<script lang="ts">
  // Overlay vertical scrollbar / scrollframe rendered on top of the page frame
  // so hero gradients, banners and full-bleed rows extend seamlessly behind it.
  // Only the thumb is drawn (no rail). `compact` is the touch mode that widens
  // on press and lingers briefly after release.
  import { COMPACT_RELEASE_HOLD_MS, computeThumbHeight, SCROLL_IDLE_MS } from "./overlay-scrollbar";

  let {
    el,
    top = 16,
    bottom = 12,
    minScroll = 0,
    compact = false,
  }: {
    el: HTMLElement | undefined;
    top?: number | string;
    bottom?: number | string;
    minScroll?: number;
    compact?: boolean;
  } = $props();

  let trackEl: HTMLDivElement | undefined = $state();
  let canScroll = $state(false);
  let thumbH = $state(0);
  let thumbTop = $state(0);
  let dragging = $state(false);
  let held = $state(false);
  let scrolling = $state(false);
  let hover = $state(false);

  // Desktop: the thumb follows the scroll on the graphics card (a CSS scroll
  // timeline), so scrolling runs no code and changes nothing on the page each
  // frame. Before, moving the thumb from script made the browser rebuild the
  // page's layers on every frame. Falls back to script where unsupported.
  const uid = Math.random().toString(36).slice(2, 8);
  const tlName = `--osb-${uid}`;
  let cssDrive = $state(false);

  let raf = 0;
  let scrollIdleTimer = 0;
  let releaseHoldTimer = 0;
  let maxScroll = 0;
  let maxThumbTop = $state(0);

  const topCss = $derived(typeof top === "number" ? `${top}px` : top);
  const bottomCss = $derived(typeof bottom === "number" ? `${bottom}px` : bottom);

  function clearReleaseHold() {
    clearTimeout(releaseHoldTimer);
    releaseHoldTimer = 0;
    held = false;
  }

  function sync() {
    raf = 0;
    if (!el || !trackEl) {
      canScroll = false;
      clearReleaseHold();
      return;
    }
    const ch = el.clientHeight;
    const sh = el.scrollHeight;
    const st = el.scrollTop;
    const th = trackEl.clientHeight;
    const minS = Math.max(0, minScroll);
    maxScroll = Math.max(0, sh - ch);
    const range = Math.max(0, maxScroll - minS);
    const h = computeThumbHeight(ch, sh, th, compact, minS);
    if (h <= 0 || range <= 0) {
      canScroll = false;
      thumbH = 0;
      thumbTop = 0;
      maxThumbTop = 0;
      clearReleaseHold();
      return;
    }
    maxThumbTop = Math.max(0, th - h);
    thumbH = h;
    const progress = Math.min(1, Math.max(0, (st - minS) / range));
    thumbTop = maxThumbTop > 0 ? progress * maxThumbTop : 0;
    canScroll = true;
  }


  function schedule() {
    if (!raf) raf = requestAnimationFrame(sync);
  }

  function onScroll() {
    if (!cssDrive) sync();
    scrolling = true;
    clearTimeout(scrollIdleTimer);
    scrollIdleTimer = window.setTimeout(() => {
      scrolling = false;
    }, SCROLL_IDLE_MS);
  }

  $effect(() => {
    void [topCss, bottomCss, compact, minScroll];
    schedule();
  });

  $effect(() => {
    const target = el;
    const track = trackEl;
    if (!target || !track) {
      canScroll = false;
      clearReleaseHold();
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

    const parent = target.parentElement;
    const css = !compact && minScroll <= 0 && !!parent && parent === track.parentElement
      && typeof CSS !== "undefined" && CSS.supports("animation-timeline: scroll()");
    if (css && parent) {
      target.style.setProperty("scroll-timeline", `${tlName} block`);
      parent.style.setProperty("timeline-scope", tlName);
    }
    cssDrive = css;

    target.addEventListener("scroll", onScroll, { passive: true });
    sync();
    schedule();

    return () => {
      cancelAnimationFrame(raf);
      raf = 0;
      clearTimeout(scrollIdleTimer);
      scrolling = false;
      clearReleaseHold();
      target.removeEventListener("scroll", onScroll);
      if (css) {
        target.style.removeProperty("scroll-timeline");
        parent?.style.removeProperty("timeline-scope");
      }
      cssDrive = false;
      ro.disconnect();
      mo.disconnect();
    };
  });

  function beginDrag(e: PointerEvent, startScrollTop: number, captureEl: HTMLElement | undefined = trackEl) {
    if (!el) return;
    const target = el;
    const startY = e.clientY;
    const pid = e.pointerId;
    const minS = Math.max(0, minScroll);
    const startTop = Math.max(minS, startScrollTop);
    const range = Math.max(0, maxScroll - minS);
    clearReleaseHold();
    dragging = true;
    try { captureEl?.setPointerCapture(pid); } catch { /* ignore */ }
    const move = (ev: PointerEvent) => {
      if (maxThumbTop <= 0 || range <= 0) return;
      const dy = ev.clientY - startY;
      target.scrollTop = Math.min(maxScroll, Math.max(minS, startTop + (dy / maxThumbTop) * range));
    };
    const up = () => {
      dragging = false;
      if (compact) {
        held = true;
        clearTimeout(releaseHoldTimer);
        releaseHoldTimer = window.setTimeout(() => {
          held = false;
          releaseHoldTimer = 0;
        }, COMPACT_RELEASE_HOLD_MS);
      }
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
    beginDrag(e, el.scrollTop, e.currentTarget as HTMLElement);
  }

  function onTrackDown(e: PointerEvent) {
    if (compact || e.button !== 0 || !el || !trackEl || !canScroll) return;
    e.preventDefault();
    e.stopPropagation();
    const rect = trackEl.getBoundingClientRect();
    const clickY = e.clientY - rect.top;
    const nextTop = Math.min(maxThumbTop, Math.max(0, clickY - thumbH / 2));
    const nextScroll = maxThumbTop > 0 ? (nextTop / maxThumbTop) * maxScroll : 0;
    el.scrollTop = nextScroll;
    sync();
    beginDrag(e, nextScroll, trackEl);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="osb"
  class:show={canScroll}
  class:compact
  class:active={hover || dragging}
  class:scrolling
  class:drag={dragging}
  class:held
  style:top={topCss}
  style:bottom={bottomCss}
  bind:this={trackEl}
  onpointerenter={(e) => { if (e.pointerType !== "touch") hover = true; }}
  onpointerleave={(e) => { if (e.pointerType !== "touch") hover = false; }}
  onpointerdown={onTrackDown}
  aria-hidden="true"
  data-part="playlist-scrollframe"
>
  <div
    class="thumb-hit"
    class:tl={cssDrive}
    style:height="{thumbH}px"
    style:transform={cssDrive ? undefined : `translateY(${thumbTop}px)`}
    style:--osb-max="{maxThumbTop}px"
    style:animation-timeline={cssDrive ? tlName : undefined}
    onpointerdown={onThumbDown}
  >
    <div class="thumb"></div>
  </div>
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
    right: 0;
    width: 28px;
    z-index: 4;
  }
  .osb.show {
    opacity: 1;
    pointer-events: auto;
  }
  /* On mobile, only the small thumb bar itself catches pointers so taps and
     scrolls along the right edge never get hijacked by an invisible track. */
  .osb.compact.show {
    pointer-events: none;
  }
  .osb.compact.show:not(.scrolling):not(.active):not(.drag):not(.held) {
    opacity: .68;
  }

  .thumb-hit {
    position: absolute;
    top: 0;
    right: 0;
    width: 100%;
    will-change: transform;
  }
  .thumb-hit.tl { animation: osb-move linear both; }
  @keyframes osb-move { from { transform: translateY(0); } to { transform: translateY(var(--osb-max)); } }
  .osb.compact.show .thumb-hit {
    pointer-events: auto;
    touch-action: none;
  }
  /* Generous touch target around the slim mobile bar so grabbing it feels
     effortless while keeping the visual pill minimal. */
  .osb.compact .thumb-hit::before {
    content: "";
    position: absolute;
    top: -10px;
    bottom: -10px;
    left: -6px;
    right: 0;
  }

  .thumb {
    position: absolute;
    top: 0;
    bottom: 0;
    right: 4px;
    width: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, .24);
    transition: width .14s ease-out, right .14s ease-out, background-color .14s ease-out;
  }
  .osb.scrolling .thumb {
    background: rgba(255, 255, 255, .36);
  }
  .osb.active .thumb {
    width: 6px;
    background: rgba(255, 255, 255, .42);
  }
  .osb.drag .thumb {
    width: 6px;
    background: rgba(255, 255, 255, .56);
  }

  /* Compact (mobile) thumb: slim pill at rest, thickens when pressed/dragged
     and holds its wider grab width for ~1s after release. */
  .osb.compact .thumb {
    right: 4px;
    width: 3px;
    background: rgba(255, 255, 255, .32);
    transition: width .18s var(--ease), right .18s var(--ease), background-color .18s ease-out;
  }
  .osb.compact.scrolling .thumb {
    right: 3.5px;
    width: 4.5px;
    background: rgba(255, 255, 255, .48);
  }
  .osb.compact.active .thumb,
  .osb.compact.held .thumb {
    right: 3px;
    width: 8px;
    background: rgba(255, 255, 255, .58);
  }
  .osb.compact.drag .thumb {
    right: 3px;
    width: 8px;
    background: rgba(255, 255, 255, .78);
    transition: width .11s ease-out, right .11s ease-out, background-color .11s ease-out;
  }
</style>

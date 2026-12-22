<script lang="ts">
  // Reusable first-time contextual guide tooltip (coach mark) in Glyph's flat
  // Settings style with spotlight cutout, curved SVG pointer, clickable step
  // dots, Back/Next navigation, and smooth position tweening between steps.
  import { onMount, tick } from "svelte";
  import { app } from "../state.svelte";
  import { fade } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { t } from "../i18n.svelte";
  import { guideState } from "../guides.svelte";
  import { activity } from "../window-activity.svelte";
  import { setup } from "../settings/account-setup.svelte";

  export interface GuideStep {
    selector: string;
    titleKey: string;
    bodyKey: string;
    placement?: "bottom" | "top" | "right";
  }

  let {
    storageKey,
    steps,
    delay = 550,
    enabled = true,
    paused: parentPaused = false,
  }: {
    storageKey: string;
    steps: GuideStep[];
    delay?: number;
    enabled?: boolean;
    paused?: boolean;
  } = $props();

  // One thing at a time: the guide waits until notices and dialogs are closed.
  const paused = $derived(
    parentPaused || app.settingsOpen || app.identifyOpen || app.onboarding || app.splash ||
    app.uiRefreshOpen || !!app.autoPluginNotice || app.updatePromptOpen || app.changelogOpen ||
    app.feedbackOpen || app.tastePickerOpen || !!app.confirm || !!app.nameDialog || !!setup.active,
  );
  let step = $state<number | null>(null);
  let ready = $state(false);
  // Slide the card only when the step changes, not while following a scroll.
  let anim = $state(false);
  let animTimer = 0;
  let cardEl: HTMLDivElement | undefined = $state();
  let pos = $state<{ left: number; top: number; arrowOffset: number; placement: "bottom" | "top" | "right" }>({
    left: 20,
    top: 52,
    arrowOffset: 26,
    placement: "bottom",
  });
  let spot = $state<{ left: number; top: number; width: number; height: number; radius: number }>({
    left: 0,
    top: 0,
    width: 0,
    height: 0,
    radius: 10,
  });

  function done() {
    step = null;
    ready = false;
    try { localStorage.setItem(storageKey, "1"); } catch {}
  }

  function isValid(i: number): boolean {
    const s = steps[i];
    if (!s) return false;
    const el = document.querySelector<HTMLElement>(s.selector);
    if (!el) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }

  function findNextValid(from: number): number | null {
    for (let i = from; i < steps.length; i++) {
      if (isValid(i)) return i;
    }
    return null;
  }

  function findPrevValid(from: number): number | null {
    for (let i = from; i >= 0; i--) {
      if (isValid(i)) return i;
    }
    return null;
  }

  function measure(idx: number) {
    const s = steps[idx];
    if (!s) return;
    const el = document.querySelector<HTMLElement>(s.selector);
    if (!el) return;
    const r = el.getBoundingClientRect();
    const pad = 4;
    const cs = getComputedStyle(el);
    const br = parseFloat(cs.borderTopLeftRadius) || 10;
    // Keep the cutout on screen: a target that is partly scrolled away only
    // lights up its visible part.
    const sl = Math.max(2, r.left - pad), st = Math.max(2, r.top - pad);
    const sr = Math.min(window.innerWidth - 2, r.right + pad), sb = Math.min(window.innerHeight - 2, r.bottom + pad);
    spot = {
      left: sl,
      top: st,
      width: Math.max(0, sr - sl),
      height: Math.max(0, sb - st),
      radius: Math.min(18, br + 3),
    };
    const cardW = Math.min(308, window.innerWidth - 32);
    const cardH = cardEl?.offsetHeight || 168;

    if (s.placement === "right" && r.right + cardW + 28 < window.innerWidth) {
      const targetY = r.top + r.height / 2;
      const top = Math.min(window.innerHeight - cardH - 16, Math.max(16, targetY - cardH / 2));
      const arrowOffset = Math.min(cardH - 22, Math.max(18, targetY - top));
      pos = { left: r.right + 16, top, arrowOffset, placement: "right" };
      return;
    }

    const targetX = r.left + r.width / 2;
    const preferTop = s.placement === "top" || (s.placement !== "bottom" && r.bottom + cardH + 24 > window.innerHeight);
    const placement: "bottom" | "top" = preferTop ? "top" : "bottom";
    const left = Math.min(window.innerWidth - cardW - 16, Math.max(16, targetX - cardW / 2));
    const arrowOffset = Math.min(cardW - 22, Math.max(18, targetX - left));
    const top = placement === "top" ? Math.max(16, r.top - cardH - 16) : Math.min(window.innerHeight - cardH - 16, r.bottom + 14);
    pos = { left, top, arrowOffset, placement };
  }

  // Bring a target that sits off screen into view; the follow loop below
  // moves the card and cutout along while it scrolls.
  function reveal(idx: number) {
    const s = steps[idx];
    const el = s ? document.querySelector<HTMLElement>(s.selector) : null;
    if (!el) return;
    const r = el.getBoundingClientRect();
    if (r.top < 0 || r.bottom > window.innerHeight) {
      el.scrollIntoView({ block: r.height > window.innerHeight * 0.6 ? "start" : "center", inline: "nearest", behavior: "smooth" });
    }
  }

  function goTo(idx: number) {
    if (!isValid(idx)) return;
    anim = true;
    clearTimeout(animTimer);
    animTimer = window.setTimeout(() => { anim = false; }, 360);
    step = idx;
    reveal(idx);
    measure(idx);
    void tick().then(() => { if (step === idx) measure(idx); });
  }

  function next() {
    if (step === null) return;
    const nxt = findNextValid(step + 1);
    if (nxt !== null) goTo(nxt);
    else done();
  }

  function prev() {
    if (step === null) return;
    const prv = findPrevValid(step - 1);
    if (prv !== null) goTo(prv);
  }

  function startIfUnseen() {
    let seen = false;
    try { seen = localStorage.getItem(storageKey) === "1"; } catch {}
    if (seen || !enabled || step !== null) return;
    const first = findNextValid(0);
    if (first !== null) {
      step = first;
      reveal(first);
      measure(first);
      void tick().then(() => {
        if (step === first) {
          measure(first);
          requestAnimationFrame(() => { ready = true; });
        }
      });
    }
  }

  $effect(() => {
    // Schedule on first display, replay and resume.
    void guideState.epoch;
    if (paused || !enabled || step !== null) return;
    const id = window.setTimeout(startIfUnseen, delay);
    return () => clearTimeout(id);
  });

  onMount(() => {
    const onResize = () => { if (!paused && step !== null) measure(step); };
    const onKey = (e: KeyboardEvent) => {
      if (paused || step === null || app.featureGuide) return;
      if (e.key === "Escape") { e.stopPropagation(); done(); }
      else if (e.key === "ArrowRight") { e.stopPropagation(); next(); }
      else if (e.key === "ArrowLeft") { e.stopPropagation(); prev(); }
    };
    window.addEventListener("resize", onResize);
    window.addEventListener("keydown", onKey);
    return () => {
      clearTimeout(animTimer);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("keydown", onKey);
    };
  });

  // Follow the target every frame while a step shows: it can scroll, slide in
  // with a sheet or change size, and the card must stay on it.
  $effect(() => {
    if (paused || step === null || activity.hidden || !activity.focused) return;
    const s = step;
    let raf = 0;
    let last = "";
    const loop = () => {
      const sel = steps[s]?.selector;
      const el = sel ? document.querySelector<HTMLElement>(sel) : null;
      if (el) {
        const r = el.getBoundingClientRect();
        const key = `${Math.round(r.left)},${Math.round(r.top)},${Math.round(r.width)},${Math.round(r.height)},${window.innerWidth},${window.innerHeight},${cardEl?.offsetHeight ?? 0}`;
        if (key !== last) { last = key; measure(s); }
      }
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  });

  // Hang the card and cutout on <body>: inside the page a transformed or
  // clipped parent (and the sidebar on top of it) would cut the card off.
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy() { node.remove(); } };
  }

  const cur = $derived(step !== null && !paused ? steps[step] : null);
  const hasPrev = $derived(step !== null && findPrevValid(step - 1) !== null);
  const isLast = $derived(step !== null && findNextValid(step + 1) === null);
</script>

{#if cur && step !== null && !app.featureGuide}
  <div
    class="gd-spot"
    use:portal
    class:ready
    class:anim
    aria-hidden="true"
    style:left="{spot.left}px"
    style:top="{spot.top}px"
    style:width="{spot.width}px"
    style:height="{spot.height}px"
    style:border-radius="{spot.radius}px"
    transition:fade|global={{ duration: 150 }}
  ></div>
  <div
    class="gd ink-light"
    use:portal
    class:ready
    class:anim
    bind:this={cardEl}
    role="dialog"
    aria-live="polite"
    style:left="{pos.left}px"
    style:top="{pos.top}px"
    transition:fade|global={{ duration: 150 }}
  >
    <svg
      class="arrow"
      class:ready
    class:anim
      class:bottom={pos.placement === "top"}
      class:left-side={pos.placement === "right"}
      style:left={pos.placement === "right" ? undefined : `${pos.arrowOffset}px`}
      style:top={pos.placement === "right" ? `${pos.arrowOffset}px` : undefined}
      width="32"
      height="13"
      viewBox="0 0 32 13"
      aria-hidden="true"
    >
      <path d="M0 13.5 L0 12.5 C7 12.5 11 1.5 16 1.5 C21 1.5 25 12.5 32 12.5 L32 13.5 Z" fill="#202024" />
      <path d="M0 12.5 C7 12.5 11 1.5 16 1.5 C21 1.5 25 12.5 32 12.5" fill="none" stroke="rgba(255, 255, 255, .07)" stroke-width="1" />
    </svg>
    <div class="head">
      <span class="title">{t(cur.titleKey)}</span>
      <button type="button" class="x" aria-label={t("common.cancel")} onclick={done}>
        <Icon name="x" size={14} />
      </button>
    </div>
    <p class="body">{t(cur.bodyKey)}</p>
    <div class="foot">
      {#if steps.length > 1}
        <div class="dots" role="tablist">
          {#each steps as s, i}
            <button
              type="button"
              class="dot"
              class:on={i === step}
              role="tab"
              aria-selected={i === step}
              aria-label={t(s.titleKey)}
              onclick={() => goTo(i)}
            ></button>
          {/each}
        </div>
      {/if}
      <div class="acts">
        {#if hasPrev}
          <button type="button" class="back" transition:fade={{ duration: 140 }} onclick={prev}>{t("nav.back")}</button>
        {/if}
        <button type="button" class="ok" onclick={next}>
          {t(isLast ? "np.guide.done" : "np.guide.next")}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .gd-spot {
    position: fixed;
    z-index: 95;
    pointer-events: none;
    box-shadow: 0 0 0 9999px rgba(0, 0, 0, .52);
  }
  .gd-spot.ready.anim {
    transition: left .32s var(--ease), top .32s var(--ease), width .32s var(--ease), height .32s var(--ease), border-radius .32s var(--ease);
  }
  .gd {
    position: fixed;
    z-index: 96;
    width: min(308px, calc(100vw - 32px));
    padding: 15px 16px 13px;
    border-radius: 14px;
    background: #202024;
    border: 1px solid rgba(255, 255, 255, .07);
    box-shadow: 0 20px 48px rgba(0, 0, 0, .72);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .gd.ready.anim {
    transition: left .32s var(--ease), top .32s var(--ease);
  }
  .arrow {
    position: absolute;
    top: -13px;
    margin-left: -16px;
    display: block;
    overflow: visible;
    pointer-events: none;
  }
  .arrow.ready.anim {
    transition: left .32s var(--ease), top .32s var(--ease), transform .24s var(--ease);
  }
  .arrow.bottom {
    top: auto;
    bottom: -13px;
    transform: rotate(180deg);
  }
  .arrow.left-side {
    left: -22.5px;
    margin-left: 0;
    margin-top: -6.5px;
    transform: rotate(-90deg);
  }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .title { font-size: calc(14px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .x { width: 24px; height: 24px; border-radius: 6px; display: grid; place-items: center; color: rgba(255, 255, 255, .45); transition: background-color .12s, color .12s; flex: none; }
  .x:hover { background: rgba(255, 255, 255, .08); color: #fff; }
  .body { margin: 0; font-size: calc(12.5px * var(--k)); line-height: 1.48; color: rgba(255, 255, 255, .64); }
  .foot { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-top: 6px; }
  .dots { display: flex; align-items: center; gap: 5px; }
  .dot {
    width: 6px;
    height: 6px;
    padding: 0;
    border-radius: 99px;
    background: rgba(255, 255, 255, .20);
    cursor: pointer;
    transition: width .22s var(--ease), background-color .18s ease-out;
  }
  .dot:hover { background: rgba(255, 255, 255, .45); }
  .dot.on { width: 16px; background: var(--accent); }
  .acts { display: flex; align-items: center; gap: 6px; margin-left: auto; }
  .back { height: 29px; padding: 0 11px; border-radius: 8px; background: rgba(255, 255, 255, .06); font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .74); transition: background-color .12s, color .12s; }
  .back:hover { background: rgba(255, 255, 255, .11); color: #fff; }
  .ok { height: 29px; padding: 0 13px; border-radius: 8px; background: #fff; font-size: calc(12px * var(--k)); font-weight: 600; color: #0c0c0c; transition: opacity .12s; }
  .ok:hover { opacity: .9; }
</style>

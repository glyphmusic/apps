<script lang="ts">
  // Optional interactive feature guide (opened from the end of Onboarding or
  // Settings > About). Keeps first-run onboarding short while letting curious
  // listeners explore non-obvious features. Each chapter shows a short clip
  // recorded from the real app (pages/guide/clips, made from the demo UI).
  import { onMount } from "svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { animateUi, decode, fx, revealK, revealRestart } from "../ui.svelte";
  import Icon from "../components/Icon.svelte";
  import Button from "../components/Button.svelte";
  import ModalLayer from "./ModalLayer.svelte";
  import { smoothSize } from "../motion";
  import { easeOut } from "../pages/onboarding/anim.svelte";

  const CHAPTERS = [
    { id: "wrong", icon: "refresh-cw", clip: new URL("../pages/guide/clips/wrong.webm", import.meta.url).href, phone: new URL("../pages/guide/clips/wrong-phone.webm", import.meta.url).href },
    { id: "lyrics", icon: "sliders-horizontal", clip: new URL("../pages/guide/clips/lyrics.webm", import.meta.url).href, phone: new URL("../pages/guide/clips/lyrics-phone.webm", import.meta.url).href },
    { id: "loop", icon: "repeat", clip: new URL("../pages/guide/clips/loop.webm", import.meta.url).href, phone: new URL("../pages/guide/clips/loop-phone.webm", import.meta.url).href },
    { id: "taste", icon: "sparkles", clip: new URL("../pages/guide/clips/taste.webm", import.meta.url).href, phone: new URL("../pages/guide/clips/taste-phone.webm", import.meta.url).href },
    { id: "modes", icon: "disc-3", clip: new URL("../pages/guide/clips/modes.webm", import.meta.url).href, phone: new URL("../pages/guide/clips/modes-phone.webm", import.meta.url).href },
    { id: "plugins", icon: "puzzle", clip: new URL("../pages/guide/clips/plugins.webm", import.meta.url).href, phone: new URL("../pages/guide/clips/plugins-phone.webm", import.meta.url).href },
    { id: "jam", icon: "users", clip: new URL("../pages/guide/clips/jam.webm", import.meta.url).href, phone: new URL("../pages/guide/clips/jam-phone.webm", import.meta.url).href },
  ] as const;

  const CLOSE = 220;

  let page = $state(Math.min(CHAPTERS.length - 1, Math.max(0, app.featureGuideTab)));
  let dir = $state(0);
  let now = $state(performance.now());
  let shownAt = $state(performance.now());
  let closing = $state(0);
  type SettingsTarget = Parameters<typeof app.openSettings>[0];
  let thenSettings = $state<SettingsTarget | null>(null);
  let vw = $state(innerWidth), vh = $state(innerHeight);
  let swipe: number | null = null;

  const still = $derived(fx.reduce);
  const touch = $derived(app.compact);
  const n = CHAPTERS.length;
  const last = $derived(page + 1 === n);
  const ch = $derived(CHAPTERS[page]);
  const titleKey = (p: number) => `guide-title-${p}`;
  const cardW = $derived(touch ? vw : Math.min(vw - 48, 840));
  const pad = $derived(touch ? 16 : 20);
  // Desktop: a 16:9 clip as wide as the card allows. Phone: a 9:16 clip of the
  // phone app, as tall as the sheet leaves. Never taller than the window.
  const clipW = $derived(touch
    ? Math.min(vw - 2 * pad, Math.max(160, (vh - 300) * 9 / 16))
    : Math.min(cardW - 2 * pad, Math.max(240, (vh - 260) * 16 / 9)));
  const open = $derived(still ? 1 : easeOut((now - shownAt) / 1000 / 0.28));
  const close = $derived(closing ? (still ? 0 : 1 - easeOut((now - closing) / CLOSE)) : 1);
  const vis = $derived(Math.min(open, close));
  const title = $derived(t(`guide.${ch.id}.title`));
  // Muted clips always play, also with reduced motion: they are the example itself.
  // Play again whenever a new clip is ready (page change, slow load, WebView quirks).
  function clip(el: HTMLVideoElement) {
    const play = () => { el.muted = true; if (el.paused) void el.play().catch(() => {}); };
    el.addEventListener("loadeddata", play);
    el.addEventListener("canplay", play);
    play();
    return { destroy() { el.removeEventListener("loadeddata", play); el.removeEventListener("canplay", play); } };
  }

  onMount(() => {
    revealRestart(titleKey(page));
    const stop = animateUi(() => { now = performance.now(); });
    const down = (e: KeyboardEvent) => {
      if (closing) return;
      const active = document.activeElement as HTMLElement | null;
      if (active?.tagName === "INPUT" || active?.tagName === "TEXTAREA") return;
      const hit = () => { e.preventDefault(); e.stopImmediatePropagation(); };
      if (e.key === "ArrowRight") { hit(); next(); }
      else if (e.key === "ArrowLeft") { hit(); back(); }
      else if (e.key === "Escape") { hit(); dismiss(); }
    };
    addEventListener("keydown", down, true);
    return () => { stop(); removeEventListener("keydown", down, true); };
  });

  $effect(() => {
    if (closing && now - closing >= (still ? 0 : CLOSE)) {
      const target = thenSettings;
      app.featureGuide = false;
      if (target) app.openSettings(target);
    }
  });

  function go(to: number) {
    if (to === page || to < 0 || to >= n || closing) return;
    dir = to > page ? 1 : -1;
    page = to;
    revealRestart(titleKey(to));
  }
  function next() { if (last) dismiss(); else go(page + 1); }
  function back() { if (page > 0) go(page - 1); }
  function dismiss(settingsPage: SettingsTarget | null = null) {
    if (closing) return;
    thenSettings = settingsPage;
    closing = performance.now();
  }

  function pdown(e: PointerEvent) {
    if (!touch) return;
    if ((e.target as HTMLElement | null)?.closest(".chapters, button")) { swipe = null; return; }
    swipe = e.clientX;
  }
  function pup(e: PointerEvent) {
    if (!touch || swipe == null) return;
    const d = e.clientX - swipe;
    swipe = null;
    if (d < -56 && page + 1 < n) go(page + 1);
    else if (d > 56) back();
  }
</script>

<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} />

{#snippet content()}
  <div class="top">
    <div class="kicker">
      <span>{t("guide.header")}</span>
      <span class="mono step">{page + 1}/{n}</span>
    </div>
    <button type="button" class="xbtn" onclick={() => dismiss()} aria-label={t("guide.close")}>
      <Icon name="x" size={15} color="rgba(255,255,255,.72)" />
    </button>
  </div>

  <div class="chapters" role="tablist" aria-label={t("guide.header")}>
    {#each CHAPTERS as item, i (item.id)}
      <button
        type="button"
        class="ch-pill"
        class:on={i === page}
        role="tab"
        aria-selected={i === page}
        onclick={() => go(i)}
      >
        <Icon name={item.icon} size={13} color={i === page ? "var(--accent)" : "rgba(255,255,255,.55)"} />
        <span>{t(`guide.${item.id}.tab`)}</span>
      </button>
    {/each}
  </div>

  {#key page}
    <div class="block" style:--dir={dir} class:still>
      <div class="stage" class:tall={touch} style:width="{clipW}px">
        <!-- svelte-ignore a11y_media_has_caption -->
        <video src={touch ? ch.phone : ch.clip} use:clip autoplay loop muted playsinline preload="auto" aria-hidden="true"></video>
      </div>
      <div class="text">
        <div class="title">{decode(title, revealK(titleKey(page), 0.45))}</div>
      </div>
    </div>
  {/key}

  <div class="foot">
    <div class="tip">
      {#if ch.id === "plugins"}
        <Button icon="puzzle" onclick={() => dismiss("plugins")}>{t("guide.plugins.open")}</Button>
      {:else}
        <span class="where">{t(touch ? `guide.${ch.id}.where_phone` : `guide.${ch.id}.where`)}</span>
      {/if}
    </div>
    <div class="btns">
      {#if page > 0}
        <Button onclick={back}>{t("guide.back")}</Button>
      {/if}
      <Button kind="primary" onclick={next}>
        {t(last ? "guide.done" : "onboarding.next")}
        <Icon name={last ? "check" : "arrow-right"} size={14} color="rgba(0,0,0,.9)" />
      </Button>
    </div>
  </div>
{/snippet}

{#if touch}
  <div class="sheet" style:background="rgba(5,5,5,{vis})" onpointerdown={pdown} onpointerup={pup} role="presentation">
    <div class="inner" style:opacity={vis} style:padding-left="{pad}px" style:padding-right="{pad}px">{@render content()}</div>
  </div>
{:else}
  <ModalLayer dim={0.45} blur={16} {vis} z={86} onbackdrop={() => dismiss()}>
    <div
      class="card"
      use:smoothSize={{ axis: "y" }}
      style:width="{cardW}px"
      style:padding="{pad}px"
      style:opacity={vis}
      style:transform="translateY({14 * (1 - vis)}px)"
      role="dialog"
      aria-modal="true"
      aria-label={t("guide.header")}
    >
      {@render content()}
    </div>
  </ModalLayer>
{/if}

<style>
  .card {
    border-radius: var(--corner-lg); background: rgba(19, 19, 19, .985);
    display: flex; flex-direction: column; gap: 14px; font-family: var(--font);
  }
  .sheet { position: fixed; inset: 0; z-index: 86; overflow: hidden; touch-action: pan-y; }
  .inner {
    height: 100%; display: flex; flex-direction: column; gap: 14px; font-family: var(--font);
    padding-top: calc(12px + var(--safe-top, env(safe-area-inset-top, 0px)));
    padding-bottom: calc(16px + var(--safe-bottom, env(safe-area-inset-bottom, 0px)));
  }

  .top { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .kicker { display: flex; align-items: center; gap: 7px; font-size: calc(13px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .86); }
  .step {
    padding: 2px 7px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .07);
    font-size: calc(11px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .58);
  }
  .xbtn {
    width: 30px; height: 30px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .06);
    display: grid; place-items: center; transition: background-color .14s var(--ease);
  }
  .xbtn:hover { background: rgba(255, 255, 255, .12); }

  .chapters {
    display: flex; align-items: center; gap: 5px;
    overflow-x: auto; scrollbar-width: none; padding-bottom: 2px;
  }
  .chapters::-webkit-scrollbar { display: none; }
  .ch-pill {
    flex: none; display: inline-flex; align-items: center; gap: 5px;
    height: 30px; padding: 0 9px; border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .04);
    font-size: calc(11.5px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .64);
    transition: background-color .16s var(--ease), color .16s var(--ease);
  }
  .ch-pill:hover { background: rgba(255, 255, 255, .08); color: rgba(255, 255, 255, .92); }
  .ch-pill.on { background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, .06)); color: #fff; font-weight: 600; }

  .block { display: flex; flex-direction: column; gap: 14px; animation: fg-in .3s var(--ease) both; }
  .block.still { animation: none; }
  @keyframes fg-in { from { opacity: 0; transform: translateX(calc(var(--dir) * 28px)); } to { opacity: 1; transform: none; } }

  .stage {
    position: relative; align-self: center; max-width: 100%; aspect-ratio: 16 / 9;
    border-radius: var(--corner-md); overflow: hidden; background: rgba(255, 255, 255, .04);
  }
  .stage.tall { aspect-ratio: 9 / 16; }
  .stage video { display: block; width: 100%; height: 100%; object-fit: cover; }
  .text { display: flex; flex-direction: column; gap: 6px; }
  .title { font-size: calc(20px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .96); }

  .foot { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding-top: 2px; }
  .tip { min-width: 0; flex: 1; }
  .where { display: block; font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .45); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .btns { display: flex; align-items: center; gap: 8px; flex: none; }

  .sheet .foot { margin-top: auto; flex-direction: column; align-items: stretch; gap: 12px; }
  .sheet .where { white-space: normal; }
  .sheet .btns { width: 100%; }
  .sheet .btns :global(.btn) { flex: 1; height: 48px; border-radius: var(--corner-control); font-size: calc(15px * var(--k)); font-weight: 600; }
  .sheet .title { font-size: calc(23px * var(--k)); }
</style>

<script lang="ts">
  // Final onboarding slide: replaces the crowded footer buttons with two calm,
  // spacious optional cards: "Bring my music" (opens Settings > Migrate) and
  // "Explore Glyph" (opens the optional Feature Guide), while the footer keeps
  // a single primary "Let's go" button.
  import { onMount } from "svelte";
  import { detectLiner, pick } from "../../settings/migrate-state.svelte";
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";
  import { easeOut, k } from "./anim.svelte";

  let {
    s,
    w,
    onmigrate,
    onguide,
  }: {
    s: number;
    w: number;
    onmigrate: () => void;
    onguide: () => void;
  } = $props();

  let linerDetected = $state(false);
  onMount(() => { void detectLiner().then((found) => { linerDetected = found; }); });

  const pw = $derived(Math.min(w - 24, 540));
  const compact = $derived(pw < 440);
</script>

<div class="p">
  <div class="grid" class:compact style:width="{pw}px" style:opacity={easeOut(k(s, 0.05, 0.35))}>
    <button type="button" class="opt" onclick={() => { if (linerDetected) pick("liner"); onmigrate(); }}>
      <div class="stage" aria-hidden="true">
        <div class="flow">
          <span class="chip"><Icon name="library" size={14} color="rgba(255,255,255,.6)" /></span>
          <Icon name="arrow-right-left" size={14} color="var(--accent)" />
          <span class="chip accent"><Icon name="music-2" size={14} color="var(--accent)" /></span>
        </div>
      </div>
      <div class="meta">
        <div class="top-row">
          <span class="lbl">{t("onboarding.migrate")}</span>
          <Icon name="arrow-right" size={13} color="rgba(255,255,255,.45)" />
        </div>
        <span class="hint">{linerDetected ? t("migrate.liner.found") : t("onboarding.ready.migrate_hint")}</span>
      </div>
    </button>

    <button type="button" class="opt" onclick={onguide}>
      <div class="stage" aria-hidden="true">
        <div class="guide-mini">
          <span class="g-pill on"><Icon name="refresh-cw" size={11} color="var(--accent)" /></span>
          <span class="g-pill"><Icon name="sliders-horizontal" size={11} color="rgba(255,255,255,.6)" /></span>
          <span class="g-pill"><Icon name="users" size={11} color="rgba(255,255,255,.6)" /></span>
        </div>
        <span class="badge"><Icon name="sparkles" size={10} color="var(--accent)" /> {t("onboarding.ready.guide_badge")}</span>
      </div>
      <div class="meta">
        <div class="top-row">
          <span class="lbl">{t("onboarding.guide")}</span>
          <Icon name="arrow-right" size={13} color="rgba(255,255,255,.45)" />
        </div>
        <span class="hint">{t("onboarding.ready.guide_hint")}</span>
      </div>
    </button>
  </div>

  <div class="later" style:opacity={easeOut(k(s, 0.28, 0.4))}>
    <Icon name="settings" size={12} color="rgba(255,255,255,.48)" />
    <span>{t("onboarding.ready.later")}</span>
  </div>
</div>

<style>
  .p {
    width: 100%; height: 100%; padding: 12px;
    display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px;
  }
  .grid { max-width: 100%; display: grid; grid-template-columns: repeat(2, 1fr); gap: 12px; }
  .grid.compact { gap: 10px; }

  .opt {
    display: flex; flex-direction: column; gap: 10px; padding: 12px;
    border-radius: var(--corner-control); background: #0b0b0b; border: 0; text-align: left; min-width: 0;
    transition: background-color .15s ease-out, transform .15s var(--ease);
  }
  .compact .opt { padding: 10px; gap: 8px; }
  .opt:hover { background: #18181b; }
  .opt:active { transform: scale(.985); }

  .stage {
    position: relative; height: 82px; border-radius: var(--corner-md); background: #050505;
    display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px;
  }
  .compact .stage { height: 70px; }

  .flow { display: flex; align-items: center; gap: 10px; }
  .chip {
    width: 32px; height: 32px; border-radius: var(--corner-sm);
    background: rgba(255, 255, 255, .06); display: grid; place-items: center;
  }
  .chip.accent { background: color-mix(in srgb, var(--accent) 18%, #050505); }

  .guide-mini { display: flex; align-items: center; gap: 6px; }
  .g-pill {
    width: 28px; height: 26px; border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .06); display: grid; place-items: center;
  }
  .g-pill.on { background: color-mix(in srgb, var(--accent) 20%, #050505); }
  .badge {
    display: inline-flex; align-items: center; gap: 4px;
    padding: 2px 7px; border-radius: var(--corner-sm);
    background: rgba(255, 255, 255, .06);
    font-size: 10.5px; font-weight: 500; color: rgba(255, 255, 255, .72);
  }

  .meta { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .top-row { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
  .lbl { font-size: calc(13.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .94); }
  .hint { font-size: calc(12px * var(--k)); line-height: 1.4; color: rgba(255, 255, 255, .54); }

  .later {
    display: flex; align-items: center; gap: 6px;
    font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .48);
  }
</style>

<script lang="ts">
  // Animated mini-scene for fixing off-sync lyrics:
  // Shows a lyrics card slightly out of sync, then nudging the Timing offset
  // (− / + 0.1s) and switching lyrics version until the active line locks in.
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";

  let { s, still = false }: { s: number; still?: boolean } = $props();

  const CYCLE = 6.0;
  const phase = $derived(still ? 4.2 : s % CYCLE);
  // Step through 0.0s -> -0.2s -> -0.4s (in sync!)
  const step = $derived(still ? 2 : phase < 1.3 ? 0 : phase < 2.5 ? 1 : 2);
  const offsetText = $derived(step === 0 ? "+0.0s" : step === 1 ? "-0.2s" : "-0.4s");
  const synced = $derived(step === 2);
  const nudgePress = $derived(!still && ((phase >= 1.25 && phase <= 1.55) || (phase >= 2.45 && phase <= 2.75)));
  const driftPx = $derived(step === 0 ? 12 : step === 1 ? 5 : 0);
</script>

<div class="scene" aria-hidden="true">
  <div class="lyrics-box">
    <div class="beat-row">
      <span class="dot" class:ok={synced}></span>
      <span class="status" class:ok={synced}>{synced ? t("guide.lyrics.in_sync") : t("guide.lyrics.off_sync")}</span>
    </div>
    <div class="lines" style:transform="translateY({driftPx}px)">
      <div class="line past">Lights blur across the highway</div>
      <div class="line active" class:ok={synced}>Waiting for the midnight signal</div>
      <div class="line next">Every echo falls into place</div>
    </div>
    <div class="bar-track">
      <div class="bar-fill" style:width="{still ? 62 : 25 + (phase / CYCLE) * 60}%"></div>
    </div>
  </div>

  <div class="opt-box">
    <div class="opt-head">
      <Icon name="sliders-horizontal" size={12} color="var(--accent)" />
      <span>{t("guide.lyrics.options")}</span>
    </div>

    <div class="opt-row">
      <span class="lb">{t("lyrics.timing")}</span>
      <span class="ctrl">
        <span class="tb" class:press={nudgePress}><Icon name="minus" size={11} /></span>
        <span class="mono val" class:accent={synced}>{offsetText}</span>
        <span class="tb"><Icon name="plus" size={11} /></span>
      </span>
    </div>

    <div class="opt-row">
      <span class="lb">{t("lyrics.version")}</span>
      <span class="ctrl">
        <span class="tb"><Icon name="chevron-left" size={11} /></span>
        <span class="mono val">2/3</span>
        <span class="tb"><Icon name="chevron-right" size={11} /></span>
      </span>
    </div>

    <div class="opt-row">
      <span class="lb">{t("lyrics.source")}</span>
      <span class="badge mono">{synced ? "98% · synced" : "84% · synced"}</span>
    </div>
  </div>
</div>

<style>
  .scene {
    width: 100%; height: 100%; padding: 18px 20px;
    display: flex; align-items: center; justify-content: center; gap: 16px;
  }
  .lyrics-box {
    flex: 1.1; max-width: 280px; padding: 14px 16px;
    border-radius: 12px; background: #141416;
    display: flex; flex-direction: column; gap: 12px; overflow: hidden;
  }
  .beat-row { display: flex; align-items: center; gap: 6px; }
  .dot {
    width: 7px; height: 7px; border-radius: 50%;
    background: rgba(255, 190, 92, .9);
    transition: background-color .25s var(--ease);
  }
  .dot.ok { background: var(--ok); }
  .status { font-size: 11px; font-weight: 500; color: rgba(255, 210, 130, .9); transition: color .25s var(--ease); }
  .status.ok { color: var(--ok); }

  .lines {
    display: flex; flex-direction: column; gap: 7px;
    transition: transform .32s var(--ease);
  }
  .line { font-size: 12.5px; line-height: 1.3; font-weight: 500; color: rgba(255, 255, 255, .32); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .line.active {
    font-size: 14px; font-weight: 700; color: rgba(255, 255, 255, .86);
    transition: color .25s var(--ease);
  }
  .line.active.ok { color: var(--accent); }

  .bar-track { height: 4px; border-radius: 999px; background: rgba(255, 255, 255, .08); overflow: hidden; }
  .bar-fill { height: 100%; border-radius: 999px; background: var(--accent); }

  .opt-box {
    flex: 0.95; max-width: 245px; padding: 12px 13px;
    border-radius: 12px; background: #1b1b1f;
    display: flex; flex-direction: column; gap: 9px;
  }
  .opt-head {
    display: flex; align-items: center; gap: 6px;
    font-size: 11.5px; font-weight: 600; color: rgba(255, 255, 255, .9);
  }
  .opt-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .lb { font-size: 11.5px; color: rgba(255, 255, 255, .52); }
  .ctrl { display: flex; align-items: center; gap: 5px; }
  .tb {
    width: 22px; height: 22px; border-radius: 6px;
    background: rgba(255, 255, 255, .07); color: rgba(255, 255, 255, .85);
    display: grid; place-items: center;
    transition: transform .12s var(--ease), background-color .12s;
  }
  .tb.press { transform: scale(.88); background: color-mix(in srgb, var(--accent) 32%, #1b1b1f); }
  .val { min-width: 38px; text-align: center; font-size: 11px; color: rgba(255, 255, 255, .85); }
  .val.accent { color: var(--accent); font-weight: 600; }
  .badge {
    padding: 2px 7px; border-radius: 6px;
    background: rgba(255, 255, 255, .06); font-size: 10.5px; color: rgba(255, 255, 255, .72);
  }

  @media (max-width: 560px) {
    .scene { flex-direction: column; gap: 10px; padding: 12px 14px; }
    .lyrics-box, .opt-box { max-width: 100%; width: 100%; }
  }
</style>

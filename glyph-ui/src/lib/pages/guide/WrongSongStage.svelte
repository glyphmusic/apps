<script lang="ts">
  // Animated mini-scene for the "Not the right song?" feature:
  // 1) A track plays the wrong version (e.g. live bootleg).
  // 2) The menu trigger pulses and opens the candidate picker.
  // 3) The studio match previews (30s ring) and locks in as the active track.
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";
  import { easeOut } from "../onboarding/anim.svelte";

  let { s, still = false }: { s: number; still?: boolean } = $props();

  const CYCLE = 6.6;
  const phase = $derived(still ? 4.4 : s % CYCLE);
  const pickerOpen = $derived(still ? 1 : easeOut(Math.min(1, Math.max(0, (phase - 0.7) / 0.45))));
  const previewProg = $derived(still ? 0.65 : Math.min(1, Math.max(0, (phase - 1.5) / 2.0)));
  const swapped = $derived(still ? true : phase >= 3.7);
  const ringR = 11;
  const ringC = 2 * Math.PI * ringR;
</script>

<div class="scene" aria-hidden="true">
  <div class="col left">
    <div class="now-card" class:fixed={swapped}>
      <div class="art" class:fixed={swapped}>
        <Icon name="music-2" size={18} color={swapped ? "var(--accent)" : "rgba(255,255,255,.55)"} />
      </div>
      <div class="meta">
        <div class="song">Midnight Drive</div>
        <div class="sub">
          {#if swapped}
            <span class="pill ok"><Icon name="check" size={10} color="var(--ok)" /> {t("guide.wrong.studio")}</span>
          {:else}
            <span class="pill warn">{t("guide.wrong.live")}</span>
          {/if}
          <span class="mono dur">{swapped ? "3:42" : "5:18"}</span>
        </div>
      </div>
      <div class="more" class:pulse={!swapped && phase < 1.1}>
        <Icon name="ellipsis" size={14} color="rgba(255,255,255,.75)" />
      </div>
    </div>

    <div class="menu-chip" style:opacity={pickerOpen} style:transform="translateY({(1 - pickerOpen) * 6}px)">
      <Icon name="refresh-cw" size={12} color="var(--accent)" />
      <span>{t("guide.wrong.action")}</span>
    </div>
  </div>

  <div class="col right" style:opacity={pickerOpen} style:transform="translateY({(1 - pickerOpen) * 10}px)">
    <div class="picker">
      <div class="p-head">
        <Icon name="search" size={11} color="rgba(255,255,255,.45)" />
        <span>{t("guide.wrong.picker_title")}</span>
      </div>

      <div class="cand dim">
        <div class="c-play"><Icon name="play" size={10} color="rgba(255,255,255,.45)" /></div>
        <div class="c-meta">
          <div class="c-name">Midnight Drive (Live)</div>
          <div class="c-sub mono">5:18 · {t("guide.wrong.current")}</div>
        </div>
      </div>

      <div class="cand active" class:done={swapped}>
        <div class="c-play ring-wrap">
          <svg class="ring" viewBox="0 0 26 26">
            <circle cx="13" cy="13" r={ringR} fill="none" stroke="rgba(255,255,255,.12)" stroke-width="2" />
            <circle
              cx="13"
              cy="13"
              r={ringR}
              fill="none"
              stroke={swapped ? "var(--ok)" : "var(--accent)"}
              stroke-width="2"
              stroke-linecap="round"
              stroke-dasharray={ringC}
              stroke-dashoffset={ringC * (1 - (swapped ? 1 : previewProg))}
              transform="rotate(-90 13 13)"
            />
          </svg>
          <Icon name={swapped ? "check" : "pause"} size={10} color={swapped ? "var(--ok)" : "var(--accent)"} />
        </div>
        <div class="c-meta">
          <div class="c-name">Midnight Drive</div>
          <div class="c-sub mono">3:42 · {t("guide.wrong.studio")}</div>
        </div>
        <span class="tag" class:ok={swapped}>{swapped ? t("guide.wrong.picked") : "0:30"}</span>
      </div>

      <div class="cand">
        <div class="c-play"><Icon name="play" size={10} color="rgba(255,255,255,.55)" /></div>
        <div class="c-meta">
          <div class="c-name">Midnight Drive (Acoustic)</div>
          <div class="c-sub mono">3:55</div>
        </div>
      </div>
    </div>
  </div>
</div>

<style>
  .scene {
    width: 100%; height: 100%; padding: 18px 20px;
    display: flex; align-items: center; justify-content: center; gap: 16px;
  }
  .col { display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .left { flex: 0.95; max-width: 245px; }
  .right { flex: 1.15; max-width: 295px; }

  .now-card {
    display: flex; align-items: center; gap: 10px; padding: 10px 11px;
    border-radius: 12px; background: #141416;
    transition: background-color .25s var(--ease);
  }
  .now-card.fixed { background: #1a1a1e; }
  .art {
    width: 40px; height: 40px; flex: none; border-radius: 8px;
    background: rgba(255, 255, 255, .06);
    display: grid; place-items: center;
    transition: background-color .25s var(--ease);
  }
  .art.fixed { background: color-mix(in srgb, var(--accent) 18%, #141416); }
  .meta { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .song { font-size: 13px; font-weight: 600; color: rgba(255, 255, 255, .94); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub { display: flex; align-items: center; gap: 6px; }
  .pill {
    display: inline-flex; align-items: center; gap: 4px;
    padding: 2px 7px; border-radius: 6px; font-size: 10.5px; font-weight: 500;
  }
  .pill.warn { background: rgba(255, 190, 92, .14); color: rgba(255, 210, 130, .92); }
  .pill.ok { background: rgba(74, 222, 128, .14); color: var(--ok); }
  .dur { font-size: 10.5px; color: rgba(255, 255, 255, .42); }
  .more {
    width: 26px; height: 26px; flex: none; border-radius: 7px;
    background: rgba(255, 255, 255, .06); display: grid; place-items: center;
    transition: transform .18s var(--ease), background-color .18s;
  }
  .more.pulse { transform: scale(.92); background: color-mix(in srgb, var(--accent) 26%, #141416); }

  .menu-chip {
    align-self: flex-end; display: inline-flex; align-items: center; gap: 7px;
    padding: 7px 11px; border-radius: 9px; background: #1d1d21;
    font-size: 11.5px; font-weight: 500; color: rgba(255, 255, 255, .9);
  }

  .picker {
    padding: 10px; border-radius: 12px; background: #141416;
    display: flex; flex-direction: column; gap: 6px;
  }
  .p-head {
    display: flex; align-items: center; gap: 6px; padding: 2px 4px 4px;
    font-size: 11px; font-weight: 500; color: rgba(255, 255, 255, .52);
  }
  .cand {
    display: flex; align-items: center; gap: 9px; padding: 7px 8px;
    border-radius: 9px; background: rgba(255, 255, 255, .03);
    transition: background-color .22s var(--ease);
  }
  .cand.dim { opacity: .48; }
  .cand.active { background: #222227; }
  .cand.done { background: color-mix(in srgb, var(--accent) 14%, #1a1a1e); }
  .c-play {
    width: 26px; height: 26px; flex: none; border-radius: 50%;
    background: rgba(255, 255, 255, .06); display: grid; place-items: center;
    position: relative;
  }
  .ring-wrap { background: transparent; }
  .ring { position: absolute; inset: 0; width: 26px; height: 26px; }
  .c-meta { flex: 1; min-width: 0; }
  .c-name { font-size: 12px; font-weight: 600; color: rgba(255, 255, 255, .92); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .c-sub { font-size: 10.5px; color: rgba(255, 255, 255, .48); }
  .tag {
    flex: none; padding: 2px 7px; border-radius: 6px;
    background: rgba(255, 255, 255, .07); font-size: 10.5px; font-weight: 500;
    color: rgba(255, 255, 255, .75); font-family: var(--mono);
  }
  .tag.ok { background: rgba(74, 222, 128, .15); color: var(--ok); font-family: var(--font); }

  @media (max-width: 560px) {
    .scene { flex-direction: column; gap: 10px; padding: 12px 14px; }
    .left, .right { max-width: 100%; width: 100%; }
    .menu-chip { display: none; }
  }
</style>

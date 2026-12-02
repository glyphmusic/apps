<script lang="ts">
  // Animated mini-scene for hidden power shortcuts:
  // A-B section looping on a waveform (Alt+1 / Alt+2), Zen Mode (Z),
  // and Ctrl+K quick-jump / pasting playlist links directly.
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";

  let { s, still = false }: { s: number; still?: boolean } = $props();

  const BARS = [28, 44, 62, 38, 74, 88, 66, 94, 82, 54, 78, 92, 70, 58, 84, 64, 46, 72, 52, 36];
  const A_IDX = 5;
  const B_IDX = 13;
  const CYCLE = 4.2;
  const loopK = $derived(still ? 0.58 : (s % CYCLE) / CYCLE);
  const playX = $derived(A_IDX + loopK * (B_IDX - A_IDX));
</script>

<div class="scene" aria-hidden="true">
  <div class="wave-card">
    <div class="head">
      <Icon name="repeat" size={12} color="var(--accent)" />
      <span>{t("guide.loop.section")}</span>
      <div class="keys">
        <span class="kbd mono">Alt 1</span>
        <span class="kbd mono">Alt 2</span>
        <span class="kbd hold"><Icon name="smartphone" size={10} color="var(--accent)" /> {t("guide.loop.hold")}</span>
      </div>
    </div>

    <div class="wave-wrap">
      <div
        class="loop-band"
        style:left="{(A_IDX / BARS.length) * 100}%"
        style:width="{((B_IDX - A_IDX + 1) / BARS.length) * 100}%"
      >
        <span class="marker a mono">A</span>
        <span class="marker b mono">B</span>
      </div>

      <div class="bars">
        {#each BARS as h, i (i)}
          {@const inLoop = i >= A_IDX && i <= B_IDX}
          {@const passed = inLoop && i <= playX}
          <span
            class="bar"
            class:in-loop={inLoop}
            class:passed
            style:height="{Math.round(h * 0.54)}px"
          ></span>
        {/each}
      </div>
    </div>
  </div>

  <div class="extras">
    <div class="mini-card">
      <span class="kbd mono accent">Z</span>
      <div class="m-txt">
        <div class="m-title">{t("guide.loop.zen")}</div>
        <div class="m-sub">{t("guide.loop.zen_hint")}</div>
      </div>
    </div>

    <div class="mini-card">
      <span class="kbd mono">Ctrl K</span>
      <div class="m-txt">
        <div class="m-title">{t("guide.loop.jump")}</div>
        <div class="m-sub">{t("guide.loop.jump_hint")}</div>
      </div>
    </div>
  </div>
</div>

<style>
  .scene {
    width: 100%; height: 100%; padding: 16px 22px;
    display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px;
  }
  .wave-card {
    width: 100%; max-width: 490px; padding: 12px 14px;
    border-radius: 12px; background: #141416;
    display: flex; flex-direction: column; gap: 10px;
  }
  .head { display: flex; align-items: center; gap: 7px; font-size: 12px; font-weight: 600; color: rgba(255, 255, 255, .9); }
  .keys { margin-left: auto; display: flex; gap: 5px; }

  .wave-wrap { position: relative; height: 64px; display: flex; align-items: center; padding: 10px 4px 2px; }
  .loop-band {
    position: absolute; top: 0; bottom: 0;
    border-radius: 7px;
    background: color-mix(in srgb, var(--accent) 13%, transparent);
  }
  .marker {
    position: absolute; top: 3px; font-size: 9.5px; font-weight: 700;
    padding: 1px 4px; border-radius: 4px;
    background: var(--accent); color: rgba(0, 0, 0, .9);
  }
  .marker.a { left: 3px; }
  .marker.b { right: 3px; }

  .bars {
    position: relative; z-index: 1; width: 100%;
    display: flex; align-items: center; justify-content: space-between; gap: 4px;
  }
  .bar {
    flex: 1; border-radius: 3px; background: rgba(255, 255, 255, .14);
    transition: background-color .16s var(--ease);
  }
  .bar.in-loop { background: color-mix(in srgb, var(--accent) 42%, rgba(255, 255, 255, .18)); }
  .bar.passed { background: var(--accent); }

  .extras {
    width: 100%; max-width: 490px;
    display: grid; grid-template-columns: repeat(2, 1fr); gap: 10px;
  }
  .mini-card {
    padding: 10px 12px; border-radius: 10px; background: #141416;
    display: flex; align-items: center; gap: 10px; min-width: 0;
  }
  .kbd {
    flex: none; padding: 3px 7px; border-radius: 6px;
    background: rgba(255, 255, 255, .08); color: rgba(255, 255, 255, .88);
    font-size: 11px; font-weight: 600;
  }
  .kbd.accent { background: color-mix(in srgb, var(--accent) 20%, #141416); color: var(--accent); }
  .kbd.hold { display: inline-flex; align-items: center; gap: 4px; background: color-mix(in srgb, var(--accent) 14%, #141416); color: rgba(255, 255, 255, .86); }
  .m-txt { min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .m-title { font-size: 12px; font-weight: 600; color: rgba(255, 255, 255, .9); }
  .m-sub { font-size: 11px; color: rgba(255, 255, 255, .5); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  @media (max-width: 560px) {
    .extras { grid-template-columns: 1fr; }
  }
</style>

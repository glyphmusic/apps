<script lang="ts">
  // Animated mini-scene for Glyph's Taste Engine:
  // Time-of-day genre awareness (Morning vs. Night mixes), "Good or not?"
  // taste training cards, and instant mood searches like "chill jazz".
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";

  let { s, still = false }: { s: number; still?: boolean } = $props();

  const CYCLE = 6.0;
  const phase = $derived(still ? 3.5 : s % CYCLE);
  const slot = $derived(still ? 1 : phase < 3.0 ? 0 : 1);
  const liked = $derived(still ? true : (phase % 3.0) > 1.3);
</script>

<div class="scene" aria-hidden="true">
  <div class="card">
    <div class="hd">
      <Icon name="clock" size={12} color="var(--accent)" />
      <span>{t("guide.taste.time_title")}</span>
    </div>

    <div class="slot" class:on={slot === 0}>
      <span class="time mono">08:00</span>
      <span class="genre">Indie · Lo-fi</span>
      {#if slot === 0}<span class="dot"></span>{/if}
    </div>
    <div class="slot" class:on={slot === 1}>
      <span class="time mono">22:30</span>
      <span class="genre">Synthwave · Ambient</span>
      {#if slot === 1}<span class="dot"></span>{/if}
    </div>

    <div class="search-pill">
      <Icon name="search" size={11} color="rgba(255,255,255,.48)" />
      <span>"chill jazz"</span>
      <span class="mix-tag">{t("guide.taste.instant_mix")}</span>
    </div>
  </div>

  <div class="card train">
    <div class="hd">
      <Icon name="sparkles" size={12} color="var(--accent)" />
      <span>{t("guide.taste.rate_title")}</span>
    </div>

    <div class="track-card">
      <div class="art"><Icon name="music-2" size={16} color="var(--accent)" /></div>
      <div class="tm">
        <div class="tn">Velvet Drift</div>
        <div class="ta">Dream Pop</div>
      </div>
    </div>

    <div class="vote-row">
      <span class="vbtn"><Icon name="thumbs-down" size={13} color="rgba(255,255,255,.55)" /></span>
      <span class="vbtn up" class:on={liked}>
        <Icon name={liked ? "thumbs-up-fill" : "thumbs-up"} size={13} color={liked ? "rgba(0,0,0,.9)" : "var(--accent)"} />
        <span>{t("guide.taste.more")}</span>
      </span>
    </div>
  </div>
</div>

<style>
  .scene {
    width: 100%; height: 100%; padding: 16px 20px;
    display: flex; align-items: center; justify-content: center; gap: 14px;
  }
  .card {
    flex: 1; max-width: 260px; padding: 12px 13px;
    border-radius: 12px; background: #141416;
    display: flex; flex-direction: column; gap: 8px;
  }
  .hd { display: flex; align-items: center; gap: 6px; font-size: 11.5px; font-weight: 600; color: rgba(255, 255, 255, .9); }

  .slot {
    display: flex; align-items: center; gap: 8px; height: 30px; padding: 0 9px;
    border-radius: 8px; background: rgba(255, 255, 255, .03);
    transition: background-color .22s var(--ease);
  }
  .slot.on { background: #222227; }
  .time { font-size: 10.5px; color: rgba(255, 255, 255, .45); }
  .genre { flex: 1; font-size: 12px; font-weight: 500; color: rgba(255, 255, 255, .86); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }

  .search-pill {
    display: flex; align-items: center; gap: 6px; height: 28px; padding: 0 8px;
    border-radius: 8px; background: #0c0c0e; font-size: 11.5px; color: rgba(255, 255, 255, .78);
  }
  .mix-tag {
    margin-left: auto; padding: 2px 6px; border-radius: 5px;
    background: color-mix(in srgb, var(--accent) 16%, #141416);
    color: var(--accent); font-size: 10px; font-weight: 600;
  }

  .track-card {
    display: flex; align-items: center; gap: 10px; padding: 8px 9px;
    border-radius: 9px; background: #0c0c0e;
  }
  .art {
    width: 34px; height: 34px; border-radius: 7px; flex: none;
    background: color-mix(in srgb, var(--accent) 16%, #141416);
    display: grid; place-items: center;
  }
  .tm { min-width: 0; }
  .tn { font-size: 12.5px; font-weight: 600; color: rgba(255, 255, 255, .92); }
  .ta { font-size: 11px; color: rgba(255, 255, 255, .48); }

  .vote-row { display: flex; gap: 7px; }
  .vbtn {
    height: 30px; padding: 0 11px; border-radius: 8px;
    background: rgba(255, 255, 255, .06);
    display: inline-flex; align-items: center; justify-content: center; gap: 6px;
    font-size: 11.5px; font-weight: 600; color: rgba(255, 255, 255, .82);
    transition: background-color .22s var(--ease), color .22s var(--ease), transform .16s var(--ease);
  }
  .vbtn.up { flex: 1; }
  .vbtn.up.on { background: var(--accent); color: rgba(0, 0, 0, .9); transform: scale(.98); }

  @media (max-width: 560px) {
    .scene { flex-direction: column; gap: 10px; padding: 12px 14px; }
    .card { max-width: 100%; width: 100%; }
  }
</style>

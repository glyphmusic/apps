<script lang="ts">
  // Animated mini-scene for Jam, Connect (speakers/TV) and Mini-Player.
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";

  let { s, still = false }: { s: number; still?: boolean } = $props();

  const CYCLE = 5.4;
  const phase = $derived(still ? 3.2 : s % CYCLE);
  const castSpeaker = $derived(still ? true : phase >= 2.2);
  const bars = $derived([0, 1, 2, 3].map((i) => still ? 0.55 + (i % 2) * 0.25 : 0.3 + 0.65 * Math.abs(Math.sin(s * 3.4 + i * 1.1))));
</script>

<div class="scene" aria-hidden="true">
  <div class="card">
    <div class="hd">
      <Icon name="users" size={12} color="var(--accent)" />
      <span>{t("guide.jam.room")}</span>
      <span class="mono code">GLYP-42</span>
    </div>
    <div class="avatars">
      <span class="av a1">M</span>
      <span class="av a2">L</span>
      <span class="av a3">+</span>
      <div class="eq">
        {#each bars as b, i (i)}
          <span class="bar" style:height="{Math.round(b * 18)}px"></span>
        {/each}
      </div>
    </div>
    <div class="sub">{t("guide.jam.sync_hint")}</div>
  </div>

  <div class="card">
    <div class="hd">
      <Icon name="monitor-speaker" size={12} color="var(--accent)" />
      <span>{t("guide.jam.connect")}</span>
    </div>
    <div class="dev" class:on={!castSpeaker}>
      <Icon name="laptop" size={13} color={!castSpeaker ? "var(--accent)" : "rgba(255,255,255,.55)"} />
      <span>{t("guide.jam.this_device")}</span>
      {#if !castSpeaker}<Icon name="check" size={12} color="var(--accent)" />{/if}
    </div>
    <div class="dev" class:on={castSpeaker}>
      <Icon name="speaker" size={13} color={castSpeaker ? "var(--accent)" : "rgba(255,255,255,.55)"} />
      <span>{t("guide.jam.speaker")}</span>
      {#if castSpeaker}<Icon name="check" size={12} color="var(--accent)" />{/if}
    </div>
    <div class="mini-pill">
      <Icon name="picture-in-picture-2" size={11} color="rgba(255,255,255,.7)" />
      <span>{t("guide.jam.mini_hint")}</span>
    </div>
  </div>
</div>

<style>
  .scene {
    width: 100%; height: 100%; padding: 16px 20px;
    display: flex; align-items: center; justify-content: center; gap: 14px;
  }
  .card {
    flex: 1; max-width: 250px; padding: 12px 13px;
    border-radius: 12px; background: #141416;
    display: flex; flex-direction: column; gap: 9px;
  }
  .hd {
    display: flex; align-items: center; gap: 6px;
    font-size: 11.5px; font-weight: 600; color: rgba(255, 255, 255, .9);
  }
  .code {
    margin-left: auto; padding: 2px 6px; border-radius: 6px;
    background: color-mix(in srgb, var(--accent) 18%, #141416);
    color: var(--accent); font-size: 10px; font-weight: 600;
  }
  .avatars { display: flex; align-items: center; gap: 6px; padding: 4px 0; }
  .av {
    width: 28px; height: 28px; border-radius: 50%;
    display: grid; place-items: center; font-size: 11px; font-weight: 700;
  }
  .a1 { background: var(--accent); color: rgba(0, 0, 0, .9); }
  .a2 { background: #2c2c34; color: #fff; }
  .a3 { background: rgba(255, 255, 255, .08); color: rgba(255, 255, 255, .6); }
  .eq { margin-left: auto; height: 20px; display: flex; align-items: flex-end; gap: 3px; }
  .bar { width: 3px; border-radius: 2px; background: var(--accent); }
  .sub { font-size: 11px; line-height: 1.35; color: rgba(255, 255, 255, .52); }

  .dev {
    display: flex; align-items: center; gap: 8px; height: 30px; padding: 0 9px;
    border-radius: 8px; background: rgba(255, 255, 255, .03);
    font-size: 12px; color: rgba(255, 255, 255, .82);
    transition: background-color .22s var(--ease);
  }
  .dev span { flex: 1; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .dev.on { background: #222227; color: #fff; font-weight: 500; }

  .mini-pill {
    display: flex; align-items: center; gap: 6px; padding: 5px 8px;
    border-radius: 7px; background: rgba(255, 255, 255, .05);
    font-size: 10.5px; color: rgba(255, 255, 255, .62);
  }

  @media (max-width: 560px) {
    .scene { flex-direction: column; gap: 10px; padding: 12px 14px; }
    .card { max-width: 100%; width: 100%; }
  }
</style>

<script lang="ts">
  // Animated mini-scene for Glyph's Plugins (.zip themes/extensions synced across
  // devices) and MCP AI Assistant integration.
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";

  let { s, still = false }: { s: number; still?: boolean } = $props();

  const CYCLE = 5.4;
  const phase = $derived(still ? 3.4 : s % CYCLE);
  const synced = $derived(still ? true : phase >= 2.1);
</script>

<div class="scene" aria-hidden="true">
  <div class="card">
    <div class="hd">
      <Icon name="puzzle" size={12} color="var(--accent)" />
      <span>{t("guide.plugins.title_card")}</span>
    </div>

    <div class="zip-row" class:done={synced}>
      <span class="ext mono">.zip</span>
      <div class="zm">
        <div class="zn">midnight-glass.zip</div>
        <div class="zs">{synced ? t("guide.plugins.synced") : t("guide.plugins.drop")}</div>
      </div>
      <Icon name={synced ? "check" : "download"} size={13} color={synced ? "var(--ok)" : "var(--accent)"} />
    </div>

    <div class="devs">
      <span class="d-chip"><Icon name="laptop" size={11} color="rgba(255,255,255,.7)" /> Desktop</span>
      <span class="line" class:on={synced}></span>
      <span class="d-chip"><Icon name="smartphone" size={11} color={synced ? "var(--accent)" : "rgba(255,255,255,.5)"} /> Phone</span>
    </div>
  </div>

  <div class="card">
    <div class="hd">
      <Icon name="bot" size={12} color="var(--accent)" />
      <span>{t("guide.plugins.ai_title")}</span>
      <span class="mono mcp">MCP</span>
    </div>

    <div class="prompt">"{t("guide.plugins.prompt")}"</div>

    <div class="tool-row">
      <Icon name="check" size={11} color="var(--ok)" />
      <span>{t("guide.plugins.result")}</span>
    </div>
  </div>
</div>

<style>
  .scene {
    width: 100%; height: 100%; padding: 16px 20px;
    display: flex; align-items: center; justify-content: center; gap: 14px;
  }
  .card {
    flex: 1; max-width: 265px; padding: 12px 13px;
    border-radius: 12px; background: #141416;
    display: flex; flex-direction: column; gap: 9px;
  }
  .hd { display: flex; align-items: center; gap: 6px; font-size: 11.5px; font-weight: 600; color: rgba(255, 255, 255, .9); }
  .mcp {
    margin-left: auto; padding: 2px 6px; border-radius: 5px;
    background: color-mix(in srgb, var(--accent) 18%, #141416);
    color: var(--accent); font-size: 10px; font-weight: 600;
  }

  .zip-row {
    display: flex; align-items: center; gap: 9px; padding: 8px 9px;
    border-radius: 9px; background: #0c0c0e;
    transition: background-color .22s var(--ease);
  }
  .zip-row.done { background: #1d1d22; }
  .ext {
    padding: 3px 6px; border-radius: 6px;
    background: color-mix(in srgb, var(--accent) 18%, #141416);
    color: var(--accent); font-size: 10px; font-weight: 700;
  }
  .zm { flex: 1; min-width: 0; }
  .zn { font-size: 12px; font-weight: 600; color: rgba(255, 255, 255, .9); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .zs { font-size: 10.5px; color: rgba(255, 255, 255, .5); }

  .devs { display: flex; align-items: center; gap: 6px; }
  .d-chip {
    display: inline-flex; align-items: center; gap: 5px; padding: 4px 8px;
    border-radius: 7px; background: rgba(255, 255, 255, .05);
    font-size: 11px; color: rgba(255, 255, 255, .78);
  }
  .line { flex: 1; height: 2px; border-radius: 1px; background: rgba(255, 255, 255, .14); transition: background-color .25s var(--ease); }
  .line.on { background: var(--accent); }

  .prompt {
    padding: 8px 10px; border-radius: 9px; background: #0c0c0e;
    font-size: 11.5px; line-height: 1.4; color: rgba(255, 255, 255, .86);
  }
  .tool-row {
    display: flex; align-items: center; gap: 6px; padding: 5px 8px;
    border-radius: 7px; background: rgba(74, 222, 128, .12);
    font-size: 11px; font-weight: 500; color: var(--ok);
  }

  @media (max-width: 560px) {
    .scene { flex-direction: column; gap: 10px; padding: 12px 14px; }
    .card { max-width: 100%; width: 100%; }
  }
</style>

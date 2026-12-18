<script lang="ts">
  // The server page: one choice instead of one question per feature. "With
  // the Glyph server" (the default) sends search, YouTube and the Taste engine
  // through the server; "Fully on its own" runs search, Taste and YouTube
  // on this device only. Each part can still be changed on its own later
  // (Settings > Playback > Search, Taste, YouTube). Same card look as the
  // speed page (PerfPicker).
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import Icon from "../../components/Icon.svelte";
  import { easeOut, k } from "./anim.svelte";
  let { s, w }: { s: number; w: number } = $props();

  const pw = $derived(Math.min(w - 24, 540));
  const compact = $derived(pw < 440);
  const alone = $derived(!!app.config.providers.local_search && app.config.taste?.server_collab === false);

  function pick(own: boolean) {
    app.setConfig((c) => {
      c.providers.local_search = own;
      if (!c.taste) c.taste = { enabled: true, server_collab: !own, metadata_enrichment: true };
      else c.taste.server_collab = !own;
      // The browser build cannot fetch YouTube itself, so it keeps its route.
      if (app.platform !== "web") c.providers.youtube_mode = own ? "local" : "server";
    });
  }
</script>

<div class="p">
  <div class="grid" class:compact style:width="{pw}px" style:opacity={easeOut(k(s, 0.05, 0.35))} role="radiogroup" aria-label={t("onboarding.server.title")}>
    {#each [false, true] as own (String(own))}
      {@const on = alone === own}
      {@const accent = on ? "var(--accent)" : "rgba(255,255,255,.55)"}
      {@const ink = on ? "rgba(255,255,255,.85)" : "rgba(255,255,255,.42)"}
      <button class="opt" class:on role="radio" aria-checked={on} onclick={() => pick(own)}>
        <div class="stage" aria-hidden="true">
          <div class="path">
            <Icon name="monitor" size={15} color={accent} />
            <span class="line"></span>
            {#if !own}
              <Icon name="server" size={15} color={accent} />
              <span class="line"></span>
            {/if}
            <Icon name="globe" size={15} color={ink} />
          </div>
          {#if !own}<span class="rec">{t("sp.perf.recommended")}</span>{/if}
        </div>
        <div class="meta">
          <span class="lbl">{own ? t("onboarding.server.own") : t("onboarding.server.with")}</span>
          <span class="hint">{own ? t("onboarding.server.own.hint") : t("onboarding.server.with.hint")}</span>
        </div>
      </button>
    {/each}
  </div>
  <div class="later" style:opacity={easeOut(k(s, 0.3, 0.4))}>
    <Icon name="settings" size={12} color="rgba(255,255,255,.5)" />
    <span>{t("onboarding.server.later")}</span>
  </div>
</div>

<style>
  .p { width: 100%; height: 100%; padding: 12px; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; }
  .grid { max-width: 100%; display: grid; grid-template-columns: repeat(2, 1fr); gap: 12px; }
  .grid.compact { gap: 10px; }
  .opt {
    display: flex; flex-direction: column; gap: 10px; padding: 12px;
    border-radius: var(--corner-control); background: #0b0b0b; border: 0; text-align: left; min-width: 0;
    transition: background-color .15s ease-out, transform .15s var(--ease);
  }
  .compact .opt { padding: 10px; gap: 8px; }
  .opt:hover { background: #18181b; }
  .opt.on { background: #26262b; }
  .opt:active { transform: scale(.985); }
  .stage {
    position: relative; height: 74px; border-radius: var(--corner-md); background: #050505;
    display: flex; align-items: center; justify-content: center;
  }
  .compact .stage { height: 64px; }
  .path { display: flex; align-items: center; gap: 6px; }
  .line { width: 22px; height: 2px; border-radius: 999px; background: rgba(255, 255, 255, .18); }
  .opt.on .line { background: color-mix(in srgb, var(--accent) 55%, transparent); }
  .rec {
    position: absolute; left: 8px; top: 6px; padding: 1px 6px; border-radius: var(--corner-sm);
    font-size: calc(10px * var(--k)); font-weight: 600; color: #000; background: var(--accent);
  }
  .meta { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .lbl { font-size: calc(13px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .78); }
  .opt.on .lbl { color: #fff; font-weight: 600; }
  .hint { font-size: calc(11.5px * var(--k)); line-height: 15px; color: rgba(255, 255, 255, .48); }
  .opt.on .hint { color: rgba(255, 255, 255, .68); }
  .later { display: flex; align-items: center; gap: 6px; font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .55); text-align: center; }
</style>

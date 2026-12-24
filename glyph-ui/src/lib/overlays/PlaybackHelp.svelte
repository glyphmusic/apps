<script lang="ts">
  import { eatTap } from "../ui.svelte";
  // Web player: "Glyph can't play here" (app.playbackHelp). The browser
  // blocks YouTube and the glyph-server backup gave no sound either, so the
  // app (which plays everything on the device, without our servers) is the
  // way out. Built like ConfirmDialog's panel:
  // w 380, p 20, radius 12, #161616, gap 14, title 16 semibold, body sm dim.
  // Escape or the backdrop closes it.
  import { scale } from "svelte/transition";
  import { glassFade } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import ErrorCode from "../components/ErrorCode.svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { ERROR_CODES } from "../errors";
  import { recentErrors } from "../recent-errors.svelte";
  import { getAppUrl } from "../web";

  let ok: HTMLDivElement | undefined = $state();
  $effect(() => { ok?.querySelector("button")?.focus(); recentErrors.record(ERROR_CODES.GX_WEB_001, t("playback_help.title")); });
  function close() { app.playbackHelp = false; }
  function getApp() { window.open(getAppUrl(), "_blank", "noopener"); close(); }
  function key(e: KeyboardEvent) { if (e.key === "Escape") { e.preventDefault(); close(); } }
</script>

<svelte:window onkeydown={key} />

<div class="layer" transition:glassFade|global={{ duration: 160 }}>
  <div class="tdim"></div>
  <div class="bd" onpointerdown={(e) => { if (e.target === e.currentTarget) { eatTap(); close(); } }} role="presentation">
    <div class="panel" data-part="dialog" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="alertdialog" aria-modal="true" aria-labelledby="playback-help-title" tabindex="-1">
      <div class="tt" id="playback-help-title">{t("playback_help.title")}</div>
      <div class="body">{t("playback_help.body")} <ErrorCode code={ERROR_CODES.GX_WEB_001} compact /></div>
      <div class="foot">
        <span class="flex1"></span>
        <Button onclick={close}>{t("playback_help.close")}</Button>
        <div class="ok" bind:this={ok}><Button kind="primary" onclick={getApp}>{t("web.get_app")}</Button></div>
      </div>
    </div>
  </div>
</div>

<style>
  .layer { position: fixed; inset: 0; z-index: 91; }
  .tdim { position: absolute; left: 0; right: 0; top: 0; height: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); pointer-events: none; }
  .bd { position: absolute; top: var(--titlebar-h); left: 0; right: 0; bottom: 0; padding-bottom: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); display: flex; align-items: center; justify-content: center; }
  .panel { width: 380px; max-width: calc(100vw - 32px); padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .body { font-size: var(--sm); line-height: 1.45; color: var(--dim); }
  .foot { display: flex; align-items: center; gap: 8px; }
  .flex1 { flex: 1; }
  .ok { display: flex; }
</style>

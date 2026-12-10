<script lang="ts">
  // Soft, dismissible prompt shown on Android when the installed APK variant
  // does not match the device (e.g. standard APK on a Xiaomi rear-screen phone,
  // or HyperOS APK on a phone without a Xiaomi rear screen).
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import Switch from "../components/Switch.svelte";
  import { backend } from "../api/backend";
  import { t } from "../i18n.svelte";

  const RELEASES_URL = "https://github.com/glyphmusic/apps/releases";
  const STORAGE_KEY = "glyph.variant_hint_dismissed";

  let { variant, onclose }: { variant: "hyperos" | "standard"; onclose: () => void } = $props();
  let never = $state(false);

  function close() {
    if (never) {
      try { localStorage.setItem(STORAGE_KEY, variant); } catch {}
    }
    onclose();
  }

  function download() {
    void backend().call("open_url", { url: RELEASES_URL });
    close();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") close();
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="layer" role="presentation" transition:fade|global={{ duration: 160 }} data-part="dialog" onclick={(e) => { if (e.target === e.currentTarget) close(); }}>
  <div class="panel" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="dialog" aria-modal="true" aria-labelledby="variant-prompt-title" tabindex="-1">
    <div class="tt" id="variant-prompt-title">{t(variant === "hyperos" ? "variant_prompt.hyperos_title" : "variant_prompt.standard_title")}</div>
    <div class="body">{t(variant === "hyperos" ? "variant_prompt.hyperos_body" : "variant_prompt.standard_body")}</div>
    <div class="never"><Switch on={never} onchange={(v) => (never = v)} label={t("update_prompt.never")} /></div>
    <div class="foot">
      <Button onclick={close}>{t("update_prompt.later")}</Button>
      <span class="flex1"></span>
      <Button kind="primary" onclick={download}>{t("variant_prompt.download")}</Button>
    </div>
  </div>
</div>

<style>
  .layer { position: fixed; inset: 0; z-index: 190; box-sizing: border-box; display: flex; align-items: center; justify-content: center; padding: 16px; background: rgba(0, 0, 0, .68); backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px); }
  .panel { width: min(380px, 100%); max-width: 100%; box-sizing: border-box; padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .body { font-size: var(--sm); line-height: 1.45; color: var(--dim); }
  .never { color: var(--dim); }
  .foot { display: flex; align-items: center; gap: 8px; }
  .flex1 { flex: 1; }
</style>

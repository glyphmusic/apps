<script lang="ts">
  // "Update Glyph" (app.outdated): the server takes this version no more
  // (its min_app_version, or a 426 answer). Covers the whole app, so nothing
  // half works, and cannot be closed. Built like ConfirmDialog's panel
  // (w 380, p 20, radius 12, #161616, gap 14, title 16 semibold, body sm
  // dim) with the update flow of Settings > About: "Update now" checks,
  // downloads and installs; then "Restart" (Android asks itself). Where
  // Glyph cannot update itself, "Download" opens the release page.
  import { svc } from "../service";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import ErrorCode from "../components/ErrorCode.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { restartApp } from "../restart.svelte";
  import { t, tf } from "../i18n.svelte";
  import { errText } from "../settings/util";
  import { ERROR_CODES, extractErrorCode, stripErrorCode } from "../errors";
  import { recentErrors } from "../recent-errors.svelte";
  import type { UpdateState } from "../settings/types";

  const DOWNLOAD_URL = $derived(svc("/download"));
  const o = $derived(app.outdated!);
  const android = $derived(app.platform === "android");
  const canSwitchLocal = $derived(app.platform !== "web");

  let busy = $state<"checking" | "installing" | null>(null);
  let progress = $state<[number, number] | null>(null);
  let installed = $state(false);
  let error = $state<string | null>(null);
  let page = $state<string | null>(null);

  async function update() {
    if (busy) return;
    error = null;
    busy = "checking";
    try {
      const s = await backend().call<UpdateState>("update_check", { manual: true });
      if (s?.kind !== "available" || s.downgrade) {
        // No newer version on this update channel: the download page has one.
        busy = null;
        page = DOWNLOAD_URL;
        void backend().call("open_url", { url: DOWNLOAD_URL });
        return;
      }
      if (!s.can_self_install) {
        busy = null;
        page = s.html_url || DOWNLOAD_URL;
        void backend().call("open_url", { url: page });
        return;
      }
      busy = "installing";
      progress = [0, 0];
      const poll = setInterval(async () => {
        const u = await backend().call<{ installing: [number, number] | null } | undefined>("update_state").catch(() => undefined);
        if (u?.installing) progress = u.installing;
      }, 700);
      try { await backend().call("update_install"); installed = true; }
      finally { clearInterval(poll); }
    } catch (e) {
      error = errText(e);
    }
    busy = null;
    progress = null;
  }
  const restart = () => restartApp("app");
  const openPage = () => backend().call("open_url", { url: page ?? DOWNLOAD_URL });

  async function switchToLocal() {
    if (busy) return;
    app.setConfig((c) => {
      c.server_url = "off";
      c.providers.local_search = true;
      c.providers.youtube_mode = "local";
    });
    app.outdated = null;
    try { await backend().call("retry_backend"); } catch {}
    app.toastInfo(t("outdated.switched_local"));
  }

  const line = $derived.by(() => {
    if (busy === "checking") return t("update.checking");
    if (busy === "installing" && progress) {
      const [d, n] = progress;
      return tf("update.downloading", { p: n > 0 ? Math.floor((d * 100) / n) : 0 });
    }
    if (installed) return t(android ? "update.android_confirm" : "update.installed");
    if (error) return tf("update.error", { e: stripErrorCode(error) });
    return null;
  });
  const errCode = $derived(error ? (extractErrorCode(error) ?? ERROR_CODES.GX_UPD_001) : null);
  $effect(() => {
    recentErrors.record(ERROR_CODES.GX_UPD_002, t("outdated.title"));
  });
  $effect(() => {
    if (error && errCode) recentErrors.record(errCode, stripErrorCode(error));
  });
</script>

<div class="layer" transition:fade|global={{ duration: 160 }}>
  <div class="panel" data-part="dialog" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="alertdialog" aria-modal="true" aria-labelledby="outdated-title" tabindex="-1">
    <div class="tt" id="outdated-title">{t("outdated.title")}</div>
    <div class="body">{o.min ? tf("outdated.body", { min: o.min, current: o.current }) : tf("outdated.body_any", { current: o.current })} <ErrorCode code={ERROR_CODES.GX_UPD_002} compact /></div>
    {#if line}<div class="line" class:err={!!error} class:ok={installed}>{line}{#if errCode} <ErrorCode code={errCode} compact />{/if}</div>{/if}
    <div class="foot">
      {#if page}
        <Button onclick={openPage}>{t("outdated.download")}</Button>
      {:else if canSwitchLocal}
        <Button onclick={switchToLocal} disabled={!!busy}>{t("outdated.local")}</Button>
      {/if}
      <span class="flex1"></span>
      {#if installed && !android}
        <Button kind="primary" onclick={restart}>{t("update.restart")}</Button>
      {:else}
        <Button kind="primary" onclick={update} disabled={!!busy}>{t("outdated.update")}</Button>
      {/if}
    </div>
  </div>
</div>

<style>
  .layer { position: fixed; inset: 0; z-index: 200; display: flex; align-items: center; justify-content: center; padding: 16px; background: rgba(0, 0, 0, .82); backdrop-filter: blur(14px); -webkit-backdrop-filter: blur(14px); }
  .panel { width: 380px; max-width: 100%; padding: 20px; border-radius: var(--corner-lg); background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .body { font-size: var(--sm); line-height: 1.45; color: var(--dim); }
  .line { font-size: var(--sm); color: rgba(255, 255, 255, .7); }
  .line.err { color: var(--warn); }
  .line.ok { color: var(--ok); }
  .foot { display: flex; align-items: center; gap: 8px; }
  .flex1 { flex: 1; }
</style>

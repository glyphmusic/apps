<script lang="ts">
  // Soft, dismissible update prompt shown once per new version (and when
  // clicking the update badge). Uses the same 1-click download/install flow
  // as Outdated.svelte without blocking the app.
  import { svc } from "../service";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import ReleaseNotes from "../components/ReleaseNotes.svelte";
  import Switch from "../components/Switch.svelte";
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
  const u = $derived(app.update!);
  const version = $derived(u.version.replace(/^v/, ""));
  const android = $derived(app.platform === "android");

  let busy = $state<"checking" | "installing" | null>(null);
  let progress = $state<[number, number] | null>(null);
  let installed = $state(false);
  let error = $state<string | null>(null);
  let page = $state<string | null>(null);

  $effect(() => {
    if (u.installed) installed = true;
  });

  function close() {
    if (busy) return;
    app.dismissUpdatePrompt();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") close();
  }

  async function update() {
    if (busy) return;
    error = null;
    busy = "checking";
    try {
      const s = await backend().call<UpdateState>("update_check", { manual: true });
      if (s?.kind !== "available" || s.downgrade) {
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
        const st = await backend().call<{ installing: [number, number] | null } | undefined>("update_state").catch(() => undefined);
        if (st?.installing) progress = st.installing;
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
    if (error && errCode) recentErrors.record(errCode, stripErrorCode(error));
  });
</script>

<svelte:window onkeydown={onKey} />

<div class="layer" role="presentation" transition:fade|global={{ duration: 160 }} onclick={(e) => { if (e.target === e.currentTarget) close(); }}>
  <div class="panel" data-part="dialog" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="dialog" aria-modal="true" aria-labelledby="update-prompt-title" tabindex="-1">
    <div class="tt" id="update-prompt-title">{tf("update_prompt.title", { v: version })}</div>
    <div class="body">{t("update_prompt.body")}</div>
    {#if u.notes?.trim()}
      <div class="wn">
        <div class="wn-head">{t("update.whats_new")}</div>
        <ReleaseNotes notes={u.notes} />
      </div>
    {/if}
    <div class="never"><Switch on={app.updatePromptOff} onchange={(v) => app.setUpdatePromptOff(v)} label={t("update_prompt.never")} /></div>
    {#if line}<div class="line" class:err={!!error} class:ok={installed}>{line}{#if errCode} <ErrorCode code={errCode} compact />{/if}</div>{/if}
    <div class="foot">
      {#if page}
        <Button onclick={openPage}>{t("outdated.download")}</Button>
      {:else}
        <Button onclick={close} disabled={!!busy}>{t("update_prompt.later")}</Button>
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
  .layer { position: fixed; inset: 0; z-index: 190; display: flex; align-items: center; justify-content: center; padding: 16px; background: rgba(0, 0, 0, .68); backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px); }
  .panel { width: 380px; max-width: 100%; padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .body { font-size: var(--sm); line-height: 1.45; color: var(--dim); }
  .wn { display: flex; flex-direction: column; gap: 8px; }
  .wn-head { font-size: var(--sm); font-weight: 600; color: rgba(255, 255, 255, .85); }
  .line { font-size: var(--sm); color: rgba(255, 255, 255, .7); }
  .line.err { color: var(--warn); }
  .line.ok { color: var(--ok); }
  .never { color: var(--dim); }
  .foot { display: flex; align-items: center; gap: 8px; }
  .flex1 { flex: 1; }
</style>

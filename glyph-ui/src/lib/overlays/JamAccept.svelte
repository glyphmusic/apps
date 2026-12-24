<script lang="ts">
  // Someone shared a Jam invite link or code: the Jam panel opens in the
  // background while this dialog asks whether to join. Escape closes, Enter joins.
  import { scale } from "svelte/transition";
  import { glassFade } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t } from "../i18n.svelte";
  import { eatTap, tip } from "../ui.svelte";
  import { jam, join as joinJam } from "../jam.svelte";

  const code = jam.accept!;
  const bodyParts = $derived(t("jam.accept.body").split("{code}"));
  let failed = $state<string | null>(app.account ? null : t("jam.sign_in"));
  let busy = $state(false);
  let copied = $state(false);
  let copiedTimer = 0;

  async function copyCode() {
    try {
      await navigator.clipboard.writeText(code);
    } catch {
      try { await backend().call("copy_text", { text: code }); } catch { return; }
    }
    copied = true;
    clearTimeout(copiedTimer);
    copiedTimer = window.setTimeout(() => (copied = false), 1600);
  }

  function close(hidePanel = false) {
    jam.accept = null;
    if (hidePanel && !jam.state && !jam.waiting) {
      app.jamOpen = false;
      app.showDevices = false;
    }
  }

  async function accept() {
    if (!app.account || busy) return;
    busy = true;
    failed = null;
    jam.error = null;
    try {
      await joinJam(code);
      if (jam.error) {
        failed = jam.error;
      } else {
        close(false);
      }
    } finally {
      busy = false;
    }
  }

  function key(e: KeyboardEvent) {
    if (e.key === "Escape") { e.preventDefault(); close(true); }
    else if (e.key === "Enter" && app.account && !failed) { e.preventDefault(); void accept(); }
  }
</script>

<svelte:window onkeydown={key} />

<div class="layer" transition:glassFade|global={{ duration: 160 }}>
  <div class="tdim"></div>
  <div class="bd" onpointerdown={(e) => { if (e.target === e.currentTarget) { eatTap(); close(true); } }} role="presentation">
    <div class="panel" data-part="dialog" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="dialog" aria-label={t("jam.accept.title")} tabindex="-1">
      <div class="tt">{t("jam.accept.title")}</div>
      <div class="body">
        {#if failed}{failed}
        {:else}
          {bodyParts[0]}<span class="code-chip"><span class="code-val mono">{code}</span><button type="button" class="copy-btn" class:copied aria-label={t(copied ? "jam.copied" : "jam.copy")} use:tip={t(copied ? "jam.copied" : "jam.copy")} onclick={copyCode}><Icon name={copied ? "check" : "copy"} size={12} color={copied ? "var(--accent)" : "currentColor"} /></button></span>{bodyParts.slice(1).join("")}
        {/if}
      </div>
      <div class="foot">
        <span class="flex1"></span>
        {#if app.account && !failed}
          <Button onclick={() => close(true)}>{t("collab.decline")}</Button>
          <Button kind="primary" disabled={busy} onclick={accept}>{t("jam.join")}</Button>
        {:else}
          <Button onclick={() => close(true)}>{t("common.close")}</Button>
        {/if}
      </div>
    </div>
  </div>
</div>

<style>
  .layer { position: fixed; inset: 0; z-index: 90; }
  .tdim { position: absolute; left: 0; right: 0; top: 0; height: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); pointer-events: none; }
  .bd { position: absolute; top: var(--titlebar-h); left: 0; right: 0; bottom: 0; padding-bottom: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); display: flex; align-items: center; justify-content: center; }
  .panel { width: 380px; max-width: calc(100vw - 32px); padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); overflow-wrap: anywhere; }
  .body { font-size: var(--sm); line-height: 1.65; color: var(--dim); }
  .code-chip { display: inline-flex; align-items: center; gap: 4px; padding: 2px 2px 2px 7px; border-radius: 6px; background: rgba(255, 255, 255, .09); vertical-align: baseline; line-height: 1.2; }
  .code-val { font-size: calc(12.5px * var(--k)); font-weight: 600; letter-spacing: 0.06em; color: rgba(255, 255, 255, .95); user-select: all; }
  .copy-btn { width: 20px; height: 20px; border-radius: 5px; display: inline-flex; align-items: center; justify-content: center; color: var(--dim); transition: background-color .14s ease-out, color .14s ease-out, transform .12s ease-out; }
  .copy-btn:hover { background: rgba(255, 255, 255, .1); color: #fff; }
  .copy-btn:active { transform: scale(0.92); }
  .copy-btn.copied { color: var(--accent); }
  .foot { display: flex; align-items: center; gap: 8px; }
</style>

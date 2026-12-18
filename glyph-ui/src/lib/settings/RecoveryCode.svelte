<script lang="ts">
  import SwapText from "../components/SwapText.svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import { ac } from "./account-state.svelte";
  import * as A from "./account-state.svelte";
  import { copyText } from "./util";
  const ICON = "rgba(255,255,255,.6)";
  const shownCode = $derived(ac.recoveryVisible ? ac.recovery : ac.recovery?.replace(/./g, (c) => (c === "-" ? "-" : "•")));
</script>

  {#if ac.recovery && ac.recoveryHandle === app.account?.handle}
    <div class="rc">
      <button class="mono codebox rcc" class:shown={ac.recoveryVisible} onclick={() => (ac.recoveryVisible = true)}>
        <span class="rct">{shownCode}</span>
        {#if !ac.recoveryVisible}<span class="rcs">{t("account.recovery.reveal")}</span>{/if}
      </button>
      <div class="rcf">
        <span class="once">{t("account.recovery.once")}</span>
        <Button onclick={() => (ac.recoveryVisible = !ac.recoveryVisible)}><SwapText text={ac.recoveryVisible ? t("account.recovery.hide") : t("account.recovery.show")} /><Icon name={ac.recoveryVisible ? "eye-off" : "eye"} size={14} color={ICON} /></Button>
        <Button onclick={() => A.copyRecovery(copyText)}>{t("account.recovery.copy")}<Icon name="copy" size={14} color={ICON} /></Button>
        <Button onclick={A.downloadRecovery}>{t("account.recovery.download")}<Icon name="download" size={14} color={ICON} /></Button>
      </div>
    </div>
  {/if}

<style>
  .codebox { margin: 8px 0; padding: 14px 0; display: flex; justify-content: center; border-radius: var(--corner-md); border: 1px dashed rgba(255, 255, 255, .25); font-size: calc(24px * var(--k)); color: #fff; }
  .rc { display: flex; flex-direction: column; }
  .rcc { padding-inline: 8px; flex-direction: column; align-items: center; gap: 4px; font-size: min(calc(22px * var(--k)), 5.2vw); color: rgba(255, 255, 255, .55); transition: background-color .12s; }
  .rcc:not(.shown):hover { background: rgba(255, 255, 255, .03); }
  .rcc.shown { color: #fff; cursor: default; }
  .rcs { font-family: var(--font); font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .5); }
  .rcf { justify-content: center; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .once { flex: 1 1 100%; font-size: calc(12.5px * var(--k)); color: var(--warn); }
  .rct { max-width: 100%; overflow-wrap: anywhere; }
</style>

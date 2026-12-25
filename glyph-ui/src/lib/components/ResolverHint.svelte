<script lang="ts">
  // r-dlp and yt-dlp are not part of the app download. Without one of them this
  // computer cannot look up imported songs on YouTube, so the import dialogs
  // say so and install the chosen one with a click.
  import { onMount } from "svelte";
  import { slide } from "svelte/transition";
  import Button from "./Button.svelte";
  import Icon from "./Icon.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { onWeb } from "../web";
  import { errText, onPhone } from "../settings/util";
  import type { RdlpStatus, YtDlpStatus } from "../settings/types";
  import { t, tf } from "../i18n.svelte";

  let missing = $state(false);
  let busy = $state(false);
  const tool = $derived(app.config.providers.extractor === "yt_dlp" ? "ytdlp" : "rdlp");

  onMount(async () => {
    if (onWeb() || onPhone()) return;
    // A check that fails says nothing about what is installed: no hint then.
    const [r, y] = await Promise.all([
      backend().call<RdlpStatus>("rdlp_status", { force: false }).catch(() => null),
      backend().call<YtDlpStatus>("ytdlp_status", { force: false }).catch(() => null),
    ]);
    missing = !!r && !!y && !r.version && !y.version && (tool === "ytdlp" ? y : r).can_install;
  });

  async function install() {
    if (busy) return;
    busy = true;
    const name = tool;
    try {
      const s = await backend().call<{ version?: string | null }>(`${name}_install`);
      app.toastInfo(tf(`${name}.installed`, { v: s?.version ?? "" }));
      missing = false;
    } catch (e) { app.toastProblem(tf(`${name}.install_error`, { e: errText(e) })); }
    busy = false;
  }
</script>

{#if missing}
  <div class="rh" transition:slide={{ duration: 160 }}>
    <span class="ii"><Icon name="info" size={13} color="rgba(255,255,255,.6)" /></span>
    <span class="tx">{t("import.resolver_missing")}</span>
    <Button icon="download" disabled={busy} onclick={install}>{busy ? t(`${tool}.installing_short`) : t(`${tool}.install`)}</Button>
  </div>
{/if}

<style>
  .rh { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 10px; padding: 10px 12px; border-radius: 8px; background: rgba(255, 255, 255, .05); font-size: var(--xs); line-height: 1.45; color: rgba(255, 255, 255, .8); }
  .ii { flex: none; align-self: flex-start; padding-top: 2px; }
  .tx { flex: 1 1 180px; min-width: 0; }
</style>

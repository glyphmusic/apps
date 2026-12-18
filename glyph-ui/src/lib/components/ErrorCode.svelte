<script lang="ts">
  // Inline error code accent + Help link per PLANS.md & DESIGN.md:
  // displays lowercase mono (`gx-play-012`); clicking copies the code,
  // and "Help" opens `https://errors.glyph.my/gx-play-012`.
  import { scale } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { t } from "../i18n.svelte";
  import { displayErrorCode, errorDocsUrl, normalizeErrorCode } from "../errors";
  import { copyText, openUrl } from "../settings/util";

  let { code, compact = false, separator = true }: {
    code: string;
    compact?: boolean;
    separator?: boolean;
  } = $props();

  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | null = null;

  const norm = $derived(normalizeErrorCode(code) ?? code.trim().toUpperCase());
  const lower = $derived(displayErrorCode(norm));

  async function onCopy(e: MouseEvent) {
    e.stopPropagation();
    e.preventDefault();
    const ok = await copyText(norm);
    if (ok) {
      copied = true;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => (copied = false), 1500);
    }
  }

  function onHelp(e: MouseEvent) {
    e.stopPropagation();
    e.preventDefault();
    void openUrl(errorDocsUrl(norm));
  }
</script>

<span class="gx-wrap" class:compact>
  {#if separator}<span class="gx-sep" aria-hidden="true">·</span>{/if}
  <button
    type="button"
    class="gx-code mono"
    onclick={onCopy}
    title={copied ? t("error.code.copied") : t("error.code.copy")}
    aria-label={copied ? t("error.code.copied") : `${t("error.code.copy")}: ${lower}`}
  >
    {#if copied}<span class="gx-ck" transition:scale={{ duration: 140, start: 0.6 }}><Icon name="check" size={11} color="var(--ok)" /></span>{/if}
    <span>{lower}</span>
  </button>
  <button
    type="button"
    class="gx-help"
    onclick={onHelp}
    title={errorDocsUrl(norm)}
  >{t("error.help")}</button>
</span>

<style>
  .gx-wrap { display: inline-flex; align-items: center; gap: 6px; flex: none; vertical-align: baseline; }
  .gx-wrap.compact { gap: 5px; }
  .gx-sep { color: rgba(255, 255, 255, .3); font-size: calc(12.5px * var(--k)); user-select: none; }
  .gx-code {
    display: inline-flex; align-items: center; gap: 4px;
    height: 22px; padding: 0 6px; border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .07);
    color: rgba(255, 255, 255, .82);
    font-size: calc(11.5px * var(--k)); line-height: 1;
    cursor: pointer; user-select: text;
    transition: background-color .12s, color .12s;
  }
  .gx-code:hover { background: rgba(255, 255, 255, .13); color: #fff; }
  .gx-ck { display: inline-flex; align-items: center; }
  .gx-help {
    display: inline-flex; align-items: center;
    height: 22px; padding: 0 6px; border-radius: var(--corner-control);
    color: var(--accent);
    font-size: calc(12px * var(--k)); font-weight: 500; line-height: 1;
    cursor: pointer;
    transition: background-color .12s, color .12s;
  }
  .gx-help:hover { background: rgba(255, 255, 255, .08); }
</style>

<script lang="ts">
  import SwapText from "./SwapText.svelte";
  // An error shown as a calm card instead of a raw line of text: no icon,
  // just a plain title and sentence, the technical details folded
  // away (copyable), and buttons to try again or go back.
  import { fade, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "./Icon.svelte";
  import Button from "./Button.svelte";
  import ErrorCode from "./ErrorCode.svelte";
  import { t } from "../i18n.svelte";
  import { extractErrorCode, normalizeErrorCode } from "../errors";
  import { recentErrors } from "../recent-errors.svelte";

  let { title, body, detail = "", code, onretry, onback, compact = false }: {
    title: string; body: string; detail?: string; code?: string; onretry?: () => void; onback?: () => void; compact?: boolean;
  } = $props();

  const resolvedCode = $derived(normalizeErrorCode(code) ?? extractErrorCode(detail) ?? extractErrorCode(body));
  $effect(() => {
    if (resolvedCode) recentErrors.record(resolvedCode, title);
  });

  let open = $state(false);
  let copied = $state(false);
  async function copy() {
    try { await navigator.clipboard.writeText(detail); copied = true; setTimeout(() => (copied = false), 1600); } catch { /* no clipboard */ }
  }
</script>

<div class="card" class:compact role="alert" out:fade={{ duration: 140 }}>
  <h2>{title}</h2>
  <p>{body}</p>
  {#if resolvedCode}<div class="ec"><ErrorCode code={resolvedCode} separator={false} /></div>{/if}
  <div class="btns">
    {#if onretry}<Button kind="primary" icon="refresh-cw" onclick={onretry}>{t("common.retry")}</Button>{/if}
    {#if onback}<Button onclick={onback} icon="arrow-left">{t("common.back")}</Button>{/if}
  </div>
  {#if detail}
    <button class="tog" onclick={() => (open = !open)} aria-expanded={open}>
      {t("error.details")}<span class="chev" class:open><Icon name="chevron-down" size={14} /></span>
    </button>
    {#if open}
      <div class="det" transition:slide={{ duration: 180, easing: cubicOut }}>
        <pre class="mono">{detail}</pre>
        <button class="cp" onclick={copy}><Icon name={copied ? "check" : "copy"} size={14} /><SwapText text={copied ? t("error.copied") : t("error.copy")} /></button>
      </div>
    {/if}
  {/if}
</div>

<style>
  .card { box-sizing: border-box; width: 440px; max-width: calc(100vw - 32px); min-width: 0; padding: 28px; border-radius: var(--corner-lg); background: #141414; display: flex; flex-direction: column; align-items: center; gap: 10px; text-align: center; animation: rise-in .3s var(--ease) both; }
  .card.compact { background: #141414; }
  h2 { margin: 0; font-size: calc(17px * var(--k)); font-weight: 600; color: var(--text); }
  p { margin: 0; max-width: 360px; font-size: var(--md); line-height: 1.45; color: var(--dim); }
  .btns { display: flex; gap: 8px; margin-top: 8px; }
  .btns:empty { display: none; }
  .tog { margin-top: 6px; display: inline-flex; align-items: center; gap: 4px; font-size: var(--sm); color: var(--faint); transition: color .12s; }
  .tog:hover { color: var(--dim); }
  .chev { display: inline-flex; transition: transform .2s var(--ease); }
  .chev.open { transform: rotate(180deg); }
  .det { width: 100%; min-width: 0; max-width: 100%; display: flex; flex-direction: column; gap: 8px; align-items: flex-end; }
  pre { box-sizing: border-box; width: 100%; min-width: 0; max-width: 100%; max-height: 160px; margin: 0; padding: 10px 12px; overflow: auto; border-radius: var(--corner-md); background: rgba(255, 255, 255, .05); font-size: calc(11.5px * var(--k)); line-height: 1.5; color: var(--dim); text-align: left; white-space: pre-wrap; word-break: break-word; user-select: text; }
  .cp { display: inline-flex; align-items: center; gap: 6px; height: 28px; padding: 0 10px; border-radius: var(--corner-control); font-size: var(--sm); color: var(--dim); transition: background-color .12s, color .12s; }
  .cp:hover { background: rgba(255, 255, 255, .06); color: var(--text); }
  /* Phones: no box, just a calm screen, with big buttons a thumb can hit and
     the details tucked away below them. */
  :global(html.compact) .card { box-sizing: border-box; width: 100%; max-width: min(420px, 100%); min-width: 0; padding: 16px 8px; gap: 6px; background: none; border-radius: 0; }
  :global(html.compact) h2 { font-size: calc(20px * var(--k)); font-weight: 700; }
  :global(html.compact) p { font-size: calc(15px * var(--k)); }
  :global(html.compact) .btns { align-self: stretch; flex-direction: column; gap: 8px; margin-top: 12px; }
  :global(html.compact) .btns :global(.btn) { width: 100%; height: 46px; justify-content: center; border-radius: var(--corner-control); font-size: calc(15px * var(--k)); }
  :global(html.compact) .tog { margin-top: 2px; min-height: 36px; }
  :global(html.compact) .det { align-items: stretch; gap: 6px; }
  :global(html.compact) pre { max-height: 34vh; padding: 12px 14px; border-radius: var(--corner-md); font-size: calc(12px * var(--k)); white-space: pre; overflow-wrap: normal; word-break: normal; }
  :global(html.compact) .cp { height: 40px; justify-content: center; border-radius: var(--corner-control); background: rgba(255, 255, 255, .05); font-size: calc(14px * var(--k)); }
  /* Narrow browser windows that are not in the phone layout: less padding. */
  @media (max-width: 520px) { .card { padding: 22px 18px; } }
</style>

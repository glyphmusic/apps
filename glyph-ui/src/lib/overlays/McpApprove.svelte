<script lang="ts">
  // An AI assistant asks for access (OAuth sign-in through the server): the
  // user compares the code with the browser page and allows or declines
  // (controls.rs mcp_approval). A centred dialog on the computer, a bottom
  // sheet on phones (same build as FeedbackModal). Tapping outside or pulling
  // the sheet down does not decline; the request stays until answered, or
  // until it is answered on another device or expires (then it closes here).
  import { scale } from "svelte/transition";
  import { glassFade, scrim } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import Button from "../components/Button.svelte";
  import { answerMcp, mcpq } from "../settings/plugin-events.svelte";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { drag, sheetIn, sheetOut } from "../compact/cstate.svelte";

  const a = $derived(mcpq.approvals[0]);
  const compact = $derived(app.compact);
  // The sheet gives a little when pulled, then springs back: it only closes
  // with an answer.
  let pull = $state(0);
</script>

{#snippet sheet(a: { id: string; client: string; code: string })}
  <div class="bs-grab" use:drag={{ axis: "y", move: (_, dy) => (pull = Math.min(40, Math.max(0, dy) * 0.25)), end: () => (pull = 0) }}>
    <span class="hdl"></span>
    <div class="title">{tf("mcp.approve.title", { client: a.client })}</div>
  </div>
  <div class="bs-body">
    <div class="code mono">{a.code}</div>
    <div class="hint">{t("mcp.approve.short")}</div>
  </div>
  <div class="bs-foot">
    <button class="act sec" onclick={() => answerMcp(a.id, false)}>{t("mcp.approve.deny")}</button>
    <button class="act pri" onclick={() => answerMcp(a.id, true)}>{t("mcp.approve.allow")}</button>
  </div>
{/snippet}

{#snippet body(a: { id: string; client: string; code: string })}
  <div class="head">
    <Icon name="bot" size={20} color="var(--accent)" />
    <div class="tt">{tf("mcp.approve.title", { client: a.client })}</div>
    <IconButton name="x" size={18} onclick={() => answerMcp(a.id, false)} />
  </div>
  <div class="body">{t("mcp.approve.body")}</div>
  <div class="col">
    <div class="code mono">{a.code}</div>
    <div class="hint">{t("mcp.approve.hint")}</div>
  </div>
  <div class="foot">
    <span class="flex1"></span>
    <Button onclick={() => answerMcp(a.id, false)}>{t("mcp.approve.deny")}</Button>
    <Button kind="primary" onclick={() => answerMcp(a.id, true)}>{t("mcp.approve.allow")}</Button>
  </div>
{/snippet}

{#if a}
  {#if compact}
    <div class="bs-dim" transition:scrim|global={{ duration: 180 }} onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")} role="presentation">
      <div class="bs-panel" style:transform="translateY({pull}px)" class:settle={pull === 0} in:sheetIn|global={{ duration: 340 }} out:sheetOut|global={{ duration: 210 }} role="alertdialog" aria-modal="true" tabindex="-1">
        {@render sheet(a)}
      </div>
    </div>
  {:else}
    <div class="layer" transition:glassFade|global={{ duration: 160 }}>
      <div class="tdim"></div>
      <div class="bd">
        <div class="panel" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="alertdialog" tabindex="-1">
          {@render body(a)}
        </div>
      </div>
    </div>
  {/if}
{/if}

<style>
  .layer { position: fixed; inset: 0; z-index: 92; }
  .tdim { position: absolute; left: 0; right: 0; top: 0; height: var(--titlebar-h); background: rgb(0 0 0 / calc(.55 * var(--rg-enter, 1))); pointer-events: none; }
  .bd { position: absolute; top: var(--titlebar-h); left: 0; right: 0; bottom: 0; padding-bottom: var(--titlebar-h); background: rgb(0 0 0 / calc(.55 * var(--rg-enter, 1))); display: flex; align-items: center; justify-content: center; }
  .panel { width: 460px; max-width: calc(100vw - 32px); padding: 24px; border-radius: 12px; background: #171717; display: flex; flex-direction: column; gap: 18px; }

  /* phone sheet (AddShared bs-*) */
  .bs-dim { position: fixed; inset: 0; z-index: 92; background: rgba(0, 0, 0, .55); }
  .bs-panel { position: absolute; left: 0; right: 0; bottom: 0; max-height: min(82vh, calc(100vh - var(--safe-top, env(safe-area-inset-top)) - 16px)); max-width: var(--sheet-max); margin-inline: auto; border-radius: 16px 16px 0 0; border-top: 1px solid rgba(255, 255, 255, .08); background: hsl(0 0% 8%); box-shadow: 0 -12px 40px rgba(0, 0, 0, .6); padding-bottom: max(10px, var(--safe-bottom, env(safe-area-inset-bottom))); display: flex; flex-direction: column; overflow: hidden; }
  .bs-panel.settle { transition: transform .24s var(--ease); }
  .bs-grab { flex: none; touch-action: none; padding: 0 10px 10px; border-bottom: 1px solid rgba(255, 255, 255, .07); }
  .hdl { display: block; width: 36px; height: 4px; margin: 10px auto 6px; border-radius: 2px; background: rgba(255, 255, 255, .25); }
  .title { padding: 2px 6px 0; font-size: calc(16px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .95); }
  .bs-body { flex: 0 1 auto; min-height: 0; overflow-y: auto; padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
  .bs-body .hint { text-align: center; }
  .bs-foot { flex: none; padding: 10px 14px 4px; border-top: 1px solid rgba(255, 255, 255, .07); display: flex; align-items: center; gap: 10px; }
  .act { flex: 1; height: 46px; border-radius: 12px; font-size: calc(15px * var(--k)); font-weight: 700; text-align: center; transition: transform .14s var(--ease), background-color .12s ease-out; }
  .act:active { transform: scale(.98); }
  .act.pri { background: #fff; color: #000; }
  .act.sec { background: #202022; color: rgba(255, 255, 255, .9); }
  .act.sec:active { background: #2c2c30; }

  .head { display: flex; align-items: center; gap: 10px; }
  .tt { flex: 1; font-size: calc(20px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .95); }
  .body { font-size: calc(14px * var(--k)); line-height: 1.45; color: rgba(255, 255, 255, .7); }
  .col { display: flex; flex-direction: column; gap: 8px; }
  .code { height: 64px; display: flex; align-items: center; justify-content: center; border-radius: 8px; background: rgba(255, 255, 255, .07); font-size: calc(26px * var(--k)); font-weight: 700; color: var(--accent); }
  .hint { font-size: var(--sm); color: rgba(255, 255, 255, .45); }
  .foot { display: flex; align-items: center; gap: 8px; }
  .flex1 { flex: 1; }
  .mono { font-family: var(--mono, ui-monospace, monospace); }
</style>

<script lang="ts">
  import Icon from "../../components/Icon.svelte";
  import SwapText from "../../components/SwapText.svelte";
  import LyricsOptions from "./LyricsOptions.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { tip } from "../../ui.svelte";
  import { drop, smoothSize } from "../../motion";
  import { offset, shiftOffset } from "./lyrics-state.svelte";

  let { inline = false }: { inline?: boolean } = $props();
  const l = $derived(app.lyrics.lyrics);
  const off = $derived(offset());
  let open = $state(false);

  $effect(() => { void app.lyrics.key; open = false; });

  function onKey(e: KeyboardEvent) {
    if (open && e.key === "Escape") { e.stopPropagation(); open = false; }
  }
  function stop(e: Event) { e.stopPropagation(); }
</script>

<svelte:window onkeydown={onKey} />

{#if l && !app.lyrics.loading}
  {#if open}
    <div
      class="backdrop"
      onpointerdown={(e) => { e.stopPropagation(); e.preventDefault(); }}
      onmousedown={(e) => { e.stopPropagation(); e.preventDefault(); }}
      onclick={(e) => { e.stopPropagation(); e.preventDefault(); open = false; }}
      oncontextmenu={(e) => { e.stopPropagation(); e.preventDefault(); open = false; }}
      role="presentation"
    ></div>
  {/if}
  <div class="optw" class:open class:inline>
    <div class="grp" use:smoothSize={{ axis: "x", duration: inline ? 0 : 260 }}>
      <button
        class="ob"
        class:open
        type="button"
        use:tip={open ? undefined : t("lyrics.tip.source")}
        onpointerdown={stop}
        onmousedown={stop}
        onclick={(e) => { e.stopPropagation(); open = !open; }}
      >
        <Icon name="sliders-horizontal" size={13} />
        <SwapText wrap text={l.source ?? ""} />
        {#if !inline && off !== 0}<span class="of mono">{off >= 0 ? "+" : "-"}{(Math.abs(off) / 1000).toFixed(1)}s</span>{/if}
        <Icon name="chevron-down" size={13} />
      </button>
      {#if inline && l.synced}
        <span class="sep" aria-hidden="true"></span>
        <div class="timing" onpointerdown={stop} onmousedown={stop} onclick={stop} role="presentation">
          <button type="button" class="tb" aria-label={t("lyrics.tip.earlier")} use:tip={t("lyrics.tip.earlier")} onclick={() => shiftOffset(-100)}><Icon name="minus" size={12} /></button>
          <span class="of mono" use:tip={t("lyrics.timing")}>{off >= 0 ? "+" : "-"}{(Math.abs(off) / 1000).toFixed(1)}s</span>
          <button type="button" class="tb" aria-label={t("lyrics.tip.later")} use:tip={t("lyrics.tip.later")} onclick={() => shiftOffset(100)}><Icon name="plus" size={12} /></button>
        </div>
      {/if}
    </div>
    {#if open}<div class="pop" class:center={inline} use:smoothSize={{ axis: "y" }} in:drop={{ duration: 180 }} out:drop={{ duration: 130 }}><LyricsOptions {l} onclose={() => (open = false)} /></div>{/if}
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; z-index: 29; }
  .optw { position: relative; z-index: 1; }
  .optw.open { z-index: 30; }
  .grp { display: inline-flex; align-items: center; gap: 4px; }
  .ob {
    display: flex; align-items: center; gap: 6px; height: 34px; padding: 0 10px 0 12px;
    border-radius: var(--corner-control); background: #1e1e20;
    font-size: calc(12.5px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .88);
    transition: background-color .14s ease-out, color .14s ease-out;
  }
  .optw.inline .ob { height: 28px; padding: 0 8px; border-radius: var(--corner-control); background: transparent; }
  .ob:hover, .ob.open { background: #2a2a2e; color: #fff; }
  .optw.inline .ob:hover, .optw.inline .ob.open { background: rgba(255, 255, 255, .10); }
  .ob :global(.ic) { color: rgba(255, 255, 255, .65); transition: color .14s ease-out, transform .14s var(--ease); }
  .ob:hover :global(.ic), .ob.open :global(.ic) { color: #fff; }
  .ob :global(.ic:last-child) { color: rgba(255, 255, 255, .5); }
  .ob.open :global(.ic:last-child) { transform: rotate(180deg); color: rgba(255, 255, 255, .8); }
  .sep { width: 1px; height: 14px; background: rgba(255, 255, 255, .12); margin: 0 2px; }
  .timing { display: inline-flex; align-items: center; gap: 2px; }
  .tb { width: 24px; height: 24px; border-radius: var(--corner-control); display: grid; place-items: center; color: rgba(255, 255, 255, .65); transition: background-color .12s, color .12s; }
  .tb:hover { background: rgba(255, 255, 255, .10); color: #fff; }
  .of { font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .72); min-width: 38px; text-align: center; }
  .pop { position: absolute; z-index: 31; top: 40px; right: 0; white-space: normal; }
  .pop.center { top: 36px; left: 50%; right: auto; translate: -50% 0; }
</style>

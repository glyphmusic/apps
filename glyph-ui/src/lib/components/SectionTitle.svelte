<script lang="ts">
  // widgets/buttons.rs heading (24 bold) and section_title (18 px icon, lg
  // semibold, gap 10). Both sit on the background: adaptive ink.
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import { ink } from "../ui.svelte";
  import { iconOv } from "../icon-overrides.svelte";
  import { hasFill } from "../icons";
  // `accent`: phrases ("for you", several split by "|"); the first one found
  // in the title is drawn in the accent colour.
  let { icon, title, heading = false, accent, suffix, children }: { suffix?: Snippet; icon?: string; title: string; heading?: boolean; accent?: string; children?: Snippet } = $props();
  const parts = $derived.by(() => {
    const low = title.toLocaleLowerCase();
    for (const p of accent?.split("|") ?? []) {
      const i = p ? low.indexOf(p.toLocaleLowerCase()) : -1;
      if (i >= 0) return [title.slice(0, i), title.slice(i, i + p.length), title.slice(i + p.length)];
    }
    return null;
  });
</script>

{#if heading}
  <h1 class="hd" data-part="heading" use:ink>{#if children}{@render children()}{:else}{title}{/if}</h1>
{:else}
  <div class="row">
    <h2 class="sec" class:selectable={!!suffix} data-part="section-title" use:ink>
      {#if icon}<Icon name={iconOv.style === "filled" && hasFill(icon) ? `${icon}-fill` : icon} size={18} />{/if}
      <span>{#if parts}{parts[0]}<span class="acc" data-part="section-accent">{parts[1]}</span>{parts[2]}{:else}{title}{/if}</span>
      {@render suffix?.()}
    </h2>
    {#if children}<div class="extra">{@render children()}</div>{/if}
  </div>
{/if}

<style>
  .hd { margin: 0; align-self: flex-start; font-size: var(--hd-fs, calc(24px * var(--k))); line-height: 1.25; font-weight: 700; color: var(--text); }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .sec { margin: 0; display: flex; align-items: center; gap: 9px; font-size: var(--lg); font-weight: 600; color: var(--text); }
  /* Title and picker share a line; the picker moves below when both do not fit. */
  .selectable { min-width: 0; flex-wrap: wrap; gap: 0 .3em; }
  .selectable > span { min-width: 0; overflow-wrap: anywhere; }
  .selectable + .extra:empty { display: none; }
  .acc { color: var(--accent); }
  .extra { display: flex; align-items: center; gap: 6px; }
</style>

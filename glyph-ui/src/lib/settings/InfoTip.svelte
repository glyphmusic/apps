<script module lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  const openTips = new SvelteSet<string>();
</script>

<script lang="ts">
  // The explanation of one setting, the same way RowBase shows it: an (i)
  // that explains on hover (and expands inline on click) next to the label,
  // or (phones, or desktop with `visuals.inline_tips` on) small text under
  // the label, two lines, a tap shows all. Put `<InfoTip text />` next to
  // the label and `<InfoTip text under />` where the text should go below it.
  import { onDestroy } from "svelte";
  import { slide } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import { tip } from "../ui.svelte";
  import { inlineTips } from "./settings.svelte";
  let { text, under = false }: { text: string; under?: boolean } = $props();
  let more = $state(false);
  const open = $derived(openTips.has(text));
  function toggle(e: MouseEvent) {
    e.stopPropagation();
    if (openTips.has(text)) openTips.delete(text);
    else openTips.add(text);
  }
  onDestroy(() => {
    if (!under) openTips.delete(text);
  });
</script>

{#if under}
  {#if inlineTips()}
    <button class="desc" class:more onclick={(e) => { e.stopPropagation(); more = !more; }} aria-expanded={more}>{text}</button>
  {:else if open}
    <div class="desc-exp" transition:slide={{ duration: 160 }} onclick={(e) => e.stopPropagation()} role="presentation">{text}</div>
  {/if}
{:else if !inlineTips()}
  <button
    type="button"
    class="info"
    class:open
    aria-expanded={open}
    use:tip={{ label: open ? undefined : text, wrap: true }}
    onclick={toggle}
  >
    <Icon name="info" size={13} color={open ? "rgba(255,255,255,.82)" : "rgba(255,255,255,.42)"} />
  </button>
{/if}

<style>
  .info { position: relative; flex: none; width: 18px; height: 18px; border-radius: var(--corner-control); padding: 0; display: grid; place-items: center; cursor: pointer; transition: background-color .12s; }
  .info:hover, .info.open { background: rgba(255, 255, 255, .10); }
  .info::after { content: ""; position: absolute; inset: -10px; }
  .desc { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; margin-top: 2px; padding: 0; text-align: left; font: 400 calc(13px * var(--k))/18px var(--font); color: rgba(255, 255, 255, .55); }
  .desc.more { -webkit-line-clamp: unset; line-clamp: unset; }
  .desc-exp { margin-top: 2px; font: 400 calc(13px * var(--k))/18px var(--font); color: rgba(255, 255, 255, .58); user-select: text; }
</style>

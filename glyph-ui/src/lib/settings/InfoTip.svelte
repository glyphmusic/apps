<script lang="ts">
  // The explanation of one setting, the same way RowBase shows it: an (i)
  // that explains on hover next to the label, or (phones, or desktop with
  // `visuals.inline_tips` on) small text under the label, two lines, a tap
  // shows all. Put `<InfoTip text />` next to the label and
  // `<InfoTip text under />` where the text should go below it.
  import Icon from "../components/Icon.svelte";
  import { tip } from "../ui.svelte";
  import { inlineTips } from "./settings.svelte";
  let { text, under = false }: { text: string; under?: boolean } = $props();
  let more = $state(false);
</script>

{#if under}
  {#if inlineTips()}<button class="desc" class:more onclick={(e) => { e.stopPropagation(); more = !more; }} aria-expanded={more}>{text}</button>{/if}
{:else if !inlineTips()}
  <span class="info" use:tip={{ label: text, wrap: true }} onclick={(e) => e.stopPropagation()} role="presentation">
    <Icon name="info" size={13} color="rgba(255,255,255,.42)" />
  </span>
{/if}

<style>
  .info { position: relative; flex: none; width: 18px; height: 18px; border-radius: 9px; display: grid; place-items: center; cursor: help; transition: background-color .12s; }
  .info:hover { background: rgba(255, 255, 255, .08); }
  .info::after { content: ""; position: absolute; inset: -10px; }
  .desc { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; margin-top: 2px; padding: 0; text-align: left; font: 400 calc(13px * var(--k))/18px var(--font); color: rgba(255, 255, 255, .55); }
  .desc.more { -webkit-line-clamp: unset; line-clamp: unset; }
</style>

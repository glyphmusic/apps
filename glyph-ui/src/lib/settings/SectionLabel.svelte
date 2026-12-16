<script lang="ts">
  // controls.rs section_label: the title over a card of rows (14.5 px
  // semibold, white 92 %, pt 18, pb 8, like Group). Inside a card it stays a
  // small label (11.5 semibold, white 45 %).
  import { getContext, type Snippet } from "svelte";
  let { text, children }: { text?: string; children?: Snippet } = $props();
  const inFold = getContext<(() => boolean) | undefined>("adv-fold");
  const cardCtx = getContext<boolean | undefined>("settings-card") === true;
  const inCard = $derived(cardCtx || (inFold?.() ?? false));
</script>

<div class="sl" class:small={inCard}>{#if text}{text}{/if}{#if children}{@render children()}{/if}</div>

<style>
  .sl { padding: 18px 2px 8px; font-size: calc(14.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .92); }
  .sl.small { padding: 18px 0 2px; font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .45); }
</style>

<script lang="ts">
  // controls.rs rows: rows separated by hairlines (white 6 %), on a flat card
  // (radius 8, white 3.5 %, px 16, no border). Flat (no card of its own)
  // inside another card: a Surface, a VisualCard, another Rows or the open
  // "More options" fold. A card whose rows are all hidden does not show.
  import { getContext, setContext, type Snippet } from "svelte";
  let { children, flat = false, spaced = false }: { children: Snippet; flat?: boolean; spaced?: boolean } = $props();
  const inCard = getContext<boolean | undefined>("settings-card");
  const inFold = getContext<(() => boolean) | undefined>("adv-fold");
  const plain = $derived(flat || inCard === true || (inFold?.() ?? false));
  setContext("settings-card", true);
</script>

<div class="rows" class:card={!plain} class:spaced>{@render children()}</div>

<style>
  .rows { display: flex; flex-direction: column; }
  .rows > :global(.srow:not(:last-child)) { border-bottom: 1px solid rgba(255, 255, 255, .06); }
  .rows.card { padding: 0 16px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .035); }
  .rows.card.spaced { margin-top: 12px; }
  .rows.card:not(:has(> *)) { display: none; }
</style>

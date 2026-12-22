<script lang="ts">
  // views.rs cover_row_with / new_releases_row / recent_row frame: a row of
  // cards (gap 4, ml -8) that runs to the panel edge instead of stopping at
  // the page padding (mr -32, pr 32), scrolls sideways, wheel = sideways
  // (unless the page was just scrolled up or down: scroll-intent.ts).
  import type { Snippet } from "svelte";
  import { fadeEdges } from "../../ui.svelte";
  import { sideScroll } from "../../scroll-intent";
  import { useShelf } from "./card-fill.svelte";
  // With `total` (how many cards there are) `children` gets the number of
  // cards to show now: the visible ones first, the rest a little later.
  let { total, children }: { total?: number; children: Snippet<[number]> } = $props();
  const shelf = useShelf(() => total ?? 0);
</script>

<div class="hs rise-list" data-part="shelf" use:shelf.watch use:sideScroll use:fadeEdges={{ axis: "x", size: 28, minOverflow: 16 }}>{@render children(total == null ? Infinity : shelf.count)}</div>

<style>
  .hs { display: flex; gap: 4px; margin: 0 calc(var(--page-x) * -1) 0 -8px; padding-right: var(--page-x); overflow-x: auto; overflow-y: hidden; scrollbar-width: none; overscroll-behavior-x: contain; }
  .hs::-webkit-scrollbar { display: none; }
</style>

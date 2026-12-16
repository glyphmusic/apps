<script lang="ts">
  // A group of settings rows: an optional short title (14.5 px semibold,
  // white 92 %) over the rows' card (see Rows).
  import type { Snippet } from "svelte";
  import Rows from "./Rows.svelte";
  let { title, children }: { title?: string; children: Snippet } = $props();
</script>

<section class="grp">
  {#if title}<h3 class="gt">{title}</h3>{/if}
  <Rows>{@render children()}</Rows>
</section>

<style>
  .grp { display: flex; flex-direction: column; gap: 8px; }
  .gt { margin: 0; padding: 0 2px; font-size: calc(14.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .92); }
</style>

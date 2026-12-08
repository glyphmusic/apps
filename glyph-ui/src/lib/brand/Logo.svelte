<script lang="ts">
  // The brand lockup: ASCII mark + "glyph" in bold Inter (docs/BRAND.md). The mark
  // takes the text colour; only its "0" glints stay pink.
  // Same lockup as the website titlebar (glyph-server site::logo).
  import BrandMark from "./BrandMark.svelte";
  // `mark={false}`: the word "glyph" only (desktop titlebar).
  let { size = 15, mark = true }: { size?: number; mark?: boolean } = $props();
</script>

<span class="lk" style:--lk-fs="calc({size}px * var(--k, 1))">
  {#if mark}<BrandMark small size="1.45em" />{/if}
  <span class="wm">glyph</span>
</span>

<style>
  .lk { display: inline-flex; align-items: center; gap: .4em; font: 700 var(--lk-fs)/1 var(--font); letter-spacing: -0.03em; color: var(--text); }
  .lk :global(.bm) { color: var(--text); --glint: var(--accent); }
</style>

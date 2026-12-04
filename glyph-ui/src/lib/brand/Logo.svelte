<script lang="ts">
  // The brand lockup: pink ASCII mark + "glyph" in bold Inter (docs/BRAND.md).
  // Same lockup as the website titlebar (glyph-server site::logo).
  import BrandMark from "./BrandMark.svelte";
  let { size = 15 }: { size?: number } = $props();
</script>

<span class="lk" style:--fs="calc({size}px * var(--k, 1))">
  <BrandMark small size="1.45em" />
  <span class="wm">glyph</span>
</span>

<style>
  .lk { display: inline-flex; align-items: center; gap: .4em; font: 700 var(--fs)/1 var(--font); letter-spacing: -0.03em; color: var(--text); }
  .lk :global(.bm) { color: var(--accent); }
</style>

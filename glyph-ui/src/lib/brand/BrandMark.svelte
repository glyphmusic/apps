<script lang="ts">
  // The Glyph mark: the music note in ASCII characters (docs/BRAND.md).
  // `small` uses heavier characters that still read at titlebar size.
  // Colour is currentColor; the "0" glints take `--glint` (default: same).
  import big from "./mark.svg?raw";
  import sm from "./mark-sm.svg?raw";
  let { small = false, size = "1em" }: { small?: boolean; size?: string } = $props();
</script>

<span class="bm" style:--s={size} aria-hidden="true">{@html small ? sm : big}</span>

<style>
  .bm { display: inline-block; flex: none; width: var(--s); height: var(--s); line-height: 0; }
  .bm :global(svg) { width: 100%; height: 100%; }
  .bm :global(.g) { fill: var(--glint, currentColor); }
</style>

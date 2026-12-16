<script lang="ts">
  import { GLYPH_MARK } from "../../overlays/splash-art";
  import NoteLogo from "../../overlays/NoteLogo.svelte";
  let { h }: { s?: number; h: number } = $props();
  const rowH = $derived(Math.min(12, Math.max(7, (h - 34) / (GLYPH_MARK.rows + 4))));
</script>

<div class="w">
  {#key rowH}<NoteLogo {rowH} flyIn />{/key}
</div>

<style>
  .w { width: 100%; height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; }
</style>

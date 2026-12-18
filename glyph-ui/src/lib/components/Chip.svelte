<script lang="ts">
  // widgets/buttons.rs chip (filter chips: white when on) and
  // indicators.rs kind_chip ("Song", "Artist" in mixed results).
  import type { Snippet } from "svelte";
  import { press } from "../ui.svelte";
  let { on = false, kind = "filter", onclick, children }: { on?: boolean; kind?: "filter" | "kind"; onclick?: (e: MouseEvent) => void; children: Snippet } = $props();
</script>

{#if kind === "kind"}
  <span data-part="kind-label" class="kc">{@render children()}</span>
{:else}
  <button data-part="filter" class="chip" class:on aria-pressed={on} use:press {onclick}>{@render children()}</button>
{/if}

<style>
  .chip { flex: none; height: 28px; padding: 0 12px; display: flex; align-items: center; justify-content: center; border-radius: var(--corner-sm); font-size: calc(12px * var(--k)); line-height: 14px; background: #141414; color: rgba(255, 255, 255, .85); transition: background-color .12s, transform .26s var(--ease-spring); }
  .chip:hover { background: #1f1f1f; }
  .chip:global(.pressing) { transform: scale(.91); transition-duration: .09s; transition-timing-function: var(--ease); }
  .chip.on { background: #fff; color: #000; }
  .kc { flex: none; height: 18px; padding: 0 6px; display: flex; align-items: center; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .08); font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .6); }
</style>

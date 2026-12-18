<script lang="ts">
  // storage.rs checkbox: 16 px, radius 4, white with a black check when on,
  // white 35 % outline when off.
  import Icon from "../components/Icon.svelte";
  import { glassActive } from "../glass/glass.svelte";
  let { on }: { on: boolean } = $props();
</script>

<span class="cb" class:on aria-hidden="true">
  {#if glassActive()}
    <!-- Tick coordinates and stroke width from widgets/checkbox.rs. -->
    <svg width="100%" height="100%" viewBox="0 0 22 22" fill="none" stroke="#101013" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round">
      <path d="M6 11.4 9.5 15 16.2 7" pathLength="1" stroke-dasharray="1" />
    </svg>
  {:else if on}
    <Icon name="check" size={12} color="#000" />
  {/if}
</span>

<style>
  .cb { flex: none; width: 16px; height: 16px; border-radius: var(--corner-sm); display: grid; place-items: center; background: rgba(255, 255, 255, .16); transition: background-color .12s; }
  .cb.on { background: #fff; }
  :global(.liquid-glass) .cb { border-radius: var(--corner-control); background: var(--rg-strong); }
  :global(.liquid-glass) .cb.on { background: var(--accent); }
  .cb > svg > path { stroke-dashoffset: 1; }
  .cb.on > svg > path { stroke-dashoffset: 0; }
  :global(.full-motion) .cb > svg > path { transition: stroke-dashoffset .32s var(--ease); }
</style>

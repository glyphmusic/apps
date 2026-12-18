<script lang="ts">
  // "Downloaded" as a small accent corner inside the cover's bottom right
  // (flush with the cover's rounding, never sticking out).
  import { fade } from "svelte/transition";
  import { tip } from "../ui.svelte";
  import Icon from "./Icon.svelte";
  let { radius = 6, label }: { radius?: number; label?: string } = $props();
</script>

<span class="dc" style:border-radius="{radius}px 0 {radius}px 0" use:tip={label} transition:fade={{ duration: 180 }}>
  <Icon name="arrow-down" size={10} color="#000" />
</span>

<style>
  .dc {
    position: absolute; right: 0; bottom: 0; width: 15px; height: 15px; display: grid; place-items: center;
    background: var(--accent); pointer-events: auto;
    /* A soft dark shadow behind the badge keeps it readable over a bright cover. */
    box-shadow: -1px -1px 5px rgba(0, 0, 0, .55);
  }
</style>

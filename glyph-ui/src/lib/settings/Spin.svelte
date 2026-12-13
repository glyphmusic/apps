<script lang="ts">
  let { label = "", dots = false }: { label?: string; dots?: boolean } = $props();
</script>

<span class="sp"><span class="mono ch" class:dots aria-hidden="true">{dots ? "⠋" : "|"}</span>{#if label}<span>{label}</span>{/if}</span>

<style>
  .sp { display: inline-flex; align-items: center; gap: 8px; font-size: var(--sm); color: var(--dim); }
  .ch { color: var(--text); width: 1ch; text-align: center; animation: spin .88s linear infinite; }
  .dots { animation-duration: .8s; }
</style>

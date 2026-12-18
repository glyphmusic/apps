<script lang="ts">
  // The top three artists as big round pictures with their place (1, 2, 3)
  // and one line under the name; a click opens the artist. Used on Your taste
  // and Statistics, above the list of the others.
  import { app } from "../../state.svelte";
  import ArtistAvatar from "../../components/ArtistAvatar.svelte";
  import ArtistName from "../lists/ArtistName.svelte";

  let { items }: { items: { name: string; sub?: string | null }[] } = $props();
</script>

<div class="podium">
  {#each items.slice(0, 3) as a, i (a.name)}
    <button type="button" class="pod" style:animation-delay="{i * 50}ms" onclick={() => app.openArtistPage(a.name)}>
      <span class="pav"><ArtistAvatar name={a.name} size={app.compact ? 76 : 88} /><span class="rank mono">{i + 1}</span></span>
      <span class="pn trunc"><ArtistName name={a.name} badge={13} /></span>
      {#if a.sub}<span class="ps trunc">{a.sub}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .podium { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; padding: 8px 4px 12px; }
  .pod { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 10px 6px; border-radius: var(--corner-control); min-width: 0; text-align: center; animation: rise-in .3s var(--ease) both; transition: background-color .12s ease-out; }
  .pod:hover { background: rgba(255, 255, 255, .05); }
  .pav { position: relative; display: block; }
  .rank { position: absolute; right: -2px; bottom: -2px; width: 24px; height: 24px; border-radius: 50%; background: var(--accent); color: #000; font-size: var(--xs); font-weight: 700; display: grid; place-items: center; box-shadow: 0 0 0 3px var(--card); }
  .pn { max-width: 100%; font-size: var(--md); font-weight: 600; color: var(--text); }
  .ps { max-width: 100%; font-size: var(--xs); color: var(--dim); }
  :global(html.compact) .pod:active { background: rgba(255, 255, 255, .05); }
</style>

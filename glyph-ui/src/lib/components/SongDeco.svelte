<script lang="ts">
  // What plugins put on a song (plugin-songs.svelte.ts): `cover` lies over
  // the cover (badge + the plugin's cover HTML), `title` follows the title
  // (tag + title HTML), `row` sits before the duration (row HTML). Chips are
  // drawn like Badges.svelte. Plugin HTML was rewritten into safe tags by
  // the backend (plugins/decor.rs) and stays inside its clipped box.
  import Icon from "./Icon.svelte";
  import type { SongChip, SongDeco } from "../plugin-songs.svelte";
  let { deco, part }: { deco: SongDeco; part: "cover" | "title" | "row" } = $props();
  const chip = $derived<SongChip | undefined>(part === "cover" ? deco.badge : part === "title" ? deco.tag : undefined);
  const html = $derived(deco.html?.[part]);
</script>

{#if part === "cover"}
  {#if chip || html}
    <span class="cover" data-part="song-deco-cover">
      {#if html}<span class="html">{@html html}</span>{/if}
      {#if chip}
        <span class="chip on-cover at-{chip.at ?? 'top-right'}" style:color={chip.color ?? undefined} style:background={chip.background ?? undefined}>
          {#if chip.icon}<Icon name={chip.icon} size={10} />{/if}{#if chip.text}<span>{chip.text}</span>{/if}
        </span>
      {/if}
    </span>
  {/if}
{:else if chip || html}
  <span class="inline" data-part="song-deco-{part}">
    {#if chip}
      <span class="chip" style:color={chip.color ?? undefined} style:background={chip.background ?? undefined}>
        {#if chip.icon}<Icon name={chip.icon} size={10} />{/if}{#if chip.text}<span>{chip.text}</span>{/if}
      </span>
    {/if}
    {#if html}<span class="html">{@html html}</span>{/if}
  </span>
{/if}

<style>
  .cover { position: absolute; inset: 0; pointer-events: none; overflow: hidden; contain: strict; border-radius: inherit; }
  .cover .html { position: absolute; inset: 0; display: block; }
  .inline { display: inline-flex; align-items: center; gap: 4px; flex: none; min-width: 0; max-width: 50%; max-height: 18px; overflow: hidden; contain: paint; vertical-align: middle; }
  [data-part="song-deco-row"] { max-width: 120px; }
  .inline .html { display: inline-flex; align-items: center; min-width: 0; overflow: hidden; white-space: nowrap; font-size: var(--xs); color: var(--dim); }
  .chip { display: inline-flex; align-items: center; gap: 2px; padding: 0 4px; border-radius: var(--corner-sm); font-size: calc(10px * var(--k)); font-weight: 600; line-height: 15px; color: var(--dim); background: rgba(255, 255, 255, .07); white-space: nowrap; }
  .chip.on-cover { position: absolute; color: var(--text); background: rgba(0, 0, 0, .62); }
  .at-top-left { top: 2px; left: 2px; }
  .at-top-right { top: 2px; right: 2px; }
  .at-bottom-left { bottom: 2px; left: 2px; }
  .at-bottom-right { bottom: 2px; right: 2px; }
</style>

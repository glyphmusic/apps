<script lang="ts">
  // Release notes of an app update (the GitHub release body): bullet lines
  // with **bold** lead-ins, shown in the update prompt and in Settings >
  // About. The heading line and the "See CHANGELOG.md" trailer are dropped.
  let { notes, class: cls = "" }: { notes: string; class?: string } = $props();

  type Part = { t: string; b: boolean };
  type Row = { bullet: boolean; parts: Part[] };

  function boldParts(text: string): Part[] {
    // Odd segments (between pairs of **) are bold.
    return text
      .split("**")
      .map((seg, i) => ({ t: seg, b: i % 2 === 1 }))
      .filter((p) => p.t);
  }

  const rows = $derived.by(() => {
    const out: Row[] = [];
    for (const raw of (notes ?? "").split(/\r?\n/)) {
      const line = raw.trim();
      if (!line || line.startsWith("#") || line.startsWith("See CHANGELOG")) continue;
      const bullet = line.startsWith("- ") || line.startsWith("• ");
      const text = bullet ? line.slice(2).trim() : line;
      if (text) out.push({ bullet, parts: boldParts(text) });
    }
    return out;
  });
</script>

{#if rows.length}
  <ul class="notes {cls}">
    {#each rows as row (row.parts.map((p) => p.t).join(""))}
      {#if row.bullet}
        <li>{#each row.parts as part (part.t)}{#if part.b}<b>{part.t}</b>{:else}{part.t}{/if}{/each}</li>
      {:else}
        <li class="plain">{#each row.parts as part (part.t)}{#if part.b}<b>{part.t}</b>{:else}{part.t}{/if}{/each}</li>
      {/if}
    {/each}
  </ul>
{/if}

<style>
  .notes { display: flex; flex-direction: column; gap: 9px; max-height: 198px; overflow-y: auto; margin: 0; padding: 0 6px 0 0; list-style: none; scrollbar-width: thin; scrollbar-color: rgba(255, 255, 255, .25) transparent; }
  .notes::-webkit-scrollbar { width: 5px; }
  .notes::-webkit-scrollbar-thumb { background: rgba(255, 255, 255, .25); border-radius: 3px; }
  .notes li { list-style: none; font-size: var(--sm); line-height: 1.45; color: rgba(255, 255, 255, .78); position: relative; padding-left: 16px; }
  .notes li::before { content: ""; position: absolute; left: 2px; top: 8px; width: 5px; height: 5px; border-radius: 50%; background: var(--accent); }
  .notes li.plain { padding-left: 0; }
  .notes li.plain::before { display: none; }
  .notes b { color: rgba(255, 255, 255, .95); font-weight: 600; }
</style>

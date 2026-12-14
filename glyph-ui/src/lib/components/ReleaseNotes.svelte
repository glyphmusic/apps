<script lang="ts">
  // Release notes of an app update (the GitHub release body): bullet lines
  // with **bold** lead-ins, shown in the update prompt and in Settings >
  // About. The heading line and the "See CHANGELOG.md" trailer are dropped.
  let { notes, maxHeight, class: cls = "" }: { notes: string; maxHeight?: string; class?: string } = $props();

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
  <ul class="notes {cls}" class:bounded={!!maxHeight} style:max-height={maxHeight}>
    {#each rows as row}
      <li class:plain={!row.bullet}>
        {#each row.parts as part}{#if part.b}<b>{part.t}</b>{:else}{part.t}{/if}{/each}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .notes {
    margin: 0;
    padding: 0 8px 0 0;
    list-style: none;
  }
  .bounded { overflow-y: auto; }
  li { position: relative; padding-left: 15px; font-size: var(--sm); line-height: 1.5; color: var(--dim); overflow-wrap: anywhere; }
  li + li { margin-top: 10px; }
  li:not(.plain)::before {
    content: "";
    position: absolute;
    left: 2px;
    top: .58em;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
  }
  .plain { padding-left: 0; }
  b { color: var(--text); font-weight: 600; }
</style>

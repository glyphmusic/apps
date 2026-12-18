<script lang="ts">
  import { t } from "../../i18n.svelte";
  import { editRule, openRule, smart } from "../../smart-library.svelte";
  import ListCover from "../../components/ListCover.svelte";
  import IconButton from "../../components/IconButton.svelte";

  let { query }: { query: string } = $props();
  const shown = $derived(smart.rules.filter((r) => r.name.toLowerCase().includes(query.trim().toLowerCase())));
</script>

{#if shown.length}
  <div class="lists">
    {#each shown as r (r.id)}
      <div class="item">
        <button class="open" onclick={() => openRule(r)}>
          <ListCover list={{ kind: "smart", id: r.id, cover: r.cover }} size={28} /><span class="trunc">{r.name}</span>
        </button>
        <IconButton name="pencil" size={15} label={t("list.edit")} onclick={() => editRule(r)} />
      </div>
    {/each}
  </div>
{/if}

<style>
  .lists, .item, .open { display: flex; gap: 8px; align-items: center; }
  .lists { flex-wrap: wrap; }
  .item { font-size: var(--sm); background: #ffffff0c; border-radius: var(--corner-control); max-width: 100%; }
  .open { padding: 5px 0 5px 5px; min-width: 0; }
</style>

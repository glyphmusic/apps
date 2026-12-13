<script lang="ts">
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { editRule, smart } from "../../smart-library.svelte";
  import Icon from "../../components/Icon.svelte";
  import IconButton from "../../components/IconButton.svelte";

  let { query }: { query: string } = $props();
  const shown = $derived(smart.rules.filter((r) => r.name.toLowerCase().includes(query.trim().toLowerCase())));
</script>

{#if shown.length}
  <div class="lists">
    {#each shown as r (r.id)}
      <div class="item">
        <button class="open" onclick={() => app.openSection({ smartRule: r.id, title: r.name, subtitle: t("smart.playlist"), icon: "sparkles", tracks: [] })}>
          <Icon name="sparkles" size={16} color="var(--accent)" /><span class="trunc">{r.name}</span>
        </button>
        <IconButton name="pencil" size={15} label={t("list.edit")} onclick={() => editRule(r)} />
      </div>
    {/each}
  </div>
{/if}

<style>
  .lists, .item, .open { display: flex; gap: 8px; align-items: center; }
  .lists { flex-wrap: wrap; }
  .item { font-size: var(--sm); background: #ffffff0c; border-radius: 10px; max-width: 100%; }
  .open { padding: 10px 0 10px 12px; min-width: 0; }
</style>

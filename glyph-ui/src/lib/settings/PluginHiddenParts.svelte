<script lang="ts">
  // Settings > Plugins > a plugin: the parts of it the user hid (right-click >
  // Hide on a sidebar entry, title bar button or search row), each with
  // "Show" to bring it back (plugin-parts.svelte.ts). Nothing hidden: nothing.
  import { t } from "../i18n.svelte";
  import Button from "../components/Button.svelte";
  import Rows from "./Rows.svelte";
  import RowBase from "./RowBase.svelte";
  import SectionLabel from "./SectionLabel.svelte";
  import { hiddenPartsOf, partLabel, showPart } from "./plugin-parts.svelte";
  let { id }: { id: string } = $props();
  const parts = $derived(hiddenPartsOf(id));
</script>

{#if parts.length}
  <SectionLabel text={t("plugins.hidden_parts")} />
  <Rows>
    {#each parts as part (part)}
      <div class="srow"><RowBase label={partLabel(id, part)}><Button onclick={() => showPart(id, part)}>{t("plugins.hidden_parts.show")}</Button></RowBase></div>
    {/each}
  </Rows>
{/if}

<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import { t } from "../i18n.svelte";

  let { name, active }: { name: string; active: boolean } = $props();
</script>

<span class="title-line">
  <span class="name">{name}</span>
  {#if active}
    <span class="active-theme"><Icon name="check" size={12} />{t("plugins.in_use")}</span>
  {/if}
</span>

<style>
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .title-line { display: flex; align-items: center; gap: 8px; }
  .active-theme { flex: none; display: inline-flex; align-items: center; gap: 4px; padding: 2px 6px; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .14); color: #fff; font-size: calc(11px * var(--k)); font-weight: 600; line-height: 14px; }
</style>

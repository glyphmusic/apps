<script lang="ts">
  import IconAction from "../../compact/IconAction.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import { t } from "../../i18n.svelte";
  import { app } from "../../state.svelte";
  import { useInsights } from "../taste/insights.svelte";

  let { box }: { box?: number } = $props();
  const insights = useInsights(true);
  function open() { app.timelinePlays = insights.data; }
</script>

{#if insights.data?.some(play => app.allowed(play.track))}
  {#if box}
    <IconButton name="clock" size={18} {box} label={t("timeline.title")} onclick={open} />
  {:else}
    <IconAction name="clock" label={t("timeline.title")} onclick={open} />
  {/if}
{/if}

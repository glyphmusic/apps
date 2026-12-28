<script lang="ts">
  // The share button next to a chart: opens it as a picture (ShareChart).
  import IconButton from "../../components/IconButton.svelte";
  import { t } from "../../i18n.svelte";
  import { app } from "../../state.svelte";
  import type { ChartCard } from "./chart-card";
  let { card, box }: { card: () => ChartCard | undefined; box?: number } = $props();
</script>

<IconButton name="share-2" {box} label={t("chart.share")} onclick={() => (app.chartCard = card() ?? null)} />

<script lang="ts">
  import { fmtDay } from "../fmt";
  import { getLang, tf } from "../i18n.svelte";

  // Deezer gives a calendar day. Parse it locally so time zones never move it.
  let { value, full = false, separate = true }: {
    value?: number | string | null; full?: boolean; separate?: boolean;
  } = $props();
  const ms = $derived(typeof value === "string" ? Date.parse(value + "T12:00:00") : value);
  const date = $derived(ms && ms > 0 && Number.isFinite(new Date(ms).getTime()) ? fmtDay(ms, getLang()) : "");
</script>

{#if date}
  {@const label = tf("list.created", { date })}
  {#if separate}<span aria-hidden="true">{full ? "·" : " · "}</span>{/if}<span title={label} data-guide={full ? "pl-date" : undefined}>{full ? label : date}</span>
{/if}

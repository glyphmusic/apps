<script lang="ts">
  // Server dashboard: who stays, in detail. One bar per time since joining,
  // each with its share and the people behind it, then the same after a week
  // for every month people joined in.
  import { getLang, t, tf } from "../../i18n.svelte";
  import { cohorts, DAY_MS, stayedFor, stayShare, typicalStay, type Stay } from "../../admin/retention";
  import type { AdminAccountRow } from "../../admin/api";
  import ChartButton from "../share/ChartButton.svelte";
  import type { BarRow, ChartCard } from "../share/chart-card";
  let { people, now }: { people: AdminAccountRow[]; now: number } = $props();

  const STEPS = [1, 3, 7, 14, 30, 60, 90];
  // Later steps only once somebody has been here that long.
  const steps = $derived(STEPS.map((d) => stayedFor(people, d, now)).filter((s) => s.of > 0 || s.days <= 7));
  const months = $derived(cohorts(people, now));
  const typical = $derived(typicalStay(people));
  const gone = $derived(people.filter((p) => (p.last_seen ?? p.created_at) < now - 30 * DAY_MS).length);
  const label = (d: number) => (d === 1 ? t("admin.stay.d1") : d === 7 ? t("admin.stay.w1") : d === 30 ? t("admin.stay.m1") : tf("admin.stay.dn", { n: d }));
  const monthName = (ms: number) => new Date(ms).toLocaleDateString(getLang(), { month: "long", year: "numeric" });
  function span(ms: number): string {
    return ms < 2 * DAY_MS ? tf("admin.dur.h", { n: Math.round(ms / 3_600_000) }) : tf("admin.dur.d", { n: Math.round(ms / DAY_MS) });
  }
  const note = (s: Stay) => (stayShare(s) == null ? t("admin.stay.soon") : tf("admin.stay.of", { n: s.stayed, m: s.of }));
  const row = (name: string, s: Stay): BarRow => ({ name, share: stayShare(s), note: note(s) });
  /** The first chart as a picture (the button sits in the dialog's header). */
  export function stepsCard(): ChartCard {
    return { title: t("admin.stay"), chart: { kind: "bars", rows: steps.map((s) => row(label(s.days), s)) } };
  }
  function monthsCard(): ChartCard {
    return { title: t("admin.stay.cohorts"), chart: { kind: "bars", rows: months.map((m) => row(monthName(m.month), m.week)) } };
  }
</script>

{#snippet bar(name: string, s: Stay)}
  {@const share = stayShare(s)}
  <div class="row">
    <span class="name">{name}</span>
    <span class="track"><i style:width="{(share ?? 0) * 100}%"></i></span>
    <span class="pct">{share == null ? "" : `${Math.round(share * 100)}%`}</span>
    <span class="of">{note(s)}</span>
  </div>
{/snippet}

<div class="rows">{#each steps as s (s.days)}{@render bar(label(s.days), s)}{/each}</div>

<div class="facts">
  {#if typical != null}<div><span>{t("admin.stay.typical")}</span><b>{span(typical)}</b></div>{/if}
  <div><span>{t("admin.stay.gone")}</span><b>{gone}</b></div>
</div>

<div class="hd">
  <h3>{t("admin.stay.cohorts")}</h3>
  {#if months.length}<ChartButton card={monthsCard} />{/if}
</div>
<div class="rows">{#each months as m (m.month)}{@render bar(monthName(m.month), m.week)}{/each}</div>

<p>{t("admin.stay.note")}</p>

<style>
  .rows { display: flex; flex-direction: column; gap: 4px; }
  .row { display: grid; grid-template-columns: minmax(0, 128px) minmax(40px, 1fr) 44px minmax(64px, auto); align-items: center; gap: 12px; min-height: 30px; font-size: var(--sm); }
  .name { color: var(--text); overflow-wrap: anywhere; }
  .track { height: 8px; border-radius: 4px; background: rgba(255, 255, 255, .08); overflow: hidden; }
  .track i { display: block; height: 100%; border-radius: 0 4px 4px 0; background: var(--accent); transform-origin: left; animation: grow .4s var(--ease) both; }
  @keyframes grow { from { transform: scaleX(0); } }
  .pct { text-align: right; font-weight: 600; font-variant-numeric: tabular-nums; color: var(--text); }
  .of { text-align: right; font-size: var(--xs); color: var(--dim); white-space: nowrap; }
  .facts { padding: 2px 14px; border-radius: 12px; background: rgba(255, 255, 255, .045); }
  .facts div { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 40px; font-size: var(--sm); color: var(--text); }
  .facts div + div { border-top: 1px solid rgba(255, 255, 255, .06); }
  .hd { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 6px; }
  h3 { margin: 0; font-size: var(--md); font-weight: 600; color: var(--text); }
  p { margin: 0; font-size: var(--xs); line-height: 1.45; color: var(--faint); }
  :global(html.compact) .row { grid-template-columns: minmax(0, 104px) minmax(30px, 1fr) 40px minmax(56px, auto); gap: 8px; }
</style>

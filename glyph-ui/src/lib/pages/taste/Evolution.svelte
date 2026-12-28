<script lang="ts">
  import { t, getLang } from "../../i18n.svelte";
  import SectionTitle from "../../components/SectionTitle.svelte";
  import ChartButton from "../share/ChartButton.svelte";
  import { artistRow } from "../stats/cards";
  import type { ChartCard } from "../share/chart-card";
  import { press } from "../../ui.svelte";
  import { fmtListen } from "../stats/types";
  import { monthGenres } from "../home/shelves";
  import { useInsights } from "./insights.svelte";

  const stats = useInsights(false);
  const months = $derived(stats.data?.months ?? []);
  let picked = $state("");
  const index = $derived(Math.max(0, months.findIndex((month) => month.month === picked)));
  const current = $derived(months[index]);
  const earlier = $derived(months[index + 1]);
  const genres = $derived(current ? monthGenres(current, stats.data?.tags ?? {}).slice(0, 4) : []);
  const previous = $derived(earlier ? monthGenres(earlier, stats.data?.tags ?? {}) : []);
  const formatter = $derived(new Intl.DateTimeFormat(getLang(), { month: "short", year: "numeric" }));
  const label = (month: string) => formatter.format(new Date(month + "-01T12:00:00"));
  const pct = $derived(new Intl.NumberFormat(getLang(), { style: "percent", maximumFractionDigits: 0 }));
  const delta = $derived(new Intl.NumberFormat(getLang(), { signDisplay: "exceptZero", maximumFractionDigits: 0 }));
  function card(): ChartCard {
    const sub = label(current.month);
    if (genres.length) return { title: t("taste.genres.title"), sub, chart: { kind: "bars", rows: genres.map((g) => ({ name: g.name, share: g.share })) } };
    return { title: t("stats.top_artists"), sub, chart: { kind: "list", round: true, rows: current.artists.slice(0, 4).map(([name, ms]) => artistRow(name, { note: fmtListen(ms) })) } };
  }
</script>

{#if current}
  <section>
    <SectionTitle icon="chart-column" title={t("evolution.title")}>
      {#if genres.length || current.artists.length}<ChartButton {card} />{/if}
    </SectionTitle>
    <div class="history">
      <div class="tabs">
        {#each months as month (month.month)}
          <button use:press aria-pressed={month === current} onclick={() => picked = month.month}>{label(month.month)}</button>
        {/each}
      </div>
      {#key current.month}
        <div class="data">
          <div class="column">
            <h4>{t("stats.top_artists")}</h4>
            {#each current.artists.slice(0, 4) as [artist, ms]}
              <div class="line"><span class="trunc">{artist}</span><span class="time">{fmtListen(ms)}</span></div>
            {/each}
          </div>
          {#if genres.length}
            <div class="column">
              <h4>{t("taste.genres.title")}</h4>
              {#each genres as genre}
                {@const old = previous.find((item) => item.name === genre.name)?.share ?? 0}
                <div class="line">
                  <span class="trunc">{genre.name}</span>
                  <span class="bar"><span style:width={genre.share * 100 + "%"}></span></span>
                  <span>{pct.format(genre.share)}</span>
                  {#if previous.length}<span class="time">{delta.format((genre.share - old) * 100)}</span>{/if}
                </div>
              {/each}
              {#if previous.length}<span class="time">{t("evolution.change")} {label(earlier.month)}</span>{/if}
            </div>
          {/if}
        </div>
      {/key}
    </div>
  </section>
{/if}

<style>
  .history { border-radius: 12px; background: var(--hover); padding: 14px; margin-top: 10px; }
  .tabs { display: flex; gap: 5px; overflow-x: auto; padding-bottom: 5px; scrollbar-width: thin; }
  button { flex: none; padding: 0 11px; height: 30px; border-radius: 8px; background: var(--hover); color: var(--dim);
    font-size: var(--sm); transition: transform .18s, background .18s, color .18s; }
  button:hover { color: var(--text); }
  button[aria-pressed=true] { color: #000; background: var(--text); }
  button:global(.pressing) { transform: scale(.96); }
  .data { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 260px), 1fr)); gap: 14px 28px;
    margin-top: 10px; animation: rise-in .24s var(--ease); }
  .column { min-width: 0; display: grid; align-content: start; gap: 8px; }
  h4 { margin: 0; font-size: var(--sm); font-weight: 600; }
  .line { display: flex; align-items: center; gap: 12px; min-width: 0; font-size: var(--sm); }
  .trunc { flex: 1; }
  .time { font-size: var(--xs); color: var(--dim); }
  .bar { width: 25%; height: 4px; background: var(--hover); border-radius: 3px; }
  .bar > span { display: block; height: 100%; background: var(--accent); border-radius: inherit; }
</style>

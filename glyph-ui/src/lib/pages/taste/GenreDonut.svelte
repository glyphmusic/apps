<script lang="ts" module>
  /** Steps of the accent colour, strongest genre first (also in the shared picture). */
  export const SHADES = [1, 0.78, 0.6, 0.46, 0.34, 0.25];
</script>

<script lang="ts">
  // Top genres as a ring chart (like yearly recaps show them): one slice per
  // genre in pink steps, the rest of the ring stays a faint track. Next to it
  // the legend rows with the share and like / dislike. Hovering a row lifts
  // its slice; the middle shows the hovered (or top) genre.
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";
  import type { WeightedTag } from "../../api/types";

  let { genres, onpref }: { genres: WeightedTag[]; onpref: (name: string, cur: number, target: 1 | -1) => void } = $props();

  const R = 52;
  const C = 2 * Math.PI * R;
  const GAP = 2.5;

  let hover = $state<number | null>(null);
  let all = $state(false);

  const shown = $derived(genres.slice(0, 6));
  const slices = $derived.by(() => {
    const total = Math.max(100, genres.reduce((s, g) => s + g.share_pct, 0));
    let at = 0;
    return shown.map((g, i) => {
      const len = (g.share_pct / total) * C;
      const s = { len: Math.max(0.5, len - GAP), off: at, shade: SHADES[i] };
      at += len;
      return s;
    });
  });
  const rows = $derived(all ? genres : shown);
  const mid = $derived(shown[hover ?? 0]);
</script>

<div class="donut">
  <div class="chart">
    <svg viewBox="0 0 120 120" aria-hidden="true">
      <circle cx="60" cy="60" r={R} class="bg" />
      {#each slices as s, i (i)}
        <circle
          cx="60"
          cy="60"
          r={R}
          class="sl"
          class:dim={hover !== null && hover !== i}
          style:stroke-opacity={s.shade}
          style:stroke-dasharray="{s.len} {C}"
          style:stroke-dashoffset={-s.off}
          style:animation-delay="{i * 60}ms"
        />
      {/each}
    </svg>
    {#if mid}
      <div class="mid">
        <span class="mp">{mid.share_pct}%</span>
        <span class="mn trunc">{mid.name}</span>
      </div>
    {/if}
  </div>

  <div class="legend">
    {#each rows as g, i (g.name)}
      <div
        class="row"
        class:rated={g.feedback !== 0}
        role="listitem"
        onmouseenter={() => (hover = i < 6 ? i : null)}
        onmouseleave={() => (hover = null)}
      >
        <span class="dot" style:opacity={i < 6 ? SHADES[i] : 0.15}></span>
        <span class="gn trunc">{g.name}</span>
        <span class="pct mono">{g.share_pct}%</span>
        <div class="fb">
          <button type="button" class="fbb" aria-label={t("taste.like_tag")} onclick={() => onpref(g.name, g.feedback, 1)}>
            <Icon name={g.feedback > 0 ? "thumbs-up-fill" : "thumbs-up"} size={13} color={g.feedback > 0 ? "var(--accent)" : "var(--dim)"} />
          </button>
          <button type="button" class="fbb" aria-label={t("taste.dislike_tag")} onclick={() => onpref(g.name, g.feedback, -1)}>
            <Icon name="thumbs-down" size={13} color={g.feedback < 0 ? "var(--text)" : "var(--dim)"} />
          </button>
        </div>
      </div>
    {/each}
    {#if genres.length > 6}
      <button type="button" class="more" onclick={() => (all = !all)}>
        <span>{t(all ? "artist.show_less" : "artist.show_more_n")}</span>
        <Icon name={all ? "chevron-up" : "chevron-down"} size={14} color="var(--dim)" />
      </button>
    {/if}
  </div>
</div>

<style>
  .donut { display: flex; align-items: flex-start; gap: 20px; padding: 16px; min-width: 0; }
  .chart { position: relative; width: 150px; height: 150px; flex: none; }
  svg { width: 100%; height: 100%; transform: rotate(-90deg); }
  circle { fill: none; stroke-width: 14; }
  .bg { stroke: rgba(255, 255, 255, .06); }
  .sl { stroke: var(--accent); transition: opacity .15s ease-out; animation: fadein .45s var(--ease) both; }
  .sl.dim { opacity: .25; }
  @keyframes fadein { from { opacity: 0; } to { opacity: 1; } }
  .mid { position: absolute; inset: 30px; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; min-width: 0; }
  .mp { font-size: calc(22px * var(--k)); font-weight: 700; color: var(--text); }
  .mn { max-width: 100%; font-size: var(--xs); color: var(--dim); }
  .legend { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .row { display: flex; align-items: center; gap: 10px; height: 32px; padding: 0 6px; border-radius: 8px; }
  .row:hover { background: rgba(255, 255, 255, .04); }
  .dot { width: 10px; height: 10px; border-radius: 3px; background: var(--accent); flex: none; }
  .gn { flex: 1; min-width: 0; font-size: var(--sm); font-weight: 500; color: var(--text); }
  .pct { width: 34px; flex: none; text-align: right; font-size: var(--xs); color: var(--dim); }
  .fb { display: flex; gap: 2px; flex: none; opacity: 0; transition: opacity .12s ease-out; }
  .row:hover .fb, .row.rated .fb, .fb:focus-within { opacity: 1; }
  .fbb { width: 26px; height: 26px; border-radius: 6px; display: grid; place-items: center; }
  .fbb:hover { background: rgba(255, 255, 255, .09); }
  .more { height: 32px; border-radius: 8px; display: flex; align-items: center; justify-content: center; gap: 6px; font-size: var(--sm); color: var(--dim); }
  .more:hover { background: rgba(255, 255, 255, .04); }
  @media (hover: none) { .fb { opacity: 1; } }

  /* Phone (and narrow cards): ring on top, the list under it. */
  :global(html.compact) .donut { flex-direction: column; align-items: stretch; padding: 12px 6px; }
  :global(html.compact) .chart { align-self: center; width: 170px; height: 170px; }
  :global(html.compact) .row { height: 44px; }
  :global(html.compact) .fbb { width: 36px; height: 36px; border-radius: 8px; }
  :global(html.compact) .more { height: 40px; }
</style>

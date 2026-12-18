<script lang="ts">
  // When you listen as a 24-hour dial (midnight on top): each part of the day
  // is an arc over its real hours, thicker and pinker the more you listen
  // then; the busiest part is full pink and named in the middle. Next to it
  // each part with its share and the genres you play then.
  let {
    values,
    labels,
    hours,
    genres = null,
    peak,
  }: {
    values: number[];
    labels: string[];
    hours: string[];
    genres?: string[][] | null;
    peak: number;
  } = $props();

  // morning 5-11, afternoon 11-17, evening 17-22, night 22-5
  const SPANS = [[5, 11], [11, 17], [17, 22], [22, 29]];
  const R = 46;
  const C = 2 * Math.PI * R;
  const GAP = 3;

  const max = $derived(Math.max(1, ...values));
  const sum = $derived(Math.max(1, values.reduce((a, b) => a + b, 0)));
  const arcs = $derived(
    SPANS.map(([a, b], i) => {
      const k = values[i] / max;
      return {
        len: ((b - a) / 24) * C - GAP,
        off: -(a / 24) * C,
        w: 5 + 11 * k,
        o: i === peak ? 1 : 0.22 + 0.5 * k,
      };
    }),
  );
  const ticks = [0, 6, 12, 18].map((h) => {
    const a = (h / 24) * Math.PI * 2 - Math.PI / 2;
    return { h, x: 60 + Math.cos(a) * 64, y: 60 + Math.sin(a) * 64 };
  });
</script>

<div class="dc">
  <div class="dial">
    <svg viewBox="-10 -10 140 140" aria-hidden="true">
      <circle cx="60" cy="60" r={R} class="bg" />
      <g transform="rotate(-90 60 60)">
        {#each arcs as a, i (i)}
          <circle
            cx="60"
            cy="60"
            r={R}
            class="arc"
            style:stroke-width={a.w}
            style:stroke-opacity={a.o}
            style:stroke-dasharray="{a.len} {C}"
            style:stroke-dashoffset={a.off}
            style:animation-delay="{i * 70}ms"
          />
        {/each}
      </g>
      {#each ticks as t (t.h)}
        <text x={t.x} y={t.y} class="tk">{String(t.h).padStart(2, "0")}</text>
      {/each}
    </svg>
    <div class="mid">
      <span class="ml">{labels[peak]}</span>
      <span class="mh mono">{hours[peak]}</span>
    </div>
  </div>

  <div class="rows">
    {#each labels as l, i (i)}
      <div class="row" class:pk={i === peak}>
        <div class="top">
          <span class="dot" style:opacity={arcs[i].o}></span>
          <span class="rl">{l}</span>
          <span class="rp mono">{Math.round((values[i] / sum) * 100)}%</span>
        </div>
        {#if genres?.[i]?.length}<span class="rg trunc">{genres[i].join(", ")}</span>{/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .dc { display: flex; align-items: center; gap: 22px; min-width: 0; }
  .dial { position: relative; width: 170px; height: 170px; flex: none; }
  svg { width: 100%; height: 100%; overflow: visible; }
  circle { fill: none; }
  .bg { stroke: rgba(255, 255, 255, .05); stroke-width: 16; }
  .arc { stroke: var(--accent); animation: fadein .45s var(--ease) both; }
  @keyframes fadein { from { opacity: 0; } to { opacity: 1; } }
  .tk { font-size: 7px; fill: var(--faint); text-anchor: middle; dominant-baseline: middle; font-family: var(--mono, monospace); }
  .mid { position: absolute; inset: 44px; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; gap: 2px; }
  .ml { font-size: var(--md); font-weight: 700; color: var(--text); }
  .mh { font-size: calc(10px * var(--k)); color: var(--dim); }
  .rows { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 10px; }
  .row { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .top { display: flex; align-items: center; gap: 8px; }
  .dot { width: 10px; height: 10px; border-radius: 999px; background: var(--accent); flex: none; }
  .rl { flex: 1; font-size: var(--sm); font-weight: 500; color: var(--dim); }
  .pk .rl { color: var(--text); font-weight: 600; }
  .rp { font-size: var(--xs); color: var(--dim); }
  .rg { padding-left: 18px; font-size: var(--xs); color: var(--faint); }

  :global(html.compact) .dc { flex-direction: column; align-items: stretch; }
  :global(html.compact) .dial { align-self: center; width: 190px; height: 190px; }
</style>

<script lang="ts">
  // Listening by hour as a round clock: 24 bars pointing outwards (midnight on
  // top), longer and pinker the more you listen then; the busiest hour is full
  // pink and named in the middle.
  let { values, peak, label }: { values: number[]; peak: number | null; label: string } = $props();

  const IN = 34;
  const OUT = 58;
  const max = $derived(Math.max(1, ...values));
  const bars = $derived(
    values.map((v, h) => {
      const k = v / max;
      const a = (h / 24) * Math.PI * 2 - Math.PI / 2;
      const r = IN + 2 + (OUT - IN - 2) * k;
      return {
        x1: 60 + Math.cos(a) * IN,
        y1: 60 + Math.sin(a) * IN,
        x2: 60 + Math.cos(a) * r,
        y2: 60 + Math.sin(a) * r,
        o: h === peak ? 1 : 0.2 + 0.55 * k,
      };
    }),
  );
  const ticks = [0, 6, 12, 18].map((h) => {
    const a = (h / 24) * Math.PI * 2 - Math.PI / 2;
    return { h, x: 60 + Math.cos(a) * 25, y: 60 + Math.sin(a) * 25 };
  });
</script>

<div class="clock">
  <svg viewBox="0 0 120 120" aria-hidden="true">
    <circle cx="60" cy="60" r={OUT} class="out" />
    {#each bars as b, i (i)}
      <line x1={b.x1} y1={b.y1} x2={b.x2} y2={b.y2} class="bar" style:stroke-opacity={b.o} style:animation-delay="{i * 14}ms" />
    {/each}
    {#each ticks as t (t.h)}
      <text x={t.x} y={t.y} class="tk">{String(t.h).padStart(2, "0")}</text>
    {/each}
  </svg>
  {#if peak !== null}
    <div class="mid"><span class="mh">{String(peak).padStart(2, "0")}:00</span><span class="ml">{label}</span></div>
  {/if}
</div>

<style>
  .clock { position: relative; width: 100%; max-width: 230px; aspect-ratio: 1; margin: 0 auto; }
  svg { width: 100%; height: 100%; display: block; }
  .out { fill: none; stroke: rgba(255, 255, 255, .05); stroke-width: 1; }
  .bar { stroke: var(--accent); stroke-width: 5.5; stroke-linecap: round; animation: fadein .4s var(--ease) both; }
  @keyframes fadein { from { opacity: 0; } to { opacity: 1; } }
  .tk { font-size: 5.5px; fill: var(--faint); text-anchor: middle; dominant-baseline: middle; font-family: var(--mono, monospace); }
  .mid { position: absolute; inset: 38%; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; }
  .mh { font-size: calc(18px * var(--k)); font-weight: 700; color: var(--text); }
  .ml { font-size: calc(10px * var(--k)); color: var(--dim); white-space: nowrap; }
</style>

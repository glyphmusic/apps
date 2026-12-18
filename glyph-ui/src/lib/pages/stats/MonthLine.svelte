<script lang="ts">
  // Month by month as a smooth line with a soft pink fill under it; the last
  // (current) month gets a dot. Hovering a month shows its time.
  import { fmtListen } from "./types";
  let { months }: { months: { month: string; ms: number }[] } = $props();

  const W = 600;
  const H = 150;
  const PAD = 8;
  let hover = $state<number | null>(null);

  const max = $derived(Math.max(1, ...months.map((m) => m.ms)));
  const pts = $derived(
    months.map((m, i) => [
      PAD + (i / Math.max(1, months.length - 1)) * (W - PAD * 2),
      PAD + (1 - m.ms / max) * (H - PAD * 2),
    ]),
  );
  // Smooth curve through the points (Catmull-Rom as cubic Béziers).
  const line = $derived.by(() => {
    if (!pts.length) return "";
    let d = `M${pts[0][0]},${pts[0][1]}`;
    for (let i = 0; i < pts.length - 1; i++) {
      const p0 = pts[Math.max(0, i - 1)], p1 = pts[i], p2 = pts[i + 1], p3 = pts[Math.min(pts.length - 1, i + 2)];
      const c1 = [p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6];
      const c2 = [p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6];
      d += ` C${c1[0]},${Math.min(H - PAD, c1[1])} ${c2[0]},${Math.min(H - PAD, c2[1])} ${p2[0]},${p2[1]}`;
    }
    return d;
  });
  const area = $derived(pts.length ? `${line} L${pts[pts.length - 1][0]},${H} L${pts[0][0]},${H} Z` : "");
  const sel = $derived(hover ?? months.length - 1);
</script>

<div class="ml">
  <div class="plot">
    <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" aria-hidden="true">
      <defs>
        <linearGradient id="mlfill" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="var(--accent)" stop-opacity=".35" />
          <stop offset="100%" stop-color="var(--accent)" stop-opacity="0" />
        </linearGradient>
      </defs>
      <path d={area} fill="url(#mlfill)" class="area" />
      <path d={line} class="line" vector-effect="non-scaling-stroke" />
    </svg>
    {#if pts[sel]}
      <span class="dot" style:left="{(pts[sel][0] / W) * 100}%" style:top="{(pts[sel][1] / H) * 100}%"></span>
      <span class="tip mono" style:--tx={sel === 0 ? "-12%" : sel === months.length - 1 ? "-88%" : "-50%"} style:left="{(pts[sel][0] / W) * 100}%" style:top="{(pts[sel][1] / H) * 100}%">{fmtListen(months[sel].ms)}</span>
    {/if}
    <div class="hit">
      {#each months as _, i (i)}
        <span role="presentation" onmouseenter={() => (hover = i)} onmouseleave={() => (hover = null)}></span>
      {/each}
    </div>
  </div>
  <div class="lbls">
    {#each months as m, i (m.month)}<span class="mono" class:on={i === sel}>{m.month.slice(5, 7)}</span>{/each}
  </div>
</div>

<style>
  .ml { display: flex; flex-direction: column; gap: 6px; }
  .plot { position: relative; height: 150px; }
  svg { width: 100%; height: 100%; display: block; overflow: visible; }
  .area { animation: fadein .5s var(--ease) both; }
  .line { fill: none; stroke: var(--accent); stroke-width: 2.5; stroke-linejoin: round; stroke-linecap: round; }
  @keyframes fadein { from { opacity: 0; } to { opacity: 1; } }
  .dot { position: absolute; width: 10px; height: 10px; margin: -5px 0 0 -5px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 25%, transparent); pointer-events: none; transition: left .15s ease-out, top .15s ease-out; }
  .tip { position: absolute; transform: translate(var(--tx, -50%), calc(-100% - 12px)); padding: 3px 7px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .1); font-size: var(--xs); color: var(--text); white-space: nowrap; pointer-events: none; transition: left .15s ease-out, top .15s ease-out; }
  .hit { position: absolute; inset: 0; display: flex; }
  .hit span { flex: 1; }
  .lbls { display: flex; justify-content: space-between; padding: 0 2px; }
  .lbls span { font-size: calc(10px * var(--k)); color: var(--faint); width: 20px; text-align: center; }
  .lbls span.on { color: var(--text); }
</style>

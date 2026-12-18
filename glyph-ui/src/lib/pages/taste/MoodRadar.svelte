<script lang="ts">
  // Moods as a net (radar) chart: one spoke per mood, the pink shape shows how
  // strong each one is. The labels around it are the buttons: a tap boosts
  // that mood (pink = boosted). Needs 3 or more moods; the page shows pills
  // otherwise.
  import type { WeightedTag } from "../../api/types";

  let { moods, onboost }: { moods: WeightedTag[]; onboost: (m: WeightedTag) => void } = $props();

  const S = 100; // half of the 200 x 200 box
  const RMAX = 62;

  const axes = $derived(moods.slice(0, 8));
  const max = $derived(Math.max(0.0001, ...axes.map((m) => m.score)));
  function pt(i: number, r: number) {
    const a = (i / axes.length) * Math.PI * 2 - Math.PI / 2;
    return [S + Math.cos(a) * r, S + Math.sin(a) * r];
  }
  const shape = $derived(
    axes.map((m, i) => pt(i, RMAX * Math.max(0.15, Math.sqrt(m.score / max))).join(",")).join(" "),
  );
  const rings = $derived([0.33, 0.66, 1].map((k) => axes.map((_, i) => pt(i, RMAX * k).join(",")).join(" ")));
</script>

<div class="radar">
  <svg viewBox="0 0 200 200" aria-hidden="true">
    {#each rings as r, i (i)}<polygon points={r} class="ring" />{/each}
    {#each axes as _, i (i)}
      {@const [x, y] = pt(i, RMAX)}
      <line x1={S} y1={S} x2={x} y2={y} class="spoke" />
    {/each}
    <polygon points={shape} class="shape" />
    {#each axes as m, i (m.name)}
      {@const [x, y] = pt(i, RMAX * Math.max(0.15, Math.sqrt(m.score / max)))}
      <circle cx={x} cy={y} r="2.6" class="pt" />
    {/each}
  </svg>
  {#each axes as m, i (m.name)}
    {@const [x, y] = pt(i, RMAX + 22)}
    <button
      type="button"
      class="lbl"
      class:liked={m.feedback > 0}
      style:left="{x / 2}%"
      style:top="{y / 2}%"
      onclick={() => onboost(m)}
    >
      <span>{m.name}</span>
      <span class="p mono">{m.share_pct}%</span>
    </button>
  {/each}
</div>

<style>
  .radar { position: relative; width: 100%; max-width: 340px; aspect-ratio: 1; margin: 0 auto; }
  svg { width: 100%; height: 100%; display: block; }
  .ring { fill: none; stroke: rgba(255, 255, 255, .07); stroke-width: 1; }
  .spoke { stroke: rgba(255, 255, 255, .06); stroke-width: 1; }
  .shape {
    fill: color-mix(in srgb, var(--accent) 28%, transparent);
    stroke: var(--accent);
    stroke-width: 1.6;
    stroke-linejoin: round;
    transform-origin: 100px 100px;
    animation: open .5s var(--ease) both;
  }
  .pt { fill: var(--accent); animation: open .5s var(--ease) both; transform-origin: 100px 100px; }
  @keyframes open { from { transform: scale(.2); opacity: 0; } to { transform: scale(1); opacity: 1; } }
  .lbl {
    position: absolute;
    transform: translate(-50%, -50%);
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    gap: 0;
    padding: 3px 7px;
    border-radius: var(--corner-sm);
    font-size: var(--xs);
    font-weight: 500;
    color: var(--text);
    white-space: nowrap;
    transition: background-color .12s ease-out, color .12s ease-out;
  }
  .lbl:hover { background: rgba(255, 255, 255, .07); }
  .lbl.liked { background: var(--accent); color: #000; }
  .p { font-size: calc(10px * var(--k)); color: var(--faint); }
  .lbl.liked .p { color: rgba(0, 0, 0, .65); }
  :global(html.compact) .lbl { padding: 6px 8px; }
</style>

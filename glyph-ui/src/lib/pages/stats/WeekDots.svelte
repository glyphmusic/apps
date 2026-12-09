<script lang="ts">
  // Listening by weekday as seven circles: bigger and pinker the more you
  // listen that day, the busiest day full pink, with its share under it.
  let { values, labels, peak }: { values: number[]; labels: string[]; peak: number | null } = $props();
  const max = $derived(Math.max(1, ...values));
  const sum = $derived(Math.max(1, values.reduce((a, b) => a + b, 0)));
</script>

<div class="week">
  {#each values as v, i (i)}
    {@const k = v / max}
    <div class="day" class:pk={i === peak}>
      <div class="slot">
        <span class="dot" style:width="min({24 + 34 * Math.sqrt(k)}px, 100%)" style:opacity={i === peak ? 1 : 0.22 + 0.55 * k} style:animation-delay="{i * 40}ms"></span>
      </div>
      <span class="dl">{labels[i]}</span>
      <span class="dp mono">{Math.round((v / sum) * 100)}%</span>
    </div>
  {/each}
</div>

<style>
  .week { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 4px; align-items: end; }
  .day { display: flex; flex-direction: column; align-items: center; gap: 4px; min-width: 0; }
  .slot { height: 62px; width: 100%; display: grid; place-items: center; }
  .dot { display: block; max-width: 100%; aspect-ratio: 1; border-radius: 50%; background: var(--accent); animation: pop .4s var(--ease) both; }
  @keyframes pop { from { transform: scale(.3); opacity: 0; } }
  .dl { font-size: var(--xs); color: var(--dim); }
  .pk .dl { color: var(--text); font-weight: 600; }
  .dp { font-size: calc(10px * var(--k)); color: var(--faint); }
</style>

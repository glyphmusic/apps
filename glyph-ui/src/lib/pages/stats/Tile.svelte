<script lang="ts">
  // stats.rs tile: flex 1, min-w 150, p 16, radius 12, card fill, 1 px
  // border-faint, gap 4: label (sm dim), value (26 bold) and an
  // optional sub line (sm dim).
  let { label, value, sub, delay = 0, ring = null }: { label: string; value: string; sub?: string | null; delay?: number; ring?: number | null } = $props();
  const RC = 2 * Math.PI * 15;
</script>

<div class="tile" style:animation-delay="{delay}ms">
  <div class="l">{label}</div>
  <div class="vr">
    <div class="v">{value}</div>
    {#if ring !== null}
      <svg class="ring" viewBox="0 0 36 36" aria-hidden="true">
        <circle cx="18" cy="18" r="15" class="rb" />
        <circle cx="18" cy="18" r="15" class="rf" style:stroke-dasharray="{RC * Math.min(1, Math.max(0, ring))} {RC}" />
      </svg>
    {/if}
  </div>
  {#if sub}<div class="s trunc">{sub}</div>{/if}
</div>

<style>
  .tile { flex: 1; min-width: 150px; padding: 16px 18px; border-radius: var(--corner-md); background: var(--card); display: flex; flex-direction: column; gap: 6px; animation: rise-in .3s var(--ease) both; }
  .l { font-size: var(--sm); font-weight: 500; color: var(--dim); }
  .v { font-size: calc(26px * var(--k)); font-weight: 700; color: var(--text); letter-spacing: -.01em; }
  .vr { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-width: 0; }
  .ring { width: 34px; height: 34px; flex: none; transform: rotate(-90deg); }
  .ring circle { fill: none; stroke-width: 4; }
  .rb { stroke: rgba(255, 255, 255, .08); }
  .rf { stroke: var(--accent); stroke-linecap: round; animation: ringin .6s var(--ease) both; }
  @keyframes ringin { from { stroke-dasharray: 0 100; } }
  .s { font-size: var(--xs); color: var(--faint); }
</style>

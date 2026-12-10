<script lang="ts">
  // Supporter crown glyph, coloured by tier (1 Bronze, 2 Silver, 3 Gold, 4 Glyph Pink).
  let { tier = 1, size = 16 }: { tier?: number; size?: number } = $props();

  const PALETTE: Record<number, { fill: string; shade: string; gem: string }> = {
    1: { fill: "#e49d5d", shade: "#a85c24", gem: "#ffd6ad" },
    2: { fill: "#e6ecf3", shade: "#8f9cad", gem: "#ffffff" },
    3: { fill: "#ffd95c", shade: "#d4880f", gem: "#fff6cc" },
    4: { fill: "#ff5fd2", shade: "#c92b9e", gem: "#ffffff" },
  };
  const c = $derived(PALETTE[tier] ?? PALETTE[1]);
</script>

<svg
  width={size}
  height={Math.round(size * 0.8)}
  viewBox="0 0 24 19"
  fill="none"
  xmlns="http://www.w3.org/2000/svg"
  aria-hidden="true"
>
  <path
    d="M2.4 14.8L1.2 4.8L7.1 9.1L12 2.2L16.9 9.1L22.8 4.8L21.6 14.8C21.5 15.8 20.7 16.5 19.7 16.5H4.3C3.3 16.5 2.5 15.8 2.4 14.8Z"
    fill={c.fill}
    stroke={c.shade}
    stroke-width="1.35"
    stroke-linejoin="round"
  />
  <rect x="3.5" y="15.3" width="17" height="2.4" rx="1.2" fill={c.shade} />
  {#if tier >= 3}
    <circle cx="12" cy="11.4" r="1.45" fill={c.gem} />
  {/if}
  {#if tier >= 4}
    <circle cx="6.8" cy="12.2" r="1.05" fill={c.gem} />
    <circle cx="17.2" cy="12.2" r="1.05" fill={c.gem} />
  {/if}
</svg>

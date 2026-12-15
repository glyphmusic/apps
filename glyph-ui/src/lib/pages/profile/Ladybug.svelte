<script lang="ts">
  let { size }: { size: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 32 32" fill="#261b27" aria-hidden="true">
  <path d="M13 7 9 2m10 5 4-5M7 14l-5-2m5 7-5 1m7 4-4 4m20-14 5-2m-5 7 5 1m-7 4 4 4" stroke="#261b27" stroke-width="2.5" stroke-linecap="round" />
  <ellipse cx="16" cy="10" rx="8" ry="7" />
  <path d="M11 8h1m8 0h1" stroke="#fff4e3" stroke-width="2.5" stroke-linecap="round" />
  <ellipse cx="16" cy="19" rx="11.5" ry="11" fill="#ff6154" stroke="#261b27" stroke-width="2" />
  <path d="M16 9v20" stroke="#261b27" stroke-width="2" />
  <circle cx="11" cy="15" r="2.3" />
  <circle cx="21" cy="15" r="2.3" />
  <circle cx="10.5" cy="22.5" r="2" />
  <circle cx="21.5" cy="22.5" r="2" />
</svg>

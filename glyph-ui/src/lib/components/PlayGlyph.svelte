<script lang="ts">
  // widgets/indicators.rs play_glyph: pause / play in black, or a ~100° arc
  // turning once every 0.8 s while a song loads. Morphs smoothly between the
  // loading arc and the icon.
  import { untrack } from "svelte";
  import { glassActive } from "../glass/glass.svelte";
  import Icon from "./Icon.svelte";

  let {
    loading = false,
    playing = false,
    icon,
    size = 15,
    button = 34,
    color = "rgb(var(--ink-inv, 13, 13, 13))",
  }: {
    loading?: boolean;
    playing?: boolean;
    icon?: string;
    size?: number;
    button?: number;
    color?: string;
  } = $props();

  const ring = $derived(button * 0.56);
  const stroke = $derived(Math.max(2, button / 16));
  const glyph = $derived(icon ?? (playing ? "pause" : "play"));
  const ink = $derived(`var(--rg-play-ink, ${color})`);

  let mountSpin = $state(untrack(() => loading));
  let spinShow = $state(untrack(() => loading));
  let spinTimer: ReturnType<typeof setTimeout> | undefined;
  let spinRaf = 0;

  $effect(() => {
    const on = loading;
    untrack(() => {
      if (spinTimer) { clearTimeout(spinTimer); spinTimer = undefined; }
      if (spinRaf) { cancelAnimationFrame(spinRaf); spinRaf = 0; }
      if (on) {
        if (!mountSpin) {
          mountSpin = true;
          spinShow = false;
          spinRaf = requestAnimationFrame(() => {
            spinRaf = 0;
            spinShow = true;
          });
        } else {
          spinShow = true;
        }
      } else {
        spinShow = false;
        if (mountSpin) {
          spinTimer = setTimeout(() => {
            mountSpin = false;
            spinTimer = undefined;
          }, 230);
        }
      }
    });
  });

  $effect(() => () => {
    if (spinTimer) clearTimeout(spinTimer);
    if (spinRaf) cancelAnimationFrame(spinRaf);
  });
</script>

<span class="pg" data-play-glyph={icon == null || undefined}>
  {#if mountSpin}
    <span class="slot spin-slot" class:show={spinShow} aria-hidden="true">
      {#if glassActive()}
        <!-- widgets/progress.rs Spinner, eight fading spokes at 1.1 Hz. -->
        <svg width={ring} height={ring} viewBox="-50 -50 100 100" stroke={ink} stroke-width="10" stroke-linecap="round">
          {#each Array(8) as _, i}
            <path class="spoke" d="M0 -23V-43" transform="rotate({i * 45})" style:animation-delay="{(i - 8) / 8.8}s" />
          {/each}
        </svg>
      {:else}
        <svg class="spin" width={ring} height={ring} viewBox="0 0 {ring} {ring}">
          <circle cx={ring / 2} cy={ring / 2} r={ring / 2 - stroke / 2} fill="none" stroke={ink} stroke-width={stroke} stroke-linecap="round"
            stroke-dasharray="{Math.PI * (ring - stroke) * 0.28} 999" />
        </svg>
      {/if}
    </span>
  {/if}
  <span class="slot icon-slot" class:show={!loading}>
    <Icon name={glyph} {size} color={ink} />
  </span>
</span>

<style>
  .pg { position: relative; display: inline-grid; place-items: center; line-height: 0; }
  .slot {
    grid-area: 1 / 1;
    display: grid;
    place-items: center;
    opacity: 0;
    filter: blur(2.4px);
    transition: opacity .22s var(--ease), transform .26s var(--ease), filter .24s var(--ease);
    pointer-events: none;
  }
  .spin-slot { transform: scale(.45); }
  .icon-slot { transform: scale(.42) rotate(-20deg); }
  .slot.show { opacity: 1; transform: scale(1) rotate(0deg); filter: blur(0px); pointer-events: auto; }
  :global(html.perf) .slot { filter: none !important; }
  .spin { animation: spin .8s linear infinite; }
  .spoke { opacity: .58; }
  :global(.full-motion) .spoke { animation: spoke .90909s cubic-bezier(.333, .6, .667, 1) infinite; }
  @keyframes spoke { from { opacity: .74; } to { opacity: .12; } }
</style>

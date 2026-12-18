<script lang="ts">
  // widgets/cover.rs playing_bars: four softly rounded bars next to the playing
  // song that move smoothly with the music; calm resting wave while paused.
  import { app } from "../state.svelte";
  let { size = 15, color = "var(--accent)", active }: { size?: number; color?: string; active?: boolean } = $props();
  const run = $derived(active ?? app.playing);
  const rest = ["32%", "52%", "26%", "42%"];
  const durs = [0.78, 0.96, 0.68, 0.88];
  const delays = [-0.15, -0.52, -0.34, -0.71];
</script>

<span class="pb" class:run style:width="{size}px" style:height="{size}px" style:gap="{Math.max(1.8, size * 0.12)}px">
  {#each [0, 1, 2, 3] as i}
    <i
      style:width="{Math.max(2.3, size * 0.18)}px"
      style:background={color}
      style:--rest={rest[i]}
      style:animation-delay="{delays[i]}s"
      style:animation-duration="{durs[i]}s"
    ></i>
  {/each}
</span>

<style>
  .pb { flex: none; display: flex; align-items: flex-end; justify-content: center; }
  i {
    height: var(--rest, 30%);
    border-radius: 999px;
    transition: height .24s var(--ease);
  }
  .run i { animation: eq cubic-bezier(.45, .05, .55, .95) infinite alternate; }
  @keyframes eq {
    0% { height: 24%; }
    45% { height: 95%; }
    75% { height: 46%; }
    100% { height: 78%; }
  }
</style>

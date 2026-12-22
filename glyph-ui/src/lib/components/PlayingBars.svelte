<script lang="ts" module>
  import { animateFrames } from "../animation-frames";
  const rest = [0.32, 0.52, 0.26, 0.42];
  const durs = [0.78, 0.96, 0.68, 0.88];
  const delays = [-0.15, -0.52, -0.34, -0.71];

  // Phones: one loop moves the bars of every playing row in a few steps per
  // second. The endless CSS animation keeps the display at full speed (#111).
  const PHONE_FPS = 12;
  const moving = new Set<HTMLElement>();
  let stop: (() => void) | undefined;

  /** Height of bar `i` at `now`: the `eq` keyframes below, there and back. */
  function level(i: number, now: number) {
    const turn = (now / 1000 - delays[i]) / durs[i];
    const p = Math.floor(turn) % 2 ? 1 - (turn % 1) : turn % 1;
    const [from, to, a, b] = p < 0.45 ? [0, 0.45, 0.24, 0.95] : p < 0.75 ? [0.45, 0.75, 0.95, 0.46] : [0.75, 1, 0.46, 0.78];
    // Close to the curve of the CSS animation, which eases every keyframe.
    return a + (b - a) * (1 - Math.cos(Math.PI * (p - from) / (to - from))) / 2;
  }
  function pose(el: HTMLElement, now: number) {
    for (let i = 0; i < el.children.length; i++) {
      (el.children[i] as HTMLElement).style.transform = `scaleY(${level(i, now).toFixed(3)})`;
    }
  }
  function move(el: HTMLElement) {
    moving.add(el);
    pose(el, performance.now());
    stop ??= animateFrames((now) => { for (const e of moving) pose(e, now); }, undefined, () => PHONE_FPS);
    return () => {
      moving.delete(el);
      if (moving.size) return;
      stop?.();
      stop = undefined;
    };
  }
</script>

<script lang="ts">
  // widgets/cover.rs playing_bars: four softly rounded bars next to the playing
  // song that move smoothly with the music; calm resting wave while paused.
  import { app } from "../state.svelte";
  import { fx } from "../ui.svelte";
  import { activity } from "../window-activity.svelte";
  let { size = 15, color = "var(--accent)", active }: { size?: number; color?: string; active?: boolean } = $props();
  let box: HTMLElement | undefined = $state();
  const run = $derived(active ?? app.playing);
  // The reduced motion rule in app.css only stops CSS animations.
  const step = $derived(run && app.compact && !fx.reduce);
  $effect(() => {
    if (!box || !step) return;
    const el = box;
    // Paused: the transition takes the bars back to their resting heights.
    return () => {
      for (let i = 0; i < el.children.length; i++) (el.children[i] as HTMLElement).style.transform = "";
    };
  });
  // The bars freeze where watchWindowActivity pauses the CSS animations.
  $effect(() => {
    if (!box || !step || activity.hidden || !activity.focused || activity.thermalLimited) return;
    return move(box);
  });
</script>

<span class="pb" class:run={run && !app.compact} class:step bind:this={box} style:width="{size}px" style:height="{size}px" style:gap="{Math.max(1.8, size * 0.12)}px">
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
  /* Scaled instead of resized: no layout and paint for every frame. */
  i {
    height: 100%;
    border-radius: 99px;
    transform: scaleY(var(--rest, .3));
    transform-origin: bottom;
    transition: transform .24s var(--ease);
  }
  .run i { animation: eq cubic-bezier(.45, .05, .55, .95) infinite alternate; }
  /* A transition between the steps would bring the full frame rate back. */
  .step i { transition: none; }
  @keyframes eq {
    0% { transform: scaleY(.24); }
    45% { transform: scaleY(.95); }
    75% { transform: scaleY(.46); }
    100% { transform: scaleY(.78); }
  }
</style>

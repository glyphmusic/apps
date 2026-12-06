<script lang="ts">
  // Desktop Now Playing (song + lyrics, lyrics only, zen) with
  // ui.np_cover_bg on: the playing song's cover colours fill the window
  // behind everything and drift slowly. Three big soft blobs over a dark
  // wash of the cover's darkest colour. Switching it on or off and a new
  // song both fade (never a hard cut). Reduced motion keeps the colours but
  // stops the drift.
  import { fade } from "svelte/transition";
  import { app } from "../../state.svelte";
  import { fx } from "../../ui.svelte";
  import { trackKey } from "../../api/types";
  import { ensureCoverPalette, getCoverPalette, rgbCss } from "../../compact/cover-palette.svelte";

  let { blurred = false }: { blurred?: boolean } = $props();

  const cur = $derived(app.player.current);
  const on = $derived(
    app.config?.ui.np_cover_bg === true && app.view === "now_playing" && !!cur && !app.videoMode,
  );
  $effect(() => { if (on && cur) ensureCoverPalette(cur); });
  const pal = $derived(on ? getCoverPalette(cur) : null);
  const key = $derived(cur ? trackKey(cur) : "");
</script>

{#if pal}
  <div class="cb-host" class:blurred transition:fade|global={{ duration: 700 }} aria-hidden="true">
    {#key key}
      <div
        class="cb"
        class:still={fx.reduce}
        style:--c0={rgbCss(pal[0])}
        style:--c1={rgbCss(pal[1])}
        style:--c2={rgbCss(pal[2])}
        transition:fade={{ duration: 700 }}
      >
        <span class="b b1"></span>
        <span class="b b2"></span>
        <span class="b b3"></span>
        <span class="shade"></span>
      </div>
    {/key}
  </div>
{/if}

<style>
  .cb-host { position: fixed; inset: 0; z-index: 0; pointer-events: none; overflow: hidden; contain: strict; background: #050505; transition: filter .18s ease-out; }
  .cb-host.blurred { filter: blur(14px) saturate(1.1); }
  .cb { position: absolute; inset: 0; overflow: hidden; background: linear-gradient(160deg, rgba(var(--c0), .95), rgba(var(--c0), .55) 60%, #050505), #050505; }
  .b { position: absolute; width: 70vmax; height: 70vmax; border-radius: 50%; filter: blur(90px); opacity: .75; will-change: transform; }
  .b1 { left: -18vmax; top: -22vmax; background: radial-gradient(circle, rgb(var(--c1)) 0%, rgba(var(--c1), 0) 68%); animation: drift1 26s ease-in-out infinite alternate; }
  .b2 { right: -20vmax; bottom: -26vmax; background: radial-gradient(circle, rgb(var(--c2)) 0%, rgba(var(--c2), 0) 68%); opacity: .6; animation: drift2 32s ease-in-out infinite alternate; }
  .b3 { left: 30%; top: 25%; width: 55vmax; height: 55vmax; background: radial-gradient(circle, rgb(var(--c1)) 0%, rgba(var(--c1), 0) 70%); opacity: .5; animation: drift3 38s ease-in-out infinite alternate; }
  /* Keeps white lyrics readable on bright covers. */
  .shade { position: absolute; inset: 0; background: rgba(0, 0, 0, .26); }
  .still .b { animation: none; }
  @keyframes drift1 { from { transform: translate(0, 0) scale(1); } to { transform: translate(22vw, 18vh) scale(1.15); } }
  @keyframes drift2 { from { transform: translate(0, 0) scale(1.05); } to { transform: translate(-24vw, -14vh) scale(.9); } }
  @keyframes drift3 { from { transform: translate(-10vw, 6vh) scale(.9); } to { transform: translate(12vw, -10vh) scale(1.12); } }
</style>

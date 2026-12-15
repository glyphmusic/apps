<script lang="ts">
  // Desktop Now Playing (song + lyrics, lyrics only, zen) backdrop:
  // - "cover": the playing song's cover colours fill the window and drift slowly.
  // - "artist": full-bleed artist image (falls back to moving cover colours when
  //   no artist photo exists). Sharp with a subtle bottom vignette in Zen mode;
  //   softly dimmed in split/lyrics views so text stays crisp.
  // - "off": normal app background.
  import { fade } from "svelte/transition";
  import { app } from "../../state.svelte";
  import { fx } from "../../ui.svelte";
  import { primaryArtist, trackKey } from "../../api/types";
  import { ensureCoverPalette, getCoverPalette, rgbCss } from "../../compact/cover-palette.svelte";
  import { pickArtistBanner } from "../../state/artist-cache";

  let { blurred = false }: { blurred?: boolean } = $props();

  const cur = $derived(app.player.current);
  const mode = $derived(app.npBgMode);
  const active = $derived(
    mode !== "off" && app.view === "now_playing" && !!cur && !app.videoMode,
  );
  const artistMode = $derived(active && mode === "artist");
  const zen = $derived(app.zen);

  // Preload artist metadata when artist background mode is active.
  const mainArtist = $derived(cur ? primaryArtist(cur.artist) : "");
  const artistKey = $derived(mainArtist.trim().toLowerCase());
  $effect(() => {
    if (artistMode && mainArtist) app.preloadArtist(mainArtist);
  });

  let failedUrls = $state<string[]>([]);
  const failedSet = $derived(new Set(failedUrls));
  function markFailed(url: string) {
    if (!failedUrls.includes(url)) failedUrls = [...failedUrls, url];
  }

  const artistInfo = $derived(artistKey ? (app.artists[artistKey]?.info ?? null) : null);
  const artistImg = $derived(artistMode ? pickArtistBanner(artistInfo, false, null, failedSet) : null);

  // Fade in only opacity when an uncached artist image finishes loading,
  // keeping its CSS blur filter active from the very first painted frame.
  let loadedUrl = $state<string | null>(null);
  function revealOnLoad(img: HTMLImageElement, url: string) {
    const show = () => { loadedUrl = url; };
    if (img.complete && img.naturalWidth > 0) {
      show();
      return;
    }
    img.addEventListener("load", show, { once: true });
    return { destroy() { img.removeEventListener("load", show); } };
  }

  // Cover palette is used for "cover" mode and as a smooth fallback while/if no artist image loads.
  const needPalette = $derived(active && (mode === "cover" || !artistImg));
  $effect(() => { if (needPalette && cur) ensureCoverPalette(cur); });
  const pal = $derived(needPalette ? getCoverPalette(cur) : null);
  const key = $derived(cur ? trackKey(cur) : "");
</script>

{#if active && (artistImg || pal)}
  <div data-part="player-backdrop" class="cb-host" class:blurred transition:fade|global={{ duration: fx.reduce ? 0 : 240 }} aria-hidden="true">
    {#if artistImg}
      {#key artistImg}
        <div class="ar-layer" transition:fade={{ duration: fx.reduce ? 0 : 320 }}>
          <img
            class="ar-img no-fade"
            class:zen
            class:ready={loadedUrl === artistImg}
            src={artistImg}
            alt=""
            decoding="async"
            use:revealOnLoad={artistImg}
            onerror={() => markFailed(artistImg)}
          />
          <span class="ar-scrim" class:zen></span>
        </div>
      {/key}
    {:else if pal}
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
    {/if}
  </div>
{/if}

<style>
  .cb-host { position: fixed; inset: 0; z-index: 0; pointer-events: none; overflow: hidden; contain: strict; background: #050505; transition: filter .18s ease-out; }
  .cb-host.blurred { filter: blur(14px) saturate(1.1); }
  .cb { position: absolute; inset: 0; overflow: hidden; background: linear-gradient(160deg, rgba(var(--c0), .95), rgba(var(--c0), .55) 60%, #050505), #050505; }
  /* No CSS blur: soft radial gradients look the same and stay cheap while drifting
     (blur(90px) on three moving full-window layers made opening Now Playing stutter). */
  .b { position: absolute; width: 70vmax; height: 70vmax; opacity: .75; will-change: transform; }
  .b1 { left: -18vmax; top: -22vmax; background: radial-gradient(circle closest-side, rgba(var(--c1), 1) 0%, rgba(var(--c1), .55) 35%, rgba(var(--c1), .18) 65%, rgba(var(--c1), 0) 100%); animation: drift1 26s ease-in-out infinite alternate; }
  .b2 { right: -20vmax; bottom: -26vmax; background: radial-gradient(circle closest-side, rgba(var(--c2), 1) 0%, rgba(var(--c2), .55) 35%, rgba(var(--c2), .18) 65%, rgba(var(--c2), 0) 100%); opacity: .6; animation: drift2 32s ease-in-out infinite alternate; }
  .b3 { left: 30%; top: 25%; width: 55vmax; height: 55vmax; background: radial-gradient(circle closest-side, rgba(var(--c1), 1) 0%, rgba(var(--c1), .55) 35%, rgba(var(--c1), .18) 65%, rgba(var(--c1), 0) 100%); opacity: .5; animation: drift3 38s ease-in-out infinite alternate; }
  /* Keeps white lyrics readable on bright covers. */
  .shade { position: absolute; inset: 0; background: rgba(0, 0, 0, .26); }
  .still .b { animation: none; }
  @keyframes drift1 { from { transform: translate(0, 0) scale(1); } to { transform: translate(22vw, 18vh) scale(1.15); } }
  @keyframes drift2 { from { transform: translate(0, 0) scale(1.05); } to { transform: translate(-24vw, -14vh) scale(.9); } }
  @keyframes drift3 { from { transform: translate(-10vw, 6vh) scale(.9); } to { transform: translate(12vw, -10vh) scale(1.12); } }

  /* Full-bleed artist image backdrop */
  .ar-layer { position: absolute; inset: 0; overflow: hidden; }
  .ar-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center 22%;
    display: block;
    opacity: 0;
    transform: scale(1.04);
    filter: blur(18px) saturate(1.08) brightness(.72);
    transition: opacity .38s ease-out, filter .45s ease-out, transform .45s ease-out;
  }
  .ar-img.ready {
    opacity: 1;
  }
  .ar-img.zen {
    transform: scale(1);
    filter: none;
  }
  .ar-scrim {
    position: absolute;
    inset: 0;
    background: linear-gradient(180deg, rgba(0, 0, 0, .42) 0%, rgba(0, 0, 0, .52) 55%, rgba(0, 0, 0, .72) 100%);
    transition: background .45s ease-out;
  }
  .ar-scrim.zen {
    background: linear-gradient(180deg, rgba(0, 0, 0, .14) 0%, rgba(0, 0, 0, .02) 38%, rgba(0, 0, 0, .18) 72%, rgba(0, 0, 0, .62) 100%);
  }
</style>

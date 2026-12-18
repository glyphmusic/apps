<script lang="ts">
  // now_playing.rs mode_switch + mode_segment: "Song + lyrics" / "Lyrics" /
  // "Zen" as one segmented control. Container p 3, gap 2, radius 10, hsla
  // 0 0 6 % .82, 1 px white 10 % border. Segment h 28, px 10, radius 7, gap
  // 6, 12.5 px medium, 14 px icon; the active one is filled white with black
  // text, the others white 65 % (hover 95 % + white 8 % fill).
  import Icon from "../../components/Icon.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { tip } from "../../ui.svelte";
  import { videoBeta } from "../../video-beta.svelte";
  import { smoothSize } from "../../motion";
  let { minimal = false }: { minimal?: boolean } = $props();
  const segs = $derived([
    {
      icon: app.showLyrics ? "layout-split" : "music-2",
      label: app.showLyrics ? t("np.mode.split") : t("np.mode.song"),
      on: !app.zen && !app.lyricsOnly && !app.videoMode,
      run: () => { app.zen = false; app.videoMode = false; app.lyricsOnly = false; },
    },
    ...(app.showLyrics
      ? [{
          icon: "text-center",
          label: t("np.mode.lyrics"),
          on: !app.zen && app.lyricsOnly && !app.videoMode,
          run: () => { app.zen = false; app.videoMode = false; app.lyricsOnly = true; },
        }]
      : []),
    ...(videoBeta.on
      ? [{
          icon: "tv",
          label: t("np.mode.video"),
          on: !app.zen && app.videoMode,
          run: () => { app.zen = false; app.lyricsOnly = false; app.videoMode = true; },
        }]
      : []),
    {
      icon: "maximize-2",
      label: t("np.mode.zen"),
      on: app.zen,
      run: () => { app.videoMode = false; app.zen = true; },
    },
  ]);
</script>

<div class="ms ink-light" class:minimal use:smoothSize={{ axis: "x", duration: minimal ? 0 : 260 }} onpointerdown={(e) => e.stopPropagation()} onmousedown={(e) => e.stopPropagation()} onclick={(e) => e.stopPropagation()} role="presentation">
  {#each segs as s}
    <button
      class="seg"
      class:on={s.on}
      type="button"
      aria-label={s.label}
      use:tip={minimal ? s.label : undefined}
      onpointerdown={(e) => e.stopPropagation()}
      onclick={(e) => { e.stopPropagation(); s.run(); }}
    ><Icon name={s.icon} size={14} />{#if !minimal}{s.label}{/if}</button>
  {/each}
</div>

<style>
  .ms { display: inline-flex; align-items: center; gap: 2px; padding: 3px; border-radius: var(--corner-md); background: #161618; }
  .ms.minimal { padding: 0; background: transparent; gap: 2px; }
  .seg { display: flex; align-items: center; justify-content: center; gap: 6px; height: 28px; padding: 0 12px; border-radius: var(--corner-control); font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .6); transition: background-color .14s ease-out, color .14s ease-out; }
  .ms.minimal .seg { width: 28px; padding: 0; border-radius: var(--corner-control); }
  .seg :global(.ic) { color: rgba(255, 255, 255, .55); transition: color .14s ease-out; }
  .seg:hover { background: rgba(255, 255, 255, .09); color: var(--text); }
  .seg:hover :global(.ic) { color: var(--text); }
  .seg.on, .seg.on:hover { background: rgba(255, 255, 255, .14); color: var(--text); font-weight: 500; }
  .seg.on :global(.ic), .seg.on:hover :global(.ic) { color: var(--text); }
</style>

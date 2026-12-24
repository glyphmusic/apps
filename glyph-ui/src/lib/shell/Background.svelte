<script lang="ts">
  // The glow field behind everything (visuals/glow.rs): theme glow colours,
  // the playing song's palette (from its cover), a new shape per song unless
  // one is fixed in Settings > Appearance. A background picture (own or a
  // plugin's, backgrounds.svelte.ts) replaces the glow: darkened and
  // optionally blurred, text ink from its brightness.
  import { untrack } from "svelte";
  import { Glow, canBlurField, paletteFromSeed, presetFromSeed, hex, type GlowShape, type Palette, type RenderMode } from "../glow";
  import { app } from "../state.svelte";
  import { phone } from "../compact/cstate.svelte";
  import { THEMES, solidBase, themeColors } from "../theme";
  import { trackKey } from "../api/types";
  import { fx, setGlow, setContrastMode } from "../ui.svelte";
  import { activity } from "../window-activity.svelte";
  import { t } from "../i18n.svelte";
  import { bgItem, bgUrl, bgs, isVideoBg, loadBackgrounds, pictureLuma } from "../backgrounds.svelte";
  import { ensureCoverPalette, getCoverPalette } from "../compact/cover-palette.svelte";

  let { blurred = false }: { blurred?: boolean } = $props();

  let glowEl = $state<HTMLCanvasElement | undefined>();
  let asciiEl = $state<HTMLCanvasElement | undefined>();
  let bgVideoEl = $state<HTMLVideoElement | undefined>();
  let glow = $state<Glow | null>(null);

  // The background picked in Settings > Appearance (null while unknown or gone).
  const picId = $derived(app.config?.visuals.bg_image || "");
  let lastRefreshedPic = "";
  $effect(() => {
    if (!picId) { lastRefreshedPic = ""; return; }
    if (!bgs.loaded || (!bgUrl(picId) && lastRefreshedPic !== picId)) {
      lastRefreshedPic = picId;
      void loadBackgrounds();
    }
  });
  const picItem = $derived(picId ? bgItem(picId) : null);
  const picUrl = $derived(picItem?.url ?? null);
  const picIsVideo = $derived(isVideoBg(picItem));
  const picDim = $derived(Math.min(0.9, Math.max(0, app.config?.visuals.bg_dim ?? 0.35)));
  const bgBlur = $derived(Math.min(1, Math.max(0, app.config?.visuals.bg_blur ?? 0.4)));
  const bgBlurPx = $derived(Math.round(bgBlur * 40));
  const blurField = $derived(!app.compact && canBlurField(bgBlurPx));
  const bgBlurScale = $derived(bgBlur > 0 ? 1 + bgBlur * 0.08 : 1);
  const solid = $derived(!app.config || app.config.visuals.glow_shape === "solid" || !!picUrl);
  // Settings > Appearance > Animations. A canvas keeps the kind of drawing it
  // started with, so a switch brings new canvases (the {#key} below). A
  // graphics card that failed here stays off (`gpu_blocked`).
  const renderMode = $derived<RenderMode>(app.config?.visuals.render_mode === "cpu" || app.config?.visuals.gpu_blocked ? "cpu" : "gpu");

  /** The graphics card failed: stay on the processor on this device and say so once. */
  function gpuFailed() {
    if (!app.config || app.config.visuals.gpu_blocked) return;
    void app.setConfig((c) => { c.visuals.render_mode = "cpu"; c.visuals.gpu_blocked = true; });
    app.toast(t("toast.gpu_fallback"), "info");
  }
  const baseColor = $derived(solidBase(app.config?.visuals));
  const baseCss = $derived(`#${baseColor.toString(16).padStart(6, "0")}`);

  $effect(() => {
    if (solid || !glowEl || !asciiEl) {
      glow = null;
      return;
    }
    const g = new Glow(glowEl, asciiEl, untrack(() => renderMode));
    g.onGpuFail = () => untrack(gpuFailed);
    if (g.failReason) queueMicrotask(gpuFailed);
    glow = g;
    setGlow(g);
    return () => {
      g.destroy();
      glow = null;
    };
  });

  // Text ink on a picture/GIF/video: dark when effective brightness (after dimming)
  // crosses the WCAG dark-vs-light contrast midpoint (~0.45 sRGB / ~0.22 linear).
  let picLuma = $state<number | null>(null);
  $effect(() => {
    const u = picUrl;
    const isVid = picIsVideo;
    picLuma = null;
    if (!u) return;
    let alive = true;
    void pictureLuma(u, isVid).then((l) => { if (alive) picLuma = l; });
    return () => { alive = false; };
  });
  const effectivePicLin = $derived.by(() => {
    if (picLuma == null) return 0;
    const srgb = Math.min(1, Math.max(0, picLuma * (1 - picDim)));
    return srgb <= 0.04045 ? srgb / 12.92 : Math.pow((srgb + 0.055) / 1.055, 2.4);
  });
  const staticInk = $derived(picUrl ? effectivePicLin > 0.22 : false);
  const contrastPref = $derived(picUrl ? (app.config?.visuals.contrast || "auto") : "light");
  $effect(() => { setContrastMode(contrastPref); });

  $effect(() => {
    if (solid) setGlow(null, staticInk);
  });

  $effect(() => {
    if (solid) {
      setGlow(null, staticInk);
      return;
    }
    if (!glow) return;
    const compact = app.compact;
    const v = app.config!.visuals;
    const c = themeColors(v.theme);
    glow.opts = { intensity: v.intensity, reactivity: v.music_reactivity, reduce: fx.reduce, compact, titlebarDots: !compact, solid: false, base: c.base, perf: !!v.performance_mode, blurPx: bgBlurPx, blurField };
    glow.refreshLayout();
    glow.setTheme(c.glow ? (c.glow.map(hex) as Palette) : null);
  });

  const videoActive = $derived(
    app.videoMode && (app.compact ? (phone.npOpen || phone.npRise > 0) : app.view === "now_playing"),
  );
  const compactCovered = $derived(app.compact && phone.npMounted);
  const desktopCovered = $derived(
    !app.compact && app.view === "now_playing" && app.npBgMode !== "off" && !!app.player.current && !app.videoMode,
  );
  const pauseBackground = $derived(activity.thermalLimited || app.splash || app.settingsOpen || app.onboarding || videoActive || compactCovered || desktopCovered ||
    (!activity.focused && !!app.config?.visuals.throttle_unfocused));
  $effect(() => { glow?.setPaused(pauseBackground); });
  $effect(() => { if (glow) glow.playing = app.playing; });

  const pauseVideo = $derived(fx.reduce || activity.hidden || pauseBackground);
  $effect(() => {
    const el = bgVideoEl;
    if (!el || !picIsVideo) return;
    if (pauseVideo) {
      el.pause();
    } else {
      void el.play().catch(() => {});
    }
  });

  // Shape and colours follow the song (skipped completely in solid mode).
  let lastTrackKey = "";
  $effect(() => {
    if (solid || !glow || !app.config) {
      lastTrackKey = "";
      return;
    }
    const g = glow;
    const cur = app.player.current, fixed = app.config.visuals.glow_shape as GlowShape;
    const key = cur ? trackKey(cur) : "";
    g.setPreset((fixed as Exclude<GlowShape, "" | "solid">) || (cur ? presetFromSeed(key) : "strahl"));
    // PlayerBar and mobile controls use the same cache. Starting the lookup
    // here avoids a second cover request and a second image decode on a song
    // change. Reading the cache, before the check below, also reruns this
    // effect when the palette lands.
    if (cur) ensureCoverPalette(cur);
    const palette = cur ? getCoverPalette(cur) : null;
    const changed = key !== lastTrackKey;
    lastTrackKey = key;
    if (!cur) { if (changed) g.setPalette(null); return; }
    if (changed) g.kick();
    if (palette) g.setPalette(palette);
    else if (changed) g.setPalette(paletteFromSeed(key));
  });
  void THEMES;
</script>

{#if picUrl}
  <div class="bg solid" style:background={baseCss}></div>
  {#if picIsVideo}
    <video
      bind:this={bgVideoEl}
      class="bg pic pic-vid"
      class:blurred
      class:has-blur={bgBlur > 0}
      class:video-off={videoActive}
      src={picUrl}
      muted
      loop
      playsinline
      autoplay={!pauseVideo}
      style:--bg-blur="{bgBlurPx}px"
      style:--bg-scale={bgBlurScale}
    ></video>
  {:else}
    <div
      class="bg pic"
      class:blurred
      class:has-blur={bgBlur > 0}
      style:background-image={`url("${picUrl}")`}
      style:--bg-blur="{bgBlurPx}px"
      style:--bg-scale={bgBlurScale}
    ></div>
  {/if}
  <div class="bg pic-dim" style:opacity={picDim}></div>
{:else if solid}
  <div class="bg solid" style:background={baseCss}></div>
{:else}
  {#key renderMode}
    <canvas
      class="bg glow"
      class:blurred
      class:blurField
      class:has-blur={bgBlur > 0 && !app.compact && !blurField}
      class:video-off={videoActive}
      style:--bg-blur="{bgBlurPx}px"
      style:--bg-scale={bgBlurScale}
      bind:this={glowEl}
    ></canvas>
    <canvas
      class="bg ascii"
      class:blurred
      class:blurField
      class:has-blur={bgBlur > 0 && !app.compact && !blurField}
      class:video-off={videoActive}
      style:--bg-blur="{bgBlurPx}px"
      style:--bg-scale={bgBlurScale}
      bind:this={asciiEl}
    ></canvas>
  {/key}
{/if}

<style>
  .bg { position: fixed; inset: 0; width: 100%; height: 100%; pointer-events: none; contain: strict; transition: filter .18s ease-out; }
  .bg.video-off { display: none; }
  .bg.solid { z-index: 0; transition: none; }
  /* The background fills the window; blur scales slightly past the edges so they stay clean. */
  .bg.pic { z-index: 0; background-size: cover; background-position: center; }
  .bg.pic-vid { object-fit: cover; }
  .bg.has-blur { filter: blur(var(--bg-blur, 0px)); transform: scale(var(--bg-scale, 1)); }
  .bg.blurred { filter: blur(14px) saturate(1.1); }
  .bg.has-blur.blurred { filter: blur(calc(var(--bg-blur, 0px) + 14px)) saturate(1.1); }
  .bg.pic-dim { z-index: 0; background: #000; transition: opacity .18s ease-out; }
  .glow { z-index: 0; image-rendering: auto; }
  .ascii { z-index: 0; image-rendering: pixelated; }
  .bg.blurField { image-rendering: auto; transform: scale(var(--bg-scale, 1)); }
</style>

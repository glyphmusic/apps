<script lang="ts">
  // profile.rs crop_dialog: crop dialog for a picked profile picture or
  // banner. Panel w 528 (stage 480 + 2 x 24), p 24, radius 12, bg
  // hsla(0,0,.09,.99), gap 18. Title 20 bold white 95 % + close icon (18,
  // white 60 %); stage 480 x 320, radius 8, white 4 %, the picture under
  // four 60 % black shades and a 2 px white 95 % frame (round for the
  // picture, radius 8 for the banner); drag moves, wheel zooms; zoom slider
  // (220 px) between two image icons; reset (text button, h 36), cancel
  // (h 36 px 18), apply (primary, h 36 px 18). One instance renders: the
  // first one mounted (Profile page, or the overlay layer if the lead adds it).
  import { onMount } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import ModalLayer from "../../overlays/ModalLayer.svelte";
  import Button from "../../components/Button.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import Icon from "../../components/Icon.svelte";
  import ThinBar from "../../components/ThinBar.svelte";
  import Decode from "../../components/Decode.svelte";
  import { t } from "../../i18n.svelte";
  import { app } from "../../state.svelte";
  import { press } from "../../ui.svelte";
  import { applyCrop, cancelCrop, clampCrop, crop, CROP_MAX_ZOOM, CROP_STAGE, cropRect, cropScale, cropWindow } from "./crop.svelte";

  const me = Symbol("crop");
  onMount(() => {
    if (!crop.host) crop.host = me;
    return () => { if (crop.host === me) crop.host = null; };
  });
  // A second mounted instance takes over when the first goes away.
  $effect(() => { if (!crop.host) crop.host = me; });

  const d = $derived(crop.dlg);
  const [sw, sh] = CROP_STAGE;
  const win = $derived(d ? cropWindow(d.banner) : [0, 0]);
  const vx = $derived((sw - win[0]) / 2), vy = $derived((sh - win[1]) / 2);
  const s = $derived(d ? cropScale(d) : 1);
  const rect = $derived(d ? cropRect(d.w, d.h, d.banner, d) : [0, 0, 1, 1]);
  const frac = $derived(d ? (d.zoom - 1) / (CROP_MAX_ZOOM - 1) : 0);
  // Small screens: the 480 x 320 stage scales down so the whole panel fits.
  let vw = $state(typeof window === "undefined" ? 1024 : window.innerWidth);
  // Measure again each time the dialog opens, not only on resize events.
  $effect(() => { if (d) vw = window.innerWidth; });
  const pad = $derived(vw < 560 ? 16 : 24);
  // Phone: a full-screen stage like the phone "new playlist" screen; the crop
  // area takes the width minus the stage's 20 px sides.
  const fit = $derived(app.compact
    ? Math.min(1, Math.max(0.4, (vw - 40) / sw))
    : Math.min(1, Math.max(0.4, (vw - 24 - pad * 2) / sw)));

  // One finger (or the mouse) moves the picture, two fingers pinch to zoom.
  const pts = new Map<number, { x: number; y: number }>();
  let drag: { mx: number; my: number; ox: number; oy: number } | null = null;
  let pinch: { dist: number; zoom: number } | null = null;
  function spread() {
    const [a, b] = [...pts.values()];
    return Math.hypot(a.x - b.x, a.y - b.y);
  }
  function down(e: PointerEvent) {
    if (!d || e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    pts.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (pts.size === 2) { drag = null; pinch = { dist: Math.max(1, spread()), zoom: d.zoom }; }
    else if (pts.size === 1) drag = { mx: e.clientX, my: e.clientY, ox: d.cx, oy: d.cy };
  }
  function move(e: PointerEvent) {
    if (!d || !pts.has(e.pointerId)) return;
    pts.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (pinch && pts.size >= 2) {
      d.zoom = pinch.zoom * (spread() / pinch.dist);
      clampCrop(d);
      return;
    }
    if (!drag) return;
    const sc = cropScale(d);
    d.cx = drag.ox - (e.clientX - drag.mx) / fit / Math.max(1, d.w * sc);
    d.cy = drag.oy - (e.clientY - drag.my) / fit / Math.max(1, d.h * sc);
    clampCrop(d);
  }
  function up(e: PointerEvent) {
    pts.delete(e.pointerId);
    pinch = null;
    // The finger left after a pinch carries on moving from where it is.
    const rest = [...pts.values()][0];
    drag = rest && d ? { mx: rest.x, my: rest.y, ox: d.cx, oy: d.cy } : null;
  }
  function wheel(e: WheelEvent) {
    if (!d) return;
    e.preventDefault();
    d.zoom = d.zoom * (1 + e.deltaY / 400);
    clampCrop(d);
  }
  function key(e: KeyboardEvent) {
    if (crop.host === me && d && e.key === "Escape") { e.stopPropagation(); cancelCrop(); }
  }
  function zoomTo(f: number) { if (d) { d.zoom = 1 + f * (CROP_MAX_ZOOM - 1); clampCrop(d); } }
  function reset() { if (d) { d.zoom = 1; d.cx = 0.5; d.cy = 0.5; } }
</script>

<svelte:window onkeydown={key} bind:innerWidth={vw} />

{#snippet stage()}
{#if d}
  <div class="box" style:width="{sw * fit}px" style:height="{sh * fit}px">
  <div class="stage" style:width="{sw}px" style:height="{sh}px" style:transform={fit < 1 ? `scale(${fit})` : undefined} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onwheel={wheel} role="presentation">
    <img src={d.url} alt="" draggable="false" style:left="{vx - rect[0] * s}px" style:top="{vy - rect[1] * s}px" style:width="{d.w * s}px" style:height="{d.h * s}px" />
    <div class="shade" style:left="0" style:top="0" style:width="{sw}px" style:height="{vy}px"></div>
    <div class="shade" style:left="0" style:top="{vy + win[1]}px" style:width="{sw}px" style:height="{Math.max(0, sh - vy - win[1])}px"></div>
    <div class="shade" style:left="0" style:top="{vy}px" style:width="{vx}px" style:height="{win[1]}px"></div>
    <div class="shade" style:left="{vx + win[0]}px" style:top="{vy}px" style:width="{Math.max(0, sw - vx - win[0])}px" style:height="{win[1]}px"></div>
    <div class="frame" class:round={!d.banner} style:left="{vx}px" style:top="{vy}px" style:width="{win[0]}px" style:height="{win[1]}px"></div>
  </div>
  </div>
  <div class="slider">
    <Icon name="image" size={14} color="rgba(255,255,255,.6)" />
    <ThinBar ariaLabel={t("profile.crop.zoom")} valueText={`${Math.round((d?.zoom ?? 1) * 100)}%`} width={Math.min(220, sw * fit - 80)} value={frac} onpick={zoomTo} />
    <Icon name="image" size={20} color="rgba(255,255,255,.6)" />
  </div>
{/if}
{/snippet}

{#if d && crop.host === me && app.compact}
  <div class="m-stage" transition:fade|global={{ duration: 200 }} role="dialog" aria-modal="true" aria-label={t(d.banner ? "profile.crop.banner" : "profile.crop.avatar")} tabindex="-1">
    <div class="m-inner" in:fly|global={{ y: 16, duration: 240, easing: cubicOut }} out:fly|global={{ y: 8, duration: 150, easing: cubicOut }}>
      <h1 class="m-title"><Decode text={t(d.banner ? "profile.crop.banner" : "profile.crop.avatar")} key="mob-crop" /></h1>
      {@render stage()}
      <div class="m-acts">
        <button type="button" class="m-btn m-cancel" use:press onclick={cancelCrop}>{t("dialog.cancel")}</button>
        <button type="button" class="m-btn m-create" use:press onclick={applyCrop}>{t("profile.crop.apply")}</button>
      </div>
    </div>
  </div>
{:else if d && crop.host === me}
  <div transition:fade|global={{ duration: 180 }}>
    <ModalLayer dim={0.55} onbackdrop={cancelCrop}>
      <div class="panel" style:width="{sw * fit + pad * 2}px" style:padding="{pad}px" transition:fly|global={{ y: 8, duration: 180, easing: cubicOut }} role="dialog">
        <div class="head">
          <div class="title">{t(d.banner ? "profile.crop.banner" : "profile.crop.avatar")}</div>
          <IconButton name="x" size={18} color="rgba(255,255,255,.6)" onclick={cancelCrop} />
        </div>
        {@render stage()}
        <div class="foot">
          <Button kind="text" class="b36" onclick={reset}>{t("profile.crop.reset")}</Button>
          <span class="sp"></span>
          <Button class="b36" onclick={cancelCrop}>{t("dialog.cancel")}</Button>
          <Button kind="primary" class="b36" onclick={applyCrop}>{t("profile.crop.apply")}</Button>
        </div>
      </div>
    </ModalLayer>
  </div>
{/if}

<style>
  .panel { padding: 24px; border-radius: var(--corner-lg); background: rgba(23, 23, 23, .99); display: flex; flex-direction: column; gap: 18px; font-family: var(--font); }
  .head { display: flex; align-items: center; }
  .title { flex: 1; font-size: calc(20px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .95); }
  .box { position: relative; flex: none; }
  .stage { position: absolute; left: 0; top: 0; transform-origin: 0 0; border-radius: var(--corner-md); overflow: hidden; background: rgba(255, 255, 255, .04); cursor: grab; touch-action: none; }
  .stage:active { cursor: grabbing; }
  .stage img { position: absolute; max-width: none; pointer-events: none; }
  .shade { position: absolute; background: rgba(0, 0, 0, .6); pointer-events: none; }
  .frame { position: absolute; border: 2px solid rgba(255, 255, 255, .95); border-radius: var(--corner-md); pointer-events: none; }
  .frame.round { border-radius: 50%; }
  .slider { display: flex; align-items: center; justify-content: center; gap: 12px; }
  .foot { display: flex; align-items: center; gap: 8px; }
  .sp { flex: 1; min-width: 0; }
  .foot :global(.b36) { height: 36px; }
  .foot :global(.text.b36) { font-size: var(--sm); }
  .foot :global(.default.b36), .foot :global(.primary.b36) { padding: 0 18px; }
  .m-stage .slider { margin-top: -6px; }

  /* Phone: same full-screen stage, title and buttons as the phone "new
     playlist" screen (overlays/NameDialog.svelte m-*). */
  .m-stage {
    position: fixed;
    inset: 0;
    z-index: 95;
    background: rgba(8, 8, 10, .42);
    backdrop-filter: blur(18px);
    -webkit-backdrop-filter: blur(18px);
    padding: max(24px, var(--safe-top, env(safe-area-inset-top))) 20px max(28px, var(--safe-bottom, env(safe-area-inset-bottom)));
    display: flex;
    align-items: center;
    justify-content: center;
    font-family: var(--font);
  }
  .m-inner {
    width: 100%;
    margin-bottom: 6vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 24px;
  }
  .m-title {
    margin: 0;
    font-size: calc(19px * var(--k));
    font-weight: 600;
    letter-spacing: -0.01em;
    color: rgba(255, 255, 255, .92);
    text-align: center;
  }
  .m-stage .stage { border-radius: var(--corner-md); }
  .m-acts {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
  }
  .m-btn {
    height: 40px;
    padding: 0 22px;
    border-radius: var(--corner-control);
    font-size: calc(14px * var(--k));
    font-weight: 600;
    cursor: pointer;
    transition: background-color .14s ease-out, opacity .14s ease-out, transform .14s var(--ease);
  }
  .m-cancel { background: #202022; color: rgba(255, 255, 255, .88); }
  .m-cancel:active { background: #2c2c30; }
  .m-create { padding: 0 26px; background: #fff; color: #000; }
  .m-create:active { opacity: .86; }
  @media (max-width: 559px) {
    .foot { gap: 6px; }
    .foot :global(.default.b36), .foot :global(.primary.b36) { padding: 0 14px; }
  }
</style>

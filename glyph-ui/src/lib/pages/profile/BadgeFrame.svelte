<script lang="ts">
  // Admin badge avatar frame: the same dialog as the profile picture crop
  // (pages/profile/CropDialog.svelte). The stage shows the own picture at the
  // real size (the frame sits at 128 % of it), drag moves the frame, the wheel
  // and the slider zoom it, arrow keys nudge. Saved is only the transparent
  // 512 x 512 overlay.
  import { onMount } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { glassFade } from "../../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import ModalLayer from "../../overlays/ModalLayer.svelte";
  import Button from "../../components/Button.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import Icon from "../../components/Icon.svelte";
  import ThinBar from "../../components/ThinBar.svelte";
  import Decode from "../../components/Decode.svelte";
  import Avatar from "./Avatar.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { press } from "../../ui.svelte";

  let { image, busy, cancel, save }: {
    image: HTMLImageElement;
    busy: boolean;
    cancel: () => void;
    save: (png: string) => void;
  } = $props();

  let canvas: HTMLCanvasElement;
  let panel = $state<HTMLDivElement>();
  let zoom = $state(100);
  let x = $state(0);
  let y = $state(0);
  let drag: { id: number; left: number; top: number } | null = null;
  let vw = $state(typeof window === "undefined" ? 1024 : window.innerWidth);
  let vh = $state(typeof window === "undefined" ? 800 : window.innerHeight);
  const clamp = (v: number) => Math.min(0.5, Math.max(-0.5, v));
  const pad = $derived(vw < 560 ? 16 : 24);
  const stage = $derived(app.compact
    ? Math.min(320, vw - 40, Math.max(160, vh - 300))
    : Math.min(320, vw - 24 - pad * 2, Math.max(160, vh - 320)));

  // Preview and export use the same square: the picture is 100/128 of it, so
  // the frame lines up with Avatar.svelte.
  $effect(() => {
    const ctx = canvas.getContext("2d")!;
    const size = canvas.width;
    const scale = size * zoom / 100 / Math.max(image.naturalWidth, image.naturalHeight);
    const w = image.naturalWidth * scale;
    const h = image.naturalHeight * scale;
    ctx.clearRect(0, 0, size, size);
    ctx.drawImage(image, (0.5 + x) * size - w / 2, (0.5 + y) * size - h / 2, w, h);
  });

  function start(e: PointerEvent) {
    if (busy || e.button !== 0 || drag) return;
    canvas.setPointerCapture(e.pointerId);
    drag = { id: e.pointerId, left: e.clientX - x * canvas.clientWidth, top: e.clientY - y * canvas.clientHeight };
  }
  function move(e: PointerEvent) {
    if (!busy && drag?.id === e.pointerId) {
      x = clamp((e.clientX - drag.left) / canvas.clientWidth);
      y = clamp((e.clientY - drag.top) / canvas.clientHeight);
    }
  }
  function nudge(e: KeyboardEvent) {
    if (busy || !["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) return;
    e.preventDefault();
    const step = (e.shiftKey ? 10 : 1) / canvas.clientWidth;
    if (e.key === "ArrowLeft") x = clamp(x - step);
    if (e.key === "ArrowRight") x = clamp(x + step);
    if (e.key === "ArrowUp") y = clamp(y - step);
    if (e.key === "ArrowDown") y = clamp(y + step);
  }
  function wheel(e: WheelEvent) {
    e.preventDefault();
    if (!busy) zoom = Math.max(40, Math.min(200, Math.round(zoom * (1 + e.deltaY / 400))));
  }
  function reset() {
    x = y = 0;
    zoom = 100;
  }

  onMount(() => {
    if (app.compact) return;
    const previous = document.activeElement;
    canvas.focus({ preventScroll: true });
    return () => {
      if (previous instanceof HTMLElement) previous.focus({ preventScroll: true });
    };
  });

  function close() {
    if (!busy) cancel();
  }
  function key(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === "Tab" && !app.compact) {
      if (!panel) return;
      const items = [...panel.querySelectorAll<HTMLElement>("button:enabled, [tabindex='0']")].filter((el) => !el.hasAttribute("disabled"));
      if (!items.length) return;
      const first = items[0], last = items[items.length - 1];
      if (e.shiftKey ? document.activeElement === first : document.activeElement === last) {
        e.preventDefault();
        (e.shiftKey ? last : first).focus();
      }
    }
  }
</script>

<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} onkeydowncapture={key} />

{#snippet stageBox()}
  <div class="box" style:width="{stage}px">
    <div class="stage" onwheel={wheel} role="presentation">
      <Avatar src={app.ownAvatarUrl} size={250} />
      <canvas bind:this={canvas} width="512" height="512" tabindex="0"
        aria-label={t("admin.badges.move")} onkeydown={nudge} onpointerdown={start} onpointermove={move}
        onlostpointercapture={() => (drag = null)}></canvas>
    </div>
  </div>
{/snippet}

{#if app.compact}
  <div class="m-stage" transition:fade|global={{ duration: 200 }} role="dialog" aria-modal="true" aria-label={t("admin.badges.frame")} tabindex="-1">
    <div class="m-inner" in:fly|global={{ y: 16, duration: 240, easing: cubicOut }} out:fly|global={{ y: 8, duration: 150, easing: cubicOut }}>
      <h1 class="m-title"><Decode text={t("admin.badges.frame")} key="mob-badge-frame" /></h1>
      {@render stageBox()}
      <div class="m-acts">
        <button type="button" class="m-btn m-cancel" disabled={busy} use:press onclick={close}>{t("dialog.cancel")}</button>
        <button type="button" class="m-btn m-create" disabled={busy} use:press onclick={() => save(canvas.toDataURL())}>{t("common.save")}</button>
      </div>
    </div>
  </div>
{:else}
  <div transition:glassFade={{ duration: 180 }}>
    <ModalLayer dim={0.55} onbackdrop={close}>
      <div bind:this={panel} class="panel" style:padding="{pad}px" transition:fly|global={{ y: 8, duration: 180, easing: cubicOut }} role="dialog" aria-modal="true" aria-label={t("admin.badges.frame")}>
        <div class="head">
          <div class="title">{t("admin.badges.frame")}</div>
          <IconButton name="x" size={18} color="rgba(255,255,255,.6)" label={t("common.cancel")} disabled={busy} onclick={close} />
        </div>
        {@render stageBox()}
        <div class="hint">{t("admin.badges.move")}</div>
        <div class="slider">
          <Icon name="image" size={14} color="rgba(255,255,255,.6)" />
          <ThinBar ariaLabel={t("profile.crop.zoom")} valueText={`${zoom}%`} width={Math.min(220, stage - 80)}
            value={(zoom - 40) / 160} disabled={busy} onpick={(f) => (zoom = Math.round(40 + f * 160))} />
          <Icon name="image" size={20} color="rgba(255,255,255,.6)" />
        </div>
        <div class="foot">
          <Button kind="text" class="b36" disabled={busy} onclick={reset}>{t("profile.crop.reset")}</Button>
          <span class="sp"></span>
          <Button class="b36" disabled={busy} onclick={close}>{t("dialog.cancel")}</Button>
          <Button kind="primary" class="b36" disabled={busy} onclick={() => save(canvas.toDataURL())}>{t("common.save")}</Button>
        </div>
      </div>
    </ModalLayer>
  </div>
{/if}

<style>
  .panel { width: min(528px, 100vw - 24px); max-height: calc(100dvh - 2 * var(--titlebar-h) - 24px); overflow: auto; overscroll-behavior: contain; border-radius: 12px; background: rgba(23,23,23,.99); display: flex; flex-direction: column; gap: 18px; font-family: var(--font); }
  .head { display: flex; align-items: center; }
  .title { flex: 1; font-size: calc(20px * var(--k)); font-weight: 700; color: rgba(255,255,255,.95); }
  .box { flex: none; align-self: center; border-radius: 8px; background: rgba(255,255,255,.04); }
  .stage { position: relative; display: grid; place-items: center; grid-template: 100% / 100%; width: 100%; aspect-ratio: 1; }
  .stage :global(.av-wrap) { max-width: 78.125%; max-height: 78.125%; }
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: 8px; cursor: grab; touch-action: none; }
  canvas:active { cursor: grabbing; }
  .hint { text-align: center; font-size: var(--sm); color: var(--dim); }
  .slider { display: flex; align-items: center; justify-content: center; gap: 12px; }
  .foot { display: flex; align-items: center; gap: 8px; }
  .sp { flex: 1; min-width: 0; }
  .foot :global(.b36) { height: 36px; }
  .foot :global(.text.b36) { font-size: var(--sm); }
  .foot :global(.default.b36), .foot :global(.primary.b36) { padding: 0 18px; }

  /* Phone: the same full-screen stage, title and buttons as the phone crop. */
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
  .m-inner { width: 100%; margin-bottom: 6vh; display: flex; flex-direction: column; align-items: center; gap: 24px; }
  .m-title { margin: 0; font-size: calc(19px * var(--k)); font-weight: 600; letter-spacing: -0.01em; color: rgba(255, 255, 255, .92); text-align: center; }
  .m-stage .box { background: rgba(255, 255, 255, .04); }
  .m-acts { display: flex; align-items: center; justify-content: center; gap: 10px; }
  .m-btn { height: 40px; padding: 0 22px; border-radius: 10px; font-size: calc(14px * var(--k)); font-weight: 600; cursor: pointer; transition: background-color .14s ease-out, opacity .14s ease-out; }
  .m-cancel { background: #202022; color: rgba(255, 255, 255, .88); }
  .m-cancel:active { background: #2c2c30; }
  .m-create { padding: 0 26px; background: #fff; color: #000; }
  .m-create:active { opacity: .86; }
  .m-btn:disabled { opacity: .45; cursor: default; }
  @media (max-width: 559px) {
    .foot { gap: 6px; }
    .foot :global(.default.b36), .foot :global(.primary.b36) { padding: 0 14px; }
  }
</style>

<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { drag, quietWhileMoving, sheetIn, sheetOut, shouldClose } from "../../compact/cstate.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import { dialogFocus } from "../../dialog-focus";
  import { t } from "../../i18n.svelte";
  import ModalLayer from "../../overlays/ModalLayer.svelte";
  import { app } from "../../state.svelte";
  import { fx } from "../../ui.svelte";
  import type { Snippet } from "svelte";

  let { title, close, leading, actions, initial, children }: {
    title: string; close: () => void; leading?: Snippet; actions?: Snippet; initial?: string; children: Snippet;
  } = $props();
  let pull = $state(0);
  function zoom(node: HTMLElement, duration: number) {
    if (fx.reduce) return { duration: 0 };
    quietWhileMoving(duration);
    return scale(node, { start: .97, duration, easing: cubicOut });
  }
  function enter(node: HTMLElement) {
    return app.compact ? sheetIn(node) : zoom(node, 180);
  }
  function leave(node: HTMLElement) {
    return app.compact ? sheetOut(node) : zoom(node, 140);
  }
</script>

<div class="overlay" class:mobile={app.compact}>
  <div class="shade" transition:fade|global={{ duration: fx.reduce ? 0 : 160 }}></div>
  <ModalLayer dim={0} onbackdrop={close}>
    <div class="panel" data-part="dialog" role="dialog" aria-modal="true" aria-label={title} tabindex="-1"
      use:dialogFocus={initial} in:enter|global out:leave|global
      class:settle={!pull && !fx.reduce} style:transform={pull ? `translateY(${pull}px)` : undefined}
      use:drag={{
        axis: "y", onlyAtTop: () => app.compact,
        move: (_, dy) => pull = Math.max(0, dy),
        end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) close(); else pull = 0; },
      }}>
      <header>
        {#if app.compact}<span class="handle"></span>{/if}
        {@render leading?.()}
        <h2>{title}</h2>
        {@render actions?.()}
        <IconButton name="x" size={18} box={app.compact ? 44 : 34} label={t("common.close")} notip={app.compact} onclick={close} />
      </header>
      {@render children()}
    </div>
  </ModalLayer>
</div>

<style>
  .overlay { position: fixed; inset: 0; z-index: 80; pointer-events: none; }
  .shade { position: absolute; inset: 0; background: rgba(0,0,0,.55); }
  .panel { display: flex; flex-direction: column; width: min(520px, 100vw - 32px); max-height: min(640px, 100% - 32px); background: #161616; border-radius: 14px; overflow: hidden; overflow-wrap: anywhere; }
  header { position: relative; flex: none; display: flex; align-items: center; gap: 12px; padding: 18px 20px 16px; }
  h2 { flex: 1; min-width: 0; margin: 0; font-size: var(--lg); font-weight: 650; color: var(--text); line-height: 1.25; display: -webkit-box; line-clamp: 2; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .mobile { --titlebar-h: 0px; }
  .mobile .panel { align-self: flex-end; width: min(100%, var(--sheet-max)); max-height: min(86%, 100% - var(--safe-top, env(safe-area-inset-top)) - 12px); border-radius: 16px 16px 0 0; padding-bottom: var(--safe-bottom, env(safe-area-inset-bottom)); }
  .mobile .panel.settle { transition: transform .24s var(--ease); }
  .mobile header { padding: 24px 12px 14px 20px; touch-action: none; }
  .handle { position: absolute; top: 10px; left: calc(50% - 18px); width: 36px; height: 4px; background: var(--ghost); border-radius: 2px; }
</style>

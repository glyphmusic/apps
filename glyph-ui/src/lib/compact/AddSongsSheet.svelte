<script lang="ts">
  import { liquid } from "../glass/glass.svelte";
  import { fade } from "svelte/transition";
  import { dialogFocus } from "../dialog-focus";
  import { t } from "../i18n.svelte";
  import ModalLayer from "../overlays/ModalLayer.svelte";
  import AddSongsPanel from "../shell/AddSongsPanel.svelte";
  import { app } from "../state.svelte";
  import { fx } from "../ui.svelte";
  import { drag, sheetIn, sheetOut, shouldClose } from "./cstate.svelte";

  let pull = $state(0);
  function close() { app.addSongs = null; }
</script>

<div class="mobile" transition:fade|global={{ duration: fx.reduce ? 0 : 160 }}>
  <ModalLayer z={80} onbackdrop={close}>
    <div class="sheet" role="dialog" use:liquid={"panel"} aria-modal="true" aria-label={t("add.title")} tabindex="-1"
      use:dialogFocus in:sheetIn|global out:sheetOut|global
      class:settle={!pull && !fx.reduce} style:transform={pull ? `translateY(${pull}px)` : undefined}
      use:drag={{
        axis: "y", onlyAtTop: () => true,
        move: (_, dy) => pull = Math.max(0, dy),
        end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) close(); else pull = 0; },
      }}>
      <div class="handle"></div>
      <AddSongsPanel sheet />
    </div>
  </ModalLayer>
</div>

<style>
  .mobile { --titlebar-h: 0px; }
  .sheet {
    position: relative;
    align-self: flex-end; width: min(100%, var(--sheet-max));
    height: min(86%, 100% - var(--safe-top, env(safe-area-inset-top)) - 12px);
    padding-bottom: max(var(--safe-bottom, env(safe-area-inset-bottom)), var(--ime-bottom, 0px));
    display: flex; flex-direction: column; border-radius: var(--corner-lg) var(--corner-lg) 0 0; background: #161616;
  }
  .settle { transition: transform .24s var(--ease); }
  .handle { flex: none; width: 36px; height: 4px; margin: 10px auto 4px; border-radius: 999px; background: var(--ghost); }
</style>

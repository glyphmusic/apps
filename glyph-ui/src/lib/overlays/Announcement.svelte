<script lang="ts">
  // A message from the Glyph team to every app (announcements.svelte.ts).
  import { onMount } from "svelte";
  import { scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { glassFade } from "../glass/transitions";
  import { dialogFocus } from "../dialog-focus";
  import { backend } from "../api/backend";
  import { announcements, dismissAnnouncement } from "../announcements.svelte";
  import { t } from "../i18n.svelte";
  import ModalLayer from "./ModalLayer.svelte";
  import Button from "../components/Button.svelte";

  // Keeps its text while the closing animation runs.
  let shown = $state(announcements.queue[0]);
  $effect(() => { if (announcements.queue[0]) shown = announcements.queue[0]; });
  const title = $derived(shown.title || t("announce.title"));
  /** Text and web addresses, alternating (odd ones are addresses). */
  const parts = $derived(shown.text.split(/(https?:\/\/[^\s<>"]*[^\s<>".,;:!?)])/));

  onMount(() => {
    announcements.open = true;
    return () => { announcements.open = false; };
  });
</script>

<div transition:glassFade|global={{ duration: 160 }}>
  <ModalLayer z={92}>
    {#key shown.id}
      <div class="panel" data-part="dialog" in:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }}
        role="alertdialog" aria-modal="true" aria-label={title} tabindex="-1" use:dialogFocus={".ok button"}>
        <div class="tt">{title}</div>
        <div class="body">{#each parts as part, i (i)}{#if i % 2}<button class="link" onclick={() => void backend().call("open_url", { url: part })}>{part}</button>{:else}{part}{/if}{/each}</div>
        <div class="ok"><Button kind="primary" onclick={dismissAnnouncement}>{t("ui_refresh.done")}</Button></div>
      </div>
    {/key}
  </ModalLayer>
</div>

<style>
  .panel { width: 420px; max-width: calc(100vw - 32px); max-height: calc(100% - 32px); padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); line-height: 1.45; overflow-wrap: anywhere; }
  .body { min-height: 0; overflow-y: auto; font-size: var(--sm); line-height: 1.5; color: var(--dim); white-space: pre-line; overflow-wrap: anywhere; user-select: text; }
  .link { display: inline; color: var(--accent); text-align: left; overflow-wrap: anywhere; }
  .link:hover { text-decoration: underline; }
  .ok { display: flex; justify-content: flex-end; }
</style>

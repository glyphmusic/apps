<script lang="ts">
  import { dialogFocus } from "../dialog-focus";
  import { eatTap } from "../ui.svelte";
  // Confirm dialog (app.confirm). GPUI has no shared confirm dialog; this
  // one is built from lists/dialogs.rs name_dialog's frame: modal_layer
  // with a black 45 % backdrop (titlebar dimmed, still draggable), panel
  // w 380, p 20, radius 12, hsla(0,0,.07,.99), 1 px white 8 %, gap 14; title
  // 16 semibold white 95 %, body sm dim, Cancel + the action (primary, or
  // the danger button for destructive ones). Escape cancels, Enter confirms.
  import { scale } from "svelte/transition";
  import { glassFade } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { app } from "../state.svelte";
  import { avatarOf } from "../collab.svelte";
  import { t } from "../i18n.svelte";

  const c = $derived(app.confirm!);
  const titleParts = $derived(c.person ? c.title.split(`@${c.person.handle}`) : null);
  function close() { app.confirm = null; }
  function confirm() { const run = c.run; close(); run(); }
</script>

<div class="layer" transition:glassFade|global={{ duration: 160 }}>
  <div class="tdim"></div>
  <div class="bd" onpointerdown={(e) => { if (e.target === e.currentTarget) { eatTap(); close(); } }} role="presentation">
    <div class="panel" data-part="dialog" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="alertdialog" aria-modal="true" aria-label={c.title} tabindex="-1" use:dialogFocus={".ok button"}>
      <div class="tt">
        {#if c.person && titleParts && titleParts.length > 1}
          {titleParts[0]}<span class="mention"><Avatar src={avatarOf(c.person)} size={20} flat /><span>@{c.person.handle}</span></span>{titleParts.slice(1).join(`@${c.person.handle}`)}
        {:else}
          {c.title}
        {/if}
      </div>
      {#if c.body}<div class="body">{c.body}</div>{/if}
      <div class="foot">
        <span class="flex1"></span>
        <Button onclick={close}>{t("dialog.cancel")}</Button>
        <div class="ok"><Button kind={c.danger ? "danger" : "primary"} onclick={confirm}>{c.ok}</Button></div>
      </div>
    </div>
  </div>
</div>

<style>
  .layer { position: fixed; inset: 0; z-index: 91; }
  .tdim { position: absolute; left: 0; right: 0; top: 0; height: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); pointer-events: none; }
  .bd { position: absolute; top: var(--titlebar-h); left: 0; right: 0; bottom: 0; padding-bottom: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); display: flex; align-items: center; justify-content: center; }
  .panel { width: 380px; max-width: calc(100vw - 32px); padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); line-height: 1.45; }
  .mention { display: inline-flex; align-items: center; gap: 5px; padding: 2px 7px 2px 3px; border-radius: 6px; background: rgba(255, 255, 255, .09); color: rgba(255, 255, 255, .95); font-weight: 600; line-height: 1.2; vertical-align: baseline; }
  .body { font-size: var(--sm); line-height: 1.45; color: var(--dim); white-space: pre-line; }
  .foot { display: flex; align-items: center; gap: 8px; }
  .ok { display: flex; }
</style>

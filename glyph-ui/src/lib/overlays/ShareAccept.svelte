<script lang="ts">
  // A shared playlist link or code was opened: the playlist is already open in
  // the background while this dialog asks whether to add it to the library.
  // Escape closes and leaves the preview open; Enter saves it.
  import { scale } from "svelte/transition";
  import { glassFade } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import Button from "../components/Button.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t } from "../i18n.svelte";
  import { eatTap } from "../ui.svelte";
  import { avatarByHandle } from "../collab.svelte";

  const sp = $derived(app.sharedPreview);
  const bodyParts = $derived(t("share.accept.body_by").split("{who}"));
  let busy = $state(false);
  let failed = $state<string | null>(null);

  function close() {
    if (app.sharedPreview) app.sharedPreview = { ...app.sharedPreview, prompt: false };
  }

  async function save() {
    if (!sp || busy) return;
    busy = true;
    failed = null;
    try {
      const id = await backend().call<string | null>("share_save", {
        code: sp.code,
        link: sp.link || null,
        author: sp.author,
      });
      app.sharedPreview = null;
      if (id) app.openListView({ kind: "playlist", id }, false);
    } catch (e) {
      failed = String((e as Error)?.message ?? e) || t("collab.failed");
    } finally {
      busy = false;
    }
  }

  function key(e: KeyboardEvent) {
    if (e.key === "Escape") { e.preventDefault(); close(); }
    else if (e.key === "Enter" && sp && !failed) { e.preventDefault(); void save(); }
  }
</script>

<svelte:window onkeydown={key} />

{#if sp}
  <div class="layer" transition:glassFade|global={{ duration: 160 }}>
    <div class="tdim"></div>
    <div class="bd" onpointerdown={(e) => { if (e.target === e.currentTarget) { eatTap(); close(); } }} role="presentation">
      <div class="panel" data-part="dialog" transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }} role="dialog" aria-label={t("share.accept.title")} tabindex="-1">
        <div class="tt">{sp.name || t("share.accept.title")}</div>
        <div class="body">
          {#if failed}{failed}
          {:else if sp.author}
            {bodyParts[0]}<span class="mention"><Avatar src={avatarByHandle(sp.author)} size={18} flat /><span>@{sp.author}</span></span>{bodyParts.slice(1).join("")}
          {:else}{t("share.accept.body")}{/if}
        </div>
        <div class="foot">
          <span class="flex1"></span>
          <Button onclick={close}>{t("common.close")}</Button>
          {#if !failed}
            <Button kind="primary" disabled={busy} onclick={save}>{t("list.add_shared")}</Button>
          {/if}
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .layer { position: fixed; inset: 0; z-index: 90; }
  .tdim { position: absolute; left: 0; right: 0; top: 0; height: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); pointer-events: none; }
  .bd { position: absolute; top: var(--titlebar-h); left: 0; right: 0; bottom: 0; padding-bottom: var(--titlebar-h); background: rgb(0 0 0 / calc(.45 * var(--rg-enter, 1))); display: flex; align-items: center; justify-content: center; }
  .panel { width: 380px; max-width: calc(100vw - 32px); padding: 20px; border-radius: 12px; background: #161616; display: flex; flex-direction: column; gap: 14px; }
  .tt { font-size: calc(16px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); overflow-wrap: anywhere; }
  .body { font-size: var(--sm); line-height: 1.6; color: var(--dim); }
  .mention { display: inline-flex; align-items: center; gap: 5px; padding: 2px 7px 2px 3px; border-radius: 6px; background: rgba(255, 255, 255, .09); color: rgba(255, 255, 255, .95); font-weight: 500; line-height: 1.2; vertical-align: baseline; }
  .foot { display: flex; align-items: center; gap: 8px; }
</style>

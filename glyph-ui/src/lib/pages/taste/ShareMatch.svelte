<script lang="ts">
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { backend } from "../../api/backend";
  import Button from "../../components/Button.svelte";
  import { matchCard, type MatchPerson } from "./match-card";

  let { profile, score, percent }: { profile: MatchPerson; score: string; percent: number } = $props();
  let dialog = $state<HTMLDialogElement>();
  let card = $state.raw<File>();
  /** The short link to the picture (`glyph.my/m/<id>`), once uploaded. */
  let link = $state<string | null>(null);
  let failed = $state(false);
  let busy = $state(false);
  const title = $derived(t("match.title") + " " + score + " · @" + profile.handle);
  const url = $derived(card && URL.createObjectURL(card));
  $effect(() => {
    const src = url;
    return () => { if (src) URL.revokeObjectURL(src); };
  });

  async function base64(file: File) {
    const bytes = new Uint8Array(await file.arrayBuffer());
    let out = "";
    for (let i = 0; i < bytes.length; i += 0x8000) out += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    return btoa(out);
  }

  async function upload(file: File) {
    link = null;
    failed = false;
    try {
      const image = await base64(file);
      const made = await backend().call<string>("share_match", { with: profile.handle, score: Math.round(percent), image });
      if (card === file) link = made;
    } catch { if (card === file) failed = true; }
  }

  export async function preview() {
    const handle = app.account?.handle;
    if (!handle || busy) return;
    busy = true;
    try {
      const file = await matchCard({ handle, avatar: app.ownAvatarUrl }, profile, score, t("match.title"));
      if (!dialog?.isConnected) return;
      card = file;
      dialog.showModal();
      void upload(file);
    } catch { app.toastProblem(t("share.failed")); }
    finally { busy = false; }
  }

  async function copy() {
    if (!link) return;
    try {
      await backend().call("copy_text", { text: link });
      app.toast(t("toast.link_copied_plain"), "ok");
      dialog?.close();
    } catch { app.toastProblem(t("share.failed")); }
  }

  async function share() {
    if (!link) return;
    try {
      await backend().call("share_system", { text: link, title });
      dialog?.close();
    } catch { await copy(); }
  }
</script>

{#if app.account?.handle}
  <dialog bind:this={dialog} aria-label={title}
    onkeydown={(e) => e.stopPropagation()} onclose={() => { card = undefined; link = null; failed = false; }}>
    {#if card && url}
      <img src={url} alt={title} />
      <div class="controls">
        {#if !link}<span class="state" class:failed>{t(failed ? "share.failed" : "match.share.making")}</span>{/if}
        <Button kind="text" onclick={() => dialog?.close()}>{t("common.close")}</Button>
        {#if failed}
          <Button icon="refresh-cw" onclick={() => card && upload(card)}>{t("common.retry")}</Button>
        {:else}
          <Button icon="link-2" disabled={!link} onclick={copy}>{t("ctx.copy_link")}</Button>
          <Button kind="primary" icon="share-2" disabled={!link} onclick={share}>{t("share.title")}</Button>
        {/if}
      </div>
    {/if}
  </dialog>
{/if}

<style>
  dialog { margin: auto; width: min(660px, 94vw); padding: 12px; background: #161618; color: var(--text); border: 0; border-radius: var(--corner-lg); }
  dialog::backdrop { background: rgb(0 0 0 / 65%); }
  img { display: block; width: 100%; border-radius: var(--corner-md); }
  .controls { display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 8px; margin-top: 12px; }
  .state { margin-inline-end: auto; color: var(--dim); font-size: var(--sm); animation: pulse 1.4s ease-in-out infinite; }
  .state.failed { animation: none; }
  @keyframes pulse { 50% { opacity: .5; } }
  @media (prefers-reduced-motion: reduce) { .state { animation: none; } }
</style>

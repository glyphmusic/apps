<script lang="ts">
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import Button from "../../components/Button.svelte";
  import Icon from "../../components/Icon.svelte";
  import { matchCard, type MatchPerson } from "./match-card";

  let { profile, score }: { profile: MatchPerson; score: string } = $props();
  let dialog = $state<HTMLDialogElement>();
  let card = $state.raw<File>();
  let busy = $state(false);
  const title = $derived(t("match.title") + " " + score + " · @" + profile.handle);
  const url = $derived(card && URL.createObjectURL(card));
  $effect(() => {
    const src = url;
    return () => { if (src) URL.revokeObjectURL(src); };
  });

  export async function preview() {
    const handle = app.account?.handle;
    if (!handle || busy) return;
    busy = true;
    try {
      const file = await matchCard({ handle, avatar: app.ownAvatarUrl }, profile, score, t("match.title"));
      if (!dialog?.isConnected) return;
      card = file;
      dialog.showModal();
    } catch { app.toastProblem(t("share.failed")); }
    finally { busy = false; }
  }

  async function send(copy: boolean) {
    if (!card || busy) return;
    busy = true;
    try {
      if (copy) {
        await navigator.clipboard.write([new ClipboardItem({ "image/png": card })]);
        app.toast(t("error.copied"), "ok");
      } else {
        await navigator.share({ files: [card], title });
      }
      dialog?.close();
    } catch (e) {
      if (!(e instanceof DOMException && e.name === "AbortError")) {
        dialog?.close();
        app.toastProblem(t("share.failed"));
      }
    } finally { busy = false; }
  }
</script>

{#if app.account?.handle}
  <dialog bind:this={dialog} aria-label={title}
    onkeydown={(e) => e.stopPropagation()} onclose={() => { card = undefined; }}>
    {#if card && url}
      <img src={url} alt={title} />
      <div class="controls">
        <Button kind="text" onclick={() => dialog?.close()}>{t("common.close")}</Button>
        <a href={url} download={card.name}><Icon name="download" size={15} />{t("ctx.download")}</a>
        {#if typeof ClipboardItem !== "undefined" && typeof navigator.clipboard?.write === "function"}
          <Button icon="copy" disabled={busy} onclick={() => send(true)}>{t("sp.support.copy")}</Button>
        {/if}
        {#if navigator.canShare?.({ files: [card] })}
          <Button kind="primary" icon="share-2" disabled={busy} onclick={() => send(false)}>{t("share.title")}</Button>
        {/if}
      </div>
    {/if}
  </dialog>
{/if}

<style>
  a:hover { background: var(--active); }
  dialog { margin: auto; width: min(660px, 94vw); padding: 12px; background: #161618; color: var(--text); border: 0; border-radius: 16px; }
  dialog::backdrop { background: rgb(0 0 0 / 65%); }
  img { display: block; width: 100%; border-radius: 10px; }
  .controls, a { display: flex; align-items: center; justify-content: flex-end; gap: 8px; }
  .controls { flex-wrap: wrap; margin-top: 12px; }
  a { color: var(--text); text-decoration: none; padding: 8px 12px; border-radius: 8px; font-size: var(--sm); font-weight: 600; }
</style>

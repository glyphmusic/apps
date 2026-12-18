<script lang="ts">
  // One-time modal shown when a plugin (such as a seasonal theme) was installed
  // automatically, telling the user they can keep it or uninstall it anytime.
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { showPlugin, uninstallPlugin } from "../settings/plugins-state.svelte";
  import ModalLayer from "./ModalLayer.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";

  const notice = $derived(app.autoPluginNotice);

  function markSeen(id: string) {
    try { localStorage.setItem(`glyph.auto_plugin.seen.${id}`, "1"); } catch {}
  }

  function keep() {
    if (notice) markSeen(notice.id);
    app.autoPluginNotice = null;
  }

  function manage() {
    if (!notice) return;
    const id = notice.id;
    markSeen(id);
    app.autoPluginNotice = null;
    showPlugin(id);
    app.openSettings("plugins");
  }

  function remove() {
    if (!notice) return;
    const id = notice.id;
    markSeen(id);
    app.autoPluginNotice = null;
    uninstallPlugin(id);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      keep();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if notice}
  <div transition:fade|global={{ duration: 160 }}>
    <ModalLayer dim={0.55} blur={16} vis={1} z={85} onbackdrop={keep}>
      <div
        class="card"
        data-part="dialog"
        role="dialog"
        aria-modal="true"
        aria-label={tf("plugins.auto.title", { name: notice.name })}
        transition:scale|global={{ start: 0.97, duration: 180, easing: cubicOut }}
      >
        <div class="head">
          <div class="ico">
            {#if notice.icon}
              <img src={notice.icon} alt="" width="36" height="36" />
            {:else}
              <Icon name="puzzle" size={20} color="var(--accent)" />
            {/if}
          </div>
          <div class="htx">
            <div class="title">{tf("plugins.auto.title", { name: notice.name })}</div>
            <div class="sub">{t("plugins.auto.body")}</div>
          </div>
          <button type="button" class="xbtn" onclick={keep} aria-label={t("tip.x")}>
            <Icon name="x" size={16} color="var(--dim)" />
          </button>
        </div>

        <div class="foot">
          <Button kind="danger" onclick={remove}>{t("plugins.remove")}</Button>
          <span class="sp"></span>
          <Button onclick={manage}>{t("plugins.auto.manage")}</Button>
          <Button kind="primary" onclick={keep}>{t("plugins.auto.keep")}</Button>
        </div>
      </div>
    </ModalLayer>
  </div>
{/if}

<style>
  .card {
    position: relative;
    width: min(calc(100vw - 32px), 440px);
    padding: 22px;
    border-radius: var(--corner-lg);
    background: rgba(19, 19, 19, .985);
    display: flex;
    flex-direction: column;
    gap: 18px;
    font-family: var(--font);
  }
  .head { display: flex; align-items: flex-start; gap: 14px; }
  .ico {
    flex: none;
    width: 42px;
    height: 42px;
    border-radius: var(--corner-md);
    background: rgba(255, 255, 255, .06);
    display: grid;
    place-items: center;
    overflow: hidden;
  }
  .ico img { width: 100%; height: 100%; object-fit: cover; border-radius: var(--corner-md); }
  .htx { flex: 1; min-width: 0; padding-right: 34px; display: flex; flex-direction: column; gap: 5px; }
  .title { font-size: calc(16px * var(--k)); font-weight: 700; color: var(--text); line-height: 1.25; }
  .sub { font-size: calc(13px * var(--k)); color: var(--dim); line-height: 1.45; }
  .xbtn {
    position: absolute;
    top: 10px;
    right: 10px;
    flex: none;
    width: 30px;
    height: 30px;
    border-radius: var(--corner-control);
    display: grid;
    place-items: center;
    transition: background-color .12s ease-out;
  }
  .xbtn:hover { background: var(--hover); }
  .foot {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 2px;
  }
  .sp { flex: 1; }
</style>

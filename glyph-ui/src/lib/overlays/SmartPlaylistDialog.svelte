<script lang="ts">
  import { onMount } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { app } from "../state.svelte";
  import { phone } from "../compact/cstate.svelte";
  import { t, tf } from "../i18n.svelte";
  import { fx } from "../ui.svelte";
  import { libraryPool, ruleTracks, smart, saveRules, type Rule } from "../smart-library.svelte";
  import Button from "../components/Button.svelte";
  import Switch from "../components/Switch.svelte";
  import ModalLayer from "./ModalLayer.svelte";

  let { draft }: { draft: Rule } = $props();
  const pool = $derived(libraryPool());
  const count = $derived(ruleTracks(draft, pool).length);
  const energy = ["any", "low", "high"] as const;
  const title = $derived(t(draft.id ? "smart.playlist" : "smart.new"));
  let panel: HTMLDivElement;
  let name: HTMLInputElement;

  onMount(() => {
    const previous = document.activeElement;
    (app.compact ? panel : name).focus({ preventScroll: true });
    return () => { if (previous instanceof HTMLElement) previous.focus({ preventScroll: true }); };
  });
  function keepFocus(e: KeyboardEvent) {
    if (e.key !== "Tab" || app.confirm) return;
    const controls = panel.querySelectorAll<HTMLElement>("input, button:enabled");
    const first = controls[0], last = controls[controls.length - 1];
    if (e.shiftKey && (e.target === first || e.target === panel)) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && e.target === last) { e.preventDefault(); first.focus(); }
  }
  function close() { smart.draft = null; }
  function save() {
    if (!draft.name.trim()) return;
    try {
      const id = draft.id || crypto.randomUUID?.() || crypto.getRandomValues(new Uint32Array(4)).join(".");
      const item = { ...draft, id, name: draft.name.trim(), artist: draft.artist.trim() };
      saveRules(draft.id ? smart.rules.map((r) => r.id === draft.id ? item : r) : [item, ...smart.rules]);
      if (!draft.id) {
        app.libraryFolder = null;
        if (phone.libFilter > 1) phone.libFilter = app.libraryTab = 0;
      }
      close();
    } catch (e) { app.toastProblem(String(e)); }
  }
  function remove() {
    const id = draft.id;
    app.ask({ title: t("list.delete.confirm.title"), body: draft.name, ok: t("list.delete.confirm.ok"), danger: true, run() {
      try { saveRules(smart.rules.filter((r) => r.id !== id)); close(); } catch (e) { app.toastProblem(String(e)); }
    } });
  }
</script>

<div class:mobile={app.compact} transition:fade|global={{ duration: fx.reduce ? 0 : 150 }}>
  <ModalLayer z={90} onbackdrop={close}>
    <div class="panel" data-part="dialog" role="dialog" aria-modal="true" aria-label={title} tabindex="-1"
      bind:this={panel} onkeydown={keepFocus} transition:scale|global={{ start: .97, duration: fx.reduce ? 0 : 180, easing: cubicOut }}>
      <header>
        <strong>{title}</strong>
        <span aria-live="polite">{tf("common.n_songs", { n: count })}</span>
      </header>
      <form onsubmit={(e) => { e.preventDefault(); save(); }}>
        <div class="scroll">
          <p>{t("smart.info")}</p>
          <input bind:this={name} required maxlength="96" placeholder={t("dialog.playlist.placeholder")} aria-label={t("dialog.playlist.placeholder")} bind:value={draft.name} />
          <input maxlength="96" placeholder={t("search.kind.artist")} aria-label={t("search.kind.artist")} bind:value={draft.artist} />
          <div class="rules">
            <Switch label={t("library.liked")} on={draft.liked} onchange={(v) => draft.liked = v} />
            <Switch label={t("library.downloads")} on={draft.downloaded} onchange={(v) => draft.downloaded = v} />
            <Switch label={t("smart.clean")} on={draft.clean} onchange={(v) => draft.clean = v} />
            <Switch label={t("smart.older")} on={draft.excludeRecent} onchange={(v) => draft.excludeRecent = v} />
          </div>
          <strong class="energy-label">{t("taste.intent.energy")}</strong>
          <div class="energy" role="group" aria-label={t("taste.intent.energy")}>
            {#each energy as value}
              <button type="button" aria-pressed={draft.energy === value} onclick={() => draft.energy = value}>{t("smart." + value)}</button>
            {/each}
          </div>
        </div>
        <footer>
          {#if draft.id}
            <Button kind="danger" icon="trash-2" title={t("list.delete")} onclick={remove}>
              <span class="delete-label">{t("list.delete.confirm.ok")}</span>
            </Button>
          {/if}
          <div class="actions">
            <Button kind="text" onclick={close}>{t("common.cancel")}</Button>
            <Button type="submit" kind="primary" disabled={!draft.name.trim()}>{t("common.save")}</Button>
          </div>
        </footer>
      </form>
    </div>
  </ModalLayer>
</div>

<style>
  .mobile { --titlebar-h: 0px; }
  .panel, form { display: flex; flex-direction: column; min-height: 0; }
  .panel {
    width: min(440px, 100vw - 32px); max-height: calc(100% - 32px);
    background: #161616; border-radius: 14px; padding: 20px; font-size: var(--sm);
  }
  .mobile .panel {
    --top: max(16px, var(--safe-top, env(safe-area-inset-top)));
    --bottom: max(16px, var(--safe-bottom, env(safe-area-inset-bottom)), var(--ime-bottom, 0px));
    margin-block: var(--top) var(--bottom);
    max-height: calc(100% - var(--top) - var(--bottom));
  }
  header, footer, .actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  header { justify-content: space-between; }
  header strong { font-size: var(--lg); }
  header span { color: var(--dim); font-size: var(--xs); font-variant-numeric: tabular-nums; }
  p { color: var(--dim); margin: 8px 0 16px; line-height: 1.45; }
  input { display: block; width: 100%; padding: 0 12px; height: 42px; border: 0; background: var(--hover); border-radius: 10px; caret-color: var(--accent); }
  input + input { margin-top: 8px; }
  .panel :global(button:focus-visible), input:focus { outline: 2px solid var(--accent); outline-offset: -2px; }
  .rules { display: grid; gap: 2px; margin-block: 16px; border-radius: 12px; overflow: hidden; }
  .rules :global(.sw) {
    flex-direction: row-reverse; justify-content: space-between; min-height: 44px;
    padding: 8px 12px; background: #222224; font-weight: 500;
  }
  .rules :global(.sw.on) { background: rgba(var(--accent-rgb), .16); font-weight: 600; }
  .rules :global(.sw.on .track) { background: var(--accent); }
  .energy-label { display: block; margin-bottom: 8px; font-weight: 600; }
  .energy { display: grid; grid-template-columns: repeat(3, 1fr); gap: 4px; background: #222224; border-radius: 11px; padding: 4px; }
  .energy button { min-width: 0; min-height: 36px; border-radius: 8px; color: var(--dim); text-align: center; overflow-wrap: anywhere; }
  .energy button[aria-pressed="true"] { background: var(--accent); color: #101012; font-weight: 600; }
  footer { margin-top: 16px; }
  .actions { margin-left: auto; justify-content: flex-end; }
  footer :global(.btn) { min-height: 40px; }
  @media (max-width: 380px) {
    .panel { padding: 16px; }
  }
  @media (max-width: 430px) {
    footer :global(.danger) { width: 40px; padding: 0; }
    .delete-label { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  }
  @media (prefers-reduced-motion: no-preference) {
    .rules :global(.sw), .energy button { transition: background-color .15s, color .15s; }
  }
</style>

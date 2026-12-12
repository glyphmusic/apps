<script lang="ts">
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { ruleTracks, smart, saveRules, type Rule } from "../../smart-library.svelte";
  import Button from "../../components/Button.svelte";
  import Icon from "../../components/Icon.svelte";
  import IconButton from "../../components/IconButton.svelte";

  let { creating = $bindable(false), query }: { creating: boolean; query: string } = $props();
  const shown = $derived(smart.rules.filter((r) => r.name.toLowerCase().includes(query.trim().toLowerCase())));
  const blank = (): Rule => ({ id: "", name: "", artist: "", liked: false, downloaded: false, clean: false, excludeRecent: false, energy: "any" });
  let draft = $state(blank());
  const count = $derived(creating ? ruleTracks(draft).length : 0);
  function close() { creating = false; draft = blank(); }
  function save() {
    if (!draft.name.trim()) return;
    try {
      const id = draft.id || crypto.randomUUID?.() || crypto.getRandomValues(new Uint32Array(4)).join(".");
      const item = { ...draft, id, name: draft.name.trim(), artist: draft.artist.trim() };
      saveRules(draft.id ? smart.rules.map((r) => r.id === draft.id ? item : r) : [item, ...smart.rules]);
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

{#if creating}
  <form onsubmit={(e) => { e.preventDefault(); save(); }}>
    <strong>{t("smart.playlist")}</strong>
    <p>{t("smart.info")}</p>
    <div class="fields">
      <input required maxlength="96" placeholder={t("dialog.playlist.placeholder")} aria-label={t("dialog.playlist.placeholder")} bind:value={draft.name} />
      <input maxlength="96" placeholder={t("search.kind.artist")} aria-label={t("search.kind.artist")} bind:value={draft.artist} />
    </div>
    <div class="fields checks">
      <label><input type="checkbox" bind:checked={draft.liked} />{t("library.liked")}</label>
      <label><input type="checkbox" bind:checked={draft.downloaded} />{t("library.downloads")}</label>
      <label><input type="checkbox" bind:checked={draft.clean} />{t("smart.clean")}</label>
      <label><input type="checkbox" bind:checked={draft.excludeRecent} />{t("smart.older")}</label>
    </div>
    <div class="fields">
      <span>{t("taste.intent.energy")}</span>
      {#each ["any", "low", "high"] as value}
        <button type="button" class:selected={draft.energy === value} aria-pressed={draft.energy === value} onclick={() => draft.energy = value as Rule["energy"]}>{t("smart." + value)}</button>
      {/each}
    </div>
    <div class="fields">
      <span>{tf("common.n_songs", { n: count })}</span>
      {#if draft.id}<Button kind="danger" icon="trash-2" title={t("list.delete")} onclick={remove}>{t("list.delete.confirm.ok")}</Button>{/if}
      <Button kind="text" onclick={close}>{t("common.cancel")}</Button>
      <Button type="submit" kind="primary" disabled={!draft.name.trim()}>{t("common.save")}</Button>
    </div>
  </form>
{:else if shown.length}
  <div class="lists">
    {#each shown as r (r.id)}
      <div class="item">
        <button class="open" onclick={() => app.openSection({ smartRule: r.id, title: r.name, subtitle: t("smart.playlist"), icon: "sparkles", tracks: [] })}>
          <Icon name="sparkles" size={16} color="var(--accent)" /><span class="trunc">{r.name}</span>
        </button>
        <IconButton name="pencil" size={15} label={t("list.edit")} onclick={() => { draft = { ...r }; creating = true; }} />
      </div>
    {/each}
    <Button kind="text" icon="plus" onclick={() => creating = true}>{t("smart.new")}</Button>
  </div>
{/if}

<style>
  form { background: #ffffff08; border-radius: 14px; padding: 16px; font-size: var(--sm); }
  strong { font-size: var(--md); }
  p { margin: 6px 0; color: var(--dim); line-height: 1.5; }
  .fields, .lists, label, .item, .open { display: flex; gap: 8px; align-items: center; }
  .fields, .lists { flex-wrap: wrap; }
  .fields { margin-top: 14px; }
  .checks { gap: 12px; }
  input:not([type="checkbox"]) { flex: 1 1 180px; min-width: 0; padding: 9px; color: var(--text); border-radius: 8px; background: #ffffff0f; }
  input[type="checkbox"] { appearance: auto; accent-color: var(--accent); }
  .fields button, .item { font-size: var(--sm); background: #ffffff0c; border-radius: 10px; }
  .fields button { padding: 7px 12px; }
  .fields button.selected { background: var(--accent); color: #101012; }
  .item { max-width: 100%; }
  .open { padding: 10px 0 10px 12px; min-width: 0; }
  .fields:last-child span { color: var(--dim); margin-right: auto; }
</style>

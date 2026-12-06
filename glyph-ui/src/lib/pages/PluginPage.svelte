<script lang="ts">
  // A plugin's own page (manifest `page`, filled with `ui.page`): back pill,
  // heading, an optional text, then the plugin's rows as settings rows (title,
  // second line, a value, buttons) or its empty text, and its free content
  // (`html`, rewritten into safe tags by the backend, kept in a clipped box;
  // a click on an element with `data-action` tells the plugin). The plugin
  // note under it says whose page this is (plugins are other people's work).
  import SectionTitle from "../components/SectionTitle.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Button from "../components/Button.svelte";
  import BackPill from "./lists/BackPill.svelte";
  import RowBase from "../settings/RowBase.svelte";
  import RiskNote from "../settings/RiskNote.svelte";
  import PluginSlot from "../components/PluginSlot.svelte";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { openPluginView, pageAction, views } from "../settings/plugin-extras.svelte";

  const id = $derived(app.openPlugin ?? "");
  const page = $derived(views.byId[id]);
  $effect(() => { if (id) void openPluginView(id); });
  const title = $derived(page?.view?.title || page?.title || t("plugins.view.title"));
  function htmlClick(e: MouseEvent) {
    const el = (e.target as Element | null)?.closest("[data-action]");
    const action = el?.getAttribute("data-action");
    if (action) pageAction(id, "", action);
  }
</script>

<div class="pp">
  <BackPill />
  {#if !app.compact}<SectionTitle heading {title} />{/if}
  {#if page?.view?.text}<p class="tx">{page.view.text}</p>{/if}
  <PluginSlot place="page" plugin={id} />
  {#if page === undefined}
    <EmptyState icon="puzzle" title={t("plugins.view.loading")} />
  {:else if page === null}
    <EmptyState icon="puzzle" title={t("plugins.view.gone")} sub={t("plugins.view.gone.sub")} />
  {:else if !page.view?.rows.length && !page.view?.html}
    <EmptyState icon="puzzle" title={page.view?.empty || t("plugins.view.empty")} />
  {:else}
    {#if page.view?.html}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="html" data-part="plugin-page" onclick={htmlClick}>{@html page.view.html}</div>
    {/if}
    {#if page.view?.rows.length}<div class="rows">
      {#each page.view.rows as r (r.id)}
        <div class="row">
          <RowBase label={r.title} status={r.subtitle || null}>
            {#if r.value}<span class="val">{r.value}</span>{/if}
            {#each r.actions as a (a.id)}
              <Button onclick={() => pageAction(id, r.id, a.id)}>{a.label}</Button>
            {/each}
          </RowBase>
        </div>
      {/each}
    </div>{/if}
  {/if}
  {#if page}<div class="by">{tf("plugins.view.by", { name: page.name })}</div>{/if}
  <RiskNote />
</div>

<style>
  .pp { display: flex; flex-direction: column; gap: 16px; padding-bottom: 20px; max-width: 760px; }
  .tx { margin: 0; font-size: var(--sm); line-height: 1.5; color: var(--dim); white-space: pre-line; }
  .rows > .row + .row { border-top: 1px solid rgba(255, 255, 255, .06); }
  .val { font-size: var(--sm); color: var(--dim); }
  .html { position: relative; overflow: hidden; contain: paint; font-size: var(--sm); line-height: 1.5; color: var(--dim); }
  .html :global(h1), .html :global(h2), .html :global(h3), .html :global(h4) { margin: 0 0 8px; color: var(--text); font-weight: 600; }
  .html :global(p) { margin: 0 0 10px; }
  .html :global([data-action]) { cursor: pointer; }
  .html :global(button) { height: 32px; padding: 0 12px; border-radius: 8px; background: #141414; color: var(--text); font-size: var(--sm); }
  .html :global(button:hover) { background: #222224; }
  .html :global(table) { border-collapse: collapse; width: 100%; }
  .html :global(th), .html :global(td) { padding: 6px 8px; text-align: left; border-bottom: 1px solid rgba(255, 255, 255, .06); }
  .by { font-size: var(--xs); color: var(--dim); }
</style>

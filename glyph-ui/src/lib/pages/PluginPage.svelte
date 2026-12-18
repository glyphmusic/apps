<script lang="ts">
  // A plugin's own page (manifest `page`, filled with `ui.page`): a header
  // with the plugin's mark and whose page it is, an optional text, then the plugin's rows as settings rows (title,
  // second line, a value, buttons) or its empty text, and its free content
  // (`html`, rewritten into safe tags by the backend, kept in a clipped box;
  // a click on an element with `data-action` tells the plugin). The plugin
  // note under it says whose page this is (plugins are other people's work).
  import SectionTitle from "../components/SectionTitle.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import RowBase from "../settings/RowBase.svelte";
  import RiskNote from "../settings/RiskNote.svelte";
  import PluginSlot from "../components/PluginSlot.svelte";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { openPluginView, pageAction, views } from "../settings/plugin-extras.svelte";

  const id = $derived(app.openPlugin ?? "");
  const page = $derived(views.byId[id]);
  $effect(() => { void app.pageRefresh; if (id) void openPluginView(id); });
  const title = $derived(page?.view?.title || page?.title || t("plugins.view.title"));
  function htmlClick(e: MouseEvent) {
    const el = (e.target as Element | null)?.closest("[data-action]");
    const action = el?.getAttribute("data-action");
    if (action) pageAction(id, "", action);
  }
</script>

<div class="pp">
  <!-- Phones show the title in the top bar: here only a small "Plugin · name" line. -->
  <header class="hd" class:mini={app.compact}>
    <span class="mark" aria-hidden="true"><Icon name="puzzle" size={app.compact ? 14 : 20} /></span>
    <div class="hd-t">
      {#if !app.compact}<SectionTitle heading {title} />{/if}
      {#if page}<span class="from"><span class="pill">{t("plugins.view.pill")}</span>{page.name}</span>{/if}
    </div>
  </header>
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
    {#if page.view?.rows.length}<div class="rows card">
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
  <div class="foot">
    {#if page}<div class="by">{tf("plugins.view.by", { name: page.name })}</div>{/if}
    <RiskNote />
  </div>
</div>

<style>
  .pp { display: flex; flex-direction: column; gap: 16px; padding: 6px 0 20px; max-width: 760px; }
  .hd { display: flex; align-items: center; gap: 14px; }
  .mark { width: 48px; height: 48px; border-radius: var(--corner-sm); flex: none; display: grid; place-items: center; background: color-mix(in srgb, var(--accent) 14%, rgba(255, 255, 255, .04)); color: var(--accent); }
  .hd-t { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .hd-t :global(h1), .hd-t :global(h2) { margin: 0; }
  .hd.mini { gap: 10px; }
  .hd.mini .mark { width: 30px; height: 30px; border-radius: var(--corner-sm); }
  .from { display: inline-flex; align-items: center; gap: 8px; font-size: var(--sm); color: var(--dim); }
  .pill { height: 20px; padding: 0 8px; border-radius: var(--corner-control); display: inline-flex; align-items: center; background: rgba(255, 255, 255, .07); font-size: calc(11px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .7); }
  .card { padding: 2px 16px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .04); }
  .foot { display: flex; flex-direction: column; gap: 8px; margin-top: 4px; padding: 12px 14px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .025); }
  .tx { margin: 0; font-size: var(--sm); line-height: 1.5; color: var(--dim); white-space: pre-line; }
  .rows > .row + .row { border-top: 1px solid rgba(255, 255, 255, .06); }
  .val { height: 24px; padding: 0 10px; border-radius: var(--corner-control); display: inline-flex; align-items: center; background: rgba(255, 255, 255, .07); font-size: calc(12px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .82); }
  /* Free content in its own card; tags styled like Glyph's own parts. */
  .html { position: relative; overflow: hidden; contain: paint; padding: 16px 18px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .04); font-size: var(--sm); line-height: 1.55; color: rgba(255, 255, 255, .66); }
  .html > :global(:first-child) { margin-top: 0; }
  .html > :global(:last-child) { margin-bottom: 0; }
  .html :global(h1), .html :global(h2), .html :global(h3), .html :global(h4) { margin: 22px 0 4px; color: rgba(255, 255, 255, .95); font-weight: 600; line-height: 1.3; }
  .html :global(h1) { font-size: calc(20px * var(--k)); }
  .html :global(h2) { font-size: calc(17px * var(--k)); }
  .html :global(h3), .html :global(h4) { font-size: calc(15px * var(--k)); }
  .html :global(p) { margin: 0 0 12px; }
  .html :global(ul), .html :global(ol) { margin: 0 0 12px; padding-left: 18px; display: flex; flex-direction: column; gap: 4px; }
  .html :global(li::marker) { color: rgba(255, 255, 255, .35); }
  .html :global(a) { color: var(--text); text-decoration: underline; text-decoration-color: rgba(255, 255, 255, .3); }
  .html :global(b), .html :global(strong) { color: rgba(255, 255, 255, .92); font-weight: 600; }
  .html :global(code) { padding: 1px 6px; border-radius: var(--corner-sm); background: rgba(255, 255, 255, .08); color: #fff; font-family: var(--mono, monospace); font-size: .92em; }
  .html :global([data-action]) { cursor: pointer; }
  /* Buttons like Glyph's Button (default). */
  .html :global(button) { height: 32px; padding: 0 14px; margin: 0 6px 6px 0; border-radius: var(--corner-control); background: #2a2a2e; color: var(--text); font-size: var(--sm); font-weight: 500; transition: background-color .12s ease-out; }
  .html :global(button:hover) { background: #34343a; }
  .html :global(button:first-of-type) { background: var(--text); color: #000; font-weight: 600; }
  .html :global(button:first-of-type:hover) { opacity: .88; }
  /* Tables: a quiet list with inset lines and a small header. */
  .html :global(table) { border-collapse: collapse; width: 100%; margin: 6px 0 12px; font-variant-numeric: tabular-nums; }
  .html :global(th) { padding: 0 10px 8px; text-align: left; font-size: calc(11.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .45); }
  .html :global(td) { padding: 9px 10px; text-align: left; color: rgba(255, 255, 255, .82); border-top: 1px solid rgba(255, 255, 255, .06); }
  .html :global(th:first-child), .html :global(td:first-child) { padding-left: 0; width: 1%; white-space: nowrap; color: rgba(255, 255, 255, .45); }
  .html :global(th:last-child), .html :global(td:last-child) { padding-right: 0; text-align: right; }
  .html :global(tr:hover td) { color: #fff; }
  .html :global(hr) { border: 0; height: 1px; background: rgba(255, 255, 255, .07); margin: 16px 0; }
  .html :global(img) { max-width: 100%; border-radius: var(--corner-md); }
  .by { font-size: var(--xs); color: var(--dim); }
</style>

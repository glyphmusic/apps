<script lang="ts">
  // A plugin's own page (manifest `page`, filled with `ui.page`): back pill,
  // heading, an optional text, then the plugin's rows as settings rows (title,
  // second line, a value, buttons) or its empty text. Plain text only. The
  // plugin note under it says whose page this is (plugins are other people's work).
  import SectionTitle from "../components/SectionTitle.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Button from "../components/Button.svelte";
  import BackPill from "./lists/BackPill.svelte";
  import RowBase from "../settings/RowBase.svelte";
  import RiskNote from "../settings/RiskNote.svelte";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { openPluginView, pageAction, views } from "../settings/plugin-extras.svelte";

  const id = $derived(app.openPlugin ?? "");
  const page = $derived(views.byId[id]);
  $effect(() => { if (id) void openPluginView(id); });
  const title = $derived(page?.view?.title || page?.title || t("plugins.view.title"));
</script>

<div class="pp">
  <BackPill />
  <SectionTitle heading {title} />
  {#if page?.view?.text}<p class="tx">{page.view.text}</p>{/if}
  {#if page === undefined}
    <EmptyState icon="puzzle" title={t("plugins.view.loading")} />
  {:else if page === null}
    <EmptyState icon="puzzle" title={t("plugins.view.gone")} sub={t("plugins.view.gone.sub")} />
  {:else if !page.view?.rows.length}
    <EmptyState icon="puzzle" title={page.view?.empty || t("plugins.view.empty")} />
  {:else}
    <div class="rows">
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
    </div>
  {/if}
  {#if page}<div class="by">{tf("plugins.view.by", { name: page.name })}</div>{/if}
  <RiskNote />
</div>

<style>
  .pp { display: flex; flex-direction: column; gap: 16px; padding-bottom: 20px; max-width: 760px; }
  .tx { margin: 0; font-size: var(--sm); line-height: 1.5; color: var(--dim); white-space: pre-line; }
  .rows > .row + .row { border-top: 1px solid rgba(255, 255, 255, .06); }
  .val { font-size: var(--sm); color: var(--dim); }
  .by { font-size: var(--xs); color: var(--dim); }
</style>

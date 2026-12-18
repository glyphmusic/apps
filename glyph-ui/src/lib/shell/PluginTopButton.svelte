<script lang="ts">
  // A plugin's button in the title bar (manifest `page.topbar`), drawn like
  // the status marks beside it (.gs in Titlebar.svelte): its icon, and the
  // short status its code sets (`ui.status`). Opens the plugin's own page.
  import Icon from "../components/Icon.svelte";
  import { app } from "../state.svelte";
  import { tip } from "../ui.svelte";
  import { pl } from "../settings/plugins-state.svelte";
  import { partMenu } from "../settings/plugin-parts.svelte";
  import type { PluginTopView } from "../settings/types";
  let { view }: { view: PluginTopView } = $props();
  const s = $derived(view.status ?? null);
  const own = $derived(!view.icon ? pl.ui.icons?.[view.id] : undefined);
  const label = $derived(s?.tip || (s?.text ? `${view.title} · ${s.text}` : view.title));
  const on = $derived(app.view === "plugin" && app.openPlugin === view.id && !app.settingsOpen);
</script>

<button class="pb" class:wide={!!s?.text} class:on data-no-drag data-part="plugin-topbar" aria-label={label} use:tip={label}
  onmousedown={(e) => e.stopPropagation()} onclick={() => app.openPluginPage(view.id)} oncontextmenu={(e) => partMenu(e, view.id, "topbar", view.title)} style:color={s?.color ?? undefined}>
  {#if s?.icon}<Icon name={s.icon} size={16} />
  {:else if own}<img src={own} alt="" width="16" height="16" />
  {:else}<Icon name={view.icon ?? "puzzle"} size={16} />{/if}
  {#if s?.text}<span class="tx">{s.text}</span>{/if}
</button>

<style>
  .pb { flex: none; height: 32px; min-width: 32px; display: inline-flex; align-items: center; justify-content: center; gap: 6px; border-radius: var(--corner-control); background: #141414; color: var(--dim); transition: background-color .12s, transform .12s, color .12s; }
  .pb.wide { padding: 0 10px; }
  .pb:hover, .pb.on { background: #222224; color: var(--text); }
  .pb:active { transform: scale(.94); }
  .pb img { border-radius: var(--corner-sm); object-fit: cover; }
  .tx { max-width: 140px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--xs); }
</style>

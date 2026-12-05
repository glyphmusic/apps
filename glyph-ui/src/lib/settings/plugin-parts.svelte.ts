// Parts plugins add outside Settings that the user can hide (right-click or
// long press > Hide): the sidebar / drawer entry of a plugin page ("page"),
// its title bar button ("topbar"), the page in search ("search") and each
// command in search ("cmd:<id>"). Saved in the synced config as
// `visuals.plugin_hidden` ("<plugin>/<part>"); shown again from the same
// menu or Settings > Plugins > the plugin ("Hidden parts").
import { app } from "../state.svelte";
import { t, tf } from "../i18n.svelte";
import { pl, showPlugin } from "./plugins-state.svelte";
import { setTab } from "./settings.svelte";
import { runCommand } from "./plugin-extras.svelte";
import { scoreMatch } from "../shell/quick-jump";

const key = (plugin: string, part: string) => `${plugin}/${part}`;

function hiddenList(): string[] { return app.config?.visuals?.plugin_hidden ?? []; }

export function isPartHidden(plugin: string, part: string): boolean {
  return hiddenList().includes(key(plugin, part));
}

export function hidePart(plugin: string, part: string) {
  const k = key(plugin, part);
  if (hiddenList().includes(k)) return;
  app.setConfig((c) => { c.visuals.plugin_hidden = [...(c.visuals.plugin_hidden ?? []), k]; });
}

export function showPart(plugin: string, part: string) {
  const k = key(plugin, part);
  app.setConfig((c) => { c.visuals.plugin_hidden = (c.visuals.plugin_hidden ?? []).filter((x) => x !== k); });
}

/** Hidden parts of one plugin (also ones it no longer adds). */
export function hiddenPartsOf(plugin: string): string[] {
  const p = `${plugin}/`;
  return hiddenList().filter((k) => k.startsWith(p)).map((k) => k.slice(p.length));
}

function commandName(plugin: string, part: string): string {
  const id = part.slice(4);
  return (pl.ui.commands ?? []).find((c) => c.plugin === plugin && c.id === id)?.label ?? id;
}

/** What a hidden part is, for the list in Settings. */
export function partLabel(plugin: string, part: string): string {
  if (part.startsWith("cmd:")) return tf("plugins.hide.command", { name: commandName(plugin, part) });
  if (part === "page" || part === "topbar" || part === "search") return t(`plugins.hide.${part}`);
  return part;
}

/** The menu entry that shows a hidden part again. */
export function showPartLabel(plugin: string, part: string): string {
  if (part.startsWith("cmd:")) return tf("plugins.hide.show.command", { name: commandName(plugin, part) });
  if (part === "page" || part === "topbar" || part === "search") return t(`plugins.hide.show.${part}`);
  return part;
}

/** Right-click (long press on phones) on a plugin's part: the app menu with "Hide". */
export function partMenu(e: MouseEvent, plugin: string, part: string, label: string) {
  e.preventDefault();
  e.stopPropagation();
  app.openCtx({ x: e.clientX, y: e.clientY, track: null, pluginPart: { plugin, part, label } });
}

/** Opens Settings > Plugins on this installed plugin (where its hidden parts are listed). */
export function openPluginDetail(id: string) {
  app.openSettings("plugins");
  setTab("plugins", 0);
  showPlugin(id);
}

/** Plugin pages and commands for search, without the hidden ones. */
export interface PluginSearchItem { plugin: string; part: string; label: string; sub: string; icon: string; keywords: string[]; run: () => void }

export function pluginSearchItems(): PluginSearchItem[] {
  const out: PluginSearchItem[] = [];
  for (const v of pl.ui.views ?? []) {
    if (isPartHidden(v.id, "search")) continue;
    out.push({ plugin: v.id, part: "search", label: v.title, sub: t("plugins.hide.kind_page"), icon: v.icon ?? "puzzle", keywords: [v.id], run: () => app.openPluginPage(v.id) });
  }
  for (const c of pl.ui.commands ?? []) {
    if (isPartHidden(c.plugin, `cmd:${c.id}`)) continue;
    out.push({ plugin: c.plugin, part: `cmd:${c.id}`, label: c.label, sub: c.plugin_name, icon: "puzzle", keywords: [c.plugin_name], run: () => runCommand(c) });
  }
  return out;
}

/** Plugin pages and commands matching a search, best first (the quick search's
 *  scoring). `all`: an empty search lists every one (the "Plugins" filter). */
export function matchPluginItems(query: string, limit = 5, all = false): PluginSearchItem[] {
  const q = query.trim().toLowerCase();
  if (!q) return all ? pluginSearchItems().slice(0, limit) : [];
  return pluginSearchItems()
    .map((it) => ({ it, score: Math.max(scoreMatch(it.label, q), ...it.keywords.map((k) => scoreMatch(k, q) * 0.9)) }))
    .filter((x) => x.score > 0)
    .sort((a, b) => b.score - a.score)
    .slice(0, limit)
    .map((x) => x.it);
}

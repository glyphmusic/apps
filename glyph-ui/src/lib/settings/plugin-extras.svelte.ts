// What running plugins add outside Settings: menu entries (song, playlist,
// artist, album), commands (quick search and keyboard shortcuts) and their
// own pages (app/plugins.rs extras_json, plugin_menu / plugin_command /
// plugin_view). The lists come with the plugin state (pl.ui).
import { backend } from "../api/backend";
import { app } from "../state.svelte";
import { tf } from "../i18n.svelte";
import { pl } from "./plugins-state.svelte";
import { errText } from "./util";
import type { Track } from "../api/types";
import type { PluginCommand, PluginMenuEntry, PluginTopView, PluginView } from "./types";

/** What an open plugin page shows; `null`: the plugin does not run (anymore). */
export interface PluginPageState { plugin: string; name: string; title: string; view: PluginView | null }

export const views = $state<{ byId: Record<string, PluginPageState | null> }>({ byId: {} });

/** Menu entries of running plugins for one kind of menu. */
export function pluginMenu(menu: PluginMenuEntry["menu"]): PluginMenuEntry[] {
  return (pl.ui.menus ?? []).filter((m) => m.menu === menu);
}

/** What a menu entry is for, as the backend wants it. */
export type MenuTarget =
  | { song: Track }
  | { playlist: { id: string; name: string } }
  | { artist: string }
  | { album: { title: string; artist: string } };

export function runMenu(m: PluginMenuEntry, target: MenuTarget) {
  backend().call("plugin_menu", { plugin: m.plugin, id: m.id, target }).catch((e) => app.toastProblem(errText(e)));
}

export function runCommand(c: Pick<PluginCommand, "plugin" | "id">) {
  backend().call("plugin_command", { plugin: c.plugin, id: c.id }).catch((e) => app.toastProblem(errText(e)));
}

/** Loads what a plugin page shows (the plugin is told it opened and may update it). */
export async function openPluginView(id: string) {
  try {
    const v = await backend().call<PluginPageState | undefined>("plugin_view", { plugin: id });
    views.byId[id] = v ?? null;
  } catch {
    views.byId[id] = null;
  }
}

export function pageAction(plugin: string, row: string, action: string) {
  backend().call("plugin_view_action", { plugin, row, action }).catch((e) => app.toastProblem(errText(e)));
}

/** A plugin shortcut as `eventKey` writes it: `ctrl+shift+l` -> `secondary-shift-l`. */
export function shortcutKey(s: string): string {
  return s.split("+").map((p) => (p === "ctrl" ? "secondary" : p)).join("-");
}

/** Runs the plugin command on this key, if any (Glyph's own shortcuts were checked first). */
export function runPluginShortcut(key: string, typing: boolean): boolean {
  if (app.settingsOpen) return false;
  // Ctrl+Alt is AltGr on many keyboards: never taken while typing.
  if (typing && key.includes("secondary") && key.includes("alt")) return false;
  const c = (pl.ui.commands ?? []).find((c) => c.shortcut && shortcutKey(c.shortcut) === key);
  if (!c) return false;
  runCommand(c);
  return true;
}

let started = false;

/** Live updates of plugin pages and the links plugins want opened. */
export function initPluginExtras() {
  if (started) return;
  started = true;
  // A plugin changed what its title bar button shows (ui.status).
  backend().on("plugin_status", (e: { plugin: string; status: PluginTopView["status"] }) => {
    const v = (pl.ui.views ?? []).find((x) => x.id === e.plugin);
    if (v) v.status = e.status;
  });
  backend().on("plugin_view", (e: { plugin: string; view: PluginView }) => {
    const cur = views.byId[e.plugin];
    if (cur) views.byId[e.plugin] = { ...cur, view: e.view };
  });
}

/** A plugin asks to open a link: only after the user says yes, naming the plugin. */
export function askOpenUrl(e: { url: string; name: string }) {
  let host = e.url;
  try { host = new URL(e.url).host; } catch { /* the backend checked it */ }
  app.ask({
    title: tf("plugins.open_url.title", { name: e.name }),
    body: tf("plugins.open_url.body", { name: e.name, host, url: e.url }),
    ok: tf("plugins.open_url.ok", { host }),
    run: () => { backend().call("open_url", { url: e.url }).catch((err) => app.toastProblem(errText(err))); },
  });
}

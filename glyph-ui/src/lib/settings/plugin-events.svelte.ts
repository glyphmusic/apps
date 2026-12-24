// Things the backend asks the UI to do for plugins, AI assistants and imports
// (src/app/plugin_api.rs ui.open / ui.search / ui.open_artist / lyrics.publish,
// controls.rs mcp_approval, import.rs open_list after an import).
import { initPluginSongs } from "../plugin-songs.svelte";
import { backend } from "../api/backend";
import { app } from "../state.svelte";
import { tf } from "../i18n.svelte";
import { openPlugin, setTab } from "./settings.svelte";
import { loadPlugins, pl } from "./plugins-state.svelte";
import { lyr, loadAlternatives } from "../pages/nowplaying/lyrics-state.svelte";
import type { Lyrics } from "../api/types";
import { askOpenUrl, initPluginExtras } from "./plugin-extras.svelte";
import { initPluginSlots } from "../plugin-slots.svelte";
import { initMcpScreenshot } from "../mcp-screenshot";
import type { View } from "../state.svelte";

/** An AI assistant asking for access (oldest first); the dialog answers the first. */
export interface McpApproval { id: string; client: string; code: string }
export const mcpq = $state<{ approvals: McpApproval[] }>({ approvals: [] });

export function answerMcp(id: string, allow: boolean) {
  mcpq.approvals = mcpq.approvals.filter((a) => a.id !== id);
  backend().call("mcp_approve", { id, allow });
}

/** A page a plugin opens (ui.navigate; the backend checked the name and the playlist). */
function openForPlugin(to: string, id?: string) {
  if (to === "liked") app.openListView({ kind: "liked" });
  else if (to === "recent") app.openListView({ kind: "recent" });
  else if (to === "downloads") app.openListView({ kind: "downloads" });
  else if (to === "playlist" && id && app.playlist(id)) app.openListView({ kind: "playlist", id });
  else if (to === "queue") app.showQueue = true;
  else if (to === "lyrics") { app.showLyrics = true; app.navigate("now_playing"); }
  else if (["home", "search", "library", "now_playing", "stats", "releases"].includes(to)) app.navigate(to as View);
}

let started = false;

export async function initPluginEvents() {
  if (started) return;
  started = true;
  const api = backend();
  initPluginExtras();
  initPluginSongs();
  initPluginSlots();
  initMcpScreenshot();

  api.on("plugin_ui", async (e) => {
    if (e.kind === "page") {
      if (!pl.loaded) await loadPlugins();
      const i = pl.ui.pages.findIndex((p) => p.id === e.id);
      if (i >= 0) { app.settingsOpen = true; setTab("plugins", 2 + i); }
    }
    // A plugin's own page (ui.open_page), a link it wants opened (asked first).
    else if (e.kind === "view") app.openPluginPage(e.id);
    else if (e.kind === "open_url") askOpenUrl(e);
    else if (e.kind === "search") {
      // run: false only fills the field (ui.search with { run: false }).
      if (e.run === false) { app.setQuery(e.query, false); app.navigate("search"); }
      else app.searchFor(e.query);
      // After the search started: a new one begins with the best matches.
      if (e.filter) { app.searchFilter = e.filter; app.searchAll = e.query.trim().toLowerCase(); }
    }
    else if (e.kind === "navigate") openForPlugin(e.to, e.id);
    else if (e.kind === "artist") app.openArtistPage(e.name);
    else if (e.kind === "install") openPlugin(e.id);
    // An AI assistant installed, removed or switched a plugin: show the new list and say so.
    else if (e.kind === "changed") {
      await loadPlugins();
      // "sync" is the account sync, not an assistant: the list just updates.
      if (e.what !== "sync") app.toast(tf(`mcp.plugins.${e.what}`, { name: e.name }), "info");
    }
    // A .zip in the plugins folder could not be installed (it stays there).
    else if (e.kind === "zip_failed") app.toastProblem(tf("plugins.zip.folder_failed", { name: e.name, e: e.error }));
  });

  // Lyrics a plugin published: shown when the song has none, already shows
  // plugin lyrics, or the plugin adds word-by-word sync.
  api.on("plugin_lyrics", (e) => {
    if (e.key !== app.currentKey) return;
    const shown = app.lyrics.lyrics;
    const incoming = e.lyrics as Lyrics;
    if (!shown || shown.source?.startsWith("Plugin: ") || (!shown.word_synced && !!incoming.word_synced && shown.source !== "Custom" && shown.source !== "AI")) {
      app.lyrics = { key: e.key, lyrics: incoming, loading: false };
    }
    lyr.loaded = false;
    void loadAlternatives();
  });

  // A plugin stopped: its lyrics are no choice anymore, and shown ones are replaced.
  api.on("plugin_lyrics_reset", () => {
    lyr.loaded = false;
    if (app.lyrics.lyrics?.source?.startsWith("Plugin: ")) app.loadLyrics();
  });

  api.on("open_playlist", (id) => app.openListView({ kind: "playlist", id }));

  api.on("mcp_approvals", (list) => (mcpq.approvals = list));
  const pending = await backend().call<McpApproval[] | undefined>("mcp_pending");
  if (pending?.length) mcpq.approvals = pending;
}

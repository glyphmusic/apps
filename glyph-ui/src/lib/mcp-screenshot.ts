// A picture of Glyph for AI assistants (crates/glyph-app/src/plugin_api.rs
// `screenshot`): the core says which page to show and how long to wait, this
// window shows it, draws itself (modern-screenshot) and answers with
// `mcp_screenshot_done`. Plugin code runs here, so a plugin maker sees what
// they made, exactly as the user does.
import { tick } from "svelte";
import { backend } from "./api/backend";
import { app } from "./state.svelte";
import { openPlugin, setTab } from "./settings/settings.svelte";
import { loadPlugins, pl } from "./settings/plugins-state.svelte";
import type { McpScreenshot } from "./api/types";

/** One picture at a time: a request that comes while one is drawn waits. */
let queue: Promise<void> = Promise.resolve();

/** The pages only this tool opens (`plugin_api.rs` PLUGIN_PAGES); the rest
 *  the core opens itself with `open_page` before it asks for the picture. */
async function show(page: McpScreenshot["page"]) {
  if (page.plugin) {
    app.openPluginPage(page.plugin);
  } else if (page.plugin_settings) {
    openPlugin(page.plugin_settings);
  } else if (page.plugin_options) {
    if (!pl.loaded) await loadPlugins();
    const i = pl.ui.pages.findIndex((p) => p.id === page.plugin_options);
    if (i >= 0) { app.settingsOpen = true; setTab("plugins", 2 + i); }
  }
}

/** The window as it shows now, as a `data:image/jpeg` address. */
async function draw(): Promise<string> {
  // Loaded on first use: the web player and the phone never draw themselves
  // unless an assistant asks for a picture.
  const { domToJpeg } = await import("modern-screenshot");
  const el = document.getElementById("app") ?? document.body;
  const own = getComputedStyle(document.body).backgroundColor;
  const backgroundColor = !own || own === "rgba(0, 0, 0, 0)" || own === "transparent" ? "#000" : own;
  // A phone's or a 4K screen's pixel ratio would only make the picture huge;
  // 2x is sharp enough to look at.
  const scale = Math.max(1, Math.min(2, window.devicePixelRatio || 1));
  return domToJpeg(el, {
    scale,
    quality: 0.85,
    backgroundColor,
    // Above this the canvas is empty on some webviews (the picture went black).
    maximumCanvasSize: 24_000_000,
    // Covers and plugin pictures that cannot be read (other sites) stay empty.
    timeout: 12_000,
  });
}

async function run(e: McpScreenshot) {
  try {
    await show(e.page ?? {});
    // Two frames: the page has laid itself out before it is drawn.
    await tick();
    await new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));
    if (e.wait_ms > 0) await new Promise((r) => setTimeout(r, Math.min(10_000, e.wait_ms)));
    const data = await draw();
    await backend().call("mcp_screenshot_done", { id: e.id, data, error: null });
  } catch (err) {
    const error = (err as Error)?.message ?? String(err);
    await backend().call("mcp_screenshot_done", { id: e.id, data: null, error }).catch(() => {});
  }
}

let started = false;

export function initMcpScreenshot() {
  if (started) return;
  started = true;
  backend().on("mcp_screenshot", (e) => {
    queue = queue.then(() => run(e)).catch(() => {});
  });
}

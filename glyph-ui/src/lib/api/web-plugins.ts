// Plugins in the web player. The app's Rust plugin host is not here, so the
// browser does it itself, straight from GitHub like the app (never through
// glyph-server): the catalog (glyphmusic/plugins index.json + the GitHub
// topic glyph-plugin), install / remove / on-off, and what plugins bring to
// the UI: themes, looks (font, corners, spacing, icons, style sheet, layout),
// texts and hidden rows. Plugin code does not run in the browser: code
// plugins show a note, and ones that are only code stay app-only.
// The installed list is kept in this browser (web-store); which ones are
// off is config.plugins.disabled, like the app.
import type { Config } from "./types";
import type { PluginCatalog, PluginInstalled, PluginListing, PluginUiState } from "../settings/types";
import { fetchManifest, installedOf, listing, loadFiles, rawBase, uiOf, validId, type Json, type Loaded, type Origin } from "./plugin-load";
import { load, save } from "./web-store";

const INDEX_URL = "https://raw.githubusercontent.com/glyphmusic/plugins/main/index.json";
const TOPIC_URL = "https://api.github.com/search/repositories?q=topic:glyph-plugin&sort=stars&per_page=100";
/** The catalog is fetched again after an hour (or on "refresh"). */
const FRESH_MS = 60 * 60 * 1000;

interface Kept { manifest: Json; origin: Origin; at: number }
interface CachedCatalog { at: number; catalog: PluginCatalog; manifests: Record<string, { manifest: Json; origin: Origin }> }

/** Only code, nothing the browser can show: needs the app. */
export function appOnly(m: Json): boolean {
  return !!m.main && !m.theme && !m.look && !Object.keys(m.strings ?? {}).length && !(m.hide ?? []).length;
}

export interface WebPluginCtx {
  config: () => Config;
  setConfig: (f: (c: Config) => void) => void;
  toast: (key: string, kind?: "ok" | "info") => void;
}

export function webPluginHandlers(ctx: WebPluginCtx): Record<string, (a: Record<string, any>) => unknown> {
  let kept: Kept[] = load<Kept[]>("plugins") ?? [];
  let catalog: CachedCatalog | null = load<CachedCatalog>("plugin_catalog");
  const files = new Map<string, Promise<Loaded>>();
  const persist = () => save("plugins", kept);

  const disabled = () => ctx.config().plugins?.disabled ?? [];
  const filesOf = (k: Kept) => {
    let p = files.get(k.manifest.id);
    if (!p) {
      p = loadFiles(k.manifest, rawBase(k.origin.repo, k.origin.rev, k.origin.path));
      files.set(k.manifest.id, p);
    }
    return p;
  };

  async function state() {
    const sorted = [...kept].sort((a, b) => String(a.manifest.name).localeCompare(String(b.manifest.name)));
    const off = disabled();
    const loaded = await Promise.all(sorted.map(filesOf));
    const installed: PluginInstalled[] = sorted.map((k, i) => {
      const inst = installedOf(listing(k.manifest, k.origin), Math.floor(k.at / 1000), !off.includes(k.manifest.id), loaded[i].problems);
      // A newer version in the catalog.
      const c = catalog?.manifests[k.manifest.id];
      if (c && c.manifest.version !== k.manifest.version && c.origin.repo.toLowerCase() === k.origin.repo.toLowerCase()) inst.update = listing(c.manifest, c.origin);
      return inst;
    });
    const ui: PluginUiState = uiOf(loaded.filter((_, i) => !off.includes(sorted[i].manifest.id)));
    return { installed, unfit: [], ui, can_pin_icon: false };
  }

  async function fetchCatalog(force: boolean): Promise<PluginCatalog> {
    if (!force && catalog && Date.now() - catalog.at < FRESH_MS) return catalog.catalog;
    const manifests: CachedCatalog["manifests"] = {};
    let partial = false;
    const checked: PluginListing[] = [];
    try {
      const index = (await (await fetch(INDEX_URL)).json()) as { plugins: { repo: string; path: string; rev: string; manifest: Json; stars?: number; updated?: string }[] };
      for (const e of index.plugins ?? []) {
        if (!validId(e.manifest?.id) || manifests[e.manifest.id]) continue;
        const origin: Origin = { repo: e.repo, path: e.path ?? "", rev: e.rev, checked: true, stars: e.stars ?? null, updated: e.updated ?? null };
        manifests[e.manifest.id] = { manifest: e.manifest, origin };
        checked.push(listing(e.manifest, origin));
      }
    } catch (e) {
      console.warn("[web plugins] index", e);
      if (catalog) return catalog.catalog;
      throw e;
    }
    const community: PluginListing[] = [];
    try {
      const r = await fetch(TOPIC_URL, { headers: { accept: "application/vnd.github+json" } });
      if (!r.ok) throw new Error(`HTTP ${r.status}`);
      const page = (await r.json()) as { items: { full_name: string; default_branch: string; stargazers_count: number; pushed_at: string }[] };
      const repos = page.items.filter((x) => !checked.some((c) => c.repo.toLowerCase() === x.full_name.toLowerCase()));
      await Promise.all(repos.map(async (x) => {
        try {
          const m = await fetchManifest(rawBase(x.full_name, x.default_branch, ""));
          if (!validId(m.id) || manifests[m.id]) return;
          const origin: Origin = { repo: x.full_name, path: "", rev: x.default_branch, checked: false, stars: x.stargazers_count, updated: x.pushed_at };
          manifests[m.id] = { manifest: m, origin };
          community.push(listing(m, origin));
        } catch { /* not a plugin repo */ }
      }));
    } catch (e) {
      // GitHub's search limit for browsers is low: the checked list still shows.
      console.warn("[web plugins] topic search", e);
      partial = true;
    }
    const c: PluginCatalog = { checked, community, partial };
    catalog = { at: Date.now(), catalog: c, manifests };
    save("plugin_catalog", catalog);
    return c;
  }

  return {
    plugins_state: () => state(),
    plugins_catalog: (a) => fetchCatalog(!!a.force),
    plugin_install: async (a) => {
      const c = catalog?.manifests[a.id];
      const origin: Origin = c && c.origin.repo.toLowerCase() === String(a.repo).toLowerCase()
        ? { ...c.origin, rev: a.rev || c.origin.rev, path: a.path ?? c.origin.path }
        : { repo: a.repo, path: a.path ?? "", rev: a.rev || "HEAD", checked: false };
      // The manifest at that commit (an earlier version picked in the list has its own).
      const manifest = c && origin.rev === c.origin.rev ? c.manifest : await fetchManifest(rawBase(origin.repo, origin.rev, origin.path));
      if (!validId(manifest.id) || manifest.id !== a.id) throw new Error("broken");
      if (appOnly(manifest)) throw new Error("app_only");
      kept = [...kept.filter((k) => k.manifest.id !== a.id), { manifest, origin, at: Date.now() }];
      files.delete(a.id);
      persist();
      ctx.setConfig((cfg) => { if (cfg.plugins) cfg.plugins.disabled = (cfg.plugins.disabled ?? []).filter((x) => x !== a.id); });
    },
    plugin_uninstall: (a) => {
      kept = kept.filter((k) => k.manifest.id !== a.id);
      files.delete(a.id);
      persist();
      ctx.setConfig((cfg) => {
        if (cfg.plugins) cfg.plugins.disabled = (cfg.plugins.disabled ?? []).filter((x) => x !== a.id);
        if (cfg.visuals?.theme === `plugin:${a.id}`) cfg.visuals.theme = "glyph";
      });
    },
    plugin_enable: (a) => {
      ctx.setConfig((cfg) => {
        if (!cfg.plugins) return;
        const rest = (cfg.plugins.disabled ?? []).filter((x) => x !== a.id);
        cfg.plugins.disabled = a.on ? rest : [...rest, a.id];
      });
    },
    plugins_reload: () => { files.clear(); },
    // Kept in this browser only; nothing to sync or pin here.
    plugin_set_local_only: () => {},
    plugin_prefer: () => {},
    plugin_pin_icon: () => ctx.toast("web.app_only", "info"),
    plugin_check_zip: () => { throw new Error("app_only"); },
    plugin_install_zip: () => ctx.toast("web.app_only", "info"),
  };
}

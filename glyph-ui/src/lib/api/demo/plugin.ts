// Demo only: shows a plugin from a folder on a web server inside the demo
// app, so plugin makers (and AI agents, glyph-plugins/scripts/preview.mjs)
// see how it looks without the real app:
//
//   http://localhost:5173/?plugin=http://localhost:4790/
//
// `plugin` is the address of the folder with glyph-plugin.json (CORS on);
// it may be given more than once. The plugin shows as installed and on,
// the way plugins.rs ui_json / installed_json build it: its texts, hidden
// rows, look (font, corners, spacing, icons, style sheet, layout), its
// settings sections, menus, commands and own page. A theme is picked.
// Its code does not run: rows have their default values and its own page
// stays empty. `&plugin-page` opens the plugin's own page (manifest `page`).
import type { DemoCtx, DemoHandler } from "../demo";
import type { PluginInstalled, PluginSection, PluginUiState } from "../../settings/types";
import type { PluginLook } from "../../skin";
import { handlers as settings, st } from "./settings";

type Text = string | Record<string, string> | undefined;
type Json = Record<string, any>;

// Read once: the page routes drop the query from the address soon after.
const query = new URLSearchParams(typeof location === "undefined" ? "" : location.search);
const urls = query.getAll("plugin").filter(Boolean);
const openPage = query.has("plugin-page");
/** The app follows the browser's language in the demo; plugin texts do too. */
const LANG = typeof navigator === "undefined" ? "en" : navigator.language.slice(0, 2).toLowerCase();

/** Text in the demo's language, else English, else any (manifest.rs Text::get). */
function text(t: Text): string {
  if (!t) return "";
  if (typeof t === "string") return t;
  return t[LANG] ?? t.en ?? Object.values(t)[0] ?? "";
}

const hex = (s: unknown): number => (typeof s === "string" && /^#[0-9a-f]{6}$/i.test(s) ? parseInt(s.slice(1), 16) : 0);
const FONT_FILE = /\.(woff2?|ttf|otf)$/i;
const MIME: Record<string, string> = {
  woff2: "font/woff2", woff: "font/woff", ttf: "font/ttf", otf: "font/otf",
  png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp", gif: "image/gif", svg: "image/svg+xml",
};
const mime = (f: string) => MIME[f.split(".").pop()!.toLowerCase()] ?? "application/octet-stream";

interface Loaded { m: Json; base: string; installed: PluginInstalled; look: PluginLook | null; icon: string | null; problems: string[] }

async function get(base: string, file: string): Promise<Response> {
  const r = await fetch(new URL(file, base));
  if (!r.ok) throw new Error(`${file}: HTTP ${r.status}`);
  return r;
}

async function dataUrl(base: string, file: string): Promise<string> {
  const bytes = new Uint8Array(await (await get(base, file)).arrayBuffer());
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return `data:${mime(file)};base64,${btoa(bin)}`;
}

/** The style sheet with its url(...) files inlined, like manifest.rs inline_css. */
async function inlineCss(base: string, file: string): Promise<string> {
  const css = await (await get(base, file)).text();
  const sheet = new URL(file, base).href;
  const out: string[] = [];
  let last = 0;
  for (const m of css.matchAll(/url\(\s*(["']?)([^"')]+)\1\s*\)/g)) {
    out.push(css.slice(last, m.index));
    const addr = m[2].trim();
    out.push(addr.startsWith("data:") ? m[0] : `url("${await dataUrl(sheet, addr)}")`);
    last = m.index! + m[0].length;
  }
  out.push(css.slice(last));
  return out.join("");
}

async function load(url: string): Promise<Loaded> {
  const base = url.endsWith("/") ? url : `${url}/`;
  const m = (await (await get(base, "glyph-plugin.json")).json()) as Json;
  const problems: string[] = [];
  const tryOr = async <T>(what: string, f: () => Promise<T>, or: T): Promise<T> => {
    try { return await f(); } catch (e) { problems.push(`${what}: ${(e as Error).message}`); console.warn("[demo plugin]", what, e); return or; }
  };
  const l = m.look as Json | undefined;
  let look: PluginLook | null = null;
  if (l) {
    const icons: Record<string, string> = {};
    for (const [name, file] of Object.entries((l.icons ?? {}) as Record<string, string>)) {
      const svg = await tryOr(`icon ${name}`, async () => (await get(base, file)).text(), "");
      if (svg) icons[name] = svg;
    }
    const icons_hover: Record<string, string> = {};
    for (const [name, file] of Object.entries((l.icons_hover ?? {}) as Record<string, string>)) {
      const svg = await tryOr(`hover icon ${name}`, async () => (await get(base, file)).text(), "");
      if (svg) icons_hover[name] = svg;
    }
    const font = String(l.font ?? ""), mono = String(l.mono ?? "");
    look = {
      plugin: m.id, theme: m.kind === "theme",
      font: FONT_FILE.test(font) ? "" : font, font_data: FONT_FILE.test(font) ? await tryOr("font", () => dataUrl(base, font), null) : null,
      mono: FONT_FILE.test(mono) ? "" : mono, mono_data: FONT_FILE.test(mono) ? await tryOr("mono", () => dataUrl(base, mono), null) : null,
      radius: l.radius ?? null, radii: l.radii ?? {}, spacing: l.spacing ?? null, spacings: l.spacings ?? {},
      home: l.home ?? null, sidebar: l.sidebar ?? null, tabs: l.tabs ?? null, shell: l.shell ?? null, sidebar_position: l.sidebar_position ?? "",
      splash: l.splash ?? null,
      css: l.css ? await tryOr("css", () => inlineCss(base, l.css), "") : "",
      icons,
      icons_hover,
      icon_hover: (l.icon_hover ?? {}) as Record<string, string>,
    };
  }
  const icon = m.icon ? await tryOr("icon", () => dataUrl(base, m.icon), null) : null;
  const appIcon = l?.app_icon ? await tryOr("app_icon", () => dataUrl(base, l.app_icon), null) : null;
  const settingsList = (m.settings ?? []) as Json[];
  const own = `${m.id}.`;
  const strings = (m.strings ?? {}) as Record<string, Record<string, string>>;
  const theme = m.theme as Json | undefined;
  const installed: PluginInstalled = {
    id: m.id, name: m.name ?? m.id, author: m.author ?? "", description: m.description ?? "", version: m.version ?? "0.0.0",
    license: m.license ?? "", min_app: m.min_app ?? null, max_app: m.max_app ?? null, changes: m.changes ?? "", kind: m.kind ?? "extension",
    repo: "local", path: "", rev: "", checked: false, official: false, stars: null, updated: null, installable: "ok",
    code: !!m.main, permissions: [...(m.permissions ?? []), ...((m.network ?? []) as string[]).map((h) => `network:${h}`)],
    theme: theme ? { accent: hex(theme.accent), glow: Array.isArray(theme.glow) && theme.glow.length === 3 ? (theme.glow.map(hex) as [number, number, number]) : null, base: hex(theme.base ?? "#030303") } : null,
    sections: settingsList.map((s) => { const page = (s.page ?? "own") === "own" ? "own page" : s.page; const t = text(s.title); return t ? `${t} (${page})` : page; }),
    menus: ((m.menus ?? []) as Json[]).map((e) => text(e.label)),
    commands: ((m.commands ?? []) as Json[]).map((c) => text(c.label)),
    page: m.page ? text(m.page.title) : null, topbar: !!m.page?.topbar, script: typeof m.main === "string" && m.main.endsWith(".js"),
    strings: Math.max(0, ...Object.values(strings).map((s) => Object.keys(s).length)),
    hide: m.hide ?? [], setup: settingsList.flatMap((s) => (s.items ?? []) as Json[]).filter((i) => i.required).map((i) => text(i.label)),
    look: l ? {
      font: FONT_FILE.test(String(l.font ?? "")) ? "file" : (l.font ?? ""), mono: FONT_FILE.test(String(l.mono ?? "")) ? "file" : (l.mono ?? ""),
      app_icon: !!l.app_icon, layout: !!(l.home || l.sidebar || l.tabs || l.shell || l.sidebar_position), shell: !!l.shell, home: !!l.home, sidebar: !!l.sidebar, tabs: !!l.tabs,
      sidebar_position: l.sidebar_position ?? "", splash: !!l.splash, splash_art: l.splash?.art ?? null,
      radius: l.radius ?? null, radii: l.radii ?? {}, spacing: l.spacing ?? null, spacings: l.spacings ?? {},
      backgrounds: (l.backgrounds ?? []).length, css: !!l.css, assets: (l.assets ?? []).length, icons: Object.keys(l.icons ?? {}).length,
      icon_names: Object.keys(l.icons ?? {}),
      preview: { app_icon: appIcon, icons: Object.fromEntries(Object.entries(look?.icons ?? {}).map(([n, svg]) => [n, `data:image/svg+xml;base64,${btoa(unescape(encodeURIComponent(svg)))}`])), backgrounds: ((l.backgrounds ?? []) as string[]).map((f) => new URL(f, base).href) },
    } : null,
    replaces: [...new Set(Object.values(strings).flatMap((s) => Object.keys(s)).filter((k) => !k.startsWith(own)))].sort(),
    icon, local: true, enabled: true,
    has_page: (!!m.main || !!m.look) && settingsList.some((s) => (s.page ?? "own") === "own"),
    missing_credentials: false, stopped: null, log: [], update: null, latest: null, installed_at: 0, look_problems: problems,
  };
  return { m, base, installed, look, icon, problems };
}

/** A settings row as item_json sends it (default values; the code does not run). */
function item(plugin: string, i: Json) {
  const label = text(i.label);
  const def = i.default ?? ({ toggle: false, slider: i.min ?? 0, select: i.options?.[0]?.value ?? "", text: "" } as Json)[i.type] ?? null;
  return {
    id: i.id, kind: i.type, label, desc: text(i.desc), caption: text(i.caption) || label, url: i.url ?? "", unit: i.unit ?? "",
    min: i.min, max: i.max, step: i.step,
    options: ((i.options ?? []) as Json[]).map((o) => ({ value: o.value, label: text(o.label) })),
    value: i.secret ? "" : i.type === "progress" ? 0 : (st.pluginValues[`${plugin}.${i.id}`] ?? def), status: null, disabled: false, secret: !!i.secret, configured: false,
  };
}

function ui(list: Loaded[], base: PluginUiState): PluginUiState {
  const strings: Record<string, Record<string, string>> = { ...base.strings };
  const sections: PluginSection[] = [...base.sections];
  const pages = [...base.pages];
  const looks = [...(base.looks ?? [])];
  const menus = [...(base.menus ?? [])], commands = [...(base.commands ?? [])], views = [...(base.views ?? [])];
  const icons: Record<string, string> = { ...(base.icons ?? {}) };
  const hidden = new Set(base.hidden);
  for (const { m, look, icon } of list) {
    for (const [lang, map] of Object.entries((m.strings ?? {}) as Record<string, Record<string, string>>)) {
      const t = (strings[lang] ??= {});
      for (const [k, v] of Object.entries(map)) t[k] ??= v;
    }
    for (const h of (m.hide ?? []) as string[]) hidden.add(h);
    if (look) looks.push(look);
    if (icon) icons[m.id] = icon;
    const settingsList = (m.settings ?? []) as Json[];
    if ((m.main || m.look) && settingsList.some((s) => (s.page ?? "own") === "own")) pages.push({ id: m.id, name: m.name });
    if (m.main || m.look) {
      for (const s of settingsList) {
        sections.push({ plugin: m.id, plugin_name: m.name, page: s.page ?? "own", title: text(s.title), after: s.after ?? "", items: ((s.items ?? []) as Json[]).map((i) => item(m.id, i)) });
      }
    }
    // Code plugins: as if it runs (menus, commands, own page).
    if (!m.main) continue;
    for (const e of (m.menus ?? []) as Json[]) menus.push({ plugin: m.id, plugin_name: m.name, id: e.id, label: text(e.label), menu: e.menu ?? "song" });
    for (const c of (m.commands ?? []) as Json[]) commands.push({ plugin: m.id, plugin_name: m.name, id: c.id, label: text(c.label), shortcut: c.shortcut ?? null });
    if (m.page) views.push({ id: m.id, title: text(m.page.title), topbar: !!m.page.topbar, icon: m.page.icon || null, status: null });
  }
  return { ...base, hidden: [...hidden].sort(), sections, pages, strings, looks, menus, commands, views, icons };
}

let loading: Promise<Loaded[]> | null = null;
let picked = false, opened = false;

if (urls.length) {
  const base = settings.plugins_state;
  // Patched in place (not exported as an own handler): settings.ts would
  // otherwise win, as it loads after this file.
  settings.plugins_state = async (ctx: DemoCtx, a) => {
    const list = await (loading ??= Promise.all(urls.map((u) => load(u).catch((e) => { console.error("[demo plugin]", u, e); return null; }))).then((l) => l.filter((x): x is Loaded => !!x)));
    const b = (await base(ctx, a)) as { installed: PluginInstalled[]; unfit: PluginInstalled[]; ui: PluginUiState; can_pin_icon: boolean };
    const ids = new Set(list.map((p) => p.m.id));
    const theme = list.find((p) => p.m.theme);
    if (theme && !picked) {
      picked = true;
      ctx.config.visuals.theme = `plugin:${theme.m.id}`;
      // After the UI has read the plugin themes (loadPlugins), so the colours resolve.
      setTimeout(() => ctx.emit("config", ctx.config), 50);
    }
    const own = list.find((p) => p.m.page && p.m.main);
    if (own && !opened && openPage) {
      opened = true;
      // Again a bit later: the phone layout may still settle its first page.
      for (const ms of [100, 800]) setTimeout(() => void import("../../state.svelte").then(({ app }) => { if (app.view !== "plugin") app.openPluginPage(own.m.id); }), ms);
    }
    return { ...b, installed: [...list.map((p) => p.installed), ...b.installed.filter((p) => !ids.has(p.id))], ui: ui(list, b.ui) };
  };
}

export const handlers: Record<string, DemoHandler> = urls.length ? {
  plugin_view: async (_, a) => {
    const list = (await loading) ?? [];
    const p = list.find((x) => x.m.id === a.plugin);
    if (!p) return null;
    return { plugin: p.m.id, name: p.m.name, title: text(p.m.page?.title), view: { title: text(p.m.page?.title), text: "", empty: "", rows: [] } };
  },
  plugin_menu: () => {},
  plugin_command: () => {},
  plugin_view_action: () => {},
} : {};

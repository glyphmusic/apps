// Turns a plugin folder (glyph-plugin.json and its files, on GitHub or any
// web server with CORS) into what the UI shows: the listing / installed
// entry and its part of PluginUiState, the way plugins.rs listing_json,
// installed_json and ui_json build them in the app. Used by the web player
// (web-plugins.ts), which has no Rust plugin host.
import type { PluginInstalled, PluginListing, PluginUiState } from "../settings/types";
import type { PluginLook } from "../skin";

type Text = string | Record<string, string> | undefined;
export type Json = Record<string, any>;

const LANG = typeof navigator === "undefined" ? "en" : navigator.language.slice(0, 2).toLowerCase();

/** Text in the browser's language, else English, else any (manifest.rs Text::get). */
export function text(t: Text, lang = LANG): string {
  if (!t) return "";
  if (typeof t === "string") return t;
  return t[lang] ?? t.en ?? Object.values(t)[0] ?? "";
}

const hex = (s: unknown): number => (typeof s === "string" && /^#[0-9a-f]{6}$/i.test(s) ? parseInt(s.slice(1), 16) : 0);
const FONT_FILE = /\.(woff2?|ttf|otf)$/i;
const MIME: Record<string, string> = {
  woff2: "font/woff2", woff: "font/woff", ttf: "font/ttf", otf: "font/otf",
  png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp", gif: "image/gif", svg: "image/svg+xml",
};
const mime = (f: string) => MIME[f.split(".").pop()!.toLowerCase()] ?? "application/octet-stream";

/** A listing that is only code, which the web player can't run (web-plugins.ts appOnly). */
export function codeOnly(l: PluginListing): boolean {
  return l.code && !l.theme && !l.look && !l.strings && !l.hide.length;
}

/** A plugin id as manifest.rs valid_id takes it. */
export const validId = (id: unknown) => typeof id === "string" && /^[a-z0-9][a-z0-9_-]{0,63}$/.test(id);

/** Address of a file of a GitHub plugin at a commit (or HEAD). */
export function rawBase(repo: string, rev: string, path: string): string {
  return `https://raw.githubusercontent.com/${repo}/${rev || "HEAD"}/${path ? `${path.replace(/\/+$/, "")}/` : ""}`;
}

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
    out.push(addr.startsWith("data:") ? m[0] : `url("${await dataUrl(sheet, addr).catch(() => addr)}")`);
    last = m.index! + m[0].length;
  }
  out.push(css.slice(last));
  return out.join("");
}

export async function fetchManifest(base: string): Promise<Json> {
  return (await (await get(base, "glyph-plugin.json")).json()) as Json;
}

/** Where a plugin comes from. */
export interface Origin { repo: string; path: string; rev: string; checked: boolean; stars?: number | null; updated?: string | null }

/** The listing as plugins.rs listing_json sends it (web: no Rust check, no app-version range). */
export function listing(m: Json, o: Origin): PluginListing {
  const l = m.look as Json | undefined;
  const base = rawBase(o.repo, o.rev, o.path);
  const settingsList = (m.settings ?? []) as Json[];
  const own = `${m.id}.`;
  const strings = (m.strings ?? {}) as Record<string, Record<string, string>>;
  const theme = m.theme as Json | undefined;
  return {
    id: m.id, name: m.name ?? m.id, author: m.author ?? "", description: m.description ?? "", version: m.version ?? "0.0.0",
    license: m.license ?? "", min_app: m.min_app ?? null, max_app: m.max_app ?? null, changes: m.changes ?? "", kind: m.kind ?? "extension",
    repo: o.repo, path: o.path, rev: o.rev, checked: o.checked, stars: o.stars ?? null, updated: o.updated ?? null,
    // Made by Glyph: its repo is in the glyphmusic org (the owner, never the author text).
    official: o.repo.split("/")[0].toLowerCase() === "glyphmusic",
    installable: "ok",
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
      preview: {
        app_icon: l.app_icon ? new URL(l.app_icon, base).href : null,
        icons: Object.fromEntries(Object.entries((l.icons ?? {}) as Record<string, string>).map(([n, f]) => [n, new URL(f, base).href])),
        backgrounds: ((l.backgrounds ?? []) as string[]).map((f) => new URL(f, base).href),
      },
    } : null,
    replaces: [...new Set(Object.values(strings).flatMap((s) => Object.keys(s)).filter((k) => !k.startsWith(own)))].sort(),
    icon: m.icon ? new URL(m.icon, base).href : null,
  } as PluginListing;
}

/** What an installed plugin brings to the UI (its files fetched once). */
export interface Loaded { m: Json; look: PluginLook | null; icon: string | null; problems: string[] }

export async function loadFiles(m: Json, base: string): Promise<Loaded> {
  const problems: string[] = [];
  const tryOr = async <T>(what: string, f: () => Promise<T>, or: T): Promise<T> => {
    try { return await f(); } catch (e) { problems.push(`${what}: ${(e as Error).message}`); return or; }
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
  return { m, look, icon, problems };
}

/** The UI part of the enabled plugins: texts, hidden rows, looks, icons
 *  (ui_json). Code does not run here, so no sections, menus, commands or pages. */
export function uiOf(list: Loaded[]): PluginUiState {
  const strings: Record<string, Record<string, string>> = {};
  const looks: PluginLook[] = [];
  const icons: Record<string, string> = {};
  const hidden = new Set<string>();
  for (const { m, look, icon } of list) {
    for (const [lang, map] of Object.entries((m.strings ?? {}) as Record<string, Record<string, string>>)) {
      const t = (strings[lang] ??= {});
      // The first plugin wins, like the app (plugins sorted by name).
      for (const [k, v] of Object.entries(map)) t[k] ??= v;
    }
    for (const h of (m.hide ?? []) as string[]) hidden.add(h);
    if (look) looks.push(look);
    if (icon) icons[m.id] = icon;
  }
  return { hidden: [...hidden].sort(), sections: [], pages: [], strings, looks, menus: [], commands: [], views: [], icons } as PluginUiState;
}

/** The installed entry for a listing (installed_json). */
export function installedOf(l: PluginListing, at: number, enabled: boolean, problems: string[]): PluginInstalled {
  return {
    ...l, local: false, local_only: true, enabled, has_page: false, missing_credentials: false,
    stopped: null, log: [], update: null, latest: l.version, installed_at: at, look_problems: problems,
  } as PluginInstalled;
}

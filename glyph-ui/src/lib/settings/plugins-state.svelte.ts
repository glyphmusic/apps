// Plugin state of Settings > Plugins (app/plugins.rs PluginsUi + the
// actions on Glyph) and of the rows plugins add to other pages
// (settings/plugin_ui.rs). Plugins load locally from GitHub through the
// backend, never through glyph-server.
import { backend } from "../api/backend";
import { app } from "../state.svelte";
import { setOverrides, t, tf } from "../i18n.svelte";
import { setPluginThemes, type Theme } from "../theme";
import { loadBackgrounds } from "../backgrounds.svelte";
import { errText } from "./util";
import { resetLiveDecos } from "../plugin-songs.svelte";
import { applySkinOptions } from "../skin";
import { svc } from "../service";
import { preferOrder, sortLikeGlyph, type Named } from "./plugin-order";
import type { PluginCatalog, PluginInstalled, PluginListing, PluginUiState, PluginVersion } from "./types";

export const THEME_PREFIX = "plugin:";
export const themeId = (id: string) => `${THEME_PREFIX}${id}`;

const emptyUi = (): PluginUiState => ({ hidden: [], sections: [], pages: [], strings: {}, looks: [], menus: [], commands: [], views: [], songs: { rules: [], marks: {} }, icons: {} });

export const pl = $state({
  loaded: false,
  installed: [] as PluginInstalled[],
  /** Installed but paused: this Glyph's version does not fit them. */
  unfit: [] as PluginInstalled[],
  catalog: null as PluginCatalog | null,
  downloads: null as Record<string, number> | null,
  /** Official plugin ids the server currently asks to auto-install (campaigns). */
  campaigns: [] as string[],
  loading: false,
  error: null as string | null,
  /** Plugin ids being installed or removed. */
  busy: {} as Record<string, boolean>,
  /** Last failed install per plugin id. */
  failed: {} as Record<string, string>,
  /** Plugin shown in the detail view. */
  detail: null as string | null,
  detailPage: null as "does" | "versions" | null,
  /** First install waiting for the user to accept the warning. */
  confirm: null as PluginListing | null,
  confirmSkip: false,
  /** The waiting install is an earlier version picked by hand (kept afterwards). */
  confirmHold: false,
  /** A dropped or picked .zip is being read and checked. */
  zipBusy: false,
  ui: emptyUi(),
  /** The home screen can get a shortcut with a plugin's app icon (Android). */
  canPinIcon: false,
});

/** Reads the installed plugins and what they add; publishes themes and texts. */
export async function loadPlugins() {
  const st = await backend().call<{ installed: PluginInstalled[]; unfit?: PluginInstalled[]; ui: PluginUiState; can_pin_icon?: boolean } | undefined>("plugins_state");
  if (!st) return;
  pl.canPinIcon = !!st.can_pin_icon;
  pl.installed = st.installed;
  pl.unfit = st.unfit ?? [];
  pl.ui = st.ui;
  applySkinOptions(st.ui.sections ?? []);
  resetLiveDecos();
  pl.loaded = true;
  const themes: Theme[] = st.installed.filter((p) => p.theme).map((p) => ({ id: themeId(p.id), name: p.name, ...p.theme! }));
  setPluginThemes(themes);
  applyTexts();
  // Their pictures join the background picker (App.svelte applies the looks).
  void loadBackgrounds();
}

export function downloadCount(m: PluginListing): number | null {
  if (!pl.downloads || !m.repo || ("local" in m && m.local)) return null;
  const n = pl.downloads[`${m.repo.toLowerCase()}/${m.id}`] ?? 0;
  return Number.isSafeInteger(n) && n >= 0 ? n : null;
}

let countRequest = 0;
async function loadDownloadCounts() {
  const request = ++countRequest;
  try {
    const response = await fetch(svc("/v1/plugins/downloads"));
    const data = response.ok ? await response.json() : null;
    if (request === countRequest) pl.downloads = data && typeof data === "object" && !Array.isArray(data) ? data : null;
  } catch {
    if (request === countRequest) pl.downloads = null;
  }
}

/** Loads the catalog (the backend caches it for an hour unless `force`). */
export async function refreshCatalog(force = false) {
  if (pl.loading) return;
  pl.loading = true;
  void loadDownloadCounts();
  pl.error = null;
  try {
    const c = await backend().call<PluginCatalog | undefined>("plugins_catalog", { force });
    if (c) {
      pl.catalog = c;
      const missing = pl.detail && !findListing(pl.detail);
      if (app.config.plugins.auto_update) for (const l of silentUpdates()) installPlugin(l);
      if (missing && !force) { pl.loading = false; return refreshCatalog(true); }
    }
  } catch (e) { pl.error = errText(e); }
  pl.loading = false;
}

export function findListing(id: string): PluginListing | undefined {
  return pl.catalog?.checked.find((l) => l.id === id) ?? pl.catalog?.community.find((l) => l.id === id);
}

export interface PluginCampaign {
  id: string;
  /** First day (device local, `YYYY-MM-DD`, inclusive). */
  from: string;
  /** Last day (device local, `YYYY-MM-DD`, inclusive). */
  until: string;
}

let campaignsBusy = false;

/** Auto-installs the official plugins the server campaigns right now
 *  (`GET /v1/plugins/campaigns` on the service domain): a campaign names an
 *  official plugin and a window in device local dates. Only listings the
 *  catalog marks official are installed, and only once per campaign here;
 *  an existing install is left alone. Returns false when the server could
 *  not be asked (offline, older server), so the caller may retry later. */
export async function installCampaignPlugins(): Promise<boolean> {
  if (campaignsBusy) return false;
  campaignsBusy = true;
  try {
    const r = await fetch(svc("/v1/plugins/campaigns"));
    if (!r.ok) return false;
    const list = ((await r.json())?.campaigns ?? []) as PluginCampaign[];
    const day = (s: string) => {
      const [y, m, d] = String(s).split("-").map(Number);
      return new Date(y, (m || 1) - 1, d || 1).getTime();
    };
    const now = Date.now();
    pl.campaigns = list
      .filter((c) => c?.id && now >= day(c.from) && now < day(c.until) + 86_400_000)
      .map((c) => c.id);
    for (const id of pl.campaigns) {
      if (findInstalled(id)) continue;
      let listing = findListing(id);
      if (!listing && !pl.catalog && !pl.loading) {
        await refreshCatalog();
        listing = findListing(id);
      }
      if (listing && isOfficial(listing)) installPlugin(listing);
    }
    return true;
  } catch {
    return false;
  } finally {
    campaignsBusy = false;
  }
}

// ---- what a plugin takes over, and conflicts between plugins -------------

/** One thing a plugin changes that only one plugin can: `key` to compare, `label` (i18n key) to show. */
export interface Slot { key: string; label: string }

/** What `m` changes that only one plugin can change at a time. */
export function pluginSlots(m: PluginListing): Slot[] {
  const l = m.look, out: Slot[] = [];
  if (l?.font) out.push({ key: "font", label: "plugins.part.font" });
  if (l?.mono) out.push({ key: "mono", label: "plugins.part.mono" });
  if (l?.app_icon) out.push({ key: "app_icon", label: "plugins.part.app_icon" });
  if (l?.radius != null || Object.keys(l?.radii ?? {}).length) out.push({ key: "corners", label: "plugins.part.corners" });
  if (l?.splash) out.push({ key: "splash", label: "plugins.part.splash" });
  if (l?.sidebar_position) out.push({ key: "sidebar_position", label: "plugins.part.sidebar_position" });
  for (const a of ["home", "sidebar", "tabs", "shell"] as const) if (l?.[a]) out.push({ key: a, label: "plugins.part.layout" });
  for (const n of l?.icon_names ?? []) out.push({ key: `icon:${n}`, label: "plugins.part.icons" });
  for (const k of m.replaces ?? []) out.push({ key: `text:${k}`, label: "plugins.part.texts" });
  return out;
}

/** The parts of your own settings `m` replaces, each one you can take back
 *  while the plugin stays on (config.plugins.own; skin.ts withoutOwn). The app
 *  icon has its own button (pin), so it is not here. */
export function overrideParts(m: PluginListing): { part: string; label: string }[] {
  const l = m.look, out: { part: string; label: string }[] = [];
  const add = (part: string, label: string) => { if (!out.some((x) => x.part === part)) out.push({ part, label }); };
  if (l?.css) add("background", "plugins.part.background");
  if (l?.font) add("font", "plugins.part.font");
  if (l?.mono) add("mono", "plugins.part.mono");
  if (l?.radius != null || Object.keys(l?.radii ?? {}).length) add("corners", "plugins.part.corners");
  if (l?.splash) add("splash", "plugins.part.splash");
  if (l?.sidebar_position) add("sidebar_position", "plugins.part.sidebar_position");
  if (l?.home || l?.sidebar || l?.tabs || l?.shell) add("layout", "plugins.part.layout");
  if (l?.icon_names?.length) add("icons", "plugins.part.icons");
  if (m.replaces?.length) add("texts", "plugins.part.texts");
  return out;
}

/** Parts of `plugin` where you keep your own setting. */
export function ownParts(plugin: string): string[] {
  const p = `${plugin}/`;
  return (app.config?.plugins?.own ?? []).filter((k) => k.startsWith(p)).map((k) => k.slice(p.length));
}

/** Keeps your own setting for one part of a plugin (or gives it back to the plugin). */
export async function setOwnPart(plugin: string, part: string, own: boolean) {
  const k = `${plugin}/${part}`;
  await app.setConfig((c) => {
    const rest = (c.plugins.own ?? []).filter((x) => x !== k);
    c.plugins.own = own ? [...rest, k] : rest;
  });
  applyTexts();
}

/** Plugin texts for i18n, without the Glyph texts of plugins whose "texts" part you took back. */
function applyTexts() {
  const texts: Record<string, Record<string, string>> = JSON.parse(JSON.stringify(pl.ui.strings));
  for (const p of pl.installed) {
    if (!ownParts(p.id).includes("texts")) continue;
    for (const map of Object.values(texts)) for (const k of p.replaces ?? []) delete map[k];
  }
  for (const p of pl.ui.pages) (texts.en ??= {})[`plugin-page.${p.id}`] = p.name;
  setOverrides(texts);
}

/** Your own settings `m` replaces while it is on (labels, i18n keys). */
export function pluginOverrides(m: PluginListing): string[] {
  const l = m.look, out: string[] = [];
  if (l?.css || (m.theme && m.kind !== "theme")) out.push("plugins.part.background");
  for (const s of pluginSlots(m)) if (!out.includes(s.label)) out.push(s.label);
  return out;
}

export interface Conflict { other: PluginInstalled; parts: string[]; wins: boolean }

/** Whether `a` wins over installed `b` (when both change the same thing). */
function beats(a: Named, b: Named): boolean {
  const list: Named[] = pl.installed.some((x) => x.id === a.id) ? pl.installed : sortLikeGlyph([...pl.installed, a], app.config.plugins.order ?? []);
  return list.findIndex((x) => x.id === a.id) < list.findIndex((x) => x.id === b.id);
}

/** Resolves a conflict: `id` wins over `over` from now on. */
export async function preferPlugin(id: string, over: string) {
  const order = preferOrder(pl.installed.map((p) => p.id), id, over);
  await app.setConfig((c) => { c.plugins.order = order; });
  await backend().call("plugin_prefer", { id, over });
  await loadPlugins();
  const name = pl.installed.find((p) => p.id === id)?.name ?? id;
  app.toast(tf("plugins.conflict.resolved", { name }));
}

/** Other plugins in use that change the same things as `m`. Like Glyph
 *  applies them, the first plugin wins: the user's pick, else by name. */
export function pluginConflicts(m: PluginListing): Conflict[] {
  const mine = pluginSlots(m);
  if (!mine.length) return [];
  const keys = new Set(mine.map((s) => s.key));
  const theme = app.config.visuals.theme;
  return pl.installed
    .filter((o) => o.id !== m.id && o.enabled && (o.kind !== "theme" || theme === themeId(o.id)))
    .flatMap((o) => {
      const parts = [...new Set(pluginSlots(o).filter((s) => keys.has(s.key)).map((s) => s.label))];
      return parts.length ? [{ other: o, parts, wins: beats(m, o) }] : [];
    });
}

/** An installed plugin, running or paused. */
export function findInstalled(id: string): PluginInstalled | undefined {
  return pl.installed.find((p) => p.id === id) ?? pl.unfit.find((p) => p.id === id);
}

/** `a` is a higher version than `b` (numbers only, like 1.2.0). */
export function newer(a: string, b: string): boolean {
  const pa = a.split(".").map((x) => parseInt(x, 10) || 0), pb = b.split(".").map((x) => parseInt(x, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) > (pb[i] ?? 0);
  return false;
}

/** Kept at its version: no automatic updates, none from "Update all". */
export function isHeld(id: string): boolean { return (app.config.plugins.held ?? []).includes(id); }
export function setHeld(id: string, on: boolean) {
  if (isHeld(id) === on) return;
  app.setConfig((c) => { c.plugins.held = (c.plugins.held ?? []).filter((x) => x !== id).concat(on ? [id] : []); });
}

/** Keep a plugin strictly on this device (`localOnly = true`) or sync across all signed-in devices. */
export async function setLocalOnly(id: string, localOnly: boolean) {
  try {
    await backend().call("plugin_set_local_only", { id, local_only: localOnly });
    await loadPlugins();
  } catch (e) {
    app.toast(errText(e));
  }
}

/** Installed plugins (paused ones too) with an update to take, except kept ones. */
export function pluginUpdates(): PluginListing[] {
  return [...pl.installed, ...pl.unfit].flatMap((p) => (p.update && !isHeld(p.id) ? [p.update] : []));
}

/** `base` (a listing or an installed plugin) as its earlier version `v`. */
export function atVersion(base: PluginListing, v: PluginVersion): PluginListing {
  return { ...base, version: v.version, rev: v.rev, min_app: v.min_app, max_app: v.max_app, changes: v.changes, code: v.code, permissions: v.permissions, installable: v.fits ? "ok" : "needs_newer_app", versions: [], fitting: null };
}

/** Permissions as the warning lists them: `code`, then each permission. */
export function allPermissions(m: PluginListing): string[] {
  // A bundle asks for what the plugins it brings ask for.
  const members = (m.bundle ?? []).filter((b) => !b.installed);
  const code = m.code || members.some((b) => b.code);
  return [...new Set([...(code ? ["code"] : []), ...m.permissions, ...members.flatMap((b) => b.permissions)])];
}

/** Runs code itself or brings a plugin that does (bundles). */
export function hasCode(m: PluginListing): boolean {
  return m.code || (m.bundle ?? []).some((b) => !b.installed && b.code);
}

function newPermissions(l: PluginListing, old: PluginListing): string[] {
  const had = new Set(allPermissions(old));
  return allPermissions(l).filter((p) => !had.has(p));
}

function silentUpdates(): PluginListing[] {
  return pluginUpdates().filter((l) => { const o = findInstalled(l.id); return o && !newPermissions(l, o).includes("clipboard") && (isOfficial(l) || newPermissions(l, o).length === 0); });
}

/** Made by Glyph (glyphmusic org), and so is every plugin it brings along. */
export function isOfficial(m: PluginListing): boolean {
  return !!m.official && (m.bundle ?? []).every((b) => b.installed || b.official);
}

/** Installs or updates `l`. A first install shows the warning first (plugins
 *  are made by other people, installed at your own risk), unless turned off;
 *  plugins with code always show it. Updates go straight through unless they
 *  ask for more permissions. Clipboard access always requires confirmation. */
export function installPlugin(l: PluginListing, hold = false) {
  const old = findInstalled(l.id);
  const fresh = !old;
  const clipboard = (old ? newPermissions(l, old) : allPermissions(l)).includes("clipboard");
  if (isOfficial(l) && !clipboard) return installNow(l, hold);
  const asksMore = old ? newPermissions(l, old).length > 0 : hasCode(l);
  if (clipboard || asksMore || (fresh && !app.config.plugins.skip_install_warning)) {
    showPlugin(l.id);
    pl.confirm = l;
    pl.confirmSkip = false;
    pl.confirmHold = hold;
    return;
  }
  return installNow(l, hold);
}

/** "Install anyway" on the warning. */
export function acceptWarning() {
  const l = pl.confirm;
  if (!l) return;
  pl.confirm = null;
  if (pl.confirmSkip && !hasCode(l)) app.setConfig((c) => { c.plugins.skip_install_warning = true; });
  return installNow(l, pl.confirmHold);
}
export function cancelWarning() { pl.confirm = null; }

/** Installs `l`; `hold` keeps it at that version afterwards (an earlier
 *  version picked by hand), otherwise a kept plugin takes updates again. */
async function installNow(l: PluginListing, hold = false) {
  if (pl.busy[l.id]) return;
  pl.busy[l.id] = true;
  delete pl.failed[l.id];
  const fresh = !findInstalled(l.id);
  try {
    await backend().call("plugin_install", { id: l.id, repo: l.repo, path: l.path, rev: l.rev });
    setHeld(l.id, hold);
    await loadPlugins();
    const id = themeId(l.id);
    if (l.kind === "theme" && (fresh || app.config.visuals.theme === id)) app.setConfig((c) => { c.visuals.theme = id; });
    app.toast(tf(fresh ? "plugins.installed_toast" : "plugins.updated_toast", { name: l.name }));
    if (pl.installed.find((p) => p.id === l.id)?.missing_credentials) openOwnPage(l.id);
  } catch (e) { pl.failed[l.id] = errText(e); }
  delete pl.busy[l.id];
}

/** Asks for confirmation, then removes an installed plugin; its theme goes back to the default. */
export function uninstallPlugin(id: string) {
  if (pl.busy[id]) return;
  const name = findInstalled(id)?.name ?? id;
  app.ask({
    title: tf("plugins.remove.confirm.title", { name }),
    body: t("plugins.remove.confirm.body"),
    ok: t("plugins.remove"),
    danger: true,
    run: () => void removePlugin(id, name),
  });
}

async function removePlugin(id: string, name: string) {
  if (pl.busy[id]) return;
  pl.busy[id] = true;
  if (app.config.visuals.theme === themeId(id)) app.setConfig((c) => { c.visuals.theme = "glyph"; });
  if (app.config.visuals.bg_image?.startsWith(`plugin:${id}/`)) app.setConfig((c) => { c.visuals.bg_image = ""; });
  try {
    await backend().call("plugin_uninstall", { id });
    setHeld(id, false);
    await loadPlugins();
    app.toast(tf("plugins.removed_toast", { name }));
  } catch (e) { app.toastProblem(errText(e)); }
  delete pl.busy[id];
}

export async function setEnabled(id: string, on: boolean) {
  const p = pl.installed.find((x) => x.id === id);
  if (p) p.enabled = on;
  await backend().call("plugin_enable", { id, on });
  await loadPlugins();
}

/** Asks Android to put a Glyph shortcut with the plugin's app icon on the home screen. */
export async function pinPluginIcon(id: string) {
  try {
    await backend().call("plugin_pin_icon", { id });
    app.toast(t("plugins.pin_icon.asked"));
  } catch (e) { app.toastProblem(errText(e)); }
}

/** "Reload" for plugin makers: reads the plugins folder again. */
export async function reloadPlugins() {
  await backend().call("plugins_reload");
  await loadPlugins();
  app.toast(tf("plugins.reloaded", { n: pl.installed.length }));
}

export function showPlugin(id: string) {
  if (pl.confirm && pl.confirm.id !== id) pl.confirm = null;
  pl.detailPage = null;
  pl.detail = id;
}
export function closeDetail() { pl.detail = null; pl.confirm = null; pl.detailPage = null; }

/** Opens the own settings page of a plugin (set by settings.svelte.ts). */
let ownPageHook: ((id: string) => void) | null = null;
export function onOpenOwnPage(f: (id: string) => void) { ownPageHook = f; }
export function openOwnPage(id: string) { ownPageHook?.(id); }

// ---- rows plugins add to Glyph's pages ------------------------------------

/** Labels (translated) of the Glyph rows plugins hide. */
export function hiddenLabels(): Set<string> { return new Set(pl.ui.hidden.map((k) => t(k))); }

export async function setValue(plugin: string, item: string, value: unknown) {
  const it = pl.ui.sections.find((x) => x.plugin === plugin && x.items.some((i) => i.id === item))?.items.find((i) => i.id === item);
  if (it && !it.secret) {
    it.value = value;
    applySkinOptions(pl.ui.sections ?? []);
  }
  const saved = await backend().call<unknown>("plugin_set_value", { plugin, item, value });
  if (!it || it.secret || saved == null) {
    await loadPlugins();
  } else if (it.value === value && saved !== value) {
    // The host can round a slider. A newer edit takes precedence.
    it.value = saved;
    applySkinOptions(pl.ui.sections ?? []);
  }
}

export function pluginAction(plugin: string, item: string) {
  return backend().call("plugin_action", { plugin, item });
}

// ---- own plugins (.zip) ----

/** What the backend found in a packed plugin (plugins::Report). */
interface ZipReport {
  id: string; name: string; version: string; author: string; description: string; kind: string;
  code: boolean; permissions: string[]; network: string[]; replaces: string | null; unused: string[];
}

async function fileBase64(f: Blob): Promise<string> {
  const bytes = new Uint8Array(await f.arrayBuffer());
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

/** Lets the user pick a plugin .zip, then installs it like a dropped one. */
export function pickPluginZip() {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = ".zip,application/zip";
  input.onchange = () => {
    const f = input.files?.[0];
    if (f) void installZipFile(f);
  };
  input.click();
}

/** A packed plugin the user dropped or picked: checked first, then the
 *  own-risk warning (with what its code may do), then installed. */
export async function installZipFile(f: File) {
  if (!f.name.toLowerCase().endsWith(".zip")) { app.toastProblem(t("plugins.zip.not_zip")); return; }
  if (pl.zipBusy) return;
  pl.zipBusy = true;
  let data = "";
  let r: ZipReport;
  try {
    data = await fileBase64(f);
    r = await backend().call<ZipReport>("plugin_check_zip", { data });
  } catch (e) {
    pl.zipBusy = false;
    app.toastProblem(tf("plugins.zip.bad", { e: errText(e) }));
    return;
  }
  pl.zipBusy = false;
  const parts = [tf("plugins.warn.body", { author: r.author.trim() || t("plugins.warn.someone") }), t("plugins.zip.unchecked")];
  if (r.code) {
    const may = [t("plugins.perm.code"), ...r.permissions.filter((p) => p !== "network").map((p) => t(`plugins.perm.${p}`)), ...r.network.map((h) => tf("plugins.perm.network", { host: h }))];
    parts.push(`${t("plugins.warn.may")} ${may.join(", ")}.`);
  }
  if (r.replaces) parts.push(tf("plugins.zip.replaces", { v: r.replaces }));
  app.ask({
    title: tf("plugins.zip.confirm.title", { name: `${r.name} ${r.version}` }),
    body: parts.join("\n\n"),
    ok: t("plugins.warn.accept"),
    run: () => void installZipNow(data, r),
  });
}

async function installZipNow(data: string, r: ZipReport) {
  if (pl.busy[r.id]) return;
  pl.busy[r.id] = true;
  try {
    await backend().call("plugin_install_zip", { data });
    await loadPlugins();
    if (r.kind === "theme" && !r.replaces) app.setConfig((c) => { c.visuals.theme = themeId(r.id); });
    app.toast(tf(r.replaces ? "plugins.updated_toast" : "plugins.installed_toast", { name: r.name }));
    if (pl.installed.find((p) => p.id === r.id)?.missing_credentials) openOwnPage(r.id);
  } catch (e) { app.toastProblem(tf("plugins.zip.bad", { e: errText(e) })); }
  delete pl.busy[r.id];
}

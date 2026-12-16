// "Advanced" settings: pages, sub-tabs and rows that stay hidden until the
// user asks for them, so new users see a short, calm list. Each page has its
// own "More options" fold at the bottom that opens its extra rows; the
// Advanced switch in the nav opens every fold (and the advanced pages,
// sub-tabs and app parts such as stats). Both live on this device only
// (localStorage), off by default.
import { app, type SettingsPage } from "../state.svelte";
import { t } from "../i18n.svelte";
import { slide, type TransitionConfig } from "svelte/transition";
import { cubicOut } from "svelte/easing";

const KEY = "glyph:settings-advanced";

function load(): boolean {
  try { return typeof localStorage !== "undefined" && localStorage.getItem(KEY) === "1"; } catch { return false; }
}

export const adv = $state({ on: load() });

// When the switch last flipped: only then do rows grow in / shrink out.
let flippedAt = 0;

export function setAdvanced(on: boolean) {
  flippedAt = performance.now();
  adv.on = on;
  try { localStorage.setItem(KEY, on ? "1" : "0"); } catch { /* memory only */ }
  // Back to simple: every page starts with its fold shut, never half open.
  if (!on) {
    for (const k of Object.keys(folds) as SettingsPage[]) delete folds[k];
    try { localStorage.removeItem(FOLDS_KEY); } catch { /* memory only */ }
  }
}

const FOLDS_KEY = "glyph:settings-folds";
function loadFolds(): Partial<Record<SettingsPage, boolean>> {
  try { return JSON.parse(localStorage.getItem(FOLDS_KEY) ?? "{}") ?? {}; } catch { return {}; }
}
/** Pages whose "More options" fold is open. */
export const folds = $state<Partial<Record<SettingsPage, boolean>>>(loadFolds());

/** The extra rows of the open settings page show (its fold is open, or the
 *  Advanced switch is on). */
export function advShown(page: SettingsPage = app.settingsPage): boolean {
  return adv.on || folds[page] === true;
}

/** Opens or shuts the "More options" fold of a page. */
// (Turning the Advanced switch off shuts every fold too: see setAdvanced.)
export function setFold(open: boolean, page: SettingsPage = app.settingsPage) {
  flippedAt = performance.now();
  folds[page] = open;
  try { localStorage.setItem(FOLDS_KEY, JSON.stringify(folds)); } catch { /* memory only */ }
}

/** What Advanced shows or hides grows in and shrinks out (height or width,
 *  a little scale and a fade) instead of popping. Only right after the
 *  switch flips: search filtering and opening a page stay instant. */
export function advGrow(node: Element, { axis = "y" }: { axis?: "x" | "y" } = {}): TransitionConfig {
  if (performance.now() - flippedAt > 400 || document.documentElement.classList.contains("reduce-motion")) return { duration: 0 };
  const s = slide(node, { duration: 240, easing: cubicOut, axis });
  const origin = axis === "y" ? "left center" : "center";
  return {
    ...s,
    css: (t, u) => `${s.css?.(t, u) ?? ""};opacity:${t};transform:scale(${0.94 + 0.06 * t});transform-origin:${origin}`,
  };
}

/** Whole pages that only show with Advanced on. */
export const ADVANCED_PAGES = new Set<SettingsPage>(["server"]);

/** Sub-tabs (label keys) that only show with Advanced on. */
export const ADVANCED_SUBTABS = new Set<string>(["settings.sources"]);

/** Rows (label keys) that only show with Advanced on. */
export const ADVANCED_ROWS = new Set<string>([
  "sp.audio.channels",
  "sp.level",
  "sp.mpd",
  "sp.skip_unplayable",
  "sp.patient_search",
  "sp.drift",
  "sp.taste_server",
  "sp.taste_meta",
  "sp.taste_file",
  "sp.eq.headroom",
  "sp.eq.share",
  "sp.render",
  "sp.appearance.startup",
  "sp.appearance.throttle",
  "sp.storage.limit",
  "sp.discord.id",
  "sp.mcp.access.playback",
  "sp.mcp.access.settings",
  "sp.mcp.sessions",
  "sp.transfer.file",
  "sp.transfer.open",
  "sp.system.start_mode",
  "sp.support.diag",
  "sp.support.repo",
  "sp.support.data",
  "update.channel",
  "sp.player.wheel_seek",
  "sp.player.wheel_volume",
  "sp.stats",
  "sp.media_buttons",
  "sp.other_apps_resume",
  "sp.appearance.font",
  "sp.appearance.icons",
  "sp.appearance.list_glow",
  "sp.appearance.cover_color",
  "sp.storage.reveal",
]);

export const pageAdvanced = (p: SettingsPage) => ADVANCED_PAGES.has(p);
export const subHidden = (key: string) => !adv.on && ADVANCED_SUBTABS.has(key);

/** Translated labels of the rows hidden right now (rows only know their label). */
export function hiddenAdvancedLabels(): Set<string> {
  return advShown() ? new Set() : new Set([...ADVANCED_ROWS].map((k) => t(k)));
}

/** The search picked an option: an extra row opens its page's fold first. */
export function revealOption(page: SettingsPage, key: string) {
  if (ADVANCED_ROWS.has(key) && !advShown(page)) setFold(true, page);
}

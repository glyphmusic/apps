// "Advanced" settings: pages, sub-tabs and rows that stay hidden until the
// user turns on the Advanced switch, so new users see a short, calm list.
// The switch lives on this device only (localStorage), off by default.
import type { SettingsPage } from "../state.svelte";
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
}

/** What Advanced shows or hides grows in and shrinks out (height or width,
 *  a little scale and a fade) instead of popping. Only right after the
 *  switch flips: search filtering and opening a page stay instant. */
export function advGrow(node: Element, { axis = "y" }: { axis?: "x" | "y" } = {}): TransitionConfig {
  if (performance.now() - flippedAt > 400 || matchMedia("(prefers-reduced-motion: reduce)").matches) return { duration: 0 };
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
  "about.recent_errors",
  "update.channel",
  "sp.player.wheel_seek",
  "sp.player.wheel_volume",
]);

export const pageAdvanced = (p: SettingsPage) => ADVANCED_PAGES.has(p);
export const subHidden = (key: string) => !adv.on && ADVANCED_SUBTABS.has(key);

/** Translated labels of the rows hidden right now (rows only know their label). */
export function hiddenAdvancedLabels(): Set<string> {
  return adv.on ? new Set() : new Set([...ADVANCED_ROWS].map((k) => t(k)));
}

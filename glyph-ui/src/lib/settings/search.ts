// The settings search, shared by the desktop nav and the phone settings
// screen: finds single options (with their page / sub-tab) for a query.
import { fuzzyMatchText } from "../fuzzy";
import { app, type SettingsPage } from "../state.svelte";
import { t } from "../i18n.svelte";
import { OPTIONS, pageInfo, pageShown, subtabs } from "./pages";
import { onWeb } from "../web";
import { isMobile } from "./util";
import { adv, ADVANCED_SUBTABS, pageAdvanced } from "./advanced.svelte";

const WEB_HIDDEN_KEYS = new Set([
  "sp.playback.mode",
  "sp.patient_search",
  "sp.search.mode",
  "sp.extractor",
  "sp.discord.relay",
  "sp.deck",
  "ytdlp.title",
  "sp.appearance.mini",
  "sp.discord.relay",
  "sp.mcp.mode",
  "sp.support.data",
  "sp.keys.download",
  "sp.notify.updates",
]);
const MOBILE_HIDDEN_KEYS = new Set([
  "glass.music",
  "sp.extractor",
  "sp.deck",
  "sp.discord.relay",
  "ytdlp.title",
  "sp.player.lyrics",
  "sp.player.keys",
  "sp.appearance.mini",
  "sp.appearance.throttle",
  "sp.storage.dl_dir",
  "sp.storage.reveal",
  "sp.storage.local",
  "sp.support.data",
  "sp.keys.play",
  "sp.keys.zen",
  "sp.keys.download",
  "sp.player.wheel_seek",
  "sp.player.wheel_volume",
]);

// OPTIONS count Playback sub-tabs the desktop way (the web player drops General).
const PLAYBACK_TABS = ["sp.sub.general", "sp.sub.content", "settings.sources", "sp.sub.player"];
/** An option that only shows with Advanced on (its page or sub-tab). Extra
 *  rows are always found: picking one opens its page's "More options" fold. */
const advOpt = (p: SettingsPage, s: number, _key: string) =>
  pageAdvanced(p) || ADVANCED_SUBTABS.has((p === "playback" ? PLAYBACK_TABS[s] : subtabs(p)[s]) ?? "");

export type Found = { page: SettingsPage; sub: number; label: string; key: string };

const hit = (q: string, text: string) => fuzzyMatchText(text, q);

/** Single options matching `q` (already trimmed + lower case). */
export function findOptions(q: string, limit = 14): Found[] {
  if (!q) return [];
  const signedIn = app.account != null;
  const mobile = isMobile();
  return OPTIONS
    .filter(([p]) => p !== "account" || signedIn)
    .filter(([p, s, key]) => (adv.on ? key !== "sp.playback.mode" : !advOpt(p, s, key)))
    .filter(([p]) => pageShown(p))
    // Web player: only its own pages, supported Playback sub-tabs, and browser-supported options.
    .filter(([p, s, key]) => !onWeb() || (!WEB_HIDDEN_KEYS.has(key) && (p !== "playback" || s === 1 || s === 2 || (!mobile && s === 3))))
    .filter(([, , key]) => !onWeb() || signedIn || key !== "sp.mcp")
    .filter(([, , key]) => onWeb() || key !== "sp.transfer.reset")
    .filter(([, , key]) => !mobile || !MOBILE_HIDDEN_KEYS.has(key))
    .filter(([, , key]) => key !== "sp.other_apps" || app.platform === "android")
    .filter(([, , key, words]) => hit(q, t(key)) || hit(q, words))
    .slice(0, limit)
    .map(([p, s, key]) => ({ page: p, sub: onWeb() ? (p === "playback" ? s - 1 : p === "integrations" ? 0 : s) : s, label: t(key), key }));
}

/** Options the search would find with Advanced on but hides now. */
export function hiddenHits(q: string): number {
  if (!q || adv.on) return 0;
  return OPTIONS.filter(([p, s, key, words]) => advOpt(p, s, key) && (hit(q, t(key)) || hit(q, words))).length;
}

// Things Glyph has no setting for, but plugins / themes can change.
const PLUGIN_WORDS = [
  "app icon", "appicon", "app-icon", "logo", "sidebar", "side bar", "seitenleiste",
  "layout", "css", "wallpaper", "widget", "widgets", "button", "buttons", "knopf", "knöpfe",
  "menu", "menü", "titlebar", "titelleiste", "mods", "custom", "skin",
];

/** True when `q` asks for something only plugins can change. */
export function pluginHint(q: string): boolean {
  if (q.length < 3 || !pageShown("plugins")) return false;
  return PLUGIN_WORDS.some((w) => w.startsWith(q) || q.includes(w));
}

/** "Page › Sub-tab" for a found option. */
export function crumb(page: SettingsPage, sub: number): string {
  const k = subtabs(page)[sub], name = pageInfo(page).name;
  return k ? `${name} › ${t(k)}` : name;
}

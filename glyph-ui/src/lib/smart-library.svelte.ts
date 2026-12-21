import { t } from "./i18n.svelte";
import { backend } from "./api/backend";
import { trackKey, splitArtists, rating, type Track } from "./api/types";
import { app } from "./state.svelte";
import { isUnavailable } from "./unavailable.svelte";
import { netDown } from "./net.svelte";
import type { StatsSummary } from "./pages/stats/types";
import { soundProfile } from "./audio-intelligence.svelte";

export interface Rule {
  id: string;
  name: string;
  cover?: string;
  /** Stable library entry used for normal account sync and profile visibility. */
  playlistId?: string;
  artist: string;
  liked: boolean;
  downloaded: boolean;
  clean: boolean;
  excludeRecent: boolean;
  energy: "any" | "low" | "high";
}

export const smart = $state({ rules: [] as Rule[], downloads: false, draft: null as Rule | null });

export function openRule(rule: Rule) {
  app.openSection({ smartRule: rule.id, title: rule.name, subtitle: t("smart.playlist"), icon: "sparkles", tracks: [] });
}

export function editRule(rule?: Rule) {
  smart.draft = rule ? { ...rule } : {
    id: "", name: "", artist: "", liked: false, downloaded: false, clean: false, excludeRecent: false, energy: "any",
  };
}

let prefix = "";
export function loadSmart(scope: string) {
  prefix = "glyph.smart.v1." + scope;
  smart.draft = null;
  smart.rules = [];
  smart.downloads = false;
  try {
    const data = JSON.parse(localStorage.getItem(prefix + ".lists") ?? "[]") as Rule[];
    smart.rules = data.filter((r) => typeof r?.id === "string" && typeof r.name === "string" && typeof r.artist === "string");
    smart.downloads = localStorage.getItem(prefix + ".enabled") === "yes";
  } catch { /* local storage unavailable */ }
}

export function saveRules(rules: Rule[]) {
  localStorage.setItem(prefix + ".lists", JSON.stringify(rules));
  smart.rules = rules;
}
export function enableDownloads(on: boolean) {
  localStorage.setItem(prefix + ".enabled", on ? "yes" : "no");
  smart.downloads = on;
}

export function eligible() {
  const hidden = new Set((app.library.hidden_artists ?? []).map((s) => s.toLowerCase()));
  const until = app.library.snoozed_tracks;
  const now = Date.now() / 1000;
  return (tr: Track) => !app.isDislikedTrack(tr) && !isUnavailable(tr)
    && app.allowed(tr)
    && !((until?.[trackKey(tr)] ?? 0) > now)
    && !splitArtists(tr.artist).some((artist) => hidden.has(artist.toLowerCase()));
}

const smartPlaylistIds = $derived(new Set(smart.rules.flatMap((r) => r.playlistId ? [r.playlistId] : [])));

export const isSmartPlaylist = (id: string) => smartPlaylistIds.has(id);

export function libraryPool() {
  const all = new Map<string, Track>();
  const add = (track: Track) => {
    const key = trackKey(track);
    if (!all.has(key)) all.set(key, track);
  };
  app.library.liked.forEach(add);
  app.library.downloads.forEach(add);
  // Generated results must never keep each other in the source library.
  for (const p of app.library.playlists) if (!smartPlaylistIds.has(p.id)) p.tracks.forEach(add);
  for (const r of app.library.recent) if (r.kind === "song") add(r.track);
  return [...all.values()];
}

export function ruleTracks(rule: Rule, pool = libraryPool()) {
  const allowed = eligible();
  const recent = new Set(rule.excludeRecent ? app.library.recent.flatMap((r) => r.kind === "song" ? [trackKey(r.track)] : []) : []);
  const artist = rule.artist.trim().toLowerCase();
  return pool.filter((tr) => {
    if (artist && !tr.artist.toLowerCase().includes(artist)) return false;
    if (rule.liked && !app.isLiked(tr)) return false;
    if (rule.downloaded && !app.isDownloadedKey(trackKey(tr))) return false;
    if (rule.clean && rating(tr) !== "clean") return false;
    if (rule.energy !== "any") {
      const energy = soundProfile(tr)?.vector[16];
      if (energy == null || (energy >= 0.55) !== (rule.energy === "high")) return false;
    }
    return !recent.has(trackKey(tr)) && allowed(tr);
  });
}

// Recompute on this device. The regular playlist sync carries only the resulting songs.
export function watchSmartPlaylists() {
  if (!app.account || app.account.merge_pending || !smartPlaylistIds.size) return;
  const pool = libraryPool();
  const updates = smart.rules.flatMap((rule) => {
    const id = rule.playlistId;
    const p = id && app.playlist(id);
    if (!id || !p || p.collab) return [];
    const tracks = ruleTracks(rule, pool);
    if (p.tracks.length === tracks.length && p.tracks.every((tr, i) =>
      tr.id === tracks[i].id && tr.source === tracks[i].source)) return [];
    return [{ id, tracks }];
  });
  if (!updates.length) return;
  const timer = setTimeout(() => {
    for (const update of updates) {
      backend().call("playlist_set_smart_tracks", update).catch((e) => app.toastProblem(String(e)));
    }
  }, 500);
  return () => clearTimeout(timer);
}

// Never reclaim user files. Only replenish vacant slots, remembering removals
// so a manually deleted download isn't immediately re-added.
export function watchDownloads() {
  if (!app.canDownload || !smart.downloads || backend().kind !== "tauri" || !app.config.stats.enabled ||
      app.config.storage.data_saver || netDown()) return;
  const key = prefix + ".slots";
  let stopped = false;
  let busy = false;
  async function fill() {
    if (busy || stopped || netDown() || Object.keys(app.downloading).length) return;
    busy = true;
    try {
      const now = Date.now();
      const last = Number(localStorage.getItem(key + ".last")) || 0;
      if (now - last < 6 * 3600000) return;
      const stats = await backend().call<StatsSummary>("stats_summary", { range: "month" });
      if (stopped || netDown() || !stats?.top_tracks?.length) return;
      const slots = new Map<string, number>(JSON.parse(localStorage.getItem(key) ?? "[]"));
      let left = 10;
      for (const [id, at] of slots) {
        if (app.isDownloadedKey(id) || id in app.downloading) left--;
        else if (now - at > 30 * 86400000) slots.delete(id);
      }
      const allowed = eligible();
      const batch: Track[] = [];
      for (const { track, plays } of stats.top_tracks) {
        if (left <= 0) break;
        const id = trackKey(track);
        if (plays < 3 || !allowed(track) || slots.has(id) || app.isDownloadedKey(id)
          || id in app.downloading || /^(local|import):/.test(track.id)) continue;
        slots.set(id, now);
        batch.push(track);
        left--;
      }
      if (!batch.length) return;
      localStorage.setItem(key, JSON.stringify([...slots]));
      localStorage.setItem(key + ".last", String(now));
      await app.download(batch);
    } catch (e) {
      if (!stopped) app.toastProblem(String(e));
    } finally { busy = false; }
  }
  const first = setTimeout(fill, 3500);
  const timer = setInterval(fill, 30 * 60000);
  return () => { stopped = true; clearTimeout(first); clearInterval(timer); };
}

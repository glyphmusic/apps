// Taste Profile on the account (glyph_core::sync TASTE_*), and the Taste file
// export / import. The web keeps fewer signals than the apps: it syncs the
// values both share and only reads the apps' play / skip counters.
import type { Config } from "./types";
import type { LocalTasteStore } from "./web-taste";

export type { LocalTasteStore };

/** `taste` items the web keeps (the apps have a few more, e.g. `session_pairs`). */
export const TASTE_SYNC_KEYS = [
  "onboarding_artists", "onboarding_tracks", "onboarding_genres", "onboarding_done",
  "disliked_tracks", "tag_feedback", "version_feedback",
];

export function isServerTaste(cfg: Config): boolean {
  return cfg.taste?.enabled !== false && cfg.taste?.server_collab !== false;
}

const filled = (v: unknown) => (Array.isArray(v) ? v.length > 0 : v && typeof v === "object" ? Object.keys(v).length > 0 : !!v);

/** `[key, value]` of the `taste` items this store holds. */
export function tasteSyncItems(t: LocalTasteStore): [string, unknown][] {
  const out: [string, unknown][] = [];
  for (const k of TASTE_SYNC_KEYS) {
    const v = (t as any)[k];
    if (filled(v)) out.push([k, v]);
  }
  return out;
}

const n = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : 0);
const keepMax = (m: Record<string, number>, k: string, v: number) => { if (v > (m[k] ?? 0)) m[k] = v; };

/** Applies one remote taste item; true when the store changed. */
export function applyTasteItem(t: LocalTasteStore, kind: string, key: string, value: any): boolean {
  if (kind === "taste") {
    if (!TASTE_SYNC_KEYS.includes(key)) return false;
    const empty: Record<string, unknown> = {
      onboarding_artists: [], onboarding_tracks: [], onboarding_genres: [], onboarding_done: false,
      disliked_tracks: {}, tag_feedback: {}, version_feedback: {},
    };
    const ok = value != null && (Array.isArray(empty[key]) ? Array.isArray(value) : typeof value === typeof empty[key]);
    (t as any)[key] = ok ? value : empty[key];
    return true;
  }
  // Signals from the apps: counters only grow here (the web never deletes them).
  if (value == null || typeof value !== "object") return false;
  if (kind === "taste_artist") {
    keepMax(t.artist_plays, key, n(value.plays));
    keepMax(t.artist_skips, key, n(value.instant_skips) + n(value.early_skips));
    t.artist_replays ??= {};
    keepMax(t.artist_replays, key, n(value.replays));
    return true;
  }
  if (kind === "taste_version") {
    keepMax(t.version_plays, key, n(value.plays));
    keepMax(t.version_skips, key, n(value.skips));
    return true;
  }
  return false;
}

/** The Taste Profile as a file (same form as the apps' `glyph-taste.json`). */
export function exportTaste(t: LocalTasteStore): { name: string; text: string } {
  const items: { kind: string; key: string; value: unknown }[] = tasteSyncItems(t).map(([key, value]) => ({ kind: "taste", key, value }));
  for (const [k, plays] of Object.entries(t.artist_plays)) {
    items.push({ kind: "taste_artist", key: k, value: { display: k, plays, replays: t.artist_replays?.[k] ?? 0, early_skips: t.artist_skips[k] ?? 0 } });
  }
  for (const [k, plays] of Object.entries(t.version_plays)) {
    items.push({ kind: "taste_version", key: k, value: { plays, skips: t.version_skips[k] ?? 0 } });
  }
  return { name: "glyph-taste.json", text: JSON.stringify({ glyph_taste: 1, items }, null, 2) };
}

/** Merges a Taste file (or a whole account export) into `t`; how many entries were taken. */
export function importTaste(t: LocalTasteStore, text: string): number {
  let file: any;
  try { file = JSON.parse(text); } catch { return 0; }
  if (!Array.isArray(file?.items)) return 0;
  let count = 0;
  for (const i of file.items) {
    if (!i || typeof i.kind !== "string" || typeof i.key !== "string" || i.deleted || i.value == null) continue;
    let value = i.value;
    if (i.kind === "taste") {
      // Keep both sides: lists and maps are joined.
      const here = (t as any)[i.key];
      if (Array.isArray(here) && Array.isArray(value)) value = [...here, ...value.filter((v: unknown) => !here.some((h: unknown) => JSON.stringify(h) === JSON.stringify(v)))];
      else if (here && typeof here === "object" && value && typeof value === "object" && !Array.isArray(value)) value = { ...here, ...value };
      else if (here === true) value = true;
    }
    if (applyTasteItem(t, i.kind, i.key, value)) count++;
  }
  return count;
}

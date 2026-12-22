// Local caches, persisted UI sizing and snapshot retry helpers used by App state.
import type { Backend } from "../api/backend";
import { todayDateKey, weekKey } from "../api/web-taste";
import { primaryArtist, rating as trackRating, trackKey, type HomeFeeds, type Library, type Rating, type Snapshot, type Track } from "../api/types";

export function pruneTrackedKeys(
  asked: { size: number; keys(): IterableIterator<string>; delete(key: string): boolean },
  dict: Record<string, unknown>,
  limit: number,
  extraDicts: Record<string, unknown>[] = [],
  protect?: ReadonlySet<string>,
) {
  if (asked.size <= limit) return;
  for (const key of [...asked.keys()]) {
    if (asked.size <= limit) break;
    if (protect?.has(key)) continue;
    asked.delete(key);
    delete dict[key];
    for (const extra of extraDicts) delete extra[key];
  }
}

export function loadWidth(key: string, def: number, min: number, max: number): number {
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(key) : null;
    const n = raw == null ? NaN : Number(raw);
    return Number.isFinite(n) ? Math.round(Math.max(min, Math.min(max, n))) : def;
  } catch {
    return def;
  }
}

export function saveWidth(key: string, w: number) {
  try {
    if (typeof localStorage !== "undefined") localStorage.setItem(key, String(w));
  } catch { /* ignore */ }
}

export async function fetchInitialSnapshot(api: Backend): Promise<Snapshot> {
  if (api.kind !== "tauri") return api.snapshot();
  return new Promise<Snapshot>((resolve, reject) => {
    let settled = false;
    let activeMs = 0;
    let retried = false;
    let inFlight = 0;
    let lastTick = performance.now();
    const finish = (fn: () => void) => {
      if (settled) return;
      settled = true;
      clearInterval(timer);
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", syncClock);
      }
      fn();
    };
    const launch = () => {
      inFlight++;
      api.snapshot().then(
        (snap) => {
          inFlight--;
          finish(() => resolve(snap));
        },
        (err) => {
          inFlight--;
          if (settled) return;
          if (!retried) {
            retried = true;
            launch();
            return;
          }
          if (inFlight === 0) finish(() => reject(err));
        },
      );
    };
    const syncClock = () => {
      const now = performance.now();
      if (typeof document === "undefined" || !document.hidden) {
        activeMs += Math.min(500, Math.max(0, now - lastTick));
      }
      lastTick = now;
      if (activeMs >= 3500 && !retried) {
        retried = true;
        launch();
      }
      if (activeMs >= 10000) {
        finish(() => reject(new Error("Timed out waiting for app snapshot")));
      }
    };
    const timer = setInterval(syncClock, 250);
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", syncClock);
    }
    launch();
  });
}

// ---- artist photos (sidebar, tiles), kept across restarts ----
const PHOTO_CACHE_KEY = "glyph.artist-photos.v2";

export function loadArtistPhotos(): Record<string, string | null> {
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(PHOTO_CACHE_KEY) : null;
    const v = raw ? JSON.parse(raw) : null;
    return v && typeof v === "object" ? (v as Record<string, string | null>) : {};
  } catch {
    return {};
  }
}

let photoTimer: ReturnType<typeof setTimeout> | undefined;
export function saveArtistPhotos(snapshot: Record<string, string | null>) {
  clearTimeout(photoTimer);
  photoTimer = setTimeout(() => {
    try {
      if (typeof localStorage === "undefined") return;
      const entries = Object.entries(snapshot).filter(([, u]) => !!u).slice(-300);
      localStorage.setItem(PHOTO_CACHE_KEY, JSON.stringify(Object.fromEntries(entries)));
    } catch { /* ignore */ }
  }, 1500);
}

// ---- Home feeds cache ----
// Only the last account's Home is kept (`handle` "" = signed out). Another
// account finds a different handle in it and starts with an empty Home.
const HOME_CACHE_KEY = "glyph.home-cache.v2";
/** Without mixes, charts and a handle. */
const OLD_HOME_CACHE_KEY = "glyph.home-cache.v1";
type HomeCache = HomeFeeds & { handle: string; day: string; week: string };

/** `hidden`: artists hidden by now, in lower case (they can be newer than the stored songs). */
export function homeCacheLoad(handle: string, hidden: ReadonlySet<string>): HomeFeeds | null {
  try {
    if (typeof localStorage === "undefined") return null;
    localStorage.removeItem(OLD_HOME_CACHE_KEY);
    const raw = localStorage.getItem(HOME_CACHE_KEY);
    const h = raw ? (JSON.parse(raw) as HomeCache) : null;
    if (!h || h.handle !== handle || !Array.isArray(h.recs) || !Array.isArray(h.trending)) return null;
    const songs = (list: Track[] | undefined) => (list ?? []).filter((x) => !hidden.has(primaryArtist(x.artist).trim().toLowerCase()));
    const day = todayDateKey(), week = weekKey();
    return {
      recs: songs(h.recs),
      trending: songs(h.trending),
      community_liked: songs(h.community_liked),
      community_played: songs(h.community_played),
      community_hot: songs(h.community_hot),
      chart_stats: h.chart_stats ?? null,
      new_releases: h.new_releases ?? [],
      // The mixes of another day keep their id but not their songs: one that
      // was opened from the cache would change under the user.
      mixes: (h.mixes ?? [])
        .filter((m) => (m.kind === "weekly" ? h.week === week : h.day === day))
        .map((m) => ({ ...m, tracks: songs(m.tracks) }))
        .filter((m) => m.tracks.length >= 2),
      loading: false,
    };
  } catch {
    return null;
  }
}

let homeCacheTimer: ReturnType<typeof setTimeout> | undefined;
export function homeCacheSave(snap: HomeFeeds, handle: string) {
  clearTimeout(homeCacheTimer);
  const day = todayDateKey(), week = weekKey();
  homeCacheTimer = setTimeout(() => {
    try {
      if (typeof localStorage === "undefined") return;
      // Named fields only: the people suggestions must never end up in here.
      const cache: HomeCache = {
        handle, day, week,
        recs: snap.recs.slice(0, 60),
        trending: snap.trending.slice(0, 60),
        community_liked: snap.community_liked?.slice(0, 60),
        community_played: snap.community_played?.slice(0, 60),
        community_hot: snap.community_hot?.slice(0, 60),
        chart_stats: snap.chart_stats ?? null,
        new_releases: snap.new_releases.slice(0, 40),
        mixes: snap.mixes,
        loading: false,
      };
      localStorage.setItem(HOME_CACHE_KEY, JSON.stringify(cache));
    } catch { /* ignore */ }
  }, 1000);
}

// ---- album page cache (songs of albums opened before, kept across restarts) ----
const ALBUM_CACHE_KEY = "glyph.album-cache.v1";
const ALBUM_CACHE_MAX = 80;
let albumCache: Map<string, Track[]> | null = null;
const albumCacheKey = (title: string, artist: string) => `${title.trim().toLowerCase()}|${artist.trim().toLowerCase()}`;

function albumCacheMap(): Map<string, Track[]> {
  if (albumCache) return albumCache;
  albumCache = new Map();
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(ALBUM_CACHE_KEY) : null;
    const arr = raw ? (JSON.parse(raw) as [string, Track[]][]) : [];
    for (const [k, v] of arr) if (Array.isArray(v)) albumCache.set(k, v);
  } catch { /* ignore */ }
  return albumCache;
}

export function albumCacheGet(title: string, artist: string): Track[] | null {
  const m = albumCacheMap();
  const k = albumCacheKey(title, artist);
  const v = m.get(k);
  if (!v) return null;
  m.delete(k);
  m.set(k, v);
  return v;
}

let albumCacheTimer: ReturnType<typeof setTimeout> | undefined;
export function albumCachePut(title: string, artist: string, tracks: Track[]) {
  const m = albumCacheMap();
  const k = albumCacheKey(title, artist);
  m.delete(k);
  m.set(k, tracks);
  while (m.size > ALBUM_CACHE_MAX) m.delete(m.keys().next().value as string);
  clearTimeout(albumCacheTimer);
  albumCacheTimer = setTimeout(() => {
    try {
      if (typeof localStorage !== "undefined") localStorage.setItem(ALBUM_CACHE_KEY, JSON.stringify([...m.entries()]));
    } catch { /* full: memory only */ }
  }, 800);
}

export function sameTrackKeys(a: Track[], b: Track[]): boolean {
  return a.length === b.length && a.every((x, i) => trackKey(x) === trackKey(b[i]));
}

// ---- artist verified cache (both true and false), kept across restarts ----
const VERIFIED_CACHE_KEY = "glyph.artist-verified.v1";
const VERIFIED_TTL_MS = 14 * 24 * 3600_000;
const VERIFIED_MAX = 2000;

export function loadArtistVerified(): Record<string, boolean> {
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(VERIFIED_CACHE_KEY) : null;
    const arr = raw ? (JSON.parse(raw) as [string, number, number][]) : [];
    if (!Array.isArray(arr)) return {};
    const now = Date.now();
    const out: Record<string, boolean> = {};
    for (const item of arr) {
      if (!Array.isArray(item) || typeof item[0] !== "string") continue;
      if (typeof item[2] === "number" && now - item[2] >= VERIFIED_TTL_MS) continue;
      out[item[0]] = Boolean(item[1]);
    }
    return out;
  } catch {
    return {};
  }
}

let verifiedSaveTimer: ReturnType<typeof setTimeout> | undefined;
const verifiedSavedAt = new Map<string, number>();

export function saveArtistVerified(snapshot: Record<string, boolean>) {
  const now = Date.now();
  for (const k of Object.keys(snapshot)) {
    if (!verifiedSavedAt.has(k)) verifiedSavedAt.set(k, now);
  }
  clearTimeout(verifiedSaveTimer);
  verifiedSaveTimer = setTimeout(() => {
    try {
      if (typeof localStorage === "undefined") return;
      const entries: [string, number, number][] = [];
      const ts = Date.now();
      for (const [k, v] of Object.entries(snapshot)) {
        if (typeof v !== "boolean") continue;
        const at = verifiedSavedAt.get(k) ?? ts;
        if (ts - at < VERIFIED_TTL_MS) entries.push([k, v ? 1 : 0, at]);
      }
      localStorage.setItem(VERIFIED_CACHE_KEY, JSON.stringify(entries.slice(-VERIFIED_MAX)));
    } catch { /* ignore */ }
  }, 800);
}

// ---- explicit rating cache (explicit / clean / unknown), kept across restarts ----
const RATING_CACHE_KEY = "glyph.track-ratings.v1";
const RATING_KNOWN_TTL_MS = 90 * 24 * 3600_000;
const RATING_UNKNOWN_TTL_MS = 7 * 24 * 3600_000;
const RATING_MAX = 4000;
let ratingCache: Map<string, { r: Rating; at: number }> | null = null;
// Ratings learned from search, home or a different list can apply to
// existing songs as well. Revisit those only after new information arrives.
let refreshLibraryRatings = true;
let ratingSaveTimer: ReturnType<typeof setTimeout> | undefined;

function ratingSongKey(t: Track): string {
  const a = primaryArtist(t.artist).toLowerCase().replace(/[^a-z0-9\p{L}]+/gu, " ").trim();
  const s = t.title.toLowerCase().replace(/[^a-z0-9\p{L}]+/gu, " ").trim();
  return a && s ? `${a}|${s}` : "";
}

function mergeRatingVal(a: Rating, b: Rating): Rating {
  if (a === "explicit" || b === "explicit") return "explicit";
  if (a === "clean" || b === "clean") return "clean";
  return "unknown";
}

function ratingCacheMap(): Map<string, { r: Rating; at: number }> {
  if (ratingCache) return ratingCache;
  ratingCache = new Map();
  try {
    const raw = typeof localStorage !== "undefined" ? localStorage.getItem(RATING_CACHE_KEY) : null;
    const arr = raw ? (JSON.parse(raw) as [string, Rating, number][]) : [];
    const now = Date.now();
    if (Array.isArray(arr)) {
      for (const item of arr) {
        if (!Array.isArray(item) || typeof item[0] !== "string") continue;
        const [k, r, at] = item;
        if (r !== "explicit" && r !== "clean" && r !== "unknown") continue;
        const ttl = r === "unknown" ? RATING_UNKNOWN_TTL_MS : RATING_KNOWN_TTL_MS;
        if (typeof at === "number" && now - at < ttl) ratingCache.set(k, { r, at });
      }
    }
  } catch { /* ignore */ }
  return ratingCache;
}

function scheduleRatingSave(m: Map<string, { r: Rating; at: number }>) {
  clearTimeout(ratingSaveTimer);
  ratingSaveTimer = setTimeout(() => {
    try {
      if (typeof localStorage === "undefined") return;
      const now = Date.now();
      const entries: [string, Rating, number][] = [];
      for (const [k, v] of m) {
        const ttl = v.r === "unknown" ? RATING_UNKNOWN_TTL_MS : RATING_KNOWN_TTL_MS;
        if (now - v.at < ttl) entries.push([k, v.r, v.at]);
      }
      localStorage.setItem(RATING_CACHE_KEY, JSON.stringify(entries.slice(-RATING_MAX)));
    } catch { /* ignore */ }
  }, 1000);
}

/** Applies persisted explicit ratings onto tracks and remembers newly rated tracks locally. */
export function syncTrackRatings(tracks: Track[] | null | undefined): void {
  if (!tracks?.length) return;
  const m = ratingCacheMap();
  const now = Date.now();
  let dirty = false;
  for (const t of tracks) {
    const k = ratingSongKey(t);
    if (!k) continue;
    const cur = trackRating(t);
    const hit = m.get(k);
    const fresh = hit && now - hit.at < (hit.r === "unknown" ? RATING_UNKNOWN_TTL_MS : RATING_KNOWN_TTL_MS) ? hit : null;
    const merged = fresh ? mergeRatingVal(fresh.r, cur) : cur;
    if (merged !== cur || (merged === "explicit" && !t.explicit)) {
      t.explicit_rating = merged;
      t.explicit = merged === "explicit";
    }
    if (merged !== "unknown" || t.explicit_rating === "unknown") {
      if (!fresh || fresh.r !== merged) {
        m.delete(k);
        m.set(k, { r: merged, at: now });
        if (merged !== "unknown") refreshLibraryRatings = true;
        dirty = true;
      }
    }
  }
  while (m.size > RATING_MAX) m.delete(m.keys().next().value as string);
  if (dirty) scheduleRatingSave(m);
}

export function syncLibraryRatings(incoming: Partial<Library>, current?: Library) {
  function sync(parts: Partial<Library>) {
    syncTrackRatings(parts.liked);
    if (parts.recent) syncTrackRatings(parts.recent.flatMap((r) => r.kind === "song" ? [r.track] : []));
    if (parts.playlists) for (const pl of parts.playlists) syncTrackRatings(pl.tracks);
  }
  const pending = refreshLibraryRatings;
  refreshLibraryRatings = false;
  sync(incoming);
  // A later playlist can teach us a rating for a song already visited.
  // Leave one refresh pending for that case. Re-reading unchanged lists
  // must not keep scheduling more passes when the cache is full.
  const learned = refreshLibraryRatings;
  if (current && (pending || learned)) {
    sync({
      liked: incoming.liked ? undefined : current.liked,
      recent: incoming.recent ? undefined : current.recent,
      playlists: incoming.playlists ? undefined : current.playlists,
    });
  }
  refreshLibraryRatings = learned;
}

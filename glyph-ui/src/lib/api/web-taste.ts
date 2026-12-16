// Local Taste Engine & Server Taste payload builder for the Web Player & Demo backend.
// Mirrors glyph-core's server-first Taste Engine (server ON by default, with strict
// local-only opt-out via `config.taste.server_collab = false`).

import type {
  CollabArtistRec,
  DailyMix,
  InferredIntent,
  Library,
  ListeningMode,
  OnboardingCatalogResponse,
  TasteConfig,
  TasteProfile,
  Track,
  VersionInsight,
  WeightedTag,
} from "./types";
import { primaryArtist, trackKey } from "./types";
import { fuzzyWordEq } from "../fuzzy";

export const VERSION_STYLES = [
  "live",
  "acoustic",
  "remix",
  "slowed",
  "sped_up",
  "nightcore",
  "instrumental",
  "karaoke",
  "cover",
  "8d",
  "lofi",
  "demo",
] as const;

const DEFAULT_ODD = new Set(["karaoke", "instrumental", "8d", "nightcore", "sped_up", "slowed", "cover"]);

const BUILTIN_GENRES: Record<string, string[]> = {
  "tame impala": ["Psychedelic", "Indie", "Dream Pop"],
  "arctic monkeys": ["Indie Rock", "Alternative", "Rock"],
  "men i trust": ["Dream Pop", "Indie Pop", "Chillwave"],
  "daft punk": ["French House", "Disco"],
  "fred again..": ["House", "UK Garage"],
  "kaytranada": ["House", "R&B"],
  "kendrick lamar": ["Hip-Hop", "Rap"],
  "tyler, the creator": ["Hip-Hop", "Alternative", "Soul"],
  "travis scott": ["Trap", "Hip-Hop"],
  "frank ocean": ["R&B", "Soul", "Alternative"],
  "sza": ["R&B", "Soul", "Pop"],
  "the weeknd": ["Pop", "R&B", "Synthpop"],
  "billie eilish": ["Pop", "Alternative", "Electropop"],
  "dua lipa": ["Pop", "Disco", "Dance"],
  "radiohead": ["Alternative", "Indie Rock", "Art Pop"],
  "linkin park": ["Rock", "Alternative", "Metal"],
  "metallica": ["Metal", "Rock"],
  "deftones": ["Metal", "Shoegaze", "Alternative"],
  "miles davis": ["Jazz"],
  "nujabes": ["Lo-Fi", "Hip-Hop", "Jazz"],
  "lana del rey": ["Dream Pop", "Indie Pop", "Pop"],
  "bon iver": ["Indie Folk", "Folk & Acoustic"],
  "bad bunny": ["Latin", "Trap"],
  "burna boy": ["Afrobeats", "Pop"],
  "hans zimmer": ["Soundtrack", "Classical"],
  "ludovico einaudi": ["Classical", "Instrumental"],
  "gorillaz": ["Alternative", "Hip-Hop"],
  "flume": ["Future Bass", "Downtempo"],
  "khruangbin": ["Psychedelic", "Funk", "Soul"],
  "crumb": ["Psychedelic", "Indie", "Jazz"],
  "beach house": ["Dream Pop", "Shoegaze", "Indie"],
  "slowdive": ["Shoegaze", "Dream Pop"],
  "justice": ["French House", "Electro", "Disco"],
  "apache 207": ["Deutschrap", "Pop"],
  "kraftklub": ["Indie Rock", "Rock"],
  "annenmaykantereit": ["Indie", "Pop", "Rock"],
  "paul kalkbrenner": ["Melodic Techno"],
  "mgmt": ["Psychedelic", "Indie Pop", "Synthpop"],
  "mac demarco": ["Indie", "Dream Pop", "Lo-Fi"],
  "unknown mortal orchestra": ["Psychedelic", "Indie", "Funk"],
  "blood orange": ["R&B", "Indie Pop", "Soul"],
  "disclosure": ["House", "UK Garage"],
  "bicep": ["House", "Breakbeat", "Techno"],
  "four tet": ["IDM", "House"],
  "aphex twin": ["IDM", "Ambient"],
  "bonobo": ["Downtempo", "Trip-Hop"],
  "massive attack": ["Trip-Hop", "Downtempo"],
  "charlotte de witte": ["Acid Techno"],
  "amelie lens": ["Techno"],
  "peggy gou": ["House", "Techno"],
  "kavinsky": ["Synthwave"],
  "m83": ["Synthpop", "Dream Pop"],
  "blackpink": ["K-Pop", "Pop"],
  "bjork": ["Art Pop", "Alternative"],
  "fka twigs": ["Art Pop", "R&B"],
  "pashanim": ["Deutschrap", "Hip-Hop"],
  "cro": ["Deutschrap", "Pop"],
  "kiz": ["Deutschrap", "Hip-Hop"],
  "alligatoah": ["Deutschrap", "Hip-Hop", "Pop"],
  "casper": ["Deutschrap", "Indie Rock", "Alternative"],
  "skrillex": ["Dubstep", "Electro House"],
  "deadmau5": ["Progressive House", "Electro House"],
  "avicii": ["Progressive House", "Dance Pop"],
  "martin garrix": ["Big Room", "Progressive House"],
  "kygo": ["Tropical House", "Dance Pop"],
  "fisher": ["Tech House"],
  "dom dolla": ["Tech House"],
  "black coffee": ["Afro House"],
  "boris brejcha": ["Minimal Techno"],
  "anyma": ["Melodic Techno"],
  "armin van buuren": ["Trance"],
  "sub focus": ["Drum & Bass"],
  "pendulum": ["Drum & Bass", "Rock"],
  "netsky": ["Liquid DnB"],
  "noisia": ["Neurofunk", "Dubstep"],
  "prodigy": ["Breakbeat", "Rock"],
  "illenium": ["Melodic Dubstep", "Future Bass"],
  "kordhell": ["Drift Phonk"],
  "interworld": ["Drift Phonk"],
  "headhunterz": ["Hardstyle"],
};

export function lookupBuiltinGenres(k: string): string[] {
  const clean = k.trim().toLowerCase();
  return (
    BUILTIN_GENRES[clean] ??
    BUILTIN_GENRES[clean.replace(/\.+$/, "")] ??
    BUILTIN_GENRES[`${clean}..`] ??
    BUILTIN_GENRES[clean.replace(/^the\s+/, "")] ??
    BUILTIN_GENRES[`the ${clean}`] ??
    (clean === "tyler" || clean === "tyler the creator" ? BUILTIN_GENRES["tyler, the creator"] : undefined) ??
    []
  );
}

// Mirror glyph_protocol::taste. Only the most specific tag in each branch
// gets a share of an artist, while broader mixes can still find the artist.
const GENRE_FAMILIES: Record<string, string[]> = {
  "House": ["Deep House", "Tech House", "Afro House", "Melodic House", "Progressive House", "French House",
    "Tropical House", "Future House", "Bass House", "Electro House", "Big Room"],
  "Techno": ["Hard Techno", "Melodic Techno", "Acid Techno", "Minimal Techno", "Industrial Techno", "Hypertechno"],
  "Trance": ["Psytrance", "Progressive Trance"],
  "Drum & Bass": ["Liquid DnB", "Neurofunk", "Jungle"],
  "Dubstep": ["Melodic Dubstep"],
  "Dance": ["Eurodance", "Dance Pop", "EDM"],
  "Electronic": ["IDM", "Breakcore", "Downtempo", "Trip-Hop", "Ambient", "Synthwave", "Chillwave", "Vaporwave",
    "Electropop", "Synthpop", "Hyperpop", "Phonk", "Dance"],
  "Phonk": ["Drift Phonk", "Brazilian Phonk"],
  "Funk": ["Brazilian Funk"],
  "Rap": ["Deutschrap", "Melodic Rap"],
  "Latin": ["Reggaeton"],
  "Afrobeats": ["Amapiano"],
  "Punk": ["Pop Punk"],
  "Metal": ["Nu Metal", "Death Metal", "Black Metal", "Thrash Metal", "Progressive Metal", "Metalcore"],
  "Metalcore": ["Deathcore"],
  "Rock": ["Hard Rock", "Progressive Rock", "Classic Rock"],
  "EDM": ["Electro", "Future Bass", "Breakbeat", "Gabber", "Happy Hardcore", "Frenchcore", "Hardstyle", "House",
    "Techno", "Trance", "Drum & Bass", "Dubstep", "UK Garage"],
};
const parentGenre = new Map(Object.entries(GENRE_FAMILIES).flatMap(([parent, children]) =>
  children.map((g) => [g, parent] as const)));

function ancestors(genre: string): string[] {
  const parents: string[] = [];
  for (let p = parentGenre.get(genre); p; p = parentGenre.get(p)) parents.push(p);
  return parents;
}

function specificGenres(genres: string[]): string[] {
  const redundant = new Set(genres.flatMap(ancestors));
  return genres.filter((g) => !redundant.has(g));
}

export function artistGenres(key: string, cached: string[] = [], tags: string[] = []): string[] {
  const known = lookupBuiltinGenres(key);
  if (!cached.length && !tags.length) return known;
  const raw = tags.map((tag) => {
    const name = tag.trim().toLowerCase();
    return genreRules.get(name) ?? genreRules.get(name.replace(/[-/]/g, " "));
  }).filter((g): g is string => !!g);
  let genres = specificGenres([...new Set([...raw, ...cached])]);
  if (known.length && genres.every((g) => g === "Electronic" || g === "Dance" || g === "EDM")) return known;
  const parent = parentGenre.get(known[0]);
  if (parent && genres.includes(parent)) genres = specificGenres([known[0], ...genres]);
  return genres.slice(0, 6);
}

export const GENRE_MOODS: Record<string, string[]> = {
  "Dream Pop": ["Dreamy", "Atmospheric"],
  "Shoegaze": ["Dreamy", "Atmospheric"],
  "Psychedelic": ["Dreamy", "Groovy"],
  "Electronic": ["Energetic", "Atmospheric"],
  "House": ["Groovy", "Energetic"],
  "Techno": ["Energetic", "Dark"],
  "UK Garage": ["Groovy", "Late Night"],
  "Indie": ["Chill", "Nostalgic"],
  "Indie Rock": ["Nostalgic", "Energetic"],
  "Indie Pop": ["Dreamy", "Upbeat"],
  "Alternative": ["Melancholic", "Energetic"],
  "Hip-Hop": ["Groovy", "Energetic"],
  "Rap": ["Energetic", "Intense"],
  "Trap": ["Dark", "Energetic"],
  "R&B": ["Warm", "Late Night"],
  "Soul": ["Warm", "Groovy"],
  "Pop": ["Upbeat"],
  "Rock": ["Energetic"],
  "Metal": ["Intense", "Dark"],
  "Jazz": ["Chill", "Warm"],
  "Lo-Fi": ["Chill", "Focus"],
  "Classical": ["Focus", "Atmospheric"],
  "Soundtrack": ["Atmospheric", "Focus"],
  "Folk & Acoustic": ["Warm", "Chill"],
  "Latin": ["Upbeat", "Groovy"],
  "Afrobeats": ["Groovy", "Upbeat"],
  "Synthwave": ["Late Night", "Nostalgic"],
  "Chillwave": ["Chill", "Dreamy"],
  "Vaporwave": ["Nostalgic", "Dreamy"],
  "Ambient": ["Atmospheric", "Focus"],
  "Downtempo": ["Chill", "Late Night"],
  "Trip-Hop": ["Dark", "Late Night"],
  "Hardstyle": ["Intense", "Energetic"],
  "Breakcore": ["Intense", "Energetic"],
  "IDM": ["Atmospheric", "Focus"],
  "Deep House": ["Groovy", "Chill"],
  "Melodic Techno": ["Atmospheric", "Energetic"],
  "Hard Techno": ["Intense", "Energetic"],
  "Liquid DnB": ["Atmospheric", "Groovy"],
  "Future Bass": ["Upbeat", "Atmospheric"],
  "Gabber": ["Intense", "Energetic"],
  "Frenchcore": ["Intense", "Energetic"],
  "Happy Hardcore": ["Energetic", "Upbeat"],
  "Synthpop": ["Upbeat", "Nostalgic"],
  "Electropop": ["Upbeat", "Energetic"],
  "Hyperpop": ["Energetic", "Intense"],
  "Trance": ["Energetic", "Atmospheric"],
  "Drum & Bass": ["Energetic", "Intense"],
  "Dubstep": ["Intense", "Dark"],
  "Drill": ["Dark", "Intense"],
  "Phonk": ["Dark", "Energetic"],
  "Funk": ["Groovy", "Upbeat"],
  "Disco": ["Groovy", "Upbeat"],
  "Punk": ["Intense", "Energetic"],
  "Metalcore": ["Intense"],
  "Dance": ["Energetic", "Upbeat"],
};
for (const genre of parentGenre.keys()) {
  GENRE_MOODS[genre] ??= ancestors(genre).map((p) => GENRE_MOODS[p]).find(Boolean) ?? [];
}

export interface WebSessionEvent {
  title: string;
  artist: string;
  album?: string | null;
  outcome: "played" | "completed" | "replayed" | "queued" | "liked" | "unliked" | "skipped_early" | "skipped_mid";
  context: "unknown" | "explicit" | "library" | "radio" | "search";
  ts_ms: number;
}

export interface ThemeMixEntry {
  date_key: string;
  built_at_s: number;
  mix: DailyMix | null;
}

export interface LocalTasteStore {
  onboarding_artists: string[];
  onboarding_tracks: Track[];
  onboarding_genres: string[];
  onboarding_done: boolean;
  artist_feedback: Record<string, number>;
  disliked_tracks: Record<string, Track>;
  snoozed_tracks?: Record<string, number>;
  rotation?: Record<string, { plays: number[]; skip?: number; until?: number }>;
  tag_feedback: Record<string, number>;
  version_feedback: Record<string, number>;
  artist_plays: Record<string, number>;
  artist_skips: Record<string, number>;
  artist_replays?: Record<string, number>;
  time_buckets: [number, number, number, number];
  version_plays: Record<string, number>;
  version_skips: Record<string, number>;
  artist_tags: Record<string, { genres: string[]; moods: string[]; eras?: string[]; similar: string[] }>;
  collab_recs: CollabArtistRec[];
  collab_contributors: number;
  collab_model_ready: boolean;
  session_events?: WebSessionEvent[];
  session_pairs?: [string, string][];
  last_server_intent?: InferredIntent | null;
  server_mixes?: DailyMix[];
  theme_mixes?: Record<string, ThemeMixEntry>;
  /** Home mixes kept for their day (Daily Mixes) and week (Weekly Mix). */
  saved_mixes?: SavedMixes;
}

export interface SavedMixes {
  day: string;
  week: string;
  daily: DailyMix[];
  weekly: DailyMix | null;
}

export function emptyTasteStore(): LocalTasteStore {
  return {
    onboarding_artists: [],
    onboarding_tracks: [],
    onboarding_genres: [],
    onboarding_done: false,
    artist_feedback: {},
    disliked_tracks: {},
    tag_feedback: {},
    version_feedback: {},
    artist_plays: {},
    artist_skips: {},
    artist_replays: {},
    time_buckets: [0, 0, 0, 0],
    version_plays: {},
    version_skips: {},
    artist_tags: {},
    collab_recs: [],
    collab_contributors: 0,
    collab_model_ready: false,
    session_events: [],
    session_pairs: [],
    last_server_intent: null,
    server_mixes: [],
  };
}

const ROTATION_WINDOW = 3 * 86_400;
const unixNow = () => Math.floor(Date.now() / 1000);

export function activeBreaks(store: LocalTasteStore, now = unixNow()): Record<string, number> {
  const active: Record<string, number> = {};
  for (const [k, item] of Object.entries(store.rotation ?? {})) {
    if (item.until && item.until > now) active[k] = item.until;
  }
  for (const [k, until] of Object.entries(store.snoozed_tracks ?? {})) {
    if (until > now) active[k] = until;
  }
  return active;
}

export function excludedKeys(store: LocalTasteStore): Set<string> {
  return new Set([...Object.keys(store.disliked_tracks), ...Object.keys(activeBreaks(store))]);
}

export function snoozeTrack(store: LocalTasteStore, track: Track, days: number) {
  const now = unixNow();
  const k = trackKey(track);
  const snoozes = store.snoozed_tracks ??= {};
  for (const key of Object.keys(snoozes)) if (snoozes[key] <= now) delete snoozes[key];
  if (days > 0) snoozes[k] = now + Math.min(days, 30) * 86_400;
  else {
    delete snoozes[k];
    const entry = store.rotation?.[k];
    if (entry) {
      delete entry.until;
      delete entry.skip;
    }
  }
}

/** Drift also observes instant skips that never reach the playback counters. */
export function isTemporarySkip(store: LocalTasteStore, tr: Track, now = unixNow()): boolean {
  const k = trackKey(tr);
  const entry = store.rotation?.[k];
  return (store.snoozed_tracks?.[k] ?? 0) > now || (entry?.until ?? 0) > now
    || (entry?.plays.filter(at => now - at <= ROTATION_WINDOW).length ?? 0) >= 5;
}

/** Protect long-term affinity after heavy rotation. Two skips pause suggestions for three days. */
export function recordFatigue(store: LocalTasteStore, tr: Track, played: boolean, now = unixNow()): boolean {
  const k = trackKey(tr);
  const rotation = store.rotation ??= {};
  if (played && !rotation[k] && Object.keys(rotation).length >= 600) {
    const oldest = Object.keys(rotation).sort((a, b) => (rotation[a].plays[0] ?? 0) - (rotation[b].plays[0] ?? 0))[0];
    delete rotation[oldest];
  }
  if (played && !rotation[k]) rotation[k] = { plays: [] };
  const entry = rotation[k];
  if (!entry) return (store.snoozed_tracks?.[k] ?? 0) > now;
  entry.plays = entry.plays.filter(at => now - at <= ROTATION_WINDOW);
  if (played) {
    entry.plays = [now, ...entry.plays].slice(0, 5);
    delete entry.skip;
    delete entry.until;
    return false;
  }
  if (entry.plays.length < 5) return (entry.until ?? 0) > now || (store.snoozed_tracks?.[k] ?? 0) > now;
  const burst = store.session_events?.slice(0, 2).filter(e => e.outcome === "skipped_early" && now * 1000 - e.ts_ms <= 12_000).length === 2;
  if (!burst) {
    if (entry.skip != null && now - entry.skip <= 86_400) entry.until = now + ROTATION_WINDOW;
    entry.skip = now;
  }
  return true;
}

export function recordWebSessionEvent(store: LocalTasteStore, ev: Omit<WebSessionEvent, "ts_ms">) {
  const now = Date.now();
  const list = (store.session_events ??= []);
  const artistDisp = primaryArtist(ev.artist).trim();
  const artistNorm = artistDisp.toLowerCase();
  if ((ev.outcome === "completed" || ev.outcome === "played" || ev.outcome === "replayed") && artistNorm) {
    const prev = list.find(
      (x) => (x.outcome === "completed" || x.outcome === "played" || x.outcome === "replayed") && now - x.ts_ms <= 30 * 60_000,
    );
    if (prev) {
      const prevNorm = primaryArtist(prev.artist).trim().toLowerCase();
      if (prevNorm && prevNorm !== artistNorm) {
        const pairs = (store.session_pairs ??= []);
        const filtered = pairs.filter(([a, b]) => !(a.toLowerCase() === prevNorm && b.toLowerCase() === artistNorm));
        filtered.unshift([primaryArtist(prev.artist).trim(), artistDisp]);
        store.session_pairs = filtered.slice(0, 16);
      }
    }
  }
  list.unshift({ ...ev, artist: artistDisp || ev.artist, ts_ms: now });
  if (list.length > 24) list.length = 24;
}

export function timeBucketOf(hour = new Date().getHours()): "morning" | "afternoon" | "evening" | "night" {
  const h = ((hour % 24) + 24) % 24;
  if (h >= 5 && h < 11) return "morning";
  if (h >= 11 && h < 17) return "afternoon";
  if (h >= 17 && h < 22) return "evening";
  return "night";
}

export function detectVersions(title: string): string[] {
  const clean = ` ${title.toLowerCase().replace(/[^a-z0-9]+/g, " ")} `;
  const out: string[] = [];
  const has = (p: string) => clean.includes(` ${p} `);
  if (has("karaoke")) out.push("karaoke");
  if (has("instrumental")) out.push("instrumental");
  if (has("8d")) out.push("8d");
  if (has("nightcore")) out.push("nightcore");
  if (has("sped up") || has("speed up")) out.push("sped_up");
  if (has("slowed")) out.push("slowed");
  if (has("cover") || has("tribute") || has("remake")) out.push("cover");
  if (has("remix") || has("club mix") || has("extended mix")) out.push("remix");
  if (has("acoustic") || has("unplugged")) out.push("acoustic");
  if (has("live") || has("live at") || has("live from")) out.push("live");
  if (has("lofi") || has("lo fi")) out.push("lofi");
  if (has("demo")) out.push("demo");
  return out;
}

export function fallbackOnboardingCatalog(tracks: Track[] = []): OnboardingCatalogResponse {
  const entries = Object.entries(BUILTIN_GENRES).slice(0, 28);
  const genres: string[] = [];
  const artists = entries.map(([norm, gs]) => {
    const genre = gs[0] ?? "Pop";
    if (!genres.includes(genre)) genres.push(genre);
    const name = norm
      .split(" ")
      .map((w) => (w === "sza" ? "SZA" : w.charAt(0).toUpperCase() + w.slice(1)))
      .join(" ");
    const sample = tracks.find((t) => primaryArtist(t.artist).toLowerCase() === norm) ?? null;
    return { name, genre, photo: sample?.cover_url ?? null, sample_track: sample };
  });
  return { genres, artists, tracks: tracks.slice(0, 24) };
}

function sublinearPos(v: number): number {
  return v <= 0 ? 0 : Math.pow(Math.log1p(v), 1.15);
}

export function inferWebIntent(
  store: LocalTasteStore,
  topGenres: WeightedTag[],
  moods: WeightedTag[],
  variety: number,
): InferredIntent {
  const now = Date.now();
  const active = (store.session_events ?? []).filter((e) => now - e.ts_ms <= 3 * 3600_000).slice(0, 14);
  let skipStreak = 0;
  for (const e of active) {
    if (e.outcome === "skipped_early" || e.outcome === "skipped_mid") skipStreak++;
    else break;
  }
  const earlyRecent = active.slice(0, 4).filter((e) => e.outcome === "skipped_early" && now - e.ts_ms <= 20 * 60_000).length;
  const replays = active.filter((e) => e.outcome === "replayed" || e.outcome === "liked").length;
  const posEvents = active
    .filter((e) => e.outcome === "completed" || e.outcome === "played" || e.outcome === "replayed")
    .map((e) => ({ a: primaryArtist(e.artist).toLowerCase(), t: e.title.trim().toLowerCase() }));
  const counts = new Map<string, number>();
  const titles = new Map<string, Set<string>>();
  for (const { a, t } of posEvents.slice(0, 5)) {
    counts.set(a, (counts.get(a) ?? 0) + 1);
    const set = titles.get(a) ?? new Set<string>();
    set.add(t);
    titles.set(a, set);
  }
  const isDive = posEvents.length >= 3 && [...counts.entries()].some(([a, c]) => c >= 3 && (titles.get(a)?.size ?? 0) >= 2);
  const vibePivot = skipStreak >= 2 || earlyRecent >= 2;
  const hour = new Date().getHours();

  let mode: ListeningMode = "balanced";
  if (vibePivot) mode = "vibe_reset";
  else if (isDive && earlyRecent === 0) mode = "artist_dive";
  else if (replays >= 2) mode = "comfort";
  else if (active.some((e) => e.context === "radio" || e.context === "search") || variety >= 0.68) mode = "discovery";
  else if (hour >= 22 || hour <= 4) mode = "late_night_wind_down";

  const energy = mode === "late_night_wind_down" ? 0.35 : mode === "vibe_reset" ? 0.55 : hour >= 11 && hour <= 18 ? 0.65 : 0.48;
  const novelty = mode === "discovery" ? 0.78 : mode === "comfort" ? 0.32 : mode === "vibe_reset" ? 0.62 : Math.max(0.25, Math.min(0.8, variety));

  return {
    mode,
    focus_genres: topGenres.slice(0, 3).map((g) => g.name),
    focus_moods: moods.slice(0, 3).map((m) => m.name),
    energy,
    novelty,
    vibe_pivot: vibePivot,
  };
}

export function computeTasteProfile(
  lib: Library,
  store: LocalTasteStore,
  cfg: TasteConfig,
  serverAvailable: boolean,
): TasteProfile {
  const mode: "server" | "local" | "off" = !cfg.enabled
    ? "off"
    : cfg.server_collab && serverAvailable
      ? "server"
      : "local";

  const weights = new Map<string, { name: string; w: number; reasons: Set<string> }>();
  const add = (raw: string, delta: number, reason?: string) => {
    const name = primaryArtist(raw).trim();
    const k = name.toLowerCase();
    if (!k) return;
    const e = weights.get(k) ?? { name, w: 0, reasons: new Set<string>() };
    e.w += delta;
    if (reason) e.reasons.add(reason);
    weights.set(k, e);
  };

  const likedPer = new Map<string, number>();
  for (const t of lib.liked) {
    const k = primaryArtist(t.artist).trim().toLowerCase();
    const c = (likedPer.get(k) ?? 0) + 1;
    likedPer.set(k, c);
    add(t.artist, 3.0 / (1 + (c - 1) * 0.22), "liked");
  }
  for (const f of lib.followed) add(f, 6.0, "followed");
  for (const a of store.onboarding_artists) add(a, 6.5, "onboarding");
  for (const t of store.onboarding_tracks) add(t.artist, 4.0, "onboarding");
  for (const r of lib.recent) {
    if (r.kind === "song") add(r.track.artist, 1.3, "recent");
    else if (r.kind === "artist") add(r.name, 1.5, "recent");
  }
  for (const [a, n] of Object.entries(store.artist_plays)) add(a, Math.log1p(n) * 1.3, n >= 3 ? "frequent" : undefined);
  for (const [a, n] of Object.entries(store.artist_replays ?? {})) add(a, Math.log1p(n) * 2.2, n >= 2 ? "replayed" : undefined);
  // Everyone skips; an artist counts against the listener only when skipped
  // more often than the listener's own usual rate (glyph_core::taste::skip_evidence).
  const allSkips = Object.values(store.artist_skips).reduce((x, y) => x + y, 0);
  const allPlays = Object.values(store.artist_plays).reduce((x, y) => x + y, 0);
  const baseline = Math.min(0.5, Math.max(0.1, (allSkips + 0.25 * 20) / (allSkips + allPlays + 20)));
  for (const [a, n] of Object.entries(store.artist_skips)) {
    if (n <= 0) continue;
    const listens = n + (store.artist_plays[a] ?? 0);
    const rate = (n + baseline * 1.5) / (listens + 1.5);
    const excess = Math.max(0, rate - baseline);
    add(a, -excess * Math.log1p(listens) * 6, excess >= 0.2 && n >= 2 ? "high_skips" : undefined);
  }
  for (const [a, p] of Object.entries(store.artist_feedback)) add(a, p > 0 ? 8 : -12, p > 0 ? "more" : "less");

  const hidden = new Set((lib.hidden_artists ?? []).map((h) => h.trim().toLowerCase()));
  for (const h of hidden) weights.delete(h);

  const pos = [...weights.entries()].filter(([, v]) => v.w > 0).sort((a, b) => b[1].w - a[1].w);
  const maxComp = Math.max(1, pos[0] ? sublinearPos(pos[0][1].w) : 1);

  const genreRaw = new Map<string, number>();
  const moodRaw = new Map<string, number>();
  const eraRaw = new Map<string, number>();
  // Older pickers automatically assigned Electronic to these starter artists.
  const legacyElectronic = store.onboarding_artists.some((a) => /^(daft punk|fred again\.*|flume)$/i.test(a.trim()));
  for (const g of store.onboarding_genres) {
    if (g !== "Electronic" || !legacyElectronic) genreRaw.set(g, (genreRaw.get(g) ?? 0) + 1.25);
  }
  for (const [k, v] of weights) {
    const normAff = v.w >= 0 ? sublinearPos(v.w) / maxComp : Math.max(-1, v.w / 6);
    const meta = store.artist_tags[k];
    const gs = artistGenres(k, meta?.genres);
    const ms = meta?.moods?.length ? meta.moods : gs.flatMap((g) => GENRE_MOODS[g] ?? []);
    const es = meta?.eras ?? [];
    gs.forEach((g, i) => genreRaw.set(g, (genreRaw.get(g) ?? 0) + normAff / (1 + i * 0.35)));
    ms.forEach((m, i) => moodRaw.set(m, (moodRaw.get(m) ?? 0) + normAff / (1 + i * 0.35)));
    es.forEach((e) => eraRaw.set(e, (eraRaw.get(e) ?? 0) + normAff * 0.7));
  }
  for (const [tag, pref] of Object.entries(store.tag_feedback)) {
    const delta = pref > 0 ? 2.5 : -3.5;
    let hit = false;
    for (const [g, cur] of genreRaw) {
      if (g.toLowerCase() === tag) { genreRaw.set(g, cur + delta); hit = true; }
    }
    for (const [m, cur] of moodRaw) {
      if (m.toLowerCase() === tag) { moodRaw.set(m, cur + delta); hit = true; }
    }
    if (!hit) {
      const lbl = tag.split(" ").map((w) => w.charAt(0).toUpperCase() + w.slice(1)).join(" ");
      genreRaw.set(lbl, (genreRaw.get(lbl) ?? 0) + delta);
    }
  }

  const posGenres = [...genreRaw.entries()].filter(([, v]) => v > 0.05).sort((a, b) => b[1] - a[1]).slice(0, 10);
  const maxG = Math.max(1, posGenres[0]?.[1] ?? 1);
  const sumG = Math.max(0.001, posGenres.reduce((s, [, v]) => s + v, 0));
  const top_genres: WeightedTag[] = posGenres.map(([name, v]) => ({
    name,
    score: Math.min(1, v / maxG),
    share_pct: Math.max(1, Math.round((v / sumG) * 100)),
    feedback: store.tag_feedback[name.toLowerCase()] ?? 0,
  }));

  const avoided_genres: WeightedTag[] = [...genreRaw.entries()]
    .filter(([, v]) => v <= -0.2)
    .sort((a, b) => a[1] - b[1])
    .slice(0, 8)
    .map(([name, v]) => ({
      name,
      score: Math.min(1, Math.abs(v) / 3),
      share_pct: Math.min(100, Math.round((Math.abs(v) / 3) * 100)),
      feedback: store.tag_feedback[name.toLowerCase()] ?? 0,
    }));

  const posMoods = [...moodRaw.entries()].filter(([, v]) => v > 0.05).sort((a, b) => b[1] - a[1]).slice(0, 8);
  const maxM = Math.max(1, posMoods[0]?.[1] ?? 1);
  const sumM = Math.max(0.001, posMoods.reduce((s, [, v]) => s + v, 0));
  const moods: WeightedTag[] = posMoods.map(([name, v]) => ({
    name,
    score: Math.min(1, v / maxM),
    share_pct: Math.max(1, Math.round((v / sumM) * 100)),
    feedback: store.tag_feedback[name.toLowerCase()] ?? 0,
  }));

  const posEras = [...eraRaw.entries()].filter(([, v]) => v > 0.08).sort((a, b) => b[1] - a[1]).slice(0, 5);
  const maxE = Math.max(1, posEras[0]?.[1] ?? 1);
  const sumE = Math.max(0.001, posEras.reduce((s, [, v]) => s + v, 0));
  const top_eras: WeightedTag[] = posEras.map(([name, v]) => ({
    name,
    score: Math.min(1, v / maxE),
    share_pct: Math.max(1, Math.round((v / sumE) * 100)),
    feedback: 0,
  }));

  const totalPlays = Object.values(store.artist_plays).reduce((a, b) => a + b, 0) + lib.recent.filter((r) => r.kind === "song").length;
  const totalSkips = Object.values(store.artist_skips).reduce((a, b) => a + b, 0);
  const totalReplays = Object.values(store.artist_replays ?? {}).reduce((a, b) => a + b, 0);
  const outcomes = totalPlays + totalSkips;
  const bSum = store.time_buckets.reduce((a, b) => a + b, 0);
  const time_of_day: [number, number, number, number] = bSum > 0
    ? [
        Math.round((store.time_buckets[0] / bSum) * 100),
        Math.round((store.time_buckets[1] / bSum) * 100),
        Math.round((store.time_buckets[2] / bSum) * 100),
        Math.round((store.time_buckets[3] / bSum) * 100),
      ]
    : [15, 25, 35, 25];
  const peakIdx = time_of_day.indexOf(Math.max(...time_of_day));
  const peak_period = (["morning", "afternoon", "evening", "night"] as const)[peakIdx] ?? timeBucketOf();

  const versions: VersionInsight[] = VERSION_STYLES.map((style) => {
    const fb = store.version_feedback[style] ?? 0;
    const plays = store.version_plays[style] ?? 0;
    const skips = store.version_skips[style] ?? 0;
    const score = fb !== 0 ? (fb > 0 ? 0.85 : -0.95) : plays + skips > 0 ? (plays - skips) / (plays + skips + 2) : DEFAULT_ODD.has(style) ? -0.55 : 0;
    return { style, score, plays, skips, feedback: fb };
  });

  const liked_artists = pos.slice(0, 12).map(([k, v]) => {
    const tagged = store.artist_tags[k]?.genres;
    const gs = artistGenres(k, tagged);
    return {
      name: v.name,
      score: Math.min(1, sublinearPos(v.w) / maxComp),
      reasons: [...v.reasons],
      genres: gs.slice(0, 2),
    };
  });

  const disliked_artists: TasteProfile["disliked_artists"] = [];
  const seenDis = new Set<string>();
  for (const h of lib.hidden_artists ?? []) {
    const k = h.trim().toLowerCase();
    if (k && !seenDis.has(k)) {
      seenDis.add(k);
      disliked_artists.push({ name: h, kind: "hidden", skips: store.artist_skips[k] ?? 0 });
    }
  }
  for (const [a, pref] of Object.entries(store.artist_feedback)) {
    const k = a.trim().toLowerCase();
    if (pref < 0 && k && !seenDis.has(k)) {
      seenDis.add(k);
      disliked_artists.push({ name: a, kind: pref <= -2 ? "blocked" : "less", skips: store.artist_skips[k] ?? 0 });
    }
  }
  for (const [k, skips] of Object.entries(store.artist_skips)) {
    if (skips >= 2 && (store.artist_plays[k] ?? 0) <= skips && !seenDis.has(k)) {
      seenDis.add(k);
      disliked_artists.push({ name: k.split(" ").map((w) => w.charAt(0).toUpperCase() + w.slice(1)).join(" "), kind: "high_skips", skips });
    }
  }

  const signals_count = lib.liked.length + lib.followed.length + store.onboarding_artists.length + store.onboarding_tracks.length + Object.keys(store.disliked_tracks).length + totalPlays + totalSkips + totalReplays;
  const variety = pos.length <= 1 ? 0 : Math.min(1, Math.log(pos.length) / Math.log(12));
  const localIntent = inferWebIntent(store, top_genres, moods, variety);
  const intent = mode === "server" && store.last_server_intent && !(store.session_events?.length)
    ? store.last_server_intent
    : localIntent;

  return {
    mode,
    confidence: Math.min(1, 1 - Math.exp(-signals_count / 18)),
    signals_count,
    onboarding_done: store.onboarding_done,
    top_genres,
    avoided_genres,
    moods,
    top_eras,
    intent,
    habits: {
      time_of_day,
      peak_period,
      completion_rate: outcomes > 0 ? Math.max(0, Math.min(1, totalPlays / outcomes)) : 0,
      early_skip_rate: outcomes > 0 ? Math.max(0, Math.min(1, totalSkips / outcomes)) : 0,
      variety_score: variety,
      total_plays: totalPlays,
      total_skips: totalSkips,
      total_replays: totalReplays,
      versions,
    },
    liked_artists,
    disliked_artists,
    disliked_tracks: Object.values(store.disliked_tracks),
    onboarding_artists: store.onboarding_artists,
    onboarding_tracks: store.onboarding_tracks,
    onboarding_genres: store.onboarding_genres,
    collab_recs: mode === "server" ? store.collab_recs : [],
    collab_contributors: mode === "server" ? store.collab_contributors : 0,
    collab_model_ready: mode === "server" ? store.collab_model_ready : false,
  };
}

/** Builds a compact payload for `POST /v1/taste/recommend` from the Web Player library. */
export function buildServerRecommendPayload(
  lib: Library,
  store: LocalTasteStore,
  cfg: TasteConfig,
  purpose: "home" | "radio" | "discovery",
  seeds: Track[],
  extraExcludeKeys: string[] = [],
  limit = 20,
  hideExplicit = false,
): Record<string, unknown> {
  const prof = computeTasteProfile(lib, store, cfg, true);
  const now = Date.now();
  const d = new Date();
  const dateKey = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  const isWeekend = d.getDay() === 0 || d.getDay() === 6;

  const recentEvents = (store.session_events ?? [])
    .filter((e) => now - e.ts_ms <= 3 * 3600_000)
    .slice(0, 14)
    .map((e) => ({
      title: e.title,
      artist: e.artist,
      album: e.album ?? undefined,
      outcome: e.outcome,
      context: e.context,
      age_mins: Math.min(720, Math.floor((now - e.ts_ms) / 60_000)),
    }));
  let skipStreak = 0;
  for (const e of recentEvents) {
    if (e.outcome === "skipped_early" || e.outcome === "skipped_mid") skipStreak++;
    else break;
  }

  const normSongKey = (t: Track) => `${t.title.toLowerCase().replace(/[^a-z0-9]+/g, " ").trim()}|${primaryArtist(t.artist).toLowerCase().replace(/[^a-z0-9]+/g, " ").trim()}`;
  const excluded = excludedKeys(store);
  const familiar = purpose === "home"
    ? [...lib.liked, ...store.onboarding_tracks].filter(t => !excluded.has(trackKey(t))).slice(0, 28)
    : [];
  const known = [...new Set([
    ...extraExcludeKeys,
    ...lib.liked.slice(0, 50).map(normSongKey),
    ...lib.recent.filter((r) => r.kind === "song").slice(0, 30).map((r) => normSongKey(r.track)),
  ])].slice(0, 100);
  const disliked = Object.values(store.disliked_tracks).map(normSongKey).slice(0, 60);

  const versionScores: Record<string, number> = {};
  for (const v of prof.habits.versions) {
    if (Math.abs(v.score) > 0.05) versionScores[v.style] = v.score;
  }

  return {
    purpose,
    positive_artists: prof.liked_artists.map((a) => ({ artist: a.name, weight: a.score })),
    negative_artists: prof.disliked_artists.map((x) => x.name),
    seed_tracks: seeds.slice(0, 6).map((s, i) => ({
      title: s.title,
      artist: s.artist,
      album: s.album ?? undefined,
      weight: Math.max(0.5, 1.0 - i * 0.1),
      is_session: purpose === "radio" || i < 2,
    })),
    familiar_tracks: familiar,
    known_track_keys: known,
    disliked_track_keys: disliked,
    genre_scores: prof.top_genres.map((g) => ({ tag: g.name, score: g.score })),
    mood_scores: prof.moods.map((m) => ({ tag: m.name, score: m.score })),
    era_scores: (prof.top_eras ?? []).map((e) => ({ tag: e.name, score: e.score })),
    avoided_tags: prof.avoided_genres.map((g) => g.name),
    version_scores: versionScores,
    session_pairs: (store.session_pairs ?? []).slice(0, 12),
    session: {
      recent_events: recentEvents,
      recent_skip_streak: skipStreak,
      hour: d.getHours(),
      is_weekend: isWeekend,
    },
    variety_preference: prof.habits.variety_score,
    date_key: dateKey,
    hide_explicit: hideExplicit,
    limit,
    contribute: true,
  };
}

export function buildLocalDailyMixes(
  lib: Library,
  store: LocalTasteStore,
  candidates: Track[],
  cfg: TasteConfig,
): DailyMix[] {
  if (!cfg.enabled) return [];
  const hidden = new Set((lib.hidden_artists ?? []).map((h) => h.trim().toLowerCase()));
  const disliked = excludedKeys(store);
  const ok = (t: Track) => !hidden.has(primaryArtist(t.artist).toLowerCase()) && !disliked.has(trackKey(t));

  const fam: Track[] = [];
  const seen = new Set<string>();
  for (const t of [...lib.liked, ...store.onboarding_tracks, ...lib.playlists.flatMap((p) => p.tracks)]) {
    const k = trackKey(t);
    if (ok(t) && !seen.has(k)) { seen.add(k); fam.push(t); }
  }
  const fresh: Track[] = [];
  for (const t of candidates) {
    const k = trackKey(t);
    if (ok(t) && !seen.has(k)) { seen.add(k); fresh.push(t); }
  }
  const all = [...fam, ...fresh];
  if (all.length < 3) return [];

  const spread = (list: Track[], lim = 16) => {
    const out: Track[] = [];
    const rest = [...list];
    while (rest.length && out.length < lim) {
      const last = out.length ? primaryArtist(out[out.length - 1].artist).toLowerCase() : "";
      const idx = rest.findIndex((t) => primaryArtist(t.artist).toLowerCase() !== last);
      if (idx < 0) break;
      out.push(rest.splice(idx, 1)[0]);
    }
    return out;
  };

  const subtitle = (list: Track[], lead?: string) => {
    const names = [...new Set(list.map((t) => primaryArtist(t.artist)))].slice(0, 3).join(", ");
    return lead && names ? `${lead} · ${names}` : lead || names;
  };

  const mixes: DailyMix[] = [];
  const prof = computeTasteProfile(lib, store, cfg, false);

  // Up to 2 genre mixes
  const used = new Set<string>();
  let idx = 0;
  for (const g of prof.top_genres.slice(0, 4)) {
    if (idx >= 2) break;
    const match = all.filter((t) => {
      if (used.has(trackKey(t))) return false;
      const ak = primaryArtist(t.artist).toLowerCase();
      const tagged = store.artist_tags[ak]?.genres;
      const gs = artistGenres(ak, tagged);
      return gs.some((x) => x === g.name || ancestors(x).includes(g.name));
    });
    const tracks = spread(match, 16);
    if (tracks.length >= 3) {
      tracks.forEach((t) => used.add(trackKey(t)));
      idx++;
      mixes.push({
        id: `daily-genre-${idx}`,
        kind: "genre",
        title: `Daily Mix ${idx}`,
        subtitle: subtitle(tracks, g.name),
        tags: [g.name],
        accent_hue: (g.name.length * 47 + idx * 71) % 360,
        tracks,
      });
    }
  }

  if (!mixes.length) {
    const tracks = spread(all, 16);
    if (tracks.length >= 2) {
      mixes.push({
        id: "daily-genre-1",
        kind: "genre",
        title: "Daily Mix 1",
        subtitle: subtitle(tracks),
        tags: [],
        accent_hue: 328,
        tracks,
      });
    }
  }

  const bucket = timeBucketOf();
  const timeTitles = { morning: "Morning Mix", afternoon: "Afternoon Mix", evening: "Evening Mix", night: "Late Night Mix" };
  const timeTracks = spread(all.slice().reverse(), 16);
  if (timeTracks.length >= 3) {
    mixes.push({
      id: `daily-time-${bucket}`,
      kind: "time",
      title: timeTitles[bucket],
      subtitle: subtitle(timeTracks),
      tags: bucket === "night" ? ["Late Night", "Chill"] : bucket === "morning" ? ["Warm", "Upbeat"] : ["Groovy"],
      accent_hue: bucket === "night" ? 242 : bucket === "morning" ? 36 : 278,
      tracks: timeTracks,
    });
  }

  const discTracks = spread(fresh.length >= 3 ? fresh : all.slice(2), 16);
  if (discTracks.length >= 3) {
    mixes.push({
      id: "daily-discovery",
      kind: "discovery",
      title: "Discovery Mix",
      subtitle: subtitle(discTracks),
      tags: ["Fresh"],
      accent_hue: 325,
      tracks: discTracks,
    });
  }

  return mixes;
}

// ---------------------------------------------------------------- weekly mix & saved mixes

/** ISO week of `d` in local time (`YYYY-Www`): the Weekly Mix stays the same all week. */
export function weekKey(d = new Date()): string {
  const t = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const day = (t.getDay() + 6) % 7; // Monday = 0
  t.setDate(t.getDate() - day + 3); // Thursday of this week
  const firstThu = new Date(t.getFullYear(), 0, 4);
  const week = 1 + Math.round(((t.getTime() - firstThu.getTime()) / 86400000 - 3 + ((firstThu.getDay() + 6) % 7)) / 7);
  return `${t.getFullYear()}-W${String(week).padStart(2, "0")}`;
}

/** Same number in `0..1` for the same text (FNV-1a). */
function seeded(text: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return (h % 1000) / 1000;
}

/** The Weekly Mix: songs the user knows and new ones (about half each), by taste and shuffled by `week`. */
export function buildLocalWeeklyMix(
  lib: Library,
  store: LocalTasteStore,
  candidates: Track[],
  cfg: TasteConfig,
  week: string,
  hideExplicit = false,
): DailyMix | null {
  if (!cfg.enabled) return null;
  const hidden = new Set((lib.hidden_artists ?? []).map((h) => h.trim().toLowerCase()));
  const disliked = excludedKeys(store);
  const ok = (t: Track) =>
    !hidden.has(primaryArtist(t.artist).toLowerCase()) && !disliked.has(trackKey(t)) && !(hideExplicit && t.explicit);
  const prof = computeTasteProfile(lib, store, cfg, false);
  const aff = new Map<string, number>();
  for (const a of prof.liked_artists) aff.set(a.name.toLowerCase(), a.score);
  const score = (t: Track) => (aff.get(primaryArtist(t.artist).toLowerCase()) ?? 0) + seeded(`${week}|weekly|${trackKey(t)}`) * 0.8;

  const seen = new Set<string>();
  const fam: Track[] = [];
  for (const t of [...lib.liked, ...store.onboarding_tracks, ...lib.playlists.flatMap((p) => p.tracks)]) {
    const k = trackKey(t);
    if (ok(t) && !seen.has(k)) { seen.add(k); fam.push(t); }
  }
  const fresh: Track[] = [];
  for (const t of candidates) {
    const k = trackKey(t);
    if (ok(t) && !seen.has(k)) { seen.add(k); fresh.push(t); }
  }
  const byScore = (list: Track[]) => list.map((t) => ({ t, s: score(t) })).sort((a, b) => b.s - a.s).map((x) => x.t);
  const f = byScore(fam);
  const n = byScore(fresh);
  const combined: Track[] = [];
  for (let i = 0; i < 40; i++) {
    if (f[i]) combined.push(f[i]);
    if (n[i]) combined.push(n[i]);
  }
  const perArtist = new Map<string, number>();
  const rest = combined.filter((t) => {
    const a = primaryArtist(t.artist).toLowerCase();
    const c = perArtist.get(a) ?? 0;
    perArtist.set(a, c + 1);
    return c < 2;
  });
  const tracks: Track[] = [];
  while (rest.length && tracks.length < 30) {
    const last = tracks.length ? primaryArtist(tracks[tracks.length - 1].artist).toLowerCase() : "";
    const idx = rest.findIndex((t) => primaryArtist(t.artist).toLowerCase() !== last);
    tracks.push(rest.splice(idx >= 0 ? idx : 0, 1)[0]);
  }
  if (tracks.length < 5) return null;
  const names = [...new Set(tracks.map((t) => primaryArtist(t.artist)))].slice(0, 3).join(", ");
  return { id: "weekly", kind: "weekly", title: "Weekly Mix", subtitle: names, tags: [], accent_hue: 152, tracks };
}

/** The Home mixes: today's saved Daily Mixes when there are some (else `fresh`,
 *  which are then saved; the time-of-day mix follows the hour) and this week's
 *  Weekly Mix. `changed` says the store should be saved. */
export function settleMixes(
  store: LocalTasteStore,
  lib: Library,
  fresh: DailyMix[],
  candidates: Track[],
  cfg: TasteConfig,
  hideExplicit = false,
  now = new Date(),
): { mixes: DailyMix[]; changed: boolean } {
  if (!cfg.enabled) return { mixes: [], changed: false };
  const day = todayDateKey(now);
  const week = weekKey(now);
  const saved: SavedMixes = (store.saved_mixes ??= { day: "", week: "", daily: [], weekly: null });
  let changed = false;
  if (saved.day !== day || !saved.daily.length) {
    if (fresh.length) {
      saved.day = day;
      saved.daily = fresh.filter((m) => m.kind !== "weekly");
      changed = true;
    }
  } else {
    const nowTime = fresh.find((m) => m.kind === "time");
    if (nowTime) {
      const i = saved.daily.findIndex((m) => m.kind === "time");
      if (i < 0) { saved.daily.push(nowTime); changed = true; }
      else if (saved.daily[i].id !== nowTime.id) { saved.daily[i] = nowTime; changed = true; }
    }
  }
  if (saved.week !== week || !saved.weekly) {
    const pool = [...candidates, ...fresh.flatMap((m) => m.tracks)];
    const w = buildLocalWeeklyMix(lib, store, pool, cfg, week, hideExplicit);
    if (w) { saved.week = week; saved.weekly = w; changed = true; }
  }
  const base = (saved.daily.length ? saved.daily : fresh).filter((m) => m.kind !== "weekly");
  const all = saved.weekly ? [...base, saved.weekly] : base;
  const mixes = all.map((m) => filterMixTracks(m, lib, store, hideExplicit)).filter((m) => m.tracks.length >= 2);
  return { mixes, changed };
}

/** Saved Home mixes are made again: the Daily Mixes, or with `all` the Weekly Mix too. */
export function forgetSavedMixes(store: LocalTasteStore, all = false): void {
  if (!store.saved_mixes) return;
  if (all) { delete store.saved_mixes; return; }
  store.saved_mixes.day = "";
  store.saved_mixes.daily = [];
}

// ---------------------------------------------------------------- search mixes & caching

const THEME_MIX_CACHE_CAP = 32;
/** A theme mix made here with this many songs is shown and kept at once (no wait for the server). */
export const THEME_MIX_ENOUGH = 15;

const MIX_WORDS = [
  "mix", "mixes", "daily mix", "daily mixes", "todays mix", "today mix", "todays mixes",
  "today mixes", "mix today", "mix todays", "mixes today", "tagesmix", "tages mix",
  "mix des tages", "heute mix", "mix heute", "dein mix", "deine mixes", "mein mix",
  "meine mixes", "für dich", "fur dich", "für dich erstellt", "fur dich erstellt",
  "made for you", "for you", "glyph mix", "glyph mixes",
];

const MIX_PHRASES = [
  "daily mix", "daily mixes", "todays mix", "today mix", "todays mixes", "today mixes",
  "mix today", "mix todays", "mixes today", "tages mix", "mix des tages", "heute mix",
  "mix heute", "dein mix", "deine mixes", "mein mix", "meine mixes", "für dich", "fur dich",
  "made for you", "for you", "glyph mix", "glyph mixes",
];

const MIX_NOUNS = new Set(["mix", "mixes", "mixe", "tagesmix", "tagesmixes", "tagesmixe"]);

/** Words that ask for the Weekly Mix ("weekly mix", "Wochenmix", "Mix der Woche"). */
const WEEK_WORDS = ["weekly", "week", "weeks", "woche", "wochen", "wöchentlich", "wochentlich", "wochenmix"];

const MIX_QUALIFIERS = new Set([
  "today", "todays", "heute", "heutige", "heutiger", "heutigen", "tages", "tag", "daily",
  "täglich", "taglich", "tägliche", "tagliche", "glyph", "dein", "deine", "deinen", "mein",
  "meine", "meinen", "my", "your", "dich", "you", "personal", "persönlich", "personlich",
]);

function mixTokens(s: string): string[] {
  return s.match(/[\p{L}\p{N}]+/gu) ?? [];
}

const THEME_FILLER = new Set([
  "mix", "mixes", "playlist", "playlists", "song", "songs", "music", "musik", "lieder", "beats",
  "vibes", "vibe", "mood", "tracks", "radio", "für", "fur", "for", "zum", "to", "and", "und",
  "&", "my", "mein", "meine", "dein", "deine", "glyph",
]);

const genreRules = new Map<string, string>([
  ["liquid funk", "Liquid DnB"], ["liquid drum and bass", "Liquid DnB"], ["liquid drum & bass", "Liquid DnB"],
  ["liquid drum n bass", "Liquid DnB"], ["liquid d&b", "Liquid DnB"], ["drum n bass", "Drum & Bass"],
  ["drum and bass", "Drum & Bass"], ["drum&bass", "Drum & Bass"], ["drum'n'bass", "Drum & Bass"],
  ["d&b", "Drum & Bass"], ["dnb", "Drum & Bass"], ["hardtechno", "Hard Techno"], ["hyper techno", "Hypertechno"],
  ["psy trance", "Psytrance"], ["psychedelic trance", "Psytrance"], ["big room house", "Big Room"],
  ["ukg", "UK Garage"], ["2-step", "UK Garage"], ["electro pop", "Electropop"],
  ["funk carioca", "Brazilian Funk"], ["baile funk", "Brazilian Funk"], ["funk brasileiro", "Brazilian Funk"],
  ["german rap", "Deutschrap"], ["german hip hop", "Deutschrap"], ["german hip-hop", "Deutschrap"],
  ["reggaetón", "Reggaeton"], ["pop-punk", "Pop Punk"], ["nu-metal", "Nu Metal"],
  ["prog rock", "Progressive Rock"], ["electronic dance music", "EDM"], ["dance-pop", "Dance Pop"],
  ["hip hop", "Hip-Hop"], ["hip-hop", "Hip-Hop"], ["hiphop", "Hip-Hop"], ["boom bap", "Hip-Hop"], ["rap", "Rap"],
  ["trap", "Trap"], ["drill", "Drill"], ["r&b", "R&B"], ["rnb", "R&B"], ["neo soul", "Soul"], ["soul", "Soul"],
  ["dream pop", "Dream Pop"], ["dreampop", "Dream Pop"], ["shoegaze", "Shoegaze"], ["psychedelic", "Psychedelic"],
  ["psych rock", "Psychedelic"], ["psych", "Psychedelic"], ["indie rock", "Indie Rock"],
  ["indie pop", "Indie Pop"], ["indie folk", "Indie Folk"], ["indie", "Indie"], ["electronic", "Electronic"],
  ["lo-fi", "Lo-Fi"], ["lofi", "Lo-Fi"], ["lo fi", "Lo-Fi"], ["alternative", "Alternative"],
  ["alt rock", "Alternative"], ["rock", "Rock"], ["heavy metal", "Metal"], ["metal", "Metal"], ["punk", "Punk"],
  ["jazz", "Jazz"], ["blues", "Blues"], ["funk", "Funk"], ["disco", "Disco"], ["classical", "Classical"],
  ["klassik", "Classical"], ["soundtrack", "Soundtrack"], ["ost", "Soundtrack"], ["folk", "Folk & Acoustic"],
  ["acoustic", "Folk & Acoustic"], ["akustik", "Folk & Acoustic"], ["latin", "Latin"], ["afrobeats", "Afrobeats"],
  ["afrobeat", "Afrobeats"], ["k-pop", "K-Pop"], ["kpop", "K-Pop"], ["pop", "Pop"], ["reggae", "Reggae"],
  ["country", "Country"], ["electronica", "Electronic"],
]);
for (const g of parentGenre.keys()) genreRules.set(g.toLowerCase(), g);

const WEB_MOOD_RULES: [string, string][] = [
  ["chill", "Chill"], ["chillig", "Chill"], ["chillen", "Chill"], ["relax", "Chill"], ["entspannt", "Chill"],
  ["late night", "Late Night"], ["nacht", "Late Night"], ["night", "Late Night"], ["midnight", "Late Night"],
  ["focus", "Focus"], ["fokus", "Focus"], ["study", "Focus"], ["lernen", "Focus"], ["work", "Focus"],
  ["energetic", "Energetic"], ["workout", "Energetic"], ["gym", "Energetic"], ["sport", "Energetic"], ["party", "Energetic"], ["hype", "Energetic"],
  ["dreamy", "Dreamy"], ["atmospheric", "Atmospheric"], ["warm", "Warm"], ["groovy", "Groovy"],
  ["upbeat", "Upbeat"], ["happy", "Upbeat"], ["summer", "Upbeat"], ["sommer", "Upbeat"],
  ["melancholic", "Melancholic"], ["sad", "Melancholic"], ["traurig", "Melancholic"],
  ["dark", "Dark"], ["düster", "Dark"], ["nostalgic", "Nostalgic"], ["nostalgie", "Nostalgic"], ["intense", "Intense"],
];

const WEB_ERA_RULES: [string, string][] = [
  ["70s", "70s"], ["70er", "70s"], ["1970s", "70s"],
  ["80s", "80s"], ["80er", "80s"], ["1980s", "80s"],
  ["90s", "90s"], ["90er", "90s"], ["1990s", "90s"],
  ["2000s", "2000s"], ["2000er", "2000s"], ["00s", "2000s"],
  ["2010s", "2010s"], ["2010er", "2010s"], ["10s", "2010s"],
  ["2020s", "2020s"], ["2020er", "2020s"],
];

export interface WebMixTheme {
  genres: string[];
  moods: string[];
  eras: string[];
  key: string;
  name: string;
  title: string;
  tags: string[];
}

export function mixQueryNorm(q: string): string {
  return q.toLowerCase().replace(/['\u2019`]/g, "").trim().replace(/\s+/g, " ");
}

export function todayDateKey(d = new Date()): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function phraseFuzzyIn(words: string[], needle: string): boolean {
  const parts = needle.split(" ").filter(Boolean);
  if (!parts.length || words.length < parts.length) return false;
  if (parts.length === 1) {
    const p = parts[0];
    if (p.length < 4) return false;
    return words.some((w) => fuzzyWordEq(w, p));
  }
  for (let i = 0; i <= words.length - parts.length; i++) {
    let ok = true;
    for (let j = 0; j < parts.length; j++) {
      if (!fuzzyWordEq(words[i + j], parts[j])) { ok = false; break; }
    }
    if (ok) return true;
  }
  return false;
}

function extractIntentRaw(q: string): { genres: string[]; moods: string[]; eras: string[] } {
  const clean = q.replace(/[-_/+]+/g, " ").replace(/\s+/g, " ").trim();
  const origPadded = ` ${q} `;
  const padded = ` ${clean} `;
  const words = mixTokens(clean);
  const genres: string[] = [];
  const moods: string[] = [];
  const eras: string[] = [];
  const add = (arr: string[], val: string, cap = Infinity) => {
    if (arr.length < cap && !arr.includes(val)) arr.push(val);
  };
  const exact = genreRules.get(q) ?? genreRules.get(clean);
  if (exact) genres.push(exact);
  else {
    for (const [needle, canon] of genreRules) {
      const tok = " " + needle + " ";
      if (origPadded.includes(tok) || padded.includes(tok)) add(genres, canon);
    }
    // A real match such as Punk should never also add the near-match Funk.
    if (!genres.length) {
      for (const [needle, canon] of genreRules) {
        if (phraseFuzzyIn(words, needle)) add(genres, canon, 4);
      }
    }
  }
  for (const [needle, canon] of WEB_MOOD_RULES) {
    const tok = ` ${needle} `;
    const matched =
      origPadded.includes(tok) ||
      padded.includes(tok) ||
      (needle.length >= 5 && words.some((w) => w.startsWith(needle))) ||
      phraseFuzzyIn(words, needle);
    if (matched) add(moods, canon, 4);
  }
  for (const [needle, canon] of WEB_ERA_RULES) {
    const tok = ` ${needle} `;
    if (origPadded.includes(tok) || padded.includes(tok)) add(eras, canon, 2);
  }
  return { genres: specificGenres(genres).slice(0, 4), moods, eras };
}

/** Recognizes a theme query ("hip hop", "hipp hop", "chilll", "90er rap"), every non-filler word must count. */
export function extractWebTheme(query: string): WebMixTheme | null {
  const q = mixQueryNorm(query);
  const words = q.split(" ").filter(Boolean);
  if (!words.length || words.length > 5) return null;
  const intent = extractIntentRaw(q);
  if (!intent.genres.length && !intent.moods.length && !intent.eras.length) return null;
  const sig = JSON.stringify(intent);
  const fillerList = [...THEME_FILLER];
  for (let i = 0; i < words.length; i++) {
    if (THEME_FILLER.has(words[i]) || fillerList.some((f) => f.length >= 3 && fuzzyWordEq(words[i], f))) continue;
    const without = words.filter((_, j) => j !== i).join(" ");
    if (JSON.stringify(extractIntentRaw(without)) === sig) return null;
  }
  const part = (v: string[]) => [...v].map((s) => s.toLowerCase()).sort().join(",");
  const key = `g:${part(intent.genres)}|m:${part(intent.moods)}|e:${part(intent.eras)}`;
  const nameParts = [intent.moods[0], intent.eras[0], intent.genres[0]].filter(Boolean) as string[];
  const name = nameParts.join(" ");
  const tags = [...intent.genres, ...intent.moods, ...intent.eras].slice(0, 3);
  return { ...intent, key, name, title: `${name} Mix`, tags };
}

export function mixesForQuery(mixes: DailyMix[], query: string, theme: WebMixTheme | null): DailyMix[] {
  const q = mixQueryNorm(query);
  if (!q) return [];
  const words = mixTokens(q);
  const spaced = ` ${words.join(" ")} `;
  const mixNounList = [...MIX_NOUNS];
  const qualList = [...MIX_QUALIFIERS];
  const hasMixNoun = words.some((w) => MIX_NOUNS.has(w) || mixNounList.some((n) => fuzzyWordEq(w, n)));
  const hasTagesmix = words.some((w) => w.startsWith("tagesmix") || fuzzyWordEq(w, "tagesmix"));
  const hasQualifier = words.some((w) => MIX_QUALIFIERS.has(w) || qualList.some((kw) => kw.length >= 4 && fuzzyWordEq(w, kw)));
  // "weekly mix", "Wochenmix": the Weekly Mix only. Typos only next to "mix", so "weeknd" stays a search.
  const exactWeek = words.some((w) => WEEK_WORDS.includes(w) || w.startsWith("wochenmix"));
  const fuzzyWeek = hasMixNoun && words.some((w) => WEEK_WORDS.some((k) => k.length >= 5 && fuzzyWordEq(w, k)));
  const wantsWeek = (exactWeek && (hasMixNoun || words.length === 1 || words.some((w) => w.startsWith("wochenmix")))) || fuzzyWeek;
  if (wantsWeek) {
    const weekly = mixes.filter((m) => m.kind === "weekly");
    if (weekly.length) return weekly;
  }
  const fuzzyPhrase =
    phraseFuzzyIn(words, "für dich") ||
    phraseFuzzyIn(words, "fur dich") ||
    phraseFuzzyIn(words, "made for you") ||
    phraseFuzzyIn(words, "for you");
  const all =
    MIX_WORDS.some((w) => w === q || (q.length >= 4 && w.startsWith(q))) ||
    MIX_PHRASES.some((p) => spaced.includes(` ${p} `)) ||
    fuzzyPhrase ||
    hasTagesmix ||
    (hasMixNoun && hasQualifier);
  return mixes.filter((m) => {
    if (all) return true;
    const title = mixQueryNorm(m.title);
    if (q.length >= 3 && (title.includes(q) || q.includes(title))) return true;
    const titleWords = mixTokens(title);
    if (titleWords.length > 0 && titleWords.every((tw) => words.some((w) => fuzzyWordEq(w, tw, true)))) return true;
    if (!theme) return false;
    const mTags = (m.tags ?? []).map((x) => x.toLowerCase());
    return theme.genres.some((g) => mTags.includes(g.toLowerCase())) || theme.moods.some((md) => mTags.includes(md.toLowerCase()));
  });
}

/** A theme mix is kept for the day it was made. */
export function themeEntryFresh(entry: ThemeMixEntry | undefined, today: string, _nowS: number): boolean {
  return Boolean(entry && entry.date_key === today);
}

export function storeThemeMix(store: LocalTasteStore, key: string, mix: DailyMix | null, today: string, nowS: number): void {
  const cache = (store.theme_mixes ??= {});
  for (const [k, e] of Object.entries(cache)) {
    if (!themeEntryFresh(e, today, nowS)) delete cache[k];
  }
  const keys = Object.keys(cache);
  if (keys.length >= THEME_MIX_CACHE_CAP && !cache[key]) {
    let oldest = keys[0];
    for (const k of keys) {
      if ((cache[k]?.built_at_s ?? 0) < (cache[oldest]?.built_at_s ?? 0)) oldest = k;
    }
    delete cache[oldest];
  }
  cache[key] = { date_key: today, built_at_s: nowS, mix };
}

export function clearThemeMixCache(store: LocalTasteStore): void {
  if (store.theme_mixes) store.theme_mixes = {};
}

export function filterMixTracks(mix: DailyMix, lib: Library, store: LocalTasteStore, hideExplicit: boolean): DailyMix {
  const hidden = new Set((lib.hidden_artists ?? []).map((h) => h.trim().toLowerCase()));
  const disliked = excludedKeys(store);
  return {
    ...mix,
    tracks: mix.tracks.filter(
      (t) =>
        !hidden.has(primaryArtist(t.artist).toLowerCase()) &&
        !disliked.has(trackKey(t)) &&
        !(hideExplicit && t.explicit),
    ),
  };
}

export function buildLocalThemeMix(
  lib: Library,
  store: LocalTasteStore,
  pool: Track[],
  trusted: Track[],
  hits: Track[],
  theme: WebMixTheme,
  cfg: TasteConfig,
  hideExplicit = false,
  minTracks = 5,
): DailyMix | null {
  if (!cfg.enabled) return null;
  const hidden = new Set((lib.hidden_artists ?? []).map((h) => h.trim().toLowerCase()));
  const disliked = excludedKeys(store);
  const ok = (t: Track) =>
    !hidden.has(primaryArtist(t.artist).toLowerCase()) &&
    !disliked.has(trackKey(t)) &&
    !(hideExplicit && t.explicit);

  const prof = computeTasteProfile(lib, store, cfg, false);
  const artistAffinity = new Map<string, number>();
  for (const a of prof.liked_artists) artistAffinity.set(a.name.toLowerCase(), a.score);

  const wantGenres = new Set(theme.genres.map((g) => g.toLowerCase()));
  const wantMoods = new Set(theme.moods.map((m) => m.toLowerCase()));
  const lowEnergyMoods = new Set(["chill", "focus", "dreamy", "atmospheric", "melancholic"]);
  const wantLowEnergy = theme.moods.some((m) => lowEnergyMoods.has(m.toLowerCase()));

  const artistFitsTheme = (artist: string): number => {
    const ak = primaryArtist(artist).toLowerCase();
    const tagged = store.artist_tags[ak];
    const gs = artistGenres(ak, tagged?.genres);
    const ms = new Set<string>(tagged?.moods ?? []);
    for (const g of gs) for (const m of GENRE_MOODS[g] ?? []) ms.add(m);
    const moodList = [...ms];
    if (wantLowEnergy && moodList.length > 0) {
      const hasIntense = moodList.some((m) => m.toLowerCase() === "intense");
      const hasEnergetic = moodList.some((m) => m.toLowerCase() === "energetic" || m.toLowerCase() === "upbeat");
      const exactMood = moodList.some((m) => wantMoods.has(m.toLowerCase()));
      if (hasIntense || (hasEnergetic && !exactMood)) return -1;
    }
    let score = 0;
    for (const g of gs) {
      if (wantGenres.has(g.toLowerCase())) score += 1.0;
      else if (ancestors(g).some((p) => wantGenres.has(p.toLowerCase()))) score += 0.7;
    }
    for (const m of moodList) if (wantMoods.has(m.toLowerCase())) score += 0.7;
    return score;
  };

  const famScored: { track: Track; score: number }[] = [];
  const freshScored: { track: Track; score: number }[] = [];
  const seen = new Set<string>();
  const add = (t: Track, baseScore: number, requireFit: boolean, isFam: boolean) => {
    if (!ok(t)) return;
    const k = trackKey(t);
    if (seen.has(k)) return;
    const fit = artistFitsTheme(t.artist);
    if (fit < 0 || (requireFit && fit <= 0)) return;
    seen.add(k);
    const aff = artistAffinity.get(primaryArtist(t.artist).toLowerCase()) ?? 0;
    (isFam ? famScored : freshScored).push({ track: t, score: baseScore + fit + aff * 1.1 });
  };

  for (const t of [...lib.liked, ...store.onboarding_tracks, ...lib.playlists.flatMap((p) => p.tracks)]) add(t, 0.9, true, true);
  for (const t of trusted) add(t, 1.0, false, false);
  for (const t of pool) add(t, 0.85, true, false);
  for (const t of hits.slice(0, 30)) add(t, 0.4, false, false);

  famScored.sort((a, b) => b.score - a.score);
  freshScored.sort((a, b) => b.score - a.score);
  const famCap = freshScored.length >= 5 ? 7 : 18;
  const rest: Track[] = [];
  let fi = 0;
  let ni = 0;
  while ((ni < freshScored.length || fi < Math.min(famScored.length, famCap)) && rest.length < 36) {
    if (ni < freshScored.length) rest.push(freshScored[ni++].track);
    if (fi < Math.min(famScored.length, famCap)) rest.push(famScored[fi++].track);
  }
  const picked: Track[] = [];
  while (rest.length && picked.length < 18) {
    const last = picked.length ? primaryArtist(picked[picked.length - 1].artist).toLowerCase() : "";
    const idx = rest.findIndex((t) => primaryArtist(t.artist).toLowerCase() !== last);
    const pickIdx = idx >= 0 ? idx : 0;
    picked.push(rest.splice(pickIdx, 1)[0]);
  }
  if (picked.length < minTracks) return null;

  const artists = [...new Set(picked.map((t) => primaryArtist(t.artist)))].slice(0, 3).join(", ");
  let hue = 0;
  for (let i = 0; i < theme.key.length; i++) hue = (hue * 31 + theme.key.charCodeAt(i)) % 360;
  return {
    id: `theme-${theme.key}`,
    kind: theme.genres.length ? "genre" : "mood",
    title: theme.title,
    subtitle: artists ? `${theme.name} · ${artists}` : theme.name,
    tags: theme.tags,
    accent_hue: hue,
    tracks: picked,
  };
}

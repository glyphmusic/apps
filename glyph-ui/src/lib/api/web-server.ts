// glyph-server's public /v1 API as the web player uses it (shapes from
// glyph-protocol). Same origin by default (glyph.my/web talks to glyph.my/v1);
// VITE_GLYPH_SERVER points a local build at another server. Only metadata,
// encrypted account sync, profiles and MCP relay go through here: resolve asks
// for `direct=1`, so the answer holds the provider's own URL and never a
// server audio path.
import type { BadgeInfo, ChartStats, DiscoveredProfile, ArtistMetaItem, CollabList, CollabPlaylist, CollabSummary, InviteInfo, PublicSearch, ProviderId, MatchSummary, TasteMatchAudience, Track } from "./types";
import type { SyncItem } from "./web-e2e";
import type { McpSession } from "../settings/types";
import { installId } from "./web-store";
import { errorCodeFromApi } from "../errors";

const BASE = String(import.meta.env.VITE_GLYPH_SERVER ?? "").replace(/\/+$/, "");
const APP_VERSION = String(import.meta.env.VITE_GLYPH_VERSION ?? "").trim();

export function serverOrigin(): string {
  return BASE || (typeof location !== "undefined" ? location.origin : "");
}

/** glyph_protocol::PlaybackSource */
export type PlaybackSource =
  | { kind: "stream"; provider: ProviderId; url: string; mime?: string | null }
  | { kind: "embed"; provider: ProviderId; embed_id: string }
  | { kind: "preview"; provider: ProviderId; url: string };

export interface ResolveResponse { matched: Track | null; source: PlaybackSource | null; confidence: number; youtube_hint?: string | null; unavailable?: boolean }
export interface ServerArtistRelease {
  id: string;
  title: string;
  cover_url?: string | null;
  cover_low_url?: string | null;
  cover_medium_url?: string | null;
  released?: string | null;
  record_type?: string | null;
  tracks?: number | null;
}
export interface ServerArtistResponse {
  name: string;
  bio?: string | null;
  url?: string | null;
  photo?: string | null;
  photo_low?: string | null;
  photo_medium?: string | null;
  banner?: string | null;
  banner_low?: string | null;
  banner_medium?: string | null;
  fans?: number | null;
  glyph_fans?: number | null;
  verified?: boolean;
  tags?: string[];
  similar?: string[];
  similar_artists?: ArtistMetaItem[];
  links?: { label: string; url: string }[];
  top?: Track[];
  releases?: ServerArtistRelease[];
  total_songs?: number | null;
  total_releases?: number | null;
  catalog_complete?: boolean;
}
export type SearchEvent =
  | { event: "results"; provider: ProviderId; tracks: Track[] }
  | { event: "provider_error"; provider: ProviderId; message: string }
  | { event: "done" };
export interface LyricsResponse { provider: ProviderId; synced: { time_ms: number; text: string }[]; plain?: string | null; instrumental: boolean }
export interface HealthResponse { server_version: string; protocol_version: number; providers: ProviderId[]; capabilities?: string[]; accounts?: boolean; covers?: boolean }

export interface AccountInfo {
  id: string;
  handle: string;
  device_limit: number;
  created_at: number;
  has_password?: boolean;
}

export interface AccountSession {
  access_token: string;
  refresh_token: string;
  access_expires_in_s: number;
  device_id: string;
  account: AccountInfo;
}

/** `glyph_protocol::LoginStartResponse`. */
export interface LoginStartResponse {
  login_id: string;
  /** Only this device knows it; the poll needs it to collect the tokens. */
  poll_secret: string;
  user_code: string;
  url: string;
  expires_in_s: number;
}

export type LoginPollResponse =
  | { status: "pending" }
  | { status: "device_limit" }
  | { status: "expired" }
  | { status: "done"; session: AccountSession };

export interface DeviceInfo {
  id: string;
  name: string;
  platform: string;
  created_at: number;
  last_seen_at: number;
  current: boolean;
}

export interface PlaybackStateWire {
  acknowledgements?: boolean;
  live_commands?: boolean;
  track: Track | null;
  playing: boolean;
  position_ms: number;
  duration_ms: number | null;
  volume: number;
  available: boolean;
  upcoming?: Track[];
  manual_len?: number;
  context?: string | null;
  shuffle?: boolean;
  repeat?: string;
  audio_fx?: import("./types").AudioFxWire | null;
}

export interface PlaybackOutputWire {
  device: {
    id: string;
    name: string;
    platform: string;
    current: boolean;
    service?: string;
    last_seen?: number;
    created_at?: number;
    approximate_location?: string | null;
  };
  online: boolean;
  state: PlaybackStateWire;
}

export type PlaybackCommandWire =
  | { action: "transfer"; tracks: Track[]; index: number; position_ms: number; playing: boolean }
  | { action: "play" }
  | { action: "pause" }
  | { action: "stop" }
  | { action: "next" }
  | { action: "previous" }
  | { action: "seek"; position_ms: number }
  | { action: "volume"; volume: number }
  | { action: "queue_add"; tracks: Track[]; next?: boolean }
  | { action: "queue_jump"; index: number }
  | { action: "queue_remove"; index: number }
  | { action: "queue_move"; from: number; to: number }
  | { action: "queue_clear" }
  | { action: "shuffle"; on: boolean }
  | { action: "repeat"; mode: string }
  | {
      action: "audio_fx";
      speed: number;
      pitch_st: number;
      link_speed_pitch: boolean;
      reverb_enabled: boolean;
      reverb_mix: number;
    };

export interface PlaybackDeliveryWire {
  id: string;
  command: PlaybackCommandWire;
}

export interface PlaybackPollResponse {
  devices: PlaybackOutputWire[];
  commands?: PlaybackCommandWire[];
  deliveries?: PlaybackDeliveryWire[];
}

export interface PlaybackReceipt {
  id: string;
  done: boolean;
  error?: string | null;
}

export interface SyncPullResponse {
  rev: number;
  items: SyncItem[];
  more?: boolean;
  reset?: boolean;
}

export interface SyncPushResponse {
  rev: number;
  accepted: number;
  stale?: SyncItem[];
}

export interface ProfileSettingsWire {
  display_name?: string | null;
  setup_done?: boolean;
  public: boolean;
  show_recent: boolean;
  show_top?: boolean;
  show_now?: boolean;
  show_artists?: boolean;
  taste_match?: TasteMatchAudience;
  follow_requests?: boolean;
  blocked?: string[];
  playlists: string[];
  /** Own playlist ids with members or an open invite link (they stay readable for the server). */
  collab?: string[];
  sections?: string[];
  avatar?: string | null;
  banner?: string | null;
  links?: ProfileLink[];
  color?: string | null;
  supporter_tier?: number | null;
}

/** A link on a profile (`discord`, `website`, `github`, `x`, `instagram`). */
export interface ProfileLink { kind: string; value: string; plate?: boolean }

export interface ProfilePlaylistWire {
  owner_id?: string;
  created_at?: number | null;
  id: string;
  name: string;
  songs: number;
  cover?: string | null;
  preview?: Track[];
}

/** A follow request: who asked me, or whom I asked. */
export interface FollowRequestWire {
  handle: string;
  /** sha256 of the profile picture. */
  avatar?: string | null;
  at: number;
}

export interface PublicProfile {
  display_name?: string | null;
  handle: string;
  created_at: number;
  avatar?: string | null;
  banner?: string | null;
  private: boolean;
  own?: boolean;
  playlists: ProfilePlaylistWire[];
  recent: Track[];
  /** Most played songs (older servers leave it out). */
  top?: Track[];
  sections?: string[];
  /** The song playing now, if shared (older servers leave these out). */
  now?: { track: Track; at: number } | null;
  badges?: string[];
  badge_info?: BadgeInfo[];
  supporter_tier?: number | null;
  followers?: number;
  following?: number;
  follows?: boolean;
  /** The viewer asked to follow and waits for an answer. */
  requested?: boolean;
  /** New followers must ask first. */
  follow_requests?: boolean;
  /** The first few people who are friends with both the viewer and this person. */
  mutual_friends?: { handle: string; avatar?: string | null }[];
  mutual_count?: number;
  can_match?: boolean;
  match_percent?: number | null;
  links?: ProfileLink[];
  color?: string | null;
  /** Top artist names (when the owner shows them). */
  artists?: string[];
}

export interface PublicPlaylistFull {
  id: string;
  name: string;
  tracks: Track[];
  cover?: string | null;
  handle: string;
  /** sha256 of the owner's avatar. */
  avatar?: string | null;
  /** Who edits it with the owner (older servers: missing). */
  members?: { handle: string; avatar?: string | null }[];
  /** Who added which song (`source:id` -> handle), when not the owner. */
  added_by?: Record<string, string>;
}

/** `GET /v1/share/<id>` (server share.rs SharedPlaylist): the share code
 *  holds the songs (api/share-code.ts reads it). */
export interface SharedItem {
  code: string;
  name: string;
  songs: number;
  kind: string;
  author?: string | null;
}

export interface McpCall {
  id: string;
  name: string;
  arguments?: any;
}

export interface McpApproval {
  id: string;
  client: string;
  code: string;
}

export interface McpPullResponse {
  calls: McpCall[];
  approvals: McpApproval[];
  /** Ids of every access request still open; others are closed everywhere. */
  pending?: string[];
}

/** An API error: the message starts with the server's code (`rate_limited: ...`)
 *  and carries the canonical `GX-AREA-NNN` code in `errorCode`. */
export class ApiError extends Error {
  readonly errorCode: string;
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly retryAfter?: number,
    explicitErrorCode?: string,
  ) {
    const gx = errorCodeFromApi(status, code, explicitErrorCode);
    super(`${code}: ${message} (${gx})`);
    this.errorCode = gx;
  }
}

let optionalAuth: (() => string | undefined) | null = null;
let dataSaverHeader = false;

/** Registers a provider for the signed-in access token on public/member endpoints. */
export function setOptionalAuth(fn: (() => string | undefined) | null) {
  optionalAuth = fn;
}

/** Tells the server whether Data Saver is enabled (returns low-res image URLs only). */
export function setServerDataSaver(on: boolean) {
  dataSaverHeader = on;
}

function headers(json = false, token?: string): HeadersInit {
  const h: Record<string, string> = { "x-glyph-install-id": installId(), accept: "application/json" };
  if (APP_VERSION) h["x-glyph-app-version"] = APP_VERSION;
  if (dataSaverHeader) h["x-glyph-data-saver"] = "1";
  if (json) h["content-type"] = "application/json";
  if (token) h.authorization = `Bearer ${token}`;
  return h;
}

async function fail(r: Response): Promise<never> {
  let code = "http_" + r.status, message = r.statusText || "request failed", retry: number | undefined, explicitGx: string | undefined;
  try {
    const e = await r.json();
    if (e?.code) code = String(e.code);
    if (e?.error_code) explicitGx = String(e.error_code);
    if (e?.message) message = String(e.message);
    else if (e?.error && typeof e.error === "string") message = e.error;
    if (typeof e?.retry_after_s === "number") retry = e.retry_after_s;
  } catch { /* not JSON */ }
  const header = r.headers.get("retry-after")?.trim();
  if (header) {
    const seconds = /^\d+$/.test(header) ? Number(header) : Math.ceil((Date.parse(header) - Date.now()) / 1000);
    if (Number.isFinite(seconds)) retry = Math.max(0, retry ?? 0, seconds);
  }
  throw new ApiError(r.status, code, message, retry, explicitGx);
}

async function getJson<T>(
  path: string,
  params: Record<string, string | number | undefined> = {},
  signal?: AbortSignal,
  token?: string,
  allowOptionalAuth = true,
): Promise<T> {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v !== undefined && v !== "") q.set(k, String(v));
  const qs = q.toString();
  const auth = token ?? (allowOptionalAuth ? optionalAuth?.() : undefined);
  const r = await fetch(`${BASE}${path}${qs ? `?${qs}` : ""}`, { headers: headers(false, auth), signal, credentials: "omit" });
  if (!r.ok) return fail(r);
  return r.json() as Promise<T>;
}

async function sendJson<T>(
  method: string,
  path: string,
  body?: unknown,
  token?: string,
  signal?: AbortSignal,
  allowOptionalAuth = true,
): Promise<T> {
  const hasBody = body !== undefined;
  const auth = token ?? (allowOptionalAuth ? optionalAuth?.() : undefined);
  const r = await fetch(`${BASE}${path}`, {
    method,
    headers: headers(hasBody, auth),
    body: hasBody ? JSON.stringify(body) : undefined,
    signal,
    credentials: "omit",
  });
  if (!r.ok) return fail(r);
  if (r.status === 204) return undefined as T;
  const text = await r.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

/** Sign-in calls: asks again after a short wait when the server is busy.
 *  `replay`: also when no answer came (only if sending twice uses nothing up). */
async function signInCall<T>(run: () => Promise<T>, replay: boolean): Promise<T> {
  for (let n = 0; ; n++) {
    try { return await run(); }
    catch (e) {
      const api = e instanceof ApiError ? e : null;
      const again = api ? api.status >= 500 || api.code === "rate_limited" : replay;
      const wait = api?.retryAfter || n + 1;
      if (n >= 2 || !again || wait > 8) throw e;
      await new Promise((r) => setTimeout(r, wait * 1000));
    }
  }
}

/** The wire track (glyph_protocol::Track) without UI-only fields. */
export function wireTrack(t: Track): Track {
  const { id, source, title, artist, album, duration_ms, cover_url, isrc, permalink, external_ids, explicit, explicit_rating } = t;
  return { id, source, title, artist, album, duration_ms, cover_url, isrc, permalink, external_ids, explicit, ...(explicit_rating ? { explicit_rating } : {}) };
}

// Keep pending names in the map until the reply arrives so a verification
// request can also join a portrait request that has already left the browser.
interface ArtistJob {
  name: string;
  result: Promise<ArtistMetaItem | undefined>;
  resolve: (item: ArtistMetaItem | undefined) => void;
  reject: (error: unknown) => void;
}
interface ArtistQueue {
  auth?: string;
  saver: boolean;
  jobs: Map<string, ArtistJob>;
}
let artistQueue: ArtistQueue | undefined;
let artistPause: { until: number; error: ApiError } | undefined;

async function drainArtists(queue: ArtistQueue) {
  await new Promise(resolve => setTimeout(resolve, 45));
  try {
    while (queue.jobs.size) {
      if (queue.auth !== optionalAuth?.() || queue.saver !== dataSaverHeader) {
        throw new DOMException("Artist request context changed", "AbortError");
      }
      // The Worker resolves up to ten uncached artists per call.
      const batch: ArtistJob[] = [];
      for (const job of queue.jobs.values()) {
        batch.push(job);
        if (batch.length === 10) break;
      }
      const controller = new AbortController();
      const timeout = setTimeout(() => controller.abort(), 10_000);
      const { items } = await sendJson<{ items: ArtistMetaItem[] }>(
        "POST", "/v1/artists/meta", { names: batch.map(job => job.name) }, queue.auth, controller.signal, false,
      ).finally(() => clearTimeout(timeout));
      const byName = new Map(items.map(item => [item.name.trim().toLowerCase(), item]));
      for (const job of batch) {
        const key = job.name.toLowerCase();
        queue.jobs.delete(key);
        job.resolve(byName.get(key));
      }
    }
  } catch (error) {
    if (error instanceof ApiError && (error.status === 429 || error.status === 503 || error.code === "banned")) {
      const blocked = error.code === "temporarily_blocked" || error.code === "banned";
      const seconds = Math.min(86_400, Math.max(1, error.retryAfter ?? (blocked ? 900 : 5)));
      artistPause = { until: Date.now() + seconds * 1000, error };
    }
    for (const job of queue.jobs.values()) job.reject(error);
  } finally {
    if (artistQueue === queue) artistQueue = undefined;
  }
}

async function artistsMeta(names: string[]) {
  if (artistPause && artistPause.until > Date.now()) throw artistPause.error;
  artistPause = undefined;
  const auth = optionalAuth?.();
  if (!artistQueue || artistQueue.auth !== auth || artistQueue.saver !== dataSaverHeader) {
    artistQueue = { auth, saver: dataSaverHeader, jobs: new Map() };
    void drainArtists(artistQueue);
  }
  const jobs = artistQueue.jobs;
  const results = new Set<ArtistJob["result"]>();
  for (const raw of names) {
    const name = raw.trim();
    if (!name) continue;
    const key = name.toLowerCase();
    let job = jobs.get(key);
    if (!job) {
      let resolve!: ArtistJob["resolve"], reject!: ArtistJob["reject"];
      const result = new Promise<ArtistMetaItem | undefined>((ok, fail) => { resolve = ok; reject = fail; });
      job = { name, result, resolve, reject };
      jobs.set(key, job);
    }
    results.add(job.result);
  }
  return { items: (await Promise.all(results)).filter((item): item is ArtistMetaItem => !!item) };
}

export const server = {
  health: (signal?: AbortSignal) => getJson<HealthResponse>("/v1/health", {}, signal, undefined, false),

  /** `/v1/search?q=` NDJSON: calls `onEvent` for every line until `done`. */
  async search(q: string, page: number, onEvent: (e: SearchEvent) => void, signal?: AbortSignal): Promise<void> {
    const r = await fetch(`${BASE}/v1/search?${new URLSearchParams({ q, page: String(page) })}`, { headers: headers(false, optionalAuth?.()), signal, credentials: "omit" });
    if (!r.ok) return fail(r);
    const reader = r.body?.getReader();
    if (!reader) {
      for (const line of (await r.text()).split("\n")) if (line.trim()) onEvent(JSON.parse(line));
      return;
    }
    const dec = new TextDecoder();
    let buf = "";
    for (;;) {
      const { value, done } = await reader.read();
      if (value) buf += dec.decode(value, { stream: true });
      let nl: number;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, nl).trim();
        buf = buf.slice(nl + 1);
        if (!line) continue;
        try { onEvent(JSON.parse(line) as SearchEvent); } catch { /* a broken line: skip it */ }
      }
      if (done) break;
    }
    if (buf.trim()) { try { onEvent(JSON.parse(buf) as SearchEvent); } catch { /* ignore */ } }
  },

  resolve: (track: Track, priority: ProviderId[], youtubeOnly = false, queueCheck = false) =>
    sendJson<ResolveResponse>("POST", "/v1/resolve?direct=1", {
      track: wireTrack(track),
      priority,
      youtube_only: youtubeOnly,
      ...(queueCheck ? { queue_check: true } : {}),
    }),

  trackArtists: (ids: number[]) =>
    sendJson<Record<string, string>>("POST", "/v1/tracks/artists", ids),
  tracksAvailability: (tracks: { key: string; title: string; artist: string }[]) =>
    sendJson<{ unavailable: string[] }>("POST", "/v1/tracks/availability", { tracks }),

  reportTrackUnavailable: (track: Track, unavailable: boolean, reason?: string) =>
    sendJson<{ unavailable: boolean }>("POST", "/v1/tracks/unavailable", {
      track: wireTrack(track),
      unavailable,
      ...(reason ? { reason } : {}),
    }),

  matchAlternatives: (track: Track, query: string | null, priority: ProviderId[]) =>
    sendJson<import("./types").MatchAlternativesResponse>("POST", "/v1/match/alternatives?direct=1", {
      track: wireTrack(track),
      ...(query ? { query } : {}),
      priority,
    }),

  reportWrongMatch: (track: Track, chosen: Track, wrongProvider?: ProviderId | null, wrongId?: string | null) =>
    sendJson<import("./types").WrongMatchReportResponse>("POST", "/v1/match/report", {
      track: wireTrack(track),
      chosen: wireTrack(chosen),
      ...(wrongProvider ? { wrong_provider: wrongProvider } : {}),
      ...(wrongId ? { wrong_id: wrongId } : {}),
    }),

  videoSearch: (track: Track, query?: string | null) => {
    const qs = new URLSearchParams();
    if (query?.trim()) qs.set("q", query.trim());
    if (track.artist.trim()) qs.set("artist", track.artist.trim());
    if (track.title.trim()) qs.set("title", track.title.trim());
    return getJson<import("./types").VideoSearchResponse>(`/v1/video/search?${qs.toString()}`);
  },

  youtubeAudio: async (token: string, id: string, quality: string, signal: AbortSignal) => {
    const path = "/v1/audio/youtube/" + encodeURIComponent(id) + "?quality=" + encodeURIComponent(quality);
    const r = await fetch(BASE + path, { signal, headers: headers(false, token), credentials: "omit", redirect: "error", cache: "no-store" });
    if (!r.ok) return fail(r);
    return r.blob();
  },

  videoResolve: async (id: string, token: string) => {
    const res = await getJson<import("./types").VideoResolveResponse>(`/v1/video/resolve?player=1&id=${encodeURIComponent(id)}`, {}, undefined, token);
    const abs = (u: string) => (u.startsWith("/") ? `${serverOrigin()}${u}` : u);
    return {
      ...res,
      url: abs(res.url),
      audio_url: res.audio_url ? abs(res.audio_url) : res.audio_url,
      qualities: res.qualities?.map((q) => ({
        ...q,
        url: abs(q.url),
        audio_url: q.audio_url ? abs(q.audio_url) : q.audio_url,
      })),
    };
  },

  cover: (track: Track) =>
    sendJson<{ url?: string | null; low_url?: string | null; medium_url?: string | null; album?: string | null }>("POST", "/v1/cover", wireTrack(track)),

  async lyrics(t: Track): Promise<LyricsResponse | null> {
    try {
      return await getJson<LyricsResponse>("/v1/lyrics", { title: t.title, artist: t.artist, album: t.album, duration: t.duration_ms ? Math.round(t.duration_ms / 1000) : undefined });
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) return null;
      throw e;
    }
  },

  similar: (artist: string, title: string) => getJson<{ tracks: Track[] }>("/v1/similar", { artist, title }).then((r) => r.tracks ?? []),

  /** The first 100 songs of a playlist link; `next_offset` is set when it is longer. */
  importList: (url: string) =>
    sendJson<{ name: string; tracks: Track[]; next_offset?: number | null; cover?: string | null }>("POST", "/v1/import/spotify", { url, offset: 0 }),

  /** Popular songs right now (Deezer's public chart). Empty on servers without `/v1/chart`. */
  chart: () => getJson<{ tracks: Track[] }>("/v1/chart").then((r) => r.tracks ?? [], () => [] as Track[]),

  /** Most saved and most played songs across all Glyph listeners. */
  communityCharts: (limit = 20) =>
    getJson<{ most_liked?: Track[]; most_played?: Track[]; hot?: Track[]; stats?: ChartStats }>("/v1/community/charts", { limit }).then(
      (r) => ({ stats: r.stats, hot: r.hot ?? [], most_liked: r.most_liked ?? [], most_played: r.most_played ?? [] }),
      () => ({ stats: undefined, hot: [] as Track[], most_liked: [] as Track[], most_played: [] as Track[] }),
    ),

  playlistSaves: (keys: string[], on?: boolean, token?: string) =>
    sendJson<Record<string, number>>("POST", "/v1/playlists/saves", { keys, on }, token, undefined, false),
  playlistCheckFeedback: (keys: string[], vote?: number, token?: string) =>
    sendJson<Record<string, { rank: number; mine: number }>>("POST", "/v1/community/playlist-check", { keys, vote }, token, undefined, false),

  /** Record or remove a like for community charts. */
  setCommunityLike: (track: Track, on: boolean) =>
    sendJson<Record<string, never>>("POST", "/v1/community/like", { track, on }),

  /** Sync the caller's liked songs for community charts. */
  syncCommunityLikes: (tracks: Track[]) =>
    sendJson<{ count: number }>("POST", "/v1/community/likes", { tracks }),

  /** Record a listen for community charts. */
  recordCommunityPlay: (track: Track) =>
    sendJson<Record<string, never>>("POST", "/v1/community/play", { track }),

  /** Remove the caller's counted likes and plays from community charts (opt-out). */
  clearCommunityData: () =>
    sendJson<Record<string, never>>("POST", "/v1/community/clear", {}),

  /** Record anonymous satisfied-listen / early-skip feedback for a search result. */
  recordSearchPick: (query: string, track: Track, listened_ms: number, duration_ms: number | null, skipped: boolean) =>
    sendJson<{ recorded: boolean }>("POST", "/v1/search/pick", {
      query,
      track,
      listened_ms,
      ...(duration_ms != null ? { duration_ms } : {}),
      skipped,
    }),

  /** Look up normalized artist metadata (bio, photo, banner, fans, etc.) cached on the server. */
  artist: (name: string, lang = "en") =>
    getJson<ServerArtistResponse>("/v1/artist", { name, lang }),

  /** Record or remove a Glyph follow for one artist so it counts toward fans. */
  setArtistFollow: (name: string, on: boolean) =>
    sendJson<{ glyph_fans: number }>("POST", "/v1/artist/follow", { name, on }),

  /** Sync the caller's followed artists list to the server for fan counting. */
  syncArtistFollows: (names: string[]) =>
    sendJson<{ count: number }>("POST", "/v1/artist/follows", { names }),

  /** Batch service-based verification + portrait URLs for multiple artists. */
  artistsMeta,

  tasteTags: (artists: string[]) =>
    sendJson<{ items: { artist: string; genres?: string[]; moods?: string[]; eras?: string[]; tags?: string[]; similar?: string[] }[] }>(
      "POST",
      "/v1/taste/tags",
      { artists },
    ),

  tasteCollab: (req: {
    positive: { artist: string; weight: number; recent_weight?: number }[];
    negative: string[];
    avoided_tags: string[];
    genre_scores?: { tag: string; score: number }[];
    mood_scores?: { tag: string; score: number }[];
    session_pairs?: [string, string][];
    limit?: number;
    contribute?: boolean;
  }) =>
    sendJson<{ recommendations: import("./types").CollabArtistRec[]; contributors: number; model_ready: boolean }>(
      "POST",
      "/v1/taste/collab",
      req,
    ),

  tasteRecommend: (req: Record<string, unknown>) =>
    sendJson<import("./types").TasteRecommendResponse>("POST", "/v1/taste/recommend", req),

  tasteTheme: (req: Record<string, unknown>, signal?: AbortSignal) =>
    sendJson<import("./types").TasteThemeResponse>("POST", "/v1/taste/theme", req, undefined, signal),

  tasteOnboarding: () =>
    getJson<import("./types").OnboardingCatalogResponse>("/v1/taste/onboarding"),

  // ---- Account & Auth ----
  loginStart: (device_name: string, platform: string, pake?: string) =>
    signInCall(() => sendJson<LoginStartResponse>("POST", "/v1/account/login/start", { device_name, platform, ...(pake ? { pake } : {}) }, undefined, undefined, false), true),

  loginPoll: (login_id: string, poll_secret: string) =>
    sendJson<LoginPollResponse>("POST", "/v1/account/login/poll", { login_id, poll_secret }, undefined, undefined, false),

  tokenRefresh: (refresh_token: string) =>
    signInCall(() => sendJson<AccountSession>("POST", "/v1/account/token/refresh", { refresh_token }, undefined, undefined, false), false),

  passwordSalt: (handle: string) =>
    signInCall(() => getJson<{ salt: string }>(`/v1/account/password/salt/${encodeURIComponent(handle)}`, {}, undefined, undefined, false), true),

  passwordRegister: (req: { handle: string; salt: string; key: string; device_name: string; platform: string }) =>
    sendJson<{ session: AccountSession; recovery_code: string } | AccountSession>("POST", "/v1/account/password/register", req, undefined, undefined, false),

  passwordLogin: (req: { handle: string; key: string; device_name: string; platform: string }) =>
    signInCall(() => sendJson<AccountSession>("POST", "/v1/account/password/login", req, undefined, undefined, false), false),

  passwordCheck: (token: string, key: string) =>
    sendJson<void>("POST", "/v1/account/password/check", { key }, token),

  passwordSet: (token: string, req: { salt: string; key: string }) =>
    sendJson<AccountInfo>("PUT", "/v1/account/password", req, token),

  passkeyLink: (token: string) =>
    sendJson<{ url: string; expires_in_s: number }>("POST", "/v1/account/passkey/link", {}, token),

  accountGet: (token: string) =>
    getJson<AccountInfo>("/v1/account", {}, undefined, token),

  accountPatch: (token: string, handle: string) =>
    sendJson<AccountInfo>("PATCH", "/v1/account", { handle }, token),

  accountDelete: (token: string) =>
    sendJson<{ ok: boolean }>("DELETE", "/v1/account", undefined, token),

  loginApprove: (token: string, code: string) =>
    sendJson<{ ok: boolean; pake?: string | null }>("POST", "/v1/account/login/approve", { code }, token),

  accountRedeem: (token: string, code: string) =>
    sendJson<{ tier: number; total_cents: number; badges: string[] }>("POST", "/v1/account/redeem", { code }, token),

  recoveryCode: (token: string) =>
    sendJson<{ recovery_code: string }>("POST", "/v1/account/recovery_code", {}, token),

  devicesList: (token: string) =>
    getJson<{ devices: DeviceInfo[]; limit: number }>("/v1/devices", {}, undefined, token),

  deviceRemove: (token: string, id: string) =>
    sendJson<{ ok: boolean }>("DELETE", `/v1/devices/${encodeURIComponent(id)}`, undefined, token),

  deviceSignOut: (token: string) =>
    sendJson<{ ok: boolean }>("POST", "/v1/devices/self/signout", {}, token),

  deviceSignOutAll: (token: string) =>
    sendJson<{ ok: boolean }>("POST", "/v1/devices/all/signout", {}, token),

  playbackPoll: (token: string, state: PlaybackStateWire) =>
    sendJson<PlaybackPollResponse>(
      "POST",
      "/v1/devices/playback/poll",
      { ...state, track: state.track ? wireTrack(state.track) : null },
      token,
    ),

  playbackCommand: (token: string, body: { target: string; command: Record<string, unknown> }, confirm = true) =>
    sendJson<{ id?: string | null }>(
      "POST",
      confirm ? "/v1/devices/playback/command?confirm=1" : "/v1/devices/playback/command",
      body,
      token,
    ),

  playbackReceipt: (token: string, id: string) =>
    sendJson<PlaybackReceipt>("POST", "/v1/devices/playback/receipt", { id, done: false, error: null }, token),

  playbackAck: (token: string, receipt: { id: string; done: boolean; error?: string | null }) =>
    sendJson<void>("POST", "/v1/devices/playback/ack", receipt, token),

  playbackLiveTicket: (token: string) =>
    sendJson<{ ticket: string }>("POST", "/v1/devices/playback/live/ticket", {}, token),

  playbackLiveUrl: (ticket: string) => {
    const wsOrigin = serverOrigin().replace(/^https:\/\//i, "wss://").replace(/^http:\/\//i, "ws://");
    return `${wsOrigin}/v1/devices/playback/live?ticket=${encodeURIComponent(ticket)}`;
  },

  // ---- Sync ----
  syncPull: (token: string, since: number, limit = 1000) =>
    getJson<SyncPullResponse>("/v1/sync/pull", { since, limit }, undefined, token),

  syncPush: (token: string, items: SyncItem[]) =>
    sendJson<SyncPushResponse>("POST", "/v1/sync/push", { items }, token),

  // ---- Profile ----
  profileSettingsGet: (token: string) =>
    getJson<ProfileSettingsWire>("/v1/profile", {}, undefined, token),

  profileSettingsPatch: (token: string, patch: { display_name?: string; setup_done?: boolean; public?: boolean; show_recent?: boolean; show_top?: boolean; show_now?: boolean; show_artists?: boolean; taste_match?: TasteMatchAudience; follow_requests?: boolean; playlists?: string[]; sections?: string[]; links?: ProfileLink[]; color?: string }) =>
    sendJson<ProfileSettingsWire>("PATCH", "/v1/profile", patch, token),

  async profilePutImage(token: string, kind: "avatar" | "banner", mime: string, bytes: Uint8Array): Promise<{ sha?: string; avatar?: string; banner?: string }> {
    const r = await fetch(`${BASE}/v1/profile/${kind}`, {
      method: "PUT",
      headers: { ...headers(false, token), "content-type": mime || "image/jpeg" },
      body: bytes as BufferSource,
      credentials: "omit",
    });
    if (!r.ok) return fail(r);
    return r.json();
  },

  /** The admin API (`/admin/v1/<path>`) with an app sign-in (admins only). */
  admin: (token: string, method: "GET" | "POST" | "PUT", path: string, body?: unknown) =>
    method === "GET"
      ? getJson<unknown>(`/admin/v1/${path}`, {}, undefined, token, false)
      : sendJson<unknown>(method, `/admin/v1/${path}`, body ?? {}, token, undefined, false),

  accountStorage: (token: string) =>
    getJson<{ used_bytes: number; limit_bytes: number }>("/v1/account/storage", {}, undefined, token),

  // ---- Collaborative playlists + playlist search ----
  collabList: (token: string) => getJson<CollabList>("/v1/collab", {}, undefined, token),

  collabGet: (token: string, handle: string, id: string) =>
    getJson<CollabPlaylist>(`/v1/collab/${encodeURIComponent(handle)}/${encodeURIComponent(id)}`, {}, undefined, token),

  collabEdit: (token: string, handle: string, id: string, body: { add?: Track[]; remove?: string[]; name?: string; order?: string[] }) =>
    sendJson<CollabPlaylist>("POST", `/v1/collab/${encodeURIComponent(handle)}/${encodeURIComponent(id)}/edit`, body, token),

  /** With `handle`: a direct invite (`{}`); without: the open link `{ code, url }`. */
  collabInvite: (token: string, handle: string, id: string, body: { handle?: string; name?: string }) =>
    sendJson<{ code?: string; url?: string }>("POST", `/v1/collab/${encodeURIComponent(handle)}/${encodeURIComponent(id)}/invite`, body, token),

  collabRevokeLink: (token: string, handle: string, id: string) =>
    sendJson<void>("DELETE", `/v1/collab/${encodeURIComponent(handle)}/${encodeURIComponent(id)}/invite`, undefined, token),

  collabRemoveMember: (token: string, handle: string, id: string, member: string) =>
    sendJson<void>("DELETE", `/v1/collab/${encodeURIComponent(handle)}/${encodeURIComponent(id)}/members/${encodeURIComponent(member.replace(/^@/, ""))}`, undefined, token),

  collabInviteInfo: (token: string, code: string) =>
    getJson<InviteInfo>(`/v1/collab/invites/${encodeURIComponent(code)}`, {}, undefined, token),

  collabAccept: (token: string, code: string) =>
    sendJson<CollabSummary>("POST", `/v1/collab/invites/${encodeURIComponent(code)}`, {}, token),

  collabDecline: (token: string, code: string) =>
    sendJson<void>("DELETE", `/v1/collab/invites/${encodeURIComponent(code)}`, undefined, token),

  deezerPlaylists: async (query: string, id?: string) => {
    if (!id) return getJson<import("./types").DeezerPlaylist[]>("/v1/search/playlists", { q: query });
    if (!/^[0-9]+$/.test(id)) throw new Error("invalid playlist id");
    const tracks: Track[] = [];
    let offset = 0;
    for (;;) {
      const page = await sendJson<{ tracks: Track[]; next_offset?: number | null }>("POST", "/v1/import/spotify", {
        url: "https://www.deezer.com/playlist/" + id, offset,
      });
      tracks.push(...page.tracks);
      if (page.next_offset == null) return tracks;
      if (page.next_offset <= offset || page.next_offset >= 50000) throw new Error("invalid playlist offset");
      offset = page.next_offset;
    }
  },

  playlistSearch: (token: string | undefined, q: string) =>
    getJson<PublicSearch>("/v1/playlists/search", { q }, undefined, token),

  profileDeleteImage: (token: string, kind: "avatar" | "banner") =>
    sendJson<void>("DELETE", `/v1/profile/${kind}`, undefined, token),

  /** A short link to a Taste Match picture (PNG). */
  shareMatch: async (token: string, withHandle: string, score: number, png: Uint8Array) => {
    const q = new URLSearchParams({ with: withHandle.replace(/^@/, ""), score: String(Math.round(score)) });
    const r = await fetch(`${BASE}/v1/share/match?${q}`, {
      method: "PUT",
      headers: { ...headers(false, token), "content-type": "image/png" },
      body: png as BufferSource,
      credentials: "omit",
    });
    if (!r.ok) return fail(r);
    return ((await r.json()) as { url: string }).url;
  },

  profilePutTop: (token: string, tracks: Track[], match_summary?: MatchSummary) =>
    sendJson<void>("PUT", "/v1/profile/top", { tracks: tracks.map(wireTrack), match_summary }, token),

  profilePutRecent: (token: string, tracks: Track[]) =>
    sendJson<void>("PUT", "/v1/profile/recent", { tracks: tracks.slice(0, 20).map(wireTrack) }, token),

  publicProfile: (handle: string, token?: string) =>
    getJson<PublicProfile>(`/v1/profiles/${encodeURIComponent(handle.replace(/^@/, ""))}`, {}, undefined, token),

  /** A website's small icon via the server (it fetches it, so the site never sees the viewer). Null: 404 (no icon). Throws on transient errors. */
  async favicon(host: string, token: string): Promise<Blob | null> {
    const r = await fetch(`${BASE}/v1/favicon?host=${encodeURIComponent(host)}`, { headers: headers(false, token), credentials: "omit" });
    if (r.status === 404) return null;
    if (!r.ok) throw new Error(`favicon ${r.status}`);
    return r.blob();
  },

  profileBlock: (handle: string, on: boolean, token: string) =>
    sendJson<void>(on ? "PUT" : "DELETE", `/v1/profiles/${encodeURIComponent(handle.replace(/^@/, ""))}/block`, undefined, token),

  profileActivity: (token: string) => getJson("/v1/profile/activity", {}, undefined, token),

  profileDiscover: (targets: unknown, token: string) =>
    sendJson<DiscoveredProfile[]>("POST", "/v1/profile/discover", targets, token),

  followRequests: (token: string) =>
    getJson<{ incoming: FollowRequestWire[]; sent: FollowRequestWire[] }>("/v1/profile/requests", {}, undefined, token),

  followRequestAnswer: (handle: string, accept: boolean, token: string) =>
    sendJson<void>(accept ? "PUT" : "DELETE", `/v1/profile/requests/${encodeURIComponent(handle.replace(/^@/, ""))}`, undefined, token),

  profileFollow: (handle: string, on: boolean, token: string) =>
    sendJson<{ followers: number; following: number; follows: boolean; requested?: boolean; can_match?: boolean; match_percent?: number | null }>(on ? "PUT" : "DELETE", `/v1/profiles/${encodeURIComponent(handle.replace(/^@/, ""))}/follow`, undefined, token),

  publicProfilePlaylist: (handle: string, id: string, token?: string) =>
    getJson<PublicPlaylistFull>(`/v1/profiles/${encodeURIComponent(handle.replace(/^@/, ""))}/playlists/${encodeURIComponent(id)}`, {}, undefined, token),

  // An <img> cannot send the viewer's Authorization header. Keep the token
  // out of the URL and return image data only after the access check.
  async profileImageUrl(handle: string, sha: string | null | undefined, token?: string): Promise<string | null> {
    if (!sha) return null;
    try {
      const url = `${BASE}/v1/profiles/${encodeURIComponent(handle.replace(/^@/, ""))}/images/${encodeURIComponent(sha)}`;
      const r = await fetch(url, { headers: headers(false, token), credentials: "omit", redirect: "error", cache: "no-store" });
      if (!r.ok) return null;
      const blob = await r.blob();
      if (!/^image\/(webp|jpeg|png)$/.test(blob.type)) return null;
      return await new Promise<string | null>((resolve) => {
        const reader = new FileReader();
        reader.onloadend = () => resolve(typeof reader.result === "string" ? reader.result : null);
        reader.readAsDataURL(blob);
      });
    } catch { return null; }
  },

  // ---- Share ----
  /** Short link for a share code (needs an account, like the app). */
  /** `cover`: sha256 of a picture sent with `syncCoverPut`; `color`: `#rrggbb`. Both style the link card. */
  shareCreate: (req: { code: string; name: string; songs: number; kind: "song" | "track" | "playlist" | "album"; cover?: string; color?: string }, token?: string) =>
    sendJson<{ id: string; url: string }>("POST", "/v1/share", req, token),

  /** `PUT /v1/sync/covers/<sha256>`: a playlist picture (max 512 KB). */
  async syncCoverPut(token: string, sha: string, mime: string, bytes: Uint8Array): Promise<void> {
    const r = await fetch(`${BASE}/v1/sync/covers/${encodeURIComponent(sha)}`, {
      method: "PUT",
      headers: { ...headers(false, token), "content-type": mime || "image/jpeg" },
      body: bytes as BufferSource,
      credentials: "omit",
    });
    if (!r.ok) return fail(r);
  },

  shareGet: (id: string) =>
    getJson<SharedItem>(`/v1/share/${encodeURIComponent(id)}`),

  // ---- MCP Relay ----
  mcpToken: (token: string, name?: string) =>
    sendJson<{ token: string; url: string; session_id?: string }>("POST", "/v1/mcp/token", { name: name?.trim() || undefined }, token),

  mcpSessions: (token: string) =>
    getJson<McpSession[]>("/v1/mcp/sessions", {}, undefined, token),

  mcpRenameSession: (token: string, id: string, name: string) =>
    sendJson<McpSession>("PATCH", `/v1/mcp/sessions/${encodeURIComponent(id)}`, { name }, token),

  mcpRevokeSession: (token: string, id: string) =>
    sendJson<void>("DELETE", `/v1/mcp/sessions/${encodeURIComponent(id)}`, undefined, token),

  mcpClaimOAuth: (token: string, id: string) =>
    sendJson<McpApproval>("POST", "/v1/mcp/oauth/claim", { id }, token),

  mcpAccess: (token: string) =>
    getJson<{ access: Record<string, "none" | "read" | "write"> | null; enabled?: boolean | null; updated_at?: number | null }>("/v1/mcp/access", {}, undefined, token),

  // Only the areas named change (the web player has no plugins area), plus optional `enabled`.
  mcpSetAccess: (token: string, body: Record<string, "none" | "read" | "write" | boolean>) =>
    sendJson<{ access: Record<string, "none" | "read" | "write"> | null; enabled?: boolean | null; updated_at?: number | null }>("PUT", "/v1/mcp/access", body, token),

  mcpPull: (token: string, signal?: AbortSignal, seen?: string[]) =>
    getJson<McpPullResponse>(
      "/v1/mcp/pull",
      { platform: "web", plugins: "0", pending: "1", ...(seen?.length ? { seen: seen.join(",") } : {}) },
      signal,
      token,
    ),

  mcpApprove: (token: string, req: { id: string; allow: boolean }) =>
    sendJson<void>("POST", "/v1/mcp/approve", req, token),

  mcpResult: (token: string, req: { id: string; result: unknown }) =>
    sendJson<void>("POST", "/v1/mcp/result", req, token),
};

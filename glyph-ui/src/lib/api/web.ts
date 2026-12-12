// Web backend: Glyph in a plain browser at glyph.my/web, no install. Search,
// resolve, lyrics, radio and the chart come from glyph-server's public /v1
// API (web-server.ts); sound plays straight from the provider (web-player.ts),
// never through the server. Settings, library, queue and recent lists stay in
// this browser (web-store.ts). What a browser cannot do (downloads, local
// files, yt-dlp, Cast / AirPlay / DLNA, MPD, Discord, plugins, autostart,
// tray) is hidden in the UI (lib/web.ts `appOnly`); its commands answer
// harmlessly here. Commands follow the lists at the top of demo.ts and
// demo/*.ts.
import { exportTaste, importTaste } from "./web-taste-sync";
import type { Backend } from "./backend";
import type { StatsRange } from "../pages/stats/types";
import type {
  ArtistInfo, ArtistMetaItem, ArtistPage, BackendEvents, BackendState, Config, DailyMix, HomeFeeds, HomeTop, Library, ListKey, Lyrics, PlayerState, ProviderId, QueueState,
  Rating, RecentItem, Release, ReleaseKind, SearchResults, Snapshot, TasteThemeResponse, Track,
} from "./types";
import { PROVIDER_NAME, isYoutubeCover, primaryArtist, rating as trackRating, sameList, trackKey } from "./types";
import { WebAccountManager } from "./web-account";
import { DISCORD_APP_ID, WebDiscordGateway, clearWebDiscordToken, loadWebDiscordToken, saveWebDiscordToken } from "./web-discord";
import { WebConnectManager } from "./web-connect";
import { WebMcpManager } from "./web-mcp";
import { ApiError, server, serverOrigin, setServerDataSaver, type PlaybackCommandWire, type PlaybackSource, type SearchEvent } from "./web-server";
import { installId } from "./web-store";
import { highQualityUrl, lowBannerUrl, lowQualityUrl, mediumBannerUrl, mediumQualityUrl } from "../images";
import { PREFIX as SHARE_PREFIX, decodeShare, encodeShare, shareLinkId } from "./share-code";
import { css, themeColors } from "../theme";
import { SETTINGS_FILE_NAME, applySharedSettings, decodeSettings, encodeSettings, isSettingsCode, settingsToJson } from "./settings-share";
import { WebEngine, serverAudio } from "./web-player";
import { WebStats } from "./web-stats";
import {
  buildLocalDailyMixes,
  buildLocalThemeMix,
  buildServerRecommendPayload,
  clearThemeMixCache,
  forgetSavedMixes,
  settleMixes,
  THEME_MIX_ENOUGH,
  computeTasteProfile,
  detectVersions,
  emptyTasteStore,
  extractWebTheme,
  fallbackOnboardingCatalog,
  filterMixTracks,
  mixesForQuery,
  recordWebSessionEvent,
  storeThemeMix,
  themeEntryFresh,
  todayDateKey,
  type LocalTasteStore,
  type WebMixTheme,
} from "./web-taste";
import { cancelSoon, load, loadBig, save, saveSoon } from "./web-store";
import { bgAdd, bgList, bgRemove } from "./bg-store";
import { webPluginHandlers } from "./web-plugins";
import { filterTrackByEnabled } from "../settings/sources";
import { folderHandlers } from "../folders";
import { fuzzyMatchText, splitArtistQuery, splitMatchScore } from "../fuzzy";

interface WebPlaybackSession {
  queue: QueueState;
  position: number;
  duration: number | null;
  track_key: string | null;
  listened_ms: number;
  counted_play: boolean;
  saved_at: number;
  /** The list, album or mix the queue was started from (Recently played, "Playing from"). */
  playing_from?: ListKey | null;
}

const playbackStorageKey = (accountId: string | null) =>
  accountId ? `playback.${accountId}` : "playback.guest";

type Handler = (a: Record<string, any>) => unknown;

/** Sources a browser can play: streams and previews, YouTube in its own player. */
const WEB_SOURCES: ProviderId[] = ["audius", "jamendo", "archive", "youtube"];
const VERSION = String(import.meta.env.VITE_GLYPH_VERSION ?? "0.0.0");
const HOME_TTL = 10 * 60_000;

export function webConfig(): Config {
  return {
    server_url: "", language: "", keys: {},
    providers: { local_search: false, youtube_mode: "server", youtube_only: false, enabled: ["audius", "jamendo", "archive", "soundcloud", "youtube", "deezer"], priority: ["audius", "jamendo", "archive", "youtube"], extractor: "none" },
    visuals: { intensity: 0.8, music_reactivity: 1, ascii_covers: false, startup_animation: false, ascii_effects: true, theme: "glyph", throttle_unfocused: true, glow_shape: "", performance_mode: false, render_mode: "", gpu_blocked: false },
    updates: { repo: "glyphmusic/apps", check_on_start: false, auto_install: false, channel: "stable" },
    audio: { crossfade_s: 0, quality: "auto", download_quality: "high", download_parallelism: 3, download_adaptive: true, level: "normal", normalize: false, hide_explicit: false, channels: "stereo", eq_enabled: false, eq_preset: "flat", eq_gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], eq_user_presets: [], eq_bass_db: 0, eq_headroom_db: 0, output_device: null },
    storage: { cache_limit_mb: 0, data_saver: false, download_dir: null },
    integrations: { discord_presence: false, discord_jam_invite: false, discord_client_id: "", discord_relay: true, discord_desktop_mode: "local", discord_mobile_mode: "relay", discord_sync_token: false },
    sharing: { glyph_links: true, community_charts: true, profile_sections: ["playlists", "top", "recent"] },
    player: { volume: 0.8, shuffle: false, repeat: "off", show_queue: false, mini_on_top: false, mini_large: false },
    playback: { shuffle: "smart", skip_unplayable: true, patient_search: false },
    lists: { sort: {} },
    stats: { enabled: true },
    taste: { enabled: true, server_collab: true, metadata_enrichment: true },
    mcp: { enabled: false, mode: "server", port: 0, token: "", access: { playback: "write", library: "read", stats: "none", settings: "write" } },
    mpd: { enabled: false, address: "" },
    devices: { discovery: false },
    plugins: { auto_update: false, skip_install_warning: false, sort: "stars", disabled: [] },
    desktop: { autostart: false, start_in_tray: false },
    ui: { wheel_seek_s: 5, wheel_volume_pct: 5, np_download: false, np_lyrics: true, np_lyric_line: true, np_cover_color: true, np_cover_bg: true, np_bg: "cover", list_glow: true, shake_feedback: true, keys: {}, reveal_downloads: false, text_scale: 1, recommendations: true, font: "figtree", icon_style: "filled" },
    local: { folders: [] },
  };
}

// Found cover addresses, kept across reloads (Home and lists show them at
// once instead of loading each cover again through the server).
const COVER_KEEP_MS = 7 * 24 * 3600_000;
function loadCoverUrls(): [string, { url: string | null; expiresAt: number }][] {
  const saved = load<[string, string, number][]>("cover_urls") ?? [];
  const now = Date.now();
  return Array.isArray(saved) ? saved.filter((e) => Array.isArray(e) && e[2] > now).map(([k, url, at]) => [k, { url, expiresAt: at }]) : [];
}
let coverSaveTimer = 0;
function saveCoverUrlsSoon(m: Map<string, { url: string | null; expiresAt: number }>) {
  clearTimeout(coverSaveTimer);
  coverSaveTimer = window.setTimeout(() => {
    const out: [string, string, number][] = [];
    for (const [k, v] of m) if (v.url) out.push([k, v.url, v.expiresAt]);
    save("cover_urls", out.slice(-400));
  }, 1500);
}

const ARTIST_META_TTL_MS = 14 * 24 * 3600_000;
function loadWebArtistMeta(): [string, ArtistMetaItem & { savedAt?: number }][] {
  const saved = load<[string, ArtistMetaItem & { savedAt?: number }][]>("artist_meta_v2") ?? [];
  const now = Date.now();
  return Array.isArray(saved)
    ? saved.filter((e) => Array.isArray(e) && typeof e[0] === "string" && e[1] && (!e[1].savedAt || now - e[1].savedAt < ARTIST_META_TTL_MS))
    : [];
}
let artistMetaSaveTimer = 0;
function saveWebArtistMetaSoon(m: Map<string, ArtistMetaItem & { savedAt?: number }>) {
  clearTimeout(artistMetaSaveTimer);
  artistMetaSaveTimer = window.setTimeout(() => {
    const now = Date.now();
    const out: [string, ArtistMetaItem & { savedAt?: number }][] = [];
    for (const [k, v] of m) {
      if (typeof v.verified === "boolean" && (!v.savedAt || now - v.savedAt < ARTIST_META_TTL_MS)) {
        out.push([k, v]);
      }
    }
    save("artist_meta_v2", out.slice(-1500));
  }, 1000);
}

const emptyLibrary = (): Library => ({ liked: [], recent: [], playlists: [], saved_albums: [], pinned: [], recent_lists: [], followed: [], downloads: [], search_history: [], hidden_sidebar: [] });

/** Deep copy, like Tauri's JSON bridge: the UI never holds our objects. */
const wire = <T>(v: T): T => (v === undefined ? v : (JSON.parse(JSON.stringify(v)) as T));
const norm = (s: string) => s.trim().toLowerCase();
const normAmp = (s: string) => s.replace(/&/g, " and ").trim().toLowerCase().replace(/\s+/g, " ");

function webTrackScore(t: Track, query: string): number {
  const q = normAmp(query);
  const title = normAmp(t.title);
  const artist = normAmp(t.artist);
  let s = 0;
  if (title === q) s += 3.0;
  else if (title.startsWith(q)) s += 2.0;
  else if (title.includes(q)) s += 1.2;
  if (artist === q) s += 2.5;
  else if (artist && (artist.includes(q) || q.includes(artist))) s += 1.0;
  const pop = t.popularity ?? 0;
  if (pop > 0) s += (Math.min(pop, 100) / 100) * (s > 0 ? 1.4 : 0.4);
  const srcs = [t.source, ...Object.keys(t.external_ids ?? {})];
  if (srcs.length >= 2) s += 0.25;
  if (t.source === "youtube" && !srcs.includes("deezer") && !srcs.includes("spotify")) {
    const extra = t.title.length - Math.max(query.length, 38);
    if (t.title.length > 52 && extra > 12) s -= Math.min((extra - 12) * 0.045, 2.0);
    const tl = t.title.toLowerCase(), ql = query.toLowerCase();
    if (/(reaction|reacts to|review|tutorial|how to|podcast|interview|full album|1 hour|10 hours|compilation|mashup|behind the scenes|vlog|explained|gameplay|amv|#shorts|type beat|karaoke)/.test(tl) && !ql.includes("mix") && !ql.includes("album")) {
      s -= 1.6;
    }
    if ((t.duration_ms ?? 0) > 600_000 && !/(mix|album|set|hour|live|concert|podcast)/.test(ql)) s -= 1.5;
  }
  return s;
}
const shuffled = <T>(a: T[]) => { const b = [...a]; for (let i = b.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [b[i], b[j]] = [b[j], b[i]]; } return b; };

function mergeRating(a: Rating, b: Rating): Rating {
  if (a === "explicit" || b === "explicit") return "explicit";
  if (a === "clean" || b === "clean") return "clean";
  return "unknown";
}

/** Same song from several providers: one row, all ids kept (dedupe::merge). */
function mergeInto(list: Track[], add: Track[]): Track[] {
  const at = new Map(list.map((t, i) => [trackKey(t), i]));
  for (const t of add) {
    const k = trackKey(t);
    const i = at.get(k);
    if (i == null) { at.set(k, list.length); list.push(t); continue; }
    const cur = list[i];
    const mergedRating = mergeRating(trackRating(cur), trackRating(t));
    const ids = { ...(t.external_ids ?? {}), ...(cur.external_ids ?? {}) };
    if (t.source !== cur.source) ids[t.source] = t.id;
    const cover_url = (!cur.cover_url || (isYoutubeCover(cur.cover_url) && t.cover_url && !isYoutubeCover(t.cover_url)))
      ? (t.cover_url ?? cur.cover_url)
      : cur.cover_url;
    list[i] = {
      ...cur,
      external_ids: ids,
      cover_url,
      album: cur.album ?? t.album,
      duration_ms: cur.duration_ms ?? t.duration_ms,
      isrc: cur.isrc ?? t.isrc,
      explicit: mergedRating === "explicit",
      explicit_rating: mergedRating,
    };
  }
  return list;
}

/** A server that does not know `direct=1` yet answers with its own audio path
 *  (`/v1/audio/<provider>/<id>`). Never play that: YouTube becomes its official
 *  embed, Audius its public stream URL; anything else counts as no source. */
function direct(src: PlaybackSource | null): PlaybackSource | null {
  if (!src || src.kind === "embed" || !serverAudio(src.url)) return src;
  const m = /\/v1\/(?:audio|download)\/([a-z]+)\/([A-Za-z0-9_.-]+)$/.exec(new URL(src.url, location.href).pathname);
  if (m?.[1] === "youtube" && /^[A-Za-z0-9_-]{11}$/.test(m[2])) return { kind: "embed", provider: "youtube", embed_id: m[2] };
  if (m?.[1] === "audius") return { kind: "stream", provider: "audius", url: `https://api.audius.co/v1/tracks/${encodeURIComponent(m[2])}/stream?app_name=glyph` };
  return null;
}

const kindOf = (n: number): Release["kind"] => (n <= 3 ? "single" : n <= 6 ? "ep" : "album");
type CoverLookup = { url: string | null; album: string | null };

const isRateLimit = (e: unknown): e is ApiError =>
  e instanceof ApiError && (e.status === 429 || e.code === "rate_limited" || e.code === "temporarily_blocked");

function albumsOf(tracks: Track[], artist?: string): Release[] {
  const groups = new Map<string, Track[]>();
  for (const t of tracks) {
    if (!t.album || norm(t.album) === norm(t.title)) continue;
    const a = primaryArtist(t.artist);
    if (artist && norm(a) !== norm(artist)) continue;
    const k = `${norm(a)}|${norm(t.album)}`;
    const group = groups.get(k);
    if (group) group.push(t);
    else groups.set(k, [t]);
  }
  return [...groups.values()].map((g) => ({
    id: `${primaryArtist(g[0].artist)}|${g[0].album}`, title: g[0].album!, artist: primaryArtist(g[0].artist),
    kind: kindOf(g.length), year: null, cover_url: g.find((t) => t.cover_url)?.cover_url ?? null, tracks: null,
  }));
}

export class WebBackend implements Backend {
  readonly kind = "web" as const;
  private config: Config;
  private library: Library;
  private queue: QueueState;
  private player: PlayerState;
  private state: BackendState = { kind: "connecting" };
  private subs = new Map<string, Set<(p: any) => void>>();
  private handlers: Record<string, Handler>;
  private engine: WebEngine;
  private previewAudio: HTMLAudioElement | null = null;
  private previewKey: string | null = null;
  private previewDuration = 0;
  private previewUrlCache = new Map<string, string>();
  /** The current song's resolved source is loaded in the engine. */
  private loaded = false;
  /** Bumped on every new song; late answers for an old one are dropped. */
  private gen = 0;
  private skips = 0;
  private radio = false;
  private search: { query: string; page: number; results: SearchResults; abort: AbortController } | null = null;
  private home: { at: number; feeds: HomeFeeds } | null = null;
  private artists = new Map<string, ArtistPage>();
  private artistMetaCache = new Map<string, ArtistMetaItem & { savedAt?: number }>(loadWebArtistMeta());
  private lyricsOffsets: Record<string, number>;
  private stats: WebStats;
  private tasteStore: LocalTasteStore;
  private account: WebAccountManager;
  private connect: WebConnectManager;
  private discord: WebDiscordGateway;
  private mcp: WebMcpManager;
  private playTrackState: { key: string; listenedMs: number; countedPlay: boolean; lastPos: number } | null = null;
  private activeAccountId: string | null = null;
  private lastSavedPos = 0;
  private resolvedCache = new Map<string, { src: PlaybackSource | null; expiresAt: number }>();
  private resolving = new Map<string, Promise<PlaybackSource | null>>();
  private unavailableKeys = new Set<string>();
  private warmedCovers = new Set<string>();
  private coverCache = new Map<string, { url: string | null; expiresAt: number }>(loadCoverUrls());
  private coverInflight = new Map<string, { promise: Promise<CoverLookup | null>; signals: (AbortSignal | undefined)[] }>();
  private coverQueue: { t: Track; key: string; signals: (AbortSignal | undefined)[]; resolve: (result: CoverLookup | null) => void }[] = [];
  private pendingLibraryMeta?: Map<string, Track[]>;
  private coverActive = 0;
  private lastCoverReqAt = 0;
  private coverTimer?: ReturnType<typeof setTimeout>;
  private coversAvailable = true;
  private preloadTimer = 0;
  private preloadCooldownUntil = 0;
  private preloadSeq = 0;
  private playingFrom: ListKey | null = null;
  private lastMediaPosAt = 0;
  private lastMediaDur: number | null = null;
  private settingsUndo: Config | null = null;

  /** localStorage had no library (too big for it): read it from IndexedDB first. */
  private libraryFromIdb = false;

  constructor() {
    this.config = { ...webConfig(), ...(load<Config>("config") ?? {}) };
    setServerDataSaver(Boolean(this.config.storage?.data_saver));
    this.config.taste = {
      enabled: this.config.taste?.enabled ?? true,
      server_collab: this.config.taste?.server_collab ?? true,
      metadata_enrichment: this.config.taste?.metadata_enrichment ?? true,
    };
    this.tasteStore = { ...emptyTasteStore(), ...(load<Partial<LocalTasteStore>>("taste") ?? {}) };
    this.config.mcp = {
      enabled: Boolean(this.config.mcp?.enabled),
      mode: "server",
      port: this.config.mcp?.port ?? 0,
      token: this.config.mcp?.token ?? "",
      access: {
        playback: this.config.mcp?.access?.playback ?? "write",
        library: this.config.mcp?.access?.library ?? "read",
        stats: this.config.mcp?.access?.stats ?? "none",
        settings: this.config.mcp?.access?.settings ?? "write",
      },
    };
    const cachedLib = load<Library>("library");
    this.libraryFromIdb = !cachedLib;
    this.library = { ...emptyLibrary(), ...(cachedLib ?? {}) };
    this.lyricsOffsets = load<Record<string, number>>("lyrics_offsets") ?? {};
    this.activeAccountId = load<{ account?: { id?: string } }>("account")?.account?.id ?? null;
    this.queue = { items: [], index: null, user: 0 };
    const pc = this.config.player;
    this.player = {
      status: "idle", current: null, position: 0, duration: null,
      volume: pc.volume, muted: false, shuffle: pc.shuffle, repeat: (pc.repeat as PlayerState["repeat"]) ?? "off", source: null, preview: false,
    };
    this.loadSessionData(this.activeAccountId);
    this.stats = new WebStats(() => this.account?.scheduleSync(4000));
    this.account = new WebAccountManager({
      getConfig: () => this.config,
      setConfig: (c) => {
        const dsChanged = Boolean(this.config.storage?.data_saver) !== Boolean(c.storage?.data_saver);
        // "Count toward Glyph charts" turned back on elsewhere: send this browser's likes too.
        const wasCommunity = this.config.sharing?.community_charts !== false;
        const nextCommunity = c.sharing?.community_charts !== false;
        this.config = c;
        if (wasCommunity && !nextCommunity) this.syncedLikesKey = "";
        else if (!wasCommunity && nextCommunity) this.syncLikesToServer();
        setServerDataSaver(Boolean(c.storage?.data_saver));
        this.engine?.setDataSaver(Boolean(c.storage?.data_saver));
        if (dsChanged) this.artists.clear();
        save("config", this.config);
        this.emit("config", this.config);
      },
      getLibrary: () => this.library,
      setLibrary: (l) => { this.pendingLibraryMeta = undefined; this.library = l; saveSoon("library", () => this.library); this.emit("library", this.library); },
      getLyricsOffsets: () => this.lyricsOffsets,
      setLyricsOffsets: (o) => { this.lyricsOffsets = o; save("lyrics_offsets", this.lyricsOffsets); },
      getTaste: () => this.tasteStore,
      setTaste: (t) => {
        this.tasteStore = t;
        saveSoon("taste", () => this.tasteStore);
        this.library.disliked_tracks = Object.keys(this.tasteStore.disliked_tracks);
        this.home = null;
      },
      stats: this.stats,
      emit: (ev, p) => this.emit(ev, p),
      toast: (key, kind, vars) => this.toast(key, kind, vars),
      onSessionChange: () => { this.mcp?.sync(); this.connect?.sync(); this.syncWebDiscord(); },
      onDiscordTokenChanged: () => {
        this.syncWebDiscord();
        this.emit("discord", this.discordStatusObj());
      },
      onBeforeAccountSwitch: (prevId) => {
        this.activeAccountId = prevId;
        this.saveSessionNow(prevId);
      },
      onAfterAccountSwitch: (nextId, signOut) => {
        this.activeAccountId = nextId;
        if (signOut || !this.player.current) {
          this.loaded = false;
          this.gen++;
          this.engine.stop();
          this.loadSessionData(nextId);
          this.emit("queue", this.queue);
          this.emit("player", { ...this.player });
        } else {
          this.saveSessionNow(nextId);
        }
      },
    });
    this.mcp = new WebMcpManager({
      account: this.account,
      stats: this.stats,
      getConfig: () => this.config,
      getLibrary: () => this.library,
      getQueue: () => this.queue,
      getPlayer: () => this.player,
      callHandler: async (cmd, args = {}) => this.handlers[cmd]?.(args),
      searchTracks: (q) => this.searchAll(q),
      getLyrics: (t) => this.lyrics(t),
      emit: (ev, p) => this.emit(ev, p),
      toast: (key, kind) => this.toast(key, kind),
    });
    this.connect = new WebConnectManager({
      isSignedIn: () => this.account.isSignedIn(),
      withToken: (fn) => this.account.withToken(fn),
      getLocalPlayer: () => this.player,
      getLocalQueue: () => this.queue,
      isLocalPlaying: () => this.player.status === "playing" || this.player.status === "loading",
      getUpcoming: (limit) => this.upcomingQueueTracks(limit),
      emit: (ev, p) => this.emit(ev, p),
      onApplyCommand: (cmd) => this.applyRemoteCommand(cmd),
      onResumeLocal: (track, upcoming, context, posSec, playing) => {
        this.queue = { items: [track, ...upcoming], index: 0, user: 0, context };
        this.saveQueue();
        void this.start(track, playing, posSec);
      },
      pauseLocal: () => this.pauseAction(),
    });
    this.discord = new WebDiscordGateway(() => {
      this.emit("discord", this.discordStatusObj());
    });
    this.syncWebDiscord();
    this.engine = new WebEngine({
      time: (position, duration) => {
        if (this.connect.isControlling()) return;
        const p = this.player;
        const prevPos = this.playTrackState?.lastPos ?? p.position;
        p.position = position;
        if (duration != null) p.duration = duration;
        if (this.playTrackState) this.playTrackState.lastPos = position;
        if (p.status === "playing" && p.current && this.playTrackState) {
          const deltaSec = position - prevPos;
          if (deltaSec > 0 && deltaSec < 5) {
            const addMs = deltaSec * 1000;
            this.playTrackState.listenedMs += addMs;
            if (this.config.stats.enabled) this.stats.addTime(p.current, addMs);
            const durSec = p.duration ?? (p.current.duration_ms ? p.current.duration_ms / 1000 : 60);
            const threshMs = Math.max(5, Math.min(30, durSec / 2)) * 1000;
            if (!this.playTrackState.countedPlay && this.playTrackState.listenedMs >= threshMs) {
              this.playTrackState.countedPlay = true;
              if (this.config.stats.enabled) this.stats.addPlay(p.current);
              if (!p.current.id.startsWith("local:") && this.config.sharing?.community_charts !== false) server.recordCommunityPlay(p.current).catch(() => {});
              if (this.tasteCfg().enabled) {
                const ak = norm(primaryArtist(p.current.artist));
                if (ak) this.tasteStore.artist_plays[ak] = (this.tasteStore.artist_plays[ak] ?? 0) + 1;
                const h = new Date().getHours();
                const bi = h >= 5 && h < 11 ? 0 : h >= 11 && h < 17 ? 1 : h >= 17 && h < 22 ? 2 : 3;
                this.tasteStore.time_buckets[bi] += 1;
                for (const st of detectVersions(p.current.title)) {
                  this.tasteStore.version_plays[st] = (this.tasteStore.version_plays[st] ?? 0) + 1;
                }
                const ctx = this.queue.context?.toLowerCase().includes("radio") || this.queue.context?.toLowerCase().includes("mix")
                  ? "radio"
                  : "unknown";
                recordWebSessionEvent(this.tasteStore, {
                  title: p.current.title,
                  artist: p.current.artist,
                  album: p.current.album,
                  outcome: this.playTrackState.listenedMs >= durSec * 750 ? "completed" : "played",
                  context: ctx,
                });
                this.saveTaste();
              }
            }
          }
        }
        if (p.loop_a != null && p.loop_b != null && position >= p.loop_b) this.engine.seek(p.loop_a);
        this.emit("player", { position, duration: p.duration });
        this.syncMediaPositionState(duration != null && duration !== this.lastMediaDur);
        if (
          p.status === "playing"
          && p.duration != null
          && p.duration - position <= 25
          && Date.now() >= this.preloadCooldownUntil
        ) {
          const next = this.upcomingQueueTracks(1)[0];
          if (next) {
            const cached = this.peekResolvedTrack(next);
            if (cached === undefined) {
              void this.preloadQueue(++this.preloadSeq);
            } else if (cached) {
              this.engine.preload(cached);
            }
          }
        }
        if (p.current && Math.abs(position - this.lastSavedPos) >= 5) {
          this.saveSessionNow();
        }
      },
      playing: (on) => {
        if (this.connect.isControlling()) return;
        if (on) { this.everPlayed = true; this.serverFails = 0; }
        this.setStatus(on ? "playing" : "paused");
        if (on) this.skips = 0;
        else this.saveSessionNow();
      },
      waiting: () => { if (!this.connect.isControlling() && this.player.status === "playing") this.setStatus("loading"); },
      ended: () => { if (!this.connect.isControlling()) this.advance(false, true); },
      error: (m) => {
        if (this.connect.isControlling()) return;
        if (m === "server_failed") this.serverFailed();
        this.unplayable(m);
      },
    });
    this.engine.setVolume(this.player.volume, false);
    this.engine.setDataSaver(Boolean(this.config.storage?.data_saver));
    this.handlers = this.makeHandlers();
    this.mediaSession();
    if (this.player.current) this.metadata(this.player.current);
    if (typeof window !== "undefined") {
      const flush = () => this.saveSessionNow();
      window.addEventListener("pagehide", flush);
      window.addEventListener("beforeunload", flush);
      if (typeof document !== "undefined") {
        document.addEventListener("visibilitychange", () => {
          if (document.visibilityState === "hidden") {
            this.saveSessionNow();
          } else {
            this.emit("player", { ...this.player });
            this.syncMediaPlaybackState();
            this.syncMediaPositionState(true);
          }
        });
      }
    }
  }

  // ---- Backend ----
  async snapshot(): Promise<Snapshot> {
    if (this.libraryFromIdb) {
      this.libraryFromIdb = false;
      const lib = await loadBig<Library>("library");
      if (lib) {
        this.pendingLibraryMeta = undefined;
        this.library = { ...emptyLibrary(), ...lib };
      }
    }
    try {
      const h = await server.health();
      this.state = h.protocol_version === 1 ? { kind: "ready", mode: "server" } : { kind: "incompatible", version: h.protocol_version };
      this.account.setAccountsAvailable(Boolean(h.accounts ?? h.capabilities?.includes("accounts") ?? true));
      this.coversAvailable = Boolean(h.covers ?? h.capabilities?.includes("covers") ?? true);
    } catch (e) {
      this.state = { kind: "offline", reason: String((e as Error)?.message ?? e) };
    }
    this.connect.sync();
    return wire({
      config: this.config, library: this.libraryWithTop(), queue: this.queue, player: this.player, backend: this.state,
      account: this.account.uiAccount(), version: VERSION, platform: "web", first_run: false, output_devices: [], update: null,
    } satisfies Snapshot);
  }

  async call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
    const h = this.handlers[cmd];
    if (!h) { console.debug("[web] not in the browser:", cmd); return undefined as T; }
    return wire(await h(wire(args))) as T;
  }

  on<K extends keyof BackendEvents>(ev: K, cb: (p: BackendEvents[K]) => void) {
    if (!this.subs.has(ev)) this.subs.set(ev, new Set());
    this.subs.get(ev)!.add(cb);
    return () => this.subs.get(ev)?.delete(cb);
  }

  private async coverRaw(t: Track, signal?: AbortSignal): Promise<string | null> {
    if (signal?.aborted) return null;
    if (t.cover_url && !isYoutubeCover(t.cover_url)) return t.cover_url;
    if (!this.coversAvailable || !t.title?.trim() || !t.artist?.trim()) {
      return t.cover_url ?? null;
    }
    const key = trackKey(t);
    const now = Date.now();
    const hit = this.coverCache.get(key);
    if (hit && hit.expiresAt > now) {
      this.coverCache.delete(key);
      this.coverCache.set(key, hit);
      return hit.url;
    }
    if (now < this.preloadCooldownUntil) return t.cover_url ?? null;
    const result = await this.requestCoverMeta(t, key, signal);
    return result ? result.url : signal?.aborted ? null : t.cover_url ?? null;
  }

  private requestCoverMeta(t: Track, key: string, signal?: AbortSignal): Promise<CoverLookup | null> {
    const requestKey = JSON.stringify([key, t.isrc, t.album, t.cover_url, this.config.storage.data_saver]);
    const pending = this.coverInflight.get(requestKey);
    if (pending) {
      pending.signals.push(signal);
      return pending.promise;
    }

    const signals: (AbortSignal | undefined)[] = [signal];
    const promise = new Promise<CoverLookup | null>((resolve) => {
      this.coverQueue.push({ t, key, signals, resolve });
      this.drainCoverQueue();
    }).finally(() => {
      this.coverInflight.delete(requestKey);
    });
    this.coverInflight.set(requestKey, { promise, signals });
    return promise;
  }

  async coverLow(t: Track, signal?: AbortSignal): Promise<string | null> {
    const raw = await this.coverRaw(t, signal);
    return raw ? lowQualityUrl(raw) : null;
  }

  async coverMedium(t: Track, signal?: AbortSignal): Promise<string | null> {
    if (this.config.storage.data_saver) return null;
    const raw = await this.coverRaw(t, signal);
    return raw ? mediumQualityUrl(raw) : null;
  }

  async coverHigh(t: Track, signal?: AbortSignal): Promise<string | null> {
    if (this.config.storage.data_saver) return null;
    const raw = await this.coverRaw(t, signal);
    return raw ? highQualityUrl(raw) : null;
  }

  async cover(t: Track, signal?: AbortSignal): Promise<string | null> {
    return this.config.storage.data_saver ? this.coverLow(t, signal) : this.coverHigh(t, signal);
  }

  trimCovers(keep = 48) {
    this.pendingLibraryMeta = undefined;
    const cap = Math.max(0, keep);
    // Addresses are a few bytes each: keep enough of them that a reload or a
    // long scroll back does not ask the server again.
    while (this.coverCache.size > Math.max(400, cap)) {
      const oldest = this.coverCache.keys().next().value;
      if (oldest === undefined) break;
      this.coverCache.delete(oldest);
    }
    if (this.warmedCovers.size > cap) {
      const arr = [...this.warmedCovers];
      this.warmedCovers = new Set(arr.slice(Math.max(0, arr.length - cap)));
    }
  }

  private noteRateLimit(e: ApiError) {
    this.preloadCooldownUntil = Math.max(
      this.preloadCooldownUntil,
      Date.now() + Math.min(86_400, Math.max(5, e.retryAfter ?? (e.code === "temporarily_blocked" ? 900 : 30))) * 1000,
    );
  }

  private drainCoverQueue() {
    if (this.coverTimer !== undefined) return;
    while (this.coverActive < 2 && this.coverQueue.length > 0) {
      // Newest first: what is on screen now beats rows scrolled past long ago.
      const item = this.coverQueue.pop()!;
      if (item.signals.length > 0 && item.signals.every((s) => s?.aborted)) {
        item.resolve(null);
        continue;
      }
      if (!this.coversAvailable || Date.now() < this.preloadCooldownUntil) {
        item.resolve(null);
        continue;
      }
      const gap = 180 - (Date.now() - this.lastCoverReqAt);
      if (gap > 0) {
        // Recheck cancellation, priority and cooldown when the next slot opens.
        this.coverQueue.push(item);
        this.coverTimer = setTimeout(() => {
          this.coverTimer = undefined;
          this.drainCoverQueue();
        }, gap);
        return;
      }
      this.coverActive++;
      this.lastCoverReqAt = Date.now();
      server.cover(item.t)
        .then((res) => {
          const cached = this.coverCache.get(item.key);
          const url = res?.url ?? (cached && cached.expiresAt > Date.now() ? cached.url : null) ?? item.t.cover_url ?? null;
          const album = res?.album?.trim() || null;
          if (album || (res?.url && !isYoutubeCover(res.url))) {
            this.backfillTrackMeta(item.t, album, res?.url ?? null);
          }
          if (this.coverCache.size >= 500) {
            const oldest = this.coverCache.keys().next().value;
            if (oldest !== undefined) this.coverCache.delete(oldest);
          }
          this.coverCache.set(item.key, {
            url,
            expiresAt: Date.now() + (url ? COVER_KEEP_MS : 2 * 60_000),
          });
          if (url) saveCoverUrlsSoon(this.coverCache);
          item.resolve({ url, album });
        })
        .catch((e) => {
          if (isRateLimit(e) || (e instanceof ApiError && e.status === 503 && e.retryAfter != null)) {
            this.noteRateLimit(e);
            while (this.coverQueue.length > 0) {
              const queued = this.coverQueue.pop()!;
              queued.resolve(null);
            }
          }
          item.resolve(null);
        })
        .finally(() => {
          this.coverActive--;
          this.drainCoverQueue();
        });
    }
  }

  private backfillTrackMeta(target: Track, album?: string | null, coverUrl?: string | null): boolean {
    const k = trackKey(target);
    const cleanAl = album?.trim() || null;
    const cleanCv = coverUrl?.trim() && !isYoutubeCover(coverUrl.trim()) ? coverUrl.trim() : null;
    if (!cleanAl && !cleanCv) return false;
    // Build once per library revision. A single song may occur in multiple
    // playlists as well as in likes and history.
    if (!this.pendingLibraryMeta) {
      const bySong = new Map<string, Track[]>();
      const index = (tr: Track) => {
        if (tr.album?.trim() && tr.cover_url?.trim() && !isYoutubeCover(tr.cover_url)) return;
        const key = trackKey(tr);
        const copies = bySong.get(key);
        if (copies) copies.push(tr);
        else bySong.set(key, [tr]);
      };
      for (const tr of this.library.liked) index(tr);
      for (const pl of this.library.playlists) for (const tr of pl.tracks) index(tr);
      for (const r of this.library.recent) if (r.kind === "song") index(r.track);
      this.pendingLibraryMeta = bySong;
    }
    const patch = (tr: Track) => {
      let hit = false;
      if (cleanAl && !tr.album?.trim()) { tr.album = cleanAl; hit = true; }
      if (cleanCv && (!tr.cover_url?.trim() || isYoutubeCover(tr.cover_url))) { tr.cover_url = cleanCv; hit = true; }
      return hit;
    };
    let changed = false;
    for (const tr of this.pendingLibraryMeta.get(k) ?? []) changed = patch(tr) || changed;
    if (cleanAl && cleanCv) this.pendingLibraryMeta.delete(k);
    if (changed) this.saveLibrary({ metadataOnly: true });
    return changed;
  }

  private computeHomeTop(): HomeTop {
    const sum = this.stats.summary("all");
    const songMs = new Map<string, { track: Track; ms: number; plays: number }>();
    for (const ts of sum.top_tracks) songMs.set(trackKey(ts.track), { track: ts.track, ms: ts.ms, plays: ts.plays });
    const listUses = new Map<string, number>();
    this.library.recent_lists.forEach((l, idx) => {
      const id = l.kind === "liked" ? "liked" : l.kind === "playlist" ? `pl:${l.id}` : l.kind === "album" ? `al:${norm(l.title)}|${norm(l.artist)}` : "";
      if (id) listUses.set(id, (this.library.recent_lists.length - idx) * 20_000);
    });
    const playlists = this.library.playlists
      .filter((p) => !p.shared_by)
      .map((p) => {
        let ms = 0;
        for (const tr of p.tracks) ms += songMs.get(trackKey(tr))?.ms ?? 0;
        const score = ms + (listUses.get(`pl:${p.id}`) ?? 0);
        return { kind: "list" as const, list: { kind: "playlist" as const, id: p.id }, score, ms };
      })
      .sort((a, b) => b.score - a.score)
      .slice(0, 6);

    const albumMap = new Map<string, { title: string; artist: string; cover: Track | null; ms: number; score: number }>();
    for (const al of this.library.saved_albums) {
      if (al.kind !== "album") continue;
      const k = `${norm(al.title)}|${norm(al.artist)}`;
      albumMap.set(k, { title: al.title, artist: al.artist, cover: al.cover ?? al.tracks[0] ?? null, ms: 0, score: 30_000 + (listUses.get(`al:${k}`) ?? 0) });
    }
    for (const ts of sum.top_tracks) {
      const al = ts.track.album?.trim();
      const ar = primaryArtist(ts.track.artist);
      if (!al || !ar) continue;
      const k = `${norm(al)}|${norm(ar)}`;
      const cur = albumMap.get(k) ?? { title: al, artist: ar, cover: ts.track, ms: 0, score: listUses.get(`al:${k}`) ?? 0 };
      if (!cur.cover) cur.cover = ts.track;
      cur.ms += ts.ms;
      cur.score += ts.ms;
      albumMap.set(k, cur);
    }
    const albums = [...albumMap.values()]
      .filter((a) => a.score > 0 || a.ms > 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, 6)
      .map((a) => ({ kind: "list" as const, list: { kind: "album" as const, title: a.title, artist: a.artist, tracks: [], cover: a.cover }, score: a.score, ms: a.ms }));

    const artists = sum.top_artists.slice(0, 8).map((a) => {
      const pic = a.track ?? this.library.recent_artists?.find((x) => norm(x.name) === norm(a.name))?.track ?? this.library.liked.find((t) => norm(primaryArtist(t.artist)) === norm(a.name)) ?? null;
      return { kind: "artist" as const, name: a.name, track: pic, score: a.ms + a.plays * 30_000, ms: a.ms };
    });
    const songs = sum.top_tracks.slice(0, 8).map((x) => ({
      kind: "song" as const,
      track: x.track,
      score: x.ms + x.plays * 30_000,
      ms: x.ms,
    }));
    return { playlists, albums, artists, songs };
  }

  private libraryWithTop(): Library {
    return { ...this.library, home_top: this.computeHomeTop() };
  }

  /** Playback help ("Glyph can't play here"): what this visit saw. */
  private everPlayed = false;
  private serverFails = 0;
  private playbackHelpShown = false;

  private emit<K extends keyof BackendEvents>(ev: K, p: BackendEvents[K]) {
    this.subs.get(ev)?.forEach((cb) => cb(wire(p)));
    if (ev === "player" || ev === "config") this.syncWebDiscord();
  }

  private discordStatusObj() {
    const mode = this.config.integrations?.discord_mobile_mode === "direct" ? "direct" : "relay";
    const desktop = this.connect
      ?.devicesJson()
      .find((d) => !d.offline && ["windows", "macos", "linux"].includes((d.platform ?? "").toLowerCase()));
    const gw = this.discord?.getStatus() ?? { state: "disconnected", username: null, error: null };
    return {
      mode,
      state: gw.state,
      username: gw.username,
      error: gw.error,
      has_token: loadWebDiscordToken() !== null,
      desktop_name: desktop?.name ?? null,
      signed_in: this.account?.isSignedIn() ?? false,
      can_login: false,
    };
  }

  private syncWebDiscord() {
    if (!this.discord) return;
    const intg = this.config.integrations;
    const wantDirect = Boolean(intg?.discord_presence) && intg?.discord_mobile_mode === "direct";
    const tok = wantDirect ? loadWebDiscordToken() : null;
    if (wantDirect && tok) {
      const cid = intg.discord_client_id?.trim() || DISCORD_APP_ID;
      this.discord.start(cid, tok);
      const p = this.player;
      this.discord.set(p.current ?? null, p.status === "playing", p.position || 0);
    } else {
      this.discord.stop();
    }
  }
  private toast(key: string, kind: "ok" | "info" = "ok", vars?: Record<string, string | number>) {
    this.emit("toast", { text: key, key, vars, kind });
  }
  private saveLibrary({ metadataOnly = false } = {}) {
    if (!metadataOnly) this.pendingLibraryMeta = undefined;
    // Deleted playlists are gone for good after 7 days.
    if (this.library.playlist_trash) {
      const now = Date.now();
      this.library.playlist_trash = this.library.playlist_trash.filter((x) => now - (x.at ??= now) < 7 * 86_400_000);
    }
    saveSoon("library", () => this.library);
    this.emit("library", this.libraryWithTop());
    this.account.scheduleSync();
  }

  private loadSessionData(accountId: string | null) {
    let raw = load<WebPlaybackSession>(playbackStorageKey(accountId));
    if (!raw && !accountId) {
      const legacyQ = load<QueueState>("queue");
      const legacyP = load<{ position?: number }>("player");
      if (legacyQ && Array.isArray(legacyQ.items) && legacyQ.items.length) {
        raw = {
          queue: legacyQ,
          position: Number.isFinite(legacyP?.position) ? Math.max(0, legacyP!.position!) : 0,
          duration: null,
          track_key: null,
          listened_ms: 0,
          counted_play: false,
          saved_at: Date.now(),
        };
      }
    }
    const items = Array.isArray(raw?.queue?.items) ? raw!.queue.items : [];
    const idx = raw?.queue?.index != null && raw.queue.index >= 0 && raw.queue.index < items.length ? raw.queue.index : null;
    const user = idx != null ? Math.max(0, Math.min(raw?.queue?.user ?? 0, Math.max(0, items.length - idx - 1))) : 0;
    this.queue = { items, index: idx, user, context: raw?.queue?.context ?? null };
    this.playingFrom = raw?.playing_from ?? null;
    const cur = idx != null ? items[idx] ?? null : null;
    const key = cur ? trackKey(cur) : null;
    const rawDur = raw?.duration != null && Number.isFinite(raw.duration) && raw.duration > 0 ? raw.duration : null;
    const dur = rawDur ?? (cur?.duration_ms ? cur.duration_ms / 1000 : null);
    let pos = cur && (!raw?.track_key || raw.track_key === key) && Number.isFinite(raw?.position) ? Math.max(0, raw!.position) : 0;
    if (dur != null && dur > 0 && pos >= Math.max(0, dur - 2)) pos = 0;
    const pc = this.config.player;
    this.player = {
      status: cur ? "paused" : "idle",
      current: cur,
      position: pos,
      duration: dur,
      volume: pc.volume,
      muted: this.player?.muted ?? false,
      shuffle: pc.shuffle,
      repeat: (pc.repeat as PlayerState["repeat"]) ?? "off",
      source: cur?.source ?? null,
      preview: false,
    };
    this.playTrackState = cur && key
      ? {
          key,
          listenedMs: raw?.track_key === key && Number.isFinite(raw.listened_ms) ? Math.max(0, raw.listened_ms) : 0,
          countedPlay: raw?.track_key === key ? Boolean(raw.counted_play) : false,
          lastPos: pos,
        }
      : null;
    this.lastSavedPos = pos;
    if (cur) this.metadata(cur);
  }

  private buildPlaybackSession(): WebPlaybackSession {
    const cur = this.player.current;
    const dur = this.player.duration ?? (cur?.duration_ms ? cur.duration_ms / 1000 : null);
    let pos = cur && Number.isFinite(this.player.position) ? Math.max(0, this.player.position) : 0;
    if (dur != null && dur > 0 && pos >= Math.max(0, dur - 2)) pos = 0;
    return {
      queue: this.queue,
      position: pos,
      duration: dur,
      track_key: cur ? trackKey(cur) : null,
      listened_ms: this.playTrackState?.listenedMs ?? 0,
      counted_play: this.playTrackState?.countedPlay ?? false,
      saved_at: Date.now(),
      playing_from: this.playingFrom,
    };
  }

  private saveSessionNow(accountId = this.activeAccountId) {
    const key = playbackStorageKey(accountId);
    cancelSoon(key);
    const snap = this.buildPlaybackSession();
    this.lastSavedPos = snap.position;
    save(key, snap);
  }

  private saveSessionSoon(ms = 300) {
    const key = playbackStorageKey(this.activeAccountId);
    saveSoon(key, () => {
      const snap = this.buildPlaybackSession();
      this.lastSavedPos = snap.position;
      return snap;
    }, ms);
  }

  private saveQueue() {
    this.saveSessionNow();
    this.emit("queue", this.queue);
    this.scheduleQueuePreload();
  }

  private resolveParams() {
    const enabled = this.config.providers.enabled;
    const priority = this.config.providers.priority.filter((x) => WEB_SOURCES.includes(x) && enabled.includes(x));
    const youtubeOnly = Boolean(this.config.providers.youtube_only);
    return { enabled, priority, youtubeOnly };
  }

  private resolveCacheKey(t: Track, priority: ProviderId[], youtubeOnly: boolean): string {
    return `${trackKey(t)}\0${youtubeOnly ? "1" : "0"}\0${priority.join(",")}`;
  }

  private peekResolvedTrack(t: Track): PlaybackSource | null | undefined {
    const { enabled, priority, youtubeOnly } = this.resolveParams();
    if (!priority.length && !(youtubeOnly && enabled.includes("youtube"))) return null;
    const cacheKey = this.resolveCacheKey(t, priority, youtubeOnly);
    const cached = this.resolvedCache.get(cacheKey);
    if (!cached || cached.expiresAt <= Date.now()) return undefined;
    this.resolvedCache.delete(cacheKey);
    this.resolvedCache.set(cacheKey, cached);
    return cached.src;
  }

  private markUnavailable(t: Track, reportServer = false, reason?: string) {
    if (t.id.startsWith("local:") || t.id.startsWith("import:")) return;
    const k = trackKey(t);
    if (!this.unavailableKeys.has(k)) {
      this.unavailableKeys.add(k);
      this.emit("unavailable", { unavailable: [k], available: [] });
    }
    if (reportServer && (typeof navigator === "undefined" || navigator.onLine !== false)) {
      void server.reportTrackUnavailable(t, true, reason).catch(() => {});
    }
  }

  private clearUnavailable(t: Track, reportServer = false, reason?: string) {
    const k = trackKey(t);
    if (this.unavailableKeys.delete(k)) {
      this.emit("unavailable", { unavailable: [], available: [k] });
      if (reportServer && (typeof navigator === "undefined" || navigator.onLine !== false)) {
        void server.reportTrackUnavailable(t, false, reason).catch(() => {});
      }
    }
  }

  private async queryUnavailableTracks(tracks: Track[]): Promise<string[]> {
    const valid = tracks.filter((t) => !t.id.startsWith("local:") && !t.id.startsWith("import:") && t.title?.trim() && t.artist?.trim()).slice(0, 200);
    if (!valid.length) return [];
    const queries = valid.map((t) => ({ key: trackKey(t), title: t.title, artist: t.artist }));
    try {
      const res = await server.tracksAvailability(queries);
      const hits = new Set(res.unavailable ?? []);
      const added: string[] = [];
      const removed: string[] = [];
      for (const q of queries) {
        if (hits.has(q.key)) {
          if (!this.unavailableKeys.has(q.key)) { this.unavailableKeys.add(q.key); added.push(q.key); }
        } else if (this.unavailableKeys.delete(q.key)) {
          removed.push(q.key);
        }
      }
      if (added.length || removed.length) {
        this.emit("unavailable", { unavailable: added, available: removed });
      }
      return queries.filter((q) => this.unavailableKeys.has(q.key)).map((q) => q.key);
    } catch {
      return queries.filter((q) => this.unavailableKeys.has(q.key)).map((q) => q.key);
    }
  }

  private resolveTrack(t: Track, throwOnRateLimit = false, queueCheck = false, skipNegativeCache = false): Promise<PlaybackSource | null> {
    const { enabled, priority, youtubeOnly } = this.resolveParams();
    if (!priority.length && !(youtubeOnly && enabled.includes("youtube"))) return Promise.resolve(null);
    const cacheKey = this.resolveCacheKey(t, priority, youtubeOnly);
    const now = Date.now();
    const cached = this.resolvedCache.get(cacheKey);
    if (cached && cached.expiresAt > now && (cached.src !== null || !skipNegativeCache)) {
      this.resolvedCache.delete(cacheKey);
      this.resolvedCache.set(cacheKey, cached);
      return Promise.resolve(cached.src);
    }
    const inflight = this.resolving.get(cacheKey);
    if (inflight) return inflight;

    const job = (async () => {
      try {
        const r = await server.resolve(t, priority, youtubeOnly, queueCheck);
        let src = direct(r.source);
        if (src?.kind === "embed" && src.provider !== "youtube") src = null;
        if (src && !enabled.includes(src.provider)) src = null;
        if (src) {
          this.clearUnavailable(t, false);
        } else if (r.unavailable || (!r.source && !youtubeOnly)) {
          this.markUnavailable(t, false);
        }
        const ttlMs = src ? 15 * 60_000 : 60_000;
        if (this.resolvedCache.size >= 120) {
          const oldest = this.resolvedCache.keys().next().value;
          if (oldest !== undefined) this.resolvedCache.delete(oldest);
        }
        this.resolvedCache.set(cacheKey, { src, expiresAt: Date.now() + ttlMs });
        return src;
      } catch (e) {
        if (isRateLimit(e)) {
          this.noteRateLimit(e);
          if (throwOnRateLimit) throw e;
        } else if (e instanceof ApiError && e.status < 500 && e.status >= 400) {
          this.resolvedCache.set(cacheKey, { src: null, expiresAt: Date.now() + 60_000 });
        }
        return null;
      } finally {
        this.resolving.delete(cacheKey);
      }
    })();

    this.resolving.set(cacheKey, job);
    return job;
  }

  private warmCover(t: Track) {
    if (!t.cover_url || isYoutubeCover(t.cover_url) || typeof Image === "undefined" || this.warmedCovers.has(t.cover_url)) return;
    if (this.warmedCovers.size >= 150) this.warmedCovers.clear();
    this.warmedCovers.add(t.cover_url);
    const img = new Image();
    img.src = t.cover_url;
  }

  private upcomingQueueTracks(count = 10): Track[] {
    const q = this.queue;
    if (q.index == null || q.items.length <= 1) return [];
    const seen = new Set<string>();
    const cur = q.items[q.index];
    if (cur) seen.add(trackKey(cur));
    const out: Track[] = [];
    for (let i = q.index + 1; i < q.items.length && out.length < count; i++) {
      const t = q.items[i];
      const k = trackKey(t);
      if (!seen.has(k)) { seen.add(k); out.push(t); }
    }
    if (this.player.repeat === "all") {
      for (let i = 0; i < q.index && out.length < count; i++) {
        const t = q.items[i];
        const k = trackKey(t);
        if (!seen.has(k)) { seen.add(k); out.push(t); }
      }
    }
    return out;
  }

  private scheduleQueuePreload(delayMs = 450) {
    clearTimeout(this.preloadTimer);
    if (!this.queue.items.length || this.queue.index == null) return;
    const seq = ++this.preloadSeq;
    const effectiveDelay = typeof document !== "undefined" && document.hidden ? 0 : delayMs;
    if (effectiveDelay <= 0) {
      void this.preloadQueue(seq);
      return;
    }
    this.preloadTimer = window.setTimeout(() => {
      void this.preloadQueue(seq);
    }, effectiveDelay);
  }

  private async preloadQueue(seq: number) {
    if (this.config.storage.data_saver) return;
    if (seq !== this.preloadSeq || Date.now() < this.preloadCooldownUntil) return;
    if (typeof navigator !== "undefined" && navigator.onLine === false) return;
    const upcoming = this.upcomingQueueTracks(10);
    if (!upcoming.length) return;
    await this.queryUnavailableTracks(upcoming);
    if (seq !== this.preloadSeq) return;
    const p = this.player;
    const nearEnd = p.duration != null && p.duration - p.position <= 35;
    for (let i = 0; i < upcoming.length; i++) {
      if (seq !== this.preloadSeq || Date.now() < this.preloadCooldownUntil) return;
      const tr = upcoming[i];
      if (i < 3) this.warmCover(tr);
      // Skip auto-rechecking tracks already known unavailable; clicking retries them.
      if (this.unavailableKeys.has(trackKey(tr))) continue;
      const src = await this.resolveTrack(tr, false, true);
      if (seq !== this.preloadSeq) return;
      if (i === 0 && src && nearEnd) this.engine.preload(src);
    }
  }

  private prefetchTrack(t: Track | undefined) {
    if (this.config.storage.data_saver || !t || Date.now() < this.preloadCooldownUntil) return;
    this.warmCover(t);
    void this.resolveTrack(t, false);
  }

  // ---- playback ----
  private syncMediaPlaybackState() {
    if (typeof navigator === "undefined" || !("mediaSession" in navigator)) return;
    const s = this.player.status;
    navigator.mediaSession.playbackState =
      s === "playing" || s === "loading" ? "playing" : s === "paused" ? "paused" : "none";
  }

  private syncMediaPositionState(force = false) {
    if (typeof navigator === "undefined" || !("mediaSession" in navigator)) return;
    const ms = navigator.mediaSession;
    if (typeof ms.setPositionState !== "function") return;
    const dur = this.player.duration;
    if (!this.player.current || dur == null || !Number.isFinite(dur) || dur <= 0) {
      if (force) {
        this.lastMediaDur = null;
        try { ms.setPositionState(); } catch { /* ignore */ }
      }
      return;
    }
    const now = typeof performance !== "undefined" ? performance.now() : Date.now();
    if (!force && this.lastMediaDur === dur && now - this.lastMediaPosAt < 1000) return;
    this.lastMediaPosAt = now;
    this.lastMediaDur = dur;
    try {
      ms.setPositionState({
        duration: dur,
        playbackRate: this.player.status === "playing" ? 1 : 0,
        position: Math.max(0, Math.min(this.player.position, dur)),
      });
    } catch { /* ignore */ }
  }

  private setStatus(s: PlayerState["status"]) {
    if (this.player.status === s) return;
    this.player.status = s;
    this.emit("player", { status: s, position: this.player.position });
    this.syncMediaPlaybackState();
    this.syncMediaPositionState(true);
  }

  private async loadResolved(gen: number, src: PlaybackSource, start: number) {
    try {
      await this.engine.load(src, true, start);
      if (gen === this.gen) {
        this.loaded = true;
        this.scheduleQueuePreload(typeof document !== "undefined" && document.hidden ? 0 : 250);
      }
    } catch (e) {
      if (gen === this.gen) this.unplayable(String((e as Error)?.message ?? e));
    }
  }

  /** Make `t` the current song and, with `play`, start it from `start` seconds. */
  private async start(t: Track, play: boolean, start = 0) {
    const gen = ++this.gen;
    const p = this.player;
    const key = trackKey(t);
    const resumingRestored = !this.loaded && this.playTrackState?.key === key && start > 0;
    const cached = play ? this.peekResolvedTrack(t) : undefined;
    this.loaded = false;
    if (!play || cached === null) {
      this.engine.stop();
    } else if (cached === undefined) {
      this.engine.beginTransition();
    }
    this.playTrackState = resumingRestored
      ? { ...this.playTrackState!, lastPos: start }
      : { key, listenedMs: 0, countedPlay: false, lastPos: start };
    Object.assign(p, {
      current: t,
      position: start,
      duration: t.duration_ms ? t.duration_ms / 1000 : (resumingRestored ? p.duration : null),
      source: cached ? cached.provider : t.source,
      preview: cached ? cached.kind === "preview" : false,
      error: null,
      loop_a: null,
      loop_b: null,
      status: play ? "loading" : "paused",
    });
    this.saveSessionNow();
    this.emit("player", { ...p });
    this.syncMediaPlaybackState();
    this.syncMediaPositionState(true);
    this.metadata(t);
    if (!play) return;
    this.addRecent(t);
    this.account.scheduleRecentUpdate();
    if (cached) {
      await this.loadResolved(gen, cached, start);
      return;
    }
    let src: PlaybackSource | null = null;
    try {
      src = await this.resolveTrack(t, true, false, true);
      if (gen !== this.gen) return;
    } catch (e) {
      if (gen !== this.gen) return;
      if (isRateLimit(e)) {
        this.engine.stop();
        this.toast("toast.server_out.offline", "info");
        this.setStatus("error");
        return;
      }
      src = null;
    }
    if (!src) {
      this.engine.stop();
      return this.unplayable("no_source");
    }
    this.clearUnavailable(t, true, "resolved");
    p.source = src.provider;
    p.preview = src.kind === "preview";
    this.emit("player", { source: p.source, preview: p.preview });
    await this.loadResolved(gen, src, start);
  }

  /** YouTube and the glyph-server backup both gave no sound: after it happens twice
   * (or before any song played in this visit), point to the app, which plays everything on the device. */
  private serverFailed() {
    this.serverFails++;
    if (this.playbackHelpShown || (this.everPlayed && this.serverFails < 2)) return;
    this.playbackHelpShown = true;
    this.emit("web_playback_help", {});
  }

  /** No source, or the source failed: say so, then go on (sp.skip_unplayable) or stop. */
  private unplayable(reason: string) {
    const p = this.player;
    if (p.current) {
      this.markUnavailable(p.current, reason !== "no_source", reason === "no_source" ? "no_source" : "stream_failed");
    }
    p.error = reason;
    this.loaded = false;
    const many = this.skips >= Math.min(5, this.queue.items.length - 1);
    if (this.config.playback.skip_unplayable && !many && this.hasNext()) {
      this.skips++;
      if (reason === "server_failed") this.emit("toast", { text: "toast.web_server_failed", key: "toast.web_server_failed", sub_key: "toast.web_server_failed_sub", kind: "plain" });
      else this.toast("toast.skipped", "info");
      this.advance(false, true);
      return;
    }
    this.skips = 0;
    this.engine.stop();
    if (reason === "server_failed") this.emit("toast", { text: "toast.web_server_failed", key: "toast.web_server_failed", sub_key: "toast.web_server_failed_sub", kind: "plain" });
    else this.toast(reason === "no_source" ? "toast.no_source" : "toast.skipped", "info");
    p.position = 0;
    p.status = "error";
    this.emit("player", { status: "error", error: reason, position: 0 });
    this.syncMediaPlaybackState();
    this.syncMediaPositionState(true);
  }

  private hasNext() {
    const q = this.queue;
    return q.index != null && (q.index + 1 < q.items.length || this.player.repeat === "all" || this.player.shuffle);
  }

  private advance(back: boolean, auto = false) {
    const q = this.queue, p = this.player;
    if (q.index == null || !q.items.length) return;
    if (!auto && !back && this.playTrackState) {
      if (this.playTrackState.listenedMs > 1000 && this.playTrackState.listenedMs < 30_000 && !this.playTrackState.countedPlay) {
        if (this.config.stats.enabled) this.stats.addSkip(p.current);
        if (this.tasteCfg().enabled && p.current) {
          const ak = norm(primaryArtist(p.current.artist));
          if (ak) this.tasteStore.artist_skips[ak] = (this.tasteStore.artist_skips[ak] ?? 0) + 1;
          for (const st of detectVersions(p.current.title)) {
            this.tasteStore.version_skips[st] = (this.tasteStore.version_skips[st] ?? 0) + 1;
          }
          const ctx = this.queue.context?.toLowerCase().includes("radio") || this.queue.context?.toLowerCase().includes("mix")
            ? "radio"
            : "unknown";
          recordWebSessionEvent(this.tasteStore, {
            title: p.current.title,
            artist: p.current.artist,
            album: p.current.album,
            outcome: this.playTrackState.listenedMs < 20_000 ? "skipped_early" : "skipped_mid",
            context: ctx,
          });
          this.saveTaste();
        }
      }
    }
    if (auto && p.repeat === "one" && p.current) {
      if (this.tasteCfg().enabled) {
        const ak = norm(primaryArtist(p.current.artist));
        if (ak) {
          this.tasteStore.artist_replays ??= {};
          this.tasteStore.artist_replays[ak] = (this.tasteStore.artist_replays[ak] ?? 0) + 1;
        }
        recordWebSessionEvent(this.tasteStore, {
          title: p.current.title,
          artist: p.current.artist,
          album: p.current.album,
          outcome: "replayed",
          context: "explicit",
        });
        this.saveTaste();
      }
      if (this.playTrackState) {
        this.playTrackState.listenedMs = 0;
        this.playTrackState.countedPlay = false;
        this.playTrackState.lastPos = 0;
      }
      this.engine.seek(0);
      p.position = 0;
      this.syncMediaPositionState(true);
      this.engine.play();
      return;
    }
    let i = q.index + (back ? -1 : 1);
    if (p.shuffle && !back && q.items.length > 1) { do i = Math.floor(Math.random() * q.items.length); while (i === q.index); }
    if (i >= q.items.length) {
      if (p.repeat === "all") i = 0;
      else if (this.radio && p.current) { void this.extendRadio(p.current); return; }
      else {
        this.engine.pause();
        this.loaded = false;
        p.position = 0;
        this.emit("player", { position: 0 });
        this.setStatus("paused");
        this.saveSessionNow();
        return;
      }
    }
    if (i < 0) i = p.repeat === "all" && q.items.length > 1 ? q.items.length - 1 : 0;
    q.index = i;
    q.user = Math.max(0, q.user - 1);
    this.saveQueue();
    void this.start(q.items[i], true);
  }

  /** Queue ran out with "continue with similar songs" on. */
  private async extendRadio(seed: Track) {
    const p = this.player;
    this.engine.beginTransition();
    this.loaded = false;
    p.position = 0;
    p.error = null;
    p.duration = seed.duration_ms ? seed.duration_ms / 1000 : p.duration;
    p.status = "loading";
    this.emit("player", { status: "loading", position: 0, duration: p.duration, error: null });
    this.syncMediaPlaybackState();
    this.syncMediaPositionState(true);
    const cfg = this.tasteCfg();
    const have = new Set(this.queue.items.map(trackKey));
    let more: Track[] = [];
    if (cfg.enabled && cfg.server_collab) {
      const recentSeeds = [seed, ...this.queue.items.slice(-4).reverse()];
      const payload = buildServerRecommendPayload(this.library, this.tasteStore, cfg, "radio", recentSeeds, [], 30, this.config.audio.hide_explicit);
      const resp = await server.tasteRecommend(payload).catch(() => null);
      if (resp?.recommendations?.length && this.tasteCfg().server_collab) {
        this.applyServerTasteResponse(resp);
        more = resp.recommendations.map((r) => r.track);
      }
    }
    if (!more.length) {
      more = await server.similar(primaryArtist(seed.artist), seed.title).catch(() => [] as Track[]);
    }
    const hidden = new Set((this.library.hidden_artists ?? []).map(norm));
    const disliked = new Set(Object.keys(this.tasteStore.disliked_tracks));
    const add = more
      .filter((t) => !have.has(trackKey(t)) && !disliked.has(trackKey(t)) && !hidden.has(norm(primaryArtist(t.artist))))
      .slice(0, 20);
    if (!add.length) {
      this.engine.stop();
      p.position = 0;
      p.error = "radio_empty";
      this.toast("toast.radio_empty", "info");
      this.emit("player", { position: 0, error: p.error });
      this.setStatus("error");
      return;
    }
    this.queue.items.push(...add);
    this.advance(false);
  }

  private playList(tracks: Track[], index: number, context: string | null, startSec = 0, play = true) {
    if (!tracks[index]) return;
    this.queue = { items: [...tracks], index, user: 0, context };
    this.saveQueue();
    void this.start(tracks[index], play, startSec);
  }

  private async applyRemoteCommand(cmd: PlaybackCommandWire) {
    switch (cmd.action) {
      case "transfer":
        this.playList(cmd.tracks, cmd.index ?? 0, null, (cmd.position_ms ?? 0) / 1000, cmd.playing);
        break;
      case "play":
        this.playAction();
        break;
      case "pause":
        this.pauseAction();
        break;
      case "stop":
        this.gen++;
        this.loaded = false;
        this.engine.stop();
        this.player.current = null;
        this.player.position = 0;
        this.player.duration = null;
        this.player.status = "idle";
        this.saveSessionNow();
        this.emit("player", { ...this.player });
        this.syncMediaPlaybackState();
        break;
      case "next":
        this.advance(false);
        break;
      case "previous":
        await this.handlers.previous({});
        break;
      case "seek":
        await this.handlers.seek({ position: (cmd.position_ms ?? 0) / 1000 });
        break;
      case "volume":
        await this.handlers.set_volume({ volume: cmd.volume });
        break;
      case "queue_add":
        await this.handlers.queue_add({ tracks: cmd.tracks, next: Boolean(cmd.next) });
        break;
      case "queue_jump": {
        const base = (this.queue.index ?? -1) + 1;
        await this.handlers.queue_jump({ index: base + cmd.index });
        break;
      }
      case "queue_remove": {
        const base = (this.queue.index ?? -1) + 1;
        await this.handlers.queue_remove({ index: base + cmd.index });
        break;
      }
      case "queue_move": {
        const base = (this.queue.index ?? -1) + 1;
        await this.handlers.queue_move({ from: base + cmd.from, to: base + cmd.to });
        break;
      }
      case "queue_clear":
        await this.handlers.queue_clear({});
        break;
      case "shuffle":
        await this.handlers.set_shuffle({ on: cmd.on });
        break;
      case "repeat":
        await this.handlers.set_repeat({ mode: cmd.mode });
        break;
      case "audio_fx":
        await this.handlers.set_audio_fx({
          speed: cmd.speed,
          pitch_st: cmd.pitch_st,
          link_speed_pitch: cmd.link_speed_pitch,
          reverb_enabled: cmd.reverb_enabled,
          reverb_mix: cmd.reverb_mix,
        });
        break;
    }
  }

  private playAction() {
    const p = this.player;
    if (!p.current || p.status === "playing") return;
    if (!this.loaded || p.status === "error") {
      const start = p.duration != null && p.position >= Math.max(0, p.duration - 0.5) ? 0 : p.position;
      void this.start(p.current, true, start);
      return;
    }
    this.engine.play();
  }

  private pauseAction() {
    const p = this.player;
    if (!p.current) return;
    if (!this.loaded) {
      this.gen++;
      this.engine.stop();
    } else {
      this.engine.pause();
    }
    this.setStatus("paused");
    this.saveSessionNow();
  }

  private togglePlay() {
    const p = this.player;
    if (!p.current) return;
    if (p.status === "playing" || p.status === "loading") {
      this.pauseAction();
      return;
    }
    this.playAction();
  }

  private addRecent(t: Track) {
    const k = trackKey(t);
    const from = this.playingFrom && this.playingFrom.kind !== "recent" ? this.playingFrom : undefined;
    const item: RecentItem = from ? { kind: "song", track: t, at: Date.now(), from } : { kind: "song", track: t, at: Date.now() };
    this.library.recent = [item, ...this.library.recent.filter((r) => !(r.kind === "song" && trackKey(r.track) === k))].slice(0, 1000);
    this.saveLibrary();
  }

  /** Lock screen, headset buttons and media keys (Media Session API). */
  private mediaSession() {
    const ms = typeof navigator !== "undefined" ? navigator.mediaSession : undefined;
    if (!ms) return;
    const on = (a: MediaSessionAction, f: (d: MediaSessionActionDetails) => void) => { try { ms.setActionHandler(a, f); } catch { /* not supported */ } };
    on("play", () => this.playAction());
    on("pause", () => this.pauseAction());
    on("stop", () => this.pauseAction());
    on("nexttrack", () => this.advance(false));
    on("previoustrack", () => this.handlers.previous({}));
    on("seekto", (d) => d.seekTime != null && this.handlers.seek({ position: d.seekTime }));
    on("seekbackward", (d) => this.handlers.seek({ position: Math.max(0, this.player.position - (d.seekOffset ?? 10)) }));
    on("seekforward", (d) => this.handlers.seek({ position: this.player.position + (d.seekOffset ?? 10) }));
  }
  private metadata(t: Track) {
    if (!("mediaSession" in navigator) || typeof MediaMetadata === "undefined") return;
    const fallbackArt = typeof location !== "undefined"
      ? [{ src: `${location.origin}${import.meta.env.BASE_URL}icon-512.png`, sizes: "512x512", type: "image/png" }]
      : [];
    const apply = (artworkUrl: string | null) => {
      navigator.mediaSession.metadata = new MediaMetadata({
        title: t.title,
        artist: t.artist,
        album: t.album ?? "",
        artwork: artworkUrl ? [{ src: artworkUrl }] : fallbackArt,
      });
    };
    const directCover = t.cover_url && !isYoutubeCover(t.cover_url) ? t.cover_url : null;
    apply(directCover);
    if (!directCover) {
      void this.cover(t).then((u) => {
        if (u && this.player.current && trackKey(this.player.current) === trackKey(t)) apply(u);
      });
    }
  }

  // ---- data ----
  private currentDailyMixes(): DailyMix[] {
    const cfg = this.tasteCfg();
    if (!cfg.enabled) return [];
    const cand = [...(this.home?.feeds.recs ?? []), ...(this.home?.feeds.trending ?? [])];
    const fresh = cfg.server_collab && this.tasteStore.server_mixes?.length
      ? this.tasteStore.server_mixes
      : buildLocalDailyMixes(this.library, this.tasteStore, cand, cfg);
    return this.keptMixes(fresh, cand);
  }

  /** Today's saved Daily Mixes (else `fresh`, then saved) and this week's Weekly Mix. */
  private keptMixes(fresh: DailyMix[], candidates: Track[]): DailyMix[] {
    const { mixes, changed } = settleMixes(this.tasteStore, this.library, fresh, candidates, this.tasteCfg(), Boolean(this.config.audio.hide_explicit));
    if (changed) this.saveTaste();
    return mixes;
  }

  private computeSearchMixes(
    query: string,
    hits: Track[],
    theme: WebMixTheme | null,
    serverResp: TasteThemeResponse | null,
    final: boolean,
  ): DailyMix[] {
    const cfg = this.tasteCfg();
    if (!cfg.enabled) return [];
    const hide = Boolean(this.config.audio.hide_explicit);
    const out = mixesForQuery(this.currentDailyMixes(), query, theme);
    if (theme) {
      const today = todayDateKey();
      const nowS = Math.floor(Date.now() / 1000);
      const entry = this.tasteStore.theme_mixes?.[theme.key];
      let mix: DailyMix | null = null;
      let keep = final;
      if (themeEntryFresh(entry, today, nowS)) {
        mix = entry?.mix ? filterMixTracks(entry.mix, this.library, this.tasteStore, hide) : null;
        if (mix && mix.tracks.length < 3) mix = null;
      } else {
        const srvMix = serverResp?.mix ? filterMixTracks(serverResp.mix, this.library, this.tasteStore, hide) : null;
        if (srvMix && srvMix.tracks.length >= 5) {
          mix = srvMix;
          keep = true;
        } else {
          const pool = [
            ...(this.home?.feeds.recs ?? []),
            ...(this.home?.feeds.trending ?? []),
            ...this.currentDailyMixes().flatMap((m) => m.tracks),
          ];
          mix = buildLocalThemeMix(
            this.library,
            this.tasteStore,
            pool,
            serverResp?.tracks ?? [],
            hits,
            theme,
            cfg,
            hide,
          );
          // Only finalize locally without waiting when Server Taste is off.
          if (!cfg.server_collab && mix && mix.tracks.length >= THEME_MIX_ENOUGH) keep = true;
        }
        if (keep) {
          storeThemeMix(this.tasteStore, theme.key, mix, today, nowS);
          this.saveTaste();
        }
      }
      if (mix) {
        const filtered = out.filter((m) => m.id !== mix!.id);
        out.length = 0;
        out.push(mix, ...filtered);
      }
    }
    return out.slice(0, 4);
  }

  private async runSearch(query: string, page: number, progress: boolean): Promise<SearchResults> {
    if (!norm(query)) {
      const empty: SearchResults = { query, tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], mixes: [], loading: false, more: false, errors: [] };
      if (progress) this.emit("search", empty);
      return empty;
    }
    const prev = this.search?.query === query ? this.search : null;
    if (!prev || page === 0) this.search?.abort.abort();
    const abort = prev && page > 0 ? prev.abort : new AbortController();
    const base: SearchResults = prev && page > 0 ? prev.results : { query, tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], mixes: [], loading: true, more: false, errors: [] };
    const s = { query, page, results: { ...base, loading: true }, abort };
    this.search = s;
    let got = 0;
    const split = page === 0 ? splitArtistQuery(query) : null;
    const theme = page === 0 ? extractWebTheme(query) : null;
    let themeServer: TasteThemeResponse | null = null;
    const today = todayDateKey();
    const nowS = Math.floor(Date.now() / 1000);
    const cfg = this.tasteCfg();
    // Mixes for the query at once: a theme mix made here with enough songs is kept, and then the server is not asked.
    const initialMixes = page === 0 ? this.computeSearchMixes(query, [], theme, null, false) : [];
    const needServerTheme = Boolean(
      page === 0
      && theme
      && cfg.enabled
      && cfg.server_collab
      && !themeEntryFresh(this.tasteStore.theme_mixes?.[theme.key], today, nowS),
    );
    // Merging a provider upgrade replaces the track object. Only new or
    // replaced entries need a fresh score as the search stream fills up.
    const scores = new WeakMap<Track, number>();
    const score = (track: Track) => {
      let value = scores.get(track);
      if (value === undefined) {
        value = webTrackScore(track, query) + (split ? splitMatchScore(track, split) : 0);
        scores.set(track, value);
      }
      return value;
    };
    const rank = (r: SearchResults) => {
      if (r.tracks.length > 1) r.tracks.sort((a, b) => score(b) - score(a));
      r.artists = this.artistsOf(r.tracks, query);
      // Allow strong / popular songs to lead above artist rows.
      const qn = normAmp(query);
      const topA = r.artists[0] ? normAmp(r.artists[0].name) : "";
      const artistExact = Boolean(topA && (topA === qn || (topA.startsWith(qn) && qn.length >= 4 && !qn.includes(" "))));
      const topT = r.tracks[0];
      if (topT && r.artists.length) {
        const topSc = score(topT);
        const topTitle = normAmp(topT.title);
        const titleExact = topTitle === qn || topTitle.startsWith(`${qn} (`) || topTitle.startsWith(`${qn} [`);
        const pop = topT.popularity ?? 0;
        const wins = (titleExact && (!artistExact || pop >= 65)) || (!artistExact && (topSc >= 4.0 || (pop >= 72 && topSc >= 2.2)));
        r.lead_tracks = wins ? 1 : 0;
      } else {
        r.lead_tracks = 0;
      }
      r.albums = albumsOf(r.tracks).slice(0, 10);
    };
    const update = (final = false) => {
      const r = s.results;
      if (page === 0) r.mixes = this.computeSearchMixes(query, r.tracks, theme, themeServer, final);
      if (progress && this.search === s) this.emit("search", { ...r });
    };
    if (page === 0) {
      if (initialMixes.length) {
        s.results.mixes = initialMixes;
        if (progress && this.search === s) this.emit("search", { ...s.results });
      }
    }
    const themePromise: Promise<void> = needServerTheme && theme
      ? (() => {
          const seeds: Track[] = [];
          for (const r of this.library.recent) if (r.kind === "song" && seeds.length < 2 && !seeds.some((x) => x.artist === r.track.artist)) seeds.push(r.track);
          for (const t of [...this.tasteStore.onboarding_tracks, ...this.library.liked]) if (seeds.length < 4 && !seeds.some((x) => x.artist === t.artist)) seeds.push(t);
          const taste = buildServerRecommendPayload(this.library, this.tasteStore, cfg, "home", seeds, [], 20, this.config.audio.hide_explicit);
          return server.tasteTheme({
            theme: { genres: theme.genres, moods: theme.moods, eras: theme.eras },
            query,
            hide_explicit: Boolean(this.config.audio.hide_explicit),
            taste,
          }, abort.signal).then((resp) => {
            if (!resp || abort.signal.aborted) return;
            themeServer = resp;
            if (resp.artist_tags?.length) {
              for (const it of resp.artist_tags) {
                this.tasteStore.artist_tags[norm(it.artist)] = {
                  genres: it.genres ?? [],
                  moods: it.moods ?? [],
                  eras: it.eras ?? [],
                  similar: it.similar ?? [],
                };
              }
              this.saveTaste();
            }
            if (this.search === s) update(false);
          }).catch(() => { /* fallback builds locally */ });
        })()
      : Promise.resolve();
    try {
      const enabled = this.config.providers.enabled;
      const onEv = (e: SearchEvent) => {
        if (e.event === "results") {
          const tracks = e.tracks.map((t) => filterTrackByEnabled(t, enabled)).filter((t): t is Track => t !== null);
          if (!tracks.length) return;
          got += tracks.length;
          mergeInto(s.results.tracks, tracks);
          rank(s.results);
          update(false);
        } else if (e.event === "provider_error" && enabled.includes(e.provider)) {
          s.results.errors.push({ source: e.provider, message: e.message });
        }
      };
      // Server already expands split_artist_query internally; send a single request.
      await server.search(query, page, onEv, abort.signal);
      s.results.error = null;
    } catch (e) {
      if ((e as Error)?.name === "AbortError") return s.results;
      s.results.error = String((e as Error)?.message ?? e);
    }
    if (abort.signal.aborted) return s.results;
    if (!got) rank(s.results);
    s.results.loading = false;
    s.results.more = got > 0 && page < 5;
    this.mcp.rememberSearch(s.results.tracks);
    update(true);
    // Let theme mixes finish in the background without stalling search completion.
    if (needServerTheme) void themePromise.then(() => { if (!abort.signal.aborted && this.search === s) update(true); });
    return s.results;
  }

  /** Artists of the results: the ones named like the query first, then by how often they show up. */
  private artistsOf(tracks: Track[], query: string): SearchResults["artists"] {
    const q = norm(query);
    const splitA = splitArtistQuery(query);
    const sa = splitA ? norm(splitA.artist) : "";
    const count = new Map<string, { name: string; n: number; first: number; track: Track }>();
    tracks.forEach((t, i) => {
      const name = primaryArtist(t.artist);
      const k = norm(name);
      if (!k) return;
      const c = count.get(k);
      if (c) c.n++; else count.set(k, { name, n: 1, first: i, track: t });
    });
    const hits = (name: string) => {
      const n = norm(name);
      if ((q && (n.includes(q) || q.includes(n))) || (sa && (n.includes(sa) || sa.includes(n)))) return 2;
      return Number(Boolean(q && fuzzyMatchText(n, sa || q)));
    };
    return [...count.values()]
      .map(artist => ({ ...artist, match: hits(artist.name) }))
      .sort((a, b) => b.match - a.match || b.n - a.n || a.first - b.first)
      .slice(0, 8)
      .map((c) => ({ name: c.name, track: c.track, fans: null }));
  }

  /** Every result of one search (pages 0 and 1), without progress events. */
  private async searchAll(query: string): Promise<Track[]> {
    if (!norm(query)) return [];
    const out: Track[] = [];
    const ctl = new AbortController();
    const enabled = this.config.providers.enabled;
    const once = (page: number) => server.search(query, page, (e) => {
      if (e.event !== "results") return;
      const tracks = e.tracks.map((t) => filterTrackByEnabled(t, enabled)).filter((t): t is Track => t !== null);
      if (tracks.length) mergeInto(out, tracks);
    }, ctl.signal).catch(() => {});
    await once(0);
    if (out.length < 25) await once(1);
    return out;
  }

  private syncedFollowsKey = "";
  private syncFollowedToServer() {
    const names = [...new Set(this.library.followed.map((a) => a.trim()).filter(Boolean))].sort((a, b) =>
      a.toLowerCase().localeCompare(b.toLowerCase()),
    );
    if (!names.length) return;
    const key = names.map((n) => n.toLowerCase()).join("\0");
    if (key === this.syncedFollowsKey) return;
    this.syncedFollowsKey = key;
    server.syncArtistFollows(names).catch(() => {
      if (this.syncedFollowsKey === key) this.syncedFollowsKey = "";
    });
  }

  private syncedLikesKey = "";
  private syncLikesToServer() {
    if (this.config.sharing?.community_charts === false) return;
    const tracks = this.library.liked.filter((t) => !t.id.startsWith("local:")).slice(0, 300);
    const key = [...new Set(tracks.map(trackKey))].sort().join("\0");
    if (key === this.syncedLikesKey) return;
    this.syncedLikesKey = key;
    server.syncCommunityLikes(tracks).catch(() => {
      if (this.syncedLikesKey === key) this.syncedLikesKey = "";
    });
  }

  private async artistPage(name: string): Promise<ArtistPage> {
    const k = norm(name);
    if (!k) return { name, tracks: [], loading: false, similar: [], releases: [], info: null };
    const hit = this.artists.get(k);
    if (hit) return hit;
    const infoRes = await server.artist(name, this.config.language || "en").catch(() => null);
    let tracks: Track[] = infoRes?.top?.length ? infoRes.top : [];
    if (!tracks.length) {
      const all = await this.searchAll(name);
      tracks = all.filter((t) => norm(primaryArtist(t.artist)) === k || norm(t.artist).includes(k));
    }
    const similarArtists: ArtistMetaItem[] = (infoRes?.similar_artists ?? []).filter((a) => norm(a.name) !== k);
    for (const sim of similarArtists) {
      const sk = norm(primaryArtist(sim.name));
      if (sk && (sim.verified != null || sim.photo)) {
        const prev = this.artistMetaCache.get(sk);
        const nextVerified = sim.verified ?? prev?.verified ?? null;
        this.artistMetaCache.set(sk, {
          name: sim.name,
          photo: sim.photo ?? prev?.photo ?? null,
          verified: nextVerified,
          savedAt: typeof nextVerified === "boolean" ? Date.now() : prev?.savedAt,
        });
      }
    }
    const similar = infoRes?.similar?.length
      ? infoRes.similar.filter((a) => norm(a) !== k)
      : tracks[0]
        ? await server.similar(name, tracks[0].title).then((s) => [...new Set(s.map((t) => primaryArtist(t.artist)).filter((a) => norm(a) !== k))].slice(0, 12), () => [] as string[])
        : [];
    const parseKind = (raw?: string | null): ReleaseKind => {
      const s = (raw ?? "").toLowerCase();
      if (s === "ep") return "ep";
      if (s === "single") return "single";
      if (s === "compile" || s === "compilation") return "compilation";
      return "album";
    };
    const releases: Release[] = infoRes?.releases?.length
      ? infoRes.releases.map((r) => ({
          id: r.id,
          title: r.title,
          artist: infoRes.name || name,
          kind: parseKind(r.record_type),
          year: r.released ? Number(r.released.slice(0, 4)) || null : null,
          date: r.released ?? null,
          cover_url: r.cover_url ?? null,
          cover_low_url: r.cover_low_url ?? null,
          cover_medium_url: r.cover_medium_url ?? null,
          tracks: r.tracks ?? null,
        }))
      : albumsOf(tracks, name);
    const ds = Boolean(this.config.storage.data_saver);
    const rawPhoto = infoRes?.photo ?? infoRes?.banner ?? null;
    const rawBanner = infoRes?.banner ?? infoRes?.photo ?? null;
    const photoLow = infoRes?.photo_low ?? (rawPhoto ? lowQualityUrl(rawPhoto) : null);
    const bannerLow = infoRes?.banner_low ?? (rawBanner ? lowBannerUrl(rawBanner) : photoLow);
    const photoMedium = ds ? photoLow : (infoRes?.photo_medium ?? (rawPhoto ? mediumQualityUrl(rawPhoto) : null));
    const bannerMedium = ds ? bannerLow : (infoRes?.banner_medium ?? (rawBanner ? mediumBannerUrl(rawBanner) : photoMedium));
    const photo = ds ? photoLow : (rawPhoto ? highQualityUrl(rawPhoto) : null);
    const banner = ds ? bannerLow : (rawBanner ? highQualityUrl(rawBanner) : photo);
    const info: ArtistInfo = {
      name: infoRes?.name ?? name,
      bio: infoRes?.bio ?? null,
      photo,
      photo_low: photoLow,
      photo_medium: photoMedium,
      banner,
      banner_low: bannerLow,
      banner_medium: bannerMedium,
      fans: infoRes?.fans ?? null,
      glyph_fans: infoRes?.glyph_fans ?? null,
      verified: Boolean(infoRes?.verified),
      total_songs: infoRes?.total_songs ?? (tracks.length || null),
      total_releases: infoRes?.total_releases ?? (releases.length || null),
      listeners: null,
      tags: infoRes?.tags ?? [],
      links: infoRes?.links ?? (infoRes?.url ? [{ label: "Wikipedia", url: infoRes.url }] : []),
    };
    if (infoRes) {
      this.artistMetaCache.set(k, {
        name: info.name,
        photo: rawPhoto ? highQualityUrl(rawPhoto) : null,
        photo_low: photoLow,
        photo_medium: rawPhoto ? mediumQualityUrl(rawPhoto) : null,
        verified: Boolean(info.verified),
        savedAt: Date.now(),
      });
      saveWebArtistMetaSoon(this.artistMetaCache);
    }
    const page: ArtistPage = {
      name: info.name || name,
      tracks,
      loading: false,
      similar,
      similar_artists: similarArtists,
      releases,
      info,
    };
    this.artists.set(k, page);
    return page;
  }

  private async fetchArtistsMeta(names: string[]): Promise<ArtistMetaItem[]> {
    const out: ArtistMetaItem[] = [];
    const missing: string[] = [];
    const seen = new Set<string>();
    const ds = Boolean(this.config.storage.data_saver);
    for (const raw of names) {
      const n = primaryArtist(String(raw)).trim();
      const k = norm(n);
      if (!k || seen.has(k)) continue;
      seen.add(k);
      const pg = this.artists.get(k);
      if (pg?.info) {
        const low = pg.info.photo_low ?? (pg.info.photo ? lowQualityUrl(pg.info.photo) : null);
        const medium = ds ? low : (pg.info.photo_medium ?? (pg.info.photo ? mediumQualityUrl(pg.info.photo) : null));
        const high = ds ? low : (pg.info.photo ? highQualityUrl(pg.info.photo) : null);
        out.push({ name: n, photo: high, photo_low: low, photo_medium: medium, verified: Boolean(pg.info.verified) });
        continue;
      }
      const hit = this.artistMetaCache.get(k);
      if (hit && hit.verified != null) {
        const low = hit.photo_low ?? (hit.photo ? lowQualityUrl(hit.photo) : null);
        const medium = ds ? low : (hit.photo_medium ?? (hit.photo ? mediumQualityUrl(hit.photo) : null));
        const high = ds ? low : (hit.photo ? highQualityUrl(hit.photo) : null);
        out.push({ name: n, photo: high, photo_low: low, photo_medium: medium, verified: hit.verified });
      } else {
        missing.push(n);
      }
    }
    if (!missing.length) return out;
    const resp = await server.artistsMeta(missing).catch(() => null);
    let metaDirty = false;
    for (const item of resp?.items ?? []) {
      const k = norm(primaryArtist(item.name));
      const low = item.photo_low ?? (item.photo ? lowQualityUrl(item.photo) : null);
      const medium = item.photo_medium ?? (item.photo ? mediumQualityUrl(item.photo) : null);
      const high = item.photo ? highQualityUrl(item.photo) : null;
      if (k && item.verified != null) {
        this.artistMetaCache.set(k, {
          ...item,
          photo: ds ? (this.artistMetaCache.get(k)?.photo ?? high) : high,
          photo_low: low,
          photo_medium: ds ? (this.artistMetaCache.get(k)?.photo_medium ?? medium) : medium,
          savedAt: Date.now(),
        });
        metaDirty = true;
      }
      out.push({ ...item, photo: ds ? low : high, photo_low: low, photo_medium: ds ? low : medium });
    }
    if (metaDirty) saveWebArtistMetaSoon(this.artistMetaCache);
    return out;
  }

  private async albumTracks(title: string, artist: string): Promise<Track[]> {
    const all = await this.searchAll(`${artist} ${title}`);
    const a = norm(primaryArtist(artist)), al = norm(title);
    return all.filter((t) => norm(t.album ?? "") === al && (norm(primaryArtist(t.artist)) === a || norm(t.artist).includes(a)));
  }

  private saveTaste() {
    saveSoon("taste", () => this.tasteStore);
    this.library.disliked_tracks = Object.keys(this.tasteStore.disliked_tracks);
    this.account?.scheduleSync(4000);
  }

  private tasteCfg() {
    return this.config.taste ?? { enabled: true, server_collab: true, metadata_enrichment: true };
  }

  private applyServerTasteResponse(resp: import("./types").TasteRecommendResponse) {
    if (!this.tasteCfg().server_collab) return;
    if (resp.artist_tags?.length) {
      for (const it of resp.artist_tags) {
        this.tasteStore.artist_tags[norm(it.artist)] = {
          genres: it.genres ?? [],
          moods: it.moods ?? [],
          eras: it.eras ?? [],
          similar: it.similar ?? [],
        };
      }
    }
    if (resp.collab) {
      this.tasteStore.collab_recs = resp.collab.recommendations ?? [];
      this.tasteStore.collab_contributors = resp.collab.contributors ?? 0;
      this.tasteStore.collab_model_ready = Boolean(resp.collab.model_ready);
    }
    if (resp.intent) {
      this.tasteStore.last_server_intent = resp.intent;
    }
    if (resp.mixes?.length) {
      this.tasteStore.server_mixes = resp.mixes;
    }
    this.saveTaste();
  }

  private async refreshTasteOnline() {
    const cfg = this.tasteCfg();
    if (!cfg.enabled) return;
    if (!cfg.server_collab) {
      this.tasteStore.collab_recs = [];
      this.tasteStore.collab_contributors = 0;
      this.tasteStore.collab_model_ready = false;
      this.tasteStore.last_server_intent = null;
      this.tasteStore.server_mixes = [];
      this.saveTaste();
      return;
    }
    const seeds: Track[] = [];
    for (const r of this.library.recent) if (r.kind === "song" && seeds.length < 2 && !seeds.some((s) => s.artist === r.track.artist)) seeds.push(r.track);
    for (const t of [...this.tasteStore.onboarding_tracks, ...this.library.liked]) if (seeds.length < 4 && !seeds.some((s) => s.artist === t.artist)) seeds.push(t);
    const payload = buildServerRecommendPayload(this.library, this.tasteStore, cfg, "home", seeds, [], 20, this.config.audio.hide_explicit);
    const recResp = await server.tasteRecommend(payload).catch(() => null);
    if (recResp && this.tasteCfg().server_collab) {
      this.applyServerTasteResponse(recResp);
      return;
    }
    // Fallback for older servers without `/v1/taste/recommend`.
    const prof = computeTasteProfile(this.library, this.tasteStore, cfg, true);
    if (cfg.metadata_enrichment) {
      const missing = prof.liked_artists
        .map((a) => a.name)
        .filter((name) => !this.tasteStore.artist_tags[norm(name)])
        .slice(0, 15);
      if (missing.length) {
        const res = await server.tasteTags(missing).catch(() => null);
        if (res?.items) {
          for (const it of res.items) {
            this.tasteStore.artist_tags[norm(it.artist)] = {
              genres: it.genres ?? [],
              moods: it.moods ?? [],
              eras: it.eras ?? [],
              similar: it.similar ?? [],
            };
          }
        }
      }
    }
    if (prof.liked_artists.length) {
      const collab = await server
        .tasteCollab({
          positive: prof.liked_artists.map((a) => ({ artist: a.name, weight: a.score })),
          negative: prof.disliked_artists.map((d) => d.name),
          avoided_tags: prof.avoided_genres.map((g) => g.name),
          limit: 15,
          contribute: true,
        })
        .catch(() => null);
      if (collab && this.tasteCfg().server_collab) {
        this.tasteStore.collab_recs = collab.recommendations ?? [];
        this.tasteStore.collab_contributors = collab.contributors ?? 0;
        this.tasteStore.collab_model_ready = Boolean(collab.model_ready);
      }
    }
    this.saveTaste();
  }

  private async homeFeeds(): Promise<HomeFeeds> {
    const ttl = this.config.storage.data_saver ? 12 * 3600_000 : HOME_TTL;
    if (this.home && Date.now() - this.home.at < ttl) return this.home.feeds;
    const cfg = this.tasteCfg();
    const seeds: Track[] = [];
    for (const r of this.library.recent) if (r.kind === "song" && seeds.length < 2 && !seeds.some((s) => s.artist === r.track.artist)) seeds.push(r.track);
    for (const t of [...this.tasteStore.onboarding_tracks, ...this.library.liked]) if (seeds.length < 4 && !seeds.some((s) => s.artist === t.artist)) seeds.push(t);

    // Server-first Home Taste Engine (default ON): single request returns ranked recs, mixes, collab & tags.
    if (cfg.enabled && cfg.server_collab) {
      const payload = buildServerRecommendPayload(this.library, this.tasteStore, cfg, "home", seeds, [], 20, this.config.audio.hide_explicit);
      const [trending, community, recResp] = await Promise.all([
        server.chart(),
        server.communityCharts(20),
        server.tasteRecommend(payload).catch(() => null),
      ]);
      if (recResp && this.tasteCfg().server_collab && (recResp.recommendations?.length || recResp.mixes?.length)) {
        this.applyServerTasteResponse(recResp);
        const hidden = new Set((this.library.hidden_artists ?? []).map(norm));
        const disliked = new Set(Object.keys(this.tasteStore.disliked_tracks));
        const recs = (recResp.recommendations ?? [])
          .map((r) => r.track)
          .filter((t) => !hidden.has(norm(primaryArtist(t.artist))) && !disliked.has(trackKey(t)))
          .slice(0, 16);
        const mixes = this.keptMixes(
          recResp.mixes?.length ? recResp.mixes : buildLocalDailyMixes(this.library, this.tasteStore, [...recs, ...trending], cfg),
          [...recs, ...trending],
        );
        const community_liked = community.most_liked.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
        const community_played = community.most_played.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
        const feeds: HomeFeeds = { recs, trending, community_liked, community_played, new_releases: [], mixes, loading: false };
        if (trending.length || recs.length || mixes.length || community_liked.length || community_played.length) this.home = { at: Date.now(), feeds };
        this.syncFollowedToServer();
        this.syncLikesToServer();
        return feeds;
      }
    }

    // Local-only opt-out or server fallback.
    void this.refreshTasteOnline();
    const [trending, community, ...similar] = await Promise.all([
      server.chart(),
      server.communityCharts(20),
      ...seeds.map((s) => server.similar(primaryArtist(s.artist), s.title).catch(() => [] as Track[])),
    ]);
    const hidden = new Set((this.library.hidden_artists ?? []).map(norm));
    const disliked = new Set(Object.keys(this.tasteStore.disliked_tracks));
    const known = new Set([...this.library.liked, ...seeds].map(trackKey));
    const per = new Map<string, number>();
    const recs: Track[] = [];
    for (let i = 0; recs.length < 24 && similar.some((l) => i < l.length); i++) {
      for (const l of similar) {
        const t = l[i];
        if (!t || known.has(trackKey(t)) || disliked.has(trackKey(t))) continue;
        const a = norm(primaryArtist(t.artist));
        if (hidden.has(a) || (this.tasteStore.artist_feedback[a] ?? 0) < 0) continue;
        if ((per.get(a) ?? 0) >= 2) continue;
        per.set(a, (per.get(a) ?? 0) + 1);
        known.add(trackKey(t));
        recs.push(t);
      }
    }
    const mixes = cfg.enabled
      ? this.keptMixes(buildLocalDailyMixes(this.library, this.tasteStore, [...recs, ...trending], cfg), [...recs, ...trending])
      : [];
    const community_liked = community.most_liked.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
    const community_played = community.most_played.filter((t) => !hidden.has(norm(primaryArtist(t.artist))));
    const feeds: HomeFeeds = { recs, trending, community_liked, community_played, new_releases: [], mixes, loading: false };
    if (trending.length || recs.length || mixes.length || community_liked.length || community_played.length) this.home = { at: Date.now(), feeds };
    this.syncFollowedToServer();
    this.syncLikesToServer();
    return feeds;
  }

  private async lyrics(t: Track): Promise<Lyrics | null> {
    const l = await server.lyrics(t).catch(() => null);
    if (!l || l.instrumental) return null;
    const offset_ms = this.lyricsOffsets[trackKey(t)] ?? 0;
    if (l.synced.length) return { synced: true, lines: l.synced.map((x) => ({ time_ms: x.time_ms, text: x.text })), source: PROVIDER_NAME[l.provider] ?? l.provider, offset_ms };
    const plain = (l.plain ?? "").split(/\r?\n/);
    return plain.some((x) => x.trim()) ? { synced: false, lines: plain.map((text) => ({ time_ms: null, text })), source: PROVIDER_NAME[l.provider] ?? l.provider, offset_ms } : null;
  }

  private async radioFrom(seed: Track[], context: string) {
    const base = shuffled(seed).slice(0, 6);
    const cfg = this.tasteCfg();
    if (cfg.enabled && cfg.server_collab) {
      const payload = buildServerRecommendPayload(this.library, this.tasteStore, cfg, "radio", base, [], 35, this.config.audio.hide_explicit);
      const resp = await server.tasteRecommend(payload).catch(() => null);
      if (resp?.recommendations?.length && this.tasteCfg().server_collab) {
        this.applyServerTasteResponse(resp);
        const tracks = mergeInto([...base], resp.recommendations.map((r) => r.track));
        this.playList(tracks, 0, context);
        return;
      }
    }
    const lists = await Promise.all(base.slice(0, 2).map((t) => server.similar(primaryArtist(t.artist), t.title).catch(() => [] as Track[])));
    const tracks = mergeInto([...base], lists.flat());
    this.playList(tracks, 0, context);
  }

  // ---- links ----
  private pageUrl(path: string) {
    return `${location.origin}${import.meta.env.BASE_URL.replace(/\/$/, "")}/${path}`;
  }
  /** A glyph.my/p/<id> link for `tracks` (signed in only, like the app);
   *  null when there is no account or the server said no. The link card
   *  shows `cover` (the playlist's own picture) and the theme's accent. */
  private async shortLink(name: string, tracks: Track[], kind: "track" | "playlist" | "album", cover?: string | null): Promise<string | null> {
    if (!this.account.isSignedIn() || !tracks.length) return null;
    try {
      const token = await this.account.validToken();
      const code = await encodeShare(name, tracks);
      const color = css(themeColors(this.config.visuals.theme).accent);
      const sha = cover ? await this.uploadSharePicture(cover, token) : null;
      const res = await server.shareCreate({ code, name, songs: tracks.length, kind, color, ...(sha ? { cover: sha } : {}) }, token);
      return res?.url || null;
    } catch {
      return null;
    }
  }
  /** Sends a playlist picture for a link card; its sha256, or null. */
  private async uploadSharePicture(url: string, token: string): Promise<string | null> {
    try {
      const blob = await (await fetch(url)).blob();
      if (!blob.size || blob.size > 512 * 1024) return null;
      const bytes = new Uint8Array(await blob.arrayBuffer());
      const sha = [...new Uint8Array(await crypto.subtle.digest("SHA-256", bytes))].map((b) => b.toString(16).padStart(2, "0")).join("");
      await server.syncCoverPut(token, sha, blob.type, bytes);
      return sha;
    } catch {
      return null;
    }
  }
  private async copyLink(link: string) {
    try { await navigator.clipboard.writeText(link); this.toast("toast.link_copied_plain"); } catch { /* no clipboard access */ }
    return link;
  }

  private makeHandlers(): Record<string, Handler> {
    const lib = () => this.library, q = () => this.queue, p = () => this.player;
    const playlist = (id: string) => lib().playlists.find((x) => x.id === id);
    const enc = encodeURIComponent;
    return {
      // ---- plugins (web-plugins.ts: looks, themes and texts; code needs the app) ----
      ...webPluginHandlers({
        config: () => this.config,
        setConfig: (f) => { f(this.config); save("config", this.config); this.emit("config", this.config); },
        toast: (key, kind) => this.toast(key, kind),
      }),
      // ---- background pictures (kept in this browser) ----
      backgrounds_list: () => bgList(),
      background_add: (a) => bgAdd(a.data),
      background_remove: (a) => bgRemove(a.id),
      // ---- player ----
      play: (a) => {
        if ("from" in a && a.from !== undefined) this.playingFrom = a.from?.list ?? null;
        if (!this.connect.transferTracks(a.tracks, a.index ?? 0)) this.playList(a.tracks, a.index ?? 0, a.context ?? null);
      },
      play_recent: () => {
        this.playingFrom = null;
        const songs = lib().recent.flatMap((r) => (r.kind === "song" ? [r.track] : []));
        if (songs.length && !this.connect.transferTracks(songs, 0)) this.playList(songs, 0, null);
      },
      play_shuffled: (a) => {
        if ("from" in a && a.from !== undefined) this.playingFrom = a.from?.list ?? null;
        const list = shuffled(a.tracks as Track[]);
        if (this.connect.transferTracks(list, 0)) return;
        p().shuffle = true; this.emit("player", { shuffle: true }); this.playList(list, 0, a.context ?? null);
      },
      set_playing_from: (a) => {
        this.playingFrom = (a.list as ListKey | null) ?? null;
      },
      toggle_play: () => {
        if (this.connect.isControlling()) {
          const rp = this.connect.remotePlayerDto();
          this.connect.sendCommand({ action: rp?.status === "playing" ? "pause" : "play" });
          return;
        }
        this.togglePlay();
      },
      pause: () => {
        if (this.connect.isControlling()) {
          this.connect.sendCommand({ action: "pause" });
          return;
        }
        this.pauseAction();
      },
      resume: () => {
        if (this.connect.isControlling()) {
          this.connect.sendCommand({ action: "play" });
          return;
        }
        this.playAction();
      },
      next: () => { if (!this.connect.sendCommand({ action: "next" })) this.advance(false); },
      previous: () => {
        if (this.connect.sendCommand({ action: "previous" })) return;
        if (p().position > 3 || (q().index === 0 && !(p().repeat === "all" && q().items.length > 1))) {
          this.engine.seek(0);
          p().position = 0;
          if (this.playTrackState) this.playTrackState.lastPos = 0;
          this.saveSessionNow();
          this.emit("player", { position: 0 });
          this.syncMediaPositionState(true);
        } else this.advance(true);
      },
      previous_song: () => {
        if (this.connect.sendCommand({ action: "previous" })) return;
        this.advance(true);
      },
      seek: (a) => {
        if (this.connect.sendCommand({ action: "seek", position_ms: Math.max(0, Math.round((a.position ?? 0) * 1000)) })) return;
        const dur = p().duration ?? (p().current?.duration_ms ? p().current!.duration_ms! / 1000 : null);
        const pos = dur != null ? Math.max(0, Math.min(a.position, dur)) : Math.max(0, a.position);
        p().position = pos;
        if (this.playTrackState) this.playTrackState.lastPos = pos;
        if (this.loaded) this.engine.seek(pos);
        this.saveSessionSoon(150);
        this.emit("player", { position: pos });
        this.syncMediaPositionState(true);
      },
      set_volume: (a) => {
        if (this.connect.sendCommand({ action: "volume", volume: a.volume })) return;
        p().volume = a.volume; p().muted = false; this.engine.setVolume(a.volume, false); this.config.player.volume = a.volume; save("config", this.config); this.emit("player", { volume: a.volume, muted: false });
      },
      toggle_mute: () => {
        if (this.connect.isControlling()) {
          const curVol = this.connect.remoteVolume() ?? 0.8;
          this.connect.sendCommand({ action: "volume", volume: curVol > 0.001 ? 0 : (this.config.player.volume || 0.8) });
          return;
        }
        p().muted = !p().muted; this.engine.setVolume(p().volume, p().muted); this.emit("player", { muted: p().muted });
      },
      set_shuffle: (a) => {
        if (this.connect.sendCommand({ action: "shuffle", on: !!a.on })) return;
        p().shuffle = !!a.on; this.config.player.shuffle = !!a.on; save("config", this.config); this.emit("player", { shuffle: !!a.on }); this.scheduleQueuePreload();
      },
      set_repeat: (a) => {
        if (this.connect.sendCommand({ action: "repeat", mode: String(a.mode ?? "off") })) return;
        p().repeat = a.mode; this.config.player.repeat = a.mode; save("config", this.config); this.emit("player", { repeat: a.mode }); this.scheduleQueuePreload();
      },
      set_loop: (a) => { p().loop_a = a.a; p().loop_b = a.b; this.emit("player", { loop_a: a.a, loop_b: a.b }); },
      set_radio: (a) => { this.radio = !!a.on; },
      radio_state: () => ({ on: this.radio, ok: null }),
      set_sleep: () => undefined,
      set_audio_fx: (a) => {
        const speed = Number.isFinite(Number(a.speed)) ? Math.max(0.5, Math.min(2.0, Number(a.speed))) : 1.0;
        const pitch_st = Number.isFinite(Number(a.pitch_st)) ? Math.max(-12, Math.min(12, Number(a.pitch_st))) : 0.0;
        const link_speed_pitch = Boolean(a.link_speed_pitch ?? true);
        const reverb_enabled = Boolean(a.reverb_enabled ?? false);
        const reverb_mix = reverb_enabled && Number.isFinite(Number(a.reverb_mix))
          ? Math.max(0, Math.min(1, Number(a.reverb_mix)))
          : 0.0;
        if (this.connect.sendCommand({
          action: "audio_fx",
          speed,
          pitch_st,
          link_speed_pitch,
          reverb_enabled,
          reverb_mix,
        })) return;
        this.engine.setAudioFx(speed, link_speed_pitch);
        const neutral = Math.abs(speed - 1.0) <= 0.005 && Math.abs(pitch_st) <= 0.05 && (!reverb_enabled || reverb_mix <= 0.005);
        p().audio_fx = neutral ? null : { speed, pitch_st, link_speed_pitch, reverb_enabled, reverb_mix };
        this.emit("player", { audio_fx: p().audio_fx });
        this.connect.reportLiveState();
      },
      resolve_versions: async (a) => {
        try {
          const r = await fetch(`${serverOrigin()}/v1/versions/resolve`, {
            method: "POST",
            headers: { "Content-Type": "application/json", "X-Glyph-Install-Id": installId() },
            body: JSON.stringify({ track: a.track }),
          });
          if (!r.ok) return { versions: [], cached: false };
          return await r.json();
        } catch {
          return { versions: [], cached: false };
        }
      },
      pick_version: async (a) => {
        try {
          const r = await fetch(`${serverOrigin()}/v1/versions/pick`, {
            method: "POST",
            headers: { "Content-Type": "application/json", "X-Glyph-Install-Id": installId() },
            body: JSON.stringify({ base: a.base, version: a.version, label: a.label, kind: a.kind }),
          });
          if (!r.ok) return { ok: false, versions: [] };
          return await r.json();
        } catch {
          return { ok: false, versions: [] };
        }
      },
      // ---- queue ----
      queue_add: (a) => {
        if (this.connect.isControlling()) {
          const tracks = (a.tracks as Track[]).slice(0, 100);
          if (tracks.length) this.connect.sendCommand({ action: "queue_add", tracks, next: Boolean(a.next) });
          return;
        }
        const qq = q(), at = (qq.index ?? -1) + 1 + (a.next ? 0 : qq.user);
        qq.items.splice(at, 0, ...(a.tracks as Track[]));
        qq.user += (a.tracks as Track[]).length;
        if (qq.index == null) { qq.index = 0; void this.start(qq.items[0], false); }
        this.saveQueue();
      },
      queue_remove: (a) => {
        if (this.connect.isControlling()) {
          const idx = this.connect.remoteUpcomingIndex(a.index);
          if (idx != null) this.connect.sendCommand({ action: "queue_remove", index: idx });
          return;
        }
        const qq = q(); qq.items.splice(a.index, 1); if (qq.index != null && a.index < qq.index) qq.index--; this.saveQueue();
      },
      queue_move: (a) => {
        if (this.connect.isControlling()) {
          const from = this.connect.remoteUpcomingIndex(a.from);
          const to = this.connect.remoteUpcomingIndex(a.to);
          if (from != null && to != null) this.connect.sendCommand({ action: "queue_move", from, to });
          return;
        }
        const qq = q(), cur = qq.index != null ? qq.items[qq.index] : null;
        const [it] = qq.items.splice(a.from, 1);
        qq.items.splice(a.to, 0, it);
        if (cur) qq.index = qq.items.indexOf(cur);
        this.saveQueue();
      },
      queue_clear: () => {
        if (this.connect.sendCommand({ action: "queue_clear" })) return;
        const qq = q(); qq.items = qq.index != null ? [qq.items[qq.index]] : []; qq.index = qq.items.length ? 0 : null; qq.user = 0; this.saveQueue();
      },
      queue_jump: (a) => {
        if (this.connect.isControlling()) {
          const idx = this.connect.remoteUpcomingIndex(a.index);
          if (idx != null) this.connect.sendCommand({ action: "queue_jump", index: idx });
          return;
        }
        const qq = q(); if (!qq.items[a.index]) return; qq.index = a.index; this.saveQueue(); void this.start(qq.items[a.index], true);
      },
      // ---- library ----
      like: (a) => {
        const l = lib();
        const k = trackKey(a.track);
        const tid = `${a.track.source}:${a.track.id}`;
        l.liked = a.on ? [a.track, ...l.liked.filter((t) => trackKey(t) !== k)] : l.liked.filter((t) => trackKey(t) !== k);
        l.liked_at = l.liked_at ?? {};
        if (a.on) {
          const maxTs = Object.values(l.liked_at).reduce((m, v) => (v > m ? v : m), 0);
          l.liked_at[tid] = Math.max(Date.now(), maxTs + 1);
        } else {
          delete l.liked_at[tid];
        }
        this.saveLibrary();
        if (!a.track.id.startsWith("local:") && this.config.sharing?.community_charts !== false) server.setCommunityLike(a.track, Boolean(a.on)).catch(() => {});
      },
      like_many: (a) => {
        const l = lib();
        const tracks = a.tracks as Track[];
        const ks = new Set(tracks.map(trackKey));
        const rest = l.liked.filter((t) => !ks.has(trackKey(t)));
        l.liked = a.on ? [...tracks, ...rest] : rest;
        l.liked_at = l.liked_at ?? {};
        if (a.on) {
          const maxTs = Object.values(l.liked_at).reduce((m, v) => (v > m ? v : m), 0);
          const top = Math.max(Date.now(), maxTs + tracks.length);
          tracks.forEach((t, i) => { l.liked_at![`${t.source}:${t.id}`] = Math.max(1, top - i); });
        } else {
          for (const t of tracks) delete l.liked_at[`${t.source}:${t.id}`];
        }
        this.saveLibrary();
        this.syncLikesToServer();
      },
      clear_liked: () => {
        const l = lib();
        if (!l.liked.length) return;
        l.liked = [];
        l.liked_at = {};
        l.liked_cleared_at = Math.max(Date.now(), (l.liked_cleared_at ?? 0) + 1);
        this.saveLibrary();
        this.syncLikesToServer();
      },
      playlist_create: (a) => {
        const id = `pl-${Date.now().toString(36)}`;
        const tracks: Track[] = a.tracks ?? [];
        const base = Date.now();
        const track_added_at: Record<string, number> = {};
        tracks.forEach((t, i) => { track_added_at[`${t.source}:${t.id}`] = base + i; });
        lib().playlists.unshift({
          id, name: a.name, tracks, created_at: base, local_only: !this.account.isSignedIn(),
          ...(tracks.length ? { track_added_at } : {}),
        });
        this.saveLibrary();
        return id;
      },
      playlist_rename: (a) => {
        const x = playlist(a.id);
        if (x) x.name = a.name;
        this.saveLibrary();
        if (x?.collab?.role === "member") void this.account.collabEdit(x.id, [], [], { name: a.name });
      },
      playlist_delete: (a) => {
        const x = playlist(a.id);
        if (!x) return;
        // Deleting a joined playlist means leaving it.
        if (x.collab?.role === "member") { void this.account.collabLeave(x.id); return; }
        lib().playlists = lib().playlists.filter((y) => y.id !== a.id);
        lib().playlist_trash = [{ id: x.id, name: x.name, playlist: x, at: Date.now() }, ...(lib().playlist_trash ?? [])].slice(0, 30);
        this.saveLibrary();
      },
      playlist_restore: (a) => {
        const it = (lib().playlist_trash ?? []).find((x) => x.id === a.id);
        if (!it?.playlist) return;
        lib().playlist_trash = (lib().playlist_trash ?? []).filter((x) => x.id !== a.id);
        lib().playlists.unshift(it.playlist);
        this.saveLibrary();
      },
      playlist_purge: (a) => { lib().playlist_trash = (lib().playlist_trash ?? []).filter((x) => x.id !== a.id); this.saveLibrary(); },
      playlist_add: (a) => {
        const x = playlist(a.id);
        if (x) {
          const added = a.tracks as Track[];
          if (x.collab?.role === "member") {
            // Change it here at once, then tell the server (it answers with the real list).
            const have = new Set(x.tracks.map((t) => `${t.source}:${t.id}`));
            const fresh = added.filter((t) => !have.has(`${t.source}:${t.id}`));
            const me = this.account.myUserId();
            x.track_added_at = x.track_added_at ?? {};
            x.track_added_by = x.track_added_by ?? {};
            const base = Date.now();
            fresh.forEach((t, i) => {
              const tid = `${t.source}:${t.id}`;
              x.track_added_at![tid] = base + i;
              if (me) x.track_added_by![tid] = me;
            });
            x.tracks.push(...fresh);
            this.saveLibrary();
            if (fresh.length) void this.account.collabEdit(x.id, fresh, []);
            return;
          }
          x.track_added_at = x.track_added_at ?? {};
          const maxTs = Object.values(x.track_added_at).reduce((m, v) => (v > m ? v : m), 0);
          const base = Math.max(Date.now(), maxTs + 1);
          added.forEach((t, i) => { x.track_added_at![`${t.source}:${t.id}`] = base + i; });
          // Added by the owner: no "added by" entry.
          if (x.track_added_by) for (const t of added) delete x.track_added_by[`${t.source}:${t.id}`];
          x.tracks.push(...added);
        }
        this.saveLibrary();
      },
      playlist_remove: (a) => {
        const x = playlist(a.id);
        if (x) {
          const [removed] = x.tracks.splice(a.index, 1);
          if (removed) {
            const tid = `${removed.source}:${removed.id}`;
            const gone = !x.tracks.some((t) => `${t.source}:${t.id}` === tid);
            if (gone && x.track_added_at) delete x.track_added_at[tid];
            if (gone && x.track_added_by) delete x.track_added_by[tid];
            if (gone && x.collab?.role === "member") {
              this.saveLibrary();
              void this.account.collabEdit(x.id, [], [tid]);
              return;
            }
          }
        }
        this.saveLibrary();
      },
      playlist_remove_many: (a) => {
        const x = playlist(a.id);
        if (!x) return;
        const drop = new Set<number>(a.indices);
        const before = x.tracks.map((t) => `${t.source}:${t.id}`);
        x.tracks = x.tracks.filter((_, i) => !drop.has(i));
        const present = new Set(x.tracks.map((t) => `${t.source}:${t.id}`));
        if (x.track_added_at) {
          for (const tid of Object.keys(x.track_added_at)) if (!present.has(tid)) delete x.track_added_at[tid];
        }
        if (x.track_added_by) {
          for (const tid of Object.keys(x.track_added_by)) if (!present.has(tid)) delete x.track_added_by[tid];
        }
        this.saveLibrary();
        if (x.collab?.role === "member") {
          const removed = [...new Set(before.filter((tid) => !present.has(tid)))];
          if (removed.length) void this.account.collabEdit(x.id, [], removed);
        }
      },
      playlist_move: (a) => {
        const x = playlist(a.id);
        if (x) { const [it] = x.tracks.splice(a.from, 1); x.tracks.splice(a.to, 0, it); }
        this.saveLibrary();
        if (x?.collab?.role === "member") void this.account.collabEdit(x.id, [], [], { order: x.tracks.map((t) => `${t.source}:${t.id}`) });
      },
      // The UI picks and encodes the picture (lib/picture.ts); it stays in the browser.
      playlist_set_cover: (a) => {
        const x = playlist(a.id);
        if (x?.collab?.role === "member") { this.toast("collab.owner_only", "info"); return; }
        if (x && typeof a.data === "string" && a.data.startsWith("data:image/")) { x.cover = a.data; this.saveLibrary(); }
      },
      playlist_remove_cover: (a) => { const x = playlist(a.id); if (x?.collab?.role === "member") { this.toast("collab.owner_only", "info"); return; } if (x) { x.cover = null; this.saveLibrary(); } },
      list_insert: (a) => {
        const l = a.list as ListKey, tr = a.track as Track, i = a.index as number;
        if (l.kind === "playlist") playlist(l.id)?.tracks.splice(i, 0, tr);
        else if (l.kind === "liked") lib().liked.splice(i, 0, tr);
        else if (l.kind === "recent") lib().recent.splice(i, 0, { kind: "song", track: tr });
        this.saveLibrary();
      },
      pin: (a) => { lib().pinned = a.on ? [...lib().pinned, a.list] : lib().pinned.filter((l) => !sameList(l, a.list)); this.saveLibrary(); },
      ...folderHandlers(lib, () => this.saveLibrary()),
      save_album: (a) => { const l = { ...a.list, tracks: [] } as ListKey; lib().saved_albums = a.on ? [...lib().saved_albums, l] : lib().saved_albums.filter((x) => !sameList(x, l)); this.saveLibrary(); },
      follow: (a) => {
        const wasFollowing = lib().followed.some((x) => norm(x) === norm(a.artist));
        lib().followed = a.on
          ? (wasFollowing ? lib().followed : [...lib().followed, a.artist])
          : lib().followed.filter((x) => norm(x) !== norm(a.artist));
        this.saveLibrary();
        if (wasFollowing !== Boolean(a.on)) {
          const cached = this.artists.get(norm(a.artist));
          if (cached?.info) {
            const next = Math.max(0, (cached.info.fans ?? 0) + (a.on ? 1 : -1));
            cached.info = { ...cached.info, fans: next > 0 ? next : null };
          }
          server.setArtistFollow(a.artist, Boolean(a.on)).catch(() => {});
        }
      },
      list_opened: (a) => { lib().recent_lists = [a.list, ...lib().recent_lists.filter((l) => !sameList(l, a.list))].slice(0, 20); this.saveLibrary(); },
      recent_remove: (a) => { lib().recent.splice(a.index, 1); this.saveLibrary(); },
      recent_remove_track: (a) => { const k = trackKey(a.track); lib().recent = lib().recent.filter((r) => !(r.kind === "song" && trackKey(r.track) === k)); this.saveLibrary(); },
      hide_sidebar: (a) => { lib().hidden_sidebar.push(a.id); this.saveLibrary(); },
      hide_artist: (a) => {
        const n = norm(a.artist);
        const cur = (lib().hidden_artists ?? []).filter((x) => norm(x) !== n);
        lib().hidden_artists = a.on ? [...cur, a.artist] : cur;
        this.saveLibrary();
      },
      hidden_artists: () => lib().hidden_artists ?? [],
      toggle_hidden_artist: (a) => this.handlers.hide_artist({ artist: a.name, on: !(lib().hidden_artists ?? []).some((x) => norm(x) === norm(a.name)) }),
      search_history_add: (a) => { lib().search_history = [a.item, ...lib().search_history.filter((x) => JSON.stringify(x) !== JSON.stringify(a.item))].slice(0, 20); this.saveLibrary(); },
      search_pick_feedback: (a) => {
        const cfg = this.tasteCfg();
        if (!cfg.enabled || !cfg.server_collab) return;
        const q = String(a.query ?? "").trim();
        const tr = a.track as Track | undefined;
        if (q.length < 2 || !tr || tr.id.startsWith("local:")) return;
        void server.recordSearchPick(q, tr, Number(a.listened_ms ?? 0), a.duration_ms != null ? Number(a.duration_ms) : null, Boolean(a.skipped)).catch(() => {});
      },
      search_history_remove: (a) => { lib().search_history.splice(a.index, 1); this.saveLibrary(); },
      recommend_feedback: (a) => {
        const k = norm(String(a.artist ?? ""));
        if (k) {
          if (a.preference == null) {
            delete this.tasteStore.artist_feedback[k];
            delete this.tasteStore.artist_skips[k];
          } else {
            this.tasteStore.artist_feedback[k] = Number(a.preference);
          }
          clearThemeMixCache(this.tasteStore);
          this.saveTaste();
          this.home = null;
          void this.homeFeeds().then((f) => this.emit("home", f));
        }
      },
      taste_profile: () => computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true),
      taste_mixes: () => this.currentDailyMixes(),
      taste_refresh: async () => {
        clearThemeMixCache(this.tasteStore);
        forgetSavedMixes(this.tasteStore);
        await this.refreshTasteOnline();
        this.home = null;
        void this.homeFeeds().then((f) => this.emit("home", f));
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_onboarding_catalog: async () => {
        const remote = await server.tasteOnboarding().catch(() => null);
        if (remote?.artists?.length) return remote;
        const chart = await server.chart().catch(() => [] as Track[]);
        return fallbackOnboardingCatalog(chart);
      },
      taste_onboarding_save: async (a) => {
        this.tasteStore.onboarding_artists = Array.isArray(a.artists) ? a.artists.map(String) : [];
        this.tasteStore.onboarding_tracks = Array.isArray(a.tracks) ? (a.tracks as Track[]) : [];
        this.tasteStore.onboarding_genres = Array.isArray(a.genres) ? a.genres.map(String) : [];
        this.tasteStore.onboarding_done = true;
        if (a.follow_artists === true) {
          for (const name of this.tasteStore.onboarding_artists) {
            if (!lib().followed.some((f) => norm(f) === norm(name))) lib().followed = [name, ...lib().followed];
          }
          this.saveLibrary();
        }
        clearThemeMixCache(this.tasteStore);
        forgetSavedMixes(this.tasteStore);
        this.saveTaste();
        this.home = null;
        void this.refreshTasteOnline().then(() => this.homeFeeds()).then((f) => this.emit("home", f));
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_dislike_track: (a) => {
        const tr = a.track as Track;
        const k = trackKey(tr);
        if (a.disliked) this.tasteStore.disliked_tracks[k] = tr;
        else delete this.tasteStore.disliked_tracks[k];
        clearThemeMixCache(this.tasteStore);
        this.saveTaste();
        this.saveLibrary();
        this.home = null;
        void this.homeFeeds().then((f) => this.emit("home", f));
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_tag_feedback: (a) => {
        const k = norm(String(a.tag ?? ""));
        if (k) {
          if (a.preference == null || a.preference === 0) delete this.tasteStore.tag_feedback[k];
          else this.tasteStore.tag_feedback[k] = Math.max(-1, Math.min(1, Number(a.preference)));
          clearThemeMixCache(this.tasteStore);
          forgetSavedMixes(this.tasteStore);
          this.saveTaste();
          this.home = null;
          void this.homeFeeds().then((f) => this.emit("home", f));
        }
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_version_feedback: (a) => {
        const k = norm(String(a.style ?? ""));
        if (k) {
          if (a.preference == null || a.preference === 0) delete this.tasteStore.version_feedback[k];
          else this.tasteStore.version_feedback[k] = Math.max(-1, Math.min(1, Number(a.preference)));
          clearThemeMixCache(this.tasteStore);
          forgetSavedMixes(this.tasteStore);
          this.saveTaste();
          this.home = null;
          void this.homeFeeds().then((f) => this.emit("home", f));
        }
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      taste_export: () => exportTaste(this.tasteStore),
      taste_import: (a) => {
        const n = importTaste(this.tasteStore, String(a.text ?? ""));
        if (!n) throw new Error("no taste data in this file");
        clearThemeMixCache(this.tasteStore);
        forgetSavedMixes(this.tasteStore, true);
        this.saveTaste();
        this.saveLibrary();
        this.home = null;
        void this.homeFeeds().then((f) => this.emit("home", f));
        return { imported: n, profile: computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true) };
      },
      taste_reset: () => {
        this.tasteStore = emptyTasteStore();
        this.saveTaste();
        this.saveLibrary();
        this.home = null;
        void this.homeFeeds().then((f) => this.emit("home", f));
        return computeTasteProfile(this.library, this.tasteStore, this.tasteCfg(), true);
      },
      // ---- data ----
      search: (a) => this.runSearch(String(a.query), 0, true),
      deezer_playlists: (a) => server.deezerPlaylists(String(a.query), a.id ? String(a.id) : undefined),
      search_more: (a) => this.runSearch(String(a.query), (this.search && this.search.query === a.query ? this.search.page : 0) + 1, true),
      home: () => this.homeFeeds(),
      artist: (a) => this.artistPage(String(a.name)),
      artist_photo: async (a) => {
        const pair = await this.handlers.artist_photo_pair(a) as { low?: string | null; medium?: string | null; high?: string | null };
        return this.config.storage.data_saver ? (pair?.low ?? null) : (pair?.high ?? pair?.medium ?? pair?.low ?? null);
      },
      artist_photo_pair: async (a) => {
        const name = String(a.name);
        const k = norm(primaryArtist(name));
        const ds = Boolean(this.config.storage.data_saver);
        const pgInfo = this.artists.get(k)?.info;
        const meta = this.artistMetaCache.get(k);
        let rawHigh = pgInfo?.photo ?? meta?.photo ?? null;
        let rawLow = pgInfo?.photo_low ?? meta?.photo_low ?? null;
        let rawMed = pgInfo?.photo_medium ?? meta?.photo_medium ?? null;
        if (!rawHigh && !rawLow && !rawMed) {
          const items = await this.fetchArtistsMeta([name]);
          rawHigh = items[0]?.photo ?? null;
          rawLow = items[0]?.photo_low ?? null;
          rawMed = items[0]?.photo_medium ?? null;
        }
        const high = !ds && rawHigh ? highQualityUrl(rawHigh) : null;
        const medium = !ds ? (rawMed ?? (rawHigh ? mediumQualityUrl(rawHigh) : null)) : null;
        const low = rawLow ?? (rawHigh ? lowQualityUrl(rawHigh) : null);
        return { low, medium, high };
      },
      artist_verified: async (a) => {
        const items = await this.fetchArtistsMeta([String(a.name)]);
        return Boolean(items[0]?.verified);
      },
      artists_meta: (a) => this.fetchArtistsMeta(Array.isArray(a.names) ? a.names.map(String) : []),
      unavailable_tracks: (a) => this.queryUnavailableTracks(Array.isArray(a.tracks) ? a.tracks : []),
      unavailable_state: () => [...this.unavailableKeys],
      album: (a) => this.albumTracks(String(a.title), String(a.artist)),
      album_meta: () => null,
      lyrics: (a) => this.lyrics(a.track),
      lyrics_alternatives: () => [],
      lyrics_pick: () => undefined,
      lyrics_offset: (a) => {
        this.lyricsOffsets[trackKey(a.track)] = a.offset_ms;
        save("lyrics_offsets", this.lyricsOffsets);
        this.account.scheduleSync();
      },
      add_suggestions: async (a) => {
        const own = playlist(a.id)?.tracks ?? [];
        const seed = (own.length ? own : lib().liked).slice(-2);
        const have = new Set(own.map(trackKey));
        const lists = seed.length ? await Promise.all(seed.map((t) => server.similar(primaryArtist(t.artist), t.title).catch(() => [] as Track[]))) : [await server.chart()];
        return mergeInto([], lists.flat()).filter((t) => !have.has(trackKey(t))).slice(0, 50);
      },
      song_radio: (a) => this.radioFrom([a.track], a.title ?? a.track.title),
      artist_radio: async (a) => { const pg = await this.artistPage(a.artist); if (pg.tracks.length) await this.radioFrom(pg.tracks, a.artist); },
      list_radio: (a) => {
        const l = a.list as ListKey;
        const seed = l.kind === "playlist" ? playlist(l.id)?.tracks ?? [] : l.kind === "album" ? l.tracks : lib().liked;
        if (seed.length) return this.radioFrom(seed, "Radio");
      },
      set_config: (a) => {
        const wasStats = this.config.stats.enabled;
        const wasDataSaver = Boolean(this.config.storage?.data_saver);
        const wasCommunity = this.config.sharing?.community_charts !== false;
        const prevTaste = { ...this.tasteCfg() };
        this.config = a.config;
        const nextCommunity = this.config.sharing?.community_charts !== false;
        if (wasCommunity && !nextCommunity) {
          this.syncedLikesKey = "";
          server.clearCommunityData().catch(() => {});
        } else if (!wasCommunity && nextCommunity) {
          this.syncLikesToServer();
        }
        const nextDataSaver = Boolean(this.config.storage?.data_saver);
        setServerDataSaver(nextDataSaver);
        this.engine.setDataSaver(nextDataSaver);
        if (wasDataSaver !== nextDataSaver) {
          this.artists.clear();
        }
        this.config.mcp = {
          enabled: Boolean(this.config.mcp?.enabled),
          mode: "server",
          port: this.config.mcp?.port ?? 0,
          token: this.config.mcp?.token ?? "",
          access: {
            playback: this.config.mcp?.access?.playback ?? "write",
            library: this.config.mcp?.access?.library ?? "read",
            stats: this.config.mcp?.access?.stats ?? "none",
            settings: this.config.mcp?.access?.settings ?? "write",
          },
        };
        save("config", this.config);
        this.emit("config", this.config);
        // Settings follow the account, like in the apps.
        this.account.scheduleSync();
        if (wasStats && !this.config.stats.enabled) {
          this.stats.clear();
          this.toast("stats.deleted", "info");
          this.account.scheduleSync(200);
        }
        const nextTaste = this.tasteCfg();
        if (prevTaste.enabled !== nextTaste.enabled || prevTaste.server_collab !== nextTaste.server_collab) {
          if (!nextTaste.enabled || !nextTaste.server_collab) {
            this.tasteStore.collab_recs = [];
            this.tasteStore.collab_contributors = 0;
            this.tasteStore.collab_model_ready = false;
            this.tasteStore.last_server_intent = null;
            this.tasteStore.server_mixes = [];
            this.saveTaste();
          }
          this.home = null;
          void this.homeFeeds().then((f) => this.emit("home", f));
          // Back on the server: the account gets what changed here meanwhile.
          if (nextTaste.enabled && nextTaste.server_collab) this.account.scheduleSync(200);
        }
        this.mcp.sync();
      },
      discord_status: () => this.discordStatusObj(),
      discord_set_token: (a) => {
        const tok = saveWebDiscordToken(String(a.token ?? ""));
        if (!tok) throw new Error("Invalid Discord token");
        this.syncWebDiscord();
        if (this.config.integrations?.discord_sync_token) this.account.scheduleSync(200);
        const st = this.discordStatusObj();
        this.emit("discord", st);
        return st;
      },
      discord_clear_token: () => {
        clearWebDiscordToken();
        this.syncWebDiscord();
        if (this.config.integrations?.discord_sync_token) this.account.scheduleSync(200);
        const st = this.discordStatusObj();
        this.emit("discord", st);
        return st;
      },
      discord_login: () => {
        throw new Error("Discord login is only available in the Android app");
      },
      // ---- links ----
      // `copy: false` (phone share menu) only returns the link.
      // Signed in: a short glyph.my/p/<id> link made from a share code (the
      // server only takes codes); else a search or album page of the web player.
      share: async (a) => {
        const out = (link: string) => (a.copy === false ? link : this.copyLink(link));
        if (a.track) {
          const link = this.config.sharing.glyph_links ? await this.shortLink(a.track.title, [a.track], "track") : null;
          return out(link ?? this.pageUrl(`search?q=${enc(`${primaryArtist(a.track.artist)} ${a.track.title}`)}`));
        }
        const l = a.list as ListKey | undefined;
        if (l?.kind === "album") return out(this.pageUrl(`album/${enc(l.artist)}/${enc(l.title)}`));
        const own = l?.kind === "playlist" ? playlist(l.id) : null;
        const tracks = own ? own.tracks : l?.kind === "liked" ? lib().liked : [];
        if (tracks.length) {
          const link = await this.shortLink(own?.name ?? "Liked Songs", tracks, "playlist", own?.cover);
          if (link) return out(link);
        }
        this.toast("web.app_only", "info");
        return null;
      },
      share_songs: async (a) => {
        const tracks = (a.tracks ?? []) as Track[];
        if (!tracks.length) return null;
        const out = (link: string) => (a.copy === false ? link : this.copyLink(link));
        const kind = a.kind === "album" ? "album" : a.kind === "song" ? "track" : "playlist";
        const link = await this.shortLink(String(a.title ?? "Glyph"), tracks, kind);
        return out(link ?? this.pageUrl(`search?q=${enc(`${primaryArtist(tracks[0].artist)} ${tracks[0].title}`)}`));
      },
      // A shared glyph.my/p/<id> link opened in the web player: its songs.
      share_open: async (a) => {
        const id = String(a.id ?? "");
        const item = await server.shareGet(id);
        const { name, tracks } = await decodeShare(item.code);
        return { kind: "share_preview", share_kind: item.kind, id, name: item.name?.trim() || name, code: item.code, link: `${serverOrigin()}/p/${id}`, author: item.author ?? null, tracks };
      },
      // "Add to library" on a shared playlist: a new playlist with its songs.
      share_save: async (a) => {
        const { name, tracks } = await decodeShare(String(a.code ?? ""));
        if (!tracks.length) return null;
        const id = `pl-${Date.now().toString(36)}`;
        lib().playlists.unshift({ id, name, tracks, created_at: Date.now(), local_only: !this.account.isSignedIn(), shared_by: (a.author as string | null) ?? null });
        this.saveLibrary();
        return id;
      },
      // Phone share menu: the browser's own share sheet, else copy.
      share_system: async (a) => {
        const text = String(a.text ?? "");
        const nav = navigator as Navigator & { share?: (d: ShareData) => Promise<void> };
        if (nav.share) {
          try {
            // Only the link, so the chat shows it as a link with its preview.
            await nav.share(/^https?:\/\//.test(text) ? { url: text } : { text });
            return;
          } catch (e) {
            if ((e as DOMException)?.name === "AbortError") return;
          }
        }
        await this.copyLink(text);
      },
      copy_text: async (a) => { await navigator.clipboard.writeText(String(a.text ?? "")); },
      copy_artist_link: (a) => {
        const link = this.pageUrl(`artist/${enc(a.artist)}`);
        return a.copy === false ? link : this.copyLink(link);
      },
      open_url: (a) => {
        const url = String(a.url);
        // mailto: / sms: hand off to the phone's app; a new tab would stay blank.
        if (/^(mailto|sms):/.test(url)) location.href = url;
        else window.open(url, "_blank", "noopener,noreferrer");
      },
      import_text: async (a) => {
        const text = String(a.text ?? "").trim();
        if (!text) return undefined;
        if (isSettingsCode(text)) return { kind: "settings", text };
        if (text.startsWith(SHARE_PREFIX)) {
          try {
            const { name, tracks } = await decodeShare(text);
            if (tracks.length) {
              return { kind: "share_preview", share_kind: "playlist", name, code: text, link: "", author: null, tracks };
            }
          } catch { /* fall through */ }
        }
        const id = shareLinkId(text);
        if (id) {
          try {
            return await this.handlers.share_open({ id });
          } catch { /* fall through */ }
        }
        this.toast("web.app_only", "info");
        return undefined;
      },
      // ---- settings backup & share (compatible with desktop & Android) ----
      settings_code: () => encodeSettings(this.config, VERSION),
      settings_file: () => ({ name: SETTINGS_FILE_NAME, text: settingsToJson(this.config, VERSION) }),
      settings_import: async (a) => {
        const sections = await decodeSettings(String(a.text ?? ""));
        const before = wire(this.config);
        const next = wire(this.config);
        const changed = applySharedSettings(next, sections);
        if (changed) {
          this.settingsUndo = before;
          this.config = next;
          save("config", this.config);
          this.emit("config", this.config);
          this.account.scheduleSync();
        }
        return { changed };
      },
      settings_undo: () => {
        if (!this.settingsUndo) return;
        this.config = this.settingsUndo;
        this.settingsUndo = null;
        save("config", this.config);
        this.emit("config", this.config);
        this.account.scheduleSync();
      },
      cover_path: (a) => a.track?.cover_url ?? null,
      track_album: async (a) => {
        const tr = a.track as Track | undefined;
        if (!tr || tr.album?.trim() || !this.coversAvailable || Date.now() < this.preloadCooldownUntil || !tr.title?.trim() || !tr.artist?.trim()) return null;
        return (await this.requestCoverMeta(tr, trackKey(tr)))?.album ?? null;
      },
      prefetch_hover: (a) => this.prefetchTrack(a.track as Track | undefined),
      warm_track: async (a) => {
        const t = a.track as Track | undefined;
        if (!t || Date.now() < this.preloadCooldownUntil) return false;
        this.warmCover(t);
        const src = await this.resolveTrack(t, false);
        return !!src;
      },
      onboarding_seen: () => save("onboarding_seen", true),
      diagnostics: () => `Glyph ${VERSION} (web) · ${navigator.userAgent}`,
      // ---- stats, account, profile & MCP ----
      stats_summary: (a) => (this.config.stats.enabled ? this.stats.summary((a.range as StatsRange) ?? "month") : null),
      stats_recap: (a) => (this.config.stats.enabled ? this.stats.recap(String(a.year ?? new Date().getFullYear())) : null),
      ...this.account.handlers(),
      ...this.mcp.handlers(),
      // ---- connect / remote playback ----
      devices_rescan: () => this.connect.rescan(),
      account_devices_open: (a) => this.connect.setPanelOpen(Boolean(a.open)),
      device_connect: (a) => this.connect.connect(String(a.id ?? "")),
      device_use_local: () => this.connect.useLocal(),
      device_select: () => this.connect.devicesJson(),
      // ---- music video ----
      video_search: async (a) => {
        const track = a.track as Track;
        const query = (a.query as string | null) ?? null;
        return server.videoSearch(track, query);
      },
      video_resolve: async (a) => server.videoResolve(String(a.id ?? "")),
      // ---- wrong song ("Not the right one") ----
      wrong_song_alternatives: async (a) => {
        const track = a.track as Track;
        const query = (a.query as string | null) ?? null;
        return server.matchAlternatives(track, query, this.config.providers.priority.filter((p) => WEB_SOURCES.includes(p)));
      },
      wrong_song_preview: async (a) => {
        const track = a.track as Track;
        const previewUrl = (a.preview_url as string | null) ?? null;
        this.stopWrongSongPreview();
        if (this.player.status === "playing") this.engine.pause();
        const k = `${track.source}:${track.id}`;
        const fallbackDur = (track.duration_ms ?? 0) / 1000;
        this.previewKey = k;
        this.previewDuration = fallbackDur;
        this.emit("wrong_song_preview", { key: k, status: "loading", position: 0, duration: fallbackDur, error: null });
        let url = this.previewUrlCache.get(k) ?? previewUrl;
        if (!url) {
          try {
            const res = await server.resolve(track, [track.source]);
            const src = direct(res.source);
            if (src && (src.kind === "stream" || src.kind === "preview")) url = src.url;
          } catch { /* handled below */ }
        }
        if (this.previewKey !== k) return;
        if (!url) {
          this.emit("wrong_song_preview", { key: k, status: "error", position: 0, duration: fallbackDur, error: "Preview unavailable in browser for this source" });
          return;
        }
        if (this.previewUrlCache.size >= 48) this.previewUrlCache.clear();
        this.previewUrlCache.set(k, url);
        const audio = new Audio(url);
        audio.preload = "auto";
        audio.volume = this.player.muted ? 0 : this.player.volume;
        this.previewAudio = audio;
        const currentDur = () => (Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : fallbackDur);
        audio.onloadedmetadata = () => {
          if (this.previewAudio !== audio) return;
          this.previewDuration = currentDur();
          this.emit("wrong_song_preview", { key: k, status: audio.paused ? "loading" : "playing", position: audio.currentTime || 0, duration: this.previewDuration, error: null });
        };
        audio.ontimeupdate = () => {
          if (this.previewAudio !== audio) return;
          const dur = currentDur();
          this.previewDuration = dur;
          this.emit("wrong_song_preview", { key: k, status: "playing", position: audio.currentTime || 0, duration: dur, error: null });
        };
        audio.onended = () => {
          if (this.previewAudio === audio) this.stopWrongSongPreview();
        };
        audio.onerror = () => {
          if (this.previewAudio === audio) this.emit("wrong_song_preview", { key: k, status: "error", position: 0, duration: fallbackDur, error: "Preview failed to load" });
        };
        await audio.play().catch(() => {
          if (this.previewAudio === audio) this.emit("wrong_song_preview", { key: k, status: "error", position: 0, duration: fallbackDur, error: "Playback blocked" });
        });
      },
      wrong_song_preview_stop: () => this.stopWrongSongPreview(),
      wrong_song_preview_seek: (a) => {
        const audio = this.previewAudio;
        const k = this.previewKey;
        const pos = Number(a.position ?? 0);
        if (!audio || !k || !Number.isFinite(pos)) return;
        const dur = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : this.previewDuration;
        const clamped = dur > 0 ? Math.min(dur, Math.max(0, pos)) : Math.max(0, pos);
        try { audio.currentTime = clamped; } catch { /* ignore while unbuffered */ }
        this.emit("wrong_song_preview", { key: k, status: audio.paused ? "paused" : "playing", position: clamped, duration: dur, error: null });
      },
      wrong_song_select: async (a) => {
        this.stopWrongSongPreview();
        const original = a.original as Track;
        const chosen = a.chosen as Track;
        const wrongProvider = (a.wrong_provider as ProviderId | null) ?? null;
        const wrongId = (a.wrong_id as string | null) ?? null;
        const report = await server.reportWrongMatch(original, chosen, wrongProvider, wrongId).catch(() => ({
          recorded: false, promoted: false, votes: 0, threshold: 3,
        }));
        if (this.player.current && trackKey(this.player.current) === trackKey(original)) {
          void this.start({ ...original, source: chosen.source, id: chosen.id }, true);
        }
        this.emit("toast", {
          text: "",
          key: report.promoted ? "toast.wrong_song_promoted" : "toast.wrong_song_saved",
          sub: original.title,
          kind: "ok",
        });
        return report;
      },
      // ---- not in a browser: answers that keep the UI calm ----
      download: (a) => {
        for (const t of (a.tracks ?? []) as Track[]) this.emit("download", { key: trackKey(t), progress: null, done: true });
        this.toast("web.app_only", "info");
      },
      download_cancel: (a) => {
        for (const t of (a.tracks ?? []) as Track[]) this.emit("download", { key: trackKey(t), progress: null, done: true });
      },
      downloaded_bytes: () => 0,
      output_devices: () => [],
      audio_outputs: () => [],
      playback_status: () => ({ mpd: { connected: null, error: null }, devices: null }),
      providers_cooling: () => [],
      update_state: () => ({ checking: false, installing: null, installed: false, error: null, status: { kind: "none" } }),
    };
  }

  private stopWrongSongPreview() {
    if (this.previewAudio) {
      this.previewAudio.pause();
      this.previewAudio.src = "";
      this.previewAudio = null;
    }
    this.previewKey = null;
    this.previewDuration = 0;
    this.emit("wrong_song_preview", { key: null, status: "stopped", position: 0, duration: 0, error: null });
  }
}

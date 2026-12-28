// Web backend: Glyph in a plain browser at glyph.my/web, no install. Search,
// resolve, lyrics, radio and the chart come from glyph-server's public /v1
// API (web-server.ts); sound plays straight from the provider (web-player.ts),
// never through the server. Settings, library, queue and recent lists stay in
// this browser (web-store.ts). What a browser cannot do (downloads, local
// files, yt-dlp, Cast / AirPlay / DLNA, MPD, plugin code, autostart,
// tray) is hidden in the UI (lib/web.ts `appOnly`); its commands answer
// harmlessly here. Commands follow the lists at the top of demo.ts and
// demo/*.ts.
import type { Backend } from "./backend";
import type { StatsRange } from "../pages/stats/types";
import type {
  BackendEvents, BackendState, Config, Library, ListKey, Lyrics, PlayerState, ProviderId, QueueState, RecentItem, Snapshot, Track,
} from "./types";
import { PROVIDER_NAME, isYoutubeCover, primaryArtist, trackKey } from "./types";
import { WebDiscovery } from "./web-discovery";
import { squarePictureFrom } from "../picture";
import { QueueUndo, WebDrift, smartOrder } from "./web-drift";
import { computeHomeTop, emptyLibrary, newPlaylistId, webLibraryHandlers } from "./web-library";
import { webPreviewHandlers } from "./web-preview";
import { direct, mergeInto, norm } from "./web-tracks";
import { WebAccountManager } from "./web-account";
import { DISCORD_APP_ID, WebDiscordGateway, clearWebDiscordToken, loadWebDiscordToken, saveWebDiscordToken } from "./web-discord";
import { WebConnectManager } from "./web-connect";
import { WebMcpManager } from "./web-mcp";
import { ApiError, server, serverOrigin, setServerDataSaver, type PlaybackCommandWire, type PlaybackSource } from "./web-server";
import { highQualityUrl, lowQualityUrl, mediumQualityUrl } from "../images";
import { PREFIX as SHARE_PREFIX, decodeShare, encodeShare, shareLinkId } from "./share-code";
import { css, themeColors } from "../theme";
import { SETTINGS_FILE_NAME, applySharedSettings, decodeSettings, encodeSettings, isSettingsCode, settingsToJson } from "./settings-share";
import { WebEngine } from "./web-player";
import { pwa } from "../pwa.svelte";
import { ERROR_CODES } from "../errors";
import { WebStats } from "./web-stats";
import { parseImportLink, readImportLink } from "./web-import";
import { privateCounts, privateOnStart, privateStatus, setPrivate } from "./private-listen";
import { activeBreaks, buildServerRecommendPayload, detectVersions, recordWebSessionEvent, excludedKeys, isTemporarySkip, recordFatigue } from "./web-taste";
import { cancelSoon, installId, load, save, saveSoon, LibraryStorage, watchLibrary, onStorageFailure, storageErrorCode } from "./web-store";
import { bgAdd, bgList, bgRemove } from "./bg-store";
import { webPluginHandlers } from "./web-plugins";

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

export type Handler = (a: Record<string, any>) => unknown;

/** Sources a browser can play: streams and previews, YouTube in its own player. */
const WEB_SOURCES: ProviderId[] = ["audius", "jamendo", "archive", "youtube"];
const VERSION = String(import.meta.env.VITE_GLYPH_VERSION ?? "0.0.0");

/** Statistics are on by default since 0.15.4: an "off" saved before that
 *  (here or synced from the account) was only the old default, so it is
 *  turned on once. An "off" saved after that stays off (same as Rust). */
function upgradeStats(c: Config): Config {
  if (c.stats?.default_on) return c;
  return { ...c, stats: { enabled: true, default_on: true } };
}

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
    stats: { enabled: true, default_on: true },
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

/** Deep copy, like Tauri's JSON bridge: the UI never holds our objects. */
const wire = <T>(v: T): T => (v === undefined ? v : (JSON.parse(JSON.stringify(v)) as T));

/** The library as JSON text per section. Comparing, saving and sending an edit
 *  all use this text, so the songs are written out only once. */
type LibraryText = Map<string, string>;
function libraryText(library: Library): LibraryText {
  const out: LibraryText = new Map();
  for (const [key, value] of Object.entries(library)) if (value !== undefined) out.set(key, JSON.stringify(value));
  return out;
}
const joinText = (sections: Iterable<[string, string]>) =>
  `{${Array.from(sections, ([key, json]) => `${JSON.stringify(key)}:${json}`).join(",")}}`;

/** The start waits this long for the server's first answer, then opens without it. */
const HEALTH_WAIT_MS = 250;
const HEALTH_TIMEOUT_MS = 8000;
/** Found albums and covers are saved together after this pause. */
const META_BATCH_MS = 1000;
const shuffled = <T>(a: T[]) => { const b = [...a]; for (let i = b.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [b[i], b[j]] = [b[j], b[i]]; } return b; };

type CoverLookup = { url: string | null; album: string | null };

const isRateLimit = (e: unknown): e is ApiError =>
  e instanceof ApiError && (e.status === 429 || e.code === "rate_limited" || e.code === "temporarily_blocked");

export class WebBackend implements Backend {
  readonly kind = "web" as const;
  private config: Config;
  private library = emptyLibrary();
  private readonly libraryStorage = new LibraryStorage();
  private notifyLibrary?: () => void;
  private queue: QueueState;
  private player: PlayerState;
  private state: BackendState = { kind: "connecting" };
  private subs = new Map<string, Set<(p: any) => void>>();
  private handlers: Record<string, Handler>;
  private engine: WebEngine;
  /** The current song's resolved source is loaded in the engine. */
  private loaded = false;
  /** Bumped on every new song; late answers for an old one are dropped. */
  private gen = 0;
  private skips = 0;
  private streamRetries = 0;
  private retryPosition = 0;
  private radio = false;
  private station?: WebDrift;
  private readonly queueUndo = new QueueUndo();
  private originalOrder?: Map<Track, number>;
  private readonly discovery: WebDiscovery;
  private lyricsOffsets: Record<string, number>;
  private stats: WebStats;
  private account: WebAccountManager;
  private connect: WebConnectManager;
  private discord: WebDiscordGateway;
  private mcp: WebMcpManager;
  private playTrackState: { key: string; listenedMs: number; countedPlay: boolean; lastPos: number; priv?: boolean } | null = null;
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
  /** Found albums and covers that still have to go into the library. */
  private foundMeta: { track: Track; album: string | null; url: string | null }[] = [];
  private foundMetaTimer?: ReturnType<typeof setTimeout>;
  private coverActive = 0;
  private lastCoverReqAt = 0;
  private coverTimer?: ReturnType<typeof setTimeout>;
  private coversAvailable = true;
  private preloadTimer = 0;
  private preloadCooldownUntil = 0;
  private preloadSeq = 0;
  /** The last try to prepare the next song near the end of this one. */
  private lateTry = { key: "", at: 0 };
  private playingFrom: ListKey | null = null;
  private lastMediaPosAt = 0;
  private lastMediaDur: number | null = null;
  private settingsUndo: Config | null = null;

  constructor() {
    onStorageFailure((error) => this.storageFailure(error));
    this.config = upgradeStats({ ...webConfig(), ...(load<Config>("config") ?? {}) });
    setServerDataSaver(Boolean(this.config.storage?.data_saver));
    this.config.taste = {
      enabled: this.config.taste?.enabled ?? true,
      server_collab: this.config.taste?.server_collab ?? true,
      metadata_enrichment: this.config.taste?.metadata_enrichment ?? true,
      drift_radio: this.config.taste?.drift_radio ?? false,
    };
    this.radio = this.config.taste.drift_radio === true;
    this.discovery = new WebDiscovery({
      isDriftPick: track => this.drift?.isPick(track) ?? false,
      config: () => this.config,
      library: () => this.library,
      editLibrary: (edit) => this.editLibrary(edit),
      scheduleSync: (delay) => this.account?.scheduleSync(delay),
      rememberSearch: (tracks) => this.mcp.rememberSearch(tracks),
      emit: (ev, value) => this.emit(ev, value),
    });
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
        this.config = upgradeStats(c);
        if (wasCommunity && !nextCommunity) this.discovery.resetLikesSync();
        else if (!wasCommunity && nextCommunity) this.discovery.syncLikesToServer();
        setServerDataSaver(Boolean(c.storage?.data_saver));
        this.engine?.setDataSaver(Boolean(c.storage?.data_saver));
        if (dsChanged) this.discovery.clearArtistPages();
        save("config", this.config);
        this.emit("config", this.config);
      },
      getLibrary: () => this.library,
      editLibrary: (edit) => this.editLibrary(edit, { sync: false }),
      getLyricsOffsets: () => this.lyricsOffsets,
      setLyricsOffsets: (o) => { this.lyricsOffsets = o; save("lyrics_offsets", this.lyricsOffsets); },
      getTaste: () => this.discovery.tasteStore,
      setTaste: (t) => {
        this.discovery.tasteStore = t;
        saveSoon("taste", () => this.discovery.tasteStore);
        this.library.disliked_tracks = Object.keys(this.discovery.tasteStore.disliked_tracks);
        this.library.snoozed_tracks = activeBreaks(this.discovery.tasteStore);
        this.discovery.clearReasons();
        this.discovery.invalidateHome();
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
      searchTracks: (q) => this.discovery.searchAll(q),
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
      phone: pwa.mobile,
      signedIn: () => this.account.isSignedIn(),
      backupAudio: (id, quality, signal) =>
        this.account.withToken((token) => server.youtubeAudio(token, id, quality, signal)),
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
            const priv = this.playTrackState.priv || !privateCounts(this.playTrackState.key);
            if (this.config.stats.enabled && !priv) this.stats.addTime(p.current, addMs);
            const durSec = p.duration ?? (p.current.duration_ms ? p.current.duration_ms / 1000 : 60);
            const threshMs = Math.max(5, Math.min(30, durSec / 2)) * 1000;
            // Private listening: the song counts nowhere.
            if (!priv && !this.playTrackState.countedPlay && this.playTrackState.listenedMs >= threshMs) {
              this.playTrackState.countedPlay = true;
              if (this.config.stats.enabled) this.stats.addPlay(p.current, this.activeAccountId);
              if (!p.current.id.startsWith("local:") && this.config.sharing?.community_charts !== false) server.recordCommunityPlay(p.current).catch(() => {});
              if (this.discovery.tasteCfg().enabled) {
                const wasSnoozed = this.discovery.isSnoozed(p.current);
                recordFatigue(this.discovery.tasteStore, p.current, true);
                if (wasSnoozed && !this.discovery.isSnoozed(p.current)) this.discovery.refreshSnoozes();
                const ak = norm(primaryArtist(p.current.artist));
                if (ak) this.discovery.tasteStore.artist_plays[ak] = (this.discovery.tasteStore.artist_plays[ak] ?? 0) + 1;
                const h = new Date().getHours();
                const bi = h >= 5 && h < 11 ? 0 : h >= 11 && h < 17 ? 1 : h >= 17 && h < 22 ? 2 : 3;
                this.discovery.tasteStore.time_buckets[bi] += 1;
                for (const st of detectVersions(p.current.title)) {
                  this.discovery.tasteStore.version_plays[st] = (this.discovery.tasteStore.version_plays[st] ?? 0) + 1;
                }
                const ctx = this.drift?.isPick(p.current) || this.queue.context?.toLowerCase().includes("radio") || this.queue.context?.toLowerCase().includes("mix")
                  ? "radio"
                  : "unknown";
                recordWebSessionEvent(this.discovery.tasteStore, {
                  title: p.current.title,
                  artist: p.current.artist,
                  album: p.current.album,
                  outcome: this.playTrackState.listenedMs >= durSec * 750 ? "completed" : "played",
                  context: ctx,
                });
                this.discovery.saveTaste();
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
              // This runs several times a second: a new try would cancel the last one.
              const key = trackKey(next);
              if (this.lateTry.key !== key || Date.now() - this.lateTry.at > 8_000) {
                this.lateTry = { key, at: Date.now() };
                void this.preloadQueue(++this.preloadSeq);
              }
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
        void this.recoverStream(m);
      },
    });
    this.engine.setVolume(this.player.volume, false);
    this.engine.setDataSaver(Boolean(this.config.storage?.data_saver));
    this.handlers = this.makeHandlers();
    this.mediaSession();
    if (this.player.current) this.metadata(this.player.current);
    if (typeof window !== "undefined") {
      this.notifyLibrary = watchLibrary(() => { void this.editLibrary(); });
      const flush = () => { this.saveSessionNow(); this.saveFoundMeta(); };
      window.addEventListener("pagehide", flush);
      window.addEventListener("beforeunload", flush);
      window.addEventListener("online", () => this.retryHealth());
      if (typeof document !== "undefined") {
        document.addEventListener("visibilitychange", () => {
          if (document.visibilityState === "hidden") {
            flush();
          } else {
            this.retryHealth();
            void this.editLibrary();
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
    const health = this.checkHealth();
    await this.editLibrary();
    // All of this is stored in the browser, so a slow or hanging connection
    // must not hold it back. A later answer arrives as a `backend` event.
    await Promise.race([health, new Promise((resolve) => setTimeout(resolve, HEALTH_WAIT_MS))]);
    this.connect.sync();
    const rest: Omit<Snapshot, "library"> = {
      config: this.config, queue: this.queue, player: this.player, backend: this.state,
      account: this.account.uiAccount(), version: VERSION, platform: "web", first_run: false, output_devices: [], update: null,
    };
    this.sentLibrary = this.uiLibrary();
    return { ...wire(rest), library: JSON.parse(joinText(this.sentLibrary)) as Library };
  }

  private healthCheck?: Promise<void>;
  /** Asks the server what it offers; `backend` tells the UI the result. */
  private checkHealth(): Promise<void> {
    this.healthCheck ??= this.askHealth().finally(() => { this.healthCheck = undefined; });
    return this.healthCheck;
  }

  private async askHealth() {
    const wasOffline = this.state.kind === "offline";
    const limit = new AbortController();
    const timer = setTimeout(() => limit.abort(new DOMException("signal timed out", "TimeoutError")), HEALTH_TIMEOUT_MS);
    try {
      const h = await server.health(limit.signal);
      this.state = h.protocol_version === 1 ? { kind: "ready", mode: "server" } : { kind: "incompatible", version: h.protocol_version };
      this.account.setAccountsAvailable(Boolean(h.accounts ?? h.capabilities?.includes("accounts") ?? true));
      this.coversAvailable = Boolean(h.covers ?? h.capabilities?.includes("covers") ?? true);
      if (wasOffline) this.discovery.dropHomeRequest();
    } catch (e) {
      this.state = { kind: "offline", reason: String((e as Error)?.message ?? e) };
    } finally {
      clearTimeout(timer);
    }
    this.emit("backend", this.state);
  }

  /** The connection may be back. A check still running began before that, so wait for its result first. */
  private retryHealth() {
    void Promise.resolve(this.healthCheck).then(() => {
      if (this.state.kind === "offline") return this.checkHealth();
    });
  }

  /** `init` listens before it asks for the snapshot, so no answer is lost in between. */
  async listenBackend(cb: (state: BackendState) => void): Promise<() => void> {
    return this.on("backend", cb);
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

  /** Gives an imported playlist the picture it has at its service, if it can be read. */
  private async importCover(id: string, url: string | null): Promise<void> {
    if (!url) return;
    try {
      const data = await squarePictureFrom(url);
      if (!this.library.playlists.find((p) => p.id === id)?.cover) await this.handlers.playlist_set_cover({ id, data });
    } catch { /* the playlist keeps the cover made of its songs */ }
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
          if ((album || (res?.url && !isYoutubeCover(res.url))) && this.tracksMissingMeta().has(trackKey(item.t))) {
            this.foundMeta.push({ track: item.t, album, url: res?.url ?? null });
            this.foundMetaTimer ??= setTimeout(() => this.saveFoundMeta(), META_BATCH_MS);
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

  private tracksMissingMeta() {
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
    return this.pendingLibraryMeta;
  }

  private backfillTrackMeta(target: Track, album?: string | null, coverUrl?: string | null): boolean {
    const k = trackKey(target);
    const cleanAl = album?.trim() || null;
    const cleanCv = coverUrl?.trim() && !isYoutubeCover(coverUrl.trim()) ? coverUrl.trim() : null;
    if (!cleanAl && !cleanCv) return false;
    const bySong = this.tracksMissingMeta();
    const patch = (tr: Track) => {
      let hit = false;
      if (cleanAl && !tr.album?.trim()) { tr.album = cleanAl; hit = true; }
      if (cleanCv && (!tr.cover_url?.trim() || isYoutubeCover(tr.cover_url))) { tr.cover_url = cleanCv; hit = true; }
      return hit;
    };
    let changed = false;
    for (const tr of bySong.get(k) ?? []) changed = patch(tr) || changed;
    if (cleanAl && cleanCv) bySong.delete(k);
    return changed;
  }

  /** One edit for everything found lately: a long list finds a cover every
   *  180 ms, and each edit saves the whole library. */
  private saveFoundMeta() {
    clearTimeout(this.foundMetaTimer);
    this.foundMetaTimer = undefined;
    const found = this.foundMeta;
    if (!found.length) return;
    this.foundMeta = [];
    void this.editLibrary(() => {
      let changed = false;
      for (const { track, album, url } of found) changed = this.backfillTrackMeta(track, album, url) || changed;
      return changed;
    }, { metadataOnly: true });
  }

  /** The library's sections for the UI, with those worked out from statistics and taste. */
  private uiLibrary(sections = libraryText(this.library)): LibraryText {
    sections.set("home_top", JSON.stringify(computeHomeTop(this.library, this.stats)));
    sections.set("snoozed_tracks", JSON.stringify(activeBreaks(this.discovery.tasteStore)));
    return sections;
  }

  /** The sections as the UI has them. Unset: the next event carries the whole library. */
  private sentLibrary?: LibraryText;

  /** Sends only the sections that changed (`{ __patch: {..} }`, like the native
   *  core), so lists that did not change are not redrawn. */
  private emitLibrary(next: LibraryText, whole: boolean) {
    const listeners = [...(this.subs.get("library") ?? [])];
    const sent = whole ? undefined : this.sentLibrary;
    // Nobody heard this one: a patch on top of it would miss something.
    this.sentLibrary = listeners.length ? next : undefined;
    if (!listeners.length) return;
    // A patch cannot take a section away.
    const base = sent && [...sent.keys()].every((key) => next.has(key)) ? sent : undefined;
    const changed = [...next].filter(([key, json]) => base?.get(key) !== json);
    if (!changed.length) return;
    const text = base ? `{"__patch":${joinText(changed)}}` : joinText(changed);
    for (const cb of listeners) cb(JSON.parse(text));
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
  private storageWarnings = new Map<string, number>();
  private storageFailure(error: unknown) {
    const code = error instanceof Error && error.message === ERROR_CODES.GX_LIB_001 ? error.message : storageErrorCode(error);
    const now = Date.now();
    if (now - (this.storageWarnings.get(code) ?? -Infinity) >= 60_000) {
      this.storageWarnings.set(code, now);
      this.emit("toast", { text: "", code, kind: "warn" });
    }
    return code;
  }
  // Retain the last committed serialization so a failed edit can be rolled
  // back without an extra deep copy of the library on every successful edit.
  private committedLibrary?: string;
  /** Apply the operation, never a stale tab's snapshot. Account switches are
   *  the only edits that replace the library. Notify the UI after commit. */
  private async editLibrary(
    edit?: (library: Library) => boolean | Library,
    { sync = true, metadataOnly = false } = {},
  ) {
    const owner = this.activeAccountId;
    let updated = false, written = false, replaced = false;
    let serialized: string | undefined;
    let sections: LibraryText | undefined;
    let editError: unknown;
    await this.libraryStorage.transact((json) => {
      if (owner !== this.activeAccountId) return;
      const signedIn = load<{ account: { id: string } }>("account")?.account?.id ?? null;
      if (owner !== signedIn) {
        // A different tab switched accounts. Restart with its session, too.
        window.location.reload();
        return;
      }
      if (json) {
        let saved: Library & { _owner?: string | null };
        try { saved = JSON.parse(json) ?? emptyLibrary(); }
        catch { throw new Error(ERROR_CODES.GX_LIB_001); }
        const { _owner = owner, ...library } = saved;
        this.committedLibrary = _owner === owner ? json : undefined;
        this.library = { ...emptyLibrary(), ...(_owner === owner ? library : {}) };
        this.pendingLibraryMeta = undefined;
        this.discovery.invalidateHome();
        updated = true;
      }
      let result: boolean | Library | undefined;
      try { result = edit?.(this.library); }
      catch (error) { editError = error; throw error; }
      if (!result) return;
      if (result !== true) {
        this.library = result;
        replaced = true;
        // Another account's library: its Home is not this one's.
        this.discovery.invalidateHome();
      }
      if (!metadataOnly) this.pendingLibraryMeta = undefined;
      if (this.library.playlist_trash) {
        const now = Date.now();
        this.library.playlist_trash = this.library.playlist_trash.filter((x) => now - (x.at ??= now) < 7 * 86_400_000);
      }
      written = true;
      sections = libraryText(this.library);
      serialized = joinText([["_owner", JSON.stringify(this.activeAccountId)], ...sections]);
      return serialized;
    }).catch((error) => {
      // Rolled back: compare with nothing, the next event sends everything.
      sections = undefined;
      this.sentLibrary = undefined;
      if ((written || editError) && owner === this.activeAccountId) {
        const { _owner, ...saved } = JSON.parse(this.committedLibrary ?? "{}");
        this.library = { ...emptyLibrary(), ...(_owner === undefined || _owner === owner ? saved : {}) };
        this.pendingLibraryMeta = undefined;
        this.discovery.invalidateHome();
      }
      if (editError) throw editError;
      const code = this.storageFailure(error);
      if (edit && !metadataOnly) throw new Error(code, { cause: error });
      written = false;
    });
    if (written) {
      this.committedLibrary = serialized;
      this.notifyLibrary?.();
      if (sync) this.account.scheduleSync();
    }
    if (written || updated) this.emitLibrary(this.uiLibrary(sections), updated || replaced);
  }

  private loadSessionData(accountId: string | null) {
    this.station = undefined;
    this.originalOrder = undefined;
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
    const member = this.account.isSignedIn();
    if (!member) {
      for (const p of WEB_SOURCES) if (enabled.includes(p) && !priority.includes(p)) priority.push(p);
      priority.sort((a, b) => Number(a === "youtube") - Number(b === "youtube"));
    }
    const youtubeOnly = member && Boolean(this.config.providers.youtube_only);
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

  private resolveTrack(t: Track, foreground = false, queueCheck = false, skipNegativeCache = false): Promise<PlaybackSource | null> {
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
    if (inflight) return foreground ? inflight : inflight.catch(() => null);

    const job = (async () => {
      try {
        const r = await server.resolve(t, priority, youtubeOnly, queueCheck);
        let src = direct(r.source);
        if (src?.kind === "embed" && src.provider !== "youtube") src = null;
        if (src?.provider === "youtube" && src.kind !== "embed") {
          const id = r.matched?.source === "youtube" ? r.matched.id : r.matched?.external_ids?.youtube;
          src = id && /^[A-Za-z0-9_-]{11}$/.test(id) ? { kind: "embed", provider: "youtube", embed_id: id } : null;
        }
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
        } else if (e instanceof ApiError && [404, 410].includes(e.status)) {
          this.resolvedCache.set(cacheKey, { src: null, expiresAt: Date.now() + 60_000 });
          return null;
        }
        throw e;
      } finally {
        this.resolving.delete(cacheKey);
      }
    })();

    this.resolving.set(cacheKey, job);
    return foreground ? job : job.catch(() => null);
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
    // The next song does not wait for the check of the whole queue.
    if (!this.unavailableKeys.has(trackKey(upcoming[0]))) void this.resolveTrack(upcoming[0], false, true);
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
      if (gen === this.gen) void this.recoverStream(String((e as Error)?.message ?? e));
    }
  }

  /** Refresh the source without starting a new queue item or counting a second play. */
  private async recoverStream(reason: string, explicitCode?: string) {
    const p = this.player, track = p.current;
    if (!track || p.status === "error" || p.status === "paused") return;
    const at = p.position;
    if (at >= this.retryPosition + 15) this.streamRetries = 0;
    if (this.streamRetries < 2 && !["embed_unsupported", "server_audio"].includes(reason)) {
      const gen = ++this.gen;
      this.loaded = false;
      // Without any sound a phone would put the page to sleep before the retry.
      if (typeof document !== "undefined" && document.hidden) this.engine.beginTransition();
      else this.engine.stop();
      this.setStatus("loading");
      this.retryPosition = at;
      const { priority, youtubeOnly } = this.resolveParams();
      this.resolvedCache.delete(this.resolveCacheKey(track, priority, youtubeOnly));
      await new Promise(resolve => setTimeout(resolve, ++this.streamRetries === 1 ? 300 : 1200));
      if (gen !== this.gen || this.connect.isControlling()) return;
      let src: PlaybackSource | null;
      try {
        src = await this.resolveTrack(track, true, false, true);
      } catch (e) {
        if (gen !== this.gen || this.connect.isControlling()) return;
        if (isRateLimit(e)) return this.unplayable("rate_limit", e.errorCode);
        return void this.recoverStream(reason, e instanceof ApiError ? e.errorCode : explicitCode);
      }
      if (gen !== this.gen || this.connect.isControlling()) return;
      if (!src) return void this.recoverStream(reason, explicitCode);
      if (at > 0 && !p.preview && src.kind === "preview") return this.unplayable(reason);
      p.source = src.provider;
      p.preview = src.kind === "preview";
      this.emit("player", { source: p.source, preview: p.preview });
      return this.loadResolved(gen, src, p.position);
    }
    if (reason === "server_failed") this.serverFailed();
    this.unplayable(reason, explicitCode);
  }

  /** Make `t` the current song and, with `play`, start it from `start` seconds. */
  private async start(t: Track, play: boolean, start = 0) {
    const gen = ++this.gen;
    this.streamRetries = 0;
    this.retryPosition = start;
    const p = this.player;
    const key = trackKey(t);
    // A section saved for this song: it plays only that part, over and over.
    const saved = this.config.player.saved_loops?.[key];
    if (saved && (start < saved[0] || start >= saved[1])) start = saved[0];
    const resumingRestored = !this.loaded && this.playTrackState?.key === key && start > 0;
    const cached = play ? this.peekResolvedTrack(t) : undefined;
    this.loaded = false;
    if (!play || cached === null) {
      this.engine.stop();
    } else if (cached === undefined) {
      this.engine.beginTransition();
    }
    // Private listening: "next song" turns into this one; a different song ends it.
    if (play && privateOnStart(key)) this.emit("private", { active: false });
    const priv = !privateCounts(key);
    this.playTrackState = resumingRestored
      ? { ...this.playTrackState!, lastPos: start, priv }
      : { key, listenedMs: 0, countedPlay: false, lastPos: start, priv };
    Object.assign(p, {
      current: t,
      position: start,
      duration: t.duration_ms ? t.duration_ms / 1000 : (resumingRestored ? p.duration : null),
      source: cached ? cached.provider : t.source,
      preview: cached ? cached.kind === "preview" : false,
      error: null,
      loop_a: saved ? saved[0] : null,
      loop_b: saved ? saved[1] : null,
      status: play ? "loading" : "paused",
    });
    this.saveSessionNow();
    this.emit("player", { ...p });
    this.syncMediaPlaybackState();
    this.syncMediaPositionState(true);
    this.metadata(t);
    if (!play) return;
    if (!priv) {
      this.addRecent(t);
      this.account.scheduleRecentUpdate();
    }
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
      if (isRateLimit(e)) return this.unplayable("rate_limit", e.errorCode);
      return this.recoverStream("network_error", e instanceof ApiError ? e.errorCode : undefined);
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
  private unplayable(reason: string, explicitCode?: string) {
    const p = this.player;
    const code = explicitCode ?? ({
      early_end: ERROR_CODES.GX_PLAY_032, audio_timeout: ERROR_CODES.GX_PLAY_034,
      network_error: ERROR_CODES.GX_PLAY_005, decode_error: ERROR_CODES.GX_PLAY_004,
      format_unsupported: ERROR_CODES.GX_PLAY_002, no_source: ERROR_CODES.GX_SRC_001,
      server_failed: ERROR_CODES.GX_SRV_021,
    } as Record<string, string>)[reason] ?? ERROR_CODES.GX_PLAY_001;
    const interrupted = p.position > 0 || ["early_end", "network_error", "audio_timeout", "rate_limit", "server_failed"].includes(reason);
    if (p.current && !interrupted && reason === "no_source") {
      this.markUnavailable(p.current, false);
    }
    p.error = reason;
    this.loaded = false;
    const many = this.skips >= Math.min(5, this.queue.items.length - 1);
    if (!interrupted && this.config.playback.skip_unplayable && !many && this.hasNext()) {
      this.skips++;
      this.emit("toast", { text: "toast.skipped", key: "toast.skipped", code, kind: "info" });
      this.advance(false, true);
      return;
    }
    this.skips = 0;
    this.engine.stop();
    const key = reason === "no_source" ? "toast.no_source" : reason === "server_failed" ? "toast.server_song_down" : "toast.player_error";
    this.emit("toast", { text: key, key, vars: { e: p.current?.title ?? code }, code, kind: "warn" });
    p.status = "error";
    this.emit("player", { status: "error", error: reason, position: p.position });
    this.saveSessionNow();
    this.syncMediaPlaybackState();
    this.syncMediaPositionState(true);
  }

  private hasNext() {
    const q = this.queue;
    return q.index != null && (q.index + 1 < q.items.length || this.player.repeat === "all");
  }

  private get drift() {
    const cfg = this.discovery.tasteCfg();
    return this.radio && cfg.enabled && cfg.drift_radio && this.station?.queue === this.queue ? this.station : undefined;
  }

  private deal(tracks: Track[]) {
    const list = shuffled(tracks);
    return this.config.playback.shuffle === "random" ? list : smartOrder(list, this.library, this.discovery.tasteStore);
  }

  private advance(back: boolean, auto = false) {
    const q = this.queue, p = this.player;
    if (q.index == null || !q.items.length) return;
    if (!auto && !back && this.playTrackState && !this.playTrackState.priv && privateCounts(this.playTrackState.key)) {
      if (this.playTrackState.listenedMs > 1000 && this.playTrackState.listenedMs < 30_000 && !this.playTrackState.countedPlay) {
        if (this.config.stats.enabled) this.stats.addSkip(p.current);
        if (this.discovery.tasteCfg().enabled && p.current) {
          const ak = norm(primaryArtist(p.current.artist));
          if (!recordFatigue(this.discovery.tasteStore, p.current, false)) {
            if (ak) this.discovery.tasteStore.artist_skips[ak] = (this.discovery.tasteStore.artist_skips[ak] ?? 0) + 1;
            for (const st of detectVersions(p.current.title)) {
              this.discovery.tasteStore.version_skips[st] = (this.discovery.tasteStore.version_skips[st] ?? 0) + 1;
            }
            const ctx = this.drift?.isPick(p.current) || this.queue.context?.toLowerCase().includes("radio") || this.queue.context?.toLowerCase().includes("mix")
              ? "radio"
              : "unknown";
            recordWebSessionEvent(this.discovery.tasteStore, {
              title: p.current.title,
              artist: p.current.artist,
              album: p.current.album,
              outcome: this.playTrackState.listenedMs < 20_000 ? "skipped_early" : "skipped_mid",
              context: ctx,
            });
          } else if (this.discovery.isSnoozed(p.current)) {
            this.discovery.refreshSnoozes();
          }
          this.discovery.saveTaste();
        }
      }
    }
    if (auto && p.repeat === "one" && p.current) {
      if (this.discovery.tasteCfg().enabled && !this.playTrackState?.priv && privateCounts(trackKey(p.current))) {
        const ak = norm(primaryArtist(p.current.artist));
        if (ak) {
          this.discovery.tasteStore.artist_replays ??= {};
          this.discovery.tasteStore.artist_replays[ak] = (this.discovery.tasteStore.artist_replays[ak] ?? 0) + 1;
        }
        recordWebSessionEvent(this.discovery.tasteStore, {
          title: p.current.title,
          artist: p.current.artist,
          album: p.current.album,
          outcome: "replayed",
          context: "explicit",
        });
        this.discovery.saveTaste();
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
    const station = this.drift;
    const skipped = !auto && (this.playTrackState?.listenedMs ?? 0) < 30_000;
    if (!back && station && !(skipped && isTemporarySkip(this.discovery.tasteStore, q.items[q.index]))
      && station.observe(q.items[q.index], skipped)) {
      station.steer(station.mode, this.library, this.discovery.tasteStore, this.config.audio.hide_explicit, true);
    }
    let i = q.index + (back ? -1 : 1);
    if (i >= q.items.length) {
      if (p.repeat === "all") {
        if (p.shuffle) q.items = this.deal(q.items);
        i = 0;
      }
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
    if (!back) q.user = Math.max(0, q.user - 1);
    this.saveQueue();
    void this.start(q.items[i], true);
  }

  /** Queue ran out with "continue with similar songs" on. */
  private async extendRadio(seed: Track) {
    const p = this.player;
    const q = this.queue, gen = this.gen;
    this.engine.beginTransition();
    this.loaded = false;
    p.position = 0;
    p.error = null;
    p.duration = seed.duration_ms ? seed.duration_ms / 1000 : p.duration;
    p.status = "loading";
    this.emit("player", { status: "loading", position: 0, duration: p.duration, error: null });
    this.syncMediaPlaybackState();
    this.syncMediaPositionState(true);
    const cfg = this.discovery.tasteCfg();
    const station = cfg.enabled && cfg.drift_radio ? (this.drift ?? new WebDrift(q, seed)) : undefined;
    const have = new Set(this.queue.items.map(trackKey));
    let more: Track[] = [];
    if (cfg.enabled && cfg.server_collab) {
      const recentSeeds = station ? [station.anchor] : [seed, ...this.queue.items.slice(-4).reverse()];
      const payload = buildServerRecommendPayload(this.library, this.discovery.tasteStore, cfg, "radio", recentSeeds, [], 30, this.config.audio.hide_explicit);
      const resp = await server.tasteRecommend(payload).catch(() => null);
      if (resp?.recommendations?.length && this.discovery.tasteCfg().server_collab) {
        this.discovery.applyServerTasteResponse(resp);
        more = resp.recommendations.map((r) => r.track);
      }
    }
    if (!more.length && station) {
      const key = norm(primaryArtist(station.anchor.artist));
      const related = this.discovery.tasteStore.artist_tags[key]?.similar ?? [];
      const artists = [...new Set([primaryArtist(station.anchor.artist), ...related.slice(0, 3)])];
      const pages = await Promise.all(artists.map((a) => this.discovery.artistPage(a).catch(() => null)));
      more = pages.flatMap((page) => page?.tracks.slice(0, 10) ?? []);
    } else if (!more.length) {
      more = await server.similar(primaryArtist(seed.artist), seed.title).catch(() => [] as Track[]);
      this.discovery.rememberSimilar(more, seed);
    }
    if (q !== this.queue || gen !== this.gen || q.index == null) return;
    if (q.index + 1 < q.items.length) {
      q.index++;
      q.user = Math.max(0, q.user - 1);
      this.saveQueue();
      void this.start(q.items[q.index], true);
      return;
    }
    if (!this.radio || (station && !(this.discovery.tasteCfg().enabled && this.discovery.tasteCfg().drift_radio))) {
      this.engine.stop();
      this.setStatus("paused");
      return;
    }
    const hidden = new Set((this.library.hidden_artists ?? []).map(norm));
    const disliked = excludedKeys(this.discovery.tasteStore);
    const add = station ? station.refill(more, this.library, this.discovery.tasteStore, this.config.audio.hide_explicit) : more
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
    this.station = station;
    this.playingFrom = null;
    if (station && !q.context?.startsWith("Glyph Drift · ")) q.context = "Glyph Drift · " + seed.title;
    q.items.push(...add);
    q.index++;
    this.saveQueue();
    void this.start(q.items[q.index], true);
  }

  private playList(tracks: Track[], index: number, context: string | null, startSec = 0, play = true, original?: Track[]) {
    if (!tracks[index]) return;
    this.station = undefined;
    this.originalOrder = undefined;
    if (this.player.shuffle) {
      this.originalOrder = new Map((original ?? tracks).map((t, i) => [t, i]));
      if (!original) {
        tracks = [tracks[index], ...this.deal(tracks.filter((_, i) => i !== index))];
        index = 0;
      }
    }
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
    void this.editLibrary((lib) => {
      lib.recent = [item, ...lib.recent.filter((r) => !(r.kind === "song" && trackKey(r.track) === k))].slice(0, 1000);
      return true;
    }).catch(() => { /* storageFailure already reported the failed write */ });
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
    // iOS shows these two instead of the previous and next buttons.
    if (pwa.ios) return;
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
    const cfg = this.discovery.tasteCfg();
    if (cfg.enabled && cfg.server_collab) {
      const payload = buildServerRecommendPayload(this.library, this.discovery.tasteStore, cfg, "radio", base, [], 35, this.config.audio.hide_explicit);
      const resp = await server.tasteRecommend(payload).catch(() => null);
      if (resp?.recommendations?.length && this.discovery.tasteCfg().server_collab) {
        this.discovery.applyServerTasteResponse(resp);
        const excluded = excludedKeys(this.discovery.tasteStore);
        const tracks = mergeInto([...base], resp.recommendations.map((r) => r.track).filter(t => !excluded.has(trackKey(t))));
        this.playList(tracks, 0, context);
        return;
      }
    }
    const lists = await Promise.all(base.slice(0, 2).map((t) => server.similar(primaryArtist(t.artist), t.title).catch(() => [] as Track[])));
    lists.forEach((list, i) => this.discovery.rememberSimilar(list, base[i]));
    const excluded = excludedKeys(this.discovery.tasteStore);
    const tracks = mergeInto([...base], lists.flat().filter(t => !excluded.has(trackKey(t))));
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
        const list = this.deal(a.tracks as Track[]);
        if (this.connect.transferTracks(list, 0)) return;
        p().shuffle = true; this.emit("player", { shuffle: true }); this.playList(list, 0, a.context ?? null, 0, true, a.tracks);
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
        const qq = q(), first = (qq.index ?? -1) + 1 + qq.user;
        if (!!a.on !== p().shuffle) {
          let rest = qq.items.slice(first);
          if (a.on) {
            this.originalOrder = new Map(rest.map((t, i) => [t, i]));
            rest = this.deal(rest);
          } else if (this.originalOrder) {
            const order = this.originalOrder;
            rest.sort((a, b) => (order.get(a) ?? Infinity) - (order.get(b) ?? Infinity));
            this.originalOrder = undefined;
          }
          qq.items = [...qq.items.slice(0, first), ...rest];
          this.saveQueue();
        }
        p().shuffle = !!a.on; this.config.player.shuffle = !!a.on; save("config", this.config); this.emit("player", { shuffle: !!a.on }); this.scheduleQueuePreload();
      },
      set_repeat: (a) => {
        if (this.connect.sendCommand({ action: "repeat", mode: String(a.mode ?? "off") })) return;
        p().repeat = a.mode; this.config.player.repeat = a.mode; save("config", this.config); this.emit("player", { repeat: a.mode }); this.scheduleQueuePreload();
      },
      set_loop: (a) => { p().loop_a = a.a; p().loop_b = a.b; this.emit("player", { loop_a: a.a, loop_b: a.b }); },
      set_radio: (a) => { this.radio = !!a.on; },
      radio_state: () => ({ on: this.radio, ok: null }),
      drift_control: (a) => {
        const station = this.drift;
        if (!station || this.connect.isControlling()) return null;
        if (a.mode === "status") return station.mode;
        if (!["auto", "stay", "deep", "switch", "surprise"].includes(a.mode)) return null;
        const active = station.steer(a.mode, lib(), this.discovery.tasteStore, this.config.audio.hide_explicit);
        if (active) this.saveQueue();
        return active;
      },
      set_sleep: () => undefined,
      playback_stats: () => this.engine.stats(),
      set_private: (a) => { setPrivate(a.mins != null ? Number(a.mins) : null, Boolean(a.next_song), Boolean(a.indefinite)); },
      private_status: () => privateStatus(),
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
        const qq = q(), offset = a.index - (qq.index ?? -1) - 1;
        if (offset >= 0 && offset < qq.user) qq.user--;
        qq.items.splice(a.index, 1); if (qq.index != null && a.index < qq.index) qq.index--; this.saveQueue();
      },
      queue_move: (a) => {
        if (this.connect.isControlling()) {
          const from = this.connect.remoteUpcomingIndex(a.from);
          const to = this.connect.remoteUpcomingIndex(a.to);
          if (from != null && to != null) this.connect.sendCommand({ action: "queue_move", from, to });
          return;
        }
        const qq = q(), cur = qq.index != null ? qq.items[qq.index] : null;
        const start = (qq.index ?? -1) + 1;
        const wasManual = a.from < start + qq.user;
        if (wasManual && a.to >= start + qq.user) qq.user--;
        else if (!wasManual && a.to < start + qq.user) qq.user++;
        const [it] = qq.items.splice(a.from, 1);
        qq.items.splice(a.to, 0, it);
        if (cur) qq.index = qq.items.indexOf(cur);
        this.saveQueue();
      },
      queue_clear: () => {
        if (this.connect.sendCommand({ action: "queue_clear" })) return;
        const token = this.queueUndo.clear(q(), this.gen);
        if (token) this.saveQueue();
        return token;
      },
      queue_undo: ({ token }) => {
        if (this.connect.isControlling() || !this.queueUndo.restore(q(), this.gen, token)) return false;
        this.saveQueue();
        return true;
      },
      queue_jump: (a) => {
        if (this.connect.isControlling()) {
          const idx = this.connect.remoteUpcomingIndex(a.index);
          if (idx != null) this.connect.sendCommand({ action: "queue_jump", index: idx });
          return;
        }
        const qq = q(); if (!qq.items[a.index]) return;
        qq.user = Math.max(0, qq.user - Math.max(0, a.index - (qq.index ?? -1)));
        qq.index = a.index; this.saveQueue(); void this.start(qq.items[a.index], true);
      },
      ...webLibraryHandlers({
        library: lib,
        config: () => this.config,
        account: this.account,
        editLibrary: (edit) => this.editLibrary(edit),
        syncLikesToServer: () => this.discovery.syncLikesToServer(),
        cachedArtist: (key) => this.discovery.cachedArtist(key),
        toast: (key, kind) => this.toast(key, kind),
      }),
      ...this.discovery.handlers(),
      playlist_check_feedback: (a) => {
        const cfg = this.discovery.tasteCfg();
        if (!cfg.enabled || !cfg.server_collab || this.config.storage.data_saver) throw new Error("offline");
        if (this.account.isSignedIn()) {
          return this.account.withToken(token => server.playlistCheckFeedback(a.keys, a.vote, token));
        }
        if (a.vote != null) throw new Error("signed_out");
        return server.playlistCheckFeedback(a.keys);
      },
      track_artists: (a) => server.trackArtists(a.ids),
      unavailable_tracks: (a) => this.queryUnavailableTracks(Array.isArray(a.tracks) ? a.tracks : []),
      unavailable_state: () => [...this.unavailableKeys],
      // The browser has no local files: every local song is on another device.
      local_here: () => [],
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
      artist_radio: async (a) => { const pg = await this.discovery.artistPage(a.artist); if (pg.tracks.length) await this.radioFrom(pg.tracks, a.artist); },
      list_radio: (a) => {
        const l = a.list as ListKey;
        const seed = l.kind === "playlist" ? playlist(l.id)?.tracks ?? [] : l.kind === "album" ? l.tracks : lib().liked;
        if (seed.length) return this.radioFrom(seed, "Radio");
      },
      set_config: (a) => {
        const wasStats = this.config.stats.enabled;
        const wasDataSaver = Boolean(this.config.storage?.data_saver);
        const wasCommunity = this.config.sharing?.community_charts !== false;
        const prevTaste = { ...this.discovery.tasteCfg() };
        this.config = a.config;
        const nextCommunity = this.config.sharing?.community_charts !== false;
        if (wasCommunity && !nextCommunity) {
          this.discovery.resetLikesSync();
          server.clearCommunityData().catch(() => {});
        } else if (!wasCommunity && nextCommunity) {
          this.discovery.syncLikesToServer();
        }
        const nextDataSaver = Boolean(this.config.storage?.data_saver);
        setServerDataSaver(nextDataSaver);
        this.engine.setDataSaver(nextDataSaver);
        if (wasDataSaver !== nextDataSaver) {
          this.discovery.clearArtistPages();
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
        const nextTaste = this.discovery.tasteCfg();
        if (nextTaste.drift_radio && !prevTaste.drift_radio) this.radio = true;
        if (!nextTaste.drift_radio || !nextTaste.enabled) this.station = undefined;
        if (prevTaste.enabled !== nextTaste.enabled || prevTaste.server_collab !== nextTaste.server_collab) {
          if (!nextTaste.enabled || !nextTaste.server_collab) {
            this.discovery.tasteStore.collab_recs = [];
            this.discovery.tasteStore.collab_contributors = 0;
            this.discovery.tasteStore.collab_model_ready = false;
            this.discovery.tasteStore.last_server_intent = null;
            this.discovery.clearReasons();
            this.discovery.tasteStore.server_mixes = [];
            this.discovery.saveTaste();
          }
          this.discovery.invalidateHome();
          void this.discovery.homeFeeds().then((f) => this.emit("home", f));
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
        const id = newPlaylistId();
        await this.editLibrary((library) => {
          library.playlists.unshift({ id, name, tracks, created_at: Date.now(), local_only: !this.account.isSignedIn(), origin: a.link ?? null, shared_by: (a.author as string | null) ?? null });
          return true;
        });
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
        if (parseImportLink(text)) {
          try {
            const { name, tracks, cover } = await readImportLink(text);
            if (a.ask) return { kind: "pick", tracks };
            const id = await this.handlers.playlist_create({ name, tracks }) as string;
            void this.importCover(id, cover);
            this.toast("import.done", "ok", { n: tracks.length });
            return { kind: "playlist", id };
          } catch (e) {
            this.toast("import.failed", "info", { e: e instanceof Error ? e.message : String(e) });
            return undefined;
          }
        }
        this.toast("web.app_only", "info");
        return undefined;
      },
      // ---- playlist links (api/web-import.ts) ----
      import_parse_url: (a) => parseImportLink(String(a.url ?? "")),
      migrate_pasted: () => [0, 0],
      import_link: async (a) => {
        try {
          const list = await readImportLink(String(a.url ?? ""));
          const own = a.playlist_id ? playlist(String(a.playlist_id)) : null;
          let id = own?.id, added = list.tracks;
          if (own) {
            const have = new Set(own.tracks.map((x) => `${x.source}:${x.id}`));
            added = list.tracks.filter((x) => !have.has(`${x.source}:${x.id}`));
            if (added.length) await this.handlers.playlist_add({ id, tracks: added });
          } else {
            id = await this.handlers.playlist_create({ name: a.name || list.name, tracks: added }) as string;
            void this.importCover(id, list.cover);
          }
          if (added.length) this.toast("import.done", "ok", { n: added.length });
          else this.toast("import.nothing_new", "info");
          return { error: null, playlist: id };
        } catch (e) { return { error: e instanceof Error ? e.message : String(e) }; }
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
      stats_insights: (a) => {
        if (!this.config.stats.enabled) return null;
        const data = this.stats.insights(!!a.timeline, this.activeAccountId);
        if (Array.isArray(data)) return data;
        const tags = this.discovery.tasteCfg().enabled ? this.discovery.tasteStore.artist_tags : {};
        return { ...data, tags: Object.fromEntries(Object.entries(tags).map(([k, v]) => [k, v.genres])) };
      },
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
      video_resolve: async (a) => this.account.withToken((token) => server.videoResolve(String(a.id ?? ""), token)),
      ...webPreviewHandlers({
        priority: () => this.config.providers.priority.filter((p) => WEB_SOURCES.includes(p)),
        player: p,
        pause: () => this.engine.pause(),
        start: (track, play) => this.start(track, play),
        emit: (ev, value) => this.emit(ev, value),
      }),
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
}

// App state for the UI (the Svelte side of src/app.rs `Glyph`). Data that
// lives in the Rust core (config, library, queue, player) is mirrored from
// backend events; everything else (which page, open menus, dialogs) is UI
// state kept here.
import { setServiceDomain } from "./service";
import { mixLabel } from "./brand/mix-cover";
import { admin } from "./admin/admin.svelte";
import { statsState } from "./pages/stats/stats.svelte";
import { loadAlternatives, syncKey } from "./pages/nowplaying/lyrics-state.svelte";
import { backend, connect, type Backend } from "./api/backend";
import type {
  Account, ArtistMetaItem, ArtistPage, BackendState, Config, DailyMix, DeezerPlaylist, Device, HomeFeeds, Library, ListKey, Lyrics, Person, PlayerState, Playlist,
  QueueState, RecentItem, ReleaseKind, RepeatMode, SearchResults, Snapshot, Track, UpdateInfo,
} from "./api/types";
import { listId, primaryArtist, rating, sameList, sameTrack, trackKey } from "./api/types";
import { highQualityUrl, lowQualityUrl, mediumQualityUrl, type ImagePair } from "./images";
import { setLang, t, tf } from "./i18n.svelte";
import { applyUnavailableDelta, hydrateUnavailable } from "./unavailable.svelte";
import { initPluginEvents } from "./settings/plugin-events.svelte";
import { openPasted } from "./settings/migrate-state.svelte";
import { trimReveals } from "./ui.svelte";
import { inMiniWindow, inSideWindow } from "./window";
import { applyTheme } from "./theme";
import { gpuProbe, recommendVisuals } from "./glow";
import {
  albumCacheGet, albumCachePut, fetchInitialSnapshot, homeCacheLoad, homeCacheSave,
  loadArtistPhotos, loadArtistVerified, loadWidth, pruneTrackedKeys, sameTrackKeys,
  saveArtistPhotos, saveArtistVerified, saveWidth, syncLibraryRatings, syncTrackRatings,
} from "./state/cache";
import { mergeArtistPage, trackPeople, upcomingQueueTracks } from "./state/artist-cache";
import { pickRangeKeys, selectedTracksOf, toggleAllKeys, togglePickedKey } from "./state/pick";
import { pulseSkinAction, setSkinPlaying } from "./skin";
import { cleanFolderName, deleteFolder as dropFolder, folderOf, renameFolder as setFolderName, setPlaylistFolder } from "./folders";
import { extractErrorCode, inferErrorCodeFromKey, normalizeErrorCode, stripErrorCode } from "./errors";
import { recentErrors } from "./recent-errors.svelte";
import { checkStatusSoon } from "./glyph-status.svelte";
import { audioFx } from "./audio-fx.svelte";

/** Error codes that suggest a Glyph service or upstream may be offline. */
const STATUS_CHECK_CODES = new Set([
  "GX-NET-002", "GX-NET-003", "GX-NET-004", "GX-NET-005",
  "GX-NET-007", "GX-NET-008", "GX-NET-010", "GX-WEB-002",
]);
const STATUS_CHECK_TOAST_KEY = /offline|server_out|unreachable|web_server_failed|stream_error|player_error|search_error|radio_error/;

/** Which songs in which order, and which one plays (to match the core's queue to one on screen). */
function readFlag(key: string): boolean {
  try { return localStorage.getItem(key) === "1"; } catch { return false; }
}

function queueSig(q: QueueState): string {
  return `${q.index}|${q.items.map(trackKey).join("\n")}`;
}

/** Moves one song in a queue copy; the playing song keeps playing. */
function moveIn(q: QueueState, from: number, to: number) {
  if (from === to || from < 0 || from >= q.items.length) return;
  const [it] = q.items.splice(from, 1);
  q.items.splice(Math.max(0, Math.min(to, q.items.length)), 0, it);
  const i = q.index;
  if (i == null) return;
  if (from === i) q.index = to;
  else if (from < i && to >= i) q.index = i - 1;
  else if (from > i && to <= i) q.index = i + 1;
}

export type View =
  | "home" | "search" | "library" | "now_playing" | "list" | "artist" | "profile" | "section" | "releases" | "similar" | "stats" | "taste" | "local" | "server" | "notifications"
  /** A plugin's own page (`openPlugin` names the plugin). */
  | "plugin";

export type SettingsPage =
  | "overview" | "playback" | "audio" | "appearance" | "server" | "account" | "storage" | "transfer" | "migrate" | "integrations" | "plugins" | "status" | "about" | "system" | "notifications";

export type SearchFilter = "all" | "tracks" | "albums" | "artists" | "playlists" | "plugins";

export type ControlMenu = "sleep" | "more" | "sort" | "mini" | "repeat" | "shuffle" | "back" | "forward" | "volume" | "account" | "create" | "download" | "pick";

export interface Route { view: View; list: ListKey | null; artist: string | null; profile: string | null; section: Section | null; scrollTop?: number; plugin?: string | null }
export interface Section { title: string; icon: string; tracks: Track[]; subtitle?: string; tags?: string[]; canSavePlaylist?: boolean; /** Creator line ("Made for you" for mixes). */ by?: string; /** Optional accent hue (0..360) for the hero gradient before cover tint loads. */ accentHue?: number; /** Generated mix: draw the brand cover (lib/brand/MixCover). */ mix?: { id: string; label: string } }

export interface VideoPlaybackProxy {
  readonly playing: boolean;
  readonly loading: boolean;
  readonly position: number;
  readonly duration: number;
  togglePlay(): void;
  seek(sec: number): void;
  restart(): void;
}

export interface LibraryCtx {
  /** Open folder id, or null for the top-level library. */
  folder?: string | null;
  /** Current library sort order (when opened on the Library page). */
  sort?: "default" | "name" | "songs";
  onSort?: (sort: "default" | "name" | "songs") => void;
  /** Opens and focuses the inline library filter (when opened on the Library page). */
  onFilter?: () => void;
}

export interface NowPlayingCtx {
  /** Opened from the Now Playing page itself vs. the sidebar button. */
  inView?: boolean;
}

export interface QueueCtx {
  canSave: boolean;
  canClear: boolean;
  radioOn: boolean;
  onSave: () => void;
  onClear: () => void;
  onToggleRadio: () => void;
}

export interface CtxMenu {
  x: number; y: number;
  track: Track | null;
  /** List and row the song was opened from ("remove from …"). */
  from?: { list: ListKey; index: number } | null;
  artist?: string | null;
  /** Multiple credited artists when opening the desktop/mobile artist picker. */
  artists?: string[] | null;
  /** The people of a playlist made together: pick whose profile to open. */
  people?: Person[] | null;
  list?: ListKey | null;
  /** Library folder (its id). */
  folder?: string | null;
  /** Right-click on the library background or Library sidebar item: quick actions menu. */
  library?: LibraryCtx | null;
  /** Right-click on Now Playing background or sidebar button: view & playback quick actions. */
  nowPlayingMenu?: NowPlayingCtx | null;
  /** Right-click on empty Queue panel space: queue quick actions. */
  queueMenu?: QueueCtx | null;
  sidebar?: string | null;
  /** Queue row. */
  queueIndex?: number | null;
  /** Right-click on a heart: only the "Save to" picker (Liked Songs and playlists). */
  save?: boolean;
  /** Opened from the mobile full-screen Now Playing sheet. */
  nowPlaying?: boolean;
  /** Several picked songs (select mode on phones): opens right on "Add to playlist". */
  tracks?: Track[] | null;
  /** A new release card on Home: "Hide" (also clears its notification). */
  release?: { artist: string; title: string } | null;
  /** A part a plugin added (sidebar entry, title bar button, search row): "Hide" (plugin-parts.svelte.ts). */
  pluginPart?: { plugin: string; part: string; label: string } | null;
}

/** app.rs Toast: "Title · Sub" (sub shown in caps), check or info icon, optional undo. */
/** Backend toast keys that tell about a problem: phones show these too. */
const PROBLEM_KEY = /fail|error|not_allowed|unsupported|offline|gone|blocked|no_source|empty|taken_over|knock|invalid|denied|unreachable|full|limit/;

export interface Toast { id: number; title: string; sub?: string; code?: string; kind: "ok" | "info" | "plain"; at: number; life: number; undo?: { label?: string; run: () => void }; gone?: number }

export interface NameDialog {
  tracks: Track[];
  rename?: string | null;
  eqPreset?: boolean;
  initial?: string;
  title?: string;
  okLabel?: string;
  fallback?: string;
  /** Desktop field hint (default: playlist name). */
  placeholder?: string;
  nonEmpty?: boolean;
  onSubmit?: (name: string) => void | Promise<void>;
}
/** What the phone share menu shares: one song, a list, loose songs (recap),
 *  an artist, or a ready link (a Jam invite). */
export interface ShareTarget {
  track?: Track; list?: ListKey; songs?: { title: string; tracks: Track[]; kind?: "song" | "playlist" | "album" };
  artist?: string; link?: { url: string; title: string; sub?: string; icon?: string };
}

export type NpBgMode = "cover" | "artist" | "off";

export function resolveNpBg(ui: Config["ui"] | undefined | null): NpBgMode {
  const m = ui?.np_bg;
  if (m === "cover" || m === "artist" || m === "off") return m;
  return ui?.np_cover_bg === false ? "off" : "cover";
}

export type SideItem = { kind: "list"; list: ListKey } | { kind: "artist"; name: string; track: Track | null };

const HISTORY_CAP = 20;
const TAB_ROOTS = new Set<string>(["home", "search", "library"]);
const isArtistView = (v: View) => v === "artist" || v === "releases" || v === "similar";
const emptyLibrary = (): Library => ({ liked: [], recent: [], playlists: [], saved_albums: [], pinned: [], recent_lists: [], followed: [], downloads: [], search_history: [], hidden_sidebar: [] });
const emptyPlayer = (): PlayerState => ({ status: "idle", current: null, position: 0, duration: null, volume: 0.8, muted: false, shuffle: false, repeat: "off", source: null, preview: false });
const emptySearch = (): SearchResults => ({ query: "", tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], mixes: [], loading: false, more: false, errors: [] });

/** Rust omits empty strings/maps/vecs via `skip_serializing_if`; fill defaults so UI bindings never see `undefined`. */
function normalizeConfig(c: Config): Config {
  c.lists.sort ??= {};
  c.mpd.address ??= "";
  c.ui.keys ??= {};
  c.ui.np_lyric_line ??= true;
  c.ui.np_cover_color ??= true;
  c.ui.np_bg = resolveNpBg(c.ui);
  c.ui.list_glow ??= true;
  c.ui.shake_feedback ??= true;
  c.local.folders ??= [];
  c.plugins.disabled ??= [];
  c.mcp.token ??= "";
  c.visuals.glow_shape ??= "";
  c.audio.eq_user_presets ??= [];
  c.audio.output_device ??= null;
  c.storage.download_dir ??= null;
  c.taste ??= { enabled: true, server_collab: true, metadata_enrichment: true };
  c.taste.enabled ??= true;
  c.taste.server_collab ??= true;
  c.taste.metadata_enrichment ??= true;
  c.taste.drift_radio ??= false;
  return c;
}

function sameTrackData(a: Track | null | undefined, b: Track | null | undefined): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (
    a.id !== b.id || a.source !== b.source || a.title !== b.title || a.artist !== b.artist
    || a.album !== b.album || a.duration_ms !== b.duration_ms || a.cover_url !== b.cover_url
    || a.isrc !== b.isrc || a.permalink !== b.permalink || Boolean(a.explicit) !== Boolean(b.explicit)
    || a.explicit_rating !== b.explicit_rating
  ) return false;
  const ae = a.external_ids ?? {}, be = b.external_ids ?? {};
  const ak = Object.keys(ae), bk = Object.keys(be);
  return ak.length === bk.length && ak.every((k) => (ae as Record<string, string | undefined>)[k] === (be as Record<string, string | undefined>)[k]);
}

/** Songs or a playlist shared or opened with Glyph (overlays/AddShared.svelte). */
export type PickSongs = {
  tracks: Track[];
  file?: boolean;
  /** A shared playlist: offered as "Save as playlist". `code` for a glyph.my playlist. */
  list?: { name: string; origin?: string | null; code?: string; link?: string; author?: string | null } | null;
  /** Android share sheet over another app (share-sheet.svelte.ts). */
  sheet?: boolean;
  /** Still reading the link / files: what was shared, shown meanwhile. */
  loading?: boolean;
  files?: boolean;
  label?: string;
  error?: string;
  errorKind?: "offline" | "unreadable" | "unavailable";
};

/** How long hearts wait to be sent together (see App.flushLikes). */
const LIKE_BATCH_MS = 700;

class App {
  ready = $state(false);
  platform = $state<Snapshot["platform"]>("web");
  version = $state("0.0.0");
  config = $state<Config>(null as unknown as Config);
  library = $state<Library>(emptyLibrary());
  /** Keys of liked / downloaded / disliked songs: O(1) lookup for rows & menus. */
  private likedKeys = $derived(new Set(this.library.liked.map(trackKey)));
  private downloadedKeys = $derived(new Set(this.library.downloads.map(trackKey)));
  private dislikedKeys = $derived(new Set(this.library.disliked_tracks ?? []));
  queue = $state<QueueState>({ items: [], index: null, user: 0 });
  player = $state<PlayerState>(emptyPlayer());
  backendState = $state<BackendState>({ kind: "connecting" });
  account = $state<Account | null>(null);
  update = $state<UpdateInfo | null>(null);
  /** Soft, dismissible update prompt (overlays/UpdatePrompt.svelte). Shown
   *  automatically once per new version, or when the user taps the update badge. */
  updatePromptOpen = $state(false);
  /** "Don't show this again": no automatic update prompt for any version.
   *  The update badge still opens it; Settings > About turns it back on. */
  updatePromptOff = $state(readFlag("glyph.update_prompt_off"));
  /** The ASCII loading effect was switched on this device by hand. Until then it
   *  starts off with reduced motion (standing still it only looks odd). */
  asciiFxChosen = $state(readFlag("glyph.ascii_fx_chosen"));
  /** The server takes this version no more: "Update Glyph" covers the app
   *  (overlays/Outdated.svelte). `min`: the oldest version it takes, if known. */
  outdated = $state<{ min: string | null; current: string } | null>(null);
  /** Web player: "Glyph can't play here" dialog (web_playback_help). */
  playbackHelp = $state(false);
  /** Phones: open the settings right at this page, not at the list. */
  settingsDirect = $state<SettingsPage | null>(null);
  outputDevices = $state<string[]>([]);
  devices = $state<Device[]>([]);
  firstRun = $state(false);

  // ---- navigation (app/navigation.rs) ----
  view = $state<View>("home");
  openList = $state<ListKey | null>(null);
  openArtist = $state<string | null>(null);
  /** The list or artist page the queue was last started from (`play`), for the "Playing from" link. */
  playOrigin = $state<{ context: string | null; list: ListKey | null; artist: string | null } | null>(null);
  openProfile = $state<string | null>(null);
  /** The plugin whose page is open (view "plugin"). */
  openPlugin = $state<string | null>(null);
  section = $state<Section | null>(null);
  history = $state<Route[]>([]);
  forwardHistory = $state<Route[]>([]);
  private pendingScrollTop: number | null = null;
  /** Last scroll position of each tab page (Home, Search, Library). */
  private tabScroll: Partial<Record<View, number>> = {};
  settingsOpen = $state(false);
  settingsPage = $state<SettingsPage>("overview");

  // ---- panels ----
  showQueue = $state(false);
  showDevices = $state(false);
  showLyrics = $state(true);
  lyricsOnly = $state(false);
  videoMode = $state(false);
  videoPlayback = $state<VideoPlaybackProxy | null>(null);
  zen = $state(false);
  /** True while desktop Now Playing is idle (pointer left window or inactive) so the bottom bar hides. */
  npIdle = $state(false);
  miniShown = $state(inMiniWindow());

  get npBgMode(): NpBgMode {
    return resolveNpBg(this.config?.ui);
  }

  setNpBgMode(mode: NpBgMode) {
    void this.setConfig((c) => {
      c.ui.np_bg = mode;
      c.ui.np_cover_bg = mode !== "off";
    });
  }
  compact = $state(false);
  leftSidebarW = $state(loadWidth("glyph.sidebar.left", 64, 64, 280));
  rightSidebarW = $state(loadWidth("glyph.sidebar.right", 320, 260, 580));

  // ---- menus, dialogs, toasts ----
  ctx = $state<CtxMenu | null>(null);
  /** `tracks`: the songs of the "download" menu (this device or another device of the account). */
  controlMenu = $state<{ menu: ControlMenu; x: number; y: number; tracks?: Track[]; title?: string; options?: { icon: string; label: string; on: boolean; run: () => void }[] } | null>(null);
  nameDialog = $state<NameDialog | null>(null);
  addSongs = $state<{ id: string; tab: number } | null>(null);
  toasts = $state<Toast[]>([]);
  confirm = $state<{ title: string; body: string; ok: string; danger?: boolean; person?: { id: string; handle: string; avatar: string | null }; run: () => void } | null>(null);
  /** A shared playlist link, shown as a preview until "Add to library" (GPUI shared_preview). */
  /** A shared playlist shown before it is saved; `id` of its glyph.my/p/<id>
   *  link when the web player opened one (its page address). */
  sharedPreview = $state<{ code: string; link: string; author: string | null; id?: string; name?: string; prompt?: boolean } | null>(null);
  /** Phone share menu (compact/ShareSheet.svelte): what is being shared. */
  shareSheet = $state<ShareTarget | null>(null);
  /** Songs shared or opened with Glyph: where they go (overlays/AddShared.svelte). */
  pickSongs = $state<PickSongs | null>(null);
  /** "Not the right one" alternative picker modal (overlays/WrongSongModal.svelte). */
  wrongSong = $state<Track | null>(null);
  changelogOpen = $state(false);
  changelogRelease = $state<{ version: string; date?: string; notes: string } | null>(null);
  backFromChangelog() {
    if (!this.compact || !this.changelogRelease) this.changelogOpen = false;
    this.changelogRelease = null;
  }
  /** Quick feedback bottom sheet (mobile shake) / modal (desktop shortcut). */
  feedbackOpen = $state(false);
  /** Standalone Taste Picker modal (opened from Taste Profile to retrain picks). */
  tastePickerOpen = $state(false);
  uiRefreshOpen = $state(false);
  /** One-time notice shown when a plugin (e.g. seasonal theme) was installed automatically. */
  autoPluginNotice = $state<{ id: string; name: string; icon?: string | null } | null>(null);
  onboarding = $state(false);
  /** Optional interactive feature guide modal (overlays/FeatureGuide.svelte). */
  featureGuide = $state(false);
  featureGuideTab = $state(0);
  splash = $state(false);
  jamOpen = $state(false);
  sleep = $state<{ until: number | null; mins: number | null; endOfSong: boolean } | null>(null);

  // ---- data pages ----
  search = $state<SearchResults>({ query: "", tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], loading: false, more: false, errors: [] });
  searchQuery = $state("");
  searchFilter = $state<SearchFilter>("all");
  searchFocused = $state(false);
  home = $state<HomeFeeds>({ recs: [], trending: [], community_liked: [], community_played: [], new_releases: [], mixes: [], loading: true });
  artists = $state<Record<string, ArtistPage>>({});
  lyrics = $state<{ key: string | null; lyrics: Lyrics | null; loading: boolean }>({ key: null, lyrics: null, loading: false });
  downloading = $state<Record<string, number | null>>({});
  selectedRow = $state<number | null>(null);
  libraryTab = $state(0);
  /** Library folder open in the library page (null = top level). */
  libraryFolder = $state<string | null>(null);

  /** Seconds, eased between backend reports (app.rs pos_anchor). */
  private posAnchor = { pos: 0, at: performance.now() };
  /** Guards optimistic `play()` against an in-flight `player` event for the previous song. */
  private pendingPlay: { key: string; at: number } | null = null;
  clock = $state(0);
  private clockUntil = 0;
  private clockTimer = 0;
  private artistLru: string[] = [];
  private heldArtists = new Map<string, number>();
  private backendPlayerListeners = new Set<(status: PlayerState["status"]) => void>();
  private explicitAudioPlayListeners = new Set<() => void>();

  private searchTimer = 0;
  private configFlushing: Promise<void> | null = null;
  private configDirty = false;
  private toastSeq = 0;
  private toastTimers = new Map<number, ReturnType<typeof setTimeout>>();
  private toastsPaused = false;
  ownAvatarUrl = $state<string | null>(null);
  private ownProfileHandle: string | null = null;
  private ownProfileLoading = false;

  async init() {
    const api = await connect();
    const snap = await fetchInitialSnapshot(api);
    this.config = normalizeConfig(snap.config);
    setServiceDomain(this.config.service_domain);
    if (typeof document !== "undefined") {
      applyTheme(this.config.visuals.theme, this.config.ui.text_scale, this.config.ui.font, this.config.ui.icon_style);
    }
    this.library = snap.library;
    this.queue = snap.queue;
    this.backendState = snap.backend;
    this.setPlayer(snap.player);
    this.scheduleUpcomingArtistPreload();
    this.account = snap.account;
    if (this.account && !inSideWindow()) {
      this.ensureOwnProfile();
      admin.check(this.account.handle, this.backendState.kind === "ready");
    }
    this.version = snap.version;
    this.platform = snap.platform;
    this.outputDevices = snap.output_devices;
    this.applyUpdate(snap.update);
    this.firstRun = snap.first_run;
    this.showQueue = snap.config.player.show_queue;
    setLang(snap.config.language || navigator.language);
    this.splash = snap.config.visuals.startup_animation;
    this.onboarding = snap.first_run && !inSideWindow();
    if (snap.first_run && !inSideWindow()) this.tuneVisuals();

    api.on("player", (p) => {
      if (this.pendingPlay) {
        const incoming = p.current ? trackKey(p.current) : null;
        if (incoming === this.pendingPlay.key) {
          this.pendingPlay = null;
        } else if (performance.now() - this.pendingPlay.at < 1500) {
          return;
        } else {
          this.pendingPlay = null;
        }
      }
      const next = { ...this.player, ...p };
      this.setPlayer(next, true);
      this.tickSearchPick(next);
      for (const fn of this.backendPlayerListeners) fn(next.status);
    });
    api.on("queue", (q) => {
      // A change already on screen: older queues from the core (from the
      // steps before) wait, so moved rows never jump back and forth.
      if (this.queueWant !== null) {
        if (queueSig(q) !== this.queueWant) { this.queueHeld = q; return; }
        this.queueSettled();
      }
      this.queue = q;
      if (this.radioActive && this.radioActive.context === undefined && q.context !== this.radioCtxBefore) this.radioActive = { ...this.radioActive, context: q.context ?? null };
      this.scheduleUpcomingArtistPreload();
    });
    // The core sends only the parts that changed (`{ __patch: {..} }`); the
    // rest stays the same object, so lists that did not change do not redraw.
    api.on("library", (l) => {
      const patch = (l as { __patch?: Partial<Library> }).__patch;
      // Rate incoming tracks before Svelte wraps them. A sidebar or folder
      // change should neither visit every song nor invalidate unrelated lists.
      syncLibraryRatings(patch ?? l, patch ? this.library : undefined);
      if (patch) Object.assign(this.library, patch);
      else this.library = l;
      // Hearts still waiting to be sent stay as tapped (no flicker back).
      if (this.likeBatch.size && (!patch || patch.liked)) this.library.liked = this.withPendingLikes(this.library.liked);
      // A song that is in the downloads is done, even if its "done" event got lost
      // (e.g. the phone app was in the background): no busy ring next to the download mark.
      if (!patch || patch.downloads) {
        for (const tr of this.library.downloads) {
          const k = trackKey(tr);
          if (k in this.downloading) delete this.downloading[k];
        }
      }
      this.pruneAddSongs();
    });
    api.on("config", (c) => {
      // Do not overwrite newer unsent local edits with an earlier set_config echo.
      if (this.configDirty) return;
      this.config = normalizeConfig(c);
      setServiceDomain(this.config.service_domain);
    });
    api.on("backend", (b) => {
      const was = this.backendState.kind;
      this.backendState = b;
      if (b.kind === "offline" && was !== "offline") {
        checkStatusSoon();
      }
      if (b.kind === "ready" && !inSideWindow()) {
        if (was !== "ready") this.onBackendReady();
        else if (this.account) {
          this.ensureOwnProfile();
          admin.refresh(this.account.handle);
        }
        void hydrateUnavailable();
      }
    });
    api.on("unavailable", (u) => {
      applyUnavailableDelta(u);
    });
    void hydrateUnavailable();
    api.on("search", (s) => {
      if (this.view === "search" && s.query === this.search.query) {
        syncTrackRatings(s.tracks);
        this.search = s;
        this.scheduleClock();
      }
    });
    api.on("home", (h) => {
      syncTrackRatings(h.recs);
      syncTrackRatings(h.trending);
      if (h.community_liked?.length) syncTrackRatings(h.community_liked);
      if (h.community_played?.length) syncTrackRatings(h.community_played);
      this.home = h;
      if (!h.loading && (h.recs.length || h.trending.length || h.community_liked?.length || h.community_played?.length)) homeCacheSave($state.snapshot(h) as HomeFeeds);
    });
    api.on("artist", (a) => this.cacheArtist(a));
    api.on("lyrics", (l) => { if (l.key === this.lyrics.key || l.key === this.currentKey) this.lyrics = l; });
    api.on("toast", (m) => {
      if (m.key === "toast.radio_empty" || m.key === "toast.radio_error") this.radioPending = null;
      const text = m.key ? (m.vars ? tf(m.key, m.vars) : t(m.key)) : m.text;
      const a = m.action;
      const sub = m.sub_key ? t(m.sub_key) : m.sub;
      const isProblem = m.key ? PROBLEM_KEY.test(m.key) : m.kind !== "ok";
      const code = normalizeErrorCode(m.code)
        ?? extractErrorCode(text)
        ?? extractErrorCode(sub)
        ?? (isProblem ? inferErrorCodeFromKey(m.key) : null)
        ?? undefined;
      if (m.key && STATUS_CHECK_TOAST_KEY.test(m.key)) checkStatusSoon();
      this.toast(sub ? `${text} · ${sub}` : text, m.kind === "ok" || !m.kind ? "ok" : m.kind === "plain" ? "plain" : "info",
        a ? { label: t(a.key), run: () => { void backend().call(a.command, a.args ?? {}); } } : undefined,
        isProblem, code);
    });
    api.on("download", (d) => { if (d.done) delete this.downloading[d.key]; else this.downloading[d.key] = d.progress; });
    api.on("devices", (d) => {
      this.devices = d;
      audioFx.setRemoteMode(d.some((x) => x.active && x.kind === "account"));
    });
    api.on("account", (a) => {
      const prev = this.account?.handle;
      this.account = a;
      if (!a) {
        this.ownAvatarUrl = null;
        this.ownProfileHandle = null;
        admin.check(null);
      } else {
        if (a.handle !== prev || !this.ownAvatarUrl) {
          this.ownProfileHandle = null;
          if (!inSideWindow()) this.ensureOwnProfile();
        }
        if (!inSideWindow()) admin.check(a.handle, this.backendState.kind === "ready");
      }
    });
    api.on("update", (u) => this.applyUpdate(u));
    const setOutdated = (o: { outdated: boolean; min: string | null; current: string } | null | undefined) => {
      this.outdated = o?.outdated ? { min: o.min ?? null, current: o.current } : null;
    };
    api.on("app_outdated", setOutdated);
    api.on("web_playback_help", () => (this.playbackHelp = true));
    // A tapped notification: Settings > About for a new version, the album for a release.
    if (!inSideWindow()) api.on("open_page", (p) => {
      if (p?.settings) { this.settingsDirect = p.settings as SettingsPage; this.openSettings(p.settings as SettingsPage); }
      else if (p?.album?.title && p.album.artist) this.openAlbum(p.album.title, p.album.artist);
      // A voice assistant: "search for X on Glyph", "which songs does X have".
      else if (p?.artist) this.openArtistPage(p.artist);
      else if (p?.search) this.searchFor(p.search);
      // An AI assistant (MCP open_page): a list, a profile or a main page.
      else if (p?.list) { this.settingsOpen = false; this.openListView(p.list); }
      else if (p?.profile) { this.settingsOpen = false; this.openProfilePage(p.profile); }
      // A playlist invite link (glyph://invite/<code>, glyph.my/i/<code>).
      else if (p?.invite) { this.settingsOpen = false; void import("./collab.svelte").then((c) => c.openAccept(String(p.invite))); }
      else if (p?.view) this.navigate(p.view as View);
    });
    // It may have been noticed before this page listened.
    void api.call<{ outdated: boolean; min: string | null; current: string } | undefined>("app_outdated").then(setOutdated).catch(() => {});
    api.on("mini", (v) => (this.miniShown = v));
    api.on("memory_pressure", ({ level }) => this.trimMemory(level === "hard"));
    if (inMiniWindow()) this.miniShown = true;
    // Plugins, MCP access questions, finished imports (settings/plugin-events.svelte.ts).
    if (!inSideWindow()) void initPluginEvents();
    // The mini player window only mirrors the player.
    // Shared to Glyph (share sheet, "Send to", `glyph <link>`): one song asks where it goes.
    if (!inSideWindow()) api.on("shared", (text) => this.importText(text, true));
    if (!inSideWindow()) api.on("pick_songs", (p) => { if (p.tracks?.length) { this.ctx = null; this.pickSongs = p; } });
    // A music link copied in another app: a toast offers to add it.
    if (!inSideWindow()) api.on("clipboard_link", (link) => {
      this.toast(`${t("share_in.copied")} · ${link}`, "info", { label: t("share_in.add"), run: () => { void this.importText(link, true); } });
    });

    if (typeof document !== "undefined") {
      // Leaving the app (phone home button, window hidden): send waiting hearts now.
      addEventListener("pagehide", () => this.flushLikes());
      addEventListener("online", () => {
        if (!inSideWindow() && this.account) {
          admin.onResume(this.account.handle, this.backendState.kind === "ready" || backend().kind === "web");
        }
      });
      addEventListener("focus", () => {
        if (!inSideWindow() && this.account) {
          admin.onResume(this.account.handle, this.backendState.kind === "ready");
        }
      });
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) this.flushLikes();
        this.scheduleClock();
        if (!document.hidden && !inSideWindow() && this.account) {
          admin.onResume(this.account.handle, this.backendState.kind === "ready");
        }
        // Back from the background: only the player and the queue can be
        // behind (the whole snapshot also rebuilt the library and listed
        // the audio outputs, which froze phones for a moment on return).
        if (!document.hidden && this.ready && backend().kind === "tauri") {
          void backend().call<Pick<Snapshot, "player" | "queue">>("resume_state").then((s) => {
            if (!s) return;
            if (s.player) {
              this.setPlayer(s.player);
              for (const fn of this.backendPlayerListeners) fn(s.player.status);
            }
            if (s.queue) {
              this.queue = s.queue;
              this.scheduleUpcomingArtistPreload();
            }
          }).catch(() => {});
        }
      });
    }
    this.clock = performance.now();
    this.scheduleClock();
    this.ready = true;
    if (!inSideWindow()) this.loadHome();
  }

  private applyUpdate(u: UpdateInfo | null) {
    this.update = u;
    if (!u || this.outdated || inSideWindow()) {
      if (!u) this.updatePromptOpen = false;
      return;
    }
    const ver = u.version.replace(/^v/, "");
    let dismissed: string | null = null;
    try { dismissed = localStorage.getItem("glyph.update_dismissed_version"); } catch {}
    if (dismissed !== ver && !this.updatePromptOff) this.updatePromptOpen = true;
  }

  setAsciiFx(on: boolean) {
    this.asciiFxChosen = true;
    try { localStorage.setItem("glyph.ascii_fx_chosen", "1"); } catch {}
    this.setConfig((c) => { c.visuals.ascii_effects = on; });
  }

  setUpdatePromptOff(off: boolean) {
    this.updatePromptOff = off;
    try {
      if (off) localStorage.setItem("glyph.update_prompt_off", "1");
      else localStorage.removeItem("glyph.update_prompt_off");
    } catch {}
  }

  openUpdatePrompt() {
    if (this.update && !this.outdated) this.updatePromptOpen = true;
  }

  dismissUpdatePrompt() {
    this.updatePromptOpen = false;
    const ver = this.update?.version.replace(/^v/, "");
    if (ver) {
      try { localStorage.setItem("glyph.update_dismissed_version", ver); } catch {}
    }
  }

  /** Keeps reactive `clock` ticking only when active UI needs smooth updates. */
  pulseClock(ms = 1000) {
    this.clockUntil = Math.max(this.clockUntil, performance.now() + ms);
    this.scheduleClock();
  }

  private clockIntervalMs(): number {
    if (typeof document !== "undefined" && document.hidden) return 0;
    const now = performance.now();
    // Short animations (spinners, the follow button) want smooth frames.
    if (this.audioLoading || this.search.loading || now < this.clockUntil) {
      return 33;
    }
    // A playing song only moves the time and the progress bar: ten steps a
    // second look the same and cost a third of the work.
    if (this.audioPlaying) return 100;
    if (this.sleep?.until != null) return 1000;
    return 0;
  }

  private scheduleClock() {
    clearTimeout(this.clockTimer);
    this.clockTimer = 0;
    const ms = this.clockIntervalMs();
    if (!ms) return;
    this.clockTimer = window.setTimeout(() => {
      this.clockTimer = 0;
      const next = this.clockIntervalMs();
      if (!next) return;
      this.clock = performance.now();
      this.scheduleClock();
    }, ms);
  }

  private protectedArtistKeys(): Set<string> {
    const keep = new Set<string>();
    const open = this.openArtist?.trim().toLowerCase();
    if (open) keep.add(open);
    for (const k of this.heldArtists.keys()) keep.add(k);
    const addTrack = (tr: Track | null | undefined) => {
      if (!tr) return;
      for (const p of trackPeople(tr)) {
        const k = p.name.toLowerCase();
        if (k) keep.add(k);
      }
      const primary = primaryArtist(tr.artist).trim().toLowerCase();
      if (primary) keep.add(primary);
    };
    addTrack(this.player.current);
    for (const next of upcomingQueueTracks(this.queue, this.player.repeat, 3)) {
      addTrack(next);
    }
    return keep;
  }

  private cacheArtist(a: ArtistPage, aliasKey?: string) {
    syncTrackRatings(a.tracks);
    const k = a.name.toLowerCase();
    const alias = aliasKey?.trim().toLowerCase();
    const prev = this.artists[k] ?? (alias ? this.artists[alias] : undefined);
    const merged = mergeArtistPage(prev, a, this.failedPhotoUrls);
    this.artists[k] = merged;
    if (alias && alias !== k) this.artists[alias] = merged;
    const ds = Boolean(this.config.storage?.data_saver);
    if (ds) {
      if (merged.info?.banner_low) this.warmImage(merged.info.banner_low);
      if (merged.info?.photo_low) this.warmImage(merged.info.photo_low);
    } else {
      if (merged.info?.banner_low) this.warmImage(merged.info.banner_low);
      if (merged.info?.banner_medium) this.warmImage(merged.info.banner_medium);
      if (merged.info?.banner) this.warmImage(merged.info.banner);
      if (merged.info?.photo_low) this.warmImage(merged.info.photo_low);
      if (merged.info?.photo_medium) this.warmImage(merged.info.photo_medium);
      if (merged.info?.photo) this.warmImage(merged.info.photo);
    }
    if (!merged.loading && !merged.info_loading && merged.tracks.length > 0 && merged.info) {
      const stamp = `${ds ? "1" : "0"}:${Date.now()}`;
      this.artistFreshAt.set(k, stamp);
      if (alias && alias !== k) this.artistFreshAt.set(alias, stamp);
    }
    let verifiedChanged = false;
    if (merged.info && typeof merged.info.verified === "boolean") {
      if (this.verified[k] !== merged.info.verified) verifiedChanged = true;
      this.verified[k] = merged.info.verified;
      this.verifiedAsked.add(k);
      if (alias && alias !== k) {
        if (this.verified[alias] !== merged.info.verified) verifiedChanged = true;
        this.verified[alias] = merged.info.verified;
        this.verifiedAsked.add(alias);
      }
    }
    let photosChanged = false;
    const validPhotoLow = merged.info?.photo_low && !this.failedPhotoUrls.has(merged.info.photo_low)
      ? merged.info.photo_low
      : (merged.info?.photo && !this.failedPhotoUrls.has(merged.info.photo) ? lowQualityUrl(merged.info.photo) : null);
    const validPhotoMedium = !ds && merged.info?.photo_medium && !this.failedPhotoUrls.has(merged.info.photo_medium)
      ? merged.info.photo_medium
      : (!ds && merged.info?.photo && !this.failedPhotoUrls.has(merged.info.photo) ? mediumQualityUrl(merged.info.photo) : null);
    const validPhoto = !ds && merged.info?.photo && !this.failedPhotoUrls.has(merged.info.photo)
      ? merged.info.photo
      : null;
    if (validPhotoLow) {
      this.artistPhotosLow[k] = validPhotoLow;
      if (alias && alias !== k) this.artistPhotosLow[alias] = validPhotoLow;
    }
    if (validPhotoMedium) {
      this.artistPhotosMedium[k] = validPhotoMedium;
      if (alias && alias !== k) this.artistPhotosMedium[alias] = validPhotoMedium;
    }
    if (validPhoto && this.artistPhotos[k] !== validPhoto) {
      this.artistPhotos[k] = validPhoto;
      photosChanged = true;
    }
    if (alias && alias !== k && validPhoto && this.artistPhotos[alias] !== validPhoto) {
      this.artistPhotos[alias] = validPhoto;
      photosChanged = true;
    }
    if (validPhoto || validPhotoMedium || validPhotoLow || (!merged.loading && !merged.info_loading)) {
      this.artistPhotoSettled[k] = true;
      if (alias && alias !== k) this.artistPhotoSettled[alias] = true;
    }
    for (const sim of merged.similar_artists ?? []) {
      const sk = primaryArtist(sim.name).toLowerCase();
      if (!sk) continue;
      if (typeof sim.verified === "boolean") {
        if (this.verified[sk] !== sim.verified) verifiedChanged = true;
        this.verified[sk] = sim.verified;
        this.verifiedAsked.add(sk);
      }
      const simLow = sim.photo_low ?? (sim.photo ? lowQualityUrl(sim.photo) : null);
      const simMed = !ds ? (sim.photo_medium ?? (sim.photo ? mediumQualityUrl(sim.photo) : null)) : null;
      if (simLow && !this.artistPhotosLow[sk] && !this.failedPhotoUrls.has(simLow)) {
        this.artistPhotosLow[sk] = simLow;
        this.artistPhotoSettled[sk] = true;
      }
      if (simMed && !this.artistPhotosMedium[sk] && !this.failedPhotoUrls.has(simMed)) {
        this.artistPhotosMedium[sk] = simMed;
        this.artistPhotoSettled[sk] = true;
      }
      if (!ds && sim.photo && !this.artistPhotos[sk] && !this.failedPhotoUrls.has(sim.photo)) {
        this.artistPhotos[sk] = highQualityUrl(sim.photo);
        this.artistPhotoSettled[sk] = true;
        photosChanged = true;
      }
    }
    if (verifiedChanged) saveArtistVerified($state.snapshot(this.verified) as Record<string, boolean>);
    if (photosChanged) saveArtistPhotos($state.snapshot(this.artistPhotos) as Record<string, string | null>);
    for (const key of alias && alias !== k ? [k, alias] : [k]) {
      const idx = this.artistLru.indexOf(key);
      if (idx !== -1) this.artistLru.splice(idx, 1);
      this.artistLru.push(key);
    }
    this.trimArtistCache(32, k);
  }

  private trimArtistCache(limit: number, extraKeep?: string) {
    const keep = this.protectedArtistKeys();
    if (extraKeep) keep.add(extraKeep);
    while (this.artistLru.length > limit) {
      const dropIdx = this.artistLru.findIndex((x) => !keep.has(x));
      if (dropIdx === -1) break;
      const victim = this.artistLru.splice(dropIdx, 1)[0];
      delete this.artists[victim];
      delete this.artistPreloadDone[victim];
    }
  }

  /** Evicts cached covers, artist pages, and badge/photo lookups under RAM pressure. */
  trimMemory(hard: boolean) {
    backend().trimCovers?.(hard ? 12 : 48);
    this.trimArtistCache(hard && !isArtistView(this.view) ? 0 : hard ? 1 : 2);
    const cap = hard ? 0 : 48;
    const protect = hard ? undefined : this.protectedArtistKeys();
    pruneTrackedKeys(this.photoAsked, this.artistPhotos, cap, [this.artistPhotoSettled], protect);
    pruneTrackedKeys(this.verifiedAsked, this.verified, cap, [], protect);
    if (hard) this.warmedImages.clear();
    trimReveals(hard ? 0 : 64);
    if (hard && this.view !== "search") this.clearSearchState();
    if (this.view !== "list") this.openList = null;
    if (this.view !== "profile") this.openProfile = null;
    if (this.view !== "section") this.section = null;
    if (!isArtistView(this.view)) this.openArtist = null;
  }

  // ---- player ----
  private setPlayer(p: PlayerState, mergedEvent = false) {
    const prev = this.player.current;
    // Backend player snapshots create fresh `current` JSON objects on every
    // position tick; keep the object reference when metadata is unchanged so
    // effects keyed on `player.current` do not restart every 100 ms.
    if (sameTrackData(prev, p.current)) p = { ...p, current: prev };
    const prevKey = prev ? trackKey(prev) : null;
    const prevRepeat = this.player.repeat;
    // Merged events contain all existing keys. Keep the reactive proxy so a
    // position report leaves every subscriber to unchanged fields alone.
    if (mergedEvent) Object.assign(this.player, p);
    else this.player = p;
    setSkinPlaying(p.status === "playing");
    this.posAnchor = { pos: p.position, at: performance.now() };
    if (this.radioPending) {
      if (p.status === "loading") this.radioSawLoading = true;
      else if (this.radioSawLoading || (p.current && trackKey(p.current) !== prevKey)) this.radioStarted();
    }
    const key = p.current ? trackKey(p.current) : null;
    audioFx.hydrate();
    audioFx.syncFromBackend(p.audio_fx);
    if (key && key !== prevKey) {
      audioFx.onTrackKey(key, this.config.audio.fx_tracks);
      this.loadLyrics();
      this.preloadTrackArtists(p.current!);
      this.scheduleUpcomingArtistPreload();
    } else if (p.repeat !== prevRepeat && p.repeat === "all") {
      this.scheduleUpcomingArtistPreload();
    }
    this.scheduleClock();
  }

  // ---- radio buttons: spinner while the station is built, accent while it plays ----
  /** The radio button whose station is being built (e.g. "artist:name"). */
  radioPending = $state<string | null>(null);
  /** The radio that plays now; `context` is the queue name it runs under (undefined until known). */
  radioActive = $state<{ key: string; context: string | null | undefined } | null>(null);
  private radioSawLoading = false;
  private radioCtxBefore: string | null | undefined = undefined;
  private radioTimer = 0;
  /** Starts a radio from a button: it spins until the first song plays. */
  startRadio(key: string, call: () => unknown) {
    this.radioPending = key;
    this.radioSawLoading = false;
    this.radioCtxBefore = this.queue.context;
    clearTimeout(this.radioTimer);
    this.radioTimer = window.setTimeout(() => { if (this.radioPending === key) this.radioPending = null; }, 60_000);
    const stop = () => { if (this.radioPending === key) this.radioPending = null; };
    // Call done and the player never started loading: nothing came of it.
    Promise.resolve().then(call).then(() => window.setTimeout(() => { if (!this.radioSawLoading) stop(); }, 1500), stop);
  }
  private radioStarted() {
    const key = this.radioPending!;
    this.radioPending = null;
    clearTimeout(this.radioTimer);
    const ctx = this.queue.context;
    // Same radio started again: the queue name stays the same, still this radio.
    const again = this.radioActive?.key === key;
    this.radioActive = { key, context: ctx !== this.radioCtxBefore || again ? ctx ?? null : undefined };
  }
  isRadioLoading(key: string) { return this.radioPending === key; }
  /** The radio from this button still plays (its queue is still the one playing). */
  isRadioOn(key: string) {
    const a = this.radioActive;
    return !!a && a.key === key && a.context !== undefined && a.context === (this.queue.context ?? null) && !!this.player.current;
  }

  get currentKey() { return this.player.current ? trackKey(this.player.current) : null; }
  /** Backend audio engine status (ignores active video playback). */
  get audioPlaying() { return this.player.status === "playing"; }
  get audioLoading() { return this.player.status === "loading"; }
  /** Active playback status (delegates to persistent video playback when in video mode). */
  get playing() { return this.videoMode && this.videoPlayback ? this.videoPlayback.playing : this.audioPlaying; }
  get loading() { return this.videoMode && this.videoPlayback ? this.videoPlayback.loading : this.audioLoading || !!this.radioPending; }
  get duration(): number | null {
    if (this.videoMode && this.videoPlayback && this.videoPlayback.duration > 0) return this.videoPlayback.duration;
    return this.player.duration;
  }

  /** Non-reactive interpolated playback position (ms) for rAF loops like synced lyrics. */
  positionMsNow(): number {
    const { pos, at } = this.posAnchor;
    if (this.player.status !== "playing") return pos * 1000;
    const d = this.player.duration ?? Infinity;
    return Math.min(d, pos + ((performance.now() - at) / 1000) * audioFx.effectiveSpeed) * 1000;
  }

  /** Smooth position between reports (delegates to video position while in video mode). */
  get position(): number {
    if (this.videoMode && this.videoPlayback) return this.videoPlayback.position;
    void this.clock;
    // A seek must invalidate the interpolated position even while paused.
    void this.player.position;
    const { pos, at } = this.posAnchor;
    if (this.player.status !== "playing") return pos;
    const d = this.player.duration ?? Infinity;
    return Math.min(d, pos + ((performance.now() - at) / 1000) * audioFx.effectiveSpeed);
  }

  isCurrent(t: Track) { return !!this.player.current && sameTrack(this.player.current, t); }

  onBackendPlayerStatus(fn: (status: PlayerState["status"]) => void): () => void {
    this.backendPlayerListeners.add(fn);
    return () => this.backendPlayerListeners.delete(fn);
  }

  onExplicitAudioPlay(fn: () => void): () => void {
    this.explicitAudioPlayListeners.add(fn);
    return () => this.explicitAudioPlayListeners.delete(fn);
  }

  private notifyExplicitAudioPlay() {
    for (const fn of this.explicitAudioPlayListeners) fn();
  }

  play(tracks: Track[], index = 0, context?: string, fromListOverride?: ListKey | null) {
    const t0 = tracks[index];
    if (!t0) return;
    this.skipHint = null;
    pulseSkinAction("play");
    const same = this.isCurrent(t0);
    if (this.videoMode && same && this.videoPlayback) {
      this.videoPlayback.restart();
    } else {
      this.notifyExplicitAudioPlay();
    }
    this.pendingPlay = { key: trackKey(t0), at: performance.now() };
    this.optimistic({ current: t0, status: "loading", position: 0, duration: t0.duration_ms ? t0.duration_ms / 1000 : null });
    // Started from an open list, mix or artist page: counts for Home Recently played & sidebar.
    const l = fromListOverride !== undefined
      ? fromListOverride
      : this.view === "list" ? this.openList
      : this.view === "section" && this.section?.mix ? this.sectionMixKey(this.section)
      : null;
    const fromList = l && l.kind === "album" ? { ...l, tracks: [] } : l;
    backend().call("set_playing_from", { list: fromList });
    const from = {
      list: fromList,
      artist: this.view === "artist" ? this.openArtist : null,
      search: this.view === "search",
    };
    this.playOrigin = { context: context ?? null, list: fromList, artist: from.artist };
    const wantKey = trackKey(t0);
    return backend().call("play", { tracks, index, context: context ?? null, from }).catch((err) => {
      if (this.pendingPlay?.key === wantKey) this.pendingPlay = null;
      throw err;
    });
  }

  /**
   * Where "Playing from <context>" leads: the list or artist page the queue
   * was started from when its name matches, else a list or artist with that
   * name (Liked Songs, a playlist, the playing song's artist), else the page
   * it was started from. null when nothing fits (radio, search results).
   */
  playingFromTarget(): { list: ListKey } | { artist: string } | null {
    const ctx = this.queue.context?.trim();
    if (!ctx) return null;
    const same = (a: string | null | undefined) => !!a && a.trim().toLowerCase() === ctx.toLowerCase();
    const o = this.playOrigin;
    if (o?.list && same(this.listTitle(o.list))) return { list: o.list };
    if (o?.artist && same(o.artist)) return { artist: o.artist };
    if (same(t("library.liked"))) return { list: { kind: "liked" } };
    const pl = this.library.playlists.find((p) => same(p.name));
    if (pl) return { list: { kind: "playlist", id: pl.id } };
    // A mix of that name: today's, else the one the songs were played from.
    const mix = [...(this.home.mixes ?? []), ...(this.search.mixes ?? [])].find((m) => same(m.title));
    if (mix) return { list: this.mixKey(mix) };
    const played = this.library.recent.find((r) => r.kind === "song" && r.from?.kind === "mix" && same(r.from.title));
    if (played?.kind === "song" && played.from) return { list: played.from };
    const cur = this.player.current;
    if (cur && (same(cur.artist) || same(primaryArtist(cur.artist)))) return { artist: primaryArtist(cur.artist) };
    if (cur?.album && same(cur.album)) return { list: { kind: "album", title: cur.album, artist: primaryArtist(cur.artist), tracks: [] } };
    if (o && (!o.context || same(o.context))) {
      if (o.list) return { list: o.list };
      if (o.artist) return { artist: o.artist };
    }
    return null;
  }

  /** The list key of an open mix page (so playing from it counts as the mix). */
  sectionMixKey(s: Section): ListKey | null {
    return s.mix ? { kind: "mix", id: s.mix.id, title: s.title, hue: s.accentHue, label: s.mix.label } : null;
  }
  /** The list key of a mix. */
  mixKey(m: DailyMix): Extract<ListKey, { kind: "mix" }> {
    return { kind: "mix", id: m.id, title: m.title, hue: m.accent_hue, label: mixLabel(m) };
  }
  /** Today's version of the mix `id` (Home, Search), if there is one. */
  findMix(id: string): DailyMix | null {
    return (this.home.mixes ?? []).find((m) => m.id === id) ?? (this.search.mixes ?? []).find((m) => m.id === id) ?? null;
  }
  /** Opens a mix page: today's mix, else the songs played from it lately. */
  openMix(m: DailyMix | Extract<ListKey, { kind: "mix" }>) {
    const mix = "tracks" in m ? m : this.findMix(m.id);
    if (mix) {
      this.openSection({
        title: mix.title,
        icon: mix.kind === "time" ? "clock" : mix.kind === "weekly" ? "calendar" : mix.kind === "discovery" || mix.kind === "intent" ? "sparkles" : "disc-3",
        tracks: mix.tracks,
        subtitle: mix.subtitle,
        tags: mix.tags,
        by: t("search.mix.by"),
        accentHue: mix.accent_hue,
        mix: { id: mix.id, label: mixLabel(mix) },
        canSavePlaylist: true,
      });
      return;
    }
    const k = m as Extract<ListKey, { kind: "mix" }>;
    this.openSection({
      title: k.title,
      icon: "disc-3",
      tracks: this.listTracks(k),
      by: t("search.mix.by"),
      accentHue: k.hue,
      mix: { id: k.id, label: k.label ?? "" },
      canSavePlaylist: true,
    });
  }

  /** Opens what "Playing from" names; false when there is nothing to open. */
  openPlayingFrom(): boolean {
    const to = this.playingFromTarget();
    if (!to) return false;
    if ("artist" in to) this.openArtistPage(to.artist);
    else this.openListView(to.list);
    return true;
  }
  playOne(t: Track) { return this.play([t], 0); }
  togglePlay() {
    if (this.videoMode && this.videoPlayback && this.player.current) {
      this.videoPlayback.togglePlay();
      return Promise.resolve();
    }
    if (!this.player.current) {
      this.notifyExplicitAudioPlay();
      return backend().call("play_recent");
    }
    const willPlay = !this.audioPlaying && !this.audioLoading;
    if (willPlay) this.notifyExplicitAudioPlay();
    pulseSkinAction(willPlay ? "play" : "pause");
    this.optimistic({ status: willPlay ? "playing" : "paused" });
    return backend().call("toggle_play");
  }
  pause() {
    if (!this.player.current) return Promise.resolve();
    if (this.audioPlaying || this.audioLoading) {
      pulseSkinAction("pause");
      this.optimistic({ status: "paused" });
    }
    return backend().call("pause");
  }
  resume() {
    if (!this.player.current) return Promise.resolve();
    if (!this.audioPlaying) {
      pulseSkinAction("play");
      this.optimistic({ status: "playing" });
    }
    return backend().call("resume");
  }
  private skipHint: { dir: -1 | 1; at: number } | null = null;
  recentSkipDir(): -1 | 0 | 1 {
    return this.skipHint && performance.now() - this.skipHint.at < 1500 ? this.skipHint.dir : 0;
  }
  next() { this.pendingPlay = null; this.skipHint = { dir: -1, at: performance.now() }; pulseSkinAction("next"); return backend().call("next"); }
  previous() { this.pendingPlay = null; this.skipHint = { dir: 1, at: performance.now() }; pulseSkinAction("prev"); return backend().call("previous"); }
  previousSong() { this.pendingPlay = null; this.skipHint = { dir: 1, at: performance.now() }; pulseSkinAction("prev"); return backend().call("previous_song"); }
  seek(sec: number) {
    pulseSkinAction("seek");
    if (this.videoMode && this.videoPlayback) {
      this.videoPlayback.seek(sec);
      return Promise.resolve();
    }
    this.optimistic({ position: sec });
    return backend().call("seek", { position: sec });
  }
  seekRelative(d: number) { return this.seek(Math.max(0, Math.min(this.duration ?? 0, this.position + d))); }
  setVolume(v: number) { this.optimistic({ volume: v, muted: false }); return backend().call("set_volume", { volume: v }); }
  toggleMute() { this.optimistic({ muted: !this.player.muted }); return backend().call("toggle_mute"); }
  toggleShuffle() { this.optimistic({ shuffle: !this.player.shuffle }); return backend().call("set_shuffle", { on: this.player.shuffle }); }
  setShuffle(on: boolean) { this.optimistic({ shuffle: on }); return backend().call("set_shuffle", { on }); }
  cycleRepeat() {
    const next: Record<RepeatMode, RepeatMode> = { off: "all", all: "one", one: "off" };
    return this.setRepeat(next[this.player.repeat]);
  }
  setRepeat(mode: RepeatMode) { this.optimistic({ repeat: mode }); return backend().call("set_repeat", { mode }); }
  setLoop(a: number | null, b: number | null) { this.optimistic({ loop_a: a, loop_b: b }); return backend().call("set_loop", { a, b }); }
  get volume() { return this.player.muted ? 0 : this.player.volume; }

  private optimistic(p: Partial<PlayerState>) { this.setPlayer({ ...this.player, ...p }); }

  // ---- queue ----
  queueAdd(tracks: Track[], next: boolean) {
    this.toast(tracks.length === 1 ? tf(next ? "toast.play_next" : "toast.queued", { title: tracks[0].title }) : tf("toast.queued_n", { n: tracks.length }));
    return backend().call("queue_add", { tracks, next });
  }
  queueRemove(index: number) { return this.queueRemoveMany([index]); }
  queueMove(from: number, to: number) {
    const q = { ...this.queue, items: [...this.queue.items] };
    moveIn(q, from, to);
    this.queueShow(q);
    return backend().call("queue_move", { from, to });
  }
  /** Moves these songs (queue indices) to `dest` and on, in their order: one step on screen. */
  async queueMoveMany(indices: number[], dest: number) {
    const sorted = [...indices].sort((a, b) => a - b);
    const q = { ...this.queue, items: [...this.queue.items] };
    const steps: [number, number][] = [];
    // Each song lands right after the one before; later songs (higher
    // indices) are not shifted by that, so their indices stay right.
    for (let i = 0; i < sorted.length; i++) {
      const from = sorted[i], to = dest + i;
      if (from !== to) { steps.push([from, to]); moveIn(q, from, to); }
    }
    if (!steps.length) return;
    this.queueShow(q);
    for (const [from, to] of steps) await backend().call("queue_move", { from, to });
  }
  /** Takes these songs (queue indices) out: one step on screen. The playing song is left to the core. */
  async queueRemoveMany(indices: number[]) {
    const desc = [...new Set(indices)].sort((a, b) => b - a);
    const cur = this.queue.index;
    if (desc.some((i) => i === cur)) {
      for (const index of desc) await backend().call("queue_remove", { index });
      return;
    }
    const q = { ...this.queue, items: [...this.queue.items] };
    for (const i of desc) {
      if (i < 0 || i >= q.items.length) continue;
      q.items.splice(i, 1);
      if (q.index != null && i < q.index) q.index--;
      else if (q.index != null && i <= q.index + q.user) q.user = Math.max(0, q.user - 1);
      else if (q.index == null && i < q.user) q.user = Math.max(0, q.user - 1);
    }
    this.queueShow(q);
    for (const index of desc) await backend().call("queue_remove", { index });
  }
  /** Queue shown before the core confirms it (signature), the newest core queue held meanwhile. */
  private queueWant: string | null = null;
  private queueHeld: QueueState | null = null;
  private queueWait = 0;
  private queueShow(q: QueueState) {
    this.queue = q;
    this.scheduleUpcomingArtistPreload();
    this.queueWant = queueSig(q);
    clearTimeout(this.queueWait);
    // The core said something else after all: its queue wins.
    this.queueWait = setTimeout(() => {
      const held = this.queueHeld;
      this.queueSettled();
      if (held) {
        this.queue = held;
        this.scheduleUpcomingArtistPreload();
      }
    }, 1500) as unknown as number;
  }
  private queueSettled() {
    clearTimeout(this.queueWait);
    this.queueWant = null;
    this.queueHeld = null;
  }
  queueClear() { return backend().call("queue_clear"); }
  queueJump(index: number) { this.pendingPlay = null; this.skipHint = null; return backend().call("queue_jump", { index }); }
  /** Songs after the current one. */
  get upNext(): { track: Track; index: number }[] {
    const i = this.queue.index ?? -1;
    return this.queue.items.map((track, index) => ({ track, index })).filter((x) => x.index > i);
  }

  // ---- library ----
  isLiked(t: Track) { return this.likedKeys.has(trackKey(t)); }
  isDislikedTrack(track: Track) { return this.dislikedKeys.has(trackKey(track)); }
  toggleDislikeTrack(track: Track) {
    const on = !this.isDislikedTrack(track);
    const k = trackKey(track);
    const cur = this.library.disliked_tracks ?? [];
    this.library.disliked_tracks = on ? (cur.includes(k) ? cur : [...cur, k]) : cur.filter((x) => x !== k);
    if (on) {
      this.home.recs = this.home.recs.filter((x) => trackKey(x) !== k);
      if (this.home.mixes) {
        this.home.mixes = this.home.mixes
          .map((m) => ({ ...m, tracks: m.tracks.filter((x) => trackKey(x) !== k) }))
          .filter((m) => m.tracks.length > 0);
      }
      if (this.section?.canSavePlaylist) {
        this.section = { ...this.section, tracks: this.section.tracks.filter((x) => trackKey(x) !== k) };
      }
      // Not interested in the song that is playing right now: skip it at once.
      if (this.currentKey === k) this.next().catch(() => {});
    }
    this.toast(t(on ? "taste.toast.track_disliked" : "taste.toast.track_restored"), "info");
    return backend().call("taste_dislike_track", { track, disliked: on }).catch(() => {});
  }
  toggleLike(t: Track) {
    const on = !this.isLiked(t);
    pulseSkinAction(on ? "like" : "unlike");
    this.library.liked = on ? [t, ...this.library.liked] : this.library.liked.filter((x) => trackKey(x) !== trackKey(t));
    this.likeBatch.set(trackKey(t), { track: t, on });
    clearTimeout(this.likeTimer);
    this.likeTimer = window.setTimeout(() => this.flushLikes(), LIKE_BATCH_MS);
    return Promise.resolve();
  }
  /** Likes or unlikes many songs at once (a selection, "Clear Liked Songs"):
   *  the list changes at once, the backend gets one call. */
  setLiked(tracks: Track[], on: boolean) {
    if (!tracks.length) return Promise.resolve();
    const ks = new Set(tracks.map(trackKey));
    for (const k of ks) this.likeBatch.delete(k);
    const rest = this.library.liked.filter((x) => !ks.has(trackKey(x)));
    this.library.liked = on ? [...tracks.filter((x) => !this.likedKeys.has(trackKey(x))), ...this.library.liked] : rest;
    return backend().call("like_many", { tracks, on });
  }
  // ---- select mode (multi-select in track lists) ----
  /** The list in select mode, picked song keys, and last clicked index for Shift+Click ranges. */
  picking = $state<{ list: string; keys: string[]; anchor?: number } | null>(null);
  private pickedSet = $derived(new Set(this.picking?.keys ?? []));
  /** Only Liked Songs (also per artist) and own playlists can drop songs in bulk. */
  canPick(l: ListKey | null | undefined) { return !!l && (l.kind === "liked" || l.kind === "artist_liked" || (l.kind === "playlist" && !!this.playlist(l.id))); }
  isPicking(l: ListKey | null | undefined) { return !!l && this.picking?.list === listId(l); }
  isPicked(t: Track) { return this.pickedSet.has(trackKey(t)); }
  startPicking(l: ListKey, first?: Track, anchor?: number) { this.picking = { list: listId(l), keys: first ? [trackKey(first)] : [], anchor }; }
  stopPicking() { this.picking = null; }
  togglePicked(t: Track) {
    const p = this.picking;
    if (!p) return;
    this.picking = { ...p, keys: togglePickedKey(p.keys, trackKey(t)) };
  }
  /** Toggles row `index` (or selects the inclusive range from `anchor` when `shift` is held). */
  togglePickedAt(tracks: readonly Track[], index: number, shift = false) {
    const p = this.picking;
    const tr = tracks[index];
    if (!p || !tr) return;
    if (shift && p.anchor != null) {
      this.picking = { ...p, keys: pickRangeKeys(tracks, p.keys, p.anchor, index, true), anchor: index };
      return;
    }
    this.picking = { ...p, keys: togglePickedKey(p.keys, trackKey(tr)), anchor: index };
  }
  /** Picks all `tracks`, or none when all are picked already. */
  pickAll(tracks: Track[]) {
    const p = this.picking;
    if (!p) return;
    this.picking = { ...p, keys: toggleAllKeys(tracks, p.keys), anchor: undefined };
  }
  pickedTracksOf(tracks: readonly Track[]): Track[] {
    return selectedTracksOf(tracks, this.picking?.keys ?? []);
  }
  /** Removes the picked songs of `l` in one go and leaves select mode. */
  removePicked(l: ListKey) {
    if (!this.isPicking(l)) return;
    const ks = this.pickedSet;
    const tracks = this.listTracks(l).filter((x) => ks.has(trackKey(x)));
    this.picking = null;
    this.removeTracks(l, tracks);
  }
  /** Removes `tracks` from Liked Songs or an own playlist (one backend call). */
  removeTracks(l: ListKey, tracks: Track[]) {
    if (!tracks.length) return;
    const n = tracks.length;
    if (l.kind === "liked" || l.kind === "artist_liked") {
      const ks = new Set(tracks.map(trackKey));
      const clearingAll = l.kind === "liked" && this.library.liked.length > 0 && this.library.liked.every((x) => ks.has(trackKey(x)));
      if (clearingAll) {
        this.likeBatch.clear();
        clearTimeout(this.likeTimer);
        this.likeTimer = 0;
        this.library.liked = [];
        void backend().call("clear_liked", {});
      } else {
        void this.setLiked(tracks, false);
      }
      this.toast(tf("toast.removed_n_liked", { n }), "ok", { label: t("toast.undo"), run: () => { void this.setLiked(tracks, true); } });
    } else if (l.kind === "playlist") {
      const ks = new Set(tracks.map(trackKey));
      const p = this.playlist(l.id);
      if (!p) return;
      const indices = p.tracks.flatMap((x, i) => (ks.has(trackKey(x)) ? [i] : []));
      const before = [...p.tracks];
      p.tracks = p.tracks.filter((x) => !ks.has(trackKey(x)));
      void backend().call("playlist_remove_many", { id: l.id, indices });
      this.toast(tf("toast.removed_n_from", { n, name: p.name }), "ok", {
        label: t("toast.undo"),
        // Back in their old places.
        run: () => { for (const i of [...indices].sort((a, b) => a - b)) void backend().call("list_insert", { list: l, index: i, track: before[i] }); },
      });
    }
  }
  /** "Clear Liked Songs": asks first, then removes all of them at once. */
  clearLiked() {
    const all = [...this.library.liked];
    if (!all.length) return;
    this.ask({
      title: t("liked.clear.title"),
      body: tf("liked.clear.body", { n: all.length }),
      ok: t("liked.clear.ok"),
      danger: true,
      run: () => { this.picking = null; this.removeTracks({ kind: "liked" }, all); },
    });
  }

  // Hearts tapped close together (unliking a lot of songs one by one) are
  // sent as one call after a short pause: each call saved and redrew the
  // whole library, and many in a row could leave a black screen.
  private likeBatch = new Map<string, { track: Track; on: boolean }>();
  private likeTimer = 0;
  flushLikes() {
    clearTimeout(this.likeTimer);
    this.likeTimer = 0;
    if (!this.likeBatch.size) return;
    const all = [...this.likeBatch.values()];
    this.likeBatch.clear();
    for (const on of [true, false]) {
      const tracks = all.filter((x) => x.on === on).map((x) => x.track);
      if (tracks.length === 1) void backend().call("like", { track: tracks[0], on });
      else if (tracks.length) void backend().call("like_many", { tracks, on });
    }
  }
  private withPendingLikes(liked: Track[]): Track[] {
    const add: Track[] = [];
    const drop = new Set<string>();
    for (const [k, x] of this.likeBatch) (x.on ? add.push(x.track) : drop.add(k));
    const have = new Set(liked.map(trackKey));
    return [...add.filter((x) => !have.has(trackKey(x))), ...liked.filter((x) => !drop.has(trackKey(x)))];
  }
  allowed(t: Track) { return !(this.config?.audio.hide_explicit && rating(t) !== "clean"); }
  private playlistsById = $derived.by(() => {
    const index = new Map<string, Playlist>();
    for (const p of this.library.playlists) if (!index.has(p.id)) index.set(p.id, p);
    return index;
  });
  playlist(id: string): Playlist | undefined { return this.playlistsById.get(id); }
  get addSongsOpen(): boolean {
    return (
      this.addSongs != null &&
      this.view === "list" &&
      this.openList?.kind === "playlist" &&
      this.openList.id === this.addSongs.id &&
      !!this.playlist(this.addSongs.id)
    );
  }
  private pruneAddSongs() {
    if (!this.addSongsOpen) this.addSongs = null;
  }
  async createPlaylist(name: string, tracks: Track[] = []) {
    return backend().call<string>("playlist_create", { name, tracks });
  }
  /** The playlist saved from a mix (same name, same songs in the same order),
   *  or null. Only such an unchanged copy may be removed again from the mix. */
  savedMixPlaylist(name: string, tracks: Track[]): Playlist | null {
    const keys = tracks.map(trackKey);
    return this.library.playlists.find((p) =>
      p.name === name && p.tracks.length === keys.length && p.tracks.every((x, i) => trackKey(x) === keys[i]),
    ) ?? null;
  }
  /** Saves a mix as a playlist, or removes its unchanged saved copy again. */
  async toggleMixPlaylist(name: string, tracks: Track[]) {
    const own = this.savedMixPlaylist(name, tracks);
    if (own) {
      await this.deletePlaylist(own.id);
      this.toast(t("taste.mix.removed_playlist"), "ok");
    } else if (tracks.length) {
      await this.createPlaylist(name, tracks);
      this.toast(t("taste.mix.saved_playlist"), "ok");
    }
  }
  renamePlaylist(id: string, name: string) { return backend().call("playlist_rename", { id, name }); }
  deletePlaylist(id: string) {
    if (this.addSongs?.id === id) this.addSongs = null;
    const isDeleted = (r: Route) => r.view === "list" && r.list?.kind === "playlist" && r.list.id === id;
    this.history = this.history.filter((r) => !isDeleted(r));
    if (this.view === "list" && this.openList?.kind === "playlist" && this.openList.id === id) this.back();
    this.forwardHistory = this.forwardHistory.filter((r) => !isDeleted(r));
    return backend().call("playlist_delete", { id });
  }
  /** `quiet`: the place you tapped already shows it (a tick in a menu, a
   *  row in a panel), so no toast on top. */
  addToPlaylist(id: string, tracks: Track[], quiet = false) {
    const p = this.playlist(id);
    const viewing = this.view === "list" && this.openList?.kind === "playlist" && this.openList.id === id;
    if (!viewing && !quiet) {
      this.toast(tracks.length === 1 ? tf("toast.added_to_playlist", { name: p?.name ?? "" }) : tf("toast.added_n_to_playlist", { n: tracks.length, name: p?.name ?? "" }));
    }
    return backend().call("playlist_add", { id, tracks });
  }
  removeFromList(list: ListKey, index: number) {
    if (list.kind === "playlist") return backend().call("playlist_remove", { id: list.id, index });
    if (list.kind === "liked") { const tr = this.library.liked[index]; if (tr) return this.toggleLike(tr); }
    if (list.kind === "downloads") { const tr = this.library.downloads[index]; if (tr) return backend().call("download_remove", { track: tr }); }
    if (list.kind === "recent") return backend().call("recent_remove", { index });
  }
  movePlaylistItem(id: string, from: number, to: number) {
    const p = this.playlist(id);
    if (p) { const [it] = p.tracks.splice(from, 1); p.tracks.splice(to, 0, it); }
    return backend().call("playlist_move", { id, from, to });
  }
  // ---- library folders ----
  folder(id: string) { return this.library.folders?.find((f) => f.id === id); }
  folderOf(playlist: string) { return folderOf(this.library, playlist); }
  folderPlaylists(id: string) {
    return this.folder(id)?.playlists.map((pid) => this.playlist(pid)).filter((p) => !!p) ?? [];
  }
  folderTracks(id: string): Track[] { return this.folderPlaylists(id).flatMap((p) => p.tracks); }
  /** Name dialog for a new folder; `playlists` move into it. */
  newFolder(playlists: string[] = []) {
    const n = (this.library.folders?.length ?? 0) + 1;
    this.nameDialog = {
      tracks: [], initial: "", title: t("library.folder.new"), placeholder: t("library.folder.placeholder"), fallback: tf("library.folder.default_name", { n }),
      onSubmit: async (name: string) => {
        const id = await backend().call<string>("folder_create", { name, playlists });
        if (playlists.length && id) this.toast(tf("toast.moved_to_folder", { name: cleanFolderName(name) }));
      },
    };
  }
  renameFolderDialog(id: string) {
    const f = this.folder(id);
    if (!f) return;
    this.nameDialog = {
      tracks: [], initial: f.name, title: t("library.folder.rename"), placeholder: t("library.folder.placeholder"), okLabel: t("dialog.save"), nonEmpty: true,
      onSubmit: (name: string) => { setFolderName(this.library, id, name); return backend().call("folder_rename", { id, name }); },
    };
  }
  deleteFolder(id: string) {
    const f = this.folder(id);
    if (!f) return;
    this.confirm = {
      title: t("library.folder.delete.title"), body: tf("library.folder.delete.body", { name: f.name }), ok: t("list.delete.confirm.ok"), danger: true,
      run: () => {
        if (this.libraryFolder === id) this.libraryFolder = null;
        dropFolder(this.library, id);
        return backend().call("folder_delete", { id });
      },
    };
  }
  /** Puts a playlist into a folder, or out of folders with null. */
  movePlaylistToFolder(playlist: string, folder: string | null) {
    const from = this.folderOf(playlist)?.id ?? null;
    if (from === folder) return;
    setPlaylistFolder(this.library, playlist, folder);
    const name = folder ? this.folder(folder)?.name : null;
    this.toast(name ? tf("toast.moved_to_folder", { name }) : t("toast.removed_from_folder"));
    return backend().call("folder_set", { playlist, folder });
  }
  isPinned(l: ListKey) { return this.library.pinned.some((p) => sameList(p, l)); }
  togglePin(l: ListKey) { return backend().call("pin", { list: l, on: !this.isPinned(l) }); }
  isSavedAlbum(l: ListKey) { return this.library.saved_albums.some((p) => sameList(p, l)); }
  toggleSaveAlbum(l: ListKey) { return backend().call("save_album", { list: l, on: !this.isSavedAlbum(l) }); }
  follows(a: string) { return this.library.followed.some((x) => x.toLowerCase() === a.toLowerCase()); }
  toggleFollow(a: string) {
    const on = !this.follows(a);
    this.library.followed = on ? [...this.library.followed, a] : this.library.followed.filter((x) => x.toLowerCase() !== a.toLowerCase());
    const page = this.artists[a.toLowerCase()];
    if (page?.info) {
      const next = Math.max(0, (page.info.fans ?? 0) + (on ? 1 : -1));
      page.info = { ...page.info, fans: next > 0 ? next : null };
    }
    return backend().call("follow", { artist: a, on });
  }
  isDownloadedKey(key: string) { return this.downloadedKeys.has(key); }
  isDownloaded(tr: Track) { return this.isDownloadedKey(trackKey(tr)); }
  download(tracks: Track[]) {
    for (const tr of tracks) {
      const k = trackKey(tr);
      if (!this.isDownloadedKey(k) && !(k in this.downloading)) this.downloading[k] = null;
    }
    return backend().call("download", { tracks });
  }
  /** Other devices of the signed-in account that can download (watches cannot). */
  get downloadDevices(): Device[] {
    return this.account ? this.devices.filter((d) => d.kind === "account" && (d as Device & { platform?: string }).platform !== "wearos") : [];
  }
  /** Download button, right-click or long press: pick this device or another one of the account. */
  openDownloadMenu(e: MouseEvent, tracks: Track[]) {
    if (!tracks.length || !this.downloadDevices.length) return;
    e.preventDefault();
    this.closeMenus();
    this.controlMenu = { menu: "download", x: e.clientX, y: e.clientY, tracks };
  }
  /** "Download on another device": Rust sends it there, or keeps it in the account until that device is online (it says which in a toast). */
  downloadOn(device: string, tracks: Track[]) {
    if (!tracks.length) return Promise.resolve();
    return backend().call("download_on_device", { device, tracks }).catch((e) => this.toast(String(e), "info"));
  }
  cancelDownloads(tracks: Track[]) {
    const busy = tracks.filter((tr) => trackKey(tr) in this.downloading);
    const list = busy.length ? busy : tracks;
    for (const tr of list) delete this.downloading[trackKey(tr)];
    if (!list.length) return Promise.resolve();
    return backend().call("download_cancel", { tracks: list });
  }
  /** Shares a song or list: on phones the share menu opens, on the desktop the link is copied. */
  share(what: { track?: Track; list?: ListKey }) {
    if (this.compact) { this.shareSheet = what; return Promise.resolve(null); }
    return backend().call<string>("share", what);
  }
  /** Shares an artist: share menu on phones, on the desktop the link is copied. */
  shareArtist(artist: string) {
    if (this.compact) { this.shareSheet = { artist }; return Promise.resolve(null); }
    return backend().call<string>("copy_artist_link", { artist });
  }
  /** Shares loose songs (recap): share menu on phones, else copied. */
  shareSongs(what: { title: string; tracks: Track[]; kind?: "song" | "playlist" | "album" }) {
    if (!what.tracks.length) return Promise.resolve(null);
    if (this.compact) { this.shareSheet = { songs: what }; return Promise.resolve(null); }
    return backend().call<string>("share_songs", { ...what, kind: what.kind ?? "playlist" });
  }

  /** Songs of a list. */
  listTracks(l: ListKey): Track[] {
    switch (l.kind) {
      case "liked": return this.library.liked;
      case "recent": return this.library.recent.flatMap((r) => (r.kind === "song" ? [r.track] : []));
      case "playlist": return this.playlist(l.id)?.tracks ?? [];
      case "album": return l.tracks;
      case "artist_liked": return this.library.liked.filter((x) => x.artist.toLowerCase().includes(l.artist.toLowerCase()));
      case "downloads": return this.library.downloads;
      case "mix": {
        const today = this.findMix(l.id);
        if (today) return today.tracks;
        return this.library.recent.flatMap((r) => (r.kind === "song" && r.from?.kind === "mix" && r.from.id === l.id ? [r.track] : []));
      }
    }
  }
  listTitle(l: ListKey): string {
    switch (l.kind) {
      case "liked": return t("library.liked");
      case "recent": return t("library.recent");
      case "playlist": return this.playlist(l.id)?.name ?? "";
      case "album": return l.title;
      case "artist_liked": return `${l.artist} · ${t("library.liked")}`;
      case "downloads": return t("library.downloads");
      case "mix": return l.title;
    }
  }

  /** Sidebar entries (app sidebar_items): pinned lists first (they count
   *  towards `n`), then the most used recent lists and artist pages (listening
   *  from them counts most, ties by recency). */
  sidebarItems(n: number): SideItem[] {
    const lib = this.library;
    const hidden = new Set(lib.hidden_sidebar);
    const exists = (k: ListKey) => k.kind !== "playlist" || this.playlistsById.has(k.id);
    const weights = lib.sidebar_weights ?? {};
    const pinned = lib.pinned.filter(exists);
    const room = Math.max(0, n - pinned.length);
    const recent: { w: number; i: number; item: SideItem }[] = [];
    lib.recent_lists.filter(exists).filter((k) => !lib.pinned.some((p) => sameList(p, k))).forEach((k, i) => {
      if (!hidden.has(listId(k))) recent.push({ w: weights[listId(k)] ?? 0, i, item: { kind: "list", list: k } });
    });
    (lib.recent_artists ?? []).forEach((a, i) => {
      const id = `artist:${a.name.trim().toLowerCase()}`;
      if (!hidden.has(id)) recent.push({ w: weights[id] ?? 0, i, item: { kind: "artist", name: a.name, track: a.track ?? null } });
    });
    recent.sort((a, b) => b.w - a.w || a.i - b.i);
    return [...pinned.map((l): SideItem => ({ kind: "list", list: l })), ...recent.slice(0, room).map((r) => r.item)].slice(0, n);
  }

  // ---- navigation (app/navigation.rs) ----
  private albumCoverSeed(title: string, artist: string): Track {
    return { id: `album:${artist}:${title}`, source: "deezer", title, artist, album: title };
  }
  private albumReleaseMeta(title: string, artist: string): { kind?: ReleaseKind; tracks?: number | null } | null {
    const tl = title.trim().toLowerCase();
    const al = primaryArtist(artist).trim().toLowerCase();
    if (!tl) return null;
    const match = (r: { title: string; artist: string; kind: ReleaseKind; tracks?: number | null }) =>
      r.title.trim().toLowerCase() === tl && (!al || primaryArtist(r.artist).trim().toLowerCase() === al);
    const hit =
      this.artists[al]?.releases.find((r) => r.title.trim().toLowerCase() === tl)
      ?? this.home.new_releases.find(match)
      ?? this.search.albums.find(match);
    return hit ? { kind: hit.kind, tracks: hit.tracks } : null;
  }
  private readMainScrollTop(): number {
    const sc = typeof document !== "undefined" ? document.getElementById("main-scroll") : null;
    return sc ? Math.max(0, Math.round(sc.scrollTop)) : 0;
  }
  setPendingScroll(top: number | null | undefined) {
    this.pendingScrollTop = top != null && Number.isFinite(top) && top > 0 ? Math.max(0, Math.round(top)) : null;
  }
  consumePendingScroll(): number | null {
    const top = this.pendingScrollTop;
    this.pendingScrollTop = null;
    return top;
  }
  private route(): Route {
    const artistView = isArtistView(this.view);
    const list = this.view === "list" && this.openList
      ? (this.openList.kind === "album" && !this.openList.artist.startsWith("@")
          ? {
              ...this.openList,
              tracks: [],
              cover: this.openList.cover ?? this.openList.tracks[0] ?? null,
              loading: true,
              ...(this.openList.expectedTracks == null && this.openList.tracks.length ? { expectedTracks: this.openList.tracks.length } : {}),
            }
          : this.openList)
      : null;
    return {
      view: this.view,
      list,
      artist: artistView ? this.openArtist : null,
      profile: this.view === "profile" ? this.openProfile : null,
      section: this.view === "section" ? this.section : null,
      plugin: this.view === "plugin" ? this.openPlugin : null,
      scrollTop: this.readMainScrollTop(),
    };
  }
  private clearSearchState() {
    clearTimeout(this.searchTimer);
    if (
      this.search.query || this.search.tracks.length || this.search.artists.length
      || this.search.albums.length || this.search.suggestions.length || this.search.lyric_hits.length
      || this.search.errors.length || this.search.loading || this.search.error
    ) {
      this.search = emptySearch();
    }
    backend().call("release_search").catch(() => {});
  }
  private trimOffscreen(prevView: View, sameTargetChanged = false) {
    if (this.view !== "list") this.openList = null;
    if (!isArtistView(this.view)) this.openArtist = null;
    if (this.view !== "profile") this.openProfile = null;
    if (this.view !== "section") this.section = null;
    if (this.view !== "plugin") this.openPlugin = null;
    // Artist pages opened lately stay, so going back to one is instant
    // (memory pressure still empties them: trimMemory).
    this.trimArtistCache(32);
    if (prevView === "search" && this.view !== "search") this.clearSearchState();
    if (prevView !== this.view || sameTargetChanged) {
      const protect = this.protectedArtistKeys();
      backend().trimCovers?.(320);
      pruneTrackedKeys(this.photoAsked, this.artistPhotos, 256, [this.artistPhotosLow, this.artistPhotosMedium, this.artistPhotoSettled], protect);
      pruneTrackedKeys(this.verifiedAsked, this.verified, 256, [], protect);
      trimReveals(256);
    }
  }
  private pushView(v: View): View {
    const prev = this.view;
    this.settingsOpen = false;
    const r = this.route();
    // Tab pages keep their place: Home, Search and Library open where you
    // left them, also when you come back by tapping the tab (not only Back).
    if (TAB_ROOTS.has(prev)) this.tabScroll[prev] = r.scrollTop ?? 0;
    this.history.push(r);
    if (this.history.length > HISTORY_CAP) this.history.shift();
    this.forwardHistory = [];
    this.pendingScrollTop = null;
    if (TAB_ROOTS.has(v)) this.setPendingScroll(this.tabScroll[v]);
    this.view = v;
    this.selectedRow = null;
    this.pruneAddSongs();
    return prev;
  }
  private fetchAlbumTracks(l: Extract<ListKey, { kind: "album" }>) {
    // Seen before: show the cached songs at once, refresh quietly behind them.
    const cached = albumCacheGet(l.title, l.artist);
    if (cached?.length && this.view === "list" && this.openList?.kind === "album" && sameList(this.openList, l) && !this.openList.tracks.length) {
      this.openList = { ...this.openList, tracks: cached, cover: this.openList.cover ?? cached[0] ?? null, loading: false };
    }
    backend().call<Track[]>("album", { title: l.title, artist: l.artist }).then((full) => {
      if (full?.length) albumCachePut(l.title, l.artist, $state.snapshot(full) as Track[]);
      if (this.view === "list" && this.openList?.kind === "album" && sameList(this.openList, l)) {
        // A failed refresh never empties a list that already shows songs.
        const tracks = full?.length ? full : this.openList.tracks;
        if (cached?.length && full?.length && sameTrackKeys(full, this.openList.tracks)) {
          if (this.openList.loading) this.openList = { ...this.openList, loading: false };
          return;
        }
        this.openList = {
          ...this.openList,
          tracks,
          cover: this.openList.cover ?? l.cover ?? tracks[0] ?? null,
          loading: false,
        };
      }
    }).catch(() => {
      if (this.view === "list" && this.openList?.kind === "album" && sameList(this.openList, l)) {
        this.openList = { ...this.openList, loading: false };
      }
    });
  }
  private artistFreshAt = new Map<string, string>();
  private isArtistClientFresh(k: string): boolean {
    const cur = this.artists[k];
    if (!cur || cur.loading || cur.info_loading || !cur.tracks.length || !cur.info) return false;
    const raw = this.artistFreshAt.get(k);
    if (!raw) return false;
    const ds = this.config.storage?.data_saver ? "1" : "0";
    if (!raw.startsWith(`${ds}:`)) return false;
    const ts = Number(raw.slice(2));
    return Number.isFinite(ts) && Date.now() - ts < 5 * 60_000;
  }
  private fetchArtist(name: string, force = false) {
    const k = name.toLowerCase();
    const cur = this.artists[k];
    if (!force && this.isArtistClientFresh(k)) {
      // Recently visited & already warm in RAM: touch LRU and skip redundant IPC round-trip.
      const idx = this.artistLru.indexOf(k);
      if (idx !== -1) this.artistLru.splice(idx, 1);
      this.artistLru.push(k);
      return;
    }
    if (!cur) {
      this.artists[k] = { name, tracks: [], loading: true, info_loading: true, info: null, similar: [], releases: [] };
    } else if (!cur.tracks.length && !cur.loading) {
      this.artists[k] = { ...cur, loading: true };
    }
    this.scheduleClock();
    backend().call<ArtistPage>("artist", { name }).then((a) => {
      if (!a) {
        if (this.artists[k]?.loading) this.artists[k] = { ...this.artists[k], loading: false, info_loading: false };
        return;
      }
      this.cacheArtist(a, k);
    }).catch(() => {
      if (this.artists[k]) {
        this.artists[k] = { ...this.artists[k], loading: false, info_loading: false };
      }
    });
  }
  retryArtist(name: string) {
    name = primaryArtist(name);
    if (!name) return;
    const k = name.toLowerCase();
    this.artistFreshAt.delete(k);
    const cur = this.artists[k];
    this.artists[k] = cur
      ? { ...cur, loading: true, info_loading: !cur.info }
      : { name, tracks: [], loading: true, info_loading: true, info: null, similar: [], releases: [] };
    this.fetchArtist(name, true);
  }
  private applyRoute(r: Route) {
    const prev = this.view;
    this.setPendingScroll(r.scrollTop);
    this.view = r.view;
    this.openList = r.list;
    this.openArtist = r.artist;
    this.openProfile = r.profile;
    this.openPlugin = r.plugin ?? null;
    this.section = r.section;
    this.selectedRow = null;
    this.pruneAddSongs();
    this.trimOffscreen(prev);
    if (r.view === "list" && r.list?.kind === "album" && r.list.deezerPlaylist) {
      void this.loadDeezerPlaylist(r.list.deezerPlaylist.id);
    } else if (r.view === "list" && r.list?.kind === "album" && !r.list.tracks.length && !r.list.artist.startsWith("@")) {
      this.fetchAlbumTracks(r.list);
    } else if (isArtistView(r.view) && r.artist && !this.artists[r.artist.toLowerCase()]) {
      this.fetchArtist(r.artist);
    } else if (r.view === "search" && this.searchQuery.trim() && !this.search.loading && this.search.query !== this.searchQuery.trim()) {
      this.runSearch(this.searchQuery);
    }
  }
  navigate(v: View | "settings") {
    if (v === "settings") { this.settingsOpen = !this.settingsOpen; return; }
    this.settingsOpen = false;
    if (v === this.view && v !== "list" && v !== "artist" && v !== "profile" && v !== "section") {
      if (v === "now_playing" && this.history.length) return this.back();
      return;
    }
    const prev = this.pushView(v);
    this.trimOffscreen(prev);
  }
  back() {
    if (this.view === "stats" && statsState.recap && !this.settingsOpen) { statsState.recap = null; return; }
    if (this.view === "server" && admin.sub && !this.settingsOpen) { admin.sub = ""; return; }
    this.sharedPreview = null;
    const r = this.history.pop();
    this.settingsOpen = false;
    if (!r) {
      const prev = this.view;
      this.pendingScrollTop = null;
      this.view = "home";
      this.pruneAddSongs();
      this.trimOffscreen(prev);
      return;
    }
    this.forwardHistory.push(this.route());
    if (this.forwardHistory.length > HISTORY_CAP) this.forwardHistory.shift();
    this.applyRoute(r);
  }
  forward() {
    this.sharedPreview = null;
    const r = this.forwardHistory.pop();
    if (!r) return;
    this.settingsOpen = false;
    this.history.push(this.route());
    if (this.history.length > HISTORY_CAP) this.history.shift();
    this.applyRoute(r);
  }
  openDeezerPlaylist(deezerPlaylist: DeezerPlaylist) {
    this.sharedPreview = null;
    const prev = this.pushView("list");
    this.openList = { kind: "album", artist: deezerPlaylist.platform, title: deezerPlaylist.name, tracks: [], loading: true, deezerPlaylist };
    this.trimOffscreen(prev, true);
    void this.loadDeezerPlaylist(deezerPlaylist.id);
  }

  private async loadDeezerPlaylist(id: string) {
    const target = this.openList;
    if (target?.kind !== "album" || target.deezerPlaylist?.id !== id) return;
    try {
      const tracks = await backend().call<Track[]>("deezer_playlists", { query: "", id });
      if (this.openList !== target) return;
      if (!tracks?.length) throw new Error("empty playlist");
      this.openList = { ...target, tracks, loading: false };
    } catch {
      if (this.openList !== target) return;
      this.openList = { ...target, loading: false };
      this.toast(t("collab.failed"), "info");
    }
  }

  openListView(l: ListKey, fetchAlbum = true) {
    if (l.kind === "album" && l.deezerPlaylist) return this.openDeezerPlaylist(l.deezerPlaylist);
    if (l.kind === "mix") { this.openMix(l); return; }
    const albumEmpty = l.kind === "album" && !l.tracks.length && !l.artist.startsWith("@");
    const cached = albumEmpty ? albumCacheGet(l.title, l.artist) : null;
    const meta = l.kind === "album" && !l.artist.startsWith("@") && (!l.releaseKind || l.expectedTracks == null)
      ? this.albumReleaseMeta(l.title, l.artist)
      : null;
    const releaseKind = l.kind === "album" ? (l.releaseKind ?? meta?.kind) : undefined;
    const expectedTracks = l.kind === "album" ? (l.expectedTracks ?? meta?.tracks) : undefined;
    const target: ListKey = l.kind === "album" && !l.artist.startsWith("@")
      ? {
          ...l,
          tracks: cached?.length ? cached : l.tracks,
          cover: l.cover ?? cached?.[0] ?? this.albumCoverSeed(l.title, l.artist),
          loading: cached?.length ? false : (l.loading ?? albumEmpty),
          ...(releaseKind ? { releaseKind } : {}),
          ...(expectedTracks != null ? { expectedTracks } : {}),
        }
      : l;
    this.sharedPreview = null;
    const prev = this.pushView("list");
    this.openList = target;
    this.trimOffscreen(prev, true);
    backend().call("list_opened", { list: target });
    if (fetchAlbum && target.kind === "album" && !target.artist.startsWith("@") && (albumEmpty || !target.tracks.length || target.loading)) {
      this.fetchAlbumTracks(target);
    }
  }
  openAlbum(
    title: string,
    artist: string,
    tracks: Track[] = [],
    cover: Track | null = null,
    meta?: { kind?: ReleaseKind; tracks?: number | null },
  ) {
    const inferred = !artist.startsWith("@") && (!meta?.kind || meta?.tracks == null) ? this.albumReleaseMeta(title, artist) : null;
    const releaseKind = meta?.kind ?? inferred?.kind;
    const expectedTracks = meta?.tracks ?? inferred?.tracks;
    const l: Extract<ListKey, { kind: "album" }> = {
      kind: "album",
      title,
      artist,
      tracks,
      cover: cover ?? tracks[0] ?? this.albumCoverSeed(title, artist),
      loading: !tracks.length && !artist.startsWith("@"),
      ...(releaseKind ? { releaseKind } : {}),
      ...(expectedTracks != null ? { expectedTracks } : {}),
    };
    this.openListView(l, false);
    this.fetchAlbumTracks(l);
  }
  openArtistPage(name: string) {
    name = primaryArtist(name);
    if (!name) return;
    const prev = this.pushView("artist");
    this.openArtist = name;
    this.trimOffscreen(prev, true);
    this.fetchArtist(name);
  }
  /** Card play button: plays an album or release without opening it. */
  async playAlbum(title: string, artist: string) {
    let tracks = albumCacheGet(title, artist) ?? [];
    if (!tracks.length) {
      tracks = (await backend().call<Track[]>("album", { title, artist }).catch(() => null)) ?? [];
      if (tracks.length) albumCachePut(title, artist, $state.snapshot(tracks) as Track[]);
    }
    if (tracks.length) this.play(tracks, 0, title);
  }
  /** Card play button: plays an artist's top songs without opening the page. */
  async playArtist(name: string) {
    name = primaryArtist(name);
    if (!name) return;
    let tracks = this.artists[name.toLowerCase()]?.tracks ?? [];
    if (!tracks.length) {
      const a = await backend().call<ArtistPage>("artist", { name }).catch(() => null);
      tracks = a?.tracks ?? [];
    }
    if (tracks.length) this.play(tracks, 0, name);
  }
  openProfilePage(handle: string) {
    const prev = this.pushView("profile");
    this.openProfile = handle;
    this.trimOffscreen(prev, true);
  }
  /** A plugin's own page (from the sidebar, the quick search or the plugin). */
  openPluginPage(id: string) {
    if (this.view === "plugin" && this.openPlugin === id && !this.settingsOpen) return;
    const prev = this.pushView("plugin");
    this.openPlugin = id;
    this.trimOffscreen(prev, true);
  }
  openSection(s: Section) {
    const prev = this.pushView("section");
    this.section = s;
    this.trimOffscreen(prev, true);
  }
  /** On phones a named page opens straight away (SettingsScreen picks up
   *  `settingsDirect`), not the list of pages. */
  openSettings(page?: SettingsPage) {
    if (page) {
      if (this.compact) this.settingsDirect = page;
      else this.settingsPage = page;
    }
    this.settingsOpen = true;
  }

  // ---- search (app/search.rs) ----
  private searchCache = new Map<string, { at: number; res: SearchResults }>();
  private cacheSearchResult(r: SearchResults) {
    const key = r.query.trim().toLowerCase();
    if (!key || r.loading || r.error || (!r.tracks.length && !r.artists.length && !r.albums.length)) return;
    this.searchCache.delete(key);
    this.searchCache.set(key, { at: Date.now(), res: r });
    if (this.searchCache.size > 32) {
      const oldest = this.searchCache.keys().next().value;
      if (oldest !== undefined) this.searchCache.delete(oldest);
    }
  }
  setQuery(q: string) {
    this.searchQuery = q;
    clearTimeout(this.searchTimer);
    if (!q.trim()) { this.search = { ...this.search, query: "", tracks: [], artists: [], albums: [], lyric_hits: [], mixes: [], loading: false }; return; }
    if (/^(https?:\/\/|glyph:)/i.test(q.trim())) return;
    // Reusing a finished search never sends a request, so it needn't wait for typing to stop.
    const cached = this.searchCache.get(q.trim().toLowerCase());
    if (cached && Date.now() - cached.at < 300_000) {
      this.runSearch(q);
      return;
    }
    this.searchTimer = window.setTimeout(() => this.runSearch(q), 110);
  }
  runSearch(q = this.searchQuery) {
    clearTimeout(this.searchTimer);
    q = q.trim();
    if (!q) return;
    if (/^(https?:\/\/|glyph:)/i.test(q)) return this.importText(q);
    if (this.view !== "search") this.navigate("search");
    const cached = this.searchCache.get(q.toLowerCase());
    if (cached && Date.now() - cached.at < 300_000) {
      this.search = { ...cached.res, query: q, loading: false };
      this.scheduleClock();
      return;
    }
    this.search = { query: q, tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], mixes: [], loading: true, more: false, errors: [] };
    this.scheduleClock();
    backend().call<SearchResults & { paste?: string; text?: string }>("search", { query: q, page: 0 }).then((r) => {
      if (r?.paste) return this.pasted(r.paste, r.text ?? q);
      if (r && this.view === "search" && r.query === this.search.query) {
        syncTrackRatings(r.tracks);
        this.search = r;
        this.cacheSearchResult(r);
        this.scheduleClock();
      }
    }).catch(() => { if (this.view === "search" && this.search.query === q) { this.search = { ...this.search, loading: false, error: t("status.backend_offline") }; this.scheduleClock(); } });
  }
  /** A code or link was pasted into the search field: it is imported instead. */
  private async pasted(kind: string, text: string) {
    this.searchQuery = "";
    this.search = { ...this.search, query: "", tracks: [], artists: [], albums: [], lyric_hits: [], mixes: [], loading: false, error: null };
    if (kind === "settings") { this.pendingSettingsCode = text; this.openSettings("transfer"); }
    else if (kind === "eq") { this.pendingEqCode = text; this.openSettings("audio"); }
    else await this.importText(text);
  }
  /** The backend came up (or came back): what failed meanwhile loads again. */
  private onBackendReady() {
    this.loadHome();
    if (this.account) {
      this.ensureOwnProfile();
      admin.refresh(this.account.handle);
    }
    if (this.player.current) {
      this.loadLyrics();
      this.preloadTrackArtists(this.player.current);
    }
    this.scheduleUpcomingArtistPreload();
    if (this.view === "search" && (this.search.error || this.search.errors.length) && this.search.query.trim()) this.runSearch(this.search.query);
    for (const [k, a] of Object.entries(this.artists)) if (a.loading) delete this.artists[k];
    if (this.view === "artist" && this.openArtist) this.openArtistPage(this.openArtist);
  }
  searchMore() {
    if (!this.search.more || this.search.loading) return;
    backend().call<SearchResults>("search_more", { query: this.search.query }).then((r) => { if (r && this.view === "search" && r.query === this.search.query) this.search = r; });
  }
  searchFor(text: string) { this.searchQuery = text; this.runSearch(text); }
  removeSearchHistory(i: number) { this.library.search_history.splice(i, 1); return backend().call("search_history_remove", { index: i }); }
  pickSearch(item: { kind: "song"; track: Track } | { kind: "artist"; name: string; track?: Track | null }) {
    return backend().call("search_history_add", { item });
  }
  private pendingSearchPick: {
    query: string;
    track: Track;
    key: string;
    listenedMs: number;
    lastTickAt: number | null;
    sent: boolean;
  } | null = null;
  /** Remember that `track` was clicked from the current search so we can send
   *  anonymous satisfied-listen (or early-skip) feedback once we know if the
   *  user actually listened to it. */
  noteSearchPick(track: Track, query = this.search.query) {
    const q = query.trim();
    if (q.length < 2 || track.id.startsWith("local:")) return;
    // If another search pick was active and got skipped quickly, report it first.
    if (this.pendingSearchPick && !this.pendingSearchPick.sent && this.pendingSearchPick.key !== trackKey(track)) {
      const prev = this.pendingSearchPick;
      if (prev.listenedMs < 12_000) {
        this.sendSearchPick(prev, true);
      }
    }
    this.pendingSearchPick = {
      query: q,
      track,
      key: trackKey(track),
      listenedMs: 0,
      lastTickAt: null,
      sent: false,
    };
  }
  private sendSearchPick(p: NonNullable<typeof this.pendingSearchPick>, skipped: boolean) {
    if (p.sent) return;
    p.sent = true;
    void backend()
      .call("search_pick_feedback", {
        query: p.query,
        track: p.track,
        listened_ms: Math.round(p.listenedMs),
        duration_ms: p.track.duration_ms ?? null,
        skipped,
      })
      .catch(() => {});
  }
  private tickSearchPick(p: PlayerState) {
    const cur = this.pendingSearchPick;
    if (!cur || cur.sent) return;
    const playingKey = p.current ? trackKey(p.current) : null;
    const now = performance.now();
    if (playingKey && playingKey !== cur.key) {
      // User switched to a different track: report early skip if < 12 s listened.
      if (cur.listenedMs < 12_000) this.sendSearchPick(cur, true);
      this.pendingSearchPick = null;
      return;
    }
    if (playingKey === cur.key && p.status === "playing") {
      if (cur.lastTickAt !== null) {
        const dt = Math.min(Math.max(0, now - cur.lastTickAt), 2_000);
        cur.listenedMs += dt;
      }
      cur.lastTickAt = now;
      const dur = (p.duration ? p.duration * 1000 : 0) || cur.track.duration_ms || 0;
      if (cur.listenedMs >= 25_000 || (dur >= 10_000 && cur.listenedMs >= dur * 0.3)) {
        this.sendSearchPick(cur, false);
      }
    } else {
      cur.lastTickAt = null;
    }
  }
  /** A glyph.my/p/<id> link opened in the web player (the share page sends
   *  people here): the songs open as a list to play, save or open in the
   *  app; an artist link opens the artist. */
  async openShared(id: string) {
    let r: { share_kind?: string; name?: string; code?: string; link?: string; author?: string | null; tracks?: Track[] } | null = null;
    try { r = await backend().call("share_open", { id }); } catch { r = null; }
    if (!r?.code) { this.toastProblem(t("share.gone")); return; }
    if (r.share_kind === "artist" && r.name) { this.openArtistPage(r.name); return; }
    this.openListView({ kind: "album", title: r.name ?? "", artist: "", tracks: r.tracks ?? [] });
    this.sharedPreview = { code: r.code, link: r.link ?? "", author: r.author ?? null, id, name: r.name ?? "", prompt: true };
  }
  /** Links or codes pasted / shared to Glyph. Several service links open
   *  the "move from another app" screen (Rust answers `{ kind: "migrate" }`). */
  async importText(text: string, ask = false) {
    // A playlist invite link: ask whether to join (with playlist preview behind).
    const invite = text.trim().match(/^(?:glyph:\/\/invite\/|https?:\/\/[^/\s]+\/i\/)([A-Za-z0-9_-]{6,64})\/?(?:[?#].*)?$/);
    if (invite) { void import("./collab.svelte").then((c) => c.openAccept(invite[1])); return; }
    // A Jam invite link or code: open the Jam panel and ask whether to join.
    const jamLink = text.trim().match(/^(?:glyph:\/\/jam\/|glyph:jam:|https?:\/\/[^/\s]+\/jam\/)([A-Za-z0-9- ]{6,12})\/?(?:[?#].*)?$/i);
    if (jamLink) { void import("./jam.svelte").then((j) => j.openAccept(jamLink[1])); return; }
    const r = await backend().call<{ kind?: string; text?: string; id?: string; name?: string; code?: string; link?: string; author?: string | null; tracks?: Track[] } | undefined | void>("import_text", { text, ask });
    if (!r || typeof r !== "object") return;
    if (r.kind === "pick" && r.tracks?.length) { this.ctx = null; this.pickSongs = { tracks: r.tracks }; return; }
    if (r.kind === "settings") { this.pendingSettingsCode = r.text ?? text; this.openSettings("transfer"); return; }
    if (r.kind === "migrate") {
      await openPasted(r.text ?? text);
    } else if (r.kind === "playlist" && r.id) this.openListView({ kind: "playlist", id: r.id });
    else if (r.kind === "artist" && r.name) this.openArtistPage(r.name);
    else if (r.kind === "share_preview" && r.code) {
      // A shared playlist: shown in the background, dialog asks to add to library.
      this.openListView({ kind: "album", title: r.name ?? "", artist: "", tracks: r.tracks ?? [] });
      this.sharedPreview = { code: r.code, link: r.link ?? "", author: r.author ?? null, name: r.name ?? "", prompt: true };
    }
  }

  // ---- home, lyrics ----
  loadHome(): Promise<void> {
    // Last Home first (no empty skeleton page on every start), fresh feeds replace it.
    if (!this.home.recs.length && !this.home.trending.length) {
      const c = homeCacheLoad();
      if (c) this.home = { ...c, loading: true };
    }
    return backend().call<HomeFeeds>("home").then((h) => {
      if (!h) return;
      const empty = !h.recs.length && !h.trending.length && !h.new_releases.length && !(h.community_liked?.length) && !(h.community_played?.length);
      // A failed refresh (offline, server busy) keeps the cached feeds.
      if (empty && (this.home.recs.length || this.home.trending.length || this.home.community_liked?.length || this.home.community_played?.length)) { this.home = { ...this.home, loading: false }; return; }
      syncTrackRatings(h.recs);
      syncTrackRatings(h.trending);
      if (h.community_liked?.length) syncTrackRatings(h.community_liked);
      if (h.community_played?.length) syncTrackRatings(h.community_played);
      this.home = h;
      if (!empty) homeCacheSave($state.snapshot(h) as HomeFeeds);
    }).catch(() => { this.home = { ...this.home, loading: false }; });
  }
  /** Code pasted into the search field, waiting for its settings page. */
  pendingSettingsCode = $state<string | null>(null);
  pendingEqCode = $state<string | null>(null);
  /** Pictures of artists whose page was not opened (tiles), and verified badges. */
  artistPhotos = $state<Record<string, string | null>>(loadArtistPhotos());
  artistPhotosLow = $state<Record<string, string | null>>({});
  artistPhotosMedium = $state<Record<string, string | null>>({});
  private artistPhotoSettled = $state<Record<string, boolean>>({});
  private artistPreloading = $state<Record<string, boolean>>({});
  private artistPreloadDone = $state<Record<string, boolean>>({});
  private artistPreloadInFlight = new Map<string, Promise<ArtistPage | null>>();
  private artistPreloadRetryAt = new Map<string, number>();
  private upcomingArtistTimer: ReturnType<typeof setTimeout> | null = null;
  private upcomingArtistGen = 0;
  private photoAsked = new Map<string, number>();
  private failedPhotoUrls = new Set<string>();
  private photoRetries = new Map<string, number>();
  private warmedImages = new Set<string>();
  private warmingImages = new Set<string>();
  verified = $state<Record<string, boolean>>(loadArtistVerified());
  private verifiedAsked = new Set<string>(Object.keys(loadArtistVerified()));
  private verifiedRetryAt = new Map<string, number>();
  private verifiedPending = new Map<string, string>();
  private verifiedTimer: ReturnType<typeof setTimeout> | null = null;

  /** Pre-decodes an artist banner or portrait so opening Now Playing or Artist shows it immediately. */
  warmImage(url: string | null | undefined) {
    if (!url || typeof Image === "undefined") return;
    if (this.failedPhotoUrls.has(url) || this.warmedImages.has(url) || this.warmingImages.has(url)) return;
    this.warmingImages.add(url);
    const im = new Image();
    im.decoding = "async";
    const done = (ok: boolean) => {
      this.warmingImages.delete(url);
      if (ok) this.markImageWarm(url);
    };
    im.onload = () => {
      if (typeof im.decode === "function") im.decode().then(() => done(true), () => done(true));
      else done(true);
    };
    im.onerror = () => done(false);
    im.src = url;
  }

  markImageWarm(url: string | null | undefined) {
    if (!url || this.failedPhotoUrls.has(url)) return;
    this.warmedImages.delete(url);
    this.warmedImages.add(url);
    while (this.warmedImages.size > 500) {
      const oldest = this.warmedImages.keys().next().value;
      if (oldest === undefined) break;
      this.warmedImages.delete(oldest);
    }
  }

  isImageWarm(url: string | null | undefined): boolean {
    return !!url && this.warmedImages.has(url) && !this.failedPhotoUrls.has(url);
  }

  /** An open hover card holds its artist: it is never dropped from the cache meanwhile. */
  holdArtist(key: string) {
    if (key) this.heldArtists.set(key, (this.heldArtists.get(key) ?? 0) + 1);
  }
  releaseArtist(key: string) {
    const n = (this.heldArtists.get(key) ?? 0) - 1;
    if (n > 0) this.heldArtists.set(key, n);
    else this.heldArtists.delete(key);
  }

  isArtistPreloading(name: string): boolean {
    const k = primaryArtist(name).trim().toLowerCase();
    return !!k && !!this.artistPreloading[k];
  }

  hasArtistPreloadDone(name: string): boolean {
    const k = primaryArtist(name).trim().toLowerCase();
    return !!k && !!this.artistPreloadDone[k];
  }

  /**
   * Quietly preloads an artist's banner, portrait, and fan count in the
   * background without pushing the artist into the sidebar's recent list.
   */
  preloadArtist(name: string): Promise<ArtistPage | null> {
    if (inSideWindow() || this.backendState.kind !== "ready" || this.config.storage.data_saver) return Promise.resolve(null);
    const who = primaryArtist(name).trim();
    const k = who.toLowerCase();
    if (!k) return Promise.resolve(null);
    const existing = this.artists[k];
    if (existing && !existing.loading && !existing.info_loading) {
      if (existing.info?.banner) this.warmImage(existing.info.banner);
      if (existing.info?.photo) this.warmImage(existing.info.photo);
      this.artistPreloadDone[k] = true;
      return Promise.resolve(existing);
    }
    const inflight = this.artistPreloadInFlight.get(k);
    if (inflight) return inflight;
    const retryAt = this.artistPreloadRetryAt.get(k);
    if (this.artistPreloadDone[k] && (retryAt === undefined || performance.now() < retryAt)) {
      return Promise.resolve(existing ?? null);
    }
    this.artistPreloading[k] = true;
    const p = backend().call<ArtistPage>("artist", { name: who, quiet: true }).then((a) => {
      if (a) this.cacheArtist(a, k);
      this.artistPreloadDone[k] = true;
      this.artistPreloadRetryAt.delete(k);
      return a ?? null;
    }).catch(() => {
      this.artistPreloadDone[k] = true;
      this.artistPreloadRetryAt.set(k, performance.now() + 30_000);
      return null;
    }).finally(() => {
      delete this.artistPreloading[k];
      this.artistPreloadInFlight.delete(k);
    });
    this.artistPreloadInFlight.set(k, p);
    return p;
  }

  /** Preloads the song's main artist (banner, pfp, fans) and featured artists' pfps. */
  preloadTrackArtists(track: Track | null | undefined): Promise<ArtistPage | null> {
    if (!track || inSideWindow() || this.backendState.kind !== "ready") return Promise.resolve(null);
    const people = trackPeople(track);
    const main = people[0]?.name ?? primaryArtist(track.artist);
    for (const feat of people.slice(1)) {
      const p = this.artistPhoto(feat.name);
      if (p) this.warmImage(p);
    }
    return main ? this.preloadArtist(main) : Promise.resolve(null);
  }

  /**
   * Debounces and sequentially preloads the artists of the next three tracks
   * in the queue so skipping or auto-advancing already has banner, pfp, and
   * fan count ready in memory.
   */
  private scheduleUpcomingArtistPreload() {
    if (this.upcomingArtistTimer) {
      clearTimeout(this.upcomingArtistTimer);
      this.upcomingArtistTimer = null;
    }
    const gen = ++this.upcomingArtistGen;
    if (inSideWindow() || this.backendState.kind !== "ready") return;
    this.upcomingArtistTimer = setTimeout(() => {
      this.upcomingArtistTimer = null;
      if (gen !== this.upcomingArtistGen || inSideWindow() || this.backendState.kind !== "ready") return;
      const upcoming = upcomingQueueTracks(this.queue, this.player.repeat, 3);
      if (!upcoming.length) return;
      void (async () => {
        const seenMain = new Set<string>();
        const curMain = this.player.current ? primaryArtist(this.player.current.artist).trim().toLowerCase() : "";
        if (curMain) seenMain.add(curMain);
        for (const tr of upcoming) {
          if (gen !== this.upcomingArtistGen || this.backendState.kind !== "ready") return;
          const people = trackPeople(tr);
          const main = people[0]?.name ?? primaryArtist(tr.artist);
          const k = primaryArtist(main).trim().toLowerCase();
          for (const feat of people.slice(1)) {
            const p = this.artistPhoto(feat.name);
            if (p) this.warmImage(p);
          }
          if (k && !seenMain.has(k)) {
            seenMain.add(k);
            await this.preloadArtist(main);
          }
        }
      })();
    }, 600);
  }

  /** A cached artist photo failed to load (file gone or broken URL): forget it and retry once. */
  dropArtistPhoto(name: string, failedUrl?: string | null) {
    const k = primaryArtist(name).toLowerCase();
    if (!k) return;
    if (failedUrl) {
      this.failedPhotoUrls.add(failedUrl);
      this.warmedImages.delete(failedUrl);
    }
    const pg = this.artists[k];
    if (pg?.info) {
      const dropHigh = pg.info.photo && (!failedUrl || pg.info.photo === failedUrl);
      const dropMed = pg.info.photo_medium && (!failedUrl || pg.info.photo_medium === failedUrl);
      const dropLow = pg.info.photo_low && (!failedUrl || pg.info.photo_low === failedUrl);
      if (dropHigh || dropMed || dropLow) {
        this.artists[k] = {
          ...pg,
          info: {
            ...pg.info,
            ...(dropHigh ? { photo: null } : {}),
            ...(dropMed ? { photo_medium: null } : {}),
            ...(dropLow ? { photo_low: null } : {}),
          },
        };
      }
    }
    let changed = false;
    if (this.artistPhotos[k]) {
      this.failedPhotoUrls.add(this.artistPhotos[k]!);
      delete this.artistPhotos[k];
      changed = true;
    }
    if (this.artistPhotosMedium[k]) {
      this.failedPhotoUrls.add(this.artistPhotosMedium[k]!);
      delete this.artistPhotosMedium[k];
    }
    if (this.artistPhotosLow[k]) {
      this.failedPhotoUrls.add(this.artistPhotosLow[k]!);
      delete this.artistPhotosLow[k];
    }
    if (changed) saveArtistPhotos($state.snapshot(this.artistPhotos) as Record<string, string | null>);
    const tries = this.photoRetries.get(k) ?? 0;
    if (tries < 1) {
      this.photoRetries.set(k, tries + 1);
      delete this.artistPhotoSettled[k];
      this.photoAsked.delete(k);
    } else {
      this.artistPhotoSettled[k] = true;
    }
  }
  artistPhotoLoading(name: string): boolean {
    const k = primaryArtist(name).toLowerCase();
    if (!k) return false;
    const ds = Boolean(this.config.storage?.data_saver);
    const pageLow = this.artists[k]?.info?.photo_low;
    const pageHigh = this.artists[k]?.info?.photo;
    if (pageLow && !this.failedPhotoUrls.has(pageLow)) return false;
    if (!ds && pageHigh && !this.failedPhotoUrls.has(pageHigh)) return false;
    const cachedLow = this.artistPhotosLow[k];
    if (cachedLow && !this.failedPhotoUrls.has(cachedLow)) return false;
    const cachedPhoto = this.artistPhotos[k];
    if (cachedPhoto && !this.failedPhotoUrls.has(cachedPhoto)) return false;
    const pg = this.artists[k];
    if (pg?.info_loading || this.artistPreloading[k]) return true;
    if (this.artistPhotoSettled[k]) return false;
    if (pg && !pg.loading && !pg.info_loading) return false;
    return this.backendState.kind === "ready" || this.backendState.kind === "connecting";
  }

  /**
   * Returns 3-tier (low / medium / high) portrait URLs for an artist.
   * Under Data Saver, `medium` and `high` are always `null` so only low-res images are fetched.
   */
  artistPhotoPair(name: string): ImagePair {
    const k = primaryArtist(name).toLowerCase();
    if (!k) return { low: null, medium: null, high: null };
    const ds = Boolean(this.config.storage?.data_saver);
    const ok = (u: string | null | undefined) => (u && !this.failedPhotoUrls.has(u) ? u : null);
    const pgInfo = this.artists[k]?.info;
    const knownHigh = ok(pgInfo?.photo) ?? ok(this.artistPhotos[k]);
    const knownMedium = !ds
      ? (ok(pgInfo?.photo_medium)
        ?? ok(this.artistPhotosMedium[k])
        ?? (knownHigh && /^https?:\/\//i.test(knownHigh) ? ok(mediumQualityUrl(knownHigh)) : null))
      : null;
    const knownLow = ok(pgInfo?.photo_low)
      ?? ok(this.artistPhotosLow[k])
      ?? (knownHigh && /^https?:\/\//i.test(knownHigh) ? ok(lowQualityUrl(knownHigh)) : null);

    const needFetch = ds ? !knownLow : (!knownHigh);
    const at = this.photoAsked.get(k);
    if (needFetch && this.backendState.kind === "ready" && (at === undefined || performance.now() - at > 30_000)) {
      const protect = this.protectedArtistKeys();
      pruneTrackedKeys(this.photoAsked, this.artistPhotos, 299, [this.artistPhotosLow, this.artistPhotosMedium, this.artistPhotoSettled], protect);
      this.photoAsked.set(k, performance.now());
      const reqName = primaryArtist(name).trim() || k;
      backend().call<{ low?: string | null; medium?: string | null; high?: string | null } | undefined>("artist_photo_pair", { name: reqName }).then(async (pair) => {
        let low = pair?.low ?? null;
        let medium = pair?.medium ?? null;
        let high = pair?.high ?? null;
        if (pair === undefined) {
          const single = await backend().call<string | null>("artist_photo", { name: reqName }).catch(() => null);
          if (single) {
            low = /^https?:\/\//i.test(single) ? lowQualityUrl(single) : single;
            medium = ds ? null : (/^https?:\/\//i.test(single) ? mediumQualityUrl(single) : single);
            high = ds ? null : (/^https?:\/\//i.test(single) ? highQualityUrl(single) : single);
          }
        }
        if (low && !this.failedPhotoUrls.has(low)) {
          this.artistPhotosLow[k] = low;
        }
        if (!ds && medium && !this.failedPhotoUrls.has(medium)) {
          this.artistPhotosMedium[k] = medium;
        }
        if (!ds && high && !this.failedPhotoUrls.has(high)) {
          this.artistPhotos[k] = high;
          this.warmImage(high);
          saveArtistPhotos($state.snapshot(this.artistPhotos) as Record<string, string | null>);
        }
        this.artistPhotoSettled[k] = true;
      }).catch(() => {
        this.artistPhotoSettled[k] = true;
      });
    }
    if (ds) {
      return { low: knownLow, medium: null, high: null };
    }
    return { low: knownLow ?? knownMedium ?? knownHigh, medium: knownMedium ?? knownHigh, high: knownHigh };
  }

  artistPhoto(name: string): string | null {
    const pair = this.artistPhotoPair(name);
    return this.config.storage?.data_saver ? pair.low : (pair.high ?? pair.low);
  }
  /** Is the artist verified? Coalesced into batch `/v1/artists/meta` calls; transient failures retry after a cooldown. */
  isVerifiedArtist(name: string): boolean {
    const who = primaryArtist(name).trim();
    const k = who.toLowerCase();
    if (!k) return false;
    const page = this.artists[k]?.info;
    if (page && typeof page.verified === "boolean") return page.verified;
    if (k in this.verified) return this.verified[k];
    if (this.backendState.kind === "ready" && !this.verifiedAsked.has(k)) {
      const retryAt = this.verifiedRetryAt.get(k);
      if (retryAt !== undefined && performance.now() < retryAt) return false;
      pruneTrackedKeys(this.verifiedAsked, this.verified, 299);
      this.verifiedAsked.add(k);
      this.verifiedPending.set(k, who);
      if (!this.verifiedTimer) {
        this.verifiedTimer = setTimeout(() => {
          this.verifiedTimer = null;
          void this.flushVerifiedBatch();
        }, 40);
      }
    }
    return false;
  }

  private async flushVerifiedBatch() {
    if (!this.verifiedPending.size) return;
    const entries = [...this.verifiedPending.entries()];
    this.verifiedPending.clear();
    const retryAfter = performance.now() + 60_000;
    for (let i = 0; i < entries.length; i += 25) {
      const slice = entries.slice(i, i + 25);
      const names = slice.map(([, original]) => original);
      const batchKeys = new Set(slice.map(([k]) => k));
      try {
        const items = await backend().call<ArtistMetaItem[]>("artists_meta", { names });
        const answered = new Set<string>();
        let verifiedChanged = false;
        let photosChanged = false;
        for (const item of items ?? []) {
          const ik = primaryArtist(item.name).toLowerCase();
          if (!ik) continue;
          if (typeof item.verified === "boolean") {
            if (this.verified[ik] !== item.verified) verifiedChanged = true;
            this.verified[ik] = item.verified;
            this.verifiedRetryAt.delete(ik);
            answered.add(ik);
          }
          const ds = Boolean(this.config.storage?.data_saver);
          const low = item.photo_low ?? (item.photo ? lowQualityUrl(item.photo) : null);
          const med = !ds ? (item.photo_medium ?? (item.photo ? mediumQualityUrl(item.photo) : null)) : null;
          if (low && !this.artistPhotosLow[ik] && !this.failedPhotoUrls.has(low)) {
            this.artistPhotosLow[ik] = low;
            this.artistPhotoSettled[ik] = true;
          }
          if (med && !this.artistPhotosMedium[ik] && !this.failedPhotoUrls.has(med)) {
            this.artistPhotosMedium[ik] = med;
            this.artistPhotoSettled[ik] = true;
          }
          if (!ds && item.photo && !this.artistPhotos[ik] && !this.artists[ik]?.info?.photo && !this.failedPhotoUrls.has(item.photo)) {
            this.artistPhotos[ik] = highQualityUrl(item.photo);
            this.artistPhotoSettled[ik] = true;
            photosChanged = true;
          }
        }
        if (verifiedChanged) saveArtistVerified($state.snapshot(this.verified) as Record<string, boolean>);
        if (photosChanged) saveArtistPhotos($state.snapshot(this.artistPhotos) as Record<string, string | null>);
        // Any artist whose verification was deferred (`null`) can retry after cooldown.
        for (const k of batchKeys) {
          if (!answered.has(k)) {
            this.verifiedAsked.delete(k);
            this.verifiedRetryAt.set(k, retryAfter);
          }
        }
      } catch {
        // Fallback for older backends without `artists_meta`: per-name `artist_verified`.
        for (const [k, original] of slice) {
          backend().call<boolean>("artist_verified", { name: original }).then((v) => {
            if (typeof v === "boolean") {
              this.verified[k] = v;
              saveArtistVerified($state.snapshot(this.verified) as Record<string, boolean>);
            }
          }).catch(() => {
            this.verifiedAsked.delete(k);
            this.verifiedRetryAt.set(k, retryAfter);
          });
        }
      }
    }
  }
  loadLyrics() {
    const cur = this.player.current;
    if (!cur) return;
    const key = trackKey(cur);
    this.lyrics = { key, lyrics: null, loading: true };
    syncKey();
    backend().call<Lyrics | null>("lyrics", { track: cur }).then(async (l) => {
      const plugins = (await backend().call<Lyrics[] | undefined>("plugin_lyrics", { key })) ?? [];
      if (this.lyrics.key !== key) return;
      if (!l) {
        l = plugins.find((p) => p.word_synced) ?? plugins[0] ?? null;
      } else if (!l.word_synced && l.source !== "Custom" && l.source !== "AI") {
        const wordPlugin = plugins.find((p) => p.word_synced);
        if (wordPlugin) l = wordPlugin;
      }
      this.lyrics = { key, lyrics: l ?? null, loading: false };
      void loadAlternatives();
    }).catch(() => {
      if (this.lyrics.key === key) {
        this.lyrics = { key, lyrics: null, loading: false };
        void loadAlternatives();
      }
    });
  }

  /** Preloads the signed-in user's own avatar so topbar and account overview show it right away. */
  async ensureOwnProfile(force = false) {
    const handle = this.account?.handle;
    if (!handle || this.ownProfileLoading) return;
    if (!force && this.ownProfileHandle === handle) return;
    this.ownProfileLoading = true;
    try {
      const s = await backend().call<{ avatar_url?: string | null }>("profile_settings");
      if (this.account?.handle === handle) {
        this.ownAvatarUrl = s?.avatar_url ?? null;
        this.ownProfileHandle = handle;
      }
    } catch { /* retry next time if offline or backend not ready */ }
    this.ownProfileLoading = false;
  }

  // ---- settings ----
  /**
   * First start: checks the device before the background starts and picks
   * who draws it (graphics card or processor) and whether performance mode
   * helps (glow.ts recommendVisuals). A graphics card that fails the check
   * is locked right away. The onboarding's speed page shows the pick and
   * lets the user change it.
   */
  private tuneVisuals() {
    try {
      const pick = recommendVisuals();
      const broken = gpuProbe().broken;
      const render = pick.render === "cpu" ? "cpu" : "";
      const v = this.config.visuals;
      if ((v.render_mode ?? "") === render && !!v.performance_mode === pick.perf && !!v.gpu_blocked === broken) return;
      void this.setConfig((c) => {
        c.visuals.render_mode = render;
        c.visuals.performance_mode = pick.perf;
        c.visuals.gpu_blocked = broken;
      });
    } catch (e) {
      console.warn("[visuals] device check failed, keeping the defaults:", e);
    }
  }

  setConfig(patch: (c: Config) => void): Promise<void> {
    const wasDataSaver = Boolean(this.config.storage?.data_saver);
    patch(this.config);
    const nextDataSaver = Boolean(this.config.storage?.data_saver);
    if (this.config.language) setLang(this.config.language);
    if (wasDataSaver !== nextDataSaver) {
      this.photoAsked.clear();
      this.artistFreshAt.clear();
      this.artistPreloadDone = {};
      for (const k of Object.keys(this.artists)) {
        if (k !== this.openArtist?.toLowerCase()) delete this.artists[k];
      }
      this.artistLru = this.artistLru.filter((k) => k === this.openArtist?.toLowerCase());
    }
    this.configDirty = true;
    if (!this.configFlushing) {
      this.configFlushing = (async () => {
        // Coalesce back-to-back patches in the same tick and serialize writes so
        // an older set_config call can never overwrite a newer one out of order.
        await Promise.resolve();
        try {
          while (this.configDirty) {
            this.configDirty = false;
            await backend().call("set_config", { config: $state.snapshot(this.config) });
          }
          if (wasDataSaver !== nextDataSaver && this.openArtist) {
            const open = this.openArtist;
            void backend().call<ArtistPage>("artist", { name: open, quiet: true }).then((a) => {
              if (a) this.cacheArtist(a, open.toLowerCase());
            }).catch(() => {});
          }
        } finally {
          this.configDirty = false;
          this.configFlushing = null;
        }
      })();
    }
    return this.configFlushing;
  }

  // ---- menus, toasts ----
  openCtx(m: CtxMenu) { this.controlMenu = null; audioFx.closeMenu(); this.ctx = m; }
  closeMenus() { this.ctx = null; this.controlMenu = null; audioFx.closeMenu(); }
  openWrongSong(track: Track) { this.closeMenus(); this.wrongSong = track; }
  openFeatureGuide(tab = 0) { this.closeMenus(); this.settingsOpen = false; this.featureGuideTab = tab; this.featureGuide = true; }
  /** Phones show almost no toasts: only problems and the ones with a
   *  button (undo, add...). Everything else is visible on screen anyway. */
  get quietToasts() { return this.platform === "android" || this.platform === "ios" || (this.platform === "web" && this.compact); }
  toast(msg: string, kind: Toast["kind"] = "ok", undo?: Toast["undo"], problem = false, explicitCode?: string) {
    const resolvedCode = normalizeErrorCode(explicitCode) ?? extractErrorCode(msg) ?? undefined;
    const cut = msg.indexOf(" · ");
    const rawTitle = cut > 0 ? msg.slice(0, cut) : msg;
    const rawSub = cut > 0 ? msg.slice(cut + 3) : undefined;
    const title = resolvedCode ? stripErrorCode(rawTitle) : rawTitle;
    const sub = rawSub ? (resolvedCode ? stripErrorCode(rawSub) : rawSub) : undefined;
    if (resolvedCode) {
      recentErrors.record(resolvedCode, sub ? `${title} · ${sub}` : title);
      if (STATUS_CHECK_CODES.has(resolvedCode)) checkStatusSoon();
    }
    if (this.quietToasts && !undo && !problem) return;
    const id = ++this.toastSeq;
    const life = undo || resolvedCode ? 6000 : 3500;
    // The same message again: bring the old toast to the front instead of stacking copies.
    const old = this.toasts.find((x) => !x.gone && x.title === title && x.sub === sub && x.code === resolvedCode);
    if (old) {
      old.at = performance.now();
      old.life = life;
      if (undo) old.undo = undo;
      this.toasts = [old, ...this.toasts.filter((x) => x !== old)];
      clearTimeout(this.toastTimers.get(old.id));
      this.toastTimers.delete(old.id);
      if (!this.toastsPaused) this.toastTimers.set(old.id, setTimeout(() => this.dismissToast(old.id), life));
      return;
    }
    this.toasts = [{ id, title, sub, code: resolvedCode, kind, at: performance.now(), life, undo }, ...this.toasts].slice(0, 6);
    if (!this.toastsPaused) this.toastTimers.set(id, setTimeout(() => this.dismissToast(id), life));
  }
  toastInfo(msg: string, code?: string) { this.toast(msg, "info", undefined, false, code); }
  /** Something went wrong: shown on phones too. */
  toastProblem(msg: string, code?: string) { this.toast(msg, "info", undefined, true, code); }
  /** "Copied": a toast on the computer; Android already shows its own copy
   *  note, so phones get no second one. */
  copied(msg: string) { if (this.platform !== "android") this.toast(msg); }
  pauseToasts(paused: boolean) {
    if (this.toastsPaused === paused) return;
    this.toastsPaused = paused;
    const now = performance.now();
    for (const x of this.toasts) {
      if (x.gone) continue;
      if (paused) {
        x.life = Math.max(800, x.life - (now - x.at));
        clearTimeout(this.toastTimers.get(x.id));
        this.toastTimers.delete(x.id);
      } else {
        x.at = now;
        clearTimeout(this.toastTimers.get(x.id));
        this.toastTimers.set(x.id, setTimeout(() => this.dismissToast(x.id), x.life));
      }
    }
  }
  dismissToast(id: number) {
    const tmr = this.toastTimers.get(id);
    if (tmr !== undefined) { clearTimeout(tmr); this.toastTimers.delete(id); }
    const x = this.toasts.find((x) => x.id === id);
    if (!x || x.gone) return;
    x.gone = performance.now();
    setTimeout(() => (this.toasts = this.toasts.filter((y) => y.id !== id)), 180);
  }
  ask(c: NonNullable<App["confirm"]>) { this.confirm = c; }

  recentPlayed(): RecentItem[] { return this.library.recent; }

  setLeftSidebarW(w: number, commit = false) {
    let next = Math.round(Math.max(64, Math.min(280, w)));
    if (commit && next < 92) next = 64;
    this.leftSidebarW = next;
    if (commit) saveWidth("glyph.sidebar.left", next);
  }
  setRightSidebarW(w: number, commit = false) {
    const next = Math.round(Math.max(260, Math.min(580, w)));
    this.rightSidebarW = next;
    if (commit) saveWidth("glyph.sidebar.right", next);
  }
}

export const app = new App();

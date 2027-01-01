// App state for the UI (the Svelte side of src/app.rs `Glyph`). Data that
// lives in the Rust core (config, library, queue, player) is mirrored from
// backend events; everything else (which page, open menus, dialogs) is UI
// state kept here.
import { setServiceDomain } from "./service";
import { mixLabel } from "./brand/mix-cover";
import { fmtTime, uniqBy } from "./fmt";
import { admin } from "./admin/admin.svelte";
import type { ChartCard } from "./pages/share/chart-card";
import { statsState } from "./pages/stats/stats.svelte";
import { altIndex, loadAlternatives, lyr, syncKey } from "./pages/nowplaying/lyrics-state.svelte";
import { importedSource, trackImports, updateSaves } from "./playlist-saves.svelte";
import { backend, connect, type Backend } from "./api/backend";
import type {
  Account, ArtistPage, BackendState, Config, DailyMix, DeezerPlaylist, Device, HomeFeeds, Library, ListKey, Lyrics, PlayerState, Playlist,
  QueueState, RecentItem, ReleaseKind, RepeatMode, SearchResults, Snapshot, Track, UpdateInfo,
} from "./api/types";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { artistLine, resumeTrackArtists } from "./state/track-artists.svelte";
import { listId, primaryArtist, rating, sameList, sameTrack, trackKey } from "./api/types";
import { setLang, t, tf } from "./i18n.svelte";
import { restartApp } from "./restart.svelte";
import { applyUnavailableDelta, hydrateUnavailable } from "./unavailable.svelte";
import { isElsewhere } from "./local-here.svelte";
import { initPluginEvents } from "./settings/plugin-events.svelte";
import { openPasted } from "./settings/migrate-state.svelte";
import { animateUi, trimReveals } from "./ui.svelte";
import { considerSetup, setup } from "./settings/account-setup.svelte";
import type { ProfileSettingsData } from "./settings/types";
import { inMiniWindow, inSideWindow } from "./window";
import { applyTheme } from "./theme";
import { gpuProbe, recommendVisuals } from "./glow";
import {
  albumCacheGet, albumCachePut, fetchInitialSnapshot, homeCacheLoad, homeCacheSave,
  loadWidth, sameTrackKeys, saveWidth, syncLibraryRatings, syncTrackRatings,
} from "./state/cache";
import { ArtistState } from "./state/artists.svelte";
import { emptyLibrary, emptyPlayer, normalizeConfig, readFlag, resolveNpBg } from "./state/defaults";
import { moveIn, queueSig, sameTrackData } from "./state/playback";
import { SearchController } from "./state/search";
import { pickRangeKeys, selectedTracksOf, toggleAllKeys, togglePickedKey } from "./state/pick";
import { pulseSkinAction, setSkinPlaying } from "./skin";
import { cleanFolderName, deleteFolder as dropFolder, folderOf, renameFolder as setFolderName, setPlaylistFolder } from "./folders";
import { extractErrorCode, inferErrorCodeFromKey, lookupError, normalizeErrorCode, stripErrorCode } from "./errors";
import { recentErrors } from "./recent-errors.svelte";
import { checkStatusSoon } from "./glyph-status.svelte";
import { audioFx } from "./audio-fx.svelte";

import type { View, SettingsPage, SearchFilter, ControlMenu, Route, Section, VideoPlaybackProxy, CtxMenu, Toast, NameDialog, ShareTarget, NpBgMode, SideItem, PickSongs } from "./state/types";

export type * from "./state/types";
export { resolveNpBg };

/** Error codes that suggest a Glyph service or upstream may be offline. */
const STATUS_CHECK_CODES = new Set([
  "GX-NET-002", "GX-NET-003", "GX-NET-004", "GX-NET-005",
  "GX-NET-007", "GX-NET-008", "GX-NET-010", "GX-WEB-002",
]);
const STATUS_CHECK_TOAST_KEY = /offline|server_out|server_song_down|unreachable|web_server_failed|stream_error|player_error|search_error|radio_error/;

/** Backend toast keys that tell about a problem: phones show these too. */
const PROBLEM_KEY = /fail|error|not_allowed|unsupported|offline|gone|blocked|no_source|empty|taken_over|knock|invalid|denied|unreachable|full|limit|server_song_down/;

const HISTORY_CAP = 20;
const TAB_ROOTS = new Set<string>(["home", "search", "library"]);
const isArtistView = (v: View) => v === "artist" || v === "releases" || v === "similar";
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
  /** Songs saved since the last downloads list came. During a batch that list comes only every few seconds. */
  private readonly savedKeys = new SvelteSet<string>();
  private dislikedKeys = $derived(new Set(this.library.disliked_tracks ?? []));
  queue = $state<QueueState>({ items: [], index: null, user: 0 });
  embedUrl = $state("");
  embedVisible = $state(false);
  player = $state<PlayerState>(emptyPlayer());
  // Search results and open lists can outlive their original library snapshot.
  private readonly playedDurations = new SvelteMap<string, number>();

  songDurationMs(track: Track) {
    if (track.duration_ms && track.duration_ms >= 1000) return track.duration_ms;
    return this.playedDurations.get(track.source + ":" + track.id);
  }
  backendState = $state<BackendState>({ kind: "connecting" });
  coverGeneration = $state(0);
  account = $state<Account | null>(null);
  update = $state<UpdateInfo | null>(null);
  /** Bytes done and total while an update downloads, also in the background. */
  updateProgress = $state<[number, number] | null>(null);
  /** What the update button shows. Android installs through the system, so it never needs "restart". */
  readonly updatePhase = $derived.by((): "available" | "downloading" | "restart" | null => {
    if (!this.update) return null;
    if (this.update.installed && this.platform !== "android") return "restart";
    return this.updateProgress ? "downloading" : "available";
  });
  readonly updateLabel = $derived.by(() => {
    if (!this.update) return "";
    if (this.updatePhase === "restart") return t("update.installed");
    if (this.updatePhase === "downloading") {
      const [done, total] = this.updateProgress!;
      return tf("update.downloading", { p: total > 0 ? Math.floor((done * 100) / total) : 0 });
    }
    return tf("update.badge", { v: this.update.version.replace(/^v/, "") });
  });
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
  // Only mounted page loaders observe this. Navigation and playback stay intact.
  pageRefresh = $state(0);
  // Saved snapshots and guest lists have no remote loader. Rebuild only their page.
  localPageRevision = $state(0);
  private nextRefreshAt = 0;
  private refreshingPage = false;

  async refreshPage() {
    const now = performance.now();
    if (this.refreshingPage || now < this.nextRefreshAt) return;
    this.nextRefreshAt = now + 5_000;
    this.refreshingPage = true;
    try {
      this.pageRefresh++;
      switch (this.view) {
        case "home":
          await this.loadHome();
          break;
        case "section": {
          const s = this.section;
          if (s?.smartRule) {
            await this.refreshLibrary();
            break;
          }
          if (!s?.feed && !s?.mix) {
            this.localPageRevision++;
            break;
          }
          await this.loadHome();
          if (this.section !== s || this.view !== "section") break;
          if (s.feed) s.tracks = uniqBy((this.home[s.feed] ?? []).filter(x => this.allowed(x)), trackKey);
          else if (s.mix) s.tracks = this.findMix(s.mix.id)?.tracks ?? s.tracks;
          break;
        }
        case "search":
          this.searchController.refresh();
          break;
        case "artist":
        case "releases":
        case "similar":
          if (this.openArtist && !this.artists[this.openArtist.toLowerCase()]?.loading) this.retryArtist(this.openArtist);
          break;
        case "list":
        case "library": {
          const list = this.view === "list" ? this.openList : null;
          if (list?.kind === "album") {
            if (!list.loading) await this.refreshAlbum(list);
          } else await this.refreshLibrary();
          break;
        }
        case "now_playing":
          if (!this.lyrics.loading) this.loadLyrics();
          break;
        case "server":
          if (!admin.on && this.account?.handle) admin.refresh(this.account.handle);
          else admin.reload++;
          break;
      }
    } catch {
      this.toastProblem(t("status.backend_offline"));
    } finally {
      this.refreshingPage = false;
    }
  }

  private async refreshLibrary() {
    if (!this.account || this.account.merge_pending) {
      this.localPageRevision++;
    } else if (!this.account.syncing) {
      await backend().call("account_sync_now");
    }
  }

  private async refreshAlbum(list: Extract<ListKey, { kind: "album" }>) {
    if (list.deezerPlaylist) return this.loadDeezerPlaylist(list.deezerPlaylist.id);
    if (list.profilePlaylistId) {
      const { loadShownPlaylist } = await import("./collab.svelte");
      const tracks = await loadShownPlaylist(list.artist.slice(1), list.profilePlaylistId, list.title);
      if (this.openList === list) this.openList = { ...list, tracks };
    } else if (this.sharedPreview?.id) {
      const preview = this.sharedPreview;
      const data = await backend().call<{ tracks?: Track[]; code?: string }>("share_open", { id: preview.id });
      if (this.openList === list && this.sharedPreview === preview && data?.tracks && data.code) {
        this.openList = { ...list, tracks: data.tracks };
        preview.code = data.code;
      }
    } else if (!this.sharedPreview && list.artist && !list.artist.startsWith("@")) {
      await this.fetchAlbumTracks(list);
    } else this.localPageRevision++;
  }
  openList = $state<ListKey | null>(null);
  openArtist = $state<string | null>(null);
  timelinePlays = $state.raw<import("./pages/taste/insights.svelte").Play[] | null>(null);
  /** Chart open as a picture to save or share (pages/share/ShareChart). */
  chartCard = $state.raw<ChartCard | null>(null);
  artistAbout = $state.raw<{ name: string; bio: string; tags: string[]; links: { label: string; url: string }[] } | null>(null);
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
  controlMenu = $state<{ menu: ControlMenu; x: number; y: number; tracks?: Track[]; title?: string; options?: { icon: string; label: string; on?: boolean; danger?: boolean; run: () => void }[] } | null>(null);
  nameDialog = $state<NameDialog | null>(null);
  playlistCheckId = $state<string | null>(null);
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
  /** "Stats for nerds" window (overlays/NerdStats.svelte). */
  nerdStats = $state(false);
  splash = $state(false);
  jamOpen = $state(false);
  sleep = $state<{ until: number | null; mins: number | null; endOfSong: boolean } | null>(null);
  /** Private listening (overlays/private.svelte.ts); null = off. */
  privateListen = $state<{ until: number | null; mins: number | null; nextSong: boolean; indefinite?: boolean } | null>(null);

  // ---- data pages ----
  search = $state<SearchResults>({ query: "", tracks: [], artists: [], albums: [], suggestions: [], lyric_hits: [], loading: false, more: false, errors: [] });
  searchQuery = $state("");
  searchFilter = $state<SearchFilter>("all");
  /** The search "Show all" was pressed or a filter picked for (lower case):
   *  every result and the filters. null = only the best matches. */
  searchAll = $state<string | null>(null);
  searchFocused = $state(false);
  identifyOpen = $state(false);
  home = $state<HomeFeeds>({ recs: [], trending: [], community_liked: [], community_played: [], new_releases: [], mixes: [], loading: true });
  private readonly artistState = new ArtistState(this, () => this.scheduleClock());
  private readonly searchController = new SearchController(this, () => this.scheduleClock());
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
  /** 1-Hz reactive tick for second-level timers, countdowns and duration labels. */
  secondClock = $state(0);
  private lastClockSec = 0;
  private clockUntil = 0;
  private clockTimer = 0;
  private stopClockFrames?: () => void;
  private backendPlayerListeners = new Set<(status: PlayerState["status"]) => void>();
  private explicitAudioPlayListeners = new Set<() => void>();

  private configFlushing: Promise<void> | null = null;
  private configDirty = false;
  private toastSeq = 0;
  private toastTimers = new Map<number, ReturnType<typeof setTimeout>>();
  private toastsPaused = false;
  ownAvatarUrl = $state<string | null>(null);
  // Refresh Home after profile changes, independently of the settings overlay.
  discoveryRevision = $state(0);
  publicPlaylistIds = $state<string[]>([]);
  private ownProfileHandle: string | null = null;
  private ownProfileLoading = false;

  async init() {
    const api = await connect();
    // The core can finish connecting while the startup snapshot is in flight.
    let pendingBackend: BackendState | undefined;
    let receiveBackend = (b: BackendState) => { pendingBackend = b; };
    const stop = await api.listenBackend?.((b) => receiveBackend(b));
    const snap = await fetchInitialSnapshot(api).catch((error) => {
      stop?.();
      throw error;
    });
    this.config = normalizeConfig(snap.config);
    setServiceDomain(this.config.service_domain);
    if (typeof document !== "undefined") {
      applyTheme(this.config.visuals.theme, this.config.ui.text_scale, this.config.ui.font, this.config.ui.icon_style);
    }
    this.library = snap.library;
    this.queue = snap.queue;
    this.backendState = pendingBackend ?? snap.backend;
    this.setPlayer(snap.player);
    this.artistState.scheduleUpcomingArtistPreload();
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

    if (!inSideWindow() && this.platform !== "android" && this.platform !== "ios") api.on("embed", ({ url, visible }) => {
      if (url && /^http:\/\/127\.0\.0\.1:\d+\/[a-f0-9]{32}\/player\.html\?host=1$/.test(url)) this.embedUrl = url;
      this.embedVisible = visible;
    });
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
      if (next.preview && !this.player.preview) this.explainPreview();
      this.setPlayer(next, p);
      this.searchController.tickSearchPick(next);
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
      this.artistState.scheduleUpcomingArtistPreload();
    });
    // The core sends only the parts that changed (`{ __patch: {..} }`); the
    // rest stays the same object, so lists that did not change do not redraw.
    api.on("covers_cleared", () => {
      api.trimCovers?.(0);
      this.coverGeneration++;
    });
    api.on("library", (l) => {
      const patch = (l as { __patch?: Partial<Library> }).__patch;
      // Rate incoming tracks before Svelte wraps them. A sidebar or folder
      // change should neither visit every song nor invalidate unrelated lists.
      syncLibraryRatings(patch ?? l, patch ? this.library : undefined);
      if (this.account && !inSideWindow() && (!patch || patch.playlists)) {
        trackImports(this.library, patch ?? l);
      }
      if (patch) Object.assign(this.library, patch);
      else this.library = l;
      if (!patch || patch.snoozed_tracks) this.home = this.withoutBreaks(this.home);
      // Hearts still waiting to be sent stay as tapped (no flicker back).
      if (this.likeBatch.size && (!patch || patch.liked)) this.library.liked = this.withPendingLikes(this.library.liked);
      // A song that is in the downloads is done, even if its "done" event got lost
      // (e.g. the phone app was in the background): no busy ring next to the download mark.
      if (!patch || patch.downloads) {
        this.savedKeys.clear();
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
    receiveBackend = (b) => {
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
    };
    if (!stop) api.on("backend", receiveBackend);
    api.on("unavailable", (u) => {
      applyUnavailableDelta(u);
    });
    void hydrateUnavailable();
    api.on("search", (s) => this.searchController.receiveSearch(s));
    api.on("home", (h) => {
      syncTrackRatings(h.recs);
      syncTrackRatings(h.trending);
      if (h.community_liked?.length) syncTrackRatings(h.community_liked);
      if (h.community_played?.length) syncTrackRatings(h.community_played);
      if (h.community_hot?.length) syncTrackRatings(h.community_hot);
      this.home = this.withoutBreaks(h);
      if (!h.loading && (h.recs.length || h.trending.length || h.community_liked?.length || h.community_played?.length || h.community_hot?.length)) homeCacheSave($state.snapshot(h) as HomeFeeds, this.account?.handle ?? "");
    });
    api.on("artist", (a) => this.artistState.cacheArtist(a));
    api.on("album", (a) => {
      const l = this.openList;
      if (this.view !== "list" || l?.kind !== "album" || !l.loading || l.deezerPlaylist || l.profilePlaylistId || !sameList(l, { kind: "album", ...a })) return;
      this.openList = { ...l, tracks: a.tracks, cover: this.realAlbumCover(l.cover, a.tracks) };
    });
    api.on("lyrics", (l) => {
      if ("better" in l) this.showBetterLyrics(l.key, l.lyrics);
      else if (l.key === this.lyrics.key || l.key === this.currentKey) this.lyrics = l;
    });
    api.on("toast", (m) => {
      if (m.key === "toast.radio_empty" || m.key === "toast.radio_error") this.radioPending = null;
      let text = m.key ? (m.vars ? tf(m.key, m.vars) : t(m.key)) : m.text;
      const a = m.action;
      const sub = m.sub_key ? t(m.sub_key) : m.sub;
      const isProblem = m.key ? m.key === "toast.skipped" || PROBLEM_KEY.test(m.key) : m.kind !== "ok";
      const code = normalizeErrorCode(m.code)
        ?? extractErrorCode(text)
        ?? extractErrorCode(sub)
        ?? (isProblem ? inferErrorCodeFromKey(m.key) : null)
        ?? undefined;
      const reason = lookupError(code)?.i18nKey;
      if (reason?.startsWith("error.cause.")) {
        // Only keep explicitly safe context (batch counts or the save target).
        const context = m.kind === "warn" && (!m.key || m.key.startsWith("error.cause.")) ? text : "";
        text = context && context !== t(reason) ? `${context} · ${t(reason)}` : t(reason);
      }
      if (reason?.startsWith("error.play.")) {
        // Show the same cause in the toast and local history, including when
        // automatic skipping has already moved on to the next song.
        const detail = String(m.vars?.e ?? "");
        const status = detail.match(/\bHTTP (404|410|5\d\d)\b/)?.[1];
        const position = this.player.position;
        const when = m.key === "toast.player_error" && position > 0 ? fmtTime(position) : "";
        text = [m.key === "toast.skipped" ? text : "", t(reason), status ? `HTTP ${status}` : "", when]
          .filter(Boolean).join(" · ");
      }
      if (m.key && STATUS_CHECK_TOAST_KEY.test(m.key)) checkStatusSoon();
      this.toast(sub ? `${text} · ${sub}` : text, m.kind === "ok" || !m.kind ? "ok" : m.kind === "plain" ? "plain" : "info",
        a ? { label: t(a.key), run: () => { void backend().call(a.command, a.args ?? {}); } } : undefined,
        isProblem, code);
    });
    api.on("download", (d) => {
      if (d.saved) this.savedKeys.add(d.key);
      if (d.done) delete this.downloading[d.key]; else this.downloading[d.key] = d.progress;
    });
    api.on("devices", (d) => {
      this.devices = d;
      audioFx.setRemoteMode(d.some((x) => x.active && x.kind === "account"));
    });
    api.on("account", (a) => {
      const prev = this.account?.handle;
      this.account = a;
      if (!a) this.videoMode = false;
      if (a?.handle !== prev) {
        this.publicPlaylistIds = [];
        setup.offer = null;
        if (!setup.active?.pending) setup.active = null;
        setup.retry = null;
      }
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
    api.on("update_progress", (p) => (this.updateProgress = p));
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
        this.clock = performance.now();
        this.scheduleClock();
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
              // Settles an edit made just before leaving: its own event was dropped.
              this.queueSettled();
              this.queue = s.queue;
              this.artistState.scheduleUpcomingArtistPreload();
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
    this.updateProgress = u?.installing ?? null;
    if (!u || this.outdated || inSideWindow()) {
      if (!u) this.updatePromptOpen = false;
      return;
    }
    // Installs by itself in the background: the title bar button shows it, no window needed.
    if (this.config?.updates.auto_install && u.can_self_install && this.platform !== "android") return;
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

  /** Turned on while a new version is already known: install it right away. */
  setAutoInstall(on: boolean) {
    void this.setConfig((c) => { c.updates.auto_install = on; });
    if (on && this.updatePhase === "available" && this.update?.can_self_install) {
      void backend().call("update_install").catch((e) => this.toastProblem(String(e)));
    }
  }

  /** The update button: restarts once the new version is in place, else opens the prompt. */
  runUpdateAction() {
    if (this.updatePhase === "restart") void restartApp("app");
    else this.openUpdatePrompt();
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

  private clockAnimating() {
    return this.audioPlaying || performance.now() < this.clockUntil;
  }

  /** On phones a playing song only moves the time and a thin progress bar.
   *  Ten steps a second look the same, a redraw per frame warms the phone (#111). */
  private clockEveryFrame() {
    return performance.now() < this.clockUntil || (this.audioPlaying && !this.compact);
  }

  private tickClock(now = performance.now()) {
    this.clock = now;
    const sec = Math.floor(now / 1000);
    if (sec !== this.lastClockSec) {
      this.lastClockSec = sec;
      this.secondClock = sec;
    }
  }

  private scheduleClock() {
    if (typeof document === "undefined") return;
    clearTimeout(this.clockTimer);
    this.clockTimer = 0;
    const visible = !document.hidden;
    const moving = this.clockAnimating();
    const focused = document.hasFocus();
    if (visible && focused && this.clockEveryFrame()) {
      // Player reports can arrive between frames. Keep the same animation clock.
      this.stopClockFrames ??= animateUi(() => {
        this.tickClock();
        if (!document.hasFocus() || !this.clockEveryFrame()) this.scheduleClock();
      });
      return;
    }
    this.stopClockFrames?.();
    this.stopClockFrames = undefined;
    // Inactive windows and sleep / private countdowns only need elapsed time.
    if (visible && (moving || this.sleep?.until != null || this.privateListen?.until != null)) {
      this.clockTimer = window.setTimeout(() => {
        this.tickClock();
        this.scheduleClock();
      }, focused && moving ? 100 : 1000);
    }
  }

  /** Evicts cached covers, artist pages, and badge/photo lookups under RAM pressure. */
  trimMemory(hard: boolean) {
    backend().trimCovers?.(hard ? 12 : 48);
    this.artistState.trimMemory(hard, isArtistView(this.view));
    trimReveals(hard ? 0 : 64);
    if (hard && this.view !== "search") this.searchController.clearSearchState(true);
    if (this.view !== "list") this.openList = null;
    if (this.view !== "profile") this.openProfile = null;
    if (this.view !== "section") this.section = null;
    if (!isArtistView(this.view)) this.openArtist = null;
  }

  // ---- player ----
  private setPlayer(p: PlayerState, patch?: Partial<PlayerState>) {
    const prev = this.player.current;
    // Backend player snapshots create fresh `current` JSON objects on every
    // position tick; keep the object reference when metadata is unchanged so
    // effects keyed on `player.current` do not restart every 100 ms.
    if (sameTrackData(prev, p.current)) p = { ...p, current: prev };
    const prevKey = prev ? trackKey(prev) : null;
    const prevRepeat = this.player.repeat;
    // Merged events contain all existing keys. Keep the reactive proxy so a
    // position report leaves every subscriber to unchanged fields alone.
    if (patch) Object.assign(this.player, p);
    else this.player = p;
    if (p.current && !p.preview && p.status === "playing") {
      const ms = p.current.duration_ms || Math.round((p.duration ?? 0) * 1000);
      if (Number.isFinite(ms) && ms >= 1000) {
        const id = p.current.source + ":" + p.current.id;
        this.playedDurations.set(id, ms);
        if (this.playedDurations.size > 4000) this.playedDurations.delete(this.playedDurations.keys().next().value!);
      }
    }
    setSkinPlaying(p.status === "playing");
    this.posAnchor = { pos: p.position, at: performance.now() };
    if (this.radioPending) {
      if (p.status === "loading") this.radioSawLoading = true;
      else if (this.radioSawLoading || (p.current && trackKey(p.current) !== prevKey)) this.radioStarted();
    }
    const key = p.current ? trackKey(p.current) : null;
    audioFx.hydrate();
    // Position and volume updates can carry stale effects in the merged state.
    audioFx.syncFromBackend(patch ? patch.audio_fx : (p.audio_fx ?? null));
    if (key && key !== prevKey) {
      audioFx.onTrackKey(key, this.config.audio.fx_tracks);
      this.loadLyrics();
      this.preloadTrackArtists(p.current!);
      this.artistState.scheduleUpcomingArtistPreload();
    } else if (p.repeat !== prevRepeat && p.repeat === "all") {
      this.artistState.scheduleUpcomingArtistPreload();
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

  /** Whole-second playback position (updates at 1 Hz instead of 60 Hz). */
  get positionSec(): number {
    if (this.videoMode && this.videoPlayback) return Math.floor(this.videoPlayback.position);
    void this.secondClock;
    void this.player.position;
    const { pos, at } = this.posAnchor;
    if (this.player.status !== "playing") return Math.floor(pos);
    const d = this.player.duration ?? Infinity;
    return Math.floor(Math.min(d, pos + ((performance.now() - at) / 1000) * audioFx.effectiveSpeed));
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
    // Local songs of another device have no file here: they never play.
    if (isElsewhere(tracks[index])) { this.toastProblem(t("local.elsewhere_play")); return; }
    if (tracks.some(isElsewhere)) {
      const pick = tracks[index];
      tracks = tracks.filter((x) => !isElsewhere(x));
      index = tracks.indexOf(pick);
    }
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
  /** A-B section saved for this song (it then plays only that part). */
  loopSaved(tr: Track | null | undefined) { return !!tr && !!this.config.player.saved_loops?.[trackKey(tr)]; }
  /** Saves the current A-B section for `tr`, or forgets it. */
  saveLoop(tr: Track, on: boolean, quiet = false) {
    const a = this.player.loop_a, b = this.player.loop_b, k = trackKey(tr);
    if (on && (a == null || b == null || b <= a)) return;
    void this.setConfig((c) => {
      const m = { ...(c.player.saved_loops ?? {}) };
      if (on) m[k] = [a!, b!]; else delete m[k];
      c.player.saved_loops = m;
    });
    if (!quiet) this.toast(t(on ? "loop.saved" : "loop.forgotten"));
  }
  /** Turns the A-B loop off; a section saved for the song is forgotten too. */
  clearLoop() {
    const cur = this.player.current;
    if (this.loopSaved(cur)) this.saveLoop(cur!, false);
    return this.setLoop(null, null);
  }
  get volume() { return this.player.muted ? 0 : this.player.volume; }

  private optimistic(p: Partial<PlayerState>) { this.setPlayer({ ...this.player, ...p }, p); }

  // ---- queue ----
  queueAdd(tracks: Track[], next: boolean) {
    tracks = tracks.filter((x) => !isElsewhere(x));
    if (!tracks.length) { this.toastProblem(t("local.elsewhere_play")); return Promise.resolve(); }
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
    this.artistState.scheduleUpcomingArtistPreload();
    this.queueWant = queueSig(q);
    clearTimeout(this.queueWait);
    // The core said something else after all: its queue wins.
    this.queueWait = setTimeout(() => {
      const held = this.queueHeld;
      this.queueSettled();
      if (held) {
        this.queue = held;
        this.artistState.scheduleUpcomingArtistPreload();
      }
    }, 1500) as unknown as number;
  }
  private queueSettled() {
    clearTimeout(this.queueWait);
    this.queueWant = null;
    this.queueHeld = null;
  }
  async queueClear() {
    const token = await backend().call<number | null>("queue_clear");
    if (typeof token !== "number") return;
    this.toast(t("queue.cleared"), "ok", {
      label: t("toast.undo"),
      run: async () => {
        const restored = await backend().call<boolean>("queue_undo", { token });
        if (!restored) this.toast(t("queue.undo_expired"), "info");
      },
    });
  }
  queueJump(index: number) { this.pendingPlay = null; this.skipHint = null; return backend().call("queue_jump", { index }); }
  /** Songs after the current one. */
  get upNext() { return this.upcoming(); }
  upcoming(limit?: number): { track: Track; index: number }[] {
    const start = (this.queue.index ?? -1) + 1;
    return this.queue.items.slice(start, limit == null ? undefined : start + limit)
      .map((track, offset) => ({ track, index: start + offset }));
  }

  // ---- library ----
  isLiked(t: Track) { return this.likedKeys.has(trackKey(t)); }
  isDislikedTrack(track: Track) { return this.dislikedKeys.has(trackKey(track)); }
  isSnoozed(track: Track) {
    return (this.library.snoozed_tracks?.[trackKey(track)] ?? 0) * 1000 > Date.now();
  }
  private withoutBreaks(home: HomeFeeds): HomeFeeds {
    if (!Object.keys(this.library.snoozed_tracks ?? {}).length) return home;
    const keep = (song: Track) => !this.isSnoozed(song);
    return {
      ...home, recs: home.recs.filter(keep),
      mixes: home.mixes?.map(m => ({ ...m, tracks: m.tracks.filter(keep) })).filter(m => m.tracks.length),
    };
  }
  async snoozeTrack(track: Track, days: number) {
    try {
      await backend().call("taste_snooze_track", { track, days });
      if (days) {
        this.toast(tf("taste.break.until", { date: new Date(Date.now() + days * 86_400_000).toLocaleDateString() }), "info",
          { label: t("toast.undo"), run: () => { void this.snoozeTrack(track, 0); } });
      } else {
        this.toast(t("taste.toast.track_restored"), "info");
      }
    } catch (e) { this.toastProblem(String(e)); }
  }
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
    // Let the web backend confirm the heart when its transaction commits.
    if (backend().kind === "web") return backend().call("like", { track: t, on });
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
    if (backend().kind === "web") return backend().call("like_many", { tracks, on });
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
        if (backend().kind !== "web") this.library.liked = [];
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
  async toggleMixPlaylist(name: string, tracks: Track[], mix?: { id: string; label: string }) {
    const own = this.savedMixPlaylist(name, tracks);
    if (own) {
      await this.deletePlaylist(own.id);
      this.toast(t("taste.mix.removed_playlist"), "ok");
    } else if (tracks.length) {
      await backend().call<string>("playlist_create", { name, tracks, mixId: mix?.id, mixLabel: mix?.label });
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
  async toggleSaveAlbum(l: ListKey) {
    const on = !this.isSavedAlbum(l);
    const account = this.account?.handle;
    await backend().call("save_album", { list: l, on });
    if (account && account === this.account?.handle && l.kind === "album" && l.playlistSource) {
      const source = l.playlistSource;
      if (on || !this.library.playlists.some(p => !p.local_only && importedSource(p.origin) === source)) {
        void updateSaves([source], on);
      }
    }
  }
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
  isDownloadedKey(key: string) { return this.downloadedKeys.has(key) || this.savedKeys.has(key); }
  /** Songs removed again before the list of downloads arrived: it may never bring them. */
  forgetSaved(tracks: Track[]) { for (const tr of tracks) this.savedKeys.delete(trackKey(tr)); }
  isDownloaded(tr: Track) { return this.isDownloadedKey(trackKey(tr)); }
  get canDownload() {
    return this.platform !== "web" && (!!this.account || /^(off|direct)$/i.test(this.config.server_url.trim()));
  }
  download(tracks: Track[]) {
    if (!this.canDownload) return Promise.resolve();
    for (const tr of tracks) {
      const k = trackKey(tr);
      if (!this.isDownloadedKey(k) && !(k in this.downloading)) this.downloading[k] = null;
    }
    return backend().call("download", { tracks });
  }
  /** Other devices of the signed-in account that can download (watches, web, Glyph ID and Glyph Browser cannot). */
  get downloadDevices(): Device[] {
    if (!this.account) return [];
    return this.devices.filter((d) => {
      if (d.kind !== "account") return false;
      const x = d as Device & { platform?: string; can_download?: boolean };
      if (x.can_download === false) return false;
      const p = (x.platform ?? "").trim().toLowerCase();
      if (p === "wearos" || p === "web" || p === "browser") return false;
      const n = d.name.trim().toLowerCase();
      return !n.startsWith("glyph web") && !n.startsWith("glyph id") && !n.startsWith("glyph browser");
    });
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
      case "artist_liked": return this.library.liked.filter((x) => artistLine(x).toLowerCase().includes(l.artist.toLowerCase()));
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
  /** The album's cover song: the title-only seed gives way to the first real song once the songs are known. */
  private realAlbumCover(cover: Track | null | undefined, tracks: Track[]): Track | null {
    if (cover && !cover.id.startsWith("album:")) return cover;
    return tracks[0] ?? cover ?? null;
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
    // Save the position within the list, excluding any temporary search bar space.
    return sc ? Math.max(0, Math.round(sc.scrollTop - Number(sc.dataset.scrollInset || 0))) : 0;
  }
  setPendingScroll(top: number | null | undefined) {
    this.pendingScrollTop = top != null && Number.isFinite(top) && top > 0 ? Math.max(0, Math.round(top)) : null;
  }
  /** The page being opened goes back to an earlier scroll position (until `consumePendingScroll`). */
  get restoresScroll() { return this.pendingScrollTop != null; }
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
  private trimOffscreen(prevView: View, sameTargetChanged = false) {
    if (this.view !== "list") this.openList = null;
    if (!isArtistView(this.view)) this.openArtist = null;
    if (this.view !== "profile") this.openProfile = null;
    if (this.view !== "section") this.section = null;
    if (this.view !== "plugin") this.openPlugin = null;
    // Artist pages opened lately stay, so going back to one is instant
    // (memory pressure still empties them: trimMemory).
    this.artistState.trimArtistCache(32);
    if (prevView === "search" && this.view !== "search") this.searchController.clearSearchState();
    if (prevView !== "search" && this.view === "search") this.searchController.resumeSearch();
    if (prevView !== this.view || sameTargetChanged) {
      backend().trimCovers?.(320);
      this.artistState.trimLookups();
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
      this.openList = { ...this.openList, tracks: cached, cover: this.realAlbumCover(this.openList.cover, cached), loading: false };
    }
    return backend().call<Track[]>("album", { title: l.title, artist: l.artist }).then((full) => {
      if (full?.length) albumCachePut(l.title, l.artist, $state.snapshot(full) as Track[]);
      if (this.view === "list" && this.openList?.kind === "album" && sameList(this.openList, l)) {
        // A failed refresh never empties a list that already shows songs.
        const tracks = full?.length ? full : this.openList.tracks;
        if (cached?.length && full?.length && sameTrackKeys(full, this.openList.tracks)) {
          const cover = this.realAlbumCover(this.openList.cover, this.openList.tracks);
          if (this.openList.loading || cover !== this.openList.cover) this.openList = { ...this.openList, cover, loading: false };
          return;
        }
        this.openList = {
          ...this.openList,
          tracks,
          cover: this.realAlbumCover(this.openList.cover ?? l.cover, tracks),
          loading: false,
        };
      }
    }).catch(() => {
      if (this.view === "list" && this.openList?.kind === "album" && sameList(this.openList, l)) {
        this.openList = { ...this.openList, loading: false };
      }
    });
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
      this.artistState.fetchArtist(r.artist);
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
    if (this.view === "server" && !this.settingsOpen && admin.back()) return;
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
    this.openList = { kind: "album", artist: deezerPlaylist.platform, title: deezerPlaylist.name, playlistSource: `deezer:${deezerPlaylist.id}`, tracks: [], loading: true, deezerPlaylist };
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
    if (l.kind === "album" && l.playlistSource && !l.deezerPlaylist && !l.profilePlaylistId) {
      const [provider, id, playlist] = l.playlistSource.split(":");
      if (provider === "deezer") return this.openDeezerPlaylist({ platform: "Deezer", id, name: l.title, songs: l.tracks.length, cover: null });
      if (provider === "glyph") l = { ...l, profilePlaylistId: playlist };
    }
    if (l.kind === "album" && l.deezerPlaylist) return this.openDeezerPlaylist(l.deezerPlaylist);
    if (l.kind === "mix") { this.openMix(l); return; }
    const albumEmpty = l.kind === "album" && !l.tracks.length && !l.artist.startsWith("@");
    const cached = albumEmpty && l.kind === "album" ? albumCacheGet(l.title, l.artist) : null;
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
    // refreshAlbum compares with `openList`, which Svelte wraps in a proxy: the
    // plain `target` never matches and the loaded songs would be dropped.
    const open = this.openList;
    if (fetchAlbum && open?.kind === "album" && open.profilePlaylistId) {
      void this.refreshAlbum(open).catch(() => this.toast(t("collab.failed"), "info"));
    } else if (fetchAlbum && target.kind === "album" && !target.artist.startsWith("@") && (albumEmpty || !target.tracks.length || target.loading)) {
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
  /** Accept a single profile name. Split multi-artist song credits at the caller. */
  openArtistPage(name: string) {
    name = name.trim();
    if (!name) return;
    const prev = this.pushView("artist");
    this.openArtist = name;
    this.trimOffscreen(prev, true);
    this.artistState.fetchArtist(name);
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
    name = name.trim();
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
  setQuery(q: string, run = true) { this.searchController.setQuery(q, run); }
  runSearch(q = this.searchQuery) { return this.searchController.runSearch(q); }
  restoreSearch(q: string) { this.searchQuery = q; this.searchController.resumeSearch(q); }
  searchMore() { this.searchController.searchMore(); }
  searchFor(text: string) { this.searchController.searchFor(text); }
  removeSearchHistory(i: number) { return this.searchController.removeSearchHistory(i); }
  pickSearch(item: Parameters<SearchController["pickSearch"]>[0]) { return this.searchController.pickSearch(item); }
  noteSearchPick(track: Track, query?: string) { this.searchController.noteSearchPick(track, query); }

  /** The backend came up (or came back): what failed meanwhile loads again. */
  private onBackendReady() {
    resumeTrackArtists();
    this.loadHome();
    if (this.account) {
      this.ensureOwnProfile();
      admin.refresh(this.account.handle);
    }
    if (this.player.current) {
      this.loadLyrics();
      this.preloadTrackArtists(this.player.current);
    }
    this.artistState.scheduleUpcomingArtistPreload();
    if (this.view === "search" && (this.search.error || this.search.errors.length) && this.search.query.trim()) this.runSearch(this.search.query);
    for (const [k, a] of Object.entries(this.artists)) if (a.loading) delete this.artists[k];
    // Only the data: opening the page again would add it to the history twice.
    if (this.view === "artist" && this.openArtist) this.artistState.fetchArtist(this.openArtist);
  }
  /** A glyph.my/p/<id> link opened in the web player (the share page sends
   *  people here): the songs open as a list to play, save or open in the
   *  app; an artist link opens the artist. */
  async openShared(id: string) {
    let r: { share_kind?: string; name?: string; code?: string; link?: string; author?: string | null; tracks?: Track[] } | null = null;
    try { r = await backend().call("share_open", { id }); } catch { r = null; }
    if (!r?.code) { this.toastProblem(t("share.gone")); return; }
    if (r.share_kind === "artist" && r.name) { this.openArtistPage(r.name); return; }
    this.openListView({ kind: "album", title: r.name ?? "", artist: "", tracks: r.tracks ?? [], playlistSource: r.share_kind === "playlist" ? `share:${id}` : undefined });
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
      this.openListView({ kind: "album", title: r.name ?? "", artist: "", tracks: r.tracks ?? [], playlistSource: r.author ? importedSource(r.link) : undefined });
      this.sharedPreview = { code: r.code, link: r.link ?? "", author: r.author ?? null, name: r.name ?? "", prompt: true };
    }
  }

  private previewExplainedAt = -Infinity;
  /** A 30-second preview instead of the song because the Companion is down:
   *  say why, once in a while (not for every song of a queue). */
  private explainPreview() {
    if (performance.now() - this.previewExplainedAt < 10 * 60_000) return;
    void import("./play-mode.svelte").then(({ reportedDown }) => {
      const down = reportedDown();
      if (!down.companion && !down.server) return;
      this.previewExplainedAt = performance.now();
      this.toastInfo(t("toast.preview_outage"));
    });
  }

  // ---- home, lyrics ----
  loadHome(): Promise<void> {
    // Last Home first (no empty skeleton page on every start), fresh feeds replace it.
    const handle = this.account?.handle ?? "";
    if (!this.home.recs.length && !this.home.trending.length) {
      const c = homeCacheLoad(handle, new Set((this.library.hidden_artists ?? []).map((a) => a.trim().toLowerCase())));
      if (c) this.home = this.withoutBreaks({ ...c, loading: true });
    }
    return backend().call<HomeFeeds>("home").then((h) => {
      // Signed in or out meanwhile: this answer is the other account's.
      if (!h || (this.account?.handle ?? "") !== handle) return;
      const empty = !h.recs.length && !h.trending.length && !h.new_releases.length && !(h.community_liked?.length) && !(h.community_played?.length) && !h.community_hot?.length;
      // A failed refresh (offline, server busy) keeps the cached feeds.
      if (empty && (this.home.recs.length || this.home.trending.length || this.home.community_liked?.length || this.home.community_played?.length || this.home.community_hot?.length)) { this.home = { ...this.home, loading: false }; return; }
      syncTrackRatings(h.recs);
      syncTrackRatings(h.trending);
      if (h.community_liked?.length) syncTrackRatings(h.community_liked);
      if (h.community_played?.length) syncTrackRatings(h.community_played);
      if (h.community_hot?.length) syncTrackRatings(h.community_hot);
      this.home = this.withoutBreaks(h);
      if (!empty) homeCacheSave($state.snapshot(h) as HomeFeeds, handle);
    }).catch(() => { this.home = { ...this.home, loading: false }; });
  }
  /** Code pasted into the search field, waiting for its settings page. */
  pendingSettingsCode = $state<string | null>(null);
  pendingEqCode = $state<string | null>(null);

  get artists() { return this.artistState.artists; }
  set artists(pages: Record<string, ArtistPage>) { this.artistState.artists = pages; }
  get artistPhotos() { return this.artistState.artistPhotos; }
  get artistPhotosLow() { return this.artistState.artistPhotosLow; }
  get artistPhotosMedium() { return this.artistState.artistPhotosMedium; }
  get verified() { return this.artistState.verified; }
  retryArtist(name: string) { this.artistState.retryArtist(name); }
  warmImage(url: string | null | undefined) { this.artistState.warmImage(url); }
  markImageWarm(url: string | null | undefined) { this.artistState.markImageWarm(url); }
  isImageWarm(url: string | null | undefined) { return this.artistState.isImageWarm(url); }
  holdArtist(key: string) { this.artistState.holdArtist(key); }
  releaseArtist(key: string) { this.artistState.releaseArtist(key); }
  isArtistPreloading(name: string) { return this.artistState.isArtistPreloading(name); }
  hasArtistPreloadDone(name: string) { return this.artistState.hasArtistPreloadDone(name); }
  preloadArtist(name: string) { return this.artistState.preloadArtist(name); }
  preloadTrackArtists(track: Track | null | undefined) { return this.artistState.preloadTrackArtists(track); }
  dropArtistPhoto(name: string, failedUrl?: string | null) { this.artistState.dropArtistPhoto(name, failedUrl); }
  artistPhotoLoading(name: string) { return this.artistState.artistPhotoLoading(name); }
  artistPhotoPair(name: string) { return this.artistState.artistPhotoPair(name); }
  artistPhoto(name: string) { return this.artistState.artistPhoto(name); }
  isVerifiedArtist(name: string) { return this.artistState.isVerifiedArtist(name); }
  /** What `loadLyrics` put on screen: only that gives way to better lyrics, not a plugin's, a picked or an edited version. */
  private loadedLyrics: unknown = null;
  /** Better lyrics that came before the first ones were on screen. */
  private betterLyrics: Lyrics | null = null;
  /** A slow source brought better lyrics than the ones shown first. */
  private showBetterLyrics(key: string, lyrics: Lyrics | null) {
    if (key !== this.lyrics.key || !lyrics) return;
    if (this.lyrics.loading) { this.betterLyrics = lyrics; return; }
    if (this.lyrics !== this.loadedLyrics) return;
    this.lyrics = { key, lyrics, loading: false };
    this.loadedLyrics = this.lyrics;
    // Not in the list of versions loaded before: read it again.
    if (lyr.loaded && altIndex() === null) { lyr.loaded = false; void loadAlternatives(); }
  }
  loadLyrics() {
    const cur = this.player.current;
    if (!cur) return;
    const key = trackKey(cur);
    this.lyrics = { key, lyrics: null, loading: true };
    this.loadedLyrics = this.betterLyrics = null;
    syncKey();
    backend().call<Lyrics | null>("lyrics", { track: cur }).then(async (l) => {
      const plugins = (await backend().call<Lyrics[] | undefined>("plugin_lyrics", { key })) ?? [];
      if (this.lyrics.key !== key) return;
      l = this.betterLyrics ?? l;
      if (!l) {
        l = plugins.find((p) => p.word_synced) ?? plugins[0] ?? null;
      } else if (!l.word_synced && l.source !== "Custom" && l.source !== "AI") {
        const wordPlugin = plugins.find((p) => p.word_synced);
        if (wordPlugin) l = wordPlugin;
      }
      this.lyrics = { key, lyrics: l ?? null, loading: false };
      if (!l?.source?.startsWith("Plugin: ")) this.loadedLyrics = this.lyrics;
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
      const s = await backend().call<ProfileSettingsData>("profile_settings");
      if (this.account?.handle === handle) {
        if (s) considerSetup(this.config.server_url, handle, s);
        this.publicPlaylistIds = s?.public ? s.playlists : [];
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
      this.artistState.resetForDataSaver();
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
              if (a) this.artistState.cacheArtist(a, open.toLowerCase());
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

  openActions(e: MouseEvent, title: string, options: NonNullable<typeof this.controlMenu>["options"]) {
    e.stopPropagation();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    this.closeMenus();
    this.controlMenu = { menu: "pick", x: r.left + r.width / 2, y: r.top + r.height / 2, title, options };
  }
  openWrongSong(track: Track) { this.closeMenus(); this.wrongSong = track; }
  openFeatureGuide(tab = 0) { this.closeMenus(); this.settingsOpen = false; this.featureGuideTab = tab; this.featureGuide = true; }
  /** Phones show almost no toasts: only problems and the ones with a
   *  button (undo, add...). Everything else is visible on screen anyway. */
  get quietToasts() { return this.platform === "android" || this.platform === "ios" || (this.platform === "web" && this.compact); }
  toast(msg: string, kind: Toast["kind"] = "ok", undo?: Toast["undo"], problem = false, explicitCode?: string) {
    const resolvedCode = normalizeErrorCode(explicitCode) ?? extractErrorCode(msg) ?? undefined;
    const reason = lookupError(resolvedCode)?.i18nKey;
    if (reason?.startsWith("error.cause.")) {
      problem = true;
      // Direct command errors can contain private paths or signed URLs.
      if (!explicitCode || !msg.endsWith(t(reason))) msg = t(reason);
    }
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

<script lang="ts" module>
  import type { LazyLoader } from "./lib/lazy.svelte";

  const loadCompact: LazyLoader = () => import("./lib/compact/Compact.svelte");
  const loadSettingsModal: LazyLoader = () => import("./lib/settings/SettingsModal.svelte");
  const loadRightPanel: LazyLoader = () => import("./lib/shell/RightPanel.svelte");
  const loadCoverBackdrop: LazyLoader<any> = () => import("./lib/pages/nowplaying/CoverBackdrop.svelte");
  const loadMusicDock: LazyLoader<any> = () => import("./lib/glass/MusicDock.svelte");
  const loadCoachMark: LazyLoader<any> = () => import("./lib/components/CoachMark.svelte");
  const loadOutdated: LazyLoader = () => import("./lib/overlays/Outdated.svelte");
  const loadUpdatePrompt: LazyLoader = () => import("./lib/overlays/UpdatePrompt.svelte");
  const loadVariantPrompt: LazyLoader<any> = () => import("./lib/overlays/VariantPrompt.svelte");
  const loadPlaybackHelp: LazyLoader = () => import("./lib/overlays/PlaybackHelp.svelte");
  const loadAddShared: LazyLoader = () => import("./lib/overlays/AddShared.svelte");
  const loadNameDialog: LazyLoader = () => import("./lib/overlays/NameDialog.svelte");
  const loadMiniPlayer: LazyLoader = () => import("./lib/overlays/MiniPlayer.svelte");
  const loadVideoHost: LazyLoader = () => import("./lib/pages/nowplaying/VideoHost.svelte");
  const loadRestarting: LazyLoader = () => import("./lib/overlays/Restarting.svelte");
</script>

<script lang="ts">
  // ui/mod.rs: the window root. Glow behind everything; titlebar; sidebar,
  // page and the right panel (queue / Connect / add songs) in a row with
  // 10 px gaps; the player bar slides in at the bottom. Settings is a modal
  // over the page (the UI behind fades out). Menus, dialogs, toasts and
  // tooltips float on top.
  import { onMount, tick, untrack } from "svelte";
  import { applyGlass, glass, glassActive, watchGlass } from "./lib/glass/glass.svelte";
  import { provideWideMusic } from "./lib/glass/music";
  import "./lib/glass/music.css";
  import { retainPlayer } from "./lib/player-retention.svelte";
  import { cubicOut } from "svelte/easing";
  import { loadSmart, watchDownloads, watchSmartPlaylists } from "./lib/smart-library.svelte";
  import { loadSound, listenForSound } from "./lib/audio-intelligence.svelte";
  import { app } from "./lib/state.svelte";
  import { audioFx } from "./lib/audio-fx.svelte";
  import Logo from "./lib/brand/Logo.svelte";
  import { applyTheme } from "./lib/theme";
  import { activeLooks, applyLooks } from "./lib/skin";
  import { activity, watchWindowActivity } from "./lib/window-activity.svelte";
  import { fx, setUiSuspended, watchMotion, startRevealClock, suspendBackground } from "./lib/ui.svelte";
  import { installKeys } from "./lib/keys";
  import { installShakeFeedback } from "./lib/feedback";
  import Background from "./lib/shell/Background.svelte";
  import Titlebar from "./lib/shell/Titlebar.svelte";
  import Sidebar from "./lib/shell/Sidebar.svelte";
  import PlayerBar from "./lib/shell/PlayerBar.svelte";
  import OfflineBar from "./lib/shell/OfflineBar.svelte";
  import Toasts from "./lib/shell/Toasts.svelte";
  import TooltipLayer from "./lib/shell/TooltipLayer.svelte";
  import Page from "./lib/shell/Page.svelte";
  import Overlays from "./lib/shell/Overlays.svelte";
  import Lazy from "./lib/components/Lazy.svelte";
  import { loadLazy } from "./lib/lazy.svelte";
  import { installCampaignPlugins, loadPlugins, pl } from "./lib/settings/plugins-state.svelte";
  import { layout, playerAt, sideRight } from "./lib/layout.svelte";
  import PluginSlot from "./lib/components/PluginSlot.svelte";
  import { rememberSplash } from "./lib/overlays/splash-art";
  import { installMigrateEvents } from "./lib/settings/migrate-state.svelte";
  import { installSettingsHash } from "./lib/settings/hash.svelte";
  import { installRoutes } from "./lib/routes.svelte";
  import { installAccountEvents } from "./lib/account-events.svelte";
  import { installPwa } from "./lib/pwa.svelte";
  import { backend, connect, isTauri, isWeb } from "./lib/api/backend";
  import ErrorCard from "./lib/components/ErrorCard.svelte";
  import Icon from "./lib/components/Icon.svelte";
  import { setLang, t } from "./lib/i18n.svelte";
  import { isMac, minimize, close as closeWindow, titlebarDown, inMiniWindow, inShareSheet } from "./lib/window";
  import { closeShareSheet, shareSheetFailed, showShareSheet, startShareSheet } from "./lib/share-sheet.svelte";
  import { mcpq, type McpApproval } from "./lib/settings/plugin-events.svelte";
  import {
    setupWebMiniMain,
    setupWebMiniPopup,
    syncWebMiniShown,
    notifyWebMiniClosed,
    requestWebMiniSync,
  } from "./lib/web-mini.svelte";
  import { restartApp, restartDone, restarting } from "./lib/restart.svelte";
  import type SearchField from "./lib/shell/SearchField.svelte";

  let videoMounted = $state(false);
  $effect(() => { if (app.videoMode) videoMounted = true; });
  let coverBackdropMounted = $state(false);
  $effect(() => { if (!app.compact && app.view === "now_playing" && app.npBgMode !== "off") coverBackdropMounted = true; });

  let search: SearchField | undefined = $state();
  let titlebar: Titlebar | undefined = $state();
  let error = $state<string | null>(null);
  let narrow = $state(false);
  let winW = $state(typeof window !== "undefined" ? window.innerWidth : 1280);
  let winH = $state(typeof window !== "undefined" ? window.innerHeight : 820);
  let resizing = $state<"left" | "right" | null>(null);
  let pendingMcpConnectId = $state<string | null>(null);

  function checkMcpConnectHash() {
    if (typeof window === "undefined" || !isWeb()) return;
    const hash = window.location.hash || "";
    const m = hash.match(/^#mcp-connect=([^&]+)/);
    if (!m) return;
    const id = decodeURIComponent(m[1]);
    const rest = hash.slice(m[0].length);
    const newHash = rest ? (rest.startsWith("&") ? "#" + rest.slice(1) : rest) : "";
    const newUrl = window.location.pathname + window.location.search + newHash;
    window.history.replaceState(null, "", newUrl);
    pendingMcpConnectId = id;
    if (!app.account) {
      app.toast(t("sp.mcp.web_connect.signin"), "info");
      app.openSettings("account");
    }
  }

  $effect(() => {
    if (isWeb() && app.account && pendingMcpConnectId) {
      const id = pendingMcpConnectId;
      pendingMcpConnectId = null;
      backend()
        .call<McpApproval>("mcp_claim_oauth", { id })
        .then((approval) => {
          if (approval && !mcpq.approvals.some((a) => a.id === approval.id)) {
            mcpq.approvals = [approval, ...mcpq.approvals];
          }
        })
        .catch(() => {
          app.toastProblem(t("sp.mcp.web_connect.failed"));
        });
    }
  });

  // Tauri opens the mini player as a window of its own (`#mini`).
  const mini = inMiniWindow();
  // Android: the share sheet over another app (`#share`) shows only the
  // "Add to Glyph" sheet on a see-through page (share-sheet.svelte.ts).
  const share = inShareSheet();
  let shareStarted = $state(false);
  if (share) document.documentElement.classList.add("share-sheet");
  // Nothing left on the sheet page (closed, saved, Back): the window goes.
  $effect(() => {
    if (share && shareStarted && !app.pickSongs && !app.nameDialog) closeShareSheet();
  });
  if (mini) {
    document.documentElement.classList.add("mini-window");
    if (isWeb()) {
      document.documentElement.style.background = "#0c0c0c";
      document.body.style.background = "#0c0c0c";
      document.documentElement.style.colorScheme = "dark";
    }
  }

  // Desktop windows never switch to the mobile layout (`compact`), even when
  // narrow or on coarse-pointer touch laptops; web and phones still do.
  $effect(() => {
    const desktop = isTauri() && app.platform !== "android" && app.platform !== "ios";
    app.compact = desktop ? false : narrow;
    document.documentElement.classList.toggle("compact", app.compact);
  });

  const profileScope = $derived(app.account
    ? JSON.stringify([app.config?.server_url ?? "", app.account.handle]) : "local");
  $effect(() => {
    if (app.ready && !mini && !share) loadSmart(profileScope);
  });
  $effect(() => {
    if (app.ready && !mini && !share && profileScope) return watchDownloads();
  });
  $effect(() => {
    if (app.ready && !mini && !share && profileScope) return watchSmartPlaylists();
  });
  const audioEnabled = $derived(app.ready && app.config.taste?.enabled !== false && !app.config.visuals.performance_mode);
  const sampling = $derived.by(() => {
    const p = app.player;
    return audioEnabled && !activity.thermalLimited && !mini && !share && p.status === "playing" && p.current && !p.preview && !p.audio_fx
      ? JSON.stringify([profileScope, p.current.source, p.current.id]) : "";
  });
  $effect(() => {
    if (app.ready && !mini && !share) loadSound(profileScope, audioEnabled);
  });
  $effect(() => {
    if (sampling) return untrack(() => listenForSound(app.player.current!));
  });

  onMount(watchWindowActivity);
  onMount(() => {
    if (share) {
      // Only phones have it: always the phone layout.
      narrow = true;
      watchMotion();
      // The sheet is up at once; the app starts behind it (a cold start
      // with a big library takes a while, the screen must not look stuck).
      setLang(navigator.language);
      showShareSheet();
      shareStarted = true;
      app.init().then(() => {
        startShareSheet();
        void backend().call("ui_ready");
      }).catch((e) => shareSheetFailed(String(e)));
      return;
    }
    if (mini) {
      let offWebMini: (() => void) | undefined;
      if (isWeb()) offWebMini = setupWebMiniPopup(app);
      app.init().then(() => {
        if (isWeb()) requestWebMiniSync();
      }).catch((e) => (error = String(e)));
      startRevealClock();
      return () => {
        offWebMini?.();
        if (isWeb()) notifyWebMiniClosed();
      };
    }
    const fontReady = document.fonts ? document.fonts.load('700 10px "JetBrains Mono"').catch(() => {}) : Promise.resolve();
    const reveal = async () => {
      await Promise.race([fontReady, new Promise((r) => setTimeout(r, 150))]);
      await tick();
      if (isTauri()) void connect().then((api) => api.call("ui_ready")).catch(() => {});
    };
    let dead = false;
    let offRoutes: (() => void) | undefined;
    let offSettingsHash: (() => void) | undefined;
    let cleanupWebMini: (() => void) | undefined;
    const offPwa = installPwa();
    const clearStartupListeners = () => {
      window.removeEventListener("error", onStartupError);
      window.removeEventListener("unhandledrejection", onStartupRejection);
    };
    const onStartupError = (ev: ErrorEvent) => {
      if (dead || app.ready || error) return;
      error = ev.error ? String(ev.error) : (ev.message || "Unexpected startup error");
      clearStartupListeners();
      void reveal();
    };
    const onStartupRejection = (ev: PromiseRejectionEvent) => {
      if (dead || app.ready || error) return;
      error = String(ev.reason ?? "Unhandled startup rejection");
      clearStartupListeners();
      void reveal();
    };
    window.addEventListener("error", onStartupError);
    window.addEventListener("unhandledrejection", onStartupRejection);
    if (isWeb()) cleanupWebMini = setupWebMiniMain(app);
    // Page addresses (/search?q=, /artist/..., ...) only where there is an address bar;
    // the settings URL fragment (`#settings/...`) stays synced everywhere so reloads keep it open.
    app.init().then(async () => {
      if (dead) return;
      clearStartupListeners();
      if (backend().kind !== "tauri") offRoutes = installRoutes();
      offSettingsHash = installSettingsHash();
      if (backend().kind !== "web") loadPlugins();
      if (backend().kind !== "web") installMigrateEvents();
      if (backend().kind === "tauri" || backend().kind === "web") installAccountEvents();
      await reveal();
      restartDone();
    }).catch(async (e) => {
      if (dead) return;
      clearStartupListeners();
      error = String(e);
      await reveal();
      restartDone();
    });
    // Started by a restart: show the window at once with "Glyph is restarting".
    if (restarting.on && isTauri()) {
      void Promise.all([tick(), connect()]).then(([, api]) => api.call("ui_ready")).catch(() => {});
    }
    startRevealClock();
    const mq = matchMedia("(max-width: 760px), (pointer: coarse) and (max-width: 1024px)");
    const sync = () => (narrow = mq.matches);
    sync();
    // Phones: load the phone layout while the snapshot is still on its way,
    // not after it (`app.platform` is not known yet, desktop never needs it).
    if (narrow && (!isTauri() || /Android/i.test(navigator.userAgent))) void loadLazy(loadCompact).catch(() => {});
    mq.addEventListener("change", sync);
    watchMotion();
    // Ctrl+K: focus the titlebar search (its dropdown opens) without leaving the page.
    // No titlebar (phone layout, zen): go to the search page and focus its field there.
    const offKeys = installKeys(() => {
      if (titlebar) return titlebar.revealSearch();
      if (app.view !== "search") app.navigate("search");
      void tick().then(() => {
        const el = document.getElementById("search-input") as HTMLInputElement | null;
        el?.focus();
        el?.select();
      });
    });
    const offShake = installShakeFeedback(() => {
      if (!app.ready || app.splash || app.onboarding || app.feedbackOpen) return;
      if (!app.compact && app.platform !== "android" && app.platform !== "ios") return;
      if (app.config?.ui.shake_feedback === false) return;
      app.feedbackOpen = true;
    });
    checkMcpConnectHash();
    const onHashChange = () => checkMcpConnectHash();
    window.addEventListener("hashchange", onHashChange);
    return () => {
      dead = true;
      clearStartupListeners();
      offRoutes?.();
      offSettingsHash?.();
      cleanupWebMini?.();
      offPwa();
      mq.removeEventListener("change", sync);
      offKeys();
      offShake();
      window.removeEventListener("hashchange", onHashChange);
    };
  });

  // The mini player button opens / closes that window (and the window's own
  // close button tells the main window).
  $effect(() => {
    const shown = app.miniShown;
    if (isTauri() && app.ready) {
      void backend().call("mini_show", { shown });
    } else if (isWeb() && app.ready) {
      if (mini) {
        if (!shown) {
          notifyWebMiniClosed();
          window.close();
        }
      } else {
        syncWebMiniShown(app, shown);
      }
    }
  });

  // Plugins' looks: font, corners, icons, style sheet (skin.ts). Paused on
  // Settings > Plugins and the install warning: there a look can always be
  // turned off, and the plugin warnings always look like Glyph.
  const music = $derived(glass.musicStyle && !app.compact && !mini && !share);
  const looksPaused = $derived(music || (app.settingsOpen && app.settingsPage === "plugins") || !!pl.confirm);
  $effect(() => {
    const looks = app.config && !looksPaused ? activeLooks(pl.ui.looks ?? [], app.config.visuals.theme, app.config.plugins?.own) : [];
    applyLooks(looks, !!app.config?.visuals.performance_mode || activity.thermalLimited, app.compact);
  });
  // A look's startup animation plays from the next start on (looks arrive
  // after it began). Saved right away, also on Settings > Plugins, so a
  // restart straight after installing already shows it.
  $effect(() => {
    if (!app.config || !pl.loaded) return;
    rememberSplash(music ? undefined : activeLooks(pl.ui.looks ?? [], app.config.visuals.theme, app.config.plugins?.own).find((l) => l.splash)?.splash);
  });
  // The user (Settings > Appearance) or a look can put the sidebar on the
  // right; the side panel then opens on the left.
  $effect(() => {
    const ui = app.config?.ui;
    layout.pref = {
      side: ui?.sidebar_side === "left" || ui?.sidebar_side === "right" ? ui.sidebar_side : "",
      player: ui?.player_position === "bottom" || ui?.player_position === "top" ? ui.player_position : "",
    };
  });
  const flip = $derived(!music && sideRight());
  const playerPos = $derived(playerAt());

  onMount(watchGlass);
  $effect(() => applyGlass(music));

  let uiNoticeChecked = false;
  $effect(() => {
    if (!app.config) return;
    applyTheme(app.config.visuals.theme, app.config.ui.text_scale, app.config.ui.font, app.config.ui.icon_style);
    // Performance mode: no decode effects, placeholder characters stand
    // still, no blur behind panels.
    const perf = !!app.config.visuals.performance_mode || activity.thermalLimited;
    // Reduced motion: the loading effect starts off until it is switched on by hand.
    fx.ascii = app.config.visuals.ascii_effects && (!fx.reduce || app.asciiFxChosen);
    fx.still = perf;
    document.documentElement.classList.toggle("perf", perf);
  });

  // One-time notice for returning users when the refreshed font & filled icons roll out.
  // A fresh install only knows this look: it is marked as seen and never shows.
  $effect(() => {
    if (uiNoticeChecked || !app.ready || !app.config || mini || share) return;
    uiNoticeChecked = true;
    let seen = !!app.config.ui.ui_style_notice_seen;
    try { if (!seen && localStorage.getItem("glyph.ui_style_notice.v1")) seen = true; } catch {}
    if (seen) return;
    const returning = !app.firstRun && (
      app.library.liked.length > 0 ||
      app.library.playlists.length > 0 ||
      app.library.recent.length > 0 ||
      app.library.saved_albums.length > 0
    );
    try { localStorage.setItem("glyph.ui_style_notice.v1", "1"); } catch {}
    void app.setConfig((c) => { c.ui.ui_style_notice_seen = true; });
    if (!returning) return;
    setTimeout(() => {
      if (!app.onboarding && !app.settingsOpen) app.uiRefreshOpen = true;
    }, 650);
  });

  // Server campaigns: the server can ask the app to install official
  // plugins automatically for a limited time (plugins-state). Once a
  // campaign plugin is installed and enabled, a one-time notice tells the
  // user it was added automatically and can be uninstalled anytime.
  let autoPluginChecked = false;
  let campaignsDone = false;
  $effect(() => {
    if (!app.ready || app.onboarding || app.uiRefreshOpen) return;
    if (!campaignsDone && backend().kind !== "web") {
      void installCampaignPlugins().then((ok) => { if (ok) campaignsDone = true; });
    }
    if (autoPluginChecked) return;
    const p = pl.installed.find((x) => x.enabled && pl.campaigns.includes(x.id));
    if (!p) return;
    autoPluginChecked = true;
    try { if (localStorage.getItem(`glyph.auto_plugin.seen.${p.id}`)) return; } catch {}
    setTimeout(() => {
      if (!app.onboarding && !app.settingsOpen && !app.uiRefreshOpen && !app.autoPluginNotice) {
        app.autoPluginNotice = { id: p.id, name: p.name, icon: p.look?.preview?.app_icon ?? p.icon ?? null };
      }
    }, 700);
  });

  // Song + lyrics in Now Playing carries its own transport: no bar there.
  const fullNp = $derived(app.view === "now_playing" && !!app.player.current && !(app.showLyrics && app.lyricsOnly) && !app.zen);
  const showBar = $derived(!fullNp && !!app.player.current);
  const rightOpen = $derived(!app.zen && (app.showQueue || app.showDevices || app.addSongsOpen || !!app.playlistCheckId));
  const zen = $derived(app.zen && app.view === "now_playing" && !!app.player.current && !app.settingsOpen);
  // Lyrics only: no sidebar either (the player bar stays for transport).
  const lyricsOnlyNp = $derived(app.view === "now_playing" && !!app.player.current && app.showLyrics && app.lyricsOnly && !app.videoMode && !app.zen);
  // Short windows: the sidebar runs all the way down and the player bar is
  // shortened at the sides, so it sits beside the sidebar (and the queue
  // panel) instead of squeezing the sidebar above it. Without a sidebar the
  // player keeps its full width.
  const noSide = $derived(zen || fullNp || lyricsOnlyNp);
  const keepSide = retainPlayer(() => !app.compact && !noSide);
  const keepBar = retainPlayer(() => !app.compact && showBar);
  const npFloatBar = $derived(showBar && (zen || lyricsOnlyNp));
  const musicDock = $derived(music && !noSide);
  // Keep the five tabs when a narrow workspace cannot fit both columns.
  const musicWide = $derived(music && winW - (rightOpen ? app.rightSidebarW : 0) >= 1120);
  provideWideMusic(() => musicWide);
  const nav = $derived(music ? "wide" : layout.shell.navigation);
  const topNav = $derived(!music && !noSide && nav === "top");
  const topPlayer = $derived(!npFloatBar && playerPos === "top");
  const tight = $derived(!music && showBar && !noSide && !topNav &&
    (playerPos === "inset" || (!playerPos && winH < 660)));
  const shellSlots = $derived(!looksPaused && !noSide && !app.onboarding && app.view !== "server");

  let barHovered = $state(false);
  let tbHovered = $state(false);
  const npAutoHideOn = $derived(!app.compact && app.ready && !app.settingsOpen && npFloatBar && app.playing);
  const npHoldVisible = $derived(
    barHovered || tbHovered || rightOpen || !!app.ctx || !!app.controlMenu || !!audioFx.menu || app.settingsOpen,
  );
  $effect(() => {
    if (!npAutoHideOn) {
      app.npIdle = false;
      return;
    }
    if (npHoldVisible) {
      app.npIdle = false;
      return;
    }
    let timer = 0;
    const arm = (ms: number) => {
      clearTimeout(timer);
      timer = window.setTimeout(() => { app.npIdle = true; }, ms);
    };
    const wake = () => {
      app.npIdle = false;
      arm(3800);
    };
    const onLeave = () => {
      barHovered = false;
      tbHovered = false;
      arm(1600);
    };
    arm(3800);
    window.addEventListener("pointermove", wake, { passive: true });
    window.addEventListener("pointerdown", wake, { passive: true });
    window.addEventListener("keydown", wake, { passive: true });
    window.addEventListener("wheel", wake, { passive: true });
    document.documentElement.addEventListener("mouseleave", onLeave);
    window.addEventListener("blur", onLeave);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("pointermove", wake);
      window.removeEventListener("pointerdown", wake);
      window.removeEventListener("keydown", wake);
      window.removeEventListener("wheel", wake);
      document.documentElement.removeEventListener("mouseleave", onLeave);
      window.removeEventListener("blur", onLeave);
    };
  });
  const desiredW = $derived(nav === "rail" ? 64 : nav === "wide" ? 232 : app.leftSidebarW);
  const leftW = $derived(music ? (musicWide ? 216 : 0) : topNav ? 0 : Math.min(desiredW, Math.max(64, winW - (rightOpen ? 260 : 0) - 340)));
  const rightW = $derived(Math.min(app.rightSidebarW, Math.max(260, winW - leftW - 340)));

  $effect(() => {
    setUiSuspended("sash", resizing !== null);
    return () => setUiSuspended("sash", false);
  });

  let layoutInit = false;
  $effect(() => {
    void app.view;
    void rightOpen;
    void showBar;
    void app.compact;
    if (!layoutInit) { layoutInit = true; return; }
    suspendBackground(260);
  });

  // A side column opens and closes by growing its width, together with the
  // gap to the page, so the page moves along instead of jumping.
  function collapse(node: HTMLElement, { before = false }: { before?: boolean } = {}) {
    const w = node.offsetWidth;
    const gap = parseFloat(getComputedStyle(node.parentElement!).columnGap) || 0;
    // The margin goes on the edge that faces the page.
    const edge = before !== flip ? "left" : "right";
    return {
      duration: 240,
      easing: cubicOut,
      // Glass loses its blur below full opacity (glass/transitions.ts).
      css: (t: number, u: number) => `width:${t * w}px;min-width:0;margin-${edge}:${-u * gap}px;opacity:${glassActive() ? 1 : t};overflow:hidden`,
    };
  }

  function startResize(e: PointerEvent, side: "left" | "right") {
    if (e.button !== 0) return;
    e.preventDefault();
    const startX = e.clientX;
    // Mirrored when a look puts the sidebar on the right.
    const dir = flip ? -1 : 1;
    const startW = side === "left" ? leftW : rightW;
    let latestX = startX;
    let rafId = 0;
    resizing = side;
    document.documentElement.style.cursor = "col-resize";
    const applyWidth = () => {
      rafId = 0;
      if (side === "left") {
        const max = Math.max(64, Math.min(280, winW - (rightOpen ? rightW : 0) - 340));
        app.setLeftSidebarW(Math.min(max, startW + dir * (latestX - startX)));
      } else {
        const max = Math.max(260, Math.min(580, winW - leftW - 340));
        app.setRightSidebarW(Math.min(max, startW + dir * (startX - latestX)));
      }
    };
    const move = (ev: PointerEvent) => {
      latestX = ev.clientX;
      if (!rafId) rafId = requestAnimationFrame(applyWidth);
    };
    const end = () => {
      if (rafId) {
        cancelAnimationFrame(rafId);
        applyWidth();
      }
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", end);
      removeEventListener("pointercancel", end);
      document.documentElement.style.cursor = "";
      resizing = null;
      if (side === "left") app.setLeftSidebarW(app.leftSidebarW, true);
      else app.setRightSidebarW(app.rightSidebarW, true);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", end);
    addEventListener("pointercancel", end);
  }
  let variantHint = $state<"hyperos" | "originos" | "standard" | null>(null);
  let variantChecked = false;
  $effect(() => {
    if (variantChecked || share || mini || app.platform !== "android" || !app.ready) return;
    variantChecked = true;
    void backend().call<{ suggested_variant?: "hyperos" | "originos" | "standard" | null }>("update_state").then((st) => {
      const v = st?.suggested_variant;
      if (v !== "hyperos" && v !== "originos" && v !== "standard") return;
      try {
        if (localStorage.getItem("glyph.variant_hint_dismissed") === v) return;
      } catch {}
      variantHint = v;
    }).catch(() => {});
  });
</script>

<svelte:window bind:innerWidth={winW} bind:innerHeight={winH} />

{#if !mini && !share && (app.ready || error)}<Background blurred={(!app.compact && app.settingsOpen) || app.onboarding} />{/if}
{#if app.ready && !app.compact && coverBackdropMounted}<Lazy load={loadCoverBackdrop} props={{ blurred: app.settingsOpen || app.onboarding }} onfail={() => (coverBackdropMounted = false)} />{/if}

{#if share}
  {#if app.pickSongs}<Lazy load={loadAddShared} />{/if}
  {#if app.nameDialog}<Lazy load={loadNameDialog} />{/if}
{:else if mini}
  {#if app.ready}<Lazy load={loadMiniPlayer} />{:else if error}<p class="mini-err">{error}</p>{/if}
{:else if error}
  <div class="fatal">
    <div class="ftb" class:mac={isMac()} onmousedown={titlebarDown} role="presentation" data-tauri-drag-region>
      <span class="logo"><Logo size={15} mark={false} /></span>
      <span class="sp"></span>
      {#if isTauri() && !isMac() && app.platform !== "android" && app.platform !== "ios"}
        <button class="wb" aria-label={t("window.minimize")} onclick={minimize}><Icon name="minus" size={13} /></button>
        <button class="wb close" aria-label={t("tip.x")} onclick={closeWindow}><Icon name="x" size={13} /></button>
      {/if}
    </div>
    <div class="fbody">
      <ErrorCard title={t("error.start.title")} body={t("error.start.body")} detail={error} code="GX-WEB-005" onretry={() => restartApp()} />
    </div>
  </div>
{:else if app.ready}
  {#if app.compact}
    <svelte:boundary>
      <Lazy load={loadCompact} propagateError />
      {#snippet failed(err, reset)}
        <div class="fbody">
          <ErrorCard title={t("error.start.title")} body={t("error.start.body")} detail={err instanceof Error ? err.message : String(err)} code="GX-WEB-005" onretry={reset} />
        </div>
      {/snippet}
    </svelte:boundary>
  {:else}
    <div class="root" class:noSide class:fullNp class:tight class:flip class:dim={app.settingsOpen || app.onboarding} class:resizing={resizing !== null}
      style:--side-w="{leftW}px" data-skin data-view={app.view} data-navigation={nav} data-player={playerPos}>
      <Titlebar musicNarrow={music && !musicWide} bind:this={titlebar} bind:search hidden={zen && app.npIdle} onhover={(v) => (tbHovered = v)} />
      {#if topNav}<Sidebar horizontal />{/if}
      <div class="body" data-part="workspace" class:with-bar={!musicDock && showBar && !npFloatBar && !topPlayer} class:flip>
        {#if (!music || musicWide) && keepSide() && nav !== "top"}
          <!-- Slides and fades out / in (lyrics only, full Now Playing) instead of popping. -->
          <div class="side" data-part="sidebar-dock" inert={noSide}>
          <Sidebar width={leftW} music={musicWide} onsearch={() => titlebar?.revealSearch()} />
          {#if !nav}
          <div class="sash left" class:on={resizing === "left"} role="separator" aria-orientation="vertical" aria-label={t("window.resize_nav")}
            onpointerdown={(e) => startResize(e, "left")} ondblclick={() => app.setLeftSidebarW(app.leftSidebarW > 64 ? 64 : 210, true)}></div>
          {/if}
          </div>
        {/if}
        <main class="main" data-part="page" class:musicDock class:musicWide class:ink-light={musicDock}>
          {#if shellSlots}<PluginSlot place="shell.top" />{/if}
          <Page />
          {#if musicDock}<Lazy load={loadMusicDock} props={{ wide: musicWide, onsearch: () => titlebar?.revealSearch() }} />{/if}
          {#if shellSlots}<PluginSlot place="shell.bottom" />{/if}
        </main>
        {#if rightOpen}
          <div class="rside" data-part="panel-dock" transition:collapse={{ before: true }}>
          <div class="sash" class:on={resizing === "right"} role="separator" aria-orientation="vertical" aria-label={t("window.resize_panel")}
            onpointerdown={(e) => startResize(e, "right")} ondblclick={() => app.setRightSidebarW(320, true)}></div>
          <aside class="right" style:width="{rightW}px" data-part="side-panel"><Lazy load={loadRightPanel} /></aside>
          </div>
        {/if}
      </div>
      {#if (!music || npFloatBar) && keepBar() && app.player.current}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="barslot"
          data-part="player-dock"
          class:above={topPlayer}
          class:np-float={npFloatBar}
          class:np-hidden={npFloatBar && app.npIdle}
          onpointerenter={() => (barHovered = true)}
          onpointerleave={() => (barHovered = false)}
          inert={!showBar}
        ><PlayerBar above={topPlayer} /></div>
      {/if}
      {#if !music && app.view === "home" && !app.onboarding && !app.splash}
        <Lazy load={loadCoachMark} onfail={() => {}} props={{
          storageKey: "glyph.guide.home_v1",
          delay: 700,
          paused: app.settingsOpen,
          steps: [
            { selector: '[data-guide="search"]', titleKey: "guide.search.title", bodyKey: "guide.search.body", placement: "bottom" },
            { selector: '[data-part="sidebar"] [data-item="library"]', titleKey: "guide.library.title", bodyKey: "guide.library.body", placement: "right" },
            { selector: '[data-part="player-bar"]', titleKey: "guide.bar.title", bodyKey: "guide.bar.body", placement: "top" },
            { selector: '[data-part="sidebar"] button.turn', titleKey: "guide.settings.title", bodyKey: "guide.settings.body", placement: "right" },
          ],
        }} />
      {/if}
      <OfflineBar />
    </div>
    {#if app.settingsOpen}<Lazy load={loadSettingsModal} onfail={() => (app.settingsOpen = false)} />{/if}
  {/if}
  {#if videoMounted}<Lazy load={loadVideoHost} onfail={() => { videoMounted = false; app.videoMode = false; }} />{/if}
  {#if app.embedUrl}
    <iframe title="YouTube" class="embed-away" src={app.embedUrl} hidden={!app.embedVisible} aria-hidden="true" tabindex="-1"
      allow="autoplay; encrypted-media; fullscreen; picture-in-picture" referrerpolicy="no-referrer"></iframe>
  {/if}
  <Overlays />
  <Toasts />
  <TooltipLayer />
  {#if app.outdated}<Lazy load={loadOutdated} />{:else if app.update && app.updatePromptOpen && !app.settingsOpen}<Lazy load={loadUpdatePrompt} onfail={() => (app.updatePromptOpen = false)} />{:else if variantHint && !app.settingsOpen && !app.onboarding}<Lazy load={loadVariantPrompt} props={{ variant: variantHint, onclose: () => (variantHint = null) }} onfail={() => (variantHint = null)} />{/if}
  {#if app.playbackHelp}<Lazy load={loadPlaybackHelp} onfail={() => (app.playbackHelp = false)} />{/if}
{/if}
{#if restarting.on && !share && !mini}<Lazy load={loadRestarting} />{/if}

<style>
  /* Embedded players are only heard, never seen: full size, but left of the window.
     .glyph-embed is the web player's own box (web-player.ts). */
  .embed-away, :global(.glyph-embed) { position: fixed; top: 0; left: -2000px; width: 356px; height: 200px; border: 0; pointer-events: none; }
  .root { position: relative; z-index: 1; height: 100%; display: flex; flex-direction: column; transition: opacity .2s ease-out, filter .18s ease-out; }
  .root.resizing .main, .root.resizing .right, .root.resizing :global(nav.sb) { pointer-events: none; }
  /* Blur the background UI directly so WebView2 never drops backdrop-filter after transitions settle. */
  .root.dim { pointer-events: none; filter: blur(14px) saturate(1.1); }
  .mini-err { margin: 0; padding: 10px 12px; border-radius: 12px; background: #141414; color: var(--text); font-size: calc(11px * var(--k)); }
  .body { flex: 1; min-height: 0; display: flex; gap: var(--gap); padding: 0 var(--gap); }
  .body.with-bar { margin-bottom: calc(-1 * var(--gap)); }
  .side, .rside { flex: none; display: flex; gap: var(--gap); min-height: 0; }
  /* Reserve the final layout immediately. Outgoing docks float over it
     so the lyrics and page grids only need to wrap once. */
  .side, .barslot {
    transition: transform .24s cubic-bezier(.33, 1, .68, 1), opacity .24s ease-out, visibility .24s;
  }
  .root.noSide .side, .root.fullNp .barslot { visibility: hidden; opacity: 0; }
  .root.noSide .side { transform: translateX(-100%); }
  .root.noSide.flip .side { transform: translateX(100%); }
  .root.fullNp .barslot { transform: translateY(100%); }
  .root.fullNp .barslot.above { transform: translateY(-100%); }
  @starting-style {
    .side { transform: translateX(-100%); opacity: 0; }
    .root.flip .side { transform: translateX(100%); }
    .barslot { transform: translateY(100%); opacity: 0; }
    .barslot.above { transform: translateY(-100%); }
  }
  /* Glass loses its blur below full opacity: the docks only slide, past the gap. */
  :global(html.liquid-glass) .side, :global(html.liquid-glass) .barslot { opacity: 1; }
  :global(html.liquid-glass) .root.noSide .side { opacity: 1; transform: translateX(calc(-100% - 2 * var(--gap))); }
  :global(html.liquid-glass) .root.noSide.flip .side { transform: translateX(calc(100% + 2 * var(--gap))); }
  :global(html.liquid-glass) .root.fullNp .barslot { opacity: 1; }
  @starting-style {
    :global(html.liquid-glass) .side { opacity: 1; transform: translateX(calc(-100% - 2 * var(--gap))); }
    :global(html.liquid-glass) .root.flip .side { transform: translateX(calc(100% + 2 * var(--gap))); }
    :global(html.liquid-glass) .barslot { opacity: 1; }
  }
  .root.noSide .body { position: relative; }
  .root.noSide .side { position: absolute; top: 0; bottom: 0; left: var(--gap); z-index: 2; pointer-events: none; }
  .root.noSide.flip .side { left: auto; right: var(--gap); }
  .root.fullNp .barslot { position: absolute; inset: auto 0 0; z-index: 16; pointer-events: none; }
  .root.fullNp .barslot.above { top: var(--titlebar-h); bottom: auto; }
  .side { justify-content: flex-end; }
  .body.flip .side, .body.flip .rside { flex-direction: row-reverse; }
  .side > :global(nav) { padding-bottom: calc(12px + var(--gap)); }
  .main { position: relative; flex: 1; min-width: 0; height: 100%; display: flex; flex-direction: column; }
  .main > :global([data-part="page-frame"]) { flex: 1; min-height: 0; }
  .main > :global([data-part="plugin-slot"]) { flex: none; max-height: min(96px, 14vh); overflow-y: auto; }
  .right { flex: none; width: 320px; height: 100%; padding: var(--gap) 0 var(--gap); overflow: hidden; }
  .sash { position: relative; flex: none; width: 10px; margin: 12px -10px; z-index: 20; cursor: col-resize; touch-action: none; }
  .sash.left { margin: 12px -5px 12px -15px; }
  .body.flip { flex-direction: row-reverse; }
  .body.flip .sash.left { margin: 12px -15px 12px -5px; }
  .sash::after { content: ""; position: absolute; top: 50%; left: 50%; width: 2px; height: 36px; border-radius: 2px; background: rgba(255, 255, 255, .24); opacity: 0; transform: translate(-50%, -50%) scaleY(.75); transition: opacity .15s ease-out, transform .15s ease-out, background-color .15s ease-out, height .15s ease-out; }
  .sash:hover::after, .sash.on::after { opacity: 1; transform: translate(-50%, -50%) scaleY(1); }
  .sash.on::after { height: 56px; background: var(--accent); }
  .barslot { flex: none; padding: var(--gap); }
  .root > :global([data-part="titlebar"]) { order: -2; }
  .barslot.above { order: -1; position: relative; z-index: 16; }
  .barslot.np-float {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 15;
    transition: transform .38s cubic-bezier(.22, 1, .36, 1), opacity .28s ease-out;
  }
  .barslot.np-float.np-hidden {
    transform: translateY(calc(100% + 24px));
    opacity: 0;
    pointer-events: none;
  }
  /* Short windows: only the sidebar reaches the bottom and only the player's
     sidebar side is shortened, so the bar sits beside it. The page and the
     queue still stop above the player, like in a tall window. */
  .root.tight .body.with-bar { margin-bottom: calc(-1 * (var(--player-h) + 2 * var(--gap))); }
  .root.tight .main { padding-bottom: calc(var(--player-h) + 2 * var(--gap)); }
  .root.tight .rside { margin-bottom: calc(var(--player-h) + var(--gap)); }
  .root.tight .barslot { margin-left: calc(var(--side-w) + var(--gap)); }
  .root.tight.flip .barslot { margin-left: 0; margin-right: calc(var(--side-w) + var(--gap)); }

  .fatal { position: relative; z-index: 1; height: 100%; display: flex; flex-direction: column; }
  .ftb { flex: none; height: var(--titlebar-h); padding: 0 8px 0 18px; display: flex; align-items: center; gap: 4px; }
  .ftb.mac { padding-left: 84px; }
  .ftb .logo { display: inline-flex; align-items: center; }
  .ftb .sp { flex: 1; }
  .ftb .wb { width: 34px; height: 28px; border-radius: 6px; display: grid; place-items: center; color: var(--dim); transition: background-color .12s, color .12s; }
  .ftb .wb:hover { background: rgba(255, 255, 255, .08); color: var(--text); }
  .ftb .wb.close:hover { background: #c42b1c; color: #fff; }
  .fbody { flex: 1; min-width: 0; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr); place-items: center; padding: 16px; }
</style>

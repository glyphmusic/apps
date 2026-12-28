<script lang="ts">
  import { artistLine } from "../state/track-artists.svelte";
  import { layout } from "../layout.svelte";
  import { homeSections } from "../pages/home/sections.svelte";
  // Phone layout (compact.rs, ui/mod.rs compact branches): header per tab
  // (picture + title), a back bar on inner pages (title + play fade in once
  // the big heading scrolled away), the page edge to edge, the mini player
  // and the tab bar at the bottom. Now Playing is a sheet; lyrics, queue,
  // Connect, the profile drawer and settings sit on top.
  import { fade, scale, slide } from "svelte/transition";
  import { popupMotion } from "../glass/popup.svelte";
  import { isRevisit } from "../revisit";
  import { onMount, tick, untrack } from "svelte";
  import { app } from "../state.svelte";
  import { retainPlayer } from "../player-retention.svelte";
  import { listId, trackKey } from "../api/types";
  import { onWeb } from "../web";
  import { openInstallSheet, pwa } from "../pwa.svelte";
  import { unreadCount } from "../notifications.svelte";
  import { titleHidden, titleMenu } from "../shell/indicators.svelte";
  import { jam } from "../jam.svelte";
  import { fx, press } from "../ui.svelte";
  import { t, tf } from "../i18n.svelte";
  import { playListTracks, playingFrom } from "../pages/lists/actions";
  import { checkScope, sheetPosition } from "../pages/lists/doctor-position";
  import PlayGlyph from "../components/PlayGlyph.svelte";
  import Cover, { warmCovers } from "../components/Cover.svelte";
  import { ensureCoverPalette } from "./cover-palette.svelte";
  import Icon from "../components/Icon.svelte";
  import { sideRight } from "../layout.svelte";
  import Header from "./Header.svelte";
  import IconAction from "./IconAction.svelte";
  import ProfileAvatar from "../pages/profile/Avatar.svelte";
  import VerifiedBadge from "../pages/lists/VerifiedBadge.svelte";
  import TabBar from "./TabBar.svelte";
  import { glassActive, liquid } from "../glass/glass.svelte";
  import MiniBar from "./MiniBar.svelte";
  import CoachMark from "../components/CoachMark.svelte";
  import OfflineBar from "../shell/OfflineBar.svelte";
  import StatusStrip from "../shell/StatusStrip.svelte";
  import OfflineSheet from "./OfflineSheet.svelte";
  import { offline } from "../offline.svelte";
  import Drawer from "./Drawer.svelte";
  import PhoneLibrary from "./PhoneLibrary.svelte";
  import PhoneListView from "./PhoneListView.svelte";
  import PhoneSectionView from "./PhoneSectionView.svelte";
  import PhoneSearch from "./PhoneSearch.svelte";
  import ImagePreview from "../components/ImagePreview.svelte";
  import NowPlayingSheet from "./NowPlayingSheet.svelte";
  import LyricsView from "./LyricsView.svelte";
  import VideoPickerSheet from "./VideoPickerSheet.svelte";
  import SongCreditsSheet from "./SongCreditsSheet.svelte";
  import BottomSheet from "./BottomSheet.svelte";
  import SettingsScreen from "./SettingsScreen.svelte";
  import ShareSheet from "./ShareSheet.svelte";
  import { pl } from "../settings/plugins-state.svelte";
  import Page from "../shell/Page.svelte";
  import OverlayScrollbar from "../shell/OverlayScrollbar.svelte";
  import { installCompactLongPress, phone, quietWhileMoving } from "./cstate.svelte";
  import { ARM, pull, pullRefresh } from "./pull-refresh.svelte";
  import { restoreScrollPosition } from "../state/list-nav.svelte";
  import { admin, ADMIN_TITLES } from "../admin/admin.svelte";
  import { statsState } from "../pages/stats/stats.svelte";
  // The drawer's "Server" entry is ready before the drawer opens.
  $effect(() => admin.check(app.account?.handle, app.backendState.kind === "ready"));

  onMount(() => installCompactLongPress());

  const glassDock = $derived(glassActive());
  const mini = popupMotion();
  const showMini = $derived(!!app.player.current && (!glassDock || mini.visible));

  // Building the bar on the first tap cost the frames its animation starts
  // with. Build it while the phone is idle and keep it folded without a box.
  let miniWarm = $state(false);
  $effect(() => {
    if (miniWarm || !glassDock || side || !app.player.current) return;
    if (typeof requestIdleCallback !== "function") {
      const id = setTimeout(() => (miniWarm = true), 1500);
      return () => clearTimeout(id);
    }
    const id = requestIdleCallback(() => (miniWarm = true), { timeout: 4000 });
    return () => cancelIdleCallback(id);
  });

  // Only the parts that move get the two values. Inherited from the wrapper
  // they made the browser restyle the whole bar in every frame.
  let miniEl = $state<HTMLElement>();
  $effect(() => {
    if (!miniEl) return;
    const inset = Math.max(0, 1 - mini.width);
    const fold = String(inset), reveal = String(mini.content);
    // Shorten the material and the tint. A clip on the bar would turn its blur off.
    for (const el of miniEl.querySelectorAll<HTMLElement>('[data-part="mini-bar"], .tint')) {
      el.style.setProperty("--rg-inset", inset ? `0 0 0 calc((100% - 64px) * ${inset})` : "");
      el.style.setProperty("--rg-round", inset ? `${22 + inset * 10}px` : "");
    }
    for (const el of miniEl.querySelectorAll<HTMLElement>(".open, .tx, .acts, .prog, .in .cv")) {
      el.style.setProperty("--mini-fold", fold);
      el.style.setProperty("--mini-reveal", reveal);
    }
  });

  function setMini(open: boolean) {
    if (!fx.reduce) quietWhileMoving(open ? 690 : 600);
    mini.set(open);
  }

  function foldMini(dy: number, close?: boolean) {
    if (close !== undefined) setMini(!close);
    else mini.pull(Math.min(.88, dy / 80));
  }

  const keepPlayer = retainPlayer(() => phone.npOpen || phone.npRise > 0 || phone.npMounted);
  // Keep the current song's controls ready on Android. Rebuilding the icon
  // masks and measuring the layout inside pointerdown delays the click.
  let preparedTrack = $state<string | null>(null);
  const warmTrack = $derived(app.platform === "android" &&
    !app.onboarding && !app.videoMode && !fx.reduce && !app.config.storage.data_saver &&
    app.player.current ? trackKey(app.player.current) : null);
  $effect(() => {
    if (!warmTrack || typeof requestIdleCallback !== "function") return;
    const key = warmTrack;
    const idle = requestIdleCallback(() => { preparedTrack = key; }, { timeout: 500 });
    return () => {
      cancelIdleCallback(idle);
      preparedTrack = null;
    };
  });

  // Now Playing from shared code (shortcuts, menus) opens the sheet instead.
  $effect(() => {
    if (app.view === "now_playing") {
      app.back();
      if (app.player.current) phone.npOpen = true;
    }
  });
  $effect(() => { if (!app.player.current) { phone.npOpen = false; phone.lyricsOpen = false; phone.videoPickerOpen = false; app.videoMode = false; } });
  $effect(() => { if (!app.settingsOpen) phone.settingsInPage = false; });
  $effect(() => {
    if (phone.songCredits && (!phone.npOpen || phone.songCredits.track.id !== app.player.current?.id ||
        phone.songCredits.track.source !== app.player.current?.source)) phone.songCredits = null;
  });
  // The next songs' covers are ready before the queue or Now Playing opens,
  // so those sheets slide in without loading pictures on the way.
  $effect(() => {
    const next = app.upcoming(15).map((u) => u.track);
    const cur = app.player.current;
    if (cur && app.npBgMode !== "off") ensureCoverPalette(cur);
    const t = setTimeout(() => warmCovers(cur ? [cur, ...next] : next), 600);
    return () => clearTimeout(t);
  });
  // Leaving the phone layout (window made wide) closes the share menu.
  $effect(() => () => { app.shareSheet = null; });
  // Navigating away from the sheet ("Go to album" in its menu) closes it.
  let lastView = app.view;
  $effect(() => { const v = app.view; if (v !== lastView && v !== "now_playing") phone.npOpen = false; lastView = v; });

  // Library search (the header's search button grows into a bar).
  let libSearchEl: HTMLInputElement | undefined = $state();
  async function openLibSearch() {
    phone.libSearch = true;
    await tick();
    libSearchEl?.focus();
  }
  function closeLibSearch() { phone.libSearch = false; phone.libQuery = ""; }
  // Leaving the library closes its search.
  $effect(() => { if (app.view !== "library") untrack(() => { if (phone.libSearch) closeLibSearch(); }); });
  // Phone turned sideways: a side rail (tabs + mini player) on the left and
  // the page on the right, like a tablet, instead of bars at the bottom.
  let winW = $state(innerWidth);
  let winH = $state(innerHeight);
  const side = $derived(winW > winH && winW >= 560);
  $effect(() => { if (side) phone.bottomH = 0; });
  $effect(() => {
    if (side || !glassDock || !app.player.current) mini.set(false, true);
  });
  $effect(() => {
    void app.view;
    void phone.npOpen;
    return () => { phone.coverPreview = null; };
  });
  const tabView = $derived(app.view === "new" || app.view === "radio" || app.view === "home" || app.view === "search" || app.view === "library");
  const ownList = $derived(app.view === "list");
  import { ruleTracks, smart } from "../smart-library.svelte";
  const ownSection = $derived(app.view === "section" && !!app.section);
  let mainEl: HTMLElement | undefined = $state();
  let barEl: HTMLElement | undefined = $state();
  let scrollTop = $state(0);
  let barBgK = $state(0);
  let titleK = $state(0);
  /** Bar title rises in from below like a lift as the page title scrolls away. */
  const lift = (k: number) => (k >= 1 ? undefined : `translateY(${((1 - k) * 18).toFixed(1)}px)`);
  let playK = $state(0);
  const viewKey = $derived(app.view + (app.openList ? listId(app.openList) : "") + app.openArtist + (app.openProfile ?? "") + (app.section?.title ?? "") + (app.openPlugin ?? "") + (app.view === "stats" ? (statsState.recap ?? "") : ""));
  const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

  function syncBar(top = mainEl?.scrollTop ?? 0) {
    if (!mainEl || !barEl) {
      barBgK = 0; titleK = 0; playK = 0;
      return;
    }
    const cutoff = barEl.getBoundingClientRect().bottom;
    const titleEl = mainEl.querySelector<HTMLElement>(".lv .head h1, .ap .hero .name, .name.mob .handle, .sv .head h1, .desk h1.hd, .rc h1.hd, .pg .hero h1.title");
    const playEl = mainEl.querySelector<HTMLElement>(".lv .head .play, .ap .mob-acts .rp, .sv .head .play");
    const noArtList = ownList && !!mainEl.querySelector(".lv .head.no-art");
    const effTop = ownList ? Math.max(0, top - phone.listRevealH) : top;
    // Artist pages, profiles and lists with a big picture: the bar turns dark
    // only when the title comes up to it, so the photo / banner stays visible.
    // Lists without cover art (Liked Songs, Downloads, Recent) start with their
    // header right below the bar, so the bar turns dark right away on scroll.
    barBgK = noArtList
      ? clamp01(effTop / 24)
      : app.view === "profile"
        ? (titleEl ? clamp01((cutoff + 12 - titleEl.getBoundingClientRect().top) / 48) : clamp01((top - 120) / 48))
        : app.view === "artist" || ownList || ownSection
          ? (titleEl ? clamp01((cutoff + 36 - titleEl.getBoundingClientRect().top) / 48) : clamp01((effTop - 180) / 48))
          : clamp01(top / 24);
    titleK = titleEl ? clamp01((cutoff - titleEl.getBoundingClientRect().bottom) / 24) : clamp01((effTop - 20) / 36);
    // Keep the bar play button hidden until the inline play button scrolls out of view.
    playK = playEl ? clamp01((cutoff - playEl.getBoundingClientRect().bottom) / 20) : 0;
  }

  $effect(() => {
    void viewKey;
    return untrack(() => {
      if (!ownList) {
        phone.listRevealH = 0;
        const target = app.consumePendingScroll();
        if (mainEl && target != null && target > 0) {
          return restoreScrollPosition(mainEl, target, (top) => {
            scrollTop = top;
            phone.scroll = top;
            syncBar(top);
          });
        }
        scrollTop = 0;
        phone.scroll = 0;
        mainEl?.scrollTo(0, 0);
        syncBar(0);
      }
    });
  });
  $effect(() => {
    void barTracks.length;
    void app.view;
    void viewKey;
    void phone.listRevealH;
    void phone.profileHandle;
    untrack(() => syncBar());
  });
  // One update per frame, read in one go: scroll events can come faster
  // than frames on Android, and each one used to restyle the page.
  let scrollRaf = 0;
  // Pull to refresh on Home. The page keeps its shift a moment after it is
  // back at 0, so the glide back is not cut short.
  let pulled = $state(false);
  $effect(() => {
    if (pull.y > 0) { pulled = true; return; }
    const id = setTimeout(() => (pulled = false), 380);
    return () => clearTimeout(id);
  });
  const pullK = $derived(Math.min(1, pull.y / ARM));
  function onScroll() {
    if (scrollRaf) return;
    scrollRaf = requestAnimationFrame(() => {
      scrollRaf = 0;
      const top = mainEl?.scrollTop ?? 0;
      scrollTop = top;
      phone.scroll = top;
      syncBar(top);
    });
  }
  // The bar of the tab pages and plain pages turns dark as the page scrolls
  // under it; its status-bar part with it, so no lighter strip stays above.
  const topK = $derived(tabView ? clamp01(scrollTop / 24) : barBgK);
  onMount(() => {
    const onResize = () => syncBar();
    addEventListener("resize", onResize);
    return () => { removeEventListener("resize", onResize); cancelAnimationFrame(scrollRaf); };
  });
  function back() {
    if (app.view === "stats" && statsState.recap) { statsState.recap = null; return; }
    if (app.view === "server" && admin.back()) return;
    if (!app.history.length) app.navigate("home"); else app.back();
  }
  const barAlwaysTitled = $derived(
    app.view === "server" ||
    app.view === "taste" ||
    app.view === "local" ||
    app.view === "releases" ||
    app.view === "similar" ||
    app.view === "notifications" ||
    app.view === "plugin" ||
    (app.view === "stats" && !statsState.recap),
  );
  const barTitle = $derived(
    app.view === "list" && app.openList ? app.listTitle(app.openList)
    : app.view === "section" ? app.section?.title ?? ""
    : app.view === "stats" ? (statsState.recap ? tf("recap.title", { year: statsState.recap }) : t("stats.title"))
    : app.view === "taste" ? t("taste.title")
    : app.view === "local" ? t("local.title")
    : app.view === "notifications" ? t("notif.title")
    : app.view === "plugin" ? ((pl.ui.views ?? []).find((v) => v.id === app.openPlugin)?.title || t("plugins.view.title"))
    : app.view === "server" ? t(ADMIN_TITLES[admin.sub])
    : app.view === "artist" ? app.openArtist ?? ""
    : app.view === "profile" ? (app.openProfile ? `@${app.openProfile}` : "")
    : app.view === "releases" || app.view === "similar" ? `${app.openArtist} · ${t(app.view === "releases" ? "artist.albums" : "artist.similar")}`
    : "",
  );
  const profileBarAvatar = $derived(
    app.view === "profile" && app.openProfile
      ? (phone.profileHandle?.toLowerCase() === app.openProfile.toLowerCase()
          ? phone.profileAvatar
          : app.account?.handle?.toLowerCase() === app.openProfile.toLowerCase()
            ? (app.account?.avatar ?? null)
            : null)
      : null,
  );
  const artistMenuTrack = $derived(app.view === "artist" && app.openArtist ? (app.artists[app.openArtist.toLowerCase()]?.tracks[0] ?? null) : null);
  const barArtistVerified = $derived.by(() => {
    if (app.view !== "artist" || !app.openArtist) return false;
    const info = app.artists[app.openArtist.toLowerCase()]?.info;
    return info && typeof info.verified === "boolean" ? info.verified : app.isVerifiedArtist(app.openArtist);
  });
  const barTracks = $derived.by(() => {
    if (app.view === "list" && app.openList) return app.listTracks(app.openList);
    if (app.view === "section" && app.section) {
      const rule = app.section.smartRule && smart.rules.find((r) => r.id === app.section?.smartRule);
      return rule ? ruleTracks(rule) : app.section.tracks;
    }
    if (app.view === "artist" && app.openArtist) return app.artists[app.openArtist.toLowerCase()]?.tracks ?? [];
    return [];
  });
  const resumeCheck = $derived(ownList && app.openList?.kind === "playlist" && barTracks.length &&
    sheetPosition(checkScope(app.config.server_url, app.account?.handle, app.openList.id)) ? app.openList.id : null);
  const barPlayable = $derived(barTracks.some((x) => app.allowed(x)));
  const barHere = $derived.by(() => {
    if (!app.player.current) return false;
    if (app.view === "artist" && app.openArtist && app.player.current.artist.toLowerCase() === app.openArtist.toLowerCase()) return true;
    return playingFrom(barTracks);
  });
  const barPlaying = $derived(barHere && app.playing);
  const barLoading = $derived(barHere && app.loading);
  function playBar() {
    const ctx = app.view === "list" && app.openList ? app.listTitle(app.openList) : app.view === "section" ? app.section?.title : app.openArtist ?? undefined;
    playListTracks(barTracks, ctx, barHere);
  }
  const connectActive = $derived(app.devices.some((d) => d.active && d.kind !== "this") || app.jamOpen || jam.state != null);
  const hideShell = $derived(!!(app.nameDialog && !app.nameDialog.rename && !app.nameDialog.eqPreset));

  // Standalone PWA (especially iPhone): left-edge swipe right acts as native back on inner pages.
  onMount(() => {
    let startX = 0, startY = 0, tracking = false;
    const onTouchStart = (e: TouchEvent) => {
      if (phone.coverPreview || phone.profilePreview || !pwa.standalone || tabView || phone.npOpen || phone.drawerOpen || phone.lyricsOpen || app.settingsOpen || app.showQueue || app.showDevices || app.shareSheet || app.feedbackOpen || app.playlistCheckId || app.addSongsOpen || app.timelinePlays || app.artistAbout || app.chartCard || pwa.sheetOpen) return;
      if (e.touches.length !== 1) return;
      if ((e.target as Element | null)?.closest?.("[data-part='mini-bar']")) return;
      const t = e.touches[0];
      if (t.clientX > 28) return;
      startX = t.clientX;
      startY = t.clientY;
      tracking = true;
    };
    const onTouchEnd = (e: TouchEvent) => {
      if (!tracking) return;
      tracking = false;
      const t = e.changedTouches[0];
      if (!t) return;
      const dx = t.clientX - startX;
      const dy = Math.abs(t.clientY - startY);
      if (dx > 68 && dx > dy * 1.4) back();
    };
    const onTouchCancel = () => { tracking = false; };
    window.addEventListener("touchstart", onTouchStart, { passive: true });
    window.addEventListener("touchend", onTouchEnd, { passive: true });
    window.addEventListener("touchcancel", onTouchCancel, { passive: true });
    return () => {
      window.removeEventListener("touchstart", onTouchStart);
      window.removeEventListener("touchend", onTouchEnd);
      window.removeEventListener("touchcancel", onTouchCancel);
    };
  });
</script>

{#snippet barPlayBtn()}
  {#if barPlayable}
    <button
      class="bar-play"
      class:nudge={!barPlaying && !barLoading}
      use:press
      style:opacity={playK}
      style:pointer-events={playK > 0.2 ? "auto" : "none"}
      tabindex={playK > 0.2 ? 0 : -1}
      onclick={playBar}
      aria-label={t(barPlaying ? "common.pause" : "common.play")}
    >
      <PlayGlyph loading={barLoading} playing={barPlaying} size={15} button={34} />
    </button>
  {/if}
{/snippet}

<svelte:window bind:innerWidth={winW} bind:innerHeight={winH} />

<div
  class="phone"
  class:side
  data-skin data-view={app.view} data-mobile={layout.shell.mobile}
  class:under={phone.npMounted || hideShell}
  style:pointer-events={hideShell ? "none" : undefined}
  style:opacity={hideShell ? 0 : 1}
>
  {#if side}
    <aside class="rail" data-part="side-rail">
      <TabBar vertical />
      <span class="rsp"></span>
      {#if app.player.current}<div transition:slide={{ duration: 200 }}><MiniBar stacked prepare={keepPlayer.prepare} /></div>{/if}
      <div class="roff"><OfflineBar phone /></div>
    </aside>
  {/if}
  <div class="pane" data-part="mobile-pane">
  {#if app.view !== "artist" && app.view !== "profile" && !ownList && !ownSection}
  <div class="top" data-part="mobile-header" style:background="rgba(10, 10, 10, {topK})">
  {#if app.view === "home"}
    <Header title={homeSections.visible.includes("greeting") ? t("home.greeting") : undefined}>
      {#snippet actions()}
        {#if onWeb() && !pwa.installed && !titleHidden.install}
          <span transition:scale={{ duration: 150, start: 0.85 }}><IconAction name="download" label={t("web.install_app")} onclick={openInstallSheet} oncontextmenu={(e) => titleMenu(e, "install", t("web.install_app"))} /></span>
        {/if}
        {#if app.config.notifications?.bell !== false && !titleHidden.notifications}
          <span class="mob-bell">
            <IconAction name="bell" label={t("notif.title")} onclick={() => app.navigate("notifications")} oncontextmenu={(e) => titleMenu(e, "notifications", t("notif.title"))} />
            {#if unreadCount() > 0}<span class="mob-ndot" aria-hidden="true"></span>{/if}
          </span>
        {/if}
        <span data-guide="mobile-devices"><IconAction name="monitor-speaker" label={t("connect.title")} color={connectActive ? "var(--accent)" : undefined} onclick={() => { app.showQueue = false; app.showDevices = true; }} /></span>
      {/snippet}
    </Header>
  {:else if app.view === "new" || app.view === "radio"}
    <Header title={t("nav." + app.view)} />
  {:else if app.view === "search"}<PhoneSearch part="bar" />
  {:else if app.view === "library"}
    <div class="lhd" class:right={sideRight()}>
      <Header title={t("nav.library")} titleGone={phone.libSearch}>
        {#snippet actions()}
          <span class="lacts" class:gone={phone.libSearch}>
            <span class="lsp"></span>
            <IconAction name="plus" label={t("library.create")} onclick={(e) => { app.closeMenus(); app.controlMenu = { menu: "create", x: e.clientX, y: e.clientY }; }} />
          </span>
        {/snippet}
      </Header>
      <!-- Same as the settings search: the button grows into a bar up to the profile picture. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="lsbar" class:open={phone.libSearch} onclick={() => { if (!phone.libSearch) openLibSearch(); }}>
        <span class="lsi"><Icon name="search" size={20} color={phone.libSearch ? "rgba(255,255,255,.55)" : "#fff"} /></span>
        <input bind:this={libSearchEl} bind:value={phone.libQuery} tabindex={phone.libSearch ? 0 : -1} placeholder={t("library.search")} spellcheck="false" autocomplete="off" aria-label={t("library.search")} enterkeyhint="search" onkeydown={(e) => { if (e.key === "Enter") libSearchEl?.blur(); }} />
        {#if phone.libSearch}<button class="lsx" transition:fade={{ duration: 140 }} onclick={(e) => { e.stopPropagation(); closeLibSearch(); }} aria-label={t("share_in.close")}><Icon name="x" size={18} color="rgba(255,255,255,.7)" /></button>{/if}
      </div>
    </div>
  {:else}
    <div class="backbar" class:titled={barAlwaysTitled} bind:this={barEl}>
      <IconAction name="arrow-left" onclick={back} />
      <span class="bt"><span class="bti trunc" style:opacity={barAlwaysTitled ? 1 : titleK} style:transform={barAlwaysTitled ? undefined : lift(titleK)}>{barTitle}</span></span>
      {@render barPlayBtn()}
      {#if app.view === "server" && admin.me}
        <span class="admin-role trunc">{admin.me.owner ? t("admin.role.owner") : tf("admin.role.admin", { handle: admin.me.handle ?? "" })}</span>
        <IconAction name="refresh-cw" label={t("admin.refresh")} onclick={() => admin.reload++} />
      {/if}
    </div>
  {/if}
  </div>
  {:else if app.view === "artist" || app.view === "profile"}
    <!-- Over the photo (artist) or banner (profile): round back button, the
         name comes up in the bar once the page title scrolls under it. -->
    <div class="backbar over artist" bind:this={barEl} style:background="rgba(10, 10, 10, {barBgK})">
      <span class="pill-ic" style:--bar-k={barBgK}>
        <IconAction name="arrow-left" onclick={back} />
      </span>
      <span class="bt">
        <span class="bti" class:prof={app.view === "profile"} class:art={app.view === "artist"} style:opacity={titleK} style:transform={lift(titleK)}>
          {#if app.view === "profile"}
            <ProfileAvatar src={profileBarAvatar} size={28} flat />
            <span class="trunc">{barTitle}</span>
          {:else}
            <span class="trunc">{barTitle}</span>
            {#if barArtistVerified}<VerifiedBadge size={15} />{/if}
          {/if}
        </span>
      </span>
      {#if app.view === "artist"}
        {@render barPlayBtn()}
        <span class="pill-ic" style:--bar-k={barBgK}>
          <IconAction name="ellipsis-vertical" onclick={(e) => app.openCtx({ x: e.clientX, y: e.clientY, track: artistMenuTrack, artist: app.openArtist })} />
        </span>
      {/if}
    </div>
  {:else}
    <div class="backbar over" bind:this={barEl} style:background="rgba(10, 10, 10, {barBgK})">
      <IconAction name="arrow-left" onclick={back} />
      <span class="bt"><span class="bti trunc" style:opacity={titleK} style:transform={lift(titleK)}>{barTitle}</span></span>
      {#if resumeCheck && playK > 0}
        <span style:opacity={playK} inert={playK < 0.2}>
          <IconAction name="activity" label={t("doctor.title")} onclick={() => app.playlistCheckId = resumeCheck} />
        </span>
      {/if}
      {@render barPlayBtn()}
      {#if app.openList}
        <IconAction name="ellipsis-vertical" label={t("ctx.more")} onclick={(e) => app.openCtx({ x: e.clientX, y: e.clientY, track: barTracks[0] ?? null, list: app.openList! })} />
      {/if}
    </div>
  {/if}

  <main
    class="main scroll" data-part="page"
    class:pull-page={app.view === "home" || ownList}
    id="main-scroll"
    data-scroll-inset={ownList ? phone.listRevealH : undefined}
    bind:this={mainEl}
    onscroll={onScroll}
    use:pullRefresh={{ enabled: app.view === "home", refresh: () => app.loadHome() }}
  >
    {#if app.view === "home" && pulled}
      <div class="ptr-at"><div class="ptr" class:busy={pull.busy} class:live={pull.dragging} aria-hidden="true" style:opacity={pull.busy ? 1 : pullK} style:transform="translateY({pull.y - 44}px)">
        <span class="ptr-ic" style:transform={pull.busy ? undefined : `rotate(${pullK * 270}deg)`}><Icon name="refresh-cw" size={18} color={pullK >= 1 || pull.busy ? "#fff" : "rgba(255,255,255,.7)"} /></span>
      </div></div>
    {/if}
    <div class="pull-body" class:live={pull.dragging} style:transform={app.view === "home" && pulled ? `translateY(${pull.y}px)` : undefined}>
    {#key viewKey}
      <div in:fade={{ duration: 180 }} class:revisit={isRevisit(viewKey)}>
        {#if app.view === "library"}<PhoneLibrary />
        {:else if ownList}<PhoneListView />
        {:else if ownSection}<PhoneSectionView />
        {:else if app.view === "search" && !app.searchQuery.trim()}<div class="pad"><PhoneSearch part="recent" /></div>
        {:else}<div class="desk"><Page /></div>{/if}
      </div>
    {/key}
    </div>
    <div class="tail" class:with-mini={showMini}></div>
  </main>
  {#if ownList || ownSection}
    <OverlayScrollbar
      el={mainEl}
      compact
      minScroll={ownList ? phone.listRevealH : 0}
      top="calc(56px + var(--safe-top, env(safe-area-inset-top, 0px)))"
      bottom={side ? 16 : phone.bottomH + 10}
    />
  {/if}
  </div>

  {#if !side}
  {@const tabsFirst = !glassDock && layout.shell.mobile === "tabs-first"}
  {#snippet tabs()}<div data-guide="mobile-tabs"><TabBar /></div>{/snippet}
  <div class="bottom" data-part="mobile-dock" class:tabsFirst class:has-mini={showMini} bind:offsetHeight={phone.bottomH}>
    <StatusStrip />
    {#if glassDock}
      {#if app.player.current && (showMini || miniWarm)}
        {@const inset = Math.max(0, 1 - mini.width)}
        <div class="glass-mini" bind:this={miniEl} class:asleep={!showMini} inert={!mini.open || mini.lift < .5} style:opacity={mini.presence}
          class:forming={inset > 0 || mini.content < 1}
          style:transform="translateY({(1 - mini.lift) * 71}px) scale({1 + Math.max(0, mini.width - 1) * .55})">
          <MiniBar asleep={!showMini} prepare={keepPlayer.prepare} fold={foldMini} />
        </div>
      {/if}
      <div class="glass-dock">
        {#if mini.fuse > 0}
          <span class="join" aria-hidden="true" style:opacity={Math.min(1, mini.fuse / 8)}
            style:transform="scale({mini.fuse / 22}, {mini.lift})"></span>
        {/if}
        {@render tabs()}
        {#if app.player.current}
          {@const track = app.player.current}
          <button class="music" style:--presence={mini.presence} data-part="mini-toggle" use:liquid aria-expanded={mini.open}
            aria-label={mini.open ? t("ctl.mini.close") : [t("ctl.mini"), track.title, artistLine(track)].join(", ")}
            onclick={() => setMini(!mini.open)}>
            <Cover {track} size={52} round />
            <span class="collapse"><Icon name="chevron-down" size={26} color="#fff" /></span>
          </button>
        {/if}
      </div>
    {:else}
      {#if tabsFirst}{@render tabs()}{/if}
      {#if app.player.current}<div transition:slide={{ duration: fx.reduce ? 0 : 200 }}><MiniBar prepare={keepPlayer.prepare} /></div>{/if}
      {#if !tabsFirst}{@render tabs()}{/if}
    {/if}
    <div class="offrow"><OfflineBar phone /></div>
  </div>
  {/if}
</div>
{#if app.view === "home" && !app.onboarding && !app.splash}
  <CoachMark
    storageKey="glyph.guide.mobile_v1"
    delay={750}
    paused={phone.npOpen || phone.drawerOpen || phone.lyricsOpen || app.settingsOpen || app.showDevices || app.showQueue}
    steps={[
      { selector: '[data-guide="mobile-drawer"]', titleKey: "guide.mobile.drawer.title", bodyKey: sideRight() ? "guide.mobile.drawer.body_right" : "guide.mobile.drawer.body", placement: "bottom" },
      { selector: '[data-guide="mobile-devices"]', titleKey: "guide.mobile.devices.title", bodyKey: "guide.mobile.devices.body", placement: "bottom" },
      { selector: '[data-part="mini-bar"]', titleKey: "guide.mobile.bar.title", bodyKey: "guide.mobile.bar.body", placement: "top" },
      { selector: '[data-guide="mobile-tabs"]', titleKey: "guide.mobile.nav.title", bodyKey: "guide.mobile.nav.body", placement: "top" },
    ]}
  />
{/if}

{#if phone.coverPreview}
  <ImagePreview {...phone.coverPreview} close={() => (phone.coverPreview = null)} />
{/if}

<div class="compact-overlays" class:hidden={hideShell} class:covered={phone.npMounted}>
  {#if (keepPlayer() || (preparedTrack && preparedTrack === warmTrack)) && app.player.current}
    <NowPlayingSheet standby={!keepPlayer()} />
  {/if}
  {#if phone.lyricsOpen && app.player.current}<LyricsView />{/if}
  {#if phone.videoPickerOpen && app.player.current}<VideoPickerSheet />{/if}
  {#if phone.songCredits}<SongCreditsSheet {...phone.songCredits} />{/if}
  {#if app.showQueue || app.showDevices}<BottomSheet />{/if}
  {#if offline.sheetOpen}<OfflineSheet />{/if}
  {#if phone.drawerOpen}<Drawer />{/if}
  {#if app.settingsOpen}<SettingsScreen />{/if}
  {#if app.shareSheet}<ShareSheet />{/if}
</div>

<style>
  /* Pages run up under the status bar: the top bar holds the status-bar space
     and takes its colour, artist photos and list covers start at the very top. */
  .phone { position: relative; z-index: 1; height: 100%; display: flex; flex-direction: column; transition: opacity .22s var(--ease); }
  .compact-overlays { position: relative; z-index: 40; transition: opacity .22s var(--ease); }
  .compact-overlays.hidden { opacity: 0; pointer-events: none; }
  .pane { position: relative; flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  /* Sideways: rail on the left, page on the right; nothing sits over the page bottom. */
  .phone.side { flex-direction: row; }
  .rail { flex: none; width: clamp(240px, 33vw, 320px); height: 100%; display: flex; flex-direction: column; gap: 10px; padding: calc(10px + var(--safe-top, env(safe-area-inset-top))) 10px calc(10px + var(--safe-bottom, env(safe-area-inset-bottom))) calc(10px + var(--safe-left, env(safe-area-inset-left))); background: rgba(10, 10, 10, .72); border-right: 1px solid rgba(255, 255, 255, .06); }
  .rsp { flex: 1; min-height: 0; }
  .roff:empty { display: none; }
  .side .pane { padding-right: var(--safe-right, env(safe-area-inset-right)); }
  .side .tail, .side .tail.with-mini { height: calc(24px + var(--safe-bottom, env(safe-area-inset-bottom))); }
  .top { flex: none; position: relative; z-index: 6; padding-top: var(--safe-top, env(safe-area-inset-top)); }
  .mob-bell { position: relative; display: inline-flex; }
  .mob-ndot { position: absolute; top: 8px; right: 8px; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); pointer-events: none; }
  /* Library search: the button (right of the header) grows into a bar up to the profile picture (16 + 40 + 12 px). */
  .lhd { position: relative; }
  .lacts { display: contents; }
  .lacts > :global(*) { transition: opacity .16s ease-out; }
  .lacts.gone > :global(*) { opacity: 0; pointer-events: none; }
  .lsp { flex: none; width: 40px; height: 40px; }
  .lsbar { position: absolute; top: 10px; right: 68px; width: 40px; height: 40px; border-radius: 10px; display: flex; align-items: center; overflow: hidden; background: rgba(255, 255, 255, 0); transition: width .28s cubic-bezier(.2, .8, .2, 1), right .28s cubic-bezier(.2, .8, .2, 1), background-color .2s ease-out; }
  .lsbar:not(.open):active { background: rgba(255, 255, 255, .08); }
  .lsbar.open { right: 16px; width: calc(100% - 84px); background: rgba(255, 255, 255, .08); }
  /* Profile picture on the right: the button sits one place further left and grows up to the picture from the left edge. */
  .lhd.right .lsbar { right: 120px; }
  .lhd.right .lsbar.open { right: 68px; }
  .lsi { flex: none; width: 40px; height: 40px; display: grid; place-items: center; }
  .lsbar input { flex: 1; min-width: 0; height: 100%; border: 0; outline: 0; background: none; font-size: calc(15px * var(--k)); color: #fff; opacity: 0; pointer-events: none; transition: opacity .16s ease-out; }
  .lsbar.open input { opacity: 1; pointer-events: auto; transition-delay: .1s; }
  .lsbar input::placeholder { color: rgba(255, 255, 255, .4); }
  .lsx { flex: none; width: 40px; height: 40px; border-radius: 10px; display: grid; place-items: center; }
  .lsx:active { background: rgba(255, 255, 255, .08); }
  .phone.under::before, .phone.under::after { animation-play-state: paused; }
  /* Block taps behind the moving sheet without changing the inherited
     pointer-events value of every song, card and control on the page. */
  .compact-overlays.covered::before { content: ""; position: fixed; inset: 0; touch-action: none; }
  .phone::before { content: ""; position: fixed; inset: 0; z-index: -1; background: rgba(0, 0, 0, .5); pointer-events: none; }
  .backbar { flex: none; height: 52px; padding: 0 16px 0 4px; display: flex; align-items: center; gap: 4px; }
  .backbar.over { position: absolute; top: 0; left: 0; right: 0; z-index: 6; height: calc(52px + var(--safe-top, env(safe-area-inset-top))); padding-top: var(--safe-top, env(safe-area-inset-top)); pointer-events: none; }
  .backbar.over > :global(*) { pointer-events: auto; }
  .backbar.over > .bt { pointer-events: none; }
  .backbar.over:not(.artist) { padding-left: 4px; padding-right: 4px; }
  /* Starts at the very top, so once it turns dark on scroll it covers the status bar too. */
  .backbar.over.artist { top: 0; height: calc(54px + var(--safe-top, env(safe-area-inset-top))); padding: var(--safe-top, env(safe-area-inset-top)) 12px 0; gap: 8px; }
  .pill-ic { display: grid; place-items: center; width: 38px; height: 38px; border-radius: 8px; background: color-mix(in srgb, #141414, transparent calc(var(--bar-k, 0) * 100%)); }
  .pill-ic > :global(*) { width: 38px; height: 38px; }
  .bt { flex: 1; min-width: 0; overflow: hidden; display: flex; align-items: center; font-size: calc(16px * var(--k)); font-weight: 700; color: var(--text); }
  .bti { display: block; max-width: 100%; will-change: transform; }
  .bti.prof { display: inline-flex; align-items: center; gap: 9px; min-width: 0; }
  .bti.art { display: inline-flex; align-items: center; gap: 6px; min-width: 0; }
  /* Pages whose name lives in the bar (Server): as big as the tab headers (Header.svelte), centred. */
  .backbar.titled { height: 60px; }
  .backbar.titled .bt { font-size: calc(22px * var(--k)); line-height: 60px; height: 60px; margin-left: 2px; }
  .bar-play { flex: none; width: 34px; height: 34px; border-radius: 50%; background: var(--accent); display: grid; place-items: center; transition: transform .26s var(--ease-spring); }
  .bar-play.nudge :global(.ic) { margin-left: 1.5px; }
  .bar-play:global(.pressing) { transform: scale(.86); transition-duration: .09s; transition-timing-function: var(--ease); }
  /* The page runs on under the tab bar and mini player, so it stays visible
     there; the tail lets the last row scroll up above them. */
  /* --page: the scroll timeline the cover shrink and photo zoom follow. */
  /* No scroll anchoring: while the old page leaves, the browser moved the
     restored position (Back, tab switch) down by the height it removed. */
  .main { flex: 1; min-height: 0; scroll-timeline: --page block; overflow-anchor: none; }
  .pad { padding: 0 16px; }
  /* Avoid native edge bounce on pages with a pull gesture. */
  .main.pull-page { overscroll-behavior-y: none; }
  /* Pull to refresh (pull-refresh.svelte.ts): the page follows the finger,
     then glides back; the round mark comes down above it. */
  .ptr-at { position: sticky; top: 0; height: 0; z-index: 2; }
  .pull-body { transition: transform .34s var(--ease); }
  .pull-body.live, .ptr.live { transition: none; }
  .ptr { position: absolute; top: 0; left: 50%; margin-left: -18px; width: 36px; height: 36px; border-radius: 9px; background: rgba(28, 28, 30, .96); display: grid; place-items: center; pointer-events: none; transition: transform .34s var(--ease), opacity .34s ease-out; }
  .ptr-ic { display: grid; place-items: center; }
  .ptr.busy .ptr-ic { animation: spin .8s linear infinite; }
  /* Desktop pages inside the phone frame: the frame scrolls, not the page. */
  .desk :global(.frame), .desk :global(.page-scroll) { position: static; height: auto; overflow: visible; }
  .desk :global(.page-scroll) { -webkit-mask-image: none !important; mask-image: none !important; }
  .tail { height: calc(78px + var(--safe-bottom, env(safe-area-inset-bottom))); }
  .tail.with-mini { height: calc(150px + var(--safe-bottom, env(safe-area-inset-bottom))); }
  .bottom { position: absolute; left: 0; right: 0; bottom: 0; z-index: 5; padding: 6px 10px calc(6px + var(--safe-bottom, env(safe-area-inset-bottom))); display: flex; flex-direction: column; gap: 8px; pointer-events: none; background: linear-gradient(to bottom, rgba(10, 10, 10, 0), rgba(10, 10, 10, .55) 60%, rgba(10, 10, 10, .75)); }
  .glass-dock { position: relative; display: flex; align-items: center; gap: 12px; }
  .glass-dock > [data-guide="mobile-tabs"] { flex: 1; min-width: 0; }
  .music { position: relative; z-index: 2; touch-action: manipulation; display: grid; place-items: center; flex: none; width: 62px; height: 62px; border-radius: 50%; }
  .music > :global(*) { pointer-events: none; }
  /* The two rounded ends overlap the bar and cover button during the split. */
  .join {
    position: absolute; pointer-events: none; bottom: 50%; right: 0; width: 62px; height: 71px;
    transform-origin: bottom center;
    clip-path: path("M0 0 H62 C62 19 43 23 43 36 S62 53 62 71 H0 C0 53 19 49 19 36 S0 19 0 0");
    background: linear-gradient(90deg, #343338, #19191d 43% 57%, #343338);
    mask-image: linear-gradient(transparent, black 35% 65%, transparent);
  }
  .music > :global(.cv) { opacity: calc(1 - var(--presence)); }
  .collapse { position: absolute; inset: 5px; display: grid; place-items: center; opacity: var(--presence); }
  /* The cover centre is 71px below the mini bar centre. */
  .glass-mini { z-index: 3; container-type: inline-size; }
  .glass-mini.asleep { display: none; }
  .bottom.tabsFirst { background: rgba(10, 10, 10, .97); }
  .bottom > :global(*) { pointer-events: auto; }
  .bottom > :global(.strip) { align-self: flex-end; }
  .offrow { margin: 0 -10px calc(-6px - var(--safe-bottom, env(safe-area-inset-bottom))); padding-bottom: var(--safe-bottom, env(safe-area-inset-bottom)); background: hsla(0, 0%, 6%, .98); }
  .offrow:empty { display: none; }
  .admin-role { flex: none; max-width: 46%; height: 26px; padding: 0 10px; border-radius: 13px; background: rgba(255, 255, 255, .08); display: inline-flex; align-items: center; font-size: var(--xs); color: var(--dim); }
</style>

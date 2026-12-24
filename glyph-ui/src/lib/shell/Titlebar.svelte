<script lang="ts">
  // chrome.rs titlebar: 44 px, the brand logo (ASCII mark + "glyph"), the search
  // field centred on the window, backend status / update notice, and the
  // window pill (min / max / close) on Windows and Linux.
  import { glass, liquid } from "../glass/glass.svelte";
  import { onMount, tick } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { glassFade } from "../glass/transitions";
  import SearchField from "./SearchField.svelte";
  import ModeSwitch from "../pages/nowplaying/ModeSwitch.svelte";
  import LyricsSource from "../pages/nowplaying/LyricsSource.svelte";
  import NpGuide from "../pages/nowplaying/NpGuide.svelte";
  import Icon from "../components/Icon.svelte";
  import DownloadBadge from "../components/DownloadBadge.svelte";
  import Logo from "../brand/Logo.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { app } from "../state.svelte";
  import { glyphOrigin } from "../service";
  import { press, tip } from "../ui.svelte";
  import { getAppUrl, onWeb } from "../web";
  import { openInstallSheet, pwa } from "../pwa.svelte";
  import { isTauri } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import { statusLine, statusMark, watchStatus } from "../glyph-status.svelte";
  import { sendStatusReport } from "../play-mode.svelte";
  import TitleIndicators from "./TitleIndicators.svelte";
  import { diskLow, watchDisk } from "./disk.svelte";
  import { titleHidden, titleMenu, type TitlePop } from "./indicators.svelte";
  import TitlePopover from "./TitlePopover.svelte";
  import PluginTopButton from "./PluginTopButton.svelte";
  import { refreshNotifications, unreadCount } from "../notifications.svelte";
  import { pl } from "../settings/plugins-state.svelte";
  import { isPartHidden } from "../settings/plugin-parts.svelte";
  import { close, isMac, isMaximized, minimize, titlebarDown, toggleMaximize, watchMaximized } from "../window";
  import { smoothSize } from "../motion";
  let { search = $bindable(), hidden = false, onhover, musicNarrow = false }: { musicNarrow?: boolean; search?: SearchField; hidden?: boolean; onhover?: (on: boolean) => void } = $props();
  const mac = isMac();
  let maximized = $state(false);
  let searchReveal = $state(false);
  let searchWrap: HTMLDivElement | undefined = $state();
  const npMode = $derived(app.view === "now_playing" && !!app.player.current && !app.settingsOpen);
  $effect(() => { if (!npMode) searchReveal = false; });

  export function revealSearch() {
    if (npMode && !searchReveal) {
      searchReveal = true;
      void tick().then(() => search?.focus());
    } else {
      search?.focus();
    }
  }
  function onSearchFocusOut(e: FocusEvent) {
    if (!npMode || !searchReveal) return;
    const next = e.relatedTarget as Node | null;
    if (!next || !searchWrap?.contains(next)) {
      searchReveal = false;
    }
  }
  function onSearchKey(e: KeyboardEvent) {
    if (npMode && searchReveal && e.key === "Escape") {
      e.stopPropagation();
      searchReveal = false;
    }
  }
  function leaveNp() {
    if (app.history.length) app.back();
    else app.navigate("home");
  }
  const desktop = $derived(
    isTauri() && app.platform !== "android" && app.platform !== "ios" && app.platform !== "web" && !onWeb(),
  );
  const windowControls = $derived(desktop && !mac);
  const webInstall = $derived(!isTauri() && !pwa.installed);
  const canBack = $derived(app.history.length > 0);
  const canForward = $derived(app.forwardHistory.length > 0);
  // A part of Glyph is down or the owner posted a note: a small mark next to
  // the profile picture that opens Settings > Status.
  const mark = $derived(statusMark());
  onMount(() => watchStatus());
  onMount(() => { if (!onWeb()) return watchDisk(); });
  const showDisk = $derived(diskLow() && !titleHidden.disk);
  $effect(() => sendStatusReport());
  const showBell = $derived(app.config.notifications?.bell !== false);
  const notifUnread = $derived(unreadCount());
  $effect(() => { if (app.account) void refreshNotifications(); });
  let pop = $state<TitlePop | null>(null);
  $effect(() => { if ((pop?.kind === "status" && !mark) || (pop?.kind === "notifications" && !showBell) || (pop?.kind === "disk" && !showDisk)) pop = null; });
  function togglePop(kind: "status" | "notifications" | "disk", e: MouseEvent) {
    const next = pop?.kind === kind ? null : { kind, anchor: e.currentTarget as HTMLElement };
    pop = next;
    if (next?.kind === "notifications") void refreshNotifications();
  }
  onMount(() => {
    if (mac || !isTauri() || onWeb()) return;
    return watchMaximized((v) => (maximized = v));
  });
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy() { node.remove(); } };
  }
  async function onMaximize() {
    await toggleMaximize();
    maximized = await isMaximized();
  }
  const connectionTip = $derived.by(() => {
    if (app.backendState.kind !== "connecting" || !app.config) return;
    const url = app.config.server_url.trim();
    if (/^(off|direct)$/i.test(url)) return t("settings.server.direct");
    // Match effective_server_url for saved addresses of the old public server.
    const legacy = /^https:\/\/(glyph-server|server)\.glyphmusic\.workers\.dev\/*$/i.test(url);
    try {
      const address = !url || legacy ? glyphOrigin("api") : url;
      const target = new URL(/^https?:\/\//i.test(address) ? address : "https://" + address);
      if (target.host) return tf("status.connecting_to", { server: target.host });
    } catch { /* Never display an unparsed URL with possible credentials. */ }
  });
  const status = $derived.by(() => {
    const b = app.backendState;
    if (b.kind === "connecting") return { text: t("status.connecting"), warn: false };
    if (b.kind === "offline") return { text: t("status.backend_offline"), warn: true };
    if (b.kind === "incompatible") return { text: tf("status.incompatible", { v: b.version }), warn: true };
    return null;
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header class="tb" class:mac class:np={npMode} class:hidden onmousedown={titlebarDown} onpointerenter={() => onhover?.(true)} onpointerleave={() => onhover?.(false)} data-part="titlebar">
  <div class="left" data-part="title-start" data-guide="np-back">
    {#if npMode}
      <button
        class="nb"
        type="button"
        transition:fade={{ duration: 150 }}
        data-no-drag
        aria-label={t("nav.back")}
        use:tip={t("nav.back")}
        onmousedown={(e) => e.stopPropagation()}
        onclick={leaveNp}
      >
        <Icon name="chevron-down" size={18} />
      </button>
    {/if}
    <button
      class="logo" data-part="logo"
      type="button"
      data-no-drag
      aria-label={t("nav.home")}
      use:tip={t("nav.home")}
      onmousedown={(e) => e.stopPropagation()}
      onclick={() => { app.settingsOpen = false; app.navigate("home"); }}
    ><Logo size={17} mark={false} /></button>
    {#if desktop && !npMode}
      <div class="nav" data-part="history" data-no-drag transition:fade={{ duration: 150 }}>
        <button
          class="nb nudge-l"
          type="button"
          disabled={!canBack}
          aria-label={t("nav.back")}
          use:press
          use:tip={canBack ? t("nav.back") : undefined}
          onclick={() => app.back()}
        >
          <Icon name="chevron-left" size={18} />
        </button>
        <button
          class="nb nudge-r"
          type="button"
          disabled={!canForward}
          aria-label={t("nav.forward")}
          use:press
          use:tip={canForward ? t("nav.forward") : undefined}
          onclick={() => app.forward()}
        >
          <Icon name="chevron-right" size={18} />
        </button>
      </div>
    {/if}
    {#if !npMode}
      <button class="nb" type="button" data-no-drag aria-label={t("update.whats_new")} aria-haspopup="dialog"
        use:press use:tip={t("update.whats_new")} onclick={() => (app.changelogOpen = true)}>
        <Icon name="book-open" size={16} color="var(--dim)" />
      </button>
    {/if}
  </div>
  <div class="center" data-part="title-center">
    {#if npMode && !searchReveal}
      <div
        data-part="now-playing-toolbar" use:liquid class="np-dock ink-light"
        data-no-drag
        data-guide="np-dock"
        use:smoothSize={{ axis: "x", clip: false }}
        onmousedown={(e) => e.stopPropagation()}
        transition:glassFade={{ duration: 150 }}
      >
        <ModeSwitch minimal />
        {#if !app.videoMode}
          {@const bgMode = app.npBgMode}
          {@const bgNext = bgMode === "cover" ? "artist" : bgMode === "artist" ? "off" : "cover"}
          {@const bgTip = `${t("np.bg.title")}: ${t(`np.bg.${bgMode}`)}`}
          <button
            type="button"
            class="np-tog"
            transition:fade={{ duration: 160 }}
            class:on={bgMode !== "off"}
            aria-label={bgTip}
            use:tip={bgTip}
            onclick={(e) => { e.stopPropagation(); app.setNpBgMode(bgNext); }}
            oncontextmenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              app.closeMenus();
              app.controlMenu = {
                menu: "pick",
                x: e.clientX,
                y: e.clientY,
                title: t("np.bg.title"),
                options: [
                  { icon: "palette", label: t("np.bg.cover"), on: bgMode === "cover", run: () => app.setNpBgMode("cover") },
                  { icon: "image", label: t("np.bg.artist"), on: bgMode === "artist", run: () => app.setNpBgMode("artist") },
                  { icon: "ban", label: t("np.bg.off"), on: bgMode === "off", run: () => app.setNpBgMode("off") },
                ],
              };
            }}
          ><Icon name={bgMode === "artist" ? "image" : "palette"} size={14} /></button>
        {/if}
        {#if app.showLyrics && !app.videoMode && app.lyrics.lyrics && !app.lyrics.loading}
          <span class="np-extra" transition:fade={{ duration: 160 }}>
            <span class="np-sep" aria-hidden="true"></span>
            <LyricsSource inline />
          </span>
        {/if}
      </div>
    {:else}
      <div
        class="search-wrap"
        data-guide="search"
        bind:this={searchWrap}
        onfocusout={onSearchFocusOut}
        onkeydown={onSearchKey}
        transition:glassFade={{ duration: 150 }}
      >
        <SearchField bind:this={search} />
      </div>
    {/if}
  </div>
  <div class="right" data-part="title-end">
    {#if app.updatePhase && !titleHidden.update}
      {@const progress = app.updateProgress}
      <button type="button" class="up" data-no-drag transition:fade={{ duration: 160 }} aria-label={app.updateLabel} use:tip={app.updateLabel}
        onclick={() => app.runUpdateAction()} oncontextmenu={(e) => titleMenu(e, "update", app.updateLabel)}>
        {#key app.updatePhase}
          <span class="up-ic" transition:fade={{ duration: 160 }}>
            {#if app.updatePhase === "downloading"}<DownloadBadge state="busy" size={18} progress={progress && progress[1] > 0 ? progress[0] / progress[1] : null} />
            {:else}<Icon name={app.updatePhase === "restart" ? "rotate-cw" : "arrow-up"} size={15} color="var(--ok)" />{/if}
          </span>
        {/key}
      </button>
    {/if}
    {#if status?.warn}
      <button class="st mono warn" transition:fade={{ duration: 160 }} onclick={() => !onWeb() && app.openSettings("server")}>{status.text}</button>
    {:else if status}
      <button class="st connecting" use:tip={{ label: connectionTip, instant: true, wrap: true, tap: false }}
        transition:fade={{ duration: 160 }} onclick={() => !onWeb() && app.openSettings("server")}>
        <span class="spinner" aria-hidden="true"></span>
        {status.text}
      </button>
    {/if}
    {#if webInstall && !titleHidden.install}
      {#if onWeb()}
        <button type="button" class="install ink-light" aria-label={t("web.install_app")} use:tip={t("web.install_app")} onclick={openInstallSheet} oncontextmenu={(e) => titleMenu(e, "install", t("web.install_app"))} data-no-drag>
          <Icon name="download" size={16} />
          <span class="install-label">{t("web.install_app")}</span>
        </button>
      {:else}
        <a class="install ink-light" href={getAppUrl()} target="_blank" rel="noopener noreferrer" aria-label={t("web.install_app")} use:tip={t("web.install_app")} data-no-drag>
          <Icon name="download" size={16} />
          <span class="install-label">{t("web.install_app")}</span>
        </a>
      {/if}
    {/if}
    {#if musicNarrow}
      {#if app.player.current && !npMode}
        <button class="gs" data-no-drag data-control="queue" aria-label={t("queue.title")} aria-pressed={app.showQueue} use:tip={t("queue.title")}
          onclick={() => { app.showQueue = !app.showQueue; if (app.showQueue) { app.showDevices = false; app.jamOpen = false; } }}>
          <Icon name="list-music" size={16} />
        </button>
      {/if}
      <button class="gs" data-no-drag data-item="settings" aria-label={t("nav.settings")} use:tip={t("nav.settings")} onclick={() => app.navigate("settings")}>
        <Icon name="settings" size={16} />
      </button>
    {:else if !glass.musicStyle}
      {#each (pl.ui.views ?? []).filter((v) => v.topbar && !isPartHidden(v.id, "topbar")) as v (v.id)}<PluginTopButton view={v} />{/each}
    {/if}
    {#if mark && !titleHidden.status}
      <button
        class="gs {mark}"
        data-no-drag
        transition:scale={{ duration: 150, start: 0.85 }}
        class:open={pop?.kind === "status"}
        aria-label={statusLine(t)}
        aria-expanded={pop?.kind === "status"}
        use:tip={pop?.kind === "status" ? undefined : { label: statusLine(t), wrap: true }}
        onmousedown={(e) => e.stopPropagation()}
        onclick={(e) => togglePop("status", e)}
        oncontextmenu={(e) => { pop = null; titleMenu(e, "status", statusLine(t)); }}
      >
        <Icon name={mark === "info" ? "info" : "circle-alert"} size={16} />
      </button>
    {/if}
    {#if showDisk}
      <button
        class="gs issue"
        data-no-drag
        transition:scale={{ duration: 150, start: 0.85 }}
        class:open={pop?.kind === "disk"}
        aria-label={t("disk.title")}
        aria-haspopup="dialog"
        aria-expanded={pop?.kind === "disk"}
        use:tip={pop?.kind === "disk" ? undefined : t("disk.title")}
        onmousedown={(e) => e.stopPropagation()}
        onclick={(e) => togglePop("disk", e)}
        oncontextmenu={(e) => { pop = null; titleMenu(e, "disk", t("disk.title")); }}
      >
        <Icon name="triangle-alert" size={16} />
      </button>
    {/if}
    <TitleIndicators bind:pop />
    {#if showBell && !titleHidden.notifications}
      <button
        class="gs notif"
        class:open={pop?.kind === "notifications" || (app.view === "notifications" && !app.settingsOpen)}
        data-no-drag
        transition:scale={{ duration: 150, start: 0.85 }}
        aria-label={t("notif.title")}
        aria-expanded={pop?.kind === "notifications"}
        use:tip={pop?.kind === "notifications" ? undefined : t("notif.title")}
        onmousedown={(e) => e.stopPropagation()}
        onclick={(e) => togglePop("notifications", e)}
        oncontextmenu={(e) => { pop = null; titleMenu(e, "notifications", t("notif.title")); }}
      >
        <Icon name="bell" size={16} />
        {#if notifUnread > 0}
          <span class="ndot" aria-hidden="true" transition:scale={{ duration: 150, start: 0.5 }}></span>
        {/if}
      </button>
    {/if}
    <button
      class="pfp"
      class:open={app.controlMenu?.menu === "account"}
      data-no-drag
      aria-label={app.account ? `@${app.account.handle}` : t("menu.signin")}
      use:tip={app.account ? `@${app.account.handle}` : t("menu.signin")}
      onmousedown={(e) => e.stopPropagation()}
      onclick={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        app.ctx = null;
        app.controlMenu = app.controlMenu?.menu === "account" ? null : { menu: "account", x: r.right, y: r.bottom + 6 };
      }}
    >
      <Avatar src={app.ownAvatarUrl} size={28} flat />
    </button>
    {#if windowControls}
      <!-- Keeps the room for the window pill, which lives on <body> so no dialog,
           overlay or blur can ever cover it. -->
      <div class="pill-slot" aria-hidden="true"></div>
      <div class="pill" data-part="window-controls" use:liquid data-no-drag use:portal>
        <button class="wb" aria-label={t("window.minimize")} onclick={minimize}><Icon name="minus" size={13} /></button>
        <button class="wb" aria-label={maximized ? t("window.restore") : t("window.maximize")} onclick={onMaximize}>
          <span class="ico" class:restore={maximized}><Icon name={maximized ? "copy" : "square"} size={maximized ? 12 : 11} /></span>
        </button>
        <button class="wb close" aria-label={t("tip.x")} onclick={close}><Icon name="x" size={13} /></button>
      </div>
    {/if}
  </div>
</header>
{#if npMode}
  <NpGuide />
{/if}
{#if pop}
  <TitlePopover kind={pop.kind} anchor={pop.anchor} onclose={() => (pop = null)} />
{/if}

<style>
  .tb { position: relative; flex: none; height: var(--titlebar-h); width: 100%; display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 420px) minmax(0, 1fr); align-items: center; gap: 12px; padding: 0 8px 0 18px; z-index: 20; container-type: inline-size; }
  .tb { transition: opacity .32s ease-out, transform .36s cubic-bezier(.22, 1, .36, 1); }
  .tb.hidden { opacity: 0; transform: translateY(-8px); pointer-events: none; }
  .tb.np:not(.mac) .left { transform: translateX(-10px); }
  .tb.mac { padding-left: 84px; }
  .left { transition: transform .15s var(--ease); justify-self: start; display: flex; align-items: center; gap: 14px; min-width: 0; }
  .logo { display: inline-flex; align-items: center; cursor: pointer; transition: opacity .14s ease-out, transform .22s var(--ease-spring); }
  .logo:hover { opacity: .82; }
  .logo:active { transform: scale(.93); transition-duration: .06s; }
  .nav { display: flex; align-items: center; gap: 2px; }
  .nb { width: 28px; height: 28px; display: grid; place-items: center; border-radius: 7px; color: var(--text); opacity: .82; transition: background-color .12s ease-out, opacity .12s ease-out, transform .26s var(--ease-spring); }
  .nb :global(.ic) { transition: transform .26s var(--ease-spring); }
  .nb:hover:not(:disabled) { background: var(--hover); opacity: 1; }
  .nb:active:not(:disabled) { background: var(--active); }
  .nb:global(.pressing):not(:disabled) { transform: scale(.93); transition-duration: .09s; transition-timing-function: var(--ease); }
  .nb.nudge-l:global(.pressing):not(:disabled) :global(.ic) { transform: translateX(-3.5px) scale(.92); transition-duration: .09s; transition-timing-function: var(--ease); }
  .nb.nudge-r:global(.pressing):not(:disabled) :global(.ic) { transform: translateX(3.5px) scale(.92); transition-duration: .09s; transition-timing-function: var(--ease); }
  .nb:disabled { opacity: .28; pointer-events: none; }
  .center { justify-self: center; width: 100%; max-width: 460px; min-width: 0; display: grid; place-items: center; }
  .center > * { grid-area: 1 / 1; }
  .search-wrap { width: 100%; max-width: 420px; display: flex; justify-content: center; }
  .np-dock {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px;
    border-radius: 10px;
    background: rgba(18, 18, 20, .74);
    backdrop-filter: blur(14px);
    opacity: .78;
    transition: opacity .2s ease-out, background-color .2s ease-out;
  }
  .np-dock:hover, .np-dock:focus-within { opacity: 1; background: rgba(22, 22, 26, .92); }
  .np-tog { flex: none; width: 28px; height: 28px; display: grid; place-items: center; border-radius: 7px; color: rgba(255, 255, 255, .55); transition: background-color .14s ease-out, color .14s ease-out, transform .2s var(--ease-spring); }
  .np-tog:hover { background: rgba(255, 255, 255, .09); color: var(--text); }
  .np-tog:active { transform: scale(.9); transition-duration: .06s; }
  .np-tog.on, .np-tog.on:hover { background: rgba(255, 255, 255, .14); color: var(--text); }
  .np-extra { flex: none; display: inline-flex; align-items: center; gap: 4px; white-space: nowrap; }
  .np-sep { flex: none; width: 1px; height: 15px; background: rgba(255, 255, 255, .12); margin: 0 3px; }
  .right { justify-self: end; display: flex; align-items: center; gap: 12px; min-width: 0; }
  .st { flex: none; white-space: nowrap; font-size: var(--xs); color: var(--faint); position: relative; }
  .st.connecting {
    display: inline-flex; align-items: center; gap: 7px; height: 32px; padding: 0 11px;
    border-radius: 8px; background: #141414; color: var(--dim); font-size: var(--sm); font-weight: 500;
  }
  .st.connecting:hover { background: #222224; color: var(--text); }
  .spinner {
    width: 13px; height: 13px; border: 2px solid currentColor; border-right-color: transparent;
    border-radius: 50%; animation: spin .8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
  .st.warn { color: var(--warn); }
  .up { flex: none; width: 32px; height: 32px; display: grid; place-items: center; border-radius: 8px; background: #141414; transition: background-color .12s, transform .22s var(--ease-spring); }
  .up:hover { background: #222224; }
  .up:active { transform: scale(.9); transition-duration: .06s; }
  .up-ic { grid-area: 1 / 1; display: grid; place-items: center; }
  .install { flex: none; height: 32px; padding: 0 11px; display: inline-flex; align-items: center; gap: 6px; border-radius: 8px; background: #141414; font-size: var(--sm); font-weight: 500; color: var(--dim); white-space: nowrap; transition: background-color .12s ease-out, color .12s ease-out, transform .22s var(--ease-spring); }
  .install-label { max-width: 220px; overflow: hidden; transition: max-width .18s ease-out, opacity .14s ease-out; }
  .install:hover { background: #222224; color: var(--text); }
  .install:active { background: rgba(255, 255, 255, .1); transform: scale(.93); transition-duration: .06s; }
  .pfp { position: relative; flex: none; width: 32px; height: 32px; display: grid; place-items: center; border-radius: 50%; background: #141414; transition: background-color .12s, transform .22s var(--ease-spring); }
  .pfp :global(.av) { background: #1c1c1e; }
  .pfp:hover, .pfp.open { background: #222224; transform: scale(1.04); }
  .pfp:active { transform: scale(.91); transition-duration: .06s; }
  /* Status mark (glyph-status.svelte.ts): rounded square like the window pill, icon in the state's colour. */
  .gs { flex: none; width: 32px; height: 32px; display: grid; place-items: center; border-radius: 8px; background: #141414; transition: background-color .12s, transform .22s var(--ease-spring); }
  .gs:hover, .gs.open { background: #222224; }
  .gs:active { transform: scale(.9); transition-duration: .06s; }
  .gs.down { color: var(--danger); }
  .gs.issue { color: var(--warn); }
  .gs.info { color: var(--accent); }
  .gs.notif { position: relative; color: var(--dim); }
  .gs.notif:hover, .gs.notif.open { color: #fff; }
  .ndot { position: absolute; top: 6px; right: 6px; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 0 2px #141414; pointer-events: none; }
  .gs.notif:hover .ndot, .gs.notif.open .ndot { box-shadow: 0 0 0 2px #222224; }
  /* Window pill: 3 x 26 px buttons, 2 px gaps, 3 px padding, solid dark surface */
  /* Fixed on <body> above everything (dialogs, overlays, tooltips); .pill-slot keeps its room in the titlebar. */
  .pill-slot { flex: none; width: 88px; height: 32px; }
  .pill { position: fixed; top: calc((var(--titlebar-h) - 32px) / 2); right: 8px; z-index: 2147483000; display: flex; align-items: center; height: 32px; padding: 0 3px; gap: 2px; border-radius: 8px; background: #141414; }
  .wb { width: 26px; height: 26px; display: grid; place-items: center; border-radius: 6px; color: rgba(255, 255, 255, .7); transition: background-color .12s ease-out, color .12s ease-out, transform .2s var(--ease-spring); }
  .wb:hover { background: rgba(255, 255, 255, .1); color: #fff; }
  .wb:active { transform: scale(.9); transition-duration: .06s; }
  .wb.close:hover { background: #e81123; }
  .ico { display: inline-flex; }
  .ico.restore { transform: scaleX(-1); }

  @container (max-width: 960px) {
    .install { width: 32px; justify-content: center; gap: 0; padding: 0; }
    .install-label { max-width: 0; opacity: 0; }
  }
  @media (max-width: 1180px) {
    .tb { grid-template-columns: auto minmax(0, 1fr) auto; gap: 8px; }
    .right { gap: 6px; }
  }
  @media (max-width: 800px) {
    .center { justify-self: start; max-width: 420px; }
    .search-wrap { max-width: 100%; }
  }
</style>

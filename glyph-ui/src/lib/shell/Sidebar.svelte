<script lang="ts">
  // chrome.rs sidebar: 64 px column, 44 px icon tiles (radius 10, active =
  // white 10 %), each icon with its own hover motion (house hops, magnifier
  // wiggles, library pops, disc spins, gear turns); under a short rule the
  // recently used lists / artists as 36 px covers; settings at the bottom.
  //
  // Three zones so a short window never pushes entries under the player bar:
  // Glyph's four views stay fixed at the top, recent lists / artists and
  // plugin content scroll in the middle, and plugin pages plus the server
  // entry stay above settings while there is room (a "More" menu in a short
  // sidebar).
  import { liquid } from "../glass/glass.svelte";
  import { sideScroll } from "../scroll-intent";
  import { fly, scale, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "../components/Icon.svelte";
  import { onWeb } from "../web";
  import { local as localState, openShortcut, shortcutMenu, shortcutName, shortcuts } from "../pages/local/local.svelte";
  import ListCover from "../components/ListCover.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import PluginSlot from "../components/PluginSlot.svelte";
  import { app, type SideItem, type View } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { fadeEdges, tip } from "../ui.svelte";
  import { sameList, type ListKey } from "../api/types";
  import { admin } from "../admin/admin.svelte";
  import { mg, migrateRunning, serviceOf } from "../settings/migrate-state.svelte";
  import { arrange, layout, sideRight } from "../layout.svelte";
  import { pl } from "../settings/plugins-state.svelte";
  import { iconHover } from "../icon-overrides.svelte";
  import { isPartHidden, partMenu } from "../settings/plugin-parts.svelte";

  const trRun = $derived(migrateRunning());
  const trTip = $derived(
    trRun && mg.service
      ? `${serviceOf(mg.service).name} · ${trRun.index + 1}/${Math.max(1, trRun.lists)}${trRun.total > 0 ? ` · ${Math.min(100, Math.round((trRun.done * 100) / trRun.total))}%` : ""}`
      : "",
  );

  let { width = app.leftSidebarW, horizontal = false, music = false, onsearch }: { width?: number; horizontal?: boolean; music?: boolean; onsearch?: () => void } = $props();
  function scrollLinks(node: HTMLElement) {
    $effect(() => { if (horizontal) return sideScroll(node)?.destroy; });
  }
  const expanded = $derived(horizontal || width >= 112);

  type NavPart = "new" | "radio" | "home" | "search" | "library" | "now_playing";
  const nav: Record<NavPart, { view: View; icon: string; label: string; motion: string }> = {
    new: { view: "new", icon: "rg-grid", label: "nav.new", motion: "grow" },
    radio: { view: "radio", icon: "radio", label: "nav.radio", motion: "hop" },
    home: { view: "home", icon: "house", label: "nav.home", motion: "hop" },
    search: { view: "search", icon: "search", label: "nav.search", motion: "wiggle" },
    library: { view: "library", icon: "library", label: "nav.library", motion: "grow" },
    now_playing: { view: "now_playing", icon: "disc-3", label: "nav.now_playing", motion: "spin" },
  };
  // Plugin looks can put these in order or hide them (layout.svelte.ts);
  // "lists" is the block of recent lists and artists. Settings always stays.
  const PARTS = ["home", "search", "library", "now_playing", "lists"] as const;
  const parts = $derived(arrange(PARTS, layout.areas.sidebar));
  // The four views are the fixed top; "lists" always belongs to the middle,
  // whatever order a look asks for, so the top never moves.
  const navParts = $derived<NavPart[]>(music
    ? ["search", "home", "new", "radio"]
    : parts.filter(p => p !== "lists"));
  function openNav(view: View) {
    app.navigate(view);
    if (music && view === "search") onsearch?.();
  }
  const shortcutsMusic = [
    { kind: "recent", icon: "history", label: "library.recent" },
    { kind: "liked", icon: "heart", label: "library.liked" },
    { kind: "downloads", icon: "download", label: "library.downloads" },
  ] as const;
  const items = $derived(app.sidebarItems(5));
  const showLists = $derived(parts.includes("lists") && items.length > 0);
  // "Local files" folders pinned on this device: above the pinned lists.
  const localPins = $derived(parts.includes("lists") && !onWeb() ? shortcuts().filter((x) => x.pinned) : []);
  // Tooltips point away from the window edge the sidebar sits at.
  const tipSide = $derived(horizontal ? undefined : sideRight() ? "left" : "right");
  const showLabels = $derived(expanded && !horizontal);
  // The server dashboard shows up only for accounts the server made admins.
  $effect(() => admin.check(app.account?.handle, app.backendState.kind === "ready"));
  const active = (v: View | "settings") => (v === "settings" ? app.settingsOpen : app.view === v && !app.settingsOpen);
  function activeItem(it: SideItem) {
    if (it.kind === "list") return app.view === "list" && sameList(app.openList, it.list);
    return app.view === "artist" && app.openArtist?.toLowerCase() === it.name.toLowerCase();
  }
  function openItem(it: SideItem) { if (it.kind === "list") app.openListView(it.list); else app.openArtistPage(it.name); }
  function libraryMenu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: null, library: { folder: null } });
  }
  function nowPlayingMenu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: app.player.current ?? null, nowPlayingMenu: { inView: app.view === "now_playing" } });
  }
  function navMenu(part: NavPart) {
    if (part === "library") return libraryMenu;
    if (part === "now_playing") return nowPlayingMenu;
    return undefined;
  }
  function menu(e: MouseEvent, it: SideItem) {
    e.preventDefault();
    const id = it.kind === "list" ? (it.list.kind === "playlist" ? `playlist:${it.list.id}` : it.list.kind) : `artist:${it.name.toLowerCase()}`;
    app.openCtx({ x: e.clientX, y: e.clientY, track: it.kind === "artist" ? it.track : app.listTracks(it.list)[0] ?? null, list: it.kind === "list" ? it.list : null, artist: it.kind === "artist" ? it.name : null, sidebar: id });
  }

  // Entries plugins and the server add: too many for a short sidebar, so
  // they stay in the "More" menu above settings instead of stacking up.
  interface ExtraItem {
    key: string;
    title: string;
    icon: string;
    img?: string;
    on: boolean;
    run: () => void;
    menu?: (e: MouseEvent) => void;
  }
  const extras = $derived.by<ExtraItem[]>(() => {
    const out: ExtraItem[] = (pl.ui.views ?? [])
      .filter((v) => !isPartHidden(v.id, "page"))
      .map((v) => ({
        key: `page:${v.id}`,
        title: v.title,
        icon: v.icon ?? "puzzle",
        img: v.icon ? undefined : pl.ui.icons?.[v.id],
        on: app.view === "plugin" && app.openPlugin === v.id && !app.settingsOpen,
        run: () => app.openPluginPage(v.id),
        menu: (e: MouseEvent) => partMenu(e, v.id, "page", v.title),
      }));
    if (admin.on) {
      out.push({
        key: "server",
        title: t("admin.title"),
        icon: "server",
        on: active("server"),
        run: () => { admin.sub = ""; app.navigate("server"); },
      });
    }
    return out;
  });
  const extrasActive = $derived(extras.some((x) => x.on));
  let moreOpen = $state(false);

  // Plugin and server entries sit in the column while the recent lists still
  // get room; only when the sidebar is too short do they fold into "More".
  // The numbers come from the zone sizes below (12 px nav padding, 6 px gaps,
  // 44 px tiles, 42 px in the wide sidebar).
  let navH = $state(0);
  let topH = $state(0);
  const ITEM_GAP = 6;
  const itemH = $derived(expanded ? 42 : 44);
  const botFixed = $derived((trRun && !app.settingsOpen ? 1 : 0) + 1);
  const botInlineH = $derived((extras.length + botFixed) * itemH + Math.max(0, extras.length + botFixed - 1) * ITEM_GAP);
  const midInline = $derived(navH - 36 - topH - botInlineH);
  const folded = $derived(horizontal ? extras.length > 0 : extras.length > 1 && navH > 0 && topH > 0 && midInline < 120);

  // Nothing left to list (plugin turned off) or room again: close the menu.
  $effect(() => { if (app.view === "now_playing" || !extras.length || !folded) moreOpen = false; });
</script>

<nav class="sb" class:music class:wide={expanded} class:horizontal style:width={horizontal ? "100%" : width + "px"} data-part="sidebar" use:liquid={"rail"} bind:clientHeight={navH}>
  <!-- Glyph's four views: fixed at the top, whatever the window height. -->
  <div class="zone top" use:scrollLinks data-part="navigation" bind:clientHeight={topH}>
    {#each navParts as part (part)}
      {@const n = nav[part]}
      <button class="it {iconHover(n.icon, n.motion)}" class:on={active(n.view)} onclick={() => openNav(n.view)} oncontextmenu={navMenu(part)} use:tip={{ label: expanded ? "" : t(n.label), side: tipSide }} aria-label={t(n.label)} data-item={part} aria-current={active(n.view) ? "page" : undefined}>
        <span class="ico"><Icon name={n.icon} size={music ? 18 : 22} color={music ? "var(--accent)" : active(n.view) ? "var(--text)" : "var(--dim)"} /></span>
        {#if expanded}<span class="lab trunc">{t(n.label)}</span>{/if}
      </button>
    {/each}
  </div>

  <!-- Recent lists / artists and plugin content: the only scrolling part. -->
  <div class="zone mid" data-part="shortcuts" use:scrollLinks use:fadeEdges={{ axis: horizontal ? "x" : "y", top: 10, bottom: 10, minOverflow: 8 }}>
    {#if music}
      <span class="group-label">{t("nav.library")}</span>
      <button class="it" class:on={active("library")} data-item="library" onclick={() => app.navigate("library")} oncontextmenu={libraryMenu}>
        <span class="ico"><Icon name="library" size={18} color="var(--accent)" /></span>
        <span class="lab trunc">{t("sp.overview")}</span>
      </button>
      {#each shortcutsMusic as link}
        {#if link.kind !== "downloads" || app.library.downloads.length}
          <button class="it" class:on={app.view === "list" && app.openList?.kind === link.kind} data-item={link.kind} onclick={() => app.openListView({ kind: link.kind })}>
            <span class="ico"><Icon name={link.icon} size={18} color="var(--accent)" /></span>
            <span class="lab trunc">{t(link.label)}</span>
          </button>
        {/if}
      {/each}
    {/if}
    {#if showLists || localPins.length}<span class="rule"></span>{/if}
    {#each localPins as sc (sc.path)}
      {@const title = shortcutName(sc)}
      <button class="it" aria-label={title} class:on={app.view === "local" && localState.dir === sc.path} onclick={() => openShortcut(sc.path)} oncontextmenu={(e) => shortcutMenu(e, sc.path)}
        use:tip={{ label: showLabels ? "" : `${title} · ${t("ctx.pinned")}`, side: tipSide }}>
        <span class="cov">
          <span class="lcv" style:width="{expanded ? 32 : 36}px" style:height="{expanded ? 32 : 36}px"><Icon name={sc.icon ?? "folder"} size={expanded ? 16 : 18} color="var(--dim)" /></span>
          <span class="pinb" transition:scale={{ duration: 160, start: 0.6 }} aria-hidden="true"><Icon name="pin-fill" size={9} /></span>
        </span>
        {#if showLabels}<span class="lab trunc">{title}</span>{/if}
      </button>
    {/each}
    {#if localPins.length && showLists}<span class="rule pins"></span>{/if}
    {#if showLists}
      {#each items as it, i}
        {@const title = it.kind === "list" ? app.listTitle(it.list) : it.name}
        {@const pinned = it.kind === "list" && app.isPinned(it.list)}
        <!-- Pinned entries come first; a short rule parts them from the recent ones. -->
        {#if i > 0 && !pinned && items[i - 1].kind === "list" && app.isPinned((items[i - 1] as { list: ListKey }).list)}<span class="rule pins"></span>{/if}
        <button class="it" aria-label={title} class:on={activeItem(it)} onclick={() => openItem(it)} oncontextmenu={(e) => menu(e, it)}
          use:tip={{ label: showLabels ? "" : pinned ? `${title} · ${t("ctx.pinned")}` : title, side: tipSide }}>
          <span class="cov">
            {#if it.kind === "list"}<ListCover list={it.list} size={expanded ? 32 : 36} />
            {:else}<ArtistAvatar name={it.name} size={expanded ? 32 : 36} iconSize={16} track={it.track} />{/if}
            {#if pinned}<span class="pinb" transition:scale={{ duration: 160, start: 0.6 }} aria-hidden="true"><Icon name="pin-fill" size={9} /></span>{/if}
          </span>
          {#if showLabels}<span class="lab trunc">{title}</span>{/if}
        </button>
      {/each}
    {/if}
    <!-- Plugin slots need room: only in the wide sidebar. -->
    {#if expanded && !horizontal}<div class="sslot"><PluginSlot place="sidebar" /></div>{/if}
  </div>

  <!-- Bottom: plugin and server entries stay here while there is room; in a
       short sidebar they fold into "More" so they never run under the player. -->
  <div class="zone bot" data-part="navigation-tools">
    {#if folded}
      <div class="mwrap">
        <button class="it" class:on={moreOpen || extrasActive} onclick={() => (moreOpen = !moreOpen)}
          use:tip={{ label: showLabels ? "" : t("ctx.more"), side: tipSide }} aria-label={t("ctx.more")} aria-haspopup="menu" aria-expanded={moreOpen}>
          <span class="ico"><Icon name="ellipsis" size={22} color={moreOpen || extrasActive ? "var(--text)" : "var(--dim)"} /></span>
          {#if showLabels}<span class="lab trunc">{t("ctx.more")}</span>{/if}
        </button>
        {#if moreOpen}
          <button class="mback" tabindex="-1" aria-hidden="true" onclick={() => (moreOpen = false)}></button>
          <div class="more-menu scroll" use:liquid={"panel"} class:flip={tipSide === "left"} role="menu" aria-label={t("ctx.more")} in:fly|global={{ y: 6, duration: 140, easing: cubicOut }} out:fly|global={{ y: 6, duration: 110, easing: cubicOut }}>
            {#each extras as x (x.key)}
              <button class="mrow" class:on={x.on} role="menuitem" onclick={() => { moreOpen = false; x.run(); }}
                oncontextmenu={(e) => { moreOpen = false; x.menu?.(e); }}>
                <span class="mico">
                  {#if x.img}<img class="pi" src={x.img} alt="" width="18" height="18" />
                  {:else}<Icon name={x.icon} size={18} color={x.on ? "var(--text)" : "var(--dim)"} />{/if}
                </span>
                <span class="mlab trunc">{x.title}</span>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {:else}
      {#each extras as x (x.key)}
        <button class="it" class:on={x.on} onclick={x.run} oncontextmenu={(e) => x.menu?.(e)}
          use:tip={{ label: showLabels ? "" : x.title, side: tipSide }} aria-label={x.title}>
          <span class="ico">
            {#if x.img}<img class="pi" src={x.img} alt="" width="22" height="22" />
            {:else}<Icon name={x.icon} size={22} color={x.on ? "var(--text)" : "var(--dim)"} />{/if}
          </span>
          {#if showLabels}<span class="lab trunc">{x.title}</span>{/if}
        </button>
      {/each}
    {/if}
    {#if trRun && !app.settingsOpen}
      <button class="it trbtn" transition:slide={{ duration: 160 }} onclick={() => app.openSettings("migrate")} use:tip={{ label: showLabels ? "" : trTip, side: tipSide }} aria-label={t("sp.migrate")}>
        <span class="ico trico"><Icon name="arrow-right-left" size={18} color="var(--accent)" /><span class="trbadge"></span></span>
        {#if showLabels}<span class="lab trunc trlab">{trTip}</span>{/if}
      </button>
    {/if}
    <button data-item="settings" class="it {iconHover('settings', 'turn')}" class:on={app.settingsOpen} onclick={() => app.navigate("settings")} use:tip={{ label: showLabels ? "" : t("nav.settings"), side: tipSide }} aria-label={t("nav.settings")}>
      <span class="ico"><Icon name="settings" size={22} color={app.settingsOpen ? "var(--text)" : "var(--dim)"} /></span>
      {#if showLabels}<span class="lab trunc">{t("nav.settings")}</span>{/if}
    </button>
  </div>
</nav>

<style>
  .sb { position: relative; z-index: 30; flex: none; width: var(--sidebar-w); height: 100%; display: flex; flex-direction: column; align-items: center; padding: 12px 0; gap: 6px; overflow: visible; }
  .sb.wide { align-items: stretch; padding: 12px 8px; }
  .zone { flex: none; width: 100%; display: flex; flex-direction: column; align-items: center; gap: 6px; }
  .sb.wide .zone { align-items: stretch; }
  /* Only the middle scrolls; the top and bottom keep their place. */
  .mid { flex: 1 1 auto; min-height: 0; overflow-x: hidden; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: none; -ms-overflow-style: none; }
  .mid::-webkit-scrollbar { display: none; width: 0; height: 0; }
  .bot { position: relative; }
  .it { flex: none; width: 44px; height: 44px; display: grid; place-items: center; border-radius: var(--corner-control); transition: background-color .12s ease-out, transform .22s var(--ease-spring); }
  .sb.wide .it { width: 100%; height: 42px; padding: 0 10px 0 5px; display: flex; align-items: center; gap: 10px; justify-content: flex-start; }
  .sb.wide .ico { width: 32px; height: 32px; }
  .sb.music { padding: 12px 10px; gap: 8px; }
  .music .zone { gap: 2px; }
  .sb.music .it { height: 36px; gap: 8px; padding-inline: 8px; border-radius: var(--corner-control); }
  .sb.music .ico { width: 24px; }
  .sb.music .lab { color: var(--text); font-weight: 450; font-size: calc(14px * var(--k)); }
  .sb.music .on .lab { font-weight: 650; }
  .music .group-label { color: var(--faint); font-size: calc(12px * var(--k)); padding: 10px 10px 4px; font-weight: 600; }
  .music .cov { scale: .8; margin-inline: -4px; }
  .it:hover { background: var(--hover); }
  .it:active { transform: scale(.91); transition-duration: .06s; }
  .sb.wide .it:active { transform: scale(.96); }
  .it.on { background: var(--active); }
  .ico { flex: none; display: grid; place-items: center; transition: transform .3s cubic-bezier(.33, 1, .68, 1); }
  .cov { position: relative; display: inline-flex; flex: none; }
  .lcv { display: grid; place-items: center; border-radius: var(--corner-sm); background: rgba(var(--ink), .08); }
  .pinb { position: absolute; right: -4px; bottom: -4px; width: 16px; height: 16px; border-radius: 50%; display: grid; place-items: center; background: var(--accent); color: #fff; box-shadow: 0 0 0 2px var(--sb-bg, #000); }
  .rule.pins { opacity: .6; }
  .lab { flex: 1; min-width: 0; font-size: var(--sm); font-weight: 500; color: var(--dim); text-align: left; transition: color .12s ease-out; }
  .it:hover .lab, .it.on .lab { color: var(--text); }
  .hop:hover .ico { animation: hop .35s ease-out; }
  .wiggle:hover .ico { animation: wiggle .6s ease-out; }
  .grow:hover .ico { animation: grow .3s ease-out; }
  .spin:hover .ico { animation: spin 1.4s linear infinite; }
  .turn:hover .ico { transform: rotate(90deg); transition-duration: .5s; }
  .swing:hover .ico { transform-origin: 50% 15%; animation: ic-swing .75s ease-in-out; }
  .sparkle:hover .ico { animation: ic-sparkle .55s ease-out; }
  .shake:hover .ico { animation: ic-shake .48s ease-in-out; }
  /* Multi-part look motions (lid/glow/ring/scan/gears): the icon layers animate
     on their own (app.css), and the tile moves along so the sidebar never sits still. */
  .lid:hover .ico { animation: ic-grow .5s ease-out; }
  .glow:hover .ico { animation: ic-sparkle .65s ease-out; }
  .ring:hover .ico { transform-origin: 50% 15%; animation: ic-swing .92s cubic-bezier(.37, 0, .63, 1); }
  .scan:hover .ico { animation: ic-wiggle .6s ease-out; }
  .gears:hover .ico { transform: rotate(60deg); }
  @keyframes hop { 50% { transform: translateY(-3px); } }
  @keyframes wiggle { 15% { transform: rotate(14deg); } 30% { transform: rotate(-10deg); } 45% { transform: rotate(6deg); } 60% { transform: rotate(-3deg); } 100% { transform: none; } }
  @keyframes grow { 50% { transform: scale(1.16); } }
  .rule { width: 24px; height: 1px; margin: 4px 0; background: rgba(255, 255, 255, .08); }
  .sb.wide .rule { width: calc(100% - 12px); align-self: center; }
  .art { flex: none; width: 36px; height: 36px; border-radius: 50%; background: var(--card); display: grid; place-items: center; }
  .art.sm { width: 32px; height: 32px; }
  .trbtn { background: rgba(var(--accent-rgb, 255, 95, 210), .09); }
  .trbtn:hover { background: rgba(var(--accent-rgb, 255, 95, 210), .16); }
  .trico { position: relative; }
  .trbadge { position: absolute; top: 0; right: 0; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); animation: sbtrpulse 1.5s ease-in-out infinite; }
  .trlab { color: var(--text); }
  @keyframes sbtrpulse { 0%, 100% { opacity: 1; } 50% { opacity: .4; } }
  .pi { border-radius: var(--corner-sm); object-fit: cover; }
  .sslot { flex: none; padding: 0 5px; }
  .sslot:empty { display: none; }

  /* "More": a flyout away from the window edge, opening upwards from the button. */
  .mwrap { position: relative; width: 100%; display: flex; flex-direction: column; align-items: center; }
  .sb.wide .mwrap { align-items: stretch; }
  .mback { position: fixed; inset: 0; z-index: 40; cursor: default; }
  .more-menu { position: absolute; bottom: 0; left: calc(100% + 10px); z-index: 41; width: 220px; max-height: min(320px, calc(100vh - 120px)); overflow-y: auto; padding: 5px; border-radius: var(--corner-md); background: #1f1f1f; box-shadow: 0 12px 32px rgba(0, 0, 0, .55); display: flex; flex-direction: column; gap: 2px; }
  .more-menu.flip { left: auto; right: calc(100% + 10px); }
  .mrow { display: flex; align-items: center; gap: 10px; width: 100%; height: 34px; padding: 0 9px; border-radius: var(--corner-control); font-size: var(--sm); font-weight: 500; color: var(--dim); text-align: left; transition: background-color .12s ease-out, color .12s ease-out, transform .2s var(--ease-spring); }
  .mrow:hover { background: var(--hover); color: var(--text); }
  .mrow:active { transform: scale(.96); transition-duration: .06s; }
  .mrow.on { background: var(--active); color: var(--text); }
  .mico { flex: none; width: 18px; height: 18px; display: grid; place-items: center; }
  .mlab { flex: 1; min-width: 0; }
  .sb.horizontal { height: auto; padding: 2px var(--gap) 6px; flex-direction: row; align-items: center; }
  .sb.horizontal .zone { width: auto; flex-direction: row; align-items: center; }
  .sb.horizontal .top { flex: 0 1 auto; min-width: 0; overflow-x: auto; scrollbar-width: none; }
  .horizontal .mid { min-width: 0; overflow-x: auto; overflow-y: hidden; }
  .sb.horizontal .it { width: auto; max-width: 180px; }
  .horizontal .mid .it, .horizontal .bot .it { padding: 0 5px; }
  .horizontal .rule { display: none; }
  .horizontal .more-menu { top: 100%; bottom: auto; right: 0; left: auto; }
</style>

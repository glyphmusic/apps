<script lang="ts">
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  import { liquid } from "../glass/glass.svelte";
  import PlaylistDate from "../components/PlaylistDate.svelte";
  // chrome.rs search_field + search_dropdown: flat dark field with Ctrl+K
  // quick-jump command palette while typing (playlists, artists, albums, local
  // songs, app pages) and recent searches when empty, navigable with ↑ / ↓ / Enter.
  // The "Search privately" pill at the top right of the list turns on private
  // listening for the next song: this search is not saved and the song played
  // from it counts nowhere (pink while on).
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import Cover from "../components/Cover.svelte";
  import ListCover from "../components/ListCover.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import { app } from "../state.svelte";
  import { onWeb } from "../web";
  import { t, tf } from "../i18n.svelte";
  import { adv } from "../settings/advanced.svelte";
  import { shortcut } from "../window";
  import { fadeEdges } from "../ui.svelte";
  import PrivateSearchPill from "../components/PrivateSearchPill.svelte";
  import { smoothSize } from "../motion";
  import { fade, scale } from "svelte/transition";
  import { glassDrop } from "../glass/transitions";
  import { pickHistory } from "../pages/search/history-actions";
  import { profileHandle } from "../pages/search/history-filter";
  import type { SearchItem } from "../api/types";
  import { searchActions, type SearchAction } from "./search-actions";
  import { buildQuickJump, type QuickJumpItem, type QuickJumpPage } from "./quick-jump";
  import { runCommand } from "../settings/plugin-extras.svelte";
  import { partMenu, pluginSearchItems, type PluginSearchItem } from "../settings/plugin-parts.svelte";
  import { crumb, findOptions, pluginHint, type Found } from "../settings/search";
  import { quickToggle } from "../settings/quick-toggles.svelte";
  import { flashOption, setTab } from "../settings/settings.svelte";
  import { pulseSkinType } from "../skin";
  import Tog from "../settings/Tog.svelte";
  import { isTauri } from "../api/backend";

  let { width = 420 as number | null }: { width?: number | null } = $props();
  let fieldEl: HTMLDivElement | undefined = $state();
  let input: HTMLInputElement;
  let ddEl: HTMLDivElement | undefined = $state();
  let focused = $state(false);
  let dismissed = $state(false);
  let activeIdx = $state(-1);

  export function focus() {
    dismissed = false;
    input?.focus();
    input?.select();
  }

  const trimmed = $derived(app.searchQuery.trim());
  const typingMode = $derived(trimmed.length > 0);
  const history = $derived(app.library.search_history.length > 0);
  const idleItems = $derived<SearchItem[]>(
    history
      ? app.library.search_history.slice(0, 8)
      : app.library.recent
          .flatMap((r): SearchItem[] =>
            r.kind === "song" ? [{ kind: "song", track: r.track }] : r.kind === "artist" ? [{ kind: "artist", name: r.name, track: r.track }] : [],
          )
          .slice(0, 8),
  );

  const pages = $derived.by<QuickJumpPage[]>(() => {
    const out: QuickJumpPage[] = [
      { id: "home", label: t("nav.home"), keywords: ["home", "start"], icon: "house" },
      { id: "library", label: t("nav.library"), keywords: ["library", "bibliothek"], icon: "library" },
      { id: "now_playing", label: t("nav.now_playing"), keywords: ["now playing", "lyrics", "player"], icon: "disc-3" },
      { id: "taste", label: t("taste.title"), keywords: ["taste", "geschmack", "mixes", "genres", "moods", "empfehlungen"], icon: "sparkles" },
      { id: "settings", label: t("nav.settings"), keywords: ["settings", "einstellungen", "config"], icon: "settings" },
    ];
    if (adv.on) out.push({ id: "stats", label: t("stats.title"), keywords: ["stats", "statistiken", "recap"], icon: "chart-column" });
    if (!onWeb()) {
      out.push({ id: "migrate", label: t("library.migrate"), keywords: ["transfer", "import", "spotify", "übertragen"], icon: "arrow-right-left" });
      if (app.platform !== "android" && app.platform !== "ios") {
        out.push({ id: "local", label: t("local.title"), keywords: ["local", "files", "lokal", "dateien"], icon: "hard-drive" });
      }
    }
    // Pages and commands of running plugins (found by their label or the
    // plugin's name), without the ones the user hid.
    for (const [id, p] of pluginRows) out.push({ id, label: p.label, keywords: p.keywords, icon: "puzzle" });
    return out;
  });
  const pluginRows = $derived(new Map<string, PluginSearchItem>(pluginSearchItems().map((p) => [p.part === "search" ? `view:${p.plugin}` : `cmd:${p.plugin}:${p.part.slice(4)}`, p])));
  /** Right-click on a plugin's row: the app menu with "Hide". */
  function quickMenu(e: MouseEvent, item: QuickJumpItem | SearchAction) {
    const p = item.kind === "page" ? pluginRows.get(item.id) : undefined;
    if (p) { dismissed = true; partMenu(e, p.plugin, p.part, p.label); }
  }

  const builtInLists = $derived.by(() => {
    const out = [
      { list: { kind: "liked" } as const, title: t("library.liked"), count: app.library.liked.length, sub: tf("common.n_songs", { n: app.library.liked.length }) },
    ] as { list: import("../api/types").ListKey; title: string; count: number; sub: string }[];
    if (app.library.recent.length) {
      out.push({ list: { kind: "recent" }, title: t("library.recent"), count: app.library.recent.length, sub: t("list.kind.playlist") });
    }
    if (app.library.downloads.length) {
      out.push({ list: { kind: "downloads" }, title: t("library.downloads"), count: app.library.downloads.length, sub: tf("common.n_songs", { n: app.library.downloads.length }) });
    }
    return out;
  });

  const searching = $derived(width != null && focused && typingMode);
  const actions = $derived(searching ? searchActions(trimmed) : []);
  const libraryItems = $derived(
    searching
      ? buildQuickJump({
          query: trimmed,
          playlists: app.library.playlists,
          liked: app.library.liked,
          savedAlbums: app.library.saved_albums,
          followed: app.library.followed,
          builtInLists,
          pages,
          limit: 7,
        })
      : [],
  );
  const quickItems = $derived([...actions, ...libraryItems].slice(0, 7));

  // A device can disappear or a Jam can start while navigating with the keyboard.
  const actionIds = $derived(JSON.stringify(actions.map(action => action.id)));
  $effect(() => {
    void actionIds;
    activeIdx = -1;
  });

  // Settings options for the query: on / off ones switch right here, the
  // others open Settings on their row. Plus a link to plugins for things
  // only plugins can change.
  type SettingRow = { kind: "opt"; f: Found } | { kind: "plugins" };
  const settingRows = $derived.by<SettingRow[]>(() => {
    if (width == null || !focused || !typingMode) return [];
    const q = trimmed.toLowerCase();
    const rows: SettingRow[] = findOptions(q, 4).map((f) => ({ kind: "opt", f }));
    if (pluginHint(q)) rows.push({ kind: "plugins" });
    return rows;
  });

  // Total navigable rows in the dropdown (quick items + settings + "Search for …" when typing, or idle history).
  const rowCount = $derived(typingMode ? quickItems.length + settingRows.length + 1 : idleItems.length);
  const open = $derived(width != null && focused && !dismissed && (typingMode ? quickItems.length + settingRows.length > 0 : idleItems.length > 0));

  $effect(() => {
    void app.searchQuery;
    activeIdx = -1;
    dismissed = false;
  });

  $effect(() => {
    if (activeIdx >= rowCount) activeIdx = -1;
  });

  $effect(() => { app.searchFocused = focused; });

  const priv = $derived(app.privateListen != null);

  function scrollActiveIntoView(idx: number) {
    if (!ddEl || idx < 0) return;
    const row = ddEl.querySelector<HTMLElement>(`[data-dd-idx="${idx}"]`);
    row?.scrollIntoView({ block: "nearest" });
  }

  function pickIdle(item: SearchItem) {
    input.blur();
    pickHistory(item);
  }

  function pickQuick(item: QuickJumpItem | SearchAction) {
    dismissed = true;
    input.blur();
    if (item.kind === "action") {
      item.run();
    } else if (item.kind === "list") {
      app.openListView(item.list);
    } else if (item.kind === "artist") {
      app.openArtistPage(item.name);
    } else if (item.kind === "song") {
      app.playOne(item.track);
    } else if (item.kind === "page") {
      if (item.id.startsWith("view:")) app.openPluginPage(item.id.slice(5));
      else if (item.id.startsWith("cmd:")) {
        const [, plugin, ...rest] = item.id.split(":");
        runCommand({ plugin, id: rest.join(":") });
      } else if (item.id === "migrate") app.openSettings("migrate");
      else if (item.id === "settings") app.navigate("settings");
      else app.navigate(item.id as import("../state.svelte").View);
    }
  }

  /** A settings row: switch it, or open Settings on it. */
  function pickSetting(row: SettingRow) {
    const tog = row.kind === "opt" ? quickToggle(row.f.key) : null;
    if (tog) { tog.set(!tog.on()); return; }
    dismissed = true;
    input.blur();
    app.settingsOpen = true;
    if (row.kind === "plugins") { setTab("plugins", 1); return; }
    setTab(row.f.page, row.f.sub);
    flashOption(row.f.label);
  }

  function runFullSearch() {
    dismissed = true;
    input.blur();
    app.runSearch();
  }

  function key(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      const delta = e.key === "ArrowDown" ? 1 : -1;
      if (activeIdx < 0) activeIdx = delta > 0 ? 0 : rowCount - 1;
      else activeIdx = (activeIdx + delta + rowCount) % rowCount;
      scrollActiveIntoView(activeIdx);
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      if (open && activeIdx >= 0) {
        if (typingMode) {
          if (activeIdx < quickItems.length) pickQuick(quickItems[activeIdx]);
          else if (activeIdx < quickItems.length + settingRows.length) pickSetting(settingRows[activeIdx - quickItems.length]);
          else runFullSearch();
        } else if (activeIdx < idleItems.length) {
          pickIdle(idleItems[activeIdx]);
        }
        return;
      }
      runFullSearch();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      if (open && activeIdx >= 0) {
        activeIdx = -1;
        return;
      }
      if (app.searchQuery) app.setQuery("");
      else input.blur();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="sf" bind:this={fieldEl} class:focused class:wide={width == null} style:width={width ? `${width}px` : undefined} data-no-drag data-part="search-field" use:liquid
  onclick={(e) => { if (!(e.target as HTMLElement)?.closest("button, .dd")) input?.focus(); }}>
  <Icon name="search" size={width == null ? 16 : 15} color="rgba(255,255,255,.55)" />
  <input bind:this={input} id="search-input" value={app.searchQuery} placeholder={priv ? t("search.placeholder_private") : t("search.placeholder")} spellcheck="false" autocomplete="off"
    role="combobox" aria-expanded={open} aria-autocomplete="list" aria-controls={open ? "search-options" : undefined}
    aria-activedescendant={open && activeIdx >= 0 ? `search-option-${activeIdx}` : undefined}
    oninput={(e) => { app.setQuery(e.currentTarget.value); pulseSkinType(fieldEl); }}
    onfocus={() => { focused = true; dismissed = false; activeIdx = -1; }}
    onblur={() => setTimeout(() => { if (document.activeElement !== input) focused = false; }, 120)}
    onkeydown={key} />
  {#if app.searchQuery}
    <button class="clr" type="button" aria-label={t("tip.x")} transition:scale={{ duration: 160, start: 0.6 }}
      onpointerdown={(e) => e.preventDefault()}
      onclick={() => { app.setQuery(""); input?.focus(); }}>
      <Icon name="x" size={width == null ? 13 : 12} />
    </button>
  {/if}
  {#if isTauri()}
    <IconButton name="audio-lines" class="identify" size={width == null ? 19 : 16} box={width == null ? 30 : 24}
      label={t("identify.title")} onclick={() => { dismissed = true; input.blur(); app.identifyOpen = true; }} />
  {/if}
  {#if width && !app.searchQuery}<span class="kbd mono" transition:fade={{ duration: 140 }}>{shortcut()}</span>{/if}

  {#if open}
    <div data-part="search-popup" use:liquid={"panel"} id="search-options" class="dd" role="listbox" bind:this={ddEl} use:smoothSize={{ axis: "y" }} in:glassDrop out:glassDrop={{ duration: 130 }}>
      <div class="dd-in scroll" use:fadeEdges={{ top: 10, bottom: 10, minOverflow: 8 }}>
        {#if typingMode}
          <div class="dh hrow">{#if quickItems.length}<span>{t("search.quick_jump")}</span>{/if}<PrivateSearchPill onpick={() => input?.focus()} /></div>
          {#each quickItems as item, i}
            <div
              class="it"
              style:--i={i}
              class:hi={activeIdx === i}
              id="search-option-{i}" data-dd-idx={i}
              role="option"
              aria-selected={activeIdx === i}
              tabindex="-1"
              onpointerdown={(e) => { e.preventDefault(); if (e.button === 0) pickQuick(item); }}
              oncontextmenu={(e) => quickMenu(e, item)}
            >
              <span class="art">
                {#if item.kind === "list"}
                  <ListCover list={item.list} size={36} />
                {:else if item.kind === "artist"}
                  <ArtistAvatar name={item.name} track={item.track} size={36} iconSize={16} />
                {:else if item.kind === "song"}
                  <Cover track={item.track} size={36} radius={4} />
                  <span class="po"><Icon name="play" size={14} color="#fff" /></span>
                {:else}
                  <span class="ph sm"><Icon name={item.icon} size={16} color="rgba(255,255,255,.72)" /></span>
                {/if}
              </span>
              <span class="tx">
                <span class="t trunc">
                  {item.kind === "list" ? item.title : item.kind === "artist" ? item.name : item.kind === "song" ? item.track.title : item.label}
                </span>
                <span class="s trunc" use:watchArtists={item.kind === "song" ? item.track : null}>
                  {#if item.kind === "list"}
                    {item.list.kind === "album" ? `${t("list.kind.album")} · ${item.sub}` : `${t("list.kind.playlist")} · ${item.list.kind === "playlist" ? tf("common.n_songs", { n: Number(item.sub) }) : item.sub}`}
                    {#if item.list.kind === "playlist"}<PlaylistDate value={app.playlist(item.list.id)?.created_at} />{/if}
                  {:else if item.kind === "artist"}
                    {t("search.kind.artist")}
                  {:else if item.kind === "song"}
                    {t("search.kind.song")} · {artistLine(item.track)}
                  {:else}
                    {item.kind === "action" ? item.sub : t("search.kind.page")}
                  {/if}
                </span>
              </span>
              {#if activeIdx === i}<span class="kbd mono">Enter</span>
              {:else if item.kind === "action"}<Icon name="chevron-right" size={14} color="var(--dim)" />
              {:else}<span class="tag">{item.kind === "list" ? (item.list.kind === "album" ? t("list.kind.album") : t("list.kind.playlist")) : item.kind === "artist" ? t("search.kind.artist") : item.kind === "song" ? t("search.kind.song") : t("search.kind.page")}</span>{/if}
            </div>
          {/each}
          {#if settingRows.length}
            <div class="dh" class:dh2={quickItems.length > 0}>{t("nav.settings")}</div>
            {#each settingRows as row, j (row.kind === "opt" ? row.f.key : "plugins")}
              {@const i = quickItems.length + j}
              {@const tog = row.kind === "opt" ? quickToggle(row.f.key) : null}
              <div
                class="it"
                style:--i={i}
                class:hi={activeIdx === i}
                id="search-option-{i}" data-dd-idx={i}
                role="option"
                aria-selected={activeIdx === i}
                tabindex="-1"
                onpointerdown={(e) => { e.preventDefault(); if (e.button === 0) pickSetting(row); }}
              >
                <span class="ph sm"><Icon name={row.kind === "plugins" ? "puzzle" : "settings"} size={16} color="rgba(255,255,255,.72)" /></span>
                <span class="tx">
                  {#if row.kind === "opt"}
                    <span class="t trunc">{row.f.label}</span>
                    <span class="s trunc">{crumb(row.f.page, row.f.sub)}</span>
                  {:else}
                    <span class="t trunc">{t("settings.plugin_hint")}</span>
                  {/if}
                </span>
                {#if activeIdx === i}<span class="kbd mono">Enter</span>{/if}
                {#if tog}
                  <span class="tg"><Tog on={tog.on()} label={row.kind === "opt" ? row.f.label : ""} /></span>
                {:else if row.kind === "opt" && activeIdx !== i}
                  <span class="tag">{t("nav.settings")}</span>
                {/if}
              </div>
            {/each}
          {/if}
          <div class="dsep"></div>
          <div
            class="it qrun"
            class:hi={activeIdx === quickItems.length + settingRows.length}
            id="search-option-{quickItems.length + settingRows.length}" data-dd-idx={quickItems.length + settingRows.length}
            role="option"
            aria-selected={activeIdx === quickItems.length + settingRows.length}
            tabindex="-1"
            onpointerdown={(e) => { e.preventDefault(); runFullSearch(); }}
          >
            <span class="ph sm"><Icon name="search" size={15} color="var(--accent)" /></span>
            <span class="tx">
              <span class="t trunc">{tf("search.search_for", { q: trimmed })}</span>
            </span>
            {#if activeIdx < 0 || activeIdx === rowCount - 1}<span class="kbd mono">Enter</span>{/if}
          </div>
        {:else}
          <div class="dh hrow"><span>{history ? t("search.history") : t("search.recently_played")}</span><PrivateSearchPill onpick={() => input?.focus()} /></div>
          {#each idleItems as item, i}
            <div
              class="it"
              style:--i={i}
              class:hi={activeIdx === i}
              id="search-option-{i}" data-dd-idx={i}
              role="option"
              aria-selected={activeIdx === i}
              tabindex="-1"
              onpointerdown={(e) => { e.preventDefault(); pickIdle(item); }}
            >
              <span class="art">
                {#if item.kind === "song"}
                  <Cover track={item.track} size={44} radius={4} />
                  <span class="po"><Icon name="play" size={16} color="#fff" /></span>
                {:else if item.kind === "artist"}
                  <ArtistAvatar name={item.name} track={item.track} size={44} iconSize={18} />
                {:else}
                  <span class="ph"><Icon name={profileHandle(item) ? "user-round" : "search"} size={18} color="rgba(255,255,255,.6)" /></span>
                {/if}
              </span>
              <span class="tx">
                <span class="t trunc">{item.kind === "song" ? item.track.title : item.kind === "artist" ? item.name : item.text}</span>
                <span class="s trunc" use:watchArtists={item.kind === "song" ? item.track : null}>{item.kind === "song" ? `${t("search.kind.song")} • ${artistLine(item.track)}` : item.kind === "artist" ? t("search.kind.artist") : profileHandle(item) ? t("search.kind.profile") : t("search.kind.query")}</span>
              </span>
              {#if activeIdx === i}<span class="kbd mono">Enter</span>{/if}
              {#if history}
                <button class="x" aria-label={t("tip.x")} onpointerdown={(e) => { e.preventDefault(); e.stopPropagation(); app.removeSearchHistory(i); }}><Icon name="x" size={14} color="rgba(255,255,255,.7)" /></button>
              {/if}
            </div>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .sf { position: relative; display: flex; align-items: center; gap: 10px; max-width: 100%; height: 32px; padding: 0 4px 0 12px; border-radius: 8px; background: #141414; border: 1px solid transparent; font-size: var(--sm); cursor: text; transition: border-color .18s var(--ease), background-color .18s var(--ease), box-shadow .22s var(--ease); }
  .sf:hover { background: #18181a; }
  .sf > :global(svg:first-child) { transition: transform .22s var(--ease); }
  .sf.focused > :global(svg:first-child) { transform: scale(1.1); }
  .sf.wide { width: 100%; height: 40px; padding: 0 6px 0 14px; }
  .sf.focused { border-color: rgba(255, 255, 255, .22); background: #18181a; box-shadow: 0 0 0 3px rgba(255, 255, 255, .04); }
  input { flex: 1; min-width: 0; height: 100%; background: none; border: 0; outline: none; color: rgba(255, 255, 255, .95); font-size: var(--sm); line-height: normal; padding: 0; }
  input::placeholder { color: rgba(255, 255, 255, .55); }
  .clr { flex: none; width: 22px; height: 22px; border-radius: 5px; display: grid; place-items: center; background: rgba(255, 255, 255, .14); color: rgba(255, 255, 255, .88); transition: background-color .12s, transform .12s; }
  .clr:hover { background: rgba(255, 255, 255, .24); }
  .clr:active { transform: scale(.92); }
  .sf.wide .clr { width: 26px; height: 26px; }
  :global(html:is(.liquid-glass, .music-style)) .sf > .kbd { display: none; }
  :global(html:is(.liquid-glass, .music-style)) .sf > .clr { border-radius: 50%; }
  .kbd { flex: none; height: 22px; padding: 0 6px; display: flex; align-items: center; border-radius: 5px; background: rgba(255, 255, 255, .08); font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .55); }
  .dd { position: absolute; top: 38px; left: 0; right: 0; border-radius: 10px; background: #18181b; box-shadow: 0 14px 36px rgba(0, 0, 0, .55); overflow: hidden; z-index: 50; cursor: default; }
  .dd-in { max-height: 440px; padding: 8px; display: flex; flex-direction: column; gap: 2px; }
  /* Rows slide in one after another when the list opens. */
  .dh, .it { animation: rise-in .26s var(--ease) backwards; animation-delay: calc(min(var(--i, 0), 8) * 22ms + 40ms); }
  .dh { padding: 4px 8px 6px; font-size: calc(11.5px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .45); }
  .it { display: flex; align-items: center; gap: 11px; padding: 6px 8px; border-radius: 7px; cursor: pointer; transition: background-color .1s, transform .16s var(--ease); }
  .it:active { transform: scale(.985); }
  .it:is(.hi, :hover) { background: rgba(255, 255, 255, .09); }
  .art { position: relative; flex: none; display: grid; place-items: center; }
  .po { position: absolute; inset: 0; border-radius: 4px; display: grid; place-items: center; background: rgba(0, 0, 0, .45); opacity: 0; transition: opacity .12s; }
  .it:is(.hi, :hover) .po { opacity: 1; }
  .ph { width: 44px; height: 44px; border-radius: 6px; background: rgba(255, 255, 255, .07); display: grid; place-items: center; }
  .ph.sm { width: 36px; height: 36px; }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .t { font-size: var(--md); font-weight: 500; color: #fff; }
  .s { font-size: var(--xs); color: rgba(255, 255, 255, .58); }
  .tag { flex: none; padding: 2px 7px; border-radius: 5px; background: rgba(255, 255, 255, .06); font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .52); }
  .dh2 { padding-top: 10px; }
  /* The pill sits as far from the right edge as from the top (8 px). */
  .hrow { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding-top: 0; padding-right: 0; padding-bottom: 4px; }
  .hrow > :global(.pp) { margin-left: auto; }
  .tg { flex: none; display: flex; pointer-events: none; }
  .dsep { height: 1px; margin: 4px 6px; background: rgba(255, 255, 255, .07); }
  .x { flex: none; width: 28px; height: 28px; border-radius: 6px; display: grid; place-items: center; opacity: 0; visibility: hidden; transition: opacity .12s; }
  .it:is(.hi, :hover) .x, .it:focus-within .x { opacity: 1; visibility: visible; }
  .x:hover { background: rgba(255, 255, 255, .1); }
</style>

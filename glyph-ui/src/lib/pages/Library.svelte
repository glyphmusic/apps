<script lang="ts">
  import PlaylistDate from "../components/PlaylistDate.svelte";
  // lists/library.rs library: heading + inline quick filter & sort + actions,
  // tiles (Liked, Recent, Downloads, own playlists, saved albums), followed
  // artists below. Phones (compact.rs library): filter chips Playlists / Albums / Artists.
  import { textMatcher } from "../fuzzy";
  import { scale, slide } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import SearchToggle from "../components/SearchToggle.svelte";
  import Button from "../components/Button.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import ListCover from "../components/ListCover.svelte";
  import FolderCover from "../components/FolderCover.svelte";
  import SectionTitle from "../components/SectionTitle.svelte";
  import Chip from "../components/Chip.svelte";
  import PluginSlot from "../components/PluginSlot.svelte";
  import Select from "../settings/Select.svelte";
  import Spin from "../settings/Spin.svelte";
  import ArtistCard from "./lists/ArtistCard.svelte";
  import InviteCards from "./lists/InviteCards.svelte";
  import { app } from "../state.svelte";
  import { phone } from "../compact/cstate.svelte";
  import { onWeb } from "../web";
  import { openShortcut, shortcutMenu, shortcutName, shortcuts, shortcutsIn } from "./local/local.svelte";
  import { ink } from "../ui.svelte";
  import { t, tf } from "../i18n.svelte";
  import { adv } from "../settings/advanced.svelte";
  import { sameList, type ListKey } from "../api/types";
  import { scopeKey } from "./lists/actions";
  import { compareNames, filterAndSortTiles, filterArtists, type LibrarySort, type LibraryTile } from "./lists/library-filter";
  import { mg, migrateRunning, serviceOf } from "../settings/migrate-state.svelte";

  const running = $derived(migrateRunning());
  const runSvc = $derived(running && mg.service ? serviceOf(mg.service) : null);
  const runPct = $derived(running && running.total > 0 ? Math.min(100, Math.round((running.done * 100) / running.total)) : 0);

  const touch = $derived(app.platform === "android" || app.platform === "ios");
  // Open folder (null = top level); a folder deleted elsewhere closes.
  const folder = $derived(app.libraryFolder ? app.folder(app.libraryFolder) ?? null : null);
  $effect(() => { if (app.libraryFolder && !folder) app.libraryFolder = null; });
  const folders = $derived(app.library.folders ?? []);
  const inFolder = $derived(new Set(folders.flatMap((f) => f.playlists)));
  const filter = $derived(app.compact ? app.libraryTab : 0);

  let filterOpen = $state(false);
  let filterQ = $state("");
  let sort = $state<LibrarySort>("default");
  let libEl: HTMLDivElement | undefined = $state();
  let searchToggle: ReturnType<typeof SearchToggle> | undefined = $state();

  type LibraryView = "tiles" | "cards" | "list";
  const LIBRARY_VIEW_KEY = "glyph.library.view";
  function initialLibraryView(): LibraryView {
    try {
      const saved = localStorage.getItem(LIBRARY_VIEW_KEY);
      if (saved === "tiles" || saved === "cards" || saved === "list") return saved;
    } catch { /* browser storage can be unavailable */ }
    return app.compact ? "list" : "tiles";
  }
  let viewMode = $state<LibraryView>(initialLibraryView());
  const coverSize = $derived(viewMode === "tiles" ? 168 : viewMode === "cards" ? 92 : 56);
  function setViewMode(next: LibraryView) {
    viewMode = next;
    try { localStorage.setItem(LIBRARY_VIEW_KEY, next); } catch { /* ignore storage failures */ }
  }

  const sortOptions = $derived([
    { value: "default" as LibrarySort, label: t("library.sort.default"), icon: "pin" },
    { value: "name" as LibrarySort, label: t("library.sort.name"), icon: "arrow-up-down" },
    { value: "songs" as LibrarySort, label: t("library.sort.songs"), icon: "list-music" },
  ]);

  function clearFilter(close = true) {
    filterQ = "";
    if (close) filterOpen = false;
  }

  const searching = $derived(filterQ.trim().length > 0);
  const rawTiles = $derived.by<LibraryTile[]>(() => {
    const out: { l: ListKey; kind: string }[] = [];
    const pl = t("list.kind.playlist");
    if (folder) {
      for (const p of app.folderPlaylists(folder.id)) out.push({ l: { kind: "playlist", id: p.id }, kind: t(scopeKey(p)) });
    } else if (filter <= 1) {
      out.push({ l: { kind: "liked" }, kind: pl });
      if (filter === 0 && app.library.recent.length) out.push({ l: { kind: "recent" }, kind: pl });
      if (filter === 0 && app.library.downloads.length) out.push({ l: { kind: "downloads" }, kind: pl });
      // Playlists in a folder show inside it; a search finds them anyway.
      for (const p of app.library.playlists) {
        if (isSmartPlaylist(p.id) || (inFolder.has(p.id) && !searching)) continue;
        out.push({ l: { kind: "playlist", id: p.id }, kind: t(scopeKey(p)) });
      }
    }
    if (!folder && (filter === 0 || filter === 2)) {
      for (const k of app.library.saved_albums) out.push({ l: k, kind: k.kind === "album" ? `${t("list.kind.album")} · ${k.artist}` : t("list.kind.album") });
    }
    const rank = (l: ListKey) => { const i = app.library.pinned.findIndex((p) => sameList(p, l)); return i < 0 ? Infinity : i; };
    return out.map((x, i) => ({
      l: x.l,
      kind: x.kind,
      title: app.listTitle(x.l),
      count: app.listTracks(x.l).length,
      pinRank: rank(x.l),
      origIndex: i,
    }));
  });

  const tiles = $derived(filterAndSortTiles(rawTiles, filterQ, sort));
  const rawFollowed = $derived(!folder && (filter === 0 || filter === 3) ? app.library.followed : []);
  const followed = $derived(filterArtists(rawFollowed, filterQ, sort));
  // Folders sit after Liked Songs / Recent / Downloads and pinned lists
  // (default order), or first in the other sort orders.
  const folderTiles = $derived.by(() => {
    if (folder || filter > 1) return [];
    const q = filterQ.trim().toLowerCase();
    const matches = textMatcher(q);
    const out = q ? folders.filter((f) => matches(f.name)) : [...folders];
    if (sort === "name") out.sort((a, b) => compareNames(a.name, b.name));
    if (sort === "songs") {
      const counts = new Map(out.map((f) => [f.id, app.folderPlaylists(f.id).reduce((n, p) => n + p.tracks.length, 0)]));
      out.sort((a, b) => counts.get(b.id)! - counts.get(a.id)!);
    }
    return out;
  });
  const isHead = ({ l, pinRank }: LibraryTile) => l.kind === "liked" || l.kind === "recent" || l.kind === "downloads" || pinRank < Infinity;
  const headTiles = $derived(sort === "default" ? tiles.filter(isHead) : []);
  const restTiles = $derived(sort === "default" ? tiles.filter((x) => !isHead(x)) : tiles);
  // "Local files" folders added to the library on this device.
  const localTiles = $derived.by(() => {
    if (filter > 1 || onWeb() || app.platform === "ios") return [];
    const matches = textMatcher(filterQ.trim().toLowerCase());
    // Inside a library folder: the ones moved there (a search finds all of them).
    const out = (searching ? shortcuts() : shortcutsIn(folder?.id ?? null)).filter((x) => !filterQ.trim() || matches(shortcutName(x)));
    return out.sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned));
  });
  const filterEmpty = $derived(searching && tiles.length === 0 && followed.length === 0 && folderTiles.length === 0 && localTiles.length === 0);

  // ---- drag a playlist onto a folder (desktop) ----
  const DRAG_TYPE = "application/x-glyph-playlist";
  const canDrag = $derived(!touch && !app.compact);
  let dragId = $state<string | null>(null);
  let dropOn = $state<string | null>(null);
  function dragStart(e: DragEvent, l: ListKey) {
    if (l.kind !== "playlist" || !e.dataTransfer) return;
    dragId = l.id;
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData(DRAG_TYPE, l.id);
  }
  function dragEnd() { dragId = null; dropOn = null; }
  function dragOver(e: DragEvent, target: string) {
    if (!dragId || !e.dataTransfer?.types.includes(DRAG_TYPE)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    dropOn = target;
  }
  function dragLeave(e: DragEvent, target: string) {
    const to = e.relatedTarget as Node | null;
    if (dropOn === target && !(to && (e.currentTarget as HTMLElement).contains(to))) dropOn = null;
  }
  /** `target`: folder id, or "" for "out of the folder" (the back button). */
  function drop(e: DragEvent, target: string) {
    const id = e.dataTransfer?.getData(DRAG_TYPE) || dragId;
    e.preventDefault();
    dragEnd();
    if (id) app.movePlaylistToFolder(id, target || null);
  }

  function folderMenu(e: MouseEvent, id: string) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: app.folderTracks(id)[0] ?? null, folder: id });
  }
  function openFolder(id: string) {
    clearFilter(true);
    app.libraryFolder = id;
  }

  function menu(e: MouseEvent, l: ListKey) {
    e.preventDefault(); e.stopPropagation();
    const first = app.listTracks(l)[0];
    if (!first && l.kind !== "playlist") return;
    app.openCtx({ x: e.clientX, y: e.clientY, track: first ?? null, list: l });
  }
  function openLibraryMenu(e: MouseEvent) {
    if (e.defaultPrevented) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, [contenteditable], button, a, [role='button'], [role='menuitem'], [data-part='menu']")) return;
    e.preventDefault();
    e.stopPropagation();
    app.openCtx({
      x: e.clientX,
      y: e.clientY,
      track: null,
      library: {
        folder: folder?.id ?? null,
        sort,
        onSort: !app.compact ? (s) => (sort = s) : undefined,
        onFilter: !app.compact
          ? () => {
              libEl?.closest(".page-scroll")?.scrollTo({ top: 0, behavior: "smooth" });
              searchToggle?.focus();
            }
          : undefined,
      },
    });
  }
  $effect(() => {
    const host = (libEl?.closest(".page-scroll") as HTMLElement | null) ?? libEl;
    if (!host) return;
    host.addEventListener("contextmenu", openLibraryMenu);
    return () => host.removeEventListener("contextmenu", openLibraryMenu);
  });
  const pick = (f: number) => {
    const next = app.libraryTab === f ? 0 : f;
    app.libraryTab = next;
    phone.libFilter = next;
  };

  import { isSmartPlaylist } from "../smart-library.svelte";
  import SmartLists from "./lists/SmartLists.svelte";
  import { editRule, smart } from "../smart-library.svelte";
  type LibAction = "smart" | "local" | "migrate" | "stats" | "taste" | "new" | "folder";
  const actionOptions = $derived.by(() => {
    const opts: { value?: LibAction; label?: string; icon?: string; sep?: boolean }[] = [];
    if (app.platform !== "ios" && !onWeb()) opts.push({ value: "local", label: t("local.title"), icon: "hard-drive" });
    if (!onWeb()) opts.push({ value: "migrate", label: t("library.migrate"), icon: "arrow-right-left" });
    opts.push({ value: "taste", label: t("taste.title"), icon: "sparkles" });
    if (adv.on) opts.push({ value: "stats", label: t("stats.title"), icon: "chart-column" });
    opts.push({ sep: true });
    opts.push({ value: "smart", label: t("smart.new"), icon: "sparkles" });
    opts.push({ value: "new", label: t("library.playlist.new"), icon: "plus" });
    opts.push({ value: "folder", label: t("library.folder.new"), icon: "folder-plus" });
    return opts;
  });
  function pickAction(v: LibAction | null) {
    if (v === "smart") { clearFilter(); app.libraryTab = 0; editRule(); }
    else if (v === "local") app.navigate("local");
    else if (v === "migrate") app.openSettings("migrate");
    else if (v === "taste") app.navigate("taste");
    else if (v === "stats") app.navigate("stats");
    else if (v === "new") app.nameDialog = { tracks: [], rename: null, initial: "" };
    else if (v === "folder") app.newFolder();
  }

  type FolderAction = "rename" | "delete" | "new";
  const folderOptions = $derived([
    { value: "new" as FolderAction, label: t("library.playlist.new"), icon: "plus" },
    { sep: true },
    { value: "rename" as FolderAction, label: t("library.folder.rename"), icon: "pencil" },
    { value: "delete" as FolderAction, label: t("library.folder.delete"), icon: "trash-2" },
  ]);
  async function pickFolderAction(v: FolderAction | null) {
    const f = folder;
    if (!f) return;
    if (v === "rename") app.renameFolderDialog(f.id);
    else if (v === "delete") app.deleteFolder(f.id);
    else if (v === "new") {
      app.nameDialog = {
        tracks: [], rename: null, initial: "",
        onSubmit: async (name: string) => {
          const id = await app.createPlaylist(name, []);
          if (id) await app.movePlaylistToFolder(id, f.id);
        },
      };
    }
  }
</script>

{#snippet listTile({ l, kind, title, count, pinRank }: LibraryTile)}
  <button data-part="library-card" class="tile" data-kind={l.kind} class:dragging={l.kind === "playlist" && dragId === l.id} onclick={() => app.openListView(l)} oncontextmenu={(e) => menu(e, l)}
    draggable={canDrag && l.kind === "playlist"} ondragstart={(e) => dragStart(e, l)} ondragend={dragEnd}>
    <span data-part="card-art" class="art">
      <ListCover list={l} size={coverSize} />
      {#if pinRank < Infinity}<span class="pin" out:scale={{ duration: 140, start: 0.7 }}><Icon name="pin-fill" size={12} color="var(--accent)" /></span>{/if}
    </span>
    <span data-part="card-title" class="tl trunc">{title}</span>
    <span data-part="card-subtitle" class="sub trunc">{kind} · {tf("common.n_songs", { n: count })}</span>
    {#if l.kind === "playlist" && app.playlist(l.id)?.created_at}
      <span data-part="card-subtitle" class="sub"><PlaylistDate value={app.playlist(l.id)?.created_at} separate={false} /></span>
    {/if}
  </button>
{/snippet}

<div class="lib" data-part="library" bind:this={libEl}>
  <div data-part="library-header" class="head">
    {#if folder}
      <div class="fhead">
        <button type="button" class="back" class:drop={dropOn === ""} aria-label={t("library.folder.back")} title={t("library.folder.back")}
          onclick={() => (app.libraryFolder = null)}
          ondragover={(e) => dragOver(e, "")} ondragleave={(e) => dragLeave(e, "")} ondrop={(e) => drop(e, "")}>
          <Icon name="arrow-left" size={16} color="var(--text)" />
        </button>
        <h1 class="ftitle trunc" use:ink>
          <button type="button" class="crumb" onclick={() => (app.libraryFolder = null)}>{t("nav.library")}</button>
          <span class="slash">/</span>
          <span>{folder.name}</span>
        </h1>
      </div>
    {:else}
      <SectionTitle heading title={t("nav.library")} />
    {/if}
    <div data-part="library-actions" class="hacts">
      <div class="view-picker" role="group" aria-label={t("library.view.label")}>
        <IconButton name="rg-grid" size={15} box={30} ariaLabel={t("library.view.tiles")} pressed={viewMode === "tiles"} notip onclick={() => setViewMode("tiles")} />
        <IconButton name="layout-split" size={15} box={30} ariaLabel={t("library.view.cards")} pressed={viewMode === "cards"} notip onclick={() => setViewMode("cards")} />
        <IconButton name="list-music" size={15} box={30} ariaLabel={t("library.view.list")} pressed={viewMode === "list"} notip onclick={() => setViewMode("list")} />
      </div>
      {#if !app.compact}
        <SearchToggle bind:this={searchToggle} bind:value={filterQ} bind:open={filterOpen} placeholder={t("library.filter.placeholder")} size={16} box={32} />
        <Select value={sort} options={sortOptions} onpick={(v) => (sort = v)} />
      {/if}
      {#if folder}
        {@const ft = app.folderTracks(folder.id)}
        {#if ft.length}
          <Button icon="play" onclick={() => app.play(ft, 0, folder.name)}>{t("ctx.play")}</Button>
        {/if}
        <Select value={null as FolderAction | null} label={t("ctx.more")} options={folderOptions} onpick={pickFolderAction} />
      {:else}
        <Select value={null as LibAction | null} label={t("ctx.more")} options={actionOptions} onpick={pickAction} />
      {/if}
    </div>
  </div>

  {#if running && runSvc}
    <button class="trban" transition:slide={{ duration: 180 }} onclick={() => app.openSettings("migrate")}>
      <div class="trtop">
        <Spin />
        <span class="trtx trunc">{tf("migrate.banner.progress", { service: runSvc.name, i: running.index + 1, n: Math.max(1, running.lists) })}</span>
        {#if running.total > 0}
          <span class="mono trpct">{runPct}%</span>
        {/if}
        <span class="trview">{t("migrate.banner.view")}<Icon name="arrow-right" size={12} color="var(--accent)" /></span>
      </div>
      <div class="trbar"><div class="trfill" class:ind={running.total === 0} style:width={running.total > 0 ? `${runPct}%` : undefined}></div></div>
    </button>
  {/if}

  {#if !folder}<InviteCards />{/if}

  <PluginSlot place="library" />

  {#if app.compact && !folder}
    <div class="chips" transition:slide={{ duration: 160 }}>
      <Chip on={filter === 1} onclick={() => pick(1)}>{t("library.filter.playlists")}</Chip>
      <Chip on={filter === 2} onclick={() => pick(2)}>{t("search.filter.albums")}</Chip>
      <Chip on={filter === 3} onclick={() => pick(3)}>{t("search.filter.artists")}</Chip>
    </div>
  {/if}

  {#if !folder && filter <= 1}
    <SmartLists query={filterQ} />
  {/if}
  {#if filterEmpty && !(filter <= 1 && !folder && smart.rules.some((r) => r.name.toLowerCase().includes(filterQ.trim().toLowerCase())))}
    <div class="empty-wrap">
      <EmptyState icon="search" title={t("search.none.title")} sub={t("local.none.sub")}>
        <Button onclick={() => clearFilter(true)}>{t("lyrics.timing.reset")}</Button>
      </EmptyState>
    </div>
  {:else}
    {#if folder && !tiles.length && !localTiles.length && !searching}
      <div class="empty-wrap">
        <EmptyState icon="folder-open" title={t("library.folder.empty.title")} sub={t(touch ? "library.folder.empty.sub_touch" : "library.folder.empty.sub")} />
      </div>
    {:else if tiles.length || folderTiles.length || localTiles.length}
      <div class="grid view-{viewMode}" data-part="library-grid">
        {#each headTiles as tl (JSON.stringify({ ...tl.l, tracks: undefined }))}{@render listTile(tl)}{/each}
        {#each folderTiles as f (f.id)}
          {@const n = app.folderPlaylists(f.id).length}
          <button data-part="library-card" class="tile" data-kind="folder" class:drop={dropOn === f.id} onclick={() => openFolder(f.id)} oncontextmenu={(e) => folderMenu(e, f.id)}
            ondragover={(e) => dragOver(e, f.id)} ondragleave={(e) => dragLeave(e, f.id)} ondrop={(e) => drop(e, f.id)}>
            <span data-part="card-art" class="art"><FolderCover id={f.id} size={coverSize} open={dropOn === f.id} /></span>
            <span data-part="card-title" class="tl trunc">{f.name}</span>
            <span data-part="card-subtitle" class="sub trunc">{t("list.kind.folder")} · {tf(n === 1 ? "library.folder.one_playlist" : "library.folder.n_playlists", { n })}</span>
          </button>
        {/each}
        {#each localTiles as sc (sc.path)}
          <button data-part="library-card" class="tile" data-kind="local" onclick={() => openShortcut(sc.path)} oncontextmenu={(e) => shortcutMenu(e, sc.path)}>
            <span data-part="card-art" class="art lart"><Icon name={sc.icon ?? "folder"} size={viewMode === "tiles" ? 48 : 28} color="rgba(255,255,255,.7)" /></span>
            <span data-part="card-title" class="tl trunc">{shortcutName(sc)}</span>
            <span data-part="card-subtitle" class="sub trunc">{#if sc.pinned}<Icon name="pin-fill" size={11} color="var(--accent)" /> {/if}{t("local.title")}</span>
          </button>
        {/each}
        {#each restTiles as tl (JSON.stringify({ ...tl.l, tracks: undefined }))}{@render listTile(tl)}{/each}
      </div>
    {/if}

    {#if followed.length}
      <div data-part="library-artists" class="artists">
        <SectionTitle icon="user-round" title={t("library.artists")} />
        <div class="grid" data-part="library-grid">
          {#each followed as name (name)}<ArtistCard {name} />{/each}
        </div>
      </div>
    {/if}
  {/if}
</div>

<style>
  .lib { display: flex; flex-direction: column; gap: 18px; }
  .head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; }
  .hacts { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
  .view-picker { display: flex; align-items: center; gap: 2px; padding: 2px; border: 1px solid rgba(255, 255, 255, .09); border-radius: 9px; background: rgba(255, 255, 255, .035); }
  .view-picker :global(.ib[aria-pressed="true"]) { color: var(--text); background: rgba(255, 255, 255, .12); }
  .empty-wrap { padding-top: 12px; }
  .trban {
    display: flex; flex-direction: column; gap: 8px; padding: 11px 14px; border-radius: 10px;
    background: rgba(255, 255, 255, .045); border: 1px solid rgba(255, 255, 255, .07);
    text-align: left; transition: background-color .14s ease-out, border-color .14s ease-out;
  }
  .trban:hover { background: rgba(255, 255, 255, .075); border-color: rgba(255, 255, 255, .13); }
  .trtop { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .trtx { flex: 1; min-width: 0; font-size: calc(13px * var(--k)); font-weight: 500; color: #fff; }
  .trpct { font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .65); }
  .trview { display: inline-flex; align-items: center; gap: 4px; font-size: calc(12px * var(--k)); font-weight: 500; color: var(--accent); flex: none; }
  .trbar { height: 4px; width: 100%; border-radius: 999px; background: rgba(255, 255, 255, .08); overflow: hidden; }
  .trfill { height: 100%; border-radius: 999px; background: var(--accent); transition: width .18s ease-out; }
  .trfill.ind { width: 35%; animation: trslide 1.2s ease-in-out infinite; }
  @keyframes trslide { 0% { transform: translateX(-110%); } 100% { transform: translateX(300%); } }
  .chips { display: flex; gap: 8px; }
  .grid { display: flex; flex-wrap: wrap; gap: 8px; margin-left: -8px; }
  .tile { flex: none; width: 184px; padding: 8px; border-radius: 10px; display: flex; flex-direction: column; gap: 4px; transition: background-color .12s ease-out; animation: rise-in .25s var(--ease) both; }
  .tile:hover, .tile.drop { background: rgba(255, 255, 255, .05); }
  .tile.dragging { opacity: .45; }
  .fhead { display: flex; align-items: center; gap: 8px; min-width: 0; flex: 1; }
  .back { flex: none; width: 32px; height: 32px; border-radius: 8px; display: grid; place-items: center; background: #222226; transition: background-color .12s ease-out, transform .16s var(--ease); }
  .back:hover { background: #2e2e34; }
  .back:active { background: #3a3a40; }
  .back.drop { background: color-mix(in srgb, var(--accent) 30%, transparent); transform: scale(1.08); }
  .ftitle { margin: 0; min-width: 0; font-size: calc(24px * var(--k)); line-height: 1.25; font-weight: 700; color: var(--text); }
  .crumb { font: inherit; color: var(--dim); transition: color .12s ease-out; }
  .crumb:hover { color: var(--text); }
  .slash { padding: 0 6px; color: var(--faint); font-weight: 500; }
  .art { position: relative; display: block; }
  .lart { width: 168px; height: 168px; border-radius: 8px; background: rgba(var(--ink), .08); display: grid; place-items: center; }
  .pin { position: absolute; top: 8px; right: 8px; width: 24px; height: 24px; border-radius: 6px; background: rgba(0, 0, 0, .6); display: grid; place-items: center; animation: pop .26s var(--ease); }
  .tl { padding-top: 6px; font-size: var(--md); font-weight: 500; color: var(--text); }
  .sub { font-size: var(--sm); color: var(--dim); }
  .artists { display: flex; flex-direction: column; gap: 10px; padding-top: 10px; }
  .grid.view-cards { gap: 10px; }
  .view-cards .tile { width: 280px; min-height: 108px; display: grid; grid-template-columns: 92px minmax(0, 1fr); grid-template-rows: auto auto auto; column-gap: 10px; align-content: center; }
  .view-cards .art { grid-row: 1 / -1; }
  .view-cards .lart { width: 92px; height: 92px; }
  .view-cards .tl { padding-top: 0; align-self: end; }
  .view-cards .sub { align-self: start; }
  .grid.view-list { display: grid; grid-template-columns: minmax(0, 1fr); gap: 2px; margin-left: 0; }
  .view-list .tile { width: 100%; min-height: 68px; padding: 6px 10px; display: grid; grid-template-columns: 56px minmax(0, 1fr) auto; grid-template-rows: auto auto; column-gap: 12px; align-items: center; }
  .view-list .art { grid-row: 1 / -1; }
  .view-list .lart { width: 56px; height: 56px; }
  .view-list .tl { padding-top: 0; align-self: end; }
  .view-list .sub { align-self: start; }
  .view-list .tile > :global(.sub:last-child) { grid-column: 3; grid-row: 1 / -1; align-self: center; }
  .view-list .pin { top: 4px; right: 4px; }
  @media (max-width: 760px) {
    .view-picker { order: 2; }
    .view-cards .tile { width: min(280px, calc(100vw - 80px)); }
  }
</style>

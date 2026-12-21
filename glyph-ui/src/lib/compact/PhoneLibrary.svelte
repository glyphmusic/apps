<script lang="ts">
  // compact.rs library: chips Playlists / Albums / Artists (tap again = all),
  // then rows: 56 px cover, title 15, "Playlist · 12 songs" 12.5 dim with a
  // pink pin when pinned; pinned lists first; followed artists round.
  // Folders: rows after Liked Songs / pinned lists with the folder picture; a
  // tap opens the folder (back row with its name, its playlists below;
  // Android back closes it). Playlists inside a folder leave the top level.
  import { fade } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import { openRule, smart, isSmartPlaylist } from "../smart-library.svelte";
  import Chip from "../components/Chip.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import ListCover from "../components/ListCover.svelte";
  import FolderCover from "../components/FolderCover.svelte";
  import { artistTrack } from "../pages/lists/actions";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { sameList, type ListKey } from "../api/types";
  import { phone } from "./cstate.svelte";
  import InviteCards from "../pages/lists/InviteCards.svelte";
  import { openShortcut, shortcutMenu, shortcutName, shortcuts, shortcutsIn } from "../pages/local/local.svelte";
  import type { LocalShortcut } from "../api/types";
  const f = $derived(phone.libFilter);
  type LibraryView = "tiles" | "cards" | "list";
  const LIBRARY_VIEW_KEY = "glyph.library.view";
  function initialLibraryView(): LibraryView {
    try {
      const saved = localStorage.getItem(LIBRARY_VIEW_KEY);
      if (saved === "tiles" || saved === "cards" || saved === "list") return saved;
    } catch { /* browser storage can be unavailable */ }
    return "list";
  }
  let viewMode = $state<LibraryView>(initialLibraryView());
  let stageWidth = $state(0);
  // Two columns, minus the slot padding, column gap and each button's padding.
  const tileSize = $derived(stageWidth ? (stageWidth - 2 * 12 - 8) / 2 - 2 * 8 : 160);
  const coverSize = $derived(viewMode === "tiles" ? tileSize : viewMode === "cards" ? 76 : 56);
  function setViewMode(next: LibraryView) {
    viewMode = next;
    try { localStorage.setItem(LIBRARY_VIEW_KEY, next); } catch { /* ignore storage failures */ }
  }
  const set = (n: number) => {
    const next = phone.libFilter === n ? 0 : n;
    phone.libFilter = next;
    app.libraryTab = next;
  };
  const folder = $derived(app.libraryFolder ? app.folder(app.libraryFolder) ?? null : null);
  $effect(() => { if (app.libraryFolder && !folder) app.libraryFolder = null; });
  // Library search (header bar): matches names; playlists inside folders show too.
  const q = $derived(phone.libQuery.trim().toLowerCase());
  const hit = (name: string) => !q || name.toLowerCase().includes(q);
  const rules = $derived(!folder && f <= 1 ? smart.rules.filter((r) => hit(r.name)) : []);
  const inFolder = $derived(q ? new Set<string>() : new Set((app.library.folders ?? []).flatMap((x) => x.playlists)));
  const folders = $derived(!folder && f <= 1 ? (app.library.folders ?? []).filter((x) => hit(x.name)) : []);
  // "Local files" folders added to the library on this device; pinned ones sit with the pinned lists.
  // Inside a library folder: the ones moved there (a search finds all of them).
  const locals = $derived(f <= 1 && app.platform !== "ios" ? (q ? shortcuts() : shortcutsIn(folder?.id ?? null)).filter((x) => hit(shortcutName(x))) : []);
  const lists = $derived.by(() => {
    const out: { list: ListKey; sub: string }[] = [];
    const pl = t("list.kind.playlist");
    if (folder) {
      for (const p of app.folderPlaylists(folder.id)) out.push({ list: { kind: "playlist", id: p.id }, sub: `${pl} · ${tf("common.n_songs", { n: p.tracks.length })}` });
      return out.filter((x) => hit(app.listTitle(x.list)));
    }
    if (f <= 1) {
      out.push({ list: { kind: "liked" }, sub: `${pl} · ${tf("common.n_songs", { n: app.library.liked.length })}` });
      if (f === 0 && app.library.recent.length) out.push({ list: { kind: "recent" }, sub: pl });
      if (f === 0 && app.library.downloads.length) out.push({ list: { kind: "downloads" }, sub: `${pl} · ${tf("common.n_songs", { n: app.library.downloads.length })}` });
      for (const p of app.library.playlists) {
        if (isSmartPlaylist(p.id) || inFolder.has(p.id)) continue;
        out.push({ list: { kind: "playlist", id: p.id }, sub: `${pl} · ${tf("common.n_songs", { n: p.tracks.length })}` });
      }
    }
    if (f === 0 || f === 2) for (const a of app.library.saved_albums) out.push({ list: a, sub: a.kind === "album" ? `${t("list.kind.album")} · ${a.artist}` : t("list.kind.album") });
    // Pinned lists show here too, as in the sidebar on a computer (an album
    // pinned without saving it, Recent or Downloads under a filter, ...).
    if (f === 0) for (const p of app.library.pinned) {
      if (p.kind === "playlist" && (isSmartPlaylist(p.id) || inFolder.has(p.id))) continue;
      if (out.some((x) => sameList(x.list, p))) continue;
      const n = app.listTracks(p).length;
      out.push({ list: p, sub: p.kind === "album" ? `${t("list.kind.album")} · ${p.artist}` : `${pl} · ${tf("common.n_songs", { n })}` });
    }
    const rank = (l: ListKey) => { const i = app.library.pinned.findIndex((p) => sameList(p, l)); return i < 0 ? 1e9 : i; };
    return out.filter((x) => hit(app.listTitle(x.list))).sort((a, b) => rank(a.list) - rank(b.list));
  });
  const artists = $derived(!folder && (f === 0 || f === 3) ? app.library.followed.filter(hit) : []);
  // Liked Songs, Recent, Downloads and pinned lists stay above the folders.
  const headN = $derived.by(() => {
    if (folder) return 0;
    const head = new Set(["liked", "recent", "downloads"]);
    const i = lists.findIndex((x) => !head.has(x.list.kind) && !app.isPinned(x.list));
    return i < 0 ? lists.length : i;
  });
  function folderMenu(e: MouseEvent, id: string) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: app.folderTracks(id)[0] ?? null, folder: id });
  }
  function smartMenu(e: MouseEvent, id: string) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: null, smartRule: id });
  }
  function listMenu(e: MouseEvent, l: ListKey) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: app.listTracks(l)[0] ?? null, list: l });
  }
  function artistMenu(e: MouseEvent, name: string) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: artistTrack(name), artist: name });
  }
  const touch = $derived(app.platform === "android" || app.platform === "ios");
  let stageEl: HTMLDivElement | undefined = $state();
  function openLibraryMenu(e: MouseEvent) {
    if (touch || e.defaultPrevented) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, [contenteditable], button, a, [role='button'], [role='menuitem'], [data-part='menu']")) return;
    e.preventDefault();
    e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: null, library: { folder: folder?.id ?? null } });
  }
  $effect(() => {
    const host = (stageEl?.closest(".main") as HTMLElement | null) ?? stageEl;
    if (!host) return;
    host.addEventListener("contextmenu", openLibraryMenu);
    return () => host.removeEventListener("contextmenu", openLibraryMenu);
  });
</script>

{#snippet listRow(it: { list: ListKey; sub: string })}
  <button data-part="library-card" class="lr" data-kind={it.list.kind} onclick={() => app.openListView(it.list)} oncontextmenu={(e) => listMenu(e, it.list)}>
    <ListCover list={it.list} size={coverSize} />
    <span class="tx">
      <span data-part="card-title" class="t trunc">{app.listTitle(it.list)}</span>
      <span data-part="card-subtitle" class="s">{#if app.isPinned(it.list)}<Icon name="pin-fill" size={12} color="var(--accent)" />{/if}<span class="trunc">{it.sub}</span></span>
    </span>
  </button>
{/snippet}

{#snippet viewPicker()}
  <div class="view-picker" role="group" aria-label={t("library.view.label")}>
    <button class:on={viewMode === "tiles"} aria-label={t("library.view.tiles")} aria-pressed={viewMode === "tiles"} onclick={() => setViewMode("tiles")}><Icon name="rg-grid" size={15} /></button>
    <button class:on={viewMode === "cards"} aria-label={t("library.view.cards")} aria-pressed={viewMode === "cards"} onclick={() => setViewMode("cards")}><Icon name="layout-split" size={15} /></button>
    <button class:on={viewMode === "list"} aria-label={t("library.view.list")} aria-pressed={viewMode === "list"} onclick={() => setViewMode("list")}><Icon name="list-music" size={15} /></button>
  </div>
{/snippet}

{#snippet localRow(sc: LocalShortcut)}
  <button data-part="library-card" class="lr" data-kind="local" onclick={() => openShortcut(sc.path)} oncontextmenu={(e) => shortcutMenu(e, sc.path)}>
    <span class="lcv"><Icon name={sc.icon ?? "folder"} size={viewMode === "tiles" ? 34 : 24} color="rgba(255,255,255,.75)" /></span>
    <span class="tx">
      <span data-part="card-title" class="t trunc">{shortcutName(sc)}</span>
      <span data-part="card-subtitle" class="s">{#if sc.pinned}<Icon name="pin-fill" size={12} color="var(--accent)" />{/if}<span class="trunc">{t("local.title")}</span></span>
    </span>
  </button>
{/snippet}

{#if folder}
  <div class="fbar">
    <button class="fback" onclick={() => (app.libraryFolder = null)} aria-label={t("library.folder.back")}>
      <Icon name="chevron-left" size={20} color="rgba(255,255,255,.85)" />
    </button>
    <span class="ftx">
      <span class="ft trunc">{folder.name}</span>
      <span class="fs trunc">{t("nav.library")}</span>
    </span>
    <button class="fmore" onclick={(e) => folderMenu(e, folder.id)} aria-label={t("ctx.more")}>
      <Icon name="ellipsis" size={20} color="rgba(255,255,255,.85)" />
    </button>
  </div>
{:else}
  <div class="invw"><InviteCards /></div>
  <div class="toolbar">
    <div data-part="library-filters" class="chips">
      <Chip on={f === 1} onclick={() => set(1)}>{t("library.filter.playlists")}</Chip>
      <Chip on={f === 2} onclick={() => set(2)}>{t("search.filter.albums")}</Chip>
      <Chip on={f === 3} onclick={() => set(3)}>{t("search.filter.artists")}</Chip>
    </div>
    {@render viewPicker()}
  </div>
{/if}
{#if folder}{@render viewPicker()}{/if}
<div data-part="library" class="stage view-{viewMode}" bind:this={stageEl} bind:clientWidth={stageWidth}>
  {#key `${f}:${folder?.id ?? ""}`}
    <div
      class="slot"
      in:fade={{ duration: 150, delay: 95 }}
      out:fade={{ duration: 95 }}
      onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")}
    >
      {#each lists.slice(0, headN) as it}{@render listRow(it)}{/each}
      {#each locals.filter((x) => x.pinned) as sc (sc.path)}{@render localRow(sc)}{/each}
      {#each folders as fo (fo.id)}
        {@const n = app.folderPlaylists(fo.id).length}
        <button data-part="library-card" class="lr" data-kind="folder" onclick={() => (app.libraryFolder = fo.id)} oncontextmenu={(e) => folderMenu(e, fo.id)}>
          <FolderCover id={fo.id} size={coverSize} />
          <span class="tx">
            <span data-part="card-title" class="t trunc">{fo.name}</span>
            <span data-part="card-subtitle" class="s"><span class="trunc">{t("list.kind.folder")} · {tf(n === 1 ? "library.folder.one_playlist" : "library.folder.n_playlists", { n })}</span></span>
          </span>
        </button>
      {/each}
      {#each locals.filter((x) => !x.pinned) as sc (sc.path)}{@render localRow(sc)}{/each}
      {#each rules as rule (rule.id)}
        <button data-part="library-card" class="lr" data-kind="smart" onclick={() => openRule(rule)} oncontextmenu={(e) => smartMenu(e, rule.id)}>
          <ListCover list={{ kind: "smart", id: rule.id, cover: rule.cover }} size={coverSize} />
          <span class="tx">
            <span data-part="card-title" class="t trunc">{rule.name}</span>
            <span data-part="card-subtitle" class="s"><span class="trunc">{t("smart.playlist")}</span></span>
          </span>
        </button>
      {/each}
      {#each lists.slice(headN) as it}{@render listRow(it)}{/each}
      {#if q && !rules.length && !lists.length && !folders.length && !locals.length && !artists.length}
        <div class="none">{t("search.none.title")}</div>
      {:else if folder && !lists.length && !locals.length}
        <div class="fempty">
          <Icon name="folder-open" size={28} color="rgba(255,255,255,.4)" />
          <span class="fe1">{t("library.folder.empty.title")}</span>
          <span class="fe2">{t("library.folder.empty.sub_touch")}</span>
        </div>
      {/if}
      {#each artists as name (name)}
        <button data-part="library-card" class="lr" data-kind="artist" onclick={() => app.openArtistPage(name)} oncontextmenu={(e) => artistMenu(e, name)}>
          <ArtistAvatar {name} size={coverSize} iconSize={viewMode === "tiles" ? 30 : 22} />
          <span class="tx"><span data-part="card-title" class="t trunc">{name}</span><span data-part="card-subtitle" class="s">{t("search.kind.artist")}</span></span>
        </button>
      {/each}
      <div style:height="24px"></div>
    </div>
  {/key}
</div>

<style>
  .toolbar { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 0 16px 10px; }
  .chips { display: flex; gap: 8px; min-width: 0; }
  .view-picker { display: flex; gap: 2px; flex: none; margin: 0 16px 10px; padding: 2px; width: max-content; border-radius: 9px; background: #17171a; }
  .toolbar .view-picker { margin: 0; }
  .view-picker button { width: 34px; height: 30px; border-radius: 7px; display: grid; place-items: center; color: var(--dim); }
  .view-picker button.on { color: var(--text); background: rgba(255, 255, 255, .12); }
  .fbar { display: flex; align-items: center; gap: 6px; padding: 0 8px 10px; }
  .fback, .fmore { flex: none; width: 40px; height: 40px; border-radius: 10px; display: grid; place-items: center; transition: background-color .12s var(--ease), transform .16s var(--ease); }
  .fback:active, .fmore:active { background: rgba(255, 255, 255, .08); transform: scale(.94); }
  .ftx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .ft { font-size: calc(17px * var(--k)); font-weight: 600; color: var(--text); }
  .fs { font-size: calc(12.5px * var(--k)); color: var(--dim); }
  .fempty { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 48px 32px; text-align: center; }
  .fe1 { margin-top: 6px; font-size: calc(15px * var(--k)); font-weight: 500; color: var(--text); }
  .fe2 { font-size: calc(13px * var(--k)); color: var(--dim); }
  .none { padding: 28px 16px; text-align: center; font-size: calc(14px * var(--k)); color: rgba(255, 255, 255, .5); }
  .stage { display: grid; }
  .slot { grid-area: 1 / 1; min-width: 0; }
  .lr { width: 100%; display: flex; align-items: center; gap: 12px; padding: 6px 16px; text-align: left; border-radius: 8px; transition: background-color .12s var(--ease), transform .16s var(--ease); }
  .lcv { flex: none; width: 56px; height: 56px; border-radius: 6px; background: rgba(var(--ink), .08); display: grid; place-items: center; }
  .lr:active { background: rgba(255, 255, 255, .05); transform: scale(.98); }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .t { font-size: calc(15px * var(--k)); color: var(--text); }
  .s { display: flex; align-items: center; gap: 5px; min-width: 0; font-size: calc(12.5px * var(--k)); color: var(--dim); }
  .invw { padding: 0 16px; }
  .invw:has(:global(.invites)) { margin-bottom: 10px; }
  .view-tiles .slot { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; padding: 0 12px; }
  .view-tiles .lr { display: flex; flex-direction: column; align-items: stretch; gap: 7px; padding: 8px; min-width: 0; }
  .view-tiles .lcv { width: 100%; height: auto; aspect-ratio: 1; }
  .view-tiles .tx { gap: 2px; padding: 0 2px 2px; }
  .view-tiles .t { font-size: calc(14px * var(--k)); }
  .view-cards .lr { padding-top: 8px; padding-bottom: 8px; }
  .view-cards .lcv { width: 76px; height: 76px; }
</style>

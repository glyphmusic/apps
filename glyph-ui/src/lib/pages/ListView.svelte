<script lang="ts" module>
  import type { Rgb } from "../glow";
  // Remember cover-derived hero tints across visits so returning to a playlist
  // or album renders its gradient on frame 0 without flashing neutral grey first.
  const tintCache = new Map<string, Rgb>();
  function rememberTint(key: string, rgb: Rgb) {
    if (tintCache.size > 128) {
      const first = tintCache.keys().next().value;
      if (first !== undefined) tintCache.delete(first);
    }
    tintCache.set(key, rgb);
  }
</script>

<script lang="ts">
  import PluginSlot from "../components/PluginSlot.svelte";
  import PlaylistDate from "../components/PlaylistDate.svelte";
  // Desktop & web list view (Spotify-inspired top hero + unified control bar
  // above full-width song rows). `liked`, `recent` and `downloads` omit cover
  // art (`noCover`) by design; playlists, albums and shared lists display their
  // cover in the top hero with extracted subtle header tinting. Scrolling past
  // the action bar docks a frosted compact bar + column header at the top of
  // `#main-scroll`.
  import { decoOf } from "../plugin-songs.svelte";
  import { tick } from "svelte";
  import { fade, fly, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import ArtistHoverLink from "../components/ArtistHoverLink.svelte";
  import Icon from "../components/Icon.svelte";
  import VirtualRows from "../components/VirtualRows.svelte";
  import TimelineButton from "./lists/TimelineButton.svelte";
  import IconButton from "../components/IconButton.svelte";
  import SwapText from "../components/SwapText.svelte";
  import SearchToggle from "../components/SearchToggle.svelte";
  import ToggleButton from "../components/ToggleButton.svelte";
  import Button from "../components/Button.svelte";
  import ListCover from "../components/ListCover.svelte";
  import SongRow from "../components/SongRow.svelte";
  import DownloadBadge from "../components/DownloadBadge.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import SkeletonSwap from "../components/SkeletonSwap.svelte";
  import Select from "../settings/Select.svelte";
  import LikedByArtist from "./lists/LikedByArtist.svelte";
  import RecentArtistRow from "./lists/RecentArtistRow.svelte";
  import RoundPlay from "./lists/RoundPlay.svelte";
  import ListRecs from "./lists/ListRecs.svelte";
  import ListPickBar from "./lists/ListPickBar.svelte";
  import { cachedAlbumKind } from "./lists/albumMeta.svelte";
  import { clampDragSlot, dragShift } from "./lists/list-drag";
  import { saveLabel, saveSource, saves, updateSaves } from "../playlist-saves.svelte";
  import { app } from "../state.svelte";
  import { dragScroll } from "../dragscroll";
  import {
    clearPlaylistScroll,
    playlistScroll,
    registerListNav,
    scrollVirtualRowIntoView,
    scrollVirtualRowToCenter,
    triggerPlayingFlash,
  } from "../state/list-nav.svelte";
  import { onWeb } from "../web";
  import { backend } from "../api/backend";
  import { paletteFromImage } from "../glow";
  import { t, tf } from "../i18n.svelte";
  import { fx, ink, menuPoint, pageChrome, tip } from "../ui.svelte";
  import { listMeta } from "../fmt";
  import PlaylistGuide from "./lists/PlaylistGuide.svelte";
  import Avatar from "./profile/Avatar.svelte";
  import { addedBy, avatarOf, collab, loadInfo, openInvite, openPeople, peopleOf, shownAddedBy, shownKey, watchCollab } from "../collab.svelte";
  import { textMatcher } from "../fuzzy";
  import { listId, trackKey, type ListKey, type Track } from "../api/types";
  import {
    albumSkeletonCount, downloadTip, downloadSummary, downloadsView, listSort, listSortDir, playListTracks, playingFrom, playlistX,
    removeDownloads, removeShown, scopeKey, setListSort, shownTracks, sortId, openNameDialog, toggleListShuffle,
  } from "./lists/actions";

  const PITCH = 56;
  const PIN_H = 56;
  const l = $derived(app.openList as ListKey);
  const tracks = $derived(l ? shownTracks(l) : []);
  const title = $derived(l ? app.listTitle(l) : "");
  const has = $derived(tracks.length > 0);
  // Select mode: multi-select on any track list (queue, playlist, download, and bulk remove where editable).
  const canRemovePicked = $derived(app.canPick(l));
  const pickable = $derived(!!l && l.kind !== "artist_liked" && l.kind !== "recent");
  const pickMode = $derived(app.isPicking(l));
  // Another list, or leaving it: select mode ends.
  $effect(() => { void (l && listId(l)); return () => app.stopPicking(); });
  const own = $derived(l?.kind === "playlist" ? playlistX(l.id) : undefined);
  const source = $derived(saveSource(l, own, !!app.account, app.publicPlaylistIds));
  const saveCount = $derived(source ? saves[source] : undefined);
  $effect(() => { if (source) void updateSaves([source]); });
  // Made together: owner, the people who edit it, who added each song.
  const member = $derived(own?.collab?.role === "member");
  const mine = $derived(!!own && !member);
  $effect(() => {
    if (!own || !app.account || own.local_only) return;
    const id = own.id;
    const ci = collab.info[id];
    const live = !!own.collab || !!ci?.members.length || !!ci?.pending?.length || !!ci?.link;
    if (live) return watchCollab(id, 30_000);
    void loadInfo(id, true);
  });
  const cinfo = $derived(own ? collab.info[own.id] : null);
  const deezerList = $derived(l?.kind === "album" ? l.deezerPlaylist : undefined);
  const author = $derived(l?.kind === "album" && l.artist.startsWith("@") ? l.artist : null);
  // A playlist made together, seen on someone's profile: everyone who edits it.
  const shownPeople = $derived(author && l?.kind === "album" ? (collab.shown[shownKey(author, l.title)] ?? []) : []);
  const people = $derived(
    own && app.account && !own.local_only ? peopleOf(own, cinfo) : shownPeople.length > 1 ? shownPeople : [],
  );
  const shared = $derived(!!cinfo?.members.length);
  const peopleLabel = $derived(
    people.length > 1 ? tf("collab.people", { name: people[0].handle, n: people.length - 1 }) : (people[0]?.handle ?? ""),
  );
  const sort = $derived(l ? listSort(l) : "custom");
  const dir = $derived(l ? listSortDir(l) : "asc");
  const total = $derived(tracks.reduce((s, x) => s + (x.duration_ms ?? 0), 0));
  const noCover = $derived(l?.kind === "liked" || l?.kind === "recent" || l?.kind === "downloads");

  let lvW = $state(900);
  const narrow = $derived(lvW < 540);
  const tight = $derived(lvW < 266);
  const createdAt = $derived(own?.created_at ?? (l?.kind === "album" ? l.deezerPlaylist?.creation_date ?? l.playlistCreatedAt : null));
  const coverSize = $derived(narrow ? Math.round(Math.min(112, Math.max(72, lvW * 0.28))) : lvW >= 740 ? 180 : 144);
  const actionSize = $derived(tight ? 30 : narrow ? 32 : 38);
  const showAlbumCol = $derived(!!l && (l.kind !== "album" || !!author || !!deezerList) && lvW >= 700);
  const heroTitleSize = $derived(
    narrow ? `calc(${lvW < 340 ? 20 : 24}px * var(--k))`
    : lvW < 740 ? "calc(clamp(24px, 3.6vw, 32px) * var(--k))"
    : "calc(clamp(28px, 3.4vw, 42px) * var(--k))",
  );

  // Subtle cover-derived tint for covered headers; dark accent/neutral tint otherwise.
  let fetchedTint = $state<{ key: string; rgb: Rgb } | null>(null);
  const coverTrack = $derived(l?.kind === "album" ? (l.cover ?? tracks[0] ?? null) : (tracks[0] ?? null));
  const playlistCover = $derived(l?.kind === "album" ? l.deezerPlaylist?.cover : own?.cover);
  const firstArtKey = $derived(!noCover ? (playlistCover ?? (coverTrack ? trackKey(coverTrack) : "")) : "");
  const tint = $derived.by<Rgb | null>(() => {
    if (noCover || !firstArtKey) return null;
    const hit = tintCache.get(firstArtKey);
    if (hit) return hit;
    return fetchedTint?.key === firstArtKey ? fetchedTint.rgb : null;
  });
  $effect(() => {
    const key = firstArtKey;
    if (noCover || !l || !key || tintCache.has(key)) return;
    let alive = true;
    const applyFromUrl = async (url: string | null) => {
      if (!alive || !url) return;
      const pal = await paletteFromImage(url);
      if (!alive || !pal) return;
      const c = pal[1] ?? pal[0];
      const maxC = Math.max(c[0], c[1], c[2], 0.01);
      const cap = maxC > 0.72 ? 0.72 / maxC : 1;
      const next: Rgb = [c[0] * cap, c[1] * cap, c[2] * cap];
      rememberTint(key, next);
      fetchedTint = { key, rgb: next };
    };
    if (playlistCover) void applyFromUrl(playlistCover);
    else if (coverTrack) backend().cover(coverTrack).then(applyFromUrl);
    return () => { alive = false; };
  });

  const heroBaseWash = $derived.by(() => {
    if (l?.kind === "liked" || l?.kind === "downloads") {
      return "linear-gradient(180deg, rgba(var(--accent-rgb), .24) 0%, rgba(var(--accent-rgb), .08) 58%, rgba(var(--accent-rgb), 0) 100%)";
    }
    return "linear-gradient(180deg, rgba(255, 255, 255, .07) 0%, rgba(255, 255, 255, .02) 58%, rgba(255, 255, 255, 0) 100%)";
  });
  const heroTintWash = $derived.by(() => {
    if (!tint) return "";
    const [r, g, b] = tint.map((v) => Math.round(v * 255));
    return `linear-gradient(180deg, rgba(${r}, ${g}, ${b}, .34) 0%, rgba(${r}, ${g}, ${b}, .12) 58%, rgba(${r}, ${g}, ${b}, 0) 100%)`;
  });
  const pinBg = $derived.by(() => {
    if (tint) {
      const [r, g, b] = tint.map((v) => Math.round(14 + v * 46));
      return `rgb(${r}, ${g}, ${b})`;
    }
    if (l?.kind === "liked" || l?.kind === "downloads") {
      return "color-mix(in srgb, var(--accent) 16%, #111114)";
    }
    return "#141417";
  });

  // Kind label; own playlists and Downloads add how much is saved offline.
  const downloads = $derived(downloadSummary(tracks));
  const savedCount = $derived(downloads.saved);
  let bytes = $state(0);
  $effect(() => {
    if (!(l?.kind === "playlist" || l?.kind === "downloads")) return;
    if (!savedCount) { bytes = 0; return; }
    const ts = $state.snapshot(tracks) as Track[];
    void app.library.downloads;
    let alive = true;
    backend().call<number>("downloaded_bytes", { tracks: ts }).then((b) => alive && (bytes = b ?? 0));
    return () => { alive = false; };
  });
  const albumKind = $derived(l?.kind === "album" ? (l.releaseKind ?? cachedAlbumKind(l.title, l.artist)) : undefined);
  const skCount = $derived(albumSkeletonCount(l, albumKind));
  const SK_TW = [0.42, 0.55, 0.36, 0.48, 0.6, 0.4];
  const SK_AW = [0.24, 0.3, 0.2, 0.27, 0.33, 0.22];
  const SK_ALW = [0.62, 0.5, 0.72, 0.44, 0.58, 0.66];
  const fadeMs = $derived(fx.reduce || fx.still ? 0 : 200);
  const kind = $derived.by(() => {
    if (!l) return "";
    const base =
      l.kind === "playlist" ? t(scopeKey(own))
      : l.kind === "album" && !author && !deezerList && !app.sharedPreview
        ? (albumKind ? t(`album.kind.${albumKind}`) : t("list.kind.album"))
      : t("list.kind.playlist");
    if (l.kind !== "playlist" && l.kind !== "downloads") return base;
    const saved = savedCount;
    // Nothing saved offline yet: no "0/12 · 0.0 MB" noise in the header.
    if (!saved) return base;
    return `${base} · ${tf("playlist.offline_progress", { done: saved, total: tracks.length })} · ${(bytes / 1e6).toFixed(1)} MB`;
  });

  const dl = $derived(downloadsView(downloads));
  const saveable = $derived(l?.kind === "album" && !app.sharedPreview);
  async function addShared() {
    const sp = app.sharedPreview;
    if (!sp) return;
    const id = await backend().call<string | null>("share_save", { code: sp.code, link: sp.link || null, author: sp.author });
    app.sharedPreview = null;
    if (id) app.openListView({ kind: "playlist", id });
  }
  const adding = $derived(!!own && app.addSongs?.id === own.id);
  async function toggleCheck(id: string, keyboard: boolean) {
    if (app.playlistCheckId === id) { app.playlistCheckId = null; return; }
    app.showQueue = app.showDevices = app.jamOpen = false;
    app.addSongs = null;
    app.playlistCheckId = id;
    if (keyboard) {
      await tick();
      document.querySelector<HTMLElement>('[data-part="playlist-check"]')?.focus({ preventScroll: true });
    }
  }
  function addSongs() {
    if (!own) return;
    if (adding) { app.addSongs = null; return; }
    app.showQueue = false;
    app.addSongs = { id: own.id, tab: 0 };
  }
  function openImportTab() {
    if (!own) return;
    app.showQueue = false;
    app.addSongs = { id: own.id, tab: 3 };
  }
  const importOptions = $derived(
    onWeb()
      ? [{ value: "link" as const, label: t("add.tab.import"), icon: "link-2" }]
      : [
          { value: "link" as const, label: t("add.tab.import"), icon: "link-2" },
          { value: "file" as const, label: t("dialog.playlist.file"), icon: "folder-open" },
        ],
  );
  function pickImport(v: "link" | "file" | null) {
    if (!own || !v) return;
    if (v === "link") openImportTab();
    else backend().call("import_playlist_file", { playlist_id: own.id });
  }
  function sortMenu(e: MouseEvent) {
    e.stopPropagation();
    app.ctx = null;
    app.controlMenu = { menu: "sort", ...menuPoint(e) };
  }
  function more(e: MouseEvent) {
    e.stopPropagation();
    app.openCtx({ ...menuPoint(e), track: tracks[0] ?? null, list: l });
  }
  let lvEl: HTMLDivElement | undefined = $state();
  function openListBgMenu(e: MouseEvent) {
    if (!l || e.defaultPrevented) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, [contenteditable], button:not(.art), a, [role='button'], [role='menuitem'], [role='row'], [data-part='menu']")) return;
    e.preventDefault();
    e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: tracks[0] ?? null, list: l });
  }
  $effect(() => {
    const host = (lvEl?.closest(".page-scroll") as HTMLElement | null) ?? lvEl;
    if (!host) return;
    host.addEventListener("contextmenu", openListBgMenu);
    return () => host.removeEventListener("contextmenu", openListBgMenu);
  });
  const sortLabel = $derived.by(() => {
    switch (sort) {
      case "title": return t("sort.by_title");
      case "artist": return t("sort.by_artist");
      case "album": return t("sort.by_album");
      case "duration": return t("sort.by_length");
      default: return l?.kind === "liked" ? t("sort.added") : l?.kind === "recent" ? t("library.recent") : t("sort.custom");
    }
  });
  function cycleTitleSort() {
    if (!l || !sortId(l)) return;
    if (sort !== "title" && sort !== "artist") setListSort(l, "title", "asc");
    else if (sort === "title" && dir === "asc") setListSort(l, "title", "desc");
    else if (sort === "title") setListSort(l, "artist", "asc");
    else if (dir === "asc") setListSort(l, "artist", "desc");
    else setListSort(l, "custom", "asc");
  }
  function toggleColSort(next: "album" | "duration") {
    if (!l || !sortId(l)) return;
    if (sort !== next) setListSort(l, next, "asc");
    else if (dir === "asc") setListSort(l, next, "desc");
    else setListSort(l, "custom", "asc");
  }

  // Inline list filter ("Search songs")
  let searchOpen = $state(false);
  let filterQ = $state("");
  const q = $derived(filterQ.trim().toLowerCase());
  const matches = $derived(textMatcher(q));
  const trackText = (tr: Track) => `${tr.title} ${tr.artist} ${tr.album ?? ""}`;
  // Keep the search strings only while filtering, across successive keystrokes.
  const filtering = $derived(q.length > 0);
  const searchText = $derived(filtering ? tracks.map(trackText) : null);
  function clearSearch(close = true) {
    filterQ = "";
    if (close) searchOpen = false;
  }

  // Recently played mixes songs and artists in its default chronological order.
  const recent = $derived.by(() => {
    if (l?.kind !== "recent" || sort !== "custom") return null;
    const songs: Track[] = [];
    const rows: ({ kind: "song"; at: number; origAt: number } | { kind: "artist"; name: string; track: Track | null })[] = [];
    for (const it of app.library.recent) {
      if (it.kind === "song") { rows.push({ kind: "song", at: songs.length, origAt: songs.length }); songs.push(it.track); }
      else if (it.kind === "artist") rows.push({ kind: "artist", name: it.name, track: it.track ?? null });
    }
    return { songs, rows };
  });
  const recentFiltered = $derived.by(() => {
    if (!recent) return null;
    if (!q) return recent;
    const songs: Track[] = [];
    const rows: ({ kind: "song"; at: number; origAt: number } | { kind: "artist"; name: string; track: Track | null })[] = [];
    for (const r of recent.rows) {
      if (r.kind === "artist") {
        if (matches(r.name)) rows.push(r);
      } else {
        const tr = recent.songs[r.at];
        if (matches(trackText(tr))) {
          rows.push({ kind: "song", at: songs.length, origAt: r.origAt });
          songs.push(tr);
        }
      }
    }
    return { songs, rows };
  });
  const recentRows = $derived(recentFiltered?.rows ?? []);
  const filteredTracks = $derived.by(() => {
    const out: { track: Track; idx: number }[] = [];
    const text = searchText;
    const match = matches;
    for (let i = 0; i < tracks.length; i++) {
      if (text && !match(text[i])) continue;
      const track = tracks[i];
      if (!decoOf(track)?.hide) out.push({ track, idx: i });
    }
    return out;
  });
  const visibleTracks = $derived(recentFiltered ? recentFiltered.songs : q || filteredTracks.length !== tracks.length ? filteredTracks.map((e) => e.track) : tracks);
  // Playing from this list (or its active filter): the button pauses / resumes it.
  const here = $derived(visibleTracks.length > 0 && playingFrom(visibleTracks) && (app.queue.context == null || app.queue.context === title));
  function playAll() {
    playListTracks(visibleTracks, title, here);
  }
  $effect(() => { void q; app.selectedRow = null; });

  const albumLoading = $derived(l?.kind === "album" && !!l.loading && !has);
  const empty = $derived(!albumLoading && (l?.kind === "recent" ? !app.library.recent.length : !has));
  const filterEmpty = $derived(!empty && !!q && (recent ? !recentRows.length : !filteredTracks.length));
  const emptyText = $derived.by(() => {
    switch (l?.kind) {
      case "liked": return [t("library.liked.empty"), t("library.liked.empty.sub")];
      case "recent": return [t("home.empty.title"), t("library.recent.empty.sub")];
      case "downloads": return [t("library.downloads.empty"), t("library.downloads.empty.sub")];
      case "playlist": return [t("library.playlist.empty"), t("list.empty.sub.user")];
      default: return [t("library.playlist.empty"), t("list.empty.sub")];
    }
  });

  // ---- sticky compact bar + column header on scroll ----
  let actsEl: HTMLDivElement | undefined = $state();
  let colHeadEl: HTMLDivElement | undefined = $state();
  let stuck = $state(false);
  let stuckCols = $state(false);

  function syncScroll() {
    const sc = document.getElementById("main-scroll");
    if (!sc || !actsEl || !has) { stuck = false; stuckCols = false; return; }
    const st = sc.getBoundingClientRect().top;
    const nextStuck = actsEl.getBoundingClientRect().bottom <= st + 6;
    stuck = nextStuck;
    stuckCols = nextStuck && !recent && !!colHeadEl && colHeadEl.getBoundingClientRect().top <= st + PIN_H;
  }

  $effect(() => {
    const sc = document.getElementById("main-scroll");
    if (!sc) return;
    sc.addEventListener("scroll", syncScroll, { passive: true });
    addEventListener("resize", syncScroll);
    return () => {
      sc.removeEventListener("scroll", syncScroll);
      removeEventListener("resize", syncScroll);
      pageChrome.stickyTop = false;
    };
  });
  $effect(() => {
    void [tracks.length, q, lvW, recent?.rows.length];
    tick().then(syncScroll);
  });
  $effect(() => { pageChrome.stickyTop = stuck; });

  // ---- drag to reorder (own playlists, own order, unfiltered) ----
  const reorder = $derived(l?.kind === "playlist" && sort === "custom" && !q ? l.id : null);
  let listEl: HTMLDivElement | undefined = $state();
  let drag = $state<{ from: number; slot: number; left: number; width: number; y: number; dy: number; track: Track } | null>(null);
  let settle = $state(false);
  const shift = (i: number) => dragShift(i, drag, PITCH);
  function slotAt(y: number): number {
    const top = listEl?.firstElementChild?.getBoundingClientRect().top ?? listEl?.getBoundingClientRect().top ?? 0;
    return clampDragSlot(y, top, tracks.length, PITCH);
  }

  // ---- scroll to currently playing song in this list ----
  const playingRowIndex = $derived.by(() => {
    if (!app.player.current) return -1;
    if (recent) {
      return recentRows.findIndex((r) => r.kind === "song" && app.isCurrent(recentFiltered!.songs[r.at]));
    }
    return filteredTracks.findIndex((e) => app.isCurrent(e.track));
  });
  const playingUnfilteredIndex = $derived.by(() => {
    if (!app.player.current) return -1;
    if (recent) {
      return recent.rows.findIndex((r) => r.kind === "song" && app.isCurrent(recent.songs[r.at]));
    }
    return tracks.findIndex((tr) => app.isCurrent(tr));
  });
  const hasPlayingInList = $derived(playingRowIndex >= 0 || playingUnfilteredIndex >= 0);

  function centerRow(idx: number) {
    return scrollVirtualRowToCenter(listEl, idx, PITCH, {
      topInset: 104,
      bottomInset: 36,
      smooth: !fx.reduce && !fx.still,
    });
  }

  async function scrollToPlaying() {
    const ck = app.currentKey;
    if (!ck || !hasPlayingInList) return;
    let idx = playingRowIndex;
    if (idx < 0 && q) {
      clearSearch(true);
      await tick();
      idx = playingUnfilteredIndex;
    }
    if (idx < 0) return;
    if (!recent) app.selectedRow = idx;
    centerRow(idx);
    triggerPlayingFlash(ck);
  }

  $effect(() => {
    if (!l || l.kind === "artist_liked") return;
    void [hasPlayingInList, playingRowIndex, tracks.length, recentRows.length, lvW, q, albumLoading];
    const syncMarker = () => {
      playlistScroll.hasPlaying = hasPlayingInList;
      playlistScroll.jump = hasPlayingInList ? scrollToPlaying : null;
      playlistScroll.entries = own ? {
        id: own.id,
        visible: () => visibleTracks,
        clearFilter: clearSearch,
        center: (i) => { app.selectedRow = i; return centerRow(i); },
      } : null;
    };
    syncMarker();
    const raf = requestAnimationFrame(syncMarker);
    const sc = document.getElementById("main-scroll");
    const ro = sc && typeof ResizeObserver !== "undefined" ? new ResizeObserver(syncMarker) : null;
    if (sc && ro) ro.observe(sc);
    if (listEl && ro) ro.observe(listEl);
    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
      clearPlaylistScroll();
    };
  });

  // ---- keyboard navigation (↑ / ↓ / Enter / Delete) ----
  $effect(() => {
    if (!l || l.kind === "artist_liked") return;
    return registerListNav({
      count: () => visibleTracks.length,
      play: (i) => {
        const tr = visibleTracks[i];
        if (tr && app.allowed(tr)) app.play(visibleTracks, i, title);
      },
      remove: l.kind === "album" ? undefined : (i) => {
        if (recent) {
          const r = recentFiltered?.rows.find((x) => x.kind === "song" && x.at === i);
          if (r && r.kind === "song") removeShown(l, r.origAt);
          return;
        }
        const entry = filteredTracks[i];
        if (entry) removeShown(l, entry.idx);
      },
      togglePick: (i, shiftKey) => {
        if (!pickMode || recent) return;
        app.togglePickedAt(visibleTracks, i, shiftKey);
      },
      isPicking: () => pickMode,
      scrollTo: (i) => scrollVirtualRowIntoView(listEl, i, PITCH),
    });
  });
  function startDrag(i: number, e: PointerEvent) {
    if (!reorder) return;
    const track = tracks[i];
    if (!track) return;
    const x0 = e.clientX, y0 = e.clientY;
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    let live = false;
    const auto = dragScroll(listEl, () => { if (drag) drag.slot = slotAt(drag.y); }, PIN_H);
    const move = (ev: PointerEvent) => {
      if (!live && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return;
      if (!live) { live = true; app.ctx = null; }
      drag = { from: i, slot: slotAt(ev.clientY), left: rect.left, width: rect.width, y: ev.clientY, dy: y0 - rect.top, track };
      auto.move(ev.clientY);
    };
    const up = (ev: PointerEvent) => {
      auto.stop();
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", up);
      if (!live || !drag) return;
      // The click that follows the drag must not play the row.
      const eat = (c: MouseEvent) => { c.stopPropagation(); c.preventDefault(); };
      addEventListener("click", eat, { capture: true, once: true });
      setTimeout(() => removeEventListener("click", eat, true), 0);
      const r = listEl?.getBoundingClientRect();
      const inside = ev.type === "pointerup" && !!r && ev.clientX >= r.left && ev.clientX <= r.right && ev.clientY >= r.top - PITCH && ev.clientY <= r.bottom + PITCH;
      const { from, slot } = drag;
      if (inside && from !== slot && reorder) {
        settle = true;
        drag = null;
        app.movePlaylistItem(reorder, from, slot);
        requestAnimationFrame(() => requestAnimationFrame(() => (settle = false)));
      } else {
        drag = null;
      }
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", up);
  }
  // The first rows rise in one after another when a list opens (like
  // .rise-list); later rows from scrolling show at once. Restarts when the
  // songs arrive after the title (slow loads), so they never pop in.
  let intro = $state(true);
  const shown = $derived(filteredTracks.length > 0 && !albumLoading);
  $effect(() => {
    void title;
    if (!shown) return;
    intro = true;
    const id = setTimeout(() => (intro = false), 700);
    return () => clearTimeout(id);
  });
</script>

{#snippet sortArrow(d: "asc" | "desc")}
  <svg class="sarr" width="9" height="6" viewBox="0 0 9 6" aria-hidden="true">
    {#if d === "asc"}<polygon points="4.5,0.5 8.5,5.5 0.5,5.5" />{:else}<polygon points="0.5,0.5 8.5,0.5 4.5,5.5" />{/if}
  </svg>
{/snippet}

{#snippet colHead(pinned: boolean)}
  {@const sortable = !!sortId(l)}
  {@const titleActive = sort === "title" || sort === "artist"}
  <div data-part="list-columns" class="colhead" class:pinned class:hidden={!pinned && stuckCols}>
    {#if sortable}
      <button type="button" class="ch ch-num" onclick={() => setListSort(l, "custom", "asc")}>#</button>
      <button type="button" class="ch ch-title" class:on={titleActive} onclick={cycleTitleSort}>
        <SwapText text={sort === "artist" ? t("sort.by_artist") : t("sort.by_title")} />
        {#if titleActive}{@render sortArrow(dir)}{/if}
      </button>
      {#if showAlbumCol}
        <button type="button" class="ch ch-al" class:on={sort === "album"} onclick={() => toggleColSort("album")}>
          <span>{t("sort.by_album")}</span>
          {#if sort === "album"}{@render sortArrow(dir)}{/if}
        </button>
      {/if}
      {#if shared}<span class="ch-by"></span>{/if}
      <span class="ch-like"></span>
      <button type="button" class="ch ch-du" class:on={sort === "duration"} aria-label={t("sort.by_length")} onclick={() => toggleColSort("duration")}>
        <Icon name="clock" size={14} />
        {#if sort === "duration"}{@render sortArrow(dir)}{/if}
      </button>
    {:else}
      <span class="ch ch-num">#</span>
      <span class="ch ch-title"><span>{t("sort.by_title")}</span></span>
      {#if showAlbumCol}<span class="ch ch-al"><span>{t("sort.by_album")}</span></span>{/if}
      <span class="ch-like"></span>
      <span class="ch ch-du"><Icon name="clock" size={14} /></span>
    {/if}
    <span class="ch-more"></span>
  </div>
{/snippet}

{#snippet recsSection()}
  {#if own && !q && app.config.ui.recommendations !== false}
    <ListRecs {own} {showAlbumCol} {adding} onaddsongs={addSongs} />
  {/if}
{/snippet}

{#snippet albumSkeleton()}
  <div class="rows" aria-busy="true">
    {#each Array(skCount) as _, i}
      <div class="sk-row">
        <span class="sk-num"><Skeleton w={14} h={10} radius={4} id="album-sk-n{i}" /></span>
        <Skeleton w={40} h={40} radius={4} id="album-sk-c{i}" />
        <span class="sk-tx">
          <span style:width="{SK_TW[i % 6] * 100}%"><Skeleton w="100%" h={12} radius={4} id="album-sk-t{i}" /></span>
          <span style:width="{SK_AW[i % 6] * 100}%"><Skeleton w="100%" h={10} radius={4} id="album-sk-a{i}" /></span>
        </span>
        {#if showAlbumCol}
          <span class="sk-al"><span style:width="{SK_ALW[i % 6] * 100}%"><Skeleton w="100%" h={10} radius={4} id="album-sk-al{i}" /></span></span>
        {/if}
        <span class="sk-like"></span>
        <span class="sk-du"><Skeleton w={32} h={10} radius={4} id="album-sk-d{i}" /></span>
        <span class="sk-more"></span>
      </div>
    {/each}
  </div>
{/snippet}

{#snippet listBody()}
  {#if !recent && !empty && !filterEmpty}
    {#if pickMode && l && !albumLoading}
      <div transition:slide={{ duration: 180, easing: cubicOut }}>
        <ListPickBar list={l} tracks={visibleTracks} canRemove={canRemovePicked} />
      </div>
    {/if}
    <div class="colwrap" bind:this={colHeadEl}>
      {@render colHead(false)}
    </div>
  {/if}
  <SkeletonSwap loading={albumLoading} skeleton={albumSkeleton}>
    {#if empty}
      <div class="body-pad">
        <EmptyState title={emptyText[0]} sub={emptyText[1]}>
          {#if own}
            <Select value={null as "link" | "file" | null} label={t("ctx.more")} options={importOptions} onpick={pickImport} />
          {/if}
        </EmptyState>
      </div>
      {@render recsSection()}
    {:else if filterEmpty}
      <div class="body-pad">
        <EmptyState icon="search" title={t("search.none.title")} sub={t("local.none.sub")}>
          <Button onclick={() => clearSearch(true)}>{t("lyrics.timing.reset")}</Button>
        </EmptyState>
      </div>
    {:else if recent}
      <div data-part="list-rows" class="rows" bind:this={listEl}>
        <VirtualRows count={recentRows.length} pitch={PITCH} overscan={12}>
          {#snippet row(i)}
            {@const r = recentRows[i]}
            {#if r.kind === "artist"}<RecentArtistRow name={r.name} track={r.track} />
            {:else}<SongRow tracks={recentFiltered!.songs} index={r.at} fromIndex={r.origAt} from={l} context={title} selected={app.selectedRow === r.at} />{/if}
          {/snippet}
        </VirtualRows>
      </div>
    {:else}
      <div data-part="list-rows" class="rows" bind:this={listEl} class:settle class:dragging={!!drag}>
        <VirtualRows count={filteredTracks.length} pitch={PITCH} overscan={12}>
          {#snippet row(i)}
            {@const entry = filteredTracks[i]}
            <div class="slot" class:intro style:animation-delay={intro ? `${Math.min(i, 8) * 30}ms` : undefined}>
              <div class="mover" class:lifted={drag?.from === entry.idx} style:transform="translateY({shift(entry.idx)}px)">
                <SongRow tracks={visibleTracks} index={i} fromIndex={entry.idx} number={entry.idx + 1} from={l} album={l.kind !== "album" || !!author || !!deezerList} context={title} selected={app.selectedRow === i}
                  by={shared ? addedBy(own, cinfo, entry.track) : author && l.kind === "album" ? (shownAddedBy(author, l.title, entry.track) ?? undefined) : undefined}
                  draggable={!!reorder && !pickMode} ondragstart={(e) => startDrag(entry.idx, e)} picking={pickMode} picked={pickMode && app.isPicked(entry.track)}
                  onpick={(e) => app.togglePickedAt(visibleTracks, i, e.shiftKey)} />
              </div>
            </div>
          {/snippet}
        </VirtualRows>
      </div>
      {@render recsSection()}
    {/if}
  </SkeletonSwap>
{/snippet}

{#if l?.kind === "artist_liked"}
  <LikedByArtist artist={l.artist} />
{:else if l}
  {#if own && !own.owner && !app.sharedPreview && !pickMode}<PlaylistGuide />{/if}
  <div class="lv" data-part="list" data-kind={l.kind} class:narrow class:tight bind:this={lvEl} bind:clientWidth={lvW}>
    {#if stuck}
      <div class="pin-anchor" out:fly={{ y: -6, duration: 140, easing: cubicOut }}>
        <div data-part="list-sticky" class="pin-bar" style:background={pinBg}>
          <div class="pin-top">
            {#if has}<RoundPlay size={36} playing={here && app.playing} loading={here && app.loading} onclick={playAll} />{/if}
            <span class="pin-title trunc">{title}</span>
            <span class="flex1"></span>
            {#if q}
              <button class="pin-chip" transition:fade={{ duration: 140 }} onclick={() => clearSearch(true)}>
                <span class="trunc">{filterQ}</span>
                <Icon name="x" size={12} />
              </button>
            {/if}
            <IconButton name="ellipsis-vertical" size={16} box={34} label={t("ctx.more")} onclick={more} />
          </div>
          {#if stuckCols}
            <div class="pin-cols" transition:slide={{ duration: 140 }}>{@render colHead(true)}</div>
          {/if}
        </div>
      </div>
    {/if}

    <header class="hero" data-part="list-header" style:--list-color={tint ? `rgb(${tint.map((c) => Math.round(c * 255)).join(" ")})` : undefined} class:no-cover={noCover}>
      {#if app.config.ui.list_glow !== false}
      <div data-part="list-glow" class="hero-bg hero-base" class:off={!!tint} style:background={heroBaseWash} aria-hidden="true"></div>
      <div data-part="list-glow" class="hero-bg hero-tint" class:on={!!tint} style:background={heroTintWash || undefined} aria-hidden="true"></div>
      {/if}
      <div data-part="list-summary" class="hero-main" class:narrow>
        {#if !noCover}
          {#if own}
            <button data-part="list-cover" class="art edit" style:width="{coverSize}px" style:height="{coverSize}px" onclick={() => openNameDialog([], own.id)} aria-label={t("list.edit")}>
              <ListCover list={l} size={coverSize} />
              <span class="veil"><Icon name="pencil" size={26} color="rgba(255,255,255,.95)" /><span>{t("list.edit")}</span></span>
            </button>
          {:else}
            <div data-part="list-cover" class="art" style:width="{coverSize}px" style:height="{coverSize}px"><ListCover list={l} size={coverSize} /></div>
          {/if}
        {/if}

        <div data-part="list-info" class="info">
          <span data-part="list-kind" class="kind" use:ink use:tip={narrow && savedCount ? kind : undefined}>
            {narrow && own ? t(scopeKey(own)) : kind}
            {#if narrow && !albumLoading && createdAt}
              <span class="date" data-guide="pl-date"><PlaylistDate value={createdAt} separate={false} /></span>
            {/if}
          </span>
          <h1 data-part="list-title" class="title" style:font-size={heroTitleSize} use:ink>{title}</h1>
          <div data-part="list-meta" class="sub">
            {#if people.length}
              <span class="people" in:fade={{ duration: fadeMs, easing: cubicOut }}>
                {#if mine && own}
                  <button class="plus" use:tip={t("collab.invite")} aria-label={t("collab.invite")} onclick={() => openInvite(own.id)}><Icon name="plus" size={14} /></button>
                {/if}
                <button class="avs" class:after={mine} use:tip={shared ? t("collab.people_tip") : undefined} aria-label={t("collab.people_tip")} onclick={(e) => openPeople(e, people)}>
                  {#each people.slice(0, 3) as p, i (p.handle)}
                    <span class="av" style:z-index={3 - i}><Avatar src={avatarOf(p)} size={26} /></span>
                  {/each}
                </button>
                <button class="pname trunc" onclick={(e) => openPeople(e, people)}>{peopleLabel}</button>
              </span>
              <span class="sep">·</span>
            {/if}
            {#if author && !people.length}
              <button class="author trunc" onclick={() => app.openProfilePage(author.slice(1))}>{author}</button>
              <span class="sep">·</span>
            {:else if app.sharedPreview && l.kind === "album" && !l.artist.trim()}
              <!-- A shared playlist before it is saved: who shared it, not an empty artist. -->
              {#if app.sharedPreview.author}<span>{tf("list.shared_by", { handle: app.sharedPreview.author })}</span><span class="sep">·</span>{/if}
            {:else if deezerList}
              <span>{deezerList.platform}</span><span class="sep">·</span>
              {#if deezerList.creator}<span class="trunc" title={deezerList.creator}>{deezerList.creator}</span><span class="sep">·</span>{/if}
            {:else if l.kind === "album" && !author}
              <ArtistHoverLink name={l.artist} track={l.cover ?? tracks[0] ?? null} trunc delay={160} />
              {#if !albumLoading}<span class="sep" in:fade={{ duration: fadeMs, easing: cubicOut }}>·</span>{/if}
            {:else if own?.shared_by}
              <span>{tf("list.shared_by", { handle: own.shared_by })}</span>
              <span class="sep">·</span>
            {/if}
            {#if !albumLoading}
              <span class="meta" use:ink in:fade={{ duration: fadeMs, easing: cubicOut }}>{listMeta(tracks.length, total, t("search.kind.song"), tf("common.n_songs", { n: tracks.length }))}</span>
              {#if saveCount != null}<span class="sep">·</span><span>{saveLabel(saveCount)}</span>{/if}
              {#if !narrow}<PlaylistDate full value={createdAt} />{/if}
            {/if}
          </div>
          {#if own?.description}<p class="desc" use:ink>{own.description}</p>{/if}
        </div>
      </div>

      <div class="acts" data-part="list-actions" bind:this={actsEl}>
        <div data-part="list-primary" class="acts-l">
          {#if has}
            <span class="acts-play" transition:fade={{ duration: fadeMs, easing: cubicOut }}>
              <RoundPlay label={t("list.play_all")} size={tight ? 36 : narrow ? 40 : 48} playing={here && app.playing} loading={here && app.loading} onclick={playAll} />
              <IconButton name="shuffle" size={19} box={actionSize} label={t("tip.shuffle")} color={app.player.shuffle ? "var(--accent)" : undefined} pressed={app.player.shuffle} onclick={() => toggleListShuffle(visibleTracks, title, here)} />
            </span>
          {/if}
          {#if !onWeb() && has && l.kind !== "downloads"}
            {#if dl.state === "busy"}
              <button type="button" class="dlb act-btn dl-cancel" use:tip={downloadTip(downloads)} aria-label={t("ctx.cancel_downloads")} onclick={() => app.cancelDownloads(tracks)}>
                <DownloadBadge state="busy" progress={dl.progress} size={22} arrow="download" cancellable />
              </button>
            {:else if dl.state === "done"}
              <button type="button" class="dlb act-btn" use:tip={t("ctx.remove_downloads")} aria-label={t("ctx.remove_downloads")} onclick={() => removeDownloads(tracks)}>
                <DownloadBadge state="done" size={20} />
              </button>
            {:else}
              <IconButton name="arrow-down-to-line" size={18} box={actionSize} label={downloadTip(downloads)} onclick={() => app.download(tracks)} oncontextmenu={(e) => app.openDownloadMenu(e, tracks)} hold />
            {/if}
          {:else if !onWeb() && has && dl.state === "busy"}
            <button type="button" class="dlb act-btn dl-cancel" use:tip={downloadTip(downloads)} aria-label={t("ctx.cancel_downloads")} onclick={() => app.cancelDownloads(tracks)}>
              <DownloadBadge state="busy" progress={dl.progress} size={22} arrow="download" cancellable />
            </button>
          {/if}
          {#if app.sharedPreview}
            <Button kind="primary" onclick={addShared}>{t("list.add_shared")}</Button>
            {#if app.sharedPreview.id && onWeb()}
              <!-- A glyph.my link opened in the browser: the app takes it from here, if it is installed. -->
              <Button onclick={() => (location.href = `glyph://p/${app.sharedPreview?.id}`)}>{t("list.open_in_app")}</Button>
            {/if}
          {/if}
          {#if deezerList}
            {#if tracks.length}
              <IconButton name="plus" size={18} box={36} label={t("ctx.save")} onclick={() => app.nameDialog = { tracks, rename: null, initial: title }} />
            {/if}
          {:else if saveable}
            <ToggleButton name="heart" size={18} on={app.isSavedAlbum(l)} accent="var(--accent)" label={t(app.isSavedAlbum(l) ? "ctx.unsave" : "ctx.save")} onclick={() => app.toggleSaveAlbum(l)} />
          {/if}
          {#if own}
            <IconButton name="pencil" size={17} box={narrow ? actionSize : 36} label={t("list.edit")} onclick={() => openNameDialog([], own.id)} />
            {#if !q && has && !pickMode}
              <IconButton name="activity" control="playlist-check" size={17} box={narrow ? actionSize : 36} label={t("doctor.title")}
                pressed={app.playlistCheckId === own.id} color={app.playlistCheckId === own.id ? "var(--accent)" : undefined}
                onclick={e => toggleCheck(own.id, e.detail === 0)} />
            {/if}
          {/if}
          {#if l.kind === "recent" && !q && app.config.stats.enabled}<TimelineButton box={actionSize} />{/if}
          {#if pickable && has && l}
            <IconButton name="list-checks" size={18} box={actionSize} label={t("pick.select")} color={pickMode ? "var(--accent)" : undefined} onclick={() => (pickMode ? app.stopPicking() : app.startPicking(l))} />
          {/if}
          <IconButton name="ellipsis-vertical" size={18} box={actionSize} label={t("ctx.more")} onclick={more} />
        </div>

        <div data-part="list-secondary" class="acts-r">
          {#if has}
            <SearchToggle box={narrow ? 30 : 36} bind:value={filterQ} bind:open={searchOpen} placeholder={t("add.search")} {narrow} />
          {/if}
          {#if sortId(l) && has}
            <button type="button" class="sort-btn" class:on={sort !== "custom"} use:tip={t("tip.arrow-up-down")} aria-label={`${t("tip.arrow-up-down")} · ${sortLabel}`} onclick={sortMenu}>
              {#if lvW >= 440}
                <SwapText text={sortLabel} />
                {#if sort !== "custom"}{@render sortArrow(dir)}{/if}
              {/if}
              <Icon name={lvW >= 440 || sort === "custom" ? "arrow-up-down" : dir === "asc" ? "arrow-up" : "arrow-down"} size={15} />
            </button>
          {/if}
        </div>
      </div>
    </header>

    <PluginSlot place="list" />
    {@render listBody()}
  </div>

  {#if drag}
    <div class="dragview" style:left="{drag.left}px" style:top="{drag.y - drag.dy}px" style:width="{drag.width}px">
      <SongRow tracks={[drag.track]} index={0} number={drag.from + 1} album={l.kind !== "album" || !!author || !!deezerList} lifted />
    </div>
  {/if}
{/if}

<style>
  .lv { display: flex; flex-direction: column; min-width: 0; padding-bottom: 20px; }

  /* Sticky compact bar on scroll (height 0 anchor avoids any flow shift). */
  .pin-anchor { position: sticky; top: 0; z-index: 20; height: 0; overflow: visible; margin: 0 calc(-1 * var(--page-x)); }
  .pin-bar { border-radius: var(--corner-md); overflow: hidden; box-shadow: 0 12px 30px rgba(0, 0, 0, .55), inset 0 -1px 0 rgba(255, 255, 255, .06); animation: pin-drop .14s var(--ease); }
  @keyframes pin-drop { from { transform: translateY(-6px); } to { transform: none; } }
  .pin-top { height: 56px; padding: 0 var(--page-x); display: flex; align-items: center; gap: 12px; min-width: 0; }
  .pin-title { font-size: calc(18px * var(--k)); font-weight: 700; color: var(--text); min-width: 0; }
  .pin-chip { display: inline-flex; align-items: center; gap: 6px; max-width: 160px; height: 26px; padding: 0 9px; border-radius: var(--corner-sm); background: #202024; font-size: var(--xs); color: var(--text); }
  .pin-chip:hover { background: #2c2c32; }
  .pin-cols { padding: 0 var(--page-x); border-top: 1px solid rgba(255, 255, 255, .08); }

  /* Top Spotify-style hero */
  .hero { position: relative; isolation: isolate; margin: -12px calc(-1 * var(--page-x)) 0; padding: 20px var(--page-x) 16px; border-radius: var(--corner-md) var(--corner-md) 0 0; display: flex; flex-direction: column; gap: 18px; }
  .hero-bg { position: absolute; inset: 0; border-radius: inherit; pointer-events: none; z-index: 0; transition: opacity .42s ease-out; }
  .hero-base.off { opacity: 0; }
  .hero-tint { opacity: 0; }
  .hero-tint.on { opacity: 1; }
  .hero.no-cover { padding-bottom: 14px; }
  .hero-main { position: relative; z-index: 1; display: flex; align-items: flex-end; gap: 22px; min-width: 0; }
  .narrow .hero { margin-top: calc(10px - var(--page-top)); padding: 10px 14px 4px; gap: 6px; }
  .narrow .kind { display: flex; flex-wrap: wrap; column-gap: 8px; }
  .date { font-weight: 400; color: var(--faint); }
  .hero-main.narrow { align-items: center; gap: 12px; }
  .narrow .info { gap: 3px; padding: 0; }
  .narrow .kind, .narrow .meta { font-size: var(--xs); }
  .narrow .sub { column-gap: 5px; row-gap: 3px; font-size: var(--xs); }
  .narrow .people { gap: 5px; }
  .narrow .avs.after { margin-left: -10px; }
  .narrow .veil span { display: none; }
  .narrow .acts { gap: 4px; min-height: 0; padding: 0; }
  .narrow .acts-l, .narrow .acts-play, .narrow .acts-r { gap: 1px; }
  .narrow .dlb { width: 32px; height: 32px; }
  .narrow .sort-btn { padding: 0 7px; gap: 3px; }
  .narrow .rows, .narrow .colwrap { margin-inline: calc(8px - var(--page-x)); }
  .narrow .colwrap { margin-top: 0; }
  .narrow .pin-cols { padding-inline: 8px; }
  .narrow .rows { padding-top: 0; }
  .narrow .colhead { height: 26px; gap: 7px; padding: 0 6px; }
  .lv.narrow { --song-gap: 7px; --song-inset: 6px; }
  .tight .hero { padding-inline: 8px; }
  .tight .acts-l, .tight .acts-play { gap: 0; }
  .tight .dlb { width: 30px; height: 30px; }
  .tight .people { flex-basis: 100%; }
  .tight .people + .sep { display: none; }
  .art { position: relative; flex: none; display: block; border-radius: var(--corner-md); box-shadow: 0 12px 32px rgba(0, 0, 0, .42); }
  .veil { position: absolute; inset: 0; border-radius: var(--corner-md); background: rgba(0, 0, 0, .55); display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; font-size: var(--sm); color: rgba(255, 255, 255, .95); opacity: 0; transition: opacity .15s ease-out; }
  .edit:hover .veil, .edit:focus-visible .veil { opacity: 1; }
  .info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 6px; padding-bottom: 2px; }
  .kind { font-size: var(--sm); font-weight: 500; line-height: 18px; color: var(--dim); }
  .title { margin: 0; font-weight: 700; line-height: 1.22; letter-spacing: -.02em; color: var(--text); overflow: hidden; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow-wrap: anywhere; }
  .author { max-width: 100%; font-size: inherit; color: inherit; transition: color .12s; }
  .author:hover { color: var(--text); }
  .desc { margin: 6px 0 0; font-size: var(--sm); line-height: 1.4; color: var(--dim); max-width: 640px; overflow: hidden; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow-wrap: anywhere; }
  .sub { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; min-height: 20px; font-size: var(--sm); color: var(--dim); min-width: 0; }
  .sep { color: var(--faint); }
  .sub :global(.artist-link) { font-weight: 500; color: var(--text); }
  .meta { font-size: var(--sm); color: var(--faint); }
  /* Owner, people who edit it, and the invite button: same round size as the pictures, on the song-count line. */
  .people { display: inline-flex; align-items: center; gap: 8px; min-width: 0; }
  .plus { flex: none; width: 26px; height: 26px; box-sizing: border-box; border-radius: 50%; display: grid; place-items: center; background: rgba(255, 255, 255, .1); border: 2px solid rgba(0, 0, 0, .6); color: var(--text); position: relative; z-index: 4; transition: background-color .12s ease-out, transform .12s ease-out; }
  .plus:hover { background: rgba(255, 255, 255, .18); }
  .plus:active { transform: scale(.94); }
  .avs { flex: none; display: inline-flex; align-items: center; border-radius: 999px; }
  .avs.after { margin-left: -14px; }
  .av { display: inline-flex; position: relative; }
  .av + .av { margin-left: -8px; }
  .pname { min-width: 0; font-size: var(--sm); font-weight: 600; color: var(--text); text-align: left; }
  .pname:hover { text-decoration: underline; }

  /* Unified options & filter/sort bar */
  .acts { position: relative; z-index: 1; display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; min-height: 50px; padding-top: 2px; min-width: 0; }
  .acts-l { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; min-width: 0; }
  .acts-play { display: inline-flex; align-items: center; gap: 8px; }
  .acts-r { display: flex; align-items: center; gap: 8px; margin-left: auto; min-width: 0; }
  .dlb { flex: none; width: 38px; height: 38px; display: grid; place-items: center; border-radius: var(--corner-control); transition: background-color .12s ease-out; }
  .act-btn:hover { background: var(--hover); }
  .act-btn:active { background: var(--active); }
  .sort-btn { display: inline-flex; align-items: center; gap: 7px; height: 32px; padding: 0 10px; border-radius: var(--corner-control); font-size: var(--sm); color: var(--dim); transition: background-color .12s ease-out, color .12s; }
  .sort-btn:hover { background: var(--hover); color: var(--text); }
  .sort-btn.on { color: var(--accent); background: rgba(var(--accent-rgb), .12); }

  /* Column headers aligned pixel-for-pixel with SongRow */
  .colwrap { margin-top: 6px; }
  .colhead { container-type: inline-size; display: flex; align-items: center; gap: 14px; height: 34px; padding: 0 10px; border-bottom: 1px solid rgba(255, 255, 255, .08); font-size: calc(12px * var(--k)); font-weight: 500; color: var(--faint); min-width: 0; }
  .colhead.pinned { border-bottom: 0; }
  .colhead.hidden { visibility: hidden; }
  .ch { display: inline-flex; align-items: center; gap: 6px; text-align: left; color: inherit; transition: color .12s; white-space: nowrap; }
  button.ch:hover { color: var(--text); }
  button.ch.on { color: var(--text); }
  .sarr { flex: none; fill: var(--accent); }
  .ch-num { flex: none; width: 26px; justify-content: center; text-align: center; }
  .ch-title { flex: 1; min-width: 0; }
  .ch-al { flex: 0 1 200px; width: 200px; min-width: 0; }
  .ch-like { flex: none; width: 29px; }
  .ch-by { flex: none; width: 22px; }
  .ch-du { flex: none; width: 40px; padding-left: 6px; gap: 4px; }
  .ch-more { flex: none; width: 28px; }
  @container (max-width: 360px) { .ch-num { width: 20px; } .ch-du { display: none; } }

  .body-pad { padding-top: 12px; }
  .rows { display: flex; flex-direction: column; padding-top: 4px; }
  .sk-row { display: flex; align-items: center; gap: 14px; height: 56px; padding: 0 10px; }
  .sk-num { flex: none; width: 26px; display: grid; place-items: center; }
  .sk-tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 7px; }
  .sk-al { flex: 0 1 200px; width: 200px; min-width: 0; display: flex; }
  .sk-like { flex: none; width: 29px; }
  .sk-du { flex: none; width: 40px; display: flex; align-items: center; }
  .sk-more { flex: none; width: 28px; }

  .slot { position: relative; height: 56px; }
  .slot.intro { animation: rise-in .36s var(--ease) backwards; }
  .mover { position: absolute; left: 0; right: 0; top: 0; transition: transform .18s var(--ease); }
  .settle .mover { transition: none; }
  .mover.lifted { opacity: 0; }
  .dragging, .dragging :global(*) { cursor: grabbing; }
  .dragview { position: fixed; z-index: 60; pointer-events: none; }
</style>

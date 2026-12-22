// What the list / artist pages and the song menu do (src/app/lists.rs,
// app/menus.rs, app/library.rs, app/artist.rs). Things the shared `app`
// state has no method for live here and go straight to the backend.
import { app } from "../../state.svelte";
import { listSortDirs } from "../../ui.svelte";
import { backend } from "../../api/backend";
import { listId, primaryArtist, splitArtists, trackKey, type ArtistPage, type Library, type ListKey, type Playlist, type Track } from "../../api/types";
import { t, tf } from "../../i18n.svelte";
import { editRule, smart } from "../../smart-library.svelte";
import { pickSquarePicture } from "../../picture";
import { listShuffleAction } from "./shuffle-action";

export type PlaylistX = Playlist;
export type LibraryX = Library;
export const lib = () => app.library as LibraryX;
export const playlistX = (id: string) => app.playlist(id) as PlaylistX | undefined;

// ---- sorting (app/lists.rs + UI asc/desc direction) ----
export type ListSort = "custom" | "title" | "artist" | "album" | "duration";
export type SortDir = "asc" | "desc";

/** ListRef::sort_id: stable key for per-list sorting. */
export function sortId(l: ListKey): string | null {
  return listId(l);
}
export function listSort(l: ListKey): ListSort {
  const id = sortId(l);
  return ((id && (app.config?.lists.sort[id] as ListSort)) || "custom");
}
export function listSortDir(l: ListKey): SortDir {
  const id = sortId(l);
  return id && listSortDirs[id] === "desc" && listSort(l) !== "custom" ? "desc" : "asc";
}
export function setListSort(l: ListKey, s: ListSort, dir: SortDir = "asc") {
  const id = sortId(l);
  if (!id) return;
  if (s === "custom" || dir === "asc") delete listSortDirs[id];
  else listSortDirs[id] = "desc";
  try {
    if (typeof localStorage !== "undefined") localStorage.setItem("glyph:list-sort-dir", JSON.stringify($state.snapshot(listSortDirs)));
  } catch { /* ignore storage quota errors */ }
  app.selectedRow = null;
  return app.setConfig((c) => { if (s === "custom") delete c.lists.sort[id]; else c.lists.sort[id] = s; });
}
/** sort_order: stable, missing albums / lengths always last regardless of direction. */
export function sortOrder(tracks: Track[], s: ListSort, desc = false): number[] {
  const order = tracks.map((_, i) => i);
  const tx = (v?: string | null) => (v ?? "").trim().toLowerCase();
  const cmpTuple = (a: (string | number)[], b: (string | number)[]) => {
    for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] < b[i] ? -1 : 1;
    return 0;
  };
  // Read each reactive track and normalize its fields once per sort.
  const key = (tr: Track): (string | number)[] => {
    switch (s) {
      case "title": return [tx(tr.title), tx(tr.artist)];
      case "artist": return [tx(tr.artist), tx(tr.album), tx(tr.title)];
      case "album": return [tx(tr.album), tx(tr.artist), tx(tr.title)];
      case "duration": return [tr.duration_ms ?? 0];
      default: return [];
    }
  };
  if (s !== "custom") {
    const keys = tracks.map(key);
    const missing = s === "album" ? tracks.map((tr) => tr.album == null)
      : s === "duration" ? tracks.map((tr) => tr.duration_ms == null) : null;
    const sign = desc ? -1 : 1;
    order.sort((a, b) => {
      if (missing && missing[a] !== missing[b]) return missing[a] ? 1 : -1;
      return cmpTuple(keys[a], keys[b]) * sign || a - b;
    });
  }
  return order;
}
/** The list's songs in the order the list view shows (and plays) them. */
export function shownTracks(l: ListKey): Track[] {
  const tracks = app.listTracks(l);
  const s = listSort(l);
  return s === "custom" ? tracks : sortOrder(tracks, s, listSortDir(l) === "desc").map((i) => tracks[i]);
}

// ---- playing ----
/** "Liked Songs" etc.: where the queue came from. */
export function contextOf(l: ListKey | null): string | undefined {
  return l ? app.listTitle(l) : undefined;
}
/** menus.rs play_shuffled: the whole list dealt with shuffle on. */
export function playShuffled(tracks: Track[], context?: string) {
  const ok = tracks.filter((x) => app.allowed(x));
  if (!ok.length) return;
  const l = app.view === "list" ? app.openList : null;
  const fromList = l && l.kind === "album" ? { ...l, tracks: [] } : l;
  app.player = { ...app.player, shuffle: true };
  backend().call("set_playing_from", { list: fromList });
  const from = { list: fromList, artist: app.view === "artist" ? app.openArtist : null, search: app.view === "search" };
  return backend().call("play_shuffled", { tracks: ok, context: context ?? null, from });
}
/** Shuffle button beside Play: toggles shuffle when active or playing here, else starts shuffled. */
export function toggleListShuffle(tracks: Track[], context: string | undefined, here: boolean) {
  const action = listShuffleAction(here, app.player.shuffle);
  if (action === "turn_off") return app.setShuffle(false);
  if (action === "turn_on") return app.setShuffle(true);
  return playShuffled(tracks, context);
}
/** Play button beside Shuffle: pauses/resumes when here, otherwise respects current shuffle mode. */
export function playListTracks(tracks: Track[], context: string | undefined, here: boolean) {
  if (here) return app.togglePlay();
  if (app.player.shuffle) return playShuffled(tracks, context);
  const i = tracks.findIndex((x) => app.allowed(x));
  if (i >= 0) return app.play(tracks, i, context);
}
/** menus.rs queue_all. */
export function queueAll(tracks: Track[]) {
  const ok = tracks.filter((x) => app.allowed(x));
  if (!ok.length) return;
  return app.queueAdd(ok, false);
}
/** Every song "play next", keeping their order. */
export function playNextAll(tracks: Track[]) {
  return app.queueAdd(tracks.filter((x) => app.allowed(x)), true);
}
/** Keys for the radio buttons: spinner while loading, accent while it plays (app.isRadioLoading / isRadioOn). */
export const listRadioKey = (l: ListKey) => `list:${listId(l) ?? l.kind}`;
export const artistRadioKey = (artist: string) => `artist:${artist.toLowerCase()}`;
export const songRadioKey = (track: Track) => `song:${trackKey(track)}`;
export const listRadio = (l: ListKey) => app.startRadio(listRadioKey(l), () => backend().call("list_radio", { list: l }));
export const artistRadio = (artist: string) => app.startRadio(artistRadioKey(artist), () => backend().call("artist_radio", { artist, page_tracks: app.artists[artist.toLowerCase()]?.tracks?.slice(0, 5) ?? null }));
export const songRadio = (track: Track) => app.startRadio(songRadioKey(track), () => backend().call("song_radio", { track, title: track.title }));
/** One of `tracks` is the current song. */
export function playingFrom(tracks: Track[]): boolean {
  const k = app.currentKey;
  return !!k && tracks.some((x) => trackKey(x) === k);
}

// ---- downloads (app/downloads.rs) ----
export const isDownloading = (tr: Track) => trackKey(tr) in app.downloading;
export function removeDownloads(tracks: Track[]) {
  app.forgetSaved(tracks);
  for (const tr of tracks) backend().call("download_remove", { track: tr });
  app.toast(tracks.length === 1 ? t("toast.dl_removed_one") : tf("toast.dl_removed", { n: tracks.length }));
}
/** Membership changes rarely. Progress events only need the active keys. */
export function downloadSummary(tracks: Track[]) {
  // Reflect.ownKeys tracks membership without reading reactive progress values.
  const active = new Set(Reflect.ownKeys(app.downloading));
  const busy: string[] = [];
  let saved = 0, done = 0;
  for (const tr of tracks) {
    const key = trackKey(tr);
    const downloaded = app.isDownloadedKey(key);
    if (downloaded) saved++;
    if (active.has(key)) busy.push(key);
    else if (downloaded) done++;
  }
  return { total: tracks.length, saved, done, busy };
}

type DownloadSummary = ReturnType<typeof downloadSummary>;

export function downloadsView({ total, done, busy }: DownloadSummary): { state: "none" | "busy" | "done"; progress: number | null } {
  if (!busy.length) return { state: total > 0 && done === total ? "done" : "none", progress: null };
  const sum = busy.reduce((n, k) => n + (app.downloading[k] ?? 0), done);
  return { state: "busy", progress: sum / total };
}
export function downloadTip({ total, saved, busy }: DownloadSummary): string {
  if (busy.length) return `${tf("tip.dl_busy", { done: saved, total })} · ${t(busy.length === 1 ? "ctx.cancel_download" : "ctx.cancel_downloads")}`;
  return saved === 0 ? t("tip.download") : tf("tip.dl_saved", { done: saved, total });
}

// ---- lists ----
/** Kind label of an own playlist ("Local playlist" ...). */
export function scopeKey(p: PlaylistX | undefined): string {
  if (!p || p.local_only || !app.account) return "playlist.scope.local";
  return p.auto_download ? "playlist.scope.offline" : "playlist.scope.account";
}
/** AlbumKind::from_count: 1-3 single, 4-6 EP, more an album. */
export function kindFromCount(n: number): string {
  return t(n <= 3 ? "album.kind.single" : n <= 6 ? "album.kind.ep" : "album.kind.album");
}
export function releaseKind(kind: string): string {
  return t(`album.kind.${kind}`);
}
/** How many loading skeleton rows an album/single needs while its tracks load. */
export function albumSkeletonCount(l: ListKey | null | undefined, fallbackKind?: string): number {
  if (l?.kind !== "album") return 8;
  const kind = l.releaseKind ?? fallbackKind;
  if (kind === "single") return 1;
  if (l.expectedTracks && l.expectedTracks > 0) return Math.min(10, Math.max(1, l.expectedTracks));
  if (kind === "ep") return 4;
  return 8;
}
// ---- "Save to" picker (right-click on a heart) ----

/** `oncontextmenu` of a heart: opens the "Save to" picker for `tr` at the pointer. */
export function saveMenu(tr: Track | null | undefined) {
  return (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (tr) app.openCtx({ x: e.clientX, y: e.clientY, track: tr, save: true });
  };
}
/** Where `tr` is in playlist `id` (-1 if not there). */
export function indexInPlaylist(id: string, tr: Track): number {
  const k = trackKey(tr);
  return app.playlist(id)?.tracks.findIndex((x) => trackKey(x) === k) ?? -1;
}
/** Adds `tr` to playlist `id`, or takes it out when it is already there.
 *  The tick in the menu shows it (tap again to undo): no toast on top. */
export function toggleInPlaylist(id: string, tr: Track) {
  const p = app.playlist(id);
  if (!p) return;
  const i = indexInPlaylist(id, tr);
  if (i < 0) {
    p.tracks = [...p.tracks, tr];
    app.addToPlaylist(id, [tr], true);
    return;
  }
  p.tracks = p.tracks.filter((_, j) => j !== i);
  app.removeFromList({ kind: "playlist", id }, i);
}

export function openNameDialog(tracks: Track[] = [], rename: string | null = null) {
  app.ctx = null;
  const rule = rename && smart.rules.find((r) => r.playlistId === rename);
  if (rule) return editRule(rule);
  app.nameDialog = { tracks, rename, initial: rename ? app.playlist(rename)?.name ?? "" : "" };
}
/** lists.rs remove_shown: removes the row shown at `i` (the rows may be
 *  sorted); the toast offers to put it back. */
export function removeShown(l: ListKey, i: number) {
  const tracks = app.listTracks(l);
  const s = listSort(l);
  const at = s === "custom" ? i : sortOrder(tracks, s, listSortDir(l) === "desc")[i];
  const tr = at == null ? undefined : tracks[at];
  if (!tr) return;
  const name = app.listTitle(l);
  if (l.kind === "recent") {
    backend().call("recent_remove_track", { track: tr });
    return;
  }
  const index = l.kind === "liked" || l.kind === "artist_liked" ? app.library.liked.findIndex((x) => x.id === tr.id && x.source === tr.source) : at;
  app.removeFromList(l.kind === "artist_liked" ? { kind: "liked" } : l, index);
  if (l.kind === "album") return;
  if (l.kind === "downloads") {
    app.toast(t("toast.dl_removed_one"), "ok", app.canDownload ? { label: t("toast.undo"), run: () => app.download([tr]) } : undefined);
    return;
  }
  const target: ListKey = l.kind === "artist_liked" ? { kind: "liked" } : l;
  app.toast(`${tf("toast.removed_from", { name })} · ${tr.title}`, "ok", { label: t("toast.undo"), run: () => backend().call("list_insert", { list: target, index, track: tr }) });
}
/** library.rs delete_playlist: confirm first, then delete with an undo in the toast. */
export function deletePlaylist(id: string) {
  const name = app.playlist(id)?.name;
  if (name == null) return;
  app.ask({
    title: t("list.delete.confirm.title"),
    body: tf("list.delete.confirm.body", { name }),
    ok: t("list.delete.confirm.ok"),
    danger: true,
    run: () => {
      app.deletePlaylist(id);
      app.toast(`${t("toast.playlist_deleted")} · ${name}`, "ok", { label: t("toast.undo"), run: () => backend().call("playlist_restore", { id }) });
    },
  });
}
export const restorePlaylist = (id: string) => backend().call("playlist_restore", { id });
export const purgePlaylist = (id: string) => backend().call("playlist_purge", { id });
export const restoreVersion = (revision: string) => backend().call("playlist_restore_version", { revision });
export const setPlaylistStorage = (id: string, mode: 0 | 1 | 2) => backend().call("playlist_storage", { id, mode });
export const toggleAutoDownload = (id: string) => backend().call("playlist_auto_download", { id, on: !playlistX(id)?.auto_download });
export const setLikedAutoDownload = (on: boolean) => backend().call("liked_auto_download", { on });
/** Picks a picture for playlist `id` (512 px WebP, made here) and hands it to the backend. */
export async function pickCover(id: string) {
  try {
    const data = await pickSquarePicture();
    if (data) await backend().call("playlist_set_cover", { id, data });
  } catch (e) {
    app.toastProblem(tf("toast.cover_error", { e: String((e as Error)?.message ?? e) }));
  }
}
export const removeCover = (id: string) => backend().call("playlist_remove_cover", { id });
export const shareList = (l: ListKey) => app.share({ list: l });
export const hideSidebar = (id: string) => backend().call("hide_sidebar", { id });

// ---- artists ----
export function artistPage(name: string): ArtistPage | undefined {
  return app.artists[name.toLowerCase()];
}
export const isVerified = (name: string) => app.isVerifiedArtist(name);
/** similar_artist_track: a song already known for `name` (its page, recent,
 *  liked, playlists, saved albums or downloads) for the last-resort round picture
 *  fallback. Prefers primary-artist tracks (and tracks with a cover) over features. */
export function artistTrack(name: string): Track | null {
  const n = name.trim().toLowerCase();
  if (!n) return null;
  const ownTracks = artistPage(name)?.tracks;
  if (ownTracks?.length) {
    return ownTracks.find((x) => Boolean(x.cover_url)) ?? ownTracks[0];
  }
  let primaryNoCover: Track | null = null;
  let featured: Track | null = null;
  const check = (x: Track): Track | null => {
    const cleanArtist = x.artist.replace(/\s*-\s*topic$/i, "").trim();
    if (primaryArtist(cleanArtist).trim().toLowerCase() === n) {
      if (x.cover_url) return x;
      if (!primaryNoCover) primaryNoCover = x;
      return null;
    }
    if (!featured && splitArtists(cleanArtist).some((a) => a.trim().toLowerCase() === n)) {
      featured = x;
    }
    return null;
  };
  for (const r of app.library.recent) {
    if (r.kind === "artist" && r.name.trim().toLowerCase() === n && r.track) return r.track;
    if (r.kind === "song") {
      const hit = check(r.track);
      if (hit) return hit;
    }
  }
  for (const x of app.library.liked) {
    const hit = check(x);
    if (hit) return hit;
  }
  for (const pl of app.library.playlists) {
    for (const x of pl.tracks) {
      const hit = check(x);
      if (hit) return hit;
    }
  }
  for (const al of app.library.saved_albums) {
    if (al.kind === "album") {
      if (al.cover) {
        const hit = check(al.cover);
        if (hit) return hit;
      }
      for (const x of al.tracks) {
        const hit = check(x);
        if (hit) return hit;
      }
    }
  }
  for (const x of app.library.downloads) {
    const hit = check(x);
    if (hit) return hit;
  }
  return primaryNoCover ?? featured;
}
export function isHiddenArtist(name: string): boolean {
  const n = name.toLowerCase();
  return (lib().hidden_artists ?? []).some((x) => x.toLowerCase() === n);
}
export function toggleHiddenArtist(name: string) {
  const hidden = !isHiddenArtist(name);
  backend().call("hide_artist", { artist: name, on: hidden });
  app.toast(tf(hidden ? "toast.artist_hidden" : "toast.artist_shown", { name }));
}
/** Phones: the share menu; desktop: copies the artist's link. */
export const copyArtistLink = (artist: string) => app.shareArtist(artist);
export const recommendFeedback = (artist: string, preference: 1 | -1 | -2 | null) => backend().call("recommend_feedback", { artist, preference });

/** lists.rs artist_releases: the songs found, grouped by album name. */
export function groupAlbums(tracks: Track[]): { title: string; tracks: Track[] }[] {
  const out: { title: string; tracks: Track[] }[] = [];
  for (const tr of tracks) {
    const a = tr.album?.trim();
    if (!a) continue;
    const g = out.find((x) => x.title.toLowerCase() === a.toLowerCase());
    if (g) g.tracks.push(tr); else out.push({ title: tr.album!, tracks: [tr] });
  }
  return out;
}
/** compact_count: 1234 -> "1.2K", 3_400_000 -> "3.4M". */
export function compactCount(n: number): string {
  if (n < 1000) return String(n);
  if (n < 1_000_000) return `${(n / 1e3).toFixed(1)}K`.replace(".0K", "K");
  return `${(n / 1e6).toFixed(1)}M`.replace(".0M", "M");
}

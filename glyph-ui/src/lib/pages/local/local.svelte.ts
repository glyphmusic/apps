// State and actions of the "Local files" page (app/local.rs LocalView +
// Glyph::open_local / rescan_local / add_local_folder / remove_local_folder /
// set_local_tab / open_local_* / local_up / play_local). The music folders
// are config.local.folders; what the page shows is built by the backend
// (`local_page`), the UI only keeps where in the folders / artists / albums
// it is and the filter. Kept in a module so the page stays where it was when
// the user comes back.
import { backend } from "../../api/backend";
import { app } from "../../state.svelte";
import { t, tf } from "../../i18n.svelte";
import type { LocalShortcut, Track } from "../../api/types";

export const LOCAL_FOLDERS = 0, LOCAL_ARTISTS = 1, LOCAL_ALBUMS = 2, LOCAL_SONGS = 3;

export interface LocalPage {
  /** Songs in the library (all folders), and the scan progress while one runs. */
  total: number;
  progress: [number, number] | null;
  /** Subfolders (folders tab) or the music folders themselves, with their song count. */
  dirs: { path: string; name: string; count: number; folders?: number }[];
  /** Artists (artists tab, none open). */
  artists: { name: string; count: number }[];
  /** Albums (albums tab, none open); `cover` is the first song. */
  albums: { title: string; artist: string; count: number; cover: Track | null }[];
  /** Songs to list. */
  tracks: Track[];
}

export const emptyPage = (): LocalPage => ({ total: 0, progress: null, dirs: [], artists: [], albums: [], tracks: [] });

export const local = $state({
  tab: LOCAL_FOLDERS,
  dir: null as string | null,
  artist: null as string | null,
  album: null as [string, string] | null,
  /** Filter typed into the search field (lowercase). */
  query: "",
  scanning: false,
  scanned: false,
  /** Play in a folder includes the songs of its subfolders. */
  deep: false,
  /** Bumped when the library changed (scan done). */
  gen: 0,
});

export const roots = () => app.config?.local.folders ?? [];

/** Last part of a path ("Music"; a drive root keeps its whole path). */
export function displayName(p: string): string {
  const parts = p.replace(/[\\/]+$/, "").split(/[\\/]/);
  return parts[parts.length - 1] || p;
}

/** Same arguments the backend gets for the page and for "play". */
export const pageArgs = () => ({ tab: local.tab, dir: local.dir, artist: local.artist, album: local.album, query: local.query.trim().toLowerCase() });

/** Reads the folders again whenever the page opens, so new songs show up (only changed files are read). */
export function openLocal() {
  if (!local.scanned || roots().length) rescan();
}

/** Reads the music folders again. */
export async function rescan() {
  if (local.scanning) return;
  local.scanning = true;
  local.scanned = true;
  const folders = [...roots()];
  const quiet = folders.length === 0;
  try {
    const r = await backend().call<{ files: number; read: number; failed: number; code?: string }>("local_scan", { folders });
    if (r && (r.failed > 0 || r.code)) app.toastProblem(tf("local.scan.failed", { n: r.failed }), r.code);
    else if (r && r.read > 0 && !quiet) app.toast(tf("local.scan.done", { n: r.files }));
  } catch (e) {
    app.toastProblem(String((e as Error)?.message ?? e));
  }
  local.scanning = false;
  local.gen++;
  if (JSON.stringify(roots()) !== JSON.stringify(folders)) rescan();
}

/** Asks for a folder and adds it to the music folders. */
export async function addFolder() {
  let paths: string[] | null;
  try {
    paths = await backend().call<string[] | null>("pick_folders", { prompt: t("local.add") });
  } catch (e) {
    const msg = String((e as Error)?.message ?? e);
    // Android: reading music was not allowed, or the folder has no path (a cloud folder).
    if (msg.includes("no_folder_access")) app.toastProblem(t("local.no_access"));
    else app.toastProblem(msg);
    return;
  }
  if (!paths?.length) return;
  let added = false;
  app.setConfig((c) => {
    for (const p of paths) {
      if (!c.local.folders.some((f) => f.toLowerCase() === p.toLowerCase())) { c.local.folders.push(p); added = true; }
    }
  });
  if (added) { local.dir = null; rescan(); }
}

/** Removes a music folder (its files stay where they are). */
export function removeFolder(folder: string) {
  app.setConfig((c) => { c.local.folders = c.local.folders.filter((f) => f !== folder); });
  if (local.dir && local.dir.startsWith(folder)) local.dir = null;
  rescan();
}

export function setTab(tab: number) { local.tab = tab; }
export function openDir(dir: string | null) { local.dir = dir; }
export function openArtist(name: string | null) { local.artist = name; }
export function openAlbum(a: [string, string] | null) { local.album = a; }

/** One step up inside the page (folder, artist, album); false when there is nothing to go up to. */
export function up(): boolean {
  const rs = roots();
  if (local.tab === LOCAL_FOLDERS) {
    const dir = local.dir;
    if (!dir) return false;
    if (rs.includes(dir)) openDir(null);
    else openDir(dir.replace(/[\\/]+[^\\/]*$/, "") || null);
    return true;
  }
  if (local.tab === LOCAL_ARTISTS && local.artist) { openArtist(null); return true; }
  if (local.tab === LOCAL_ALBUMS && local.album) { openAlbum(null); return true; }
  return false;
}

/** Plays what the page lists. In a folder: only its own songs, or with
 *  `deep` (or when it holds only subfolders) every song below it too. */
export function playLocal(shuffle: boolean, deep = local.deep) {
  return backend().call("local_play", { ...pageArgs(), shuffle, deep });
}
/** Plays one folder (menu of a folder row). */
export function playFolder(dir: string, shuffle: boolean, deep: boolean) {
  return backend().call("local_play", { tab: LOCAL_FOLDERS, dir, artist: null, album: null, query: "", shuffle, deep });
}

// ----------------------------------------------------- folders in the library
// A local folder can be added to the library on this device (config.local.
// shortcuts: never synced), with its own name and icon, and pinned so it
// also shows in the sidebar. Opening one opens "Local files" at that folder.

/** Icons a library folder can get. */
export const SHORTCUT_ICONS = ["folder", "music-2", "disc-3", "headphones", "mic-vocal", "radio", "audio-lines", "heart", "flame", "sparkles", "trophy", "hard-drive"] as const;

export const shortcuts = () => app.config?.local.shortcuts ?? [];
export const shortcutOf = (path: string) => shortcuts().find((s) => s.path === path) ?? null;
export const shortcutName = (s: LocalShortcut) => s.name?.trim() || displayName(s.path);

function editShortcut(path: string, f: (s: LocalShortcut) => void) {
  app.setConfig((c) => {
    const s = (c.local.shortcuts ??= []).find((x) => x.path === path);
    if (s) f(s);
  });
}

export function addShortcut(path: string, pinned = false) {
  if (shortcutOf(path)) { if (pinned) editShortcut(path, (s) => { s.pinned = true; }); return; }
  app.setConfig((c) => { (c.local.shortcuts ??= []).push({ path, pinned }); });
  app.toast(t("local.lib.added"));
}
export function removeShortcut(path: string) {
  app.setConfig((c) => { c.local.shortcuts = (c.local.shortcuts ?? []).filter((s) => s.path !== path); });
}
export function togglePinShortcut(path: string) {
  if (!shortcutOf(path)) { addShortcut(path, true); return; }
  editShortcut(path, (s) => { s.pinned = !s.pinned; });
}
export function setShortcutIcon(path: string, icon: string) {
  if (!shortcutOf(path)) addShortcut(path);
  editShortcut(path, (s) => { s.icon = icon === "folder" ? null : icon; });
}
export function renameShortcut(path: string) {
  const cur = shortcutOf(path);
  app.nameDialog = {
    tracks: [], initial: cur ? shortcutName(cur) : displayName(path), title: t("local.lib.rename"), placeholder: displayName(path), okLabel: t("dialog.save"), nonEmpty: true,
    onSubmit: (name: string) => {
      if (!shortcutOf(path)) addShortcut(path);
      const clean = name.trim();
      editShortcut(path, (s) => { s.name = clean && clean !== displayName(path) ? clean : null; });
    },
  };
}
/** Puts the folder into a library folder (only on this device; null = top level). */
export function setShortcutFolder(path: string, folder: string | null) {
  if (!shortcutOf(path)) addShortcut(path);
  editShortcut(path, (s) => { s.folder = folder; });
}
/** New library folder; with `path`, that local folder moves into it. */
export function newLibraryFolder(path: string | null = null) {
  const n = (app.library.folders?.length ?? 0) + 1;
  app.nameDialog = {
    tracks: [], initial: "", title: t("library.folder.new"), placeholder: t("library.folder.placeholder"), fallback: tf("library.folder.default_name", { n }),
    onSubmit: async (name: string) => {
      const id = await backend().call<string>("folder_create", { name, playlists: [] });
      if (id && path) setShortcutFolder(path, id);
    },
  };
}
/** Right click / long press on the empty part of "Local files". */
export function localPageMenu(e: MouseEvent) {
  const el = e.target as HTMLElement | null;
  if (e.defaultPrevented || el?.closest("input, textarea, button, a, [role='button']")) return;
  e.preventDefault(); e.stopPropagation();
  app.openCtx({ x: e.clientX, y: e.clientY, track: null, localPage: true });
}

/** Library entries of the library folder `folder` (null = top level). Entries
 *  whose library folder was deleted show at the top level again. */
export function shortcutsIn(folder: string | null) {
  const ids = new Set((app.library.folders ?? []).map((f) => f.id));
  return shortcuts().filter((s) => (s.folder && ids.has(s.folder) ? s.folder : null) === folder);
}

/** Opens "Local files" at the folder. */
export function openShortcut(path: string) {
  local.tab = LOCAL_FOLDERS;
  local.dir = path;
  app.navigate("local");
}
/** Long press / right click on a folder row of "Local files" or a library folder. */
export function shortcutMenu(e: MouseEvent, path: string) {
  e.preventDefault(); e.stopPropagation();
  app.openCtx({ x: e.clientX, y: e.clientY, track: null, localDir: path });
}

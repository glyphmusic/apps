import { backend } from "./api/backend";
import type { Library, ListKey, Playlist } from "./api/types";
import { tf } from "./i18n.svelte";

export const saves = $state<Record<string, number>>({});
const pending = new Map<string, Promise<void>>();

export function saveSource(list: ListKey | null, own: Playlist | undefined, signedIn: boolean, published: string[]) {
  if (list?.kind === "album") return list.playlistSource;
  if (signedIn && own && !own.local_only && !own.owner) {
    if (published.includes(own.id)) return "glyph:me:" + own.id;
    return importedSource(own.origin);
  }
}

// Only canonical playlist IDs leave the device. Ignore tracking parameters,
// account feeds, generated radio stations, personal mixes and local files.
export function importedSource(origin?: string | null): string | undefined {
  if (!origin) return;
  let url: URL;
  try { url = new URL(origin); } catch { return; }
  if (url.protocol !== "https:") return;
  const host = url.hostname.replace(/^(www|m)\./, "");
  const path = url.pathname;
  if (host === "glyph.my") {
    const id = path.match(/^\/p\/([a-zA-Z0-9]{8}|[a-zA-Z0-9]{12})\/?$/)?.[1];
    if (id) return "share:" + id;
  }
  if (host === "deezer.com") {
    const id = path.match(/\/playlist\/([1-9]\d*)\/?$/)?.[1];
    if (id) return "deezer:" + id;
  }
  if (host === "open.spotify.com") {
    const id = path.match(/\/playlist\/([a-zA-Z0-9]{22})\/?$/)?.[1];
    if (id && !id.startsWith("37i9dQZF1E")) return "spotify:" + id;
  }
  if (host === "youtube.com" || host === "music.youtube.com" || host === "youtu.be") {
    const id = url.searchParams.get("list");
    if (id && /^PL[\w-]+$/.test(id)) return "youtube:" + id;
  }
  if (host === "music.apple.com" && path.includes("/playlist/")) {
    const id = path.match(/\/(pl\.[\w-]+)\/?$/)?.[1];
    if (id) return "apple:" + id;
  }
  if (host === "soundcloud.com") {
    const set = path.match(/^\/([\w-]+)\/sets\/([\w-]+)\/?$/);
    if (set) return "soundcloud:" + set[1] + "/" + set[2];
  }
}

export function trackImports(before: Library, patch: Partial<Library>) {
  if (!patch.playlists) return;
  const sources = (rows: Playlist[]) => new Set(rows.flatMap(p => {
    const key = !p.local_only && !p.collab && importedSource(p.origin);
    return key ? [key] : [];
  }));
  const old = sources(before.playlists);
  const current = sources(patch.playlists);
  for (const key of current) if (!old.has(key)) void updateSaves([key], true);
  // A library reset on sign-out is not a deletion.
  for (const key of old) {
    if (current.has(key) || (patch.saved_albums ?? before.saved_albums).some(a => a.kind === "album" && a.playlistSource === key)) continue;
    if (patch.playlist_trash?.some(t => before.playlists.some(p => p.id === t.id && importedSource(p.origin) === key))) {
      void updateSaves([key], false);
    }
  }
}

export function saveLabel(n: number) {
  return tf(n === 1 ? "playlist.one_save" : "playlist.n_saves", { n });
}

// Serialize changes per playlist. An older search response must never undo a later toggle.
export async function updateSaves(keys: string[], on?: boolean) {
  if (!keys.length || backend().kind === "demo") return;
  const previous = pending.get(keys[0]);
  const request = async () => {
    if (on != null && previous) await previous;
    try {
      const counts = await backend().call<Record<string, number>>("playlist_saves", { keys, on });
      for (const key of keys) {
        if (pending.get(key) === task && Number.isSafeInteger(counts?.[key])) saves[key] = counts[key];
      }
    } catch {
      // Saving locally still works offline and with older servers.
    }
  };
  const task: Promise<void> = Promise.resolve().then(request);
  for (const key of keys) if (on != null || !pending.has(key)) pending.set(key, task);
  await task;
  for (const key of keys) if (pending.get(key) === task) pending.delete(key);
}

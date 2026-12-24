// Songs that fit a playlist (backend `add_suggestions`), shared by the
// "Recommended" section and the "Add songs" panel. Kept for a while, so coming
// back to a playlist shows them at once.
import { backend } from "./api/backend";
import type { Track } from "./api/types";

const KEEP_MS = 10 * 60_000;
const MAX = 30;
const kept = new Map<string, { at: number; size: number; songs: Promise<Track[]> }>();

/** `size`: songs in the playlist now; an answer for another size is not reused.
 *  `fresh` asks again even when an answer is kept (refresh button). */
export function playlistSuggestions(id: string, size: number, fresh = false): Promise<Track[]> {
  const hit = kept.get(id);
  if (hit && !fresh && hit.size === size && Date.now() - hit.at < KEEP_MS) return hit.songs;
  const songs = backend().call<Track[]>("add_suggestions", { id }).then((v) => v ?? []);
  const entry = { at: Date.now(), size, songs };
  kept.delete(id);
  kept.set(id, entry);
  if (kept.size > MAX) kept.delete(kept.keys().next().value!);
  // Nothing found or an error is not kept: the next visit asks again.
  const forget = () => { if (kept.get(id) === entry) kept.delete(id); };
  songs.then((v) => { if (!v.length) forget(); }, forget);
  return songs;
}

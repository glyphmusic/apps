// Tracks that Glyph could not obtain (persisted globally on glyph-server and
// updated live by the next-10 queue pre-checker and playback outcomes).
// Unavailable songs render greyed out everywhere (including the queue view),
// remain clickable so listeners can try again, and immediately revert once found.
import { backend } from "./api/backend";
import { trackKey, type Track } from "./api/types";
import { netDown } from "./net.svelte";
import { isLocalSong } from "./local-here.svelte";

const QUERY_TTL_MS = 2 * 60_000;
const BATCH_DELAY_MS = 60;
const BATCH_LIMIT = 100;

export const unavail = $state({
  /** UI track keys currently known to be unavailable. */
  keys: new Set<string>(),
});

let queriedAt = new Map<string, number>();
let pending = new Map<string, Track>();
let timer: ReturnType<typeof setTimeout> | undefined;

function isLocalTrack(t: Track): boolean {
  return isLocalSong(t) || t.id.startsWith("import:");
}

export function isUnavailable(t: Track | null | undefined): boolean {
  if (!t || isLocalTrack(t)) return false;
  return unavail.keys.has(trackKey(t));
}

export function applyUnavailableDelta(delta: { unavailable?: string[]; available?: string[] }) {
  const add = delta.unavailable ?? [];
  const rem = delta.available ?? [];
  if (!add.length && !rem.length) return;
  let changed = false;
  const next = new Set(unavail.keys);
  for (const k of add) {
    if (!next.has(k)) { next.add(k); changed = true; }
  }
  for (const k of rem) {
    if (next.delete(k)) changed = true;
  }
  if (changed) unavail.keys = next;
}

export async function hydrateUnavailable() {
  try {
    const keys = await backend().call<string[] | undefined>("unavailable_state");
    if (!keys?.length) return;
    applyUnavailableDelta({ unavailable: keys });
  } catch { /* older backend */ }
}

export function resetUnavailableCache() {
  queriedAt = new Map();
  pending = new Map();
  clearTimeout(timer);
  timer = undefined;
}

/** Coalesced batch check for any rendered track row/card against the server. */
export function checkUnavailable(t: Track | null | undefined) {
  if (!t || isLocalTrack(t) || netDown()) return;
  if (!t.title?.trim() || !t.artist?.trim()) return;
  const k = trackKey(t);
  const last = queriedAt.get(k);
  if (last !== undefined && Date.now() - last < QUERY_TTL_MS) return;
  queriedAt.set(k, Date.now());
  pending.set(k, t);
  if (pending.size >= BATCH_LIMIT) {
    clearTimeout(timer);
    timer = undefined;
    void flush();
  } else {
    timer ??= setTimeout(() => { timer = undefined; void flush(); }, BATCH_DELAY_MS);
  }
}

async function flush() {
  if (!pending.size || netDown()) { pending.clear(); return; }
  const entries = [...pending.entries()];
  pending.clear();
  for (let i = 0; i < entries.length; i += BATCH_LIMIT) {
    const chunk = entries.slice(i, i + BATCH_LIMIT);
    const tracks = chunk.map(([, tr]) => tr);
    const chunkKeys = chunk.map(([k]) => k);
    try {
      const hitList = await backend().call<string[] | undefined>("unavailable_tracks", { tracks });
      if (!hitList) continue;
      const hits = new Set(hitList);
      const next = new Set(unavail.keys);
      let changed = false;
      for (const k of chunkKeys) {
        if (hits.has(k)) {
          if (!next.has(k)) { next.add(k); changed = true; }
        } else if (next.delete(k)) {
          changed = true;
        }
      }
      if (changed) unavail.keys = next;
    } catch {
      // Transient failure: allow retry soon instead of pinning the TTL.
      for (const k of chunkKeys) queriedAt.delete(k);
    }
  }
}

import { trackKey, type QueueState, type Track } from "../api/types";

/** Which songs in which order, and which one plays (to match the core's queue to one on screen). */
export function queueSig(q: QueueState): string {
  return `${q.index}|${q.items.map(trackKey).join("\n")}`;
}

/** Moves one song in a queue copy; the playing song keeps playing. */
export function moveIn(q: QueueState, from: number, to: number) {
  if (from === to || from < 0 || from >= q.items.length) return;
  const [it] = q.items.splice(from, 1);
  q.items.splice(Math.max(0, Math.min(to, q.items.length)), 0, it);
  const i = q.index;
  if (i == null) return;
  if (from === i) q.index = to;
  else if (from < i && to >= i) q.index = i - 1;
  else if (from > i && to <= i) q.index = i + 1;
}

export function sameTrackData(a: Track | null | undefined, b: Track | null | undefined): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (
    a.id !== b.id || a.source !== b.source || a.title !== b.title || a.artist !== b.artist
    || a.album !== b.album || a.duration_ms !== b.duration_ms || a.cover_url !== b.cover_url
    || a.isrc !== b.isrc || a.permalink !== b.permalink || Boolean(a.explicit) !== Boolean(b.explicit)
    || a.explicit_rating !== b.explicit_rating
  ) return false;
  const ae = a.external_ids ?? {}, be = b.external_ids ?? {};
  const ak = Object.keys(ae), bk = Object.keys(be);
  return ak.length === bk.length && ak.every((k) => (ae as Record<string, string | undefined>)[k] === (be as Record<string, string | undefined>)[k]);
}

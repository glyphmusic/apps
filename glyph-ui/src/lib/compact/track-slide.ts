import { trackKey, type QueueState, type RepeatMode, type Track } from "../api/types";

export type SlideDir = -1 | 0 | 1;

export interface TrackSlideSnapshot {
  cur: Track;
  curKey: string;
  idx: number | null;
  prevKey: string | null;
  nextKey: string | null;
  len: number;
}

/** Previous track in queue order, wrapping to the last context track on repeat-all. */
export function prevTrack(queue: QueueState, repeat: RepeatMode): Track | null {
  const idx = queue.index;
  if (idx != null && idx > 0) return queue.items[idx - 1] ?? null;
  if (repeat === "all" && queue.items.length - queue.user > 1) {
    return queue.items[queue.items.length - 1] ?? null;
  }
  return null;
}

/** Next track in queue order, wrapping to the first track on repeat-all. */
export function nextTrack(upNext: { track: Track }[], queue: QueueState, repeat: RepeatMode): Track | null {
  return upNext[0]?.track ?? (repeat === "all" && queue.items.length > 1 ? queue.items[0] ?? null : null);
}

export function makeSlideSnapshot(
  cur: Track,
  queue: QueueState,
  prev: Track | null,
  next: Track | null,
): TrackSlideSnapshot {
  const curKey = trackKey(cur);
  const idx = queue.index;
  const aligned = idx != null && queue.items[idx] != null && trackKey(queue.items[idx]) === curKey;
  return {
    cur,
    curKey,
    idx: aligned ? idx : null,
    prevKey: aligned && prev ? trackKey(prev) : null,
    nextKey: aligned && next ? trackKey(next) : null,
    len: queue.items.length,
  };
}

/**
 * Infers the horizontal slide direction when the playing track changes without
 * a manual swipe on the active control:
 *   -1 -> moved forward (new track slides in from the right, strip moves left)
 *    1 -> moved backward (new track slides in from the left, strip moves right)
 *    0 -> unrelated pick or same track (no slide animation)
 */
export function inferTrackSlideDir(
  before: TrackSlideSnapshot,
  after: { curKey: string; idx: number | null; len: number },
  hint: SlideDir = 0,
): SlideDir {
  if (after.curKey === before.curKey) return 0;

  const matchesNext = before.nextKey !== null && after.curKey === before.nextKey;
  const matchesPrev = before.prevKey !== null && after.curKey === before.prevKey;
  if (matchesNext && !matchesPrev) return -1;
  if (matchesPrev && !matchesNext) return 1;

  if (hint !== 0) return hint;

  if (matchesNext && matchesPrev && before.idx != null && after.idx != null && after.idx !== before.idx) {
    if (after.idx === before.idx + 1) return -1;
    if (after.idx === before.idx - 1) return 1;
    if (before.len > 1 && before.idx === before.len - 1 && after.idx === 0) return -1;
    if (after.len > 1 && before.idx === 0 && after.idx === after.len - 1) return 1;
  }

  return 0;
}

export interface CarouselSlide {
  id: string;
  pos: -1 | 0 | 1;
  track: Track;
}

/**
 * Builds keyed slide entries for a 3-slot track carousel (prev, cur, next).
 * Keying by track identity lets Svelte keep the incoming slide's exact DOM
 * node & decoded <img> at center when the swipe finishes and the strip resets
 * to translateX(0), eliminating any 1-frame flash of the previous cover.
 * When repeat-all puts the same track in multiple slots, the off-target slot
 * gets a suffix so keys stay unique while the incoming slot still matches `cur`.
 */
export function carouselSlides(
  prev: Track | null,
  cur: Track,
  next: Track | null,
  offset: number,
): CarouselSlide[] {
  const curKey = trackKey(cur);
  const prevKey = prev ? trackKey(prev) : null;
  const nextKey = next ? trackKey(next) : null;
  const out: CarouselSlide[] = [];

  // Prioritize the incoming side's plain key so it matches `curKey` after handoff.
  const samePrevNext = prevKey !== null && prevKey === nextKey;
  if (prev && prevKey !== null) {
    const collide = prevKey === curKey || (samePrevNext && offset <= 0);
    out.push({ id: collide ? `${prevKey}:prev` : prevKey, pos: -1, track: prev });
  }
  out.push({ id: curKey, pos: 0, track: cur });
  if (next && nextKey !== null) {
    const collide = nextKey === curKey || (samePrevNext && offset > 0);
    out.push({ id: collide ? `${nextKey}:next` : nextKey, pos: 1, track: next });
  }
  return out;
}

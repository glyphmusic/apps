/** Minimum expandable height (px) required before allowing fullscreen expansion. */
export const HERO_MIN_EXPAND = 24;
/** Pull distance (px) needed to latch into the fullscreen artist banner. */
export const HERO_OPEN_THRESHOLD = 70;
/** Upward drag distance (px) needed to dismiss the fullscreen artist banner. */
export const HERO_CLOSE_THRESHOLD = 50;
/** Downward/upward fling speed (px/ms) that assists opening or closing. */
export const HERO_FLING_VELOCITY = 0.45;

export interface HeroBounds {
  baseH: number;
  fullH: number;
  maxDelta: number;
}

/**
 * Computes resting and fullscreen heights for the mobile artist hero banner.
 * `baseH` stays fixed in document flow; expansion is rendered via GPU transforms
 * over `0..maxDelta`.
 */
export function heroExpandBounds(baseH: number, mainH: number, bottomH: number): HeroBounds {
  const safeBase = Math.max(0, baseH);
  const fullH = Math.max(safeBase, mainH - bottomH - 4);
  return {
    baseH: safeBase,
    fullH,
    maxDelta: Math.max(0, fullH - safeBase),
  };
}

/**
 * Maps a vertical finger displacement `dy` (px, positive = down) to the visual
 * banner expansion offset `delta` in `[0, maxDelta]`.
 */
export function heroPullDelta(dy: number, full: boolean, maxDelta: number): number {
  if (maxDelta <= 0) return 0;
  if (full) {
    return Math.max(0, Math.min(maxDelta, maxDelta + Math.min(0, dy)));
  }
  if (dy <= 0) return 0;
  // Rubber band: follows the finger less the further it goes, capped at fullH.
  return Math.min(maxDelta, 260 * (1 - Math.exp(-dy / 380)));
}

/**
 * Decides whether releasing at `delta` (with vertical velocity `vy` in px/ms,
 * positive = downward) should settle in the fullscreen banner state.
 */
export function heroShouldFull(delta: number, full: boolean, maxDelta: number, vy = 0): boolean {
  if (maxDelta < HERO_MIN_EXPAND) return false;
  if (full) {
    const shrunk = maxDelta - delta;
    if (shrunk > HERO_CLOSE_THRESHOLD || (vy < -HERO_FLING_VELOCITY && shrunk > 24)) {
      return false;
    }
    return true;
  }
  return delta > HERO_OPEN_THRESHOLD || (vy > HERO_FLING_VELOCITY && delta > 32);
}

/**
 * Computes the uniform scale factor applied to the resting-height photo frame
 * (anchored at `transform-origin: 50% 100%`) so its top edge stays pinned to
 * `y = 0` for every expansion offset `delta`.
 */
export function heroPhotoScale(baseH: number, delta: number): number {
  if (baseH <= 0 || delta <= 0) return 1;
  return (baseH + delta) / baseH;
}

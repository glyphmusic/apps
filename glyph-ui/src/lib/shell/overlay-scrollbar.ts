// Pure sizing and timing helpers for OverlayScrollbar.

/** How long the compact (mobile) thumb stays thickened after releasing a drag. */
export const COMPACT_RELEASE_HOLD_MS = 1000;

/** How long the scrollbar stays in its active scrolling state after scroll events stop. */
export const SCROLL_IDLE_MS = 1000;

const DESKTOP_MIN_THUMB_H = 32;
const COMPACT_MIN_THUMB_H = 36;
const COMPACT_MAX_THUMB_H = 84;
const COMPACT_MAX_TRACK_RATIO = 0.22;

/**
 * Computes the visual thumb height in pixels, or `0` when the container cannot scroll.
 * On mobile (`compact`), caps the thumb to a small grabbable pill so short playlists
 * never render a tall bar spanning most of the screen.
 */
export function computeThumbHeight(
  clientHeight: number,
  scrollHeight: number,
  trackHeight: number,
  compact: boolean,
  minScroll = 0,
): number {
  const floor = Math.max(0, minScroll);
  const effectiveRange = Math.max(0, scrollHeight - clientHeight - floor);
  if (clientHeight <= 0 || trackHeight <= 0 || effectiveRange <= 2) return 0;

  const effectiveScrollH = Math.max(clientHeight, scrollHeight - floor);
  const rawH = Math.round((clientHeight / effectiveScrollH) * trackHeight);
  if (compact) {
    const cap = Math.max(
      COMPACT_MIN_THUMB_H,
      Math.min(COMPACT_MAX_THUMB_H, Math.round(trackHeight * COMPACT_MAX_TRACK_RATIO)),
    );
    const maxH = Math.min(trackHeight, cap);
    const minH = Math.min(maxH, COMPACT_MIN_THUMB_H);
    return Math.max(minH, Math.min(maxH, rawH));
  }

  const minH = Math.min(trackHeight, DESKTOP_MIN_THUMB_H);
  return Math.max(minH, Math.min(trackHeight, rawH));
}

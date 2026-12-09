// Central registry for contextual first-time CoachMark guides so users can
// replay all guided tooltips anytime from Settings > About (desktop & mobile).
const GUIDE_KEYS = [
  "glyph.guide.home_v1",
  "glyph.np_guide_v1",
  "glyph.guide.mobile_v1",
  "glyph.guide.mobile_np_v1",
  "glyph.guide.playlist_v1",
] as const;

export const guideState = $state({ epoch: 0 });

export function replayAllGuides() {
  try {
    for (const k of GUIDE_KEYS) localStorage.removeItem(k);
  } catch {}
  guideState.epoch += 1;
}

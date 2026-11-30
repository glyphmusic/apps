import { describe, expect, it } from "vitest";
import {
  HERO_CLOSE_THRESHOLD,
  HERO_MIN_EXPAND,
  HERO_OPEN_THRESHOLD,
  heroExpandBounds,
  heroPhotoScale,
  heroPullDelta,
  heroShouldFull,
} from "../pages/artist-hero";

describe("artist hero pull-to-fullscreen geometry", () => {
  it("computes expand bounds cleanly from resting height, viewport height, and bottom bar", () => {
    const b = heroExpandBounds(340, 880, 116);
    expect(b.baseH).toBe(340);
    expect(b.fullH).toBe(760);
    expect(b.maxDelta).toBe(420);

    // Short landscape viewport never produces negative maxDelta.
    const tight = heroExpandBounds(300, 280, 0);
    expect(tight.fullH).toBe(300);
    expect(tight.maxDelta).toBe(0);
  });

  it("applies rubber-band pull capped at maxDelta when collapsed", () => {
    expect(heroPullDelta(0, false, 420)).toBe(0);
    expect(heroPullDelta(-40, false, 420)).toBe(0);

    const mid = heroPullDelta(160, false, 420);
    expect(mid).toBeGreaterThan(HERO_OPEN_THRESHOLD);
    expect(mid).toBeLessThan(160);

    // On short screens, pull never overshoots past fullH.
    expect(heroPullDelta(2000, false, 120)).toBe(120);
  });

  it("tracks upward shrink from maxDelta when fullscreen", () => {
    expect(heroPullDelta(0, true, 420)).toBe(420);
    expect(heroPullDelta(80, true, 420)).toBe(420);
    expect(heroPullDelta(-60, true, 420)).toBe(360);
    expect(heroPullDelta(-900, true, 420)).toBe(0);
  });

  it("decides fullscreen latch on distance and velocity", () => {
    const maxDelta = 420;
    expect(heroShouldFull(HERO_OPEN_THRESHOLD - 1, false, maxDelta, 0)).toBe(false);
    expect(heroShouldFull(HERO_OPEN_THRESHOLD + 1, false, maxDelta, 0)).toBe(true);
    // Quick downward flick opens even below static distance threshold.
    expect(heroShouldFull(40, false, maxDelta, 0.7)).toBe(true);
    expect(heroShouldFull(20, false, maxDelta, 0.7)).toBe(false);

    expect(heroShouldFull(maxDelta - (HERO_CLOSE_THRESHOLD - 1), true, maxDelta, 0)).toBe(true);
    expect(heroShouldFull(maxDelta - (HERO_CLOSE_THRESHOLD + 1), true, maxDelta, 0)).toBe(false);
    // Quick upward flick closes cleanly.
    expect(heroShouldFull(maxDelta - 30, true, maxDelta, -0.7)).toBe(false);

    // Refuses fullscreen when there is almost no room to expand.
    expect(heroShouldFull(HERO_MIN_EXPAND - 1, false, HERO_MIN_EXPAND - 1, 1)).toBe(false);
  });

  it("keeps the photo top pinned at y=0 via bottom-anchored scale for all deltas", () => {
    const baseH = 340;
    for (const delta of [0, 50, 180, 420]) {
      const scale = heroPhotoScale(baseH, delta);
      const bottomY = baseH + delta;
      const topY = bottomY - baseH * scale;
      expect(topY).toBeCloseTo(0, 6);
    }
    expect(heroPhotoScale(0, 100)).toBe(1);
    expect(heroPhotoScale(340, -10)).toBe(1);
  });
});

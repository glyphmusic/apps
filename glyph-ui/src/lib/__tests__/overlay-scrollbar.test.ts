import { describe, expect, it } from "vitest";
import { computeThumbHeight } from "../shell/overlay-scrollbar";

describe("OverlayScrollbar sizing", () => {
  it("returns 0 when the container is not scrollable", () => {
    expect(computeThumbHeight(800, 800, 600, true)).toBe(0);
    expect(computeThumbHeight(800, 801, 600, false)).toBe(0);
    expect(computeThumbHeight(0, 2000, 600, true)).toBe(0);
    expect(computeThumbHeight(800, 2000, 0, true)).toBe(0);
    // Short mobile list that only overflows by the hidden pull-to-reveal bar (60px + 1px)
    expect(computeThumbHeight(844, 905, 620, true, 60)).toBe(0);
  });

  it("clamps compact mobile thumb heights and keeps proportional thumb height on desktop", () => {
    // 15-song playlist (~1350px) inside an 844px phone viewport with a 620px track
    expect(computeThumbHeight(844, 1350, 620, true)).toBe(84);
    // Very long playlist shrinks proportionally down to the 36px touch minimum
    expect(computeThumbHeight(844, 30000, 620, true)).toBe(36);
    // Medium-long playlist stays proportional between 36px and 84px
    const midList = computeThumbHeight(844, 9000, 620, true);
    expect(midList).toBeGreaterThan(36);
    expect(midList).toBeLessThan(84);

    // Scales compact cap down on short landscape tracks and never exceeds trackHeight
    expect(computeThumbHeight(360, 1200, 220, true)).toBe(48);
    expect(computeThumbHeight(360, 1200, 24, true)).toBe(24);

    // Desktop keeps full proportional thumb height
    expect(computeThumbHeight(800, 1600, 600, false)).toBe(300);
    expect(computeThumbHeight(800, 40000, 600, false)).toBe(32);
  });
});

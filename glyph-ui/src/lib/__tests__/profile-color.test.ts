import { describe, expect, it } from "vitest";
import { colorNum, paletteAccentHex } from "../pages/profile/links";

describe("paletteAccentHex", () => {
  it("picks the most vibrant colour from a palette as #rrggbb", () => {
    const hex = paletteAccentHex([
      [0.2, 0.2, 0.2],
      [0.75, 0.2, 0.9],
      [0.9, 0.85, 0.92],
    ]);
    expect(hex).toMatch(/^#[0-9a-f]{6}$/);
    expect(colorNum(hex)).not.toBeNull();
    // Purple (high R and B, low G) should win over grey and near-white.
    const n = colorNum(hex)!;
    const r = (n >> 16) & 255, g = (n >> 8) & 255, b = n & 255;
    expect(b).toBeGreaterThan(g);
    expect(r).toBeGreaterThan(g);
  });

  it("lifts very dark colours so they stay legible on dark surfaces", () => {
    const hex = paletteAccentHex([
      [0.05, 0.05, 0.1],
      [0.1, 0.2, 0.35],
      [0.12, 0.15, 0.2],
    ]);
    const n = colorNum(hex)!;
    const mx = Math.max((n >> 16) & 255, (n >> 8) & 255, n & 255);
    expect(mx).toBeGreaterThanOrEqual(180);
  });
});

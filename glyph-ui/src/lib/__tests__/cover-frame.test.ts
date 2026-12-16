import { describe, expect, it } from "vitest";
import { coverZoom } from "../cover-frame";

function sample(pixel: (x: number, y: number) => number) {
  const data = new Uint8ClampedArray(64 * 64 * 4);
  for (let y = 0; y < 64; y++) for (let x = 0; x < 64; x++) {
    data.set([20, pixel(x, y), 60, 255], (y * 64 + x) * 4);
  }
  return data;
}

describe("full-bleed cover framing", () => {
  it("removes a uniform frame even with compression noise", () => {
    const zoom = coverZoom(sample((x, y) => Math.min(x, y, 63 - x, 63 - y) < 5
      ? 105 + (x * y) % 8 : 20 + x % 40));
    expect(zoom).toBeGreaterThan(1.19);
    expect(zoom).toBeLessThan(1.23);
  });

  it("preserves flat backgrounds, letterboxing and off-center artwork", () => {
    expect(coverZoom(sample(() => 80))).toBe(1);
    expect(coverZoom(sample((_, y) => y < 5 || y > 58 ? 0 : 150))).toBe(1);
    expect(coverZoom(sample((x, y) => x < 3 || y < 5 || x > 58 || y > 58 ? 90 : 230))).toBe(1);
    expect(coverZoom(sample((x, y) => Math.hypot(x - 32, y - 32) < 27 ? 200 : 20))).toBe(1);
  });
});

import { describe, expect, it } from "vitest";
import { asciiGridSize, rasterizeAsciiPixels } from "../ascii-cover";

describe("ascii-cover", () => {
  it("computes bounded grid dimensions matching cover_raster", () => {
    expect(asciiGridSize(16)).toEqual({ cols: 10, rows: 7 });
    expect(asciiGridSize(40)).toEqual({ cols: 20, rows: 15 });
    expect(asciiGridSize(48)).toEqual({ cols: 24, rows: 18 });
    expect(asciiGridSize(168)).toEqual({ cols: 48, rows: 36 });
    expect(asciiGridSize(400)).toEqual({ cols: 48, rows: 36 });
  });

  it("rasterizes dark cells as black and bright colored cells as colored glyphs", () => {
    // 2x1 cells: left = pure black, right = pure bright red.
    const src = new Uint8ClampedArray([
      0, 0, 0, 255,
      255, 0, 0, 255,
    ]);
    const out = rasterizeAsciiPixels(src, 2, 1);
    expect(out.width).toBe(12);
    expect(out.height).toBe(8);
    expect(out.data.length).toBe(12 * 8 * 4);

    // Every pixel is opaque.
    for (let i = 3; i < out.data.length; i += 4) {
      expect(out.data[i]).toBe(255);
    }

    // Left cell (cols 0..5) is completely black (glyph index 0 = space).
    let leftLit = 0;
    for (let y = 0; y < 8; y++) {
      for (let x = 0; x < 6; x++) {
        const o = (y * 12 + x) * 4;
        if (out.data[o] || out.data[o + 1] || out.data[o + 2]) leftLit++;
      }
    }
    expect(leftLit).toBe(0);

    // Right cell (cols 6..11) has red glyph pixels and zero green/blue.
    let rightLit = 0;
    for (let y = 0; y < 8; y++) {
      for (let x = 6; x < 12; x++) {
        const o = (y * 12 + x) * 4;
        if (out.data[o] > 0) {
          rightLit++;
          expect(out.data[o]).toBe(255);
          expect(out.data[o + 1]).toBe(0);
          expect(out.data[o + 2]).toBe(0);
        }
      }
    }
    expect(rightLit).toBeGreaterThan(10);
  });

  it("lifts dark colored pixels so their hue stays visible", () => {
    // Left = pure black (luma 0), right = dark blue (0, 0, 80).
    const src = new Uint8ClampedArray([
      0, 0, 0, 255,
      0, 0, 80, 255,
    ]);
    const out = rasterizeAsciiPixels(src, 2, 1);
    let maxBlue = 0;
    for (let y = 0; y < 8; y++) {
      for (let x = 6; x < 12; x++) {
        const o = (y * 12 + x) * 4;
        if (out.data[o + 2] > maxBlue) maxBlue = out.data[o + 2];
      }
    }
    // Lifted well above the raw 80 channel value.
    expect(maxBlue).toBeGreaterThan(130);
  });
});

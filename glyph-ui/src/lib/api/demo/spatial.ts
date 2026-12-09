// Demo handler for spatial audio facts (`npm run dev`). Made up: about every
// fourth song "has" a 5.1 version, so the orbit icon can be looked at.
//
//   spatial_check { tracks } -> { "<source>:<id>": { channels, alternative } }
import type { DemoHandler } from "../demo";
import type { Track } from "../types";

const hash = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);

export const handlers: Record<string, DemoHandler> = {
  spatial_check: (_ctx, a) => {
    const out: Record<string, { channels: number; alternative: boolean }> = {};
    for (const t of (a.tracks ?? []) as Track[]) {
      const h = hash(`${t.source}:${t.id}`);
      out[`${t.source}:${t.id}`] = h % 4 === 0 ? { channels: 6, alternative: h % 8 === 0 } : { channels: 2, alternative: false };
    }
    return out;
  },
};

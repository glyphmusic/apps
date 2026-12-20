import { describe, expect, it } from "vitest";
import { isRtlLyrics } from "../pages/nowplaying/lyric-timing";

const lines = (...text: string[]) => text.map((value) => ({ time_ms: null, text: value }));

describe("lyric direction", () => {
  it("uses RTL only for lyrics written entirely in an RTL script", () => {
    expect(isRtlLyrics(lines("مرحبا بالعالم", "أغنية عربية"))).toBe(true);
    expect(isRtlLyrics(lines("Hello world", "Sing this song"))).toBe(false);
    expect(isRtlLyrics(lines("Hello مرحبا", "English العربية"))).toBe(false);
  });
});

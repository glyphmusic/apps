import { describe, expect, it } from "vitest";
import { parseSectionSubtitle } from "../pages/section-subtitle";
import type { Track } from "../api/types";

const track = (artist: string, title = "Song"): Track => ({
  id: `${artist}:${title}`,
  source: "deezer",
  title,
  artist,
});

describe("parseSectionSubtitle", () => {
  it("separates lead genre text, preserves comma-containing artist names, and strips duplicate title prefix", () => {
    expect(parseSectionSubtitle("Rock · Wallows, The Neighbourhood, MIKA", "Daily Mix 1", [
      track("Wallows"),
      track("The Neighbourhood"),
      track("MIKA"),
    ])).toEqual([
      { kind: "text", value: "Rock" },
      { kind: "artists", names: ["Wallows", "The Neighbourhood", "MIKA"] },
    ]);

    expect(parseSectionSubtitle("Hip-Hop · Tyler, The Creator, Wallows, MIKA", "Daily Mix 2", [
      track("Tyler, The Creator"),
      track("Wallows"),
      track("MIKA"),
    ])).toEqual([
      { kind: "text", value: "Hip-Hop" },
      { kind: "artists", names: ["Tyler, The Creator", "Wallows", "MIKA"] },
    ]);

    expect(parseSectionSubtitle("Chill · Wallows, MIKA", "Chill Mix", [track("Wallows"), track("MIKA")])).toEqual([
      { kind: "artists", names: ["Wallows", "MIKA"] },
    ]);
  });

  it("returns plain text when unmatched and empty array for empty subtitle", () => {
    expect(parseSectionSubtitle("Fresh picks for tonight", "Discovery Mix", [track("Wallows")])).toEqual([
      { kind: "text", value: "Fresh picks for tonight" },
    ]);
    expect(parseSectionSubtitle("", "Daily Mix 1", [track("Wallows")])).toEqual([]);
  });
});

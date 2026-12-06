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
  it("separates lead genre text from artist names", () => {
    const tracks = [
      track("Wallows"),
      track("The Neighbourhood"),
      track("MIKA"),
    ];
    expect(parseSectionSubtitle("Rock · Wallows, The Neighbourhood, MIKA", "Daily Mix 1", tracks)).toEqual([
      { kind: "text", value: "Rock" },
      { kind: "artists", names: ["Wallows", "The Neighbourhood", "MIKA"] },
    ]);
  });

  it("keeps artist names containing commas intact", () => {
    const tracks = [
      track("Tyler, The Creator"),
      track("Wallows"),
      track("MIKA"),
    ];
    expect(parseSectionSubtitle("Hip-Hop · Tyler, The Creator, Wallows, MIKA", "Daily Mix 2", tracks)).toEqual([
      { kind: "text", value: "Hip-Hop" },
      { kind: "artists", names: ["Tyler, The Creator", "Wallows", "MIKA"] },
    ]);
  });

  it("strips a leading part already contained in the section title", () => {
    const tracks = [track("Wallows"), track("MIKA")];
    expect(parseSectionSubtitle("Chill · Wallows, MIKA", "Chill Mix", tracks)).toEqual([
      { kind: "artists", names: ["Wallows", "MIKA"] },
    ]);
  });

  it("returns plain text when subtitle does not match any track artists", () => {
    const tracks = [track("Wallows")];
    expect(parseSectionSubtitle("Fresh picks for tonight", "Discovery Mix", tracks)).toEqual([
      { kind: "text", value: "Fresh picks for tonight" },
    ]);
  });

  it("handles empty subtitle", () => {
    expect(parseSectionSubtitle("", "Daily Mix 1", [track("Wallows")])).toEqual([]);
  });
});

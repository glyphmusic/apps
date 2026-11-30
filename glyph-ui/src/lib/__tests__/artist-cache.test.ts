import { describe, expect, it } from "vitest";
import {
  isArtistInfoLoading,
  mergeArtistPage,
  pickArtistBanner,
  trackPeople,
  upcomingQueueTracks,
} from "../state/artist-cache";
import { pruneTrackedKeys } from "../state/cache";
import type { ArtistPage, QueueState, Track } from "../api/types";

const track = (artist: string, title = "Song"): Track => ({
  id: "1",
  source: "deezer",
  title,
  artist,
});

describe("artist-cache", () => {
  it("extracts main artist, co-artists, and title features without duplicates", () => {
    const people = trackPeople(track("Daft Punk, Pharrell Williams", "Get Lucky (feat. Nile Rodgers & Daft Punk)"));
    expect(people).toEqual([
      { name: "Daft Punk", main: true },
      { name: "Pharrell Williams", main: false },
      { name: "Nile Rodgers", main: false },
    ]);
  });

  it("keeps banner, photo, and fans when an intermediate info_loading event arrives", () => {
    const prev: ArtistPage = {
      name: "Tame Impala",
      tracks: [track("Tame Impala", "Let It Happen")],
      loading: false,
      info_loading: false,
      info: {
        name: "Tame Impala",
        bio: "Australian psychedelic music project.",
        photo: "asset://photo.webp",
        banner: "asset://banner.webp",
        fans: 4_620_000,
        verified: true,
        tags: ["psychedelic"],
        links: [{ label: "Wikipedia", url: "https://en.wikipedia.org/wiki/Tame_Impala" }],
      },
      similar: ["Pond"],
      releases: [],
    };
    const partial: ArtistPage = {
      name: "Tame Impala",
      tracks: [],
      loading: true,
      info_loading: true,
      info: {
        name: "Tame Impala",
        bio: null,
        photo: null,
        banner: null,
        fans: 4_620_000,
        verified: true,
        links: [],
      },
      similar: [],
      releases: [],
    };

    const merged = mergeArtistPage(prev, partial);
    expect(merged.info?.photo).toBe("asset://photo.webp");
    expect(merged.info?.banner).toBe("asset://banner.webp");
    expect(merged.info?.fans).toBe(4_620_000);
    expect(merged.info?.bio).toBe("Australian psychedelic music project.");
    expect(merged.tracks).toHaveLength(1);
    expect(merged.info_loading).toBe(true);
  });

  it("drops broken URLs listed in failedUrls instead of reviving them", () => {
    const prev: ArtistPage = {
      name: "Daft Punk",
      tracks: [],
      loading: false,
      info_loading: false,
      info: { name: "Daft Punk", photo: "asset://broken.webp", banner: "asset://banner.webp" },
      similar: [],
      releases: [],
    };
    const merged = mergeArtistPage(prev, prev, new Set(["asset://broken.webp"]));
    expect(merged.info?.photo).toBeNull();
    expect(merged.info?.banner).toBe("asset://banner.webp");
  });

  it("reports info as still loading when info_loading is true even if stats arrived", () => {
    const partial: ArtistPage = {
      name: "Muse",
      tracks: [],
      loading: true,
      info_loading: true,
      info: { name: "Muse", photo: null, fans: 1_000_000, verified: true },
      similar: [],
      releases: [],
    };
    expect(isArtistInfoLoading(partial, false, true)).toBe(true);
    expect(isArtistInfoLoading({ ...partial, loading: false, info_loading: false }, false, true)).toBe(false);
    expect(isArtistInfoLoading(undefined, true, false)).toBe(true);
    expect(isArtistInfoLoading(undefined, false, true)).toBe(false);
  });

  it("does not flash song cover fallback while info_loading is true and falls back on banner error", () => {
    const info = { name: "Muse", banner: "asset://banner.webp", photo: "asset://photo.webp" };
    // While still loading with no banner/photo yet, never flash the song cover
    expect(pickArtistBanner({ name: "Muse", photo: null, banner: null }, true, "asset://cover.webp", new Set())).toBeNull();
    // Once finished loading with no artist media, allow song cover fallback
    expect(pickArtistBanner({ name: "Muse", photo: null, banner: null }, false, "asset://cover.webp", new Set())).toBe("asset://cover.webp");
    // Banner preferred over photo; if banner fails, fall back to photo, then cover
    expect(pickArtistBanner(info, false, "asset://cover.webp", new Set())).toBe("asset://banner.webp");
    expect(pickArtistBanner(info, false, "asset://cover.webp", new Set(["asset://banner.webp"]))).toBe("asset://photo.webp");
    expect(pickArtistBanner(info, false, "asset://cover.webp", new Set(["asset://banner.webp", "asset://photo.webp"]))).toBe("asset://cover.webp");
  });

  it("prunes companion settled flags and keeps protected playing artists", () => {
    const asked = new Map<string, number>([
      ["playing", 1],
      ["old1", 2],
      ["old2", 3],
      ["recent", 4],
    ]);
    const photos: Record<string, string | null> = {
      playing: "p0",
      old1: "p1",
      old2: "p2",
      recent: "p3",
    };
    const settled: Record<string, boolean> = {
      playing: true,
      old1: true,
      old2: true,
      recent: true,
    };

    pruneTrackedKeys(asked, photos, 2, [settled], new Set(["playing"]));

    expect(photos.playing).toBe("p0");
    expect(settled.playing).toBe(true);
    expect(photos.old1).toBeUndefined();
    expect(settled.old1).toBeUndefined();
    expect(photos.old2).toBeUndefined();
    expect(settled.old2).toBeUndefined();
    expect(photos.recent).toBe("p3");
    expect(settled.recent).toBe(true);
  });

  it("picks the next 3 tracks in the queue and wraps when repeat is all", () => {
    const items = [
      track("Artist 0", "S0"),
      track("Artist 1", "S1"),
      track("Artist 2", "S2"),
      track("Artist 3", "S3"),
      track("Artist 4", "S4"),
    ];
    const qMid: QueueState = { items, index: 1, user: 0, context: null };
    expect(upcomingQueueTracks(qMid, "off", 3).map((t) => t.artist)).toEqual([
      "Artist 2",
      "Artist 3",
      "Artist 4",
    ]);

    const qNearEnd: QueueState = { items, index: 3, user: 0, context: null };
    expect(upcomingQueueTracks(qNearEnd, "off", 3).map((t) => t.artist)).toEqual(["Artist 4"]);
    expect(upcomingQueueTracks(qNearEnd, "all", 3).map((t) => t.artist)).toEqual([
      "Artist 4",
      "Artist 0",
      "Artist 1",
    ]);

    expect(upcomingQueueTracks({ items: [], index: null }, "all", 3)).toEqual([]);
  });
});

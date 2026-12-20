import { describe, expect, it, vi } from "vitest";
import {
  isArtistInfoLoading,
  mergeArtistPage,
  pickArtistBanner,
  trackPeople,
  upcomingQueueTracks,
} from "../state/artist-cache";
import * as bridge from "../api/backend";
import { artistLine, rememberArtists, watchArtists } from "../state/track-artists.svelte";
import { pruneTrackedKeys } from "../state/cache";
import type { ArtistPage, QueueState, Track } from "../api/types";

const track = (artist: string, title = "Song"): Track => ({
  id: "1",
  source: "deezer",
  title,
  artist,
});

describe("artist-cache", () => {
  it("shares one artist lookup across visible rows and ignores rows scrolled away", async () => {
    vi.useFakeTimers();
    const call = vi.fn().mockResolvedValue({ 42: "AGONY, hornja, 4GET, Ily" });
    const api = vi.spyOn(bridge, "backend").mockReturnValue({ kind: "web", call } as unknown as bridge.Backend);
    const song = { ...track("AGONY", "Kisses"), id: "42" };
    const row = watchArtists({} as HTMLElement, song);
    const player = watchArtists({} as HTMLElement, song);
    try {
      row.update({ ...song, id: "43" });
      row.destroy();
      await vi.advanceTimersByTimeAsync(200);
      expect(call).toHaveBeenCalledExactlyOnceWith("track_artists", { ids: [42] });
      expect(artistLine(song)).toBe("AGONY, hornja, 4GET, Ily");
      expect(artistLine({ ...song, artist: "Other" })).toBe("Other");
    } finally {
      player.destroy();
      api.mockRestore();
      vi.useRealTimers();
    }
  });

  it("extracts track people without duplicates and picks upcoming queue tracks", () => {
    const sparse = track("AGONY", "Kisses (feat. Ily)");
    rememberArtists([{ ...sparse, artist: "AGONY, hornja, 4GET, Ily" }]);
    expect(artistLine(sparse)).toBe("AGONY, hornja, 4GET, Ily");
    expect(artistLine({ ...sparse, id: "2" })).toBe("AGONY, Ily");
    expect(sparse.artist).toBe("AGONY");
    const people = trackPeople(track("Daft Punk, Pharrell Williams", "Get Lucky (feat. Nile Rodgers & Daft Punk)"));
    expect(people).toEqual([
      { name: "Daft Punk", main: true },
      { name: "Pharrell Williams", main: false },
      { name: "Nile Rodgers", main: false },
    ]);

    const items = [0, 1, 2, 3, 4].map((i) => track(`Artist ${i}`, `S${i}`));
    expect(upcomingQueueTracks({ items, index: 1 }, "off", 3).map((t) => t.artist)).toEqual([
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

  it("merges partial info_loading pages while preserving media and dropping failedUrls", () => {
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

    const dropped = mergeArtistPage(prev, prev, new Set(["asset://photo.webp"]));
    expect(dropped.info?.photo).toBeNull();
    expect(dropped.info?.banner).toBe("asset://banner.webp");
  });

  it("tracks info_loading state and avoids flashing song cover fallback prematurely", () => {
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

    const info = { name: "Muse", banner: "asset://banner.webp", photo: "asset://photo.webp" };
    const preview = { ...info, banner: null, banner_medium: "medium.jpg", banner_low: "low.jpg" };
    expect(pickArtistBanner(preview, true, null, new Set())).toBe("medium.jpg");
    expect(pickArtistBanner(preview, true, null, new Set(["medium.jpg"]))).toBe("low.jpg");
    expect(pickArtistBanner({ name: "Muse", photo: null, banner: null }, true, "asset://cover.webp", new Set())).toBeNull();
    expect(pickArtistBanner({ name: "Muse", photo: null, banner: null }, false, "asset://cover.webp", new Set())).toBe("asset://cover.webp");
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
});

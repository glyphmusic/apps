import { expect, it, vi } from "vitest";
import { WebDiscovery } from "../api/web-discovery";
import { server } from "../api/web-server";
import type { ArtistPage, Track } from "../api/types";

vi.mock("../api/web-store", () => ({ installId: () => "metadata-test", load: () => null, save: vi.fn() }));

it("shares an opening with a preload and shows artwork and songs before slow fallbacks finish", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("window", globalThis);
  const song: Track = { id: "1", source: "deezer", title: "Time", artist: "Example" };
  const events: ArtistPage[] = [];
  const discovery = new WebDiscovery({
    config: () => ({ providers: { enabled: ["deezer"] }, storage: {} }),
    emit: (_: string, page: ArtistPage) => events.push(page),
  } as unknown as ConstructorParameters<typeof WebDiscovery>[0]);
  const profile = vi.spyOn(server, "artist").mockResolvedValue({ name: "Example", banner: "banner.jpg" });
  vi.spyOn(server, "search").mockImplementation(async (_, page, emit) => {
    if (page === 0) emit({ event: "results", provider: "deezer", tracks: [song] });
    await new Promise(resolve => setTimeout(resolve, 100));
  });
  vi.spyOn(server, "similar").mockImplementation(async () => {
    await new Promise(resolve => setTimeout(resolve, 500));
    return [{ ...song, artist: "Related" }];
  });
  try {
    const opening = Promise.all([discovery.artistPage("Example"), discovery.artistPage("EXAMPLE")]);
    await vi.advanceTimersByTimeAsync(0);
    expect(profile).toHaveBeenCalledTimes(1);
    expect(events[0]).toMatchObject({ loading: true, tracks: [], info: { banner: "banner.jpg" } });
    expect(events[1]).toMatchObject({ loading: true, tracks: [song] });
    await vi.advanceTimersByTimeAsync(200);
    expect((await opening)[0]).toMatchObject({ loading: false, tracks: [song], similar: [] });
    await vi.advanceTimersByTimeAsync(500);
    expect(events.at(-1)?.similar).toEqual(["Related"]);
    await discovery.artistPage("Example");
    expect(profile).toHaveBeenCalledTimes(1);
    profile.mockResolvedValue({ name: "Example", top: [song], bio: "An indie band." });
    await vi.advanceTimersByTimeAsync(5 * 60_000);
    const refreshed = await discovery.artistPage("Example");
    expect(refreshed.info?.bio).toBe("An indie band.");
    expect(profile).toHaveBeenCalledTimes(2);
  } finally {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  }
});

it("shares portrait and badge batches, matches by name and honors the longer server pause", async () => {
  vi.useFakeTimers();
  const batches: string[][] = [];
  const fetch = vi.fn(async (_url: string, init: RequestInit) => {
    const { names } = JSON.parse(String(init.body)) as { names: string[] };
    batches.push(names);
    if (names.includes("Busy")) {
      return Response.json({ code: "rate_limited", retry_after_s: 2 }, { status: 429, headers: { "Retry-After": "30" } });
    }
    return Response.json({ items: names.slice().reverse().map(name => ({ name, verified: true })) });
  });
  vi.stubGlobal("fetch", fetch);
  try {
    const names = Array.from({ length: 12 }, (_, i) => "Artist " + i);
    const photos = names.map(name => server.artistsMeta([name]));
    const badges = server.artistsMeta([...names, " ARTIST 0 "]);
    await vi.advanceTimersByTimeAsync(50);
    expect(batches.map(batch => batch.length)).toEqual([10, 2]);
    expect((await badges).items.map(item => item.name)).toEqual(names);
    expect((await Promise.all(photos)).map(r => r.items[0].name)).toEqual(names);

    const busy = expect(server.artistsMeta(["Busy", ...names])).rejects.toMatchObject({ status: 429, retryAfter: 30 });
    await vi.advanceTimersByTimeAsync(3000);
    await busy;
    await expect(server.artistsMeta(["Waiting"])).rejects.toMatchObject({ status: 429 });
    expect(fetch).toHaveBeenCalledTimes(3);
    await vi.advanceTimersByTimeAsync(30_000);
    const resumed = server.artistsMeta(["Available"]);
    await vi.advanceTimersByTimeAsync(50);
    expect((await resumed).items[0].name).toBe("Available");
  } finally {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  }
});

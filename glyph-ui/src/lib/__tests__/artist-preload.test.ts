import { expect, it, vi } from "vitest";
import { ArtistState } from "../state/artists.svelte";
import type { Track } from "../api/types";

const call = vi.hoisted(() => vi.fn());
vi.mock("../api/backend", () => ({ backend: () => ({ call }) }));
vi.mock("../window", () => ({ inSideWindow: () => false }));
vi.mock("../state/cache", () => ({
  loadArtistPhotos: () => ({}), loadArtistVerified: () => ({}), syncTrackRatings: vi.fn(),
}));

it("drops skipped credits and deduplicates guests with upcoming artists even on the last song", async () => {
  vi.useFakeTimers();
  const song = (artist: string): Track => ({ source: "deezer", id: "1", title: "Song", artist });
  const host = {
    backendState: { kind: "ready" }, config: { storage: { data_saver: false } },
    player: { current: song("Lead, Skipped") }, queue: { items: [] as Track[], index: 0 },
  };
  const state = new ArtistState(host as unknown as ConstructorParameters<typeof ArtistState>[0], () => {});
  const preload = vi.spyOn(state, "preloadArtist").mockResolvedValue(null);
  try {
    state.scheduleUpcomingArtistPreload();
    host.player.current = song("Lead, Guest");
    state.scheduleUpcomingArtistPreload();
    await vi.advanceTimersByTimeAsync(600);
    expect(preload).toHaveBeenCalledExactlyOnceWith("Guest");
    preload.mockClear();
    host.queue.items = [host.player.current, song("GUEST"), song("Next")];
    state.scheduleUpcomingArtistPreload();
    await vi.advanceTimersByTimeAsync(600);
    expect(preload.mock.calls).toEqual([["Guest"], ["Next"]]);
    preload.mockClear();
    state.scheduleUpcomingArtistPreload();
    host.config.storage.data_saver = true;
    await vi.advanceTimersByTimeAsync(600);
    expect(preload).not.toHaveBeenCalled();
  } finally {
    vi.useRealTimers();
  }
});

it("shares an artist preload and retries a stats-only response after the cooldown", async () => {
  const state = new ArtistState({
    backendState: { kind: "ready" }, config: { storage: {} }, player: {}, queue: { items: [] },
  } as unknown as ConstructorParameters<typeof ArtistState>[0], () => {});
  const images: HTMLImageElement[] = [];
  vi.stubGlobal("Image", class {
    constructor() { images.push(this as unknown as HTMLImageElement); }
  });
  const page = { name: "Ceci", tracks: [], releases: [], similar: [], loading: false, info: { fans: 2600 } };
  call.mockResolvedValueOnce(page).mockResolvedValueOnce({ ...page, info: { banner_low: "small.jpg", banner_medium: "banner.jpg", banner: "full.jpg" } });
  vi.useFakeTimers();
  try {
    await Promise.all([state.preloadArtist("Ceci"), state.preloadArtist("Ceci")]);
    await state.preloadArtist("Ceci");
    expect(call).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(30_000);
    state.holdArtist("ceci");
    const pending = state.preloadArtist("Ceci");
    state.releaseArtist("ceci");
    await pending;
    expect(state.artists.ceci.info).toMatchObject({ fans: 2600, banner_medium: "banner.jpg" });
    expect(images[0].src).toBe("banner.jpg");
    await state.preloadArtist("Ceci");
    expect(images).toHaveLength(1);
    images[0].onload?.(new Event("load"));
    expect(state.isImageWarm("banner.jpg")).toBe(true);
    vi.advanceTimersByTime(30_000);
    await state.preloadArtist("Ceci");
    expect(call).toHaveBeenCalledTimes(2);
    call.mockResolvedValueOnce({ ...page, info: { bio: "An independent artist." } });
    vi.advanceTimersByTime(5 * 60_000);
    await state.preloadArtist("Ceci");
    expect(state.artists.ceci.info).toMatchObject({ bio: "An independent artist.", banner_medium: "banner.jpg" });
  } finally {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  }
});

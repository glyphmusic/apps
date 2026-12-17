import { expect, it, vi } from "vitest";
import { ArtistState } from "../state/artists.svelte";

const call = vi.hoisted(() => vi.fn());
vi.mock("../api/backend", () => ({ backend: () => ({ call }) }));
vi.mock("../window", () => ({ inSideWindow: () => false }));
vi.mock("../state/cache", () => ({
  loadArtistPhotos: () => ({}), loadArtistVerified: () => ({}), syncTrackRatings: vi.fn(),
}));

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
  } finally {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  }
});

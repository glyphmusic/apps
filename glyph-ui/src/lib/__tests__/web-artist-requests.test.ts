import { expect, it, vi } from "vitest";
import { server } from "../api/web-server";

vi.mock("../api/web-store", () => ({ installId: () => "metadata-test" }));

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

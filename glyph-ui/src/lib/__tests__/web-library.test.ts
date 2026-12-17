import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { WebBackend } from "../api/web";
import { load, save } from "../api/web-store";
import type { Library } from "../api/types";

vi.mock("../api/web-player", () => ({
  WebEngine: class { setVolume() {} setDataSaver() {} },
}));

beforeEach(() => {
  vi.useFakeTimers();
  const data = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => data.set(key, value),
    removeItem: (key: string) => data.delete(key),
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const song = (id: string) => ({ source: "archive", id: "local:" + id, title: id, artist: "Example" });
const stored = () => load<Library>("library")!;

it("persists each confirmed edit without advancing timers and preserves changes from stale tabs", async () => {
  const a = new WebBackend(), b = new WebBackend();
  const first = await a.call<string>("playlist_create", { name: "First" });
  expect(stored().playlists[0].id).toBe(first);
  const second = await b.call<string>("playlist_create", { name: "Second" });
  expect(stored().playlists.map(p => p.id)).toEqual([second, first]);
  await a.call("playlist_delete", { id: first });
  await b.call("folder_create", { name: "Folder", playlists: [second] });
  await a.call("like", { track: song("Song"), on: true });
  expect(stored().playlists.map(p => p.id)).toEqual([second]);
  expect(stored().playlist_trash?.[0].id).toBe(first);
  expect(stored().folders?.[0].playlists).toEqual([second]);
  expect(stored().liked).toEqual([song("Song")]);
});

it("removes the selected recording if another tab already shifted the rows", async () => {
  const a = new WebBackend(), b = new WebBackend();
  const id = await a.call<string>("playlist_create", { name: "Mix", tracks: ["A", "B", "C"].map(song) });
  await b.call("playlist_rename", { id, name: "Updated" });
  await a.call("playlist_remove", { id, index: 0 });
  await b.call("playlist_remove", { id, index: 1 });
  expect(stored().playlists[0]).toMatchObject({ name: "Updated", tracks: [song("C")] });
});

it("rejects a failed edit without announcing or syncing an unsaved playlist", async () => {
  const app = new WebBackend();
  const id = await app.call<string>("playlist_create", { name: "Saved" });
  const changed = vi.fn(), warning = vi.fn();
  app.on("library", changed);
  app.on("toast", warning);
  const write = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
    throw new DOMException("Full", "QuotaExceededError");
  });
  await expect(app.call("playlist_create", { name: "Lost" })).rejects.toThrow("GX-WEB-007");
  expect(warning).toHaveBeenCalledWith(expect.objectContaining({ code: "GX-WEB-007" }));
  expect(changed).not.toHaveBeenCalled();
  expect(stored().playlists.map(p => p.id)).toEqual([id]);
  write.mockRestore();
  await app.call("playlist_rename", { id, name: "Recovered" });
  expect(stored().playlists.map(p => p.name)).toEqual(["Recovered"]);
});

it("retains a guest backup when neither storage backend can save the replacement", async () => {
  const app = new WebBackend();
  const warning = vi.fn();
  app.on("toast", warning);
  save("guest_backup", { name: "Previous" });
  vi.spyOn(localStorage, "setItem").mockImplementation(() => {
    throw new DOMException("Blocked", "SecurityError");
  });
  save("guest_backup", { name: "New" });
  await vi.advanceTimersByTimeAsync(0);
  expect(load("guest_backup")).toEqual({ name: "Previous" });
  expect(warning).toHaveBeenCalledWith(expect.objectContaining({ code: "GX-WEB-008" }));
});

it("keeps a damaged library intact when the next edit would replace it", async () => {
  localStorage.setItem("glyph.web.library", "{broken");
  const app = new WebBackend();
  await expect(app.call("playlist_create", { name: "New" })).rejects.toThrow("GX-LIB-001");
  expect(localStorage.getItem("glyph.web.library")).toBe("{broken");
});

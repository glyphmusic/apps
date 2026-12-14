import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { WebBackend } from "../api/web";
import { load } from "../api/web-store";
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

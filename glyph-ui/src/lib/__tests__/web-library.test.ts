import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { WebBackend } from "../api/web";
import { LibraryStorage, load, save } from "../api/web-store";
import { server, type HealthResponse } from "../api/web-server";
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
  vi.restoreAllMocks();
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

const healthy: HealthResponse = { server_version: "1", protocol_version: 1, providers: [] };

it("sends changed sections only, and the whole library after another tab's write or a failed save", async () => {
  // Like IndexedDB: the saved copy is read again only when another tab wrote it.
  let saved: string | null = null, revision = 0;
  const seen = new WeakMap<object, number>();
  const transact = vi.spyOn(LibraryStorage.prototype, "transact").mockImplementation(async function (this: object, edit) {
    const next = edit(seen.get(this) === revision ? null : saved);
    if (next !== undefined) { saved = next; revision++; }
    seen.set(this, revision);
  });
  vi.spyOn(server, "health").mockResolvedValue(healthy);
  const a = new WebBackend(), b = new WebBackend();
  // The page's copy, kept up to date the way state.svelte.ts does it.
  let page = (await a.snapshot()).library;
  let patch = undefined as Partial<Library> | undefined;
  a.on("library", (l) => {
    patch = (l as { __patch?: Partial<Library> }).__patch;
    if (patch) Object.assign(page, patch);
    else page = l;
  });
  await a.call("playlist_create", { name: "Mix" });
  expect(patch?.playlists?.map(p => p.name)).toEqual(["Mix"]);
  expect(patch).not.toHaveProperty("liked");
  await a.call("like", { track: song("A"), on: true });
  expect(patch?.liked).toEqual([song("A")]);
  expect(patch).not.toHaveProperty("playlists");

  await b.call("playlist_create", { name: "Other" });
  await a.call("list_opened", { list: { kind: "liked" } });
  expect(patch).toBeUndefined();
  expect(page.playlists.map(p => p.name)).toEqual(["Other", "Mix"]);

  transact.mockImplementationOnce(async (edit) => {
    edit(null);
    throw new DOMException("Full", "QuotaExceededError");
  });
  await expect(a.call("playlist_create", { name: "Lost" })).rejects.toThrow("GX-WEB-007");
  await a.call("like", { track: song("B"), on: true });
  expect(patch).toBeUndefined();
  expect(page.playlists.map(p => p.name)).toEqual(["Other", "Mix"]);
  await a.call("like", { track: song("B"), on: false });
  expect(patch).toBeDefined();
  expect(page).toEqual((await a.snapshot()).library);
});

it("opens without a slow health check and passes its answer on later", async () => {
  vi.spyOn(LibraryStorage.prototype, "transact").mockImplementation(async (edit) => { edit(null); });
  const health = vi.spyOn(server, "health").mockResolvedValueOnce(healthy);
  expect((await new WebBackend().snapshot()).backend).toEqual({ kind: "ready", mode: "server" });

  let answer!: (h: HealthResponse) => void;
  health.mockReturnValueOnce(new Promise<HealthResponse>((resolve) => { answer = resolve; }));
  const app = new WebBackend(), heard = vi.fn();
  await app.listenBackend(heard);
  const opening = app.snapshot();
  await vi.advanceTimersByTimeAsync(300);
  expect((await opening).backend).toEqual({ kind: "connecting" });
  answer(healthy);
  await vi.advanceTimersByTimeAsync(0);
  expect(heard).toHaveBeenCalledWith({ kind: "ready", mode: "server" });
});

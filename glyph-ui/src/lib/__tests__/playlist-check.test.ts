import { afterEach, expect, it, vi } from "vitest";
import { trackKey, type Track } from "../api/types";
import { clearPlaylistScroll, playlistScroll, revealPlaylistEntry, rowLocated, triggerPlayingFlash } from "../state/list-nav.svelte";
import { inspectPlaylist } from "../pages/lists/doctor";
import { CheckFeedback } from "../pages/lists/doctor-feedback.svelte";
import { isElsewhere, localHereNow } from "../local-here.svelte";

const call = vi.hoisted(() => vi.fn());
vi.mock("../api/backend", () => ({ backend: () => ({ call }) }));
const song: Track = { source: "deezer", id: "123", artist: "Artist", title: "Song", duration_ms: 100000 };

afterEach(() => {
  vi.unstubAllGlobals();
  call.mockReset();
  clearPlaylistScroll();
  triggerPlayingFlash(null);
});

it("keeps saved playlist imports playable while missing audio files stay unavailable", async () => {
  const row: Track = { ...song, source: "musicbrainz", id: "file:1" };
  const imported = { ...row, id: "import:abc" };
  const folder = { ...row, id: "file:12345678901234567890" };
  const local = { ...row, id: "local:1" };
  call.mockResolvedValueOnce([]);
  await localHereNow([row, imported, folder, local]);
  expect(call).toHaveBeenCalledWith("local_here", { tracks: [folder, local] });
  expect([row, imported, folder, local].map(isElsewhere)).toEqual([false, false, true, true]);
});

it("reveals only the reported occurrence after sorting and clearing an obstructing filter", async () => {
  const other = { ...song, title: "Z", id: "456" };
  const playlist = { id: "p", name: "Mix", tracks: [song, other, song] };
  const [duplicate] = inspectPlaylist(playlist.tracks, () => false);
  let rows = [other];
  const center = vi.fn(() => true);
  const clearFilter = vi.fn(() => { rows = [song, song, other]; });
  playlistScroll.entries = { id: playlist.id, visible: () => rows, clearFilter, center };
  expect(await revealPlaylistEntry(playlist, duplicate.index, duplicate.track)).toBe(true);
  expect(center).toHaveBeenCalledWith(1);
  const from = { kind: "playlist" as const, id: playlist.id };
  expect(rowLocated(trackKey(song), from, 0)).toBe(false);
  expect(rowLocated(trackKey(song), from, 1)).toBe(true);
  expect(rowLocated(trackKey(song), { ...from, id: "elsewhere" }, 1)).toBe(false);
  rows = [song, song];
  await revealPlaylistEntry(playlist, duplicate.index, duplicate.track);
  expect(clearFilter).toHaveBeenCalledOnce();
});

it("keeps local matches private and hides only the selected occurrence after a reorder", async () => {
  const storage = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => storage.get(k),
    setItem: (k: string, v: string) => storage.set(k, v),
    removeItem: (k: string) => storage.delete(k),
  });
  const tracks = [{ ...song, id: "local:private" }, song, song, song];
  const [mixed, first, second] = inspectPlaylist(tracks, () => false);
  const state = new CheckFeedback("list", true, true);
  await state.load([mixed], () => true);
  await state.rate(mixed, -1);
  state.hide(second, true);
  expect(call).not.toHaveBeenCalled();
  const next = new CheckFeedback("list", true, true);
  const reordered = inspectPlaylist([{ ...song, id: "999", title: "Other" }, ...tracks], () => false);
  expect(next.mine(reordered[0])).toBe(-1);
  expect(next.hidden.has(first.occurrence)).toBe(false);
  expect(next.hidden.has(reordered[2].occurrence)).toBe(true);
  expect(new CheckFeedback("other", true, true).hidden.size).toBe(0);
  next.hide(reordered[2], false);
  expect(new CheckFeedback("list", true, true).hidden.size).toBe(0);
});

it("sends one digest per finding and keeps a newer vote when the initial ranking arrives late", async () => {
  const items = inspectPlaylist([song, song, song], () => false);
  const state = new CheckFeedback("list", true, true);
  let finish!: () => void;
  call.mockImplementationOnce((_, { keys }) => new Promise(resolve => {
    finish = () => resolve({ [keys[0]]: { rank: -1, mine: -1 } });
  }));
  const load = state.load(items, () => true);
  await vi.waitFor(() => expect(call).toHaveBeenCalledOnce());
  expect(call).toHaveBeenCalledWith("playlist_check_feedback", { keys: [expect.stringMatching(/^[a-f0-9]{64}$/)] });
  await state.rate(items[0], 1);
  finish();
  await load;
  expect(state.mine(items[1])).toBe(1);
  await state.rate(items[1], 1);
  expect(call).toHaveBeenLastCalledWith("playlist_check_feedback", { keys: call.mock.calls[0][1].keys, vote: 0 });
});

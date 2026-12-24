import { beforeEach, expect, it, vi } from "vitest";
import type { Library, SearchResults, Track } from "../api/types";
import { SearchController } from "../state/search";

const call = vi.hoisted(() => vi.fn());
vi.mock("../api/backend", () => ({ backend: () => ({ call }) }));
vi.mock("../i18n.svelte", () => ({ t: (key: string) => key }));

const track: Track = { id: "1", title: "Test", artist: "Artist", source: "youtube" };
function results(query: string, tracks: Track[] = [], more = false): SearchResults {
  return { query, tracks, artists: [], albums: [], suggestions: [], lyric_hits: [], errors: [], loading: false, more };
}
function setup() {
  const host: ConstructorParameters<typeof SearchController>[0] = {
    view: "search", library: {} as Library, search: results(""), searchQuery: "", searchFilter: "all", searchAll: null,
    navigate: vi.fn(), openSettings: vi.fn(), importText: vi.fn(),
    pendingEqCode: null, pendingSettingsCode: null,
  };
  return { host, search: new SearchController(host, () => {}) };
}
beforeEach(() => { call.mockReset().mockResolvedValue(null); });

it("resumes the last streamed page without a second request or releasing its cursor", async () => {
  const { host, search } = setup();
  search.searchFor("Artist");
  search.runSearch();
  search.receiveSearch(results("Artist", [track], true));
  search.clearSearchState();
  expect(host.search.tracks).toHaveLength(0);
  search.resumeSearch();
  expect(host.search.tracks).toEqual([track]);
  expect(call).toHaveBeenCalledTimes(1);
  call.mockResolvedValueOnce(results("Artist", [track, { ...track, id: "2" }]));
  const pending = search.searchMore();
  search.searchMore();
  search.clearSearchState();
  await pending;
  expect(host.search.query).toBe("");
  search.resumeSearch();
  expect(host.search.tracks.map(t => t.id)).toEqual(["1", "2"]);
  search.clearSearchState();
  search.resumeSearch();
  expect(host.search.tracks.map(t => t.id)).toEqual(["1", "2"]);
  expect(call.mock.calls.map(([name]) => name)).toEqual(["search", "search_more", "release_search"]);
});

it("reloads after releasing a paginated search, but never imports a paste on return", async () => {
  const { host, search } = setup();
  search.searchFor("Artist");
  search.receiveSearch(results("Artist", [track], true));
  search.clearSearchState(true);
  call.mockResolvedValueOnce({ paste: "import", text: "Artist" });
  search.resumeSearch();
  await Promise.resolve();
  expect(call.mock.calls.map(([name]) => name)).toEqual(["search", "release_search", "search"]);
  expect(host.importText).not.toHaveBeenCalled();
  expect(host.search.loading).toBe(false);
});

it("does not revive a cleared search or a plugin draft with the previous text", () => {
  for (const draft of ["", "Artist", "glyph://p/demo"]) {
    const { host, search } = setup();
    search.searchFor("Artist");
    search.receiveSearch(results("Artist", [track]));
    search.clearSearchState();
    search.setQuery(draft, draft === "");
    search.resumeSearch();
    expect(host.search.query).toBe("");
    expect(host.importText).not.toHaveBeenCalled();
  }
});

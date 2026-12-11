// Pure filter and sort logic for Library tiles and followed artists.
import { textMatcher } from "../../fuzzy";
import type { ListKey } from "../../api/types";

export const compareNames = new Intl.Collator(undefined, { sensitivity: "base" }).compare;

export type LibrarySort = "default" | "name" | "songs";

export interface LibraryTile {
  l: ListKey;
  kind: string;
  title: string;
  count: number;
  pinRank: number;
  origIndex: number;
}

export function filterAndSortTiles(
  tiles: readonly LibraryTile[],
  query: string,
  sort: LibrarySort,
): LibraryTile[] {
  const q = query.trim().toLowerCase();
  const matches = textMatcher(q);
  const filtered = q
    ? tiles.filter((x) => matches(x.title + " " + x.kind))
    : [...tiles];

  filtered.sort((a, b) => {
    if (sort === "name") {
      return compareNames(a.title, b.title) || a.origIndex - b.origIndex;
    }
    if (sort === "songs") {
      return b.count - a.count || compareNames(a.title, b.title);
    }
    // default: pinned first in pin order, then original order
    return a.pinRank - b.pinRank || a.origIndex - b.origIndex;
  });
  return filtered;
}

export function filterArtists(artists: readonly string[], query: string, sort: LibrarySort): string[] {
  const q = query.trim().toLowerCase();
  const filtered = q ? artists.filter(textMatcher(q)) : [...artists];
  if (sort === "name") {
    filtered.sort(compareNames);
  }
  return filtered;
}

import { primaryArtist, splitArtists, type Track } from "../api/types";

export type SubtitleSegment =
  | { kind: "text"; value: string }
  | { kind: "artists"; names: string[] };

/**
 * Splits a section/mix subtitle (e.g. `"Rock · Wallows, The Neighbourhood, MIKA"`)
 * into plain text segments and clickable artist-name groups matched against the
 * section's tracks. Longest-first matching keeps artist names that contain commas
 * (such as `"Tyler, The Creator"`) intact.
 */
export function parseSectionSubtitle(
  subtitle: string | null | undefined,
  title: string,
  tracks: readonly Track[],
): SubtitleSegment[] {
  const raw = (subtitle ?? "").trim();
  if (!raw) return [];

  let parts = raw.split(/\s*·\s*/).filter(Boolean);
  if (parts.length > 1 && title.toLowerCase().includes(parts[0].toLowerCase())) {
    parts = parts.slice(1);
  }
  if (!parts.length) return [];

  // Build lookup of known artist names from the tracks, sorted longest-first.
  const knownByLower = new Map<string, string>();
  const register = (rawName: string) => {
    const clean = rawName.replace(/\s*-\s*topic$/i, "").trim();
    if (!clean) return;
    const key = clean.toLowerCase();
    if (!knownByLower.has(key)) knownByLower.set(key, clean);
  };
  for (const tr of tracks) {
    if (!tr.artist) continue;
    register(primaryArtist(tr.artist));
    for (const a of splitArtists(tr.artist)) register(a);
  }
  const candidates = [...knownByLower.keys()].sort((a, b) => b.length - a.length);

  const matchArtistList = (part: string): string[] | null => {
    if (!candidates.length) return null;
    const out: string[] = [];
    let rest = part.trim();
    while (rest.length > 0) {
      const lower = rest.toLowerCase();
      let matchedLen = -1;
      let matchedText = "";
      for (const cand of candidates) {
        if (!lower.startsWith(cand)) continue;
        const after = rest.slice(cand.length);
        if (after.length === 0 || /^\s*,\s*/.test(after)) {
          matchedLen = cand.length;
          matchedText = rest.slice(0, cand.length).trim();
          break;
        }
      }
      if (matchedLen < 0) return null;
      out.push(matchedText);
      rest = rest.slice(matchedLen).replace(/^\s*,\s*/, "");
    }
    return out.length ? out : null;
  };

  return parts.map((part) => {
    const artists = matchArtistList(part);
    return artists ? { kind: "artists", names: artists } : { kind: "text", value: part };
  });
}

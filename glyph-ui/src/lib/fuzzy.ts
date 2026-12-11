// Lightweight fuzzy search helpers (bounded Damerau-Levenshtein + repeat collapse)
// for typo-tolerant search across mixes, themes, playlists, sections, and local music.

export function collapseRepeats(s: string): string {
  return /(.)\1/u.test(s) ? s.replace(/(.)\1+/gu, "$1") : s;
}

export function tokenize(s: string): string[] {
  return s.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
}

/** Bounded optimal string alignment (Damerau-Levenshtein) distance. Returns `maxDist + 1` if exceeded. */
export function damerauLevenshtein(a: string, b: string, maxDist = 2): number {
  if (a === b) return 0;
  const la = a.length;
  const lb = b.length;
  if (Math.abs(la - lb) > maxDist) return maxDist + 1;
  if (la === 0) return lb;
  if (lb === 0) return la;

  let prevPrev = new Array<number>(lb + 1);
  let prev = new Array<number>(lb + 1);
  let cur = new Array<number>(lb + 1);
  for (let j = 0; j <= lb; j++) prev[j] = j;

  for (let i = 1; i <= la; i++) {
    cur[0] = i;
    let rowMin = cur[0];
    const ca = a[i - 1];
    for (let j = 1; j <= lb; j++) {
      const cb = b[j - 1];
      const cost = ca === cb ? 0 : 1;
      let val = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + cost);
      if (i > 1 && j > 1 && ca === b[j - 2] && a[i - 2] === cb) {
        val = Math.min(val, prevPrev[j - 2] + 1);
      }
      cur[j] = val;
      if (val < rowMin) rowMin = val;
    }
    if (rowMin > maxDist) return maxDist + 1;
    const tmp = prevPrev;
    prevPrev = prev;
    prev = cur;
    cur = tmp;
  }
  return prev[lb];
}

/** True when `word` matches `target` exactly, via repeat collapse, prefix (>=4), or small typo. */
export function fuzzyWordEq(word: string, target: string, allowPrefix = false): boolean {
  if (!word || !target) return false;
  if (word === target) return true;
  if (allowPrefix && word.length >= 4 && target.startsWith(word)) return true;
  const wc = collapseRepeats(word);
  const tc = collapseRepeats(target);
  if (wc.length >= 3 && wc === tc) return true;
  const maxLen = Math.max(word.length, target.length);
  const minLen = Math.min(word.length, target.length);
  if (minLen < 3) return false;
  if (maxLen === 3) {
    // Allow single adjacent transposition only for 3-letter words ("mxi" <-> "mix").
    return (
      word.length === 3 &&
      target.length === 3 &&
      ((word[0] === target[1] && word[1] === target[0] && word[2] === target[2]) ||
        (word[0] === target[0] && word[1] === target[2] && word[2] === target[1]))
    );
  }
  const maxDist = maxLen >= 7 ? 2 : 1;
  if (damerauLevenshtein(word, target, maxDist) <= maxDist) return true;
  if (wc !== word && wc.length >= 4 && damerauLevenshtein(wc, tc, 1) <= 1) return true;
  return false;
}

/** Prepare the query once per list scan. Repeated artist and album words
 * share a bounded cache for this query only. */
export function textMatcher(query: string): (haystack: string) => boolean {
  const q = query.trim().toLowerCase();
  const terms = tokenize(q).map((word) => ({ word, hits: new Map<string, boolean>() }));
  return (haystack) => matchText(haystack, q, terms);
}

export function fuzzyMatchText(haystack: string, query: string): boolean {
  return matchText(haystack, query.trim().toLowerCase());
}

function matchText(haystack: string, q: string, terms?: { word: string; hits: Map<string, boolean> }[]): boolean {
  if (!q) return true;
  const hay = haystack.toLowerCase();
  if (hay.includes(q)) return true;
  const queryWords = terms ?? tokenize(q).map((word) => ({ word, hits: undefined }));
  if (!queryWords.length) return false;
  let words: string[] | undefined;
  for (const { word, hits } of queryWords) {
    // A prefix or exact token is already a substring.
    if (hay.includes(word)) continue;
    if (word.length < 3) return false;
    words ??= tokenize(hay);
    let matched = false;
    for (const target of words) {
      if (target.length < 3) continue;
      let hit = hits?.get(target);
      if (hit === undefined) {
        hit = fuzzyWordEq(word, target);
        if (hits && hits.size < 2048) hits.set(target, hit);
      }
      if (hit) { matched = true; break; }
    }
    if (!matched) return false;
  }
  return true;
}

export interface SplitArtistQuery {
  title: string | null;
  artist: string;
  altQuery: string;
}

const SPLIT_PREPS = new Set(["von", "by"]);
const SPLIT_NON_ARTISTS = new Set([
  "me", "you", "us", "him", "her", "them", "it", "myself", "yourself",
  "mir", "dir", "uns", "ihm", "ihr", "euch", "ihnen", "sich", "dem", "den", "der", "das",
  "ein", "eine", "einem", "einer", "alles", "nichts", "allem", "allen",
]);
const SPLIT_GENERIC_LEFT = new Set([
  "song", "songs", "track", "tracks", "lied", "lieder", "titel", "musik", "music",
  "alles", "all", "best", "beste", "besten", "top", "hit", "hits", "neu", "neue", "neuen", "new",
  "der", "die", "das", "ein", "eine", "den", "dem", "the", "a", "an",
]);

function cleanEdgeWord(w: string): string {
  return w.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "").toLowerCase();
}

/** Splits `"<title> von <artist>"` / `"<title> by <artist>"` / `"songs von <artist>"`. */
export function splitArtistQuery(query: string): SplitArtistQuery | null {
  const raw = query.trim().split(/\s+/).filter(Boolean);
  if (raw.length < 2) return null;
  let idx = -1;
  for (let i = raw.length - 1; i >= 0; i--) {
    if (SPLIT_PREPS.has(cleanEdgeWord(raw[i]))) { idx = i; break; }
  }
  if (idx < 0 || idx + 1 >= raw.length) return null;
  const artistWords = raw.slice(idx + 1);
  const artist = artistWords.join(" ").trim();
  const artistNorm = artistWords.map(cleanEdgeWord).filter(Boolean).join(" ");
  if (artistNorm.length < 2 || SPLIT_NON_ARTISTS.has(artistNorm)) return null;
  const left = raw.slice(0, idx);
  while (left.length && SPLIT_GENERIC_LEFT.has(cleanEdgeWord(left[0]))) left.shift();
  const title = left.length ? left.join(" ") : null;
  const altQuery = title ? `${artist} ${title}` : artist;
  return { title, artist, altQuery };
}

/** Ranking score for a track against a split `(title, artist)` query (0 = no match). */
export function splitMatchScore(track: { title: string; artist: string }, split: SplitArtistQuery): number {
  const artistHit = fuzzyMatchText(track.artist, split.artist);
  if (!artistHit) return 0;
  if (!split.title) return 2;
  const titleExact = track.title.toLowerCase() === split.title.toLowerCase();
  if (titleExact) return 5;
  if (fuzzyMatchText(track.title, split.title)) return 4;
  return 1;
}

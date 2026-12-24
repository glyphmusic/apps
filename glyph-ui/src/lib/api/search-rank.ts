// Ranking of search results in the web player: the same rules as
// glyph-core/src/taste/search.rs (SearchQuery). Keep both in step.
import { splitArtistQuery } from "../fuzzy";
import { primaryArtist, rating, trackKey, type ProviderId, type Track } from "./types";

type Mark = readonly [string, string];

const JOINERS = new Set(["by", "von", "feat", "ft", "featuring", "x", "and", "und", "song", "songs", "track", "tracks", "lied", "lieder", "musik"]);
/** Words people add to a search that say nothing about the song. */
const QUERY_NOISE = new Set(["lyrics", "lyric", "official", "video", "audio", "songtext", "hq", "hd", "musikvideo"]);

/** Only inside brackets or after " - ": "Live Forever" is a plain song title. */
const TAIL_MARKS: readonly Mark[] = [
  ["live", "live"], ["concert", "live"], ["acoustic", "acoustic"], ["akustik", "acoustic"], ["unplugged", "acoustic"],
  ["stripped", "acoustic"], ["piano", "acoustic"], ["orchestral", "acoustic"],
  ["remix", "remix"], ["rmx", "remix"], ["mix", "remix"], ["bootleg", "remix"], ["flip", "remix"],
  ["rework", "remix"], ["dub", "remix"], ["vip", "remix"],
  ["radio", "edit"], ["edit", "edit"], ["extended", "edit"], ["short", "edit"], ["mixed", "mixed"],
  ["demo", "demo"], ["cover", "cover"], ["version", "version"], ["instrumental", "instrumental"],
  ["a cappella", "instrumental"], ["acapella", "instrumental"], ["acappella", "instrumental"],
];
/** Anywhere in the title. */
const TITLE_MARKS: readonly Mark[] = [
  ["karaoke", "karaoke"], ["backing track", "karaoke"], ["originally performed", "karaoke"], ["originally by", "karaoke"],
  ["made famous", "karaoke"], ["made popular", "karaoke"], ["in the style of", "karaoke"], ["ringtone", "karaoke"],
  ["tribute to", "karaoke"], ["tribute", "karaoke"], ["workout", "karaoke"], ["lullaby version", "karaoke"],
  ["nightcore", "nightcore"], ["sped up", "sped_up"], ["speed up", "sped_up"], ["slowed", "slowed"],
  ["8d audio", "8d"], ["8d", "8d"], ["lofi", "lofi"], ["lo fi", "lofi"], ["mashup", "mashup"], ["medley", "mashup"],
  ["radio edit", "edit"], ["extended mix", "edit"], ["extended version", "edit"], ["radio version", "edit"],
  ["club mix", "remix"], ["instrumental version", "instrumental"], ["live at", "live"], ["live from", "live"],
  ["live in", "live"], ["cover by", "cover"], ["cover version", "cover"], ["parody", "cover"],
];
const ALBUM_MARKS: readonly Mark[] = [
  ["karaoke", "karaoke"], ["tribute", "karaoke"], ["made famous", "karaoke"], ["in the style of", "karaoke"],
  ["workout", "karaoke"], ["ringtones", "karaoke"], ["lullaby", "karaoke"], ["live at", "live"],
  ["live from", "live"], ["live in", "live"], ["unplugged", "acoustic"],
];
/** These are the song itself. */
const PLAIN_VERSIONS = ["album version", "single version", "original version", "original mix", "remaster", "remastered"];
/** Words of a search that ask for a version. Longer phrases first. */
const QUERY_MARKS: readonly Mark[] = [
  ["slowed and reverb", "slowed"], ["slowed reverb", "slowed"], ["slowed down", "slowed"], ["slowed", "slowed"],
  ["sped up", "sped_up"], ["speed up", "sped_up"], ["nightcore", "nightcore"], ["radio edit", "edit"],
  ["radio version", "edit"], ["extended mix", "edit"], ["extended version", "edit"], ["extended", "edit"], ["club mix", "remix"],
  ["remix", "remix"], ["rmx", "remix"], ["mashup", "mashup"], ["karaoke", "karaoke"], ["instrumental", "instrumental"],
  ["acoustic version", "acoustic"], ["acoustic", "acoustic"], ["akustik", "acoustic"], ["unplugged", "acoustic"],
  ["live version", "live"], ["live", "live"], ["cover", "cover"], ["demo", "demo"], ["8d", "8d"], ["lofi", "lofi"], ["lo fi", "lofi"],
];
const CREDIT_WORDS = ["feat", "ft", "featuring", "with", "prod", "from", "aus", "official", "video", "audio", "lyrics", "lyric", "explicit", "clean", "visualizer"];
const CREDIT_SEPS = / feat\.? | ft\.? | featuring | & | x | × | with | vs\.? | и |[;/]|,(?! the creator)/i;
const OPEN_LIBRARIES = new Set<ProviderId>(["archive", "audius", "jamendo", "soundcloud"]);
const VIDEO_NOISE = /(reaction|reacts to|review|tutorial|how to|podcast|interview|full album|1 hour|10 hours|hour loop|compilation|playlist|mashup|behind the scenes|making of|vlog|tier list|explained|analysis|gameplay|amv|#shorts|lyrics on screen|sub español|traducida|type beat|karaoke)/;

const TOP_MAX = 6;
const TOP_MIN = 3;
const TOP_GAP = 2.2;
const VERSION_STEP = 1.5;
/** Two entries of a song whose lengths differ less are the same recording
 *  (short pieces like a skit: by an eighth of their length at most). */
const COPY_MS = 25_000;

/** Lower case, no accents, "&" = "and", apostrophes join ("don't" = "dont"),
 *  symbols inside names are letters ("P!nk", "A$AP Rocky"). */
function fold(s: string): string {
  return s.replace(/['’‘`´]/g, "")
    .replace(/([\p{L}\p{N}])!(?=\p{L})/gu, "$1i").replace(/(\p{L})\$/gu, "$1s").replace(/\$(?=\p{L})/gu, "s").toLowerCase()
    .replace(/ß/g, "ss").replace(/æ/g, "ae").replace(/œ/g, "oe").replace(/ø/g, "o").replace(/ł/g, "l").replace(/đ/g, "d").replace(/ı/g, "i")
    .normalize("NFD").replace(/[\u0300-\u036f]/g, "").normalize("NFC")
    .replace(/&/g, " and ").replace(/[^\p{Alphabetic}\p{N}]+/gu, " ").trim();
}
const compact = (s: string) => s.replace(/\s+/g, "");
const has = (hay: string, phrase: string) => ` ${hay} `.includes(` ${phrase} `);
const wordsOf = (s: string) => s.split(" ").filter(Boolean);
const sources = (t: Track) => [...new Set([t.source, ...Object.keys(t.external_ids ?? {}) as ProviderId[]])];
const isCatalog = (t: Track) => sources(t).some((p) => p === "deezer" || p === "spotify");

function editDistance(a: string, b: string, max: number): number {
  if (Math.abs(a.length - b.length) > max) return max + 1;
  let prev = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const cur = [i];
    for (let j = 1; j <= b.length; j++) cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + Number(a[i - 1] !== b[j - 1]));
    if (Math.min(...cur) > max) return max + 1;
    prev = cur;
  }
  return prev[b.length];
}
/** The same word or a small typo of it. Short words must match exactly. */
function wordClose(typed: string, real: string): boolean {
  if (typed === real) return true;
  const n = Math.min(typed.length, real.length);
  if (n <= 3) return false;
  const max = n <= 7 ? 1 : 2;
  return editDistance(typed, real, max) <= max;
}

/** Chinese, Japanese and Thai are written without spaces between words. */
const unspaced = (s: string) => /[\u0e00-\u0e7f\u3040-\u30ff\u3400-\u9fff]/.test(s);

const TAIL_WORDS = new Set([...TAIL_MARKS.map(([w]) => w), "remaster", "remastered"]);
/** The words only name a version: "2015 Remaster", "Live", not "Live Forever". */
function versionOnly(tail: string): boolean {
  const words = wordsOf(tail);
  return words.some((w) => TAIL_WORDS.has(w))
    && words.every((w) => TAIL_WORDS.has(w) || /^\d+$/.test(w) || ["album", "single", "original", "digital", "digitally"].includes(w));
}

/** `artists`: every way to write the credit, `main` for the main artist.
 *  `detail`: what tells two recordings of a song apart ("alesso remix"). */
interface Names { full: string; base: string; subtitle: boolean; artists: { name: string; main: boolean }[]; album: string; versions: string[]; detail: string }

/** The title without brackets and version tails, and those parts on their own. */
function titleParts(title: string): [string, string[]] {
  let main = "", inner = "", depth = 0;
  const tails: string[] = [];
  for (const c of title) {
    if ("([{".includes(c)) { if (++depth > 1) inner += " "; }
    else if (")]}".includes(c) && depth > 0) { if (--depth === 0) { tails.push(fold(inner)); inner = ""; } }
    else if (depth > 0) inner += c;
    else main += c;
  }
  if (inner) tails.push(fold(inner));
  for (;;) {
    const hyphen = main.lastIndexOf(" - ");
    const i = hyphen >= 0 ? hyphen : main.lastIndexOf(" \u2013 ");
    if (i < 0) break;
    const tail = fold(main.slice(i));
    if (!main.slice(0, i).trim() || !([...TAIL_MARKS, ...TITLE_MARKS].some(([w]) => has(tail, w)) || PLAIN_VERSIONS.some((w) => has(tail, w)))) break;
    tails.push(tail);
    main = main.slice(0, i);
  }
  return [main, tails];
}

/** "Artist - Song" and "Artist | Song" taken apart (uploads name both). */
function withoutArtist(title: string, artists: Names["artists"]): [string, string] {
  for (const sep of [" - ", " \u2013 ", " | ", ": "]) {
    const i = title.indexOf(sep);
    if (i < 0) continue;
    const left = compact(fold(title.slice(0, i))), right = title.slice(i + sep.length).trim();
    // "Bad Company - 2015 Remaster" is the song "Bad Company".
    if (left.length >= 3 && right && !versionOnly(fold(right)) && artists.some((a) => compact(a.name).includes(left))) return [fold(title.slice(0, i)), right];
  }
  return ["", title];
}

const withoutThe = (s: string) => s.replace(/^the /, "");
/** First credited artist, comparable: "The Killers - Topic" and "TheKillersMusic" are one. */
const songArtist = (credit: string) =>
  compact(fold(primaryArtist(credit))).replace(/^the(?=.)/, "").replace(/^(.+?)(?:vevo|official|music|topic)$/, "$1");

function namesOf(t: Track): Names {
  const credit = t.artist.trim().replace(/ - Topic$/, "");
  const artists: Names["artists"] = [];
  const add = (name: string, main: boolean) => {
    for (const a of [fold(name), withoutThe(fold(name))]) if (a && !artists.some((x) => x.name === a)) artists.push({ name: a, main });
  };
  add(credit, true);
  credit.split(CREDIT_SEPS).filter((a) => a.trim()).forEach((a, i) => add(a, i === 0));
  const [typed, title] = withoutArtist(t.title, artists);
  // "ImagineDragonsVEVO": the title spells the artist the way people type it.
  if (typed) add(typed, true);
  const [main, tails] = titleParts(title);
  const full = fold(title);
  const base = fold(main.replace(/ (feat\.?|ft\.?|featuring) .*$/i, "")) || full;
  const album = fold(t.album ?? "");
  const versions = new Set<string>(), detail: string[] = [];
  let subtitle = false;
  for (const tail of tails) {
    const plain = PLAIN_VERSIONS.some((w) => has(tail, w));
    let marked = plain;
    for (const [w, v] of TAIL_MARKS) {
      if (has(tail, w) && !(plain && (v === "version" || v === "remix"))) { versions.add(v); marked = true; }
    }
    if (!marked && tail && !CREDIT_WORDS.some((w) => has(tail, w))) subtitle = true;
    if (!(plain && versionOnly(tail))) detail.push(...wordsOf(tail).filter((w) => !QUERY_NOISE.has(w) && !["explicit", "clean", "visualizer"].includes(w)));
  }
  // "Song feat. X" may be another recording than "Song".
  const named = fold(main);
  if (named.startsWith(base) && named !== base) detail.push(named.slice(base.length).trim());
  for (const [w, v] of TITLE_MARKS) if (has(full, w)) versions.add(v);
  for (const [w, v] of ALBUM_MARKS) if (has(album, w)) { versions.add(v); detail.push(album); }
  if (versions.size > 1) versions.delete("version");
  return { full, base, subtitle, artists, album, versions: [...versions], detail: detail.join(" ") };
}

const penalty = (v: string) =>
  v === "karaoke" ? 2.6 : v === "edit" || v === "version" ? 0.6 : ["live", "acoustic", "remix", "demo"].includes(v) ? 1.3 : 1.5;

/** Penalty for reactions, loops and cluttered titles of videos no catalog knows. */
function videoNoise(t: Track, query: string): number {
  if (t.source !== "youtube" || isCatalog(t)) return 0;
  const ql = query.toLowerCase();
  let pen = 0;
  const extra = t.title.length - Math.max(query.length, 38);
  if (t.title.length > 52 && extra > 12) pen += Math.min((extra - 12) * 0.045, 2);
  const known = wordsOf(`${fold(query)} ${fold(t.artist)}`);
  const more = wordsOf(fold(t.title)).filter((w) => !JOINERS.has(w) && !known.some((k) => wordClose(k, w))).length;
  if (more > 6) pen += Math.min((more - 6) * 0.22, 1.2);
  const noise = VIDEO_NOISE.exec(t.title.toLowerCase());
  if (noise && !ql.includes(noise[1])) pen += 1.6;
  if ((t.title.match(/[|#]|\/\//g)?.length ?? 0) >= 2 || /[【】]/.test(t.title)) pen += 0.6;
  if ((t.duration_ms ?? 0) > 600_000 && !/(mix|album|set|hour|live|concert|podcast|medley|symphony)/.test(ql)) pen += 1.5;
  return Math.min(pen, 4.2);
}

type Place = [ProviderId, number];

/** Where each source listed the results, whichever answered first. Rows with
 *  the same title and artist become one, so both of their keys count. */
export class Places {
  private at = new Map<string, Place[]>();

  /** The answer of `provider`, in the order it came. One without a new song
   *  only adds details (ratings): no places. */
  note(provider: ProviderId, tracks: Track[]): void {
    const idOf = (t: Track) => `${t.source}:${t.id}`;
    if (tracks.every((t) => this.at.has(idOf(t)))) return;
    tracks.forEach((t, i) => {
      if (!this.at.has(idOf(t))) this.at.set(idOf(t), []);
      if (!sources(t).includes(provider)) return;
      for (const key of [idOf(t), trackKey(t)]) {
        const places = this.at.get(key) ?? [];
        if (!places.some(([p]) => p === provider)) places.push([provider, i]);
        this.at.set(key, places);
      }
    });
  }

  of(t: Track): Place[] { return [...(this.at.get(`${t.source}:${t.id}`) ?? []), ...(this.at.get(trackKey(t)) ?? [])]; }
}

export class SearchRank {
  private forms: string[];
  /** Versions asked for: the words typed and the style. */
  private wanted: Mark[] = [];
  private names = new WeakMap<Track, Names>();

  /** `theme`: a mood, genre or era search ("chill", "90s hip hop"). */
  constructor(private query: string, private theme = false) {
    const full = fold(query);
    let core = full;
    for (const [w, v] of QUERY_MARKS) {
      if (!has(core, w) || (["live", "cover", "demo", "extended"].includes(w) && !core.endsWith(w))) continue;
      const rest = ` ${core} `.replace(` ${w} `, " ").trim();
      if (rest) { core = rest; this.wanted.push([w, v]); }
    }
    const forms = [full, wordsOf(core).filter((w) => !QUERY_NOISE.has(w)).join(" ")];
    const split = splitArtistQuery(query);
    if (split) forms.push(split.title ? `${fold(split.title)} ${fold(split.artist)}` : fold(split.artist));
    this.forms = [...new Set(forms)].filter(Boolean);
  }

  private of(t: Track): Names {
    let n = this.names.get(t);
    if (!n) this.names.set(t, (n = namesOf(t)));
    return n;
  }

  private text(n: Names, q: string): number {
    const qw = wordsOf(q), qc = compact(q), base = wordsOf(n.base), last = qw.length - 1;
    const same = (s: string) => s === q || (qc.length >= 3 && compact(s) === qc);
    const glued = unspaced(q);
    if (glued && !same(n.base) && n.base && qc.includes(compact(n.base)) && n.artists.some((a) => qc.includes(compact(a.name)))) return 4;
    let title = 0;
    if (same(n.full) || (same(n.base) && !n.subtitle)) title = 3;
    else if (same(n.base)) title = 2.6;
    else if (n.base.startsWith(q) || n.full.startsWith(q)) title = (n.base[q.length] ?? n.full[q.length]) === " " || qw.length > 1 ? 2 : 1.7;
    else if (` ${n.full}`.includes(` ${q}`)) title = 1.2;
    else if (glued && n.full.includes(q)) title = 1.6;
    else if (qw.every((w) => base.some((x) => wordClose(w, x))) && base.every((x) => qw.some((w) => wordClose(w, x)))) title = 2.3;
    else if (qw.every((w, i) => base.some((x) => wordClose(w, x) || (i === last && w.length >= 2 && x.startsWith(w))))) title = 1.5;
    let artist = 0;
    n.artists.forEach(({ name: a, main }) => {
      const v = same(a) ? (main ? 2.5 : 2) : a.startsWith(q) ? 1.2 : has(a, q) ? 1
        : qw.length === 1 && wordsOf(a).some((x) => wordClose(q, x)) ? 1.3 : 0;
      artist = Math.max(artist, v);
    });
    const single = title > 0 && artist > 0 ? Math.max(title, artist) + 0.3 : title + artist;
    return Math.max(single, this.titleAndArtist(n, qw));
  }

  /** "believer imagine dragons", "humble kendrick": words for both. */
  private titleAndArtist(n: Names, qw: string[]): number {
    if (qw.length < 2) return 0;
    const last = qw.length - 1, base = wordsOf(n.base);
    const hit = (w: string, i: number, x: string) => wordClose(w, x) || (i === last && w.length >= 3 && x.startsWith(w));
    const typed = (x: string) => qw.some((w, i) => hit(w, i, x));
    const titleTyped = base.filter(typed).length / Math.max(base.length, 1);
    let artistTyped = 0;
    const artistWords: string[] = [];
    for (const { name } of n.artists) {
      const aw = wordsOf(name);
      artistTyped = Math.max(artistTyped, aw.every(typed) ? 1 : aw.some((x) => x.length >= 4 && typed(x)) ? 0.6 : 0);
      artistWords.push(...aw);
    }
    const full = [...wordsOf(n.full), ...wordsOf(n.album)];
    const inBase = (w: string, i: number) => base.some((x) => hit(w, i, x));
    const inArtist = (w: string, i: number) => artistWords.some((x) => hit(w, i, x));
    const missing = qw.filter((w, i) => !JOINERS.has(w) && !full.some((x) => hit(w, i, x)) && !inArtist(w, i)).length;
    const onTitle = titleTyped > 0 && qw.some((w, i) => inBase(w, i) && !inArtist(w, i));
    const onArtist = artistTyped > 0 && qw.some((w, i) => inArtist(w, i) && !inBase(w, i));
    const s = onTitle && onArtist ? (titleTyped >= 1 ? 3.4 : 1.4 + titleTyped) + 0.6 * artistTyped
      : onTitle ? (titleTyped >= 1 ? 1.4 : titleTyped) : onArtist ? artistTyped : 0;
    return Math.max(s - missing * 0.7, 0);
  }

  private wants(version: string): boolean { return this.wanted.some(([, v]) => v === version); }

  private versionScore(n: Names): number {
    // The version word is part of the name ("long live", "lofi girl").
    // A karaoke track by "Karaoke Hits Band" is still what was asked for.
    const asked = n.versions.some((v) => this.wants(v));
    const named = this.wanted.some(([w]) => has(n.base, w) || (!asked && n.artists.some((a) => has(a.name, w)))) && this.text(n, this.forms[0]) >= 2.4;
    if (this.wanted.length && !named) {
      const rest = n.versions.reduce((s, v) => (this.wants(v) ? s : s - 0.4 * penalty(v)), 0);
      return asked ? 1.6 + rest : rest - 1;
    }
    const down = this.forms[0] === n.full ? 0 : n.versions.reduce((s, v) => s + penalty(v), 0);
    return Math.max((named ? 1.6 : 0) - down, -3);
  }

  /** Higher first. `places`: where its sources listed it (see `Places`);
   *  `personal`: what the listener's library adds. */
  score(t: Track, places: Place[] = [], personal = 0): number {
    const n = this.of(t);
    const text = this.forms.reduce((best, q) => Math.max(best, this.text(n, q)), 0);
    const exact = text >= 2.4, partial = text >= 0.8;
    const theme = this.theme && !exact;
    let s = text + this.versionScore(n);
    s += Math.min(personal, theme ? 3 : exact ? 2.5 : partial ? 0.8 : 0.4);
    s += (Math.min(t.popularity ?? 0, 100) / 100) ** 1.4 * (theme ? 1.4 : partial ? 2.6 : 0.5);
    let source = 0;
    for (const [p, at] of places) source = Math.max(source, (p === "deezer" || p === "spotify" ? 1 : p === "youtube" ? 0.4 : 0) * 0.7 ** Math.min(at, 20));
    if (sources(t).length >= 2) source += 0.2;
    if (!isCatalog(t)) source -= t.source === "archive" ? 1.4 : OPEN_LIBRARIES.has(t.source) ? 0.7 : 0;
    s += source * (theme || partial ? 1 : 0.5);
    s -= videoNoise(t, this.query);
    if (t.isrc?.trim()) s += 0.2;
    if (!t.cover_url?.trim()) s -= 0.6;
    if (!t.duration_ms) s -= 0.5;
    return s;
  }

  /** `false` for podcasts and radio plays that open libraries return for any word. */
  relevant(t: Track): boolean {
    if (this.theme || !this.forms.length || !sources(t).every((p) => OPEN_LIBRARIES.has(p))) return true;
    const hay = wordsOf(`${fold(t.title)} ${fold(t.artist)} ${fold(t.album ?? "")}`), glued = hay.join("");
    return this.forms.some((q) => {
      const qw = wordsOf(q).filter((w) => !JOINERS.has(w));
      const found = qw.filter((w, i) => hay.some((x) => wordClose(w, x) || (i === qw.length - 1 && x.startsWith(w)))).length;
      return found * 3 >= qw.length * 2 || ((q.length >= 4 || unspaced(q)) && glued.includes(compact(q)));
    });
  }

  /** Best first; copies of a song once, its other versions further down.
   *  `top`: how many of the first rows are the best matches. */
  arrange(tracks: Track[], score: (t: Track) => number): { tracks: Track[]; top: number } {
    const songs = new Map<string, { detail: string; catalog: boolean; rating: string; ms: number }[]>();
    const main: Track[] = [], later: Track[] = [];
    for (const t of tracks) {
      const n = this.of(t), row = { detail: n.detail, catalog: isCatalog(t), rating: rating(t), ms: t.duration_ms ?? 0 };
      const key = `${compact(n.base)}|${songArtist(t.artist)}`;
      const known = songs.get(key) ?? [];
      // The same recording from another album or single. A long and a short
      // cut, another remix or the explicit version stay.
      if (row.catalog && known.some((k) => k.catalog && k.detail === row.detail && k.rating === row.rating
        && (!k.ms || !row.ms || Math.abs(k.ms - row.ms) <= Math.min(COPY_MS, Math.min(k.ms, row.ms) / 8)))) continue;
      // Later pages stay where they were added.
      if (!known.length || n.versions.some((v) => this.wants(v)) || score(t) === -Infinity) main.push(t);
      else later.push(t);
      known.push(row);
      songs.set(key, known);
    }
    const best = main.length ? score(main[0]) : 0;
    let close = 0;
    while (close < Math.min(TOP_MAX, main.length) && score(main[close]) >= best - TOP_GAP) close++;
    for (const t of later) {
      const sc = score(t) - VERSION_STEP;
      const at = main.findIndex((x, i) => i >= close && score(x) < sc);
      main.splice(at < 0 ? main.length : at, 0, t);
    }
    return { tracks: main, top: Math.min(Math.max(close, TOP_MIN), main.length) };
  }

  namesTitle(t: Track): boolean {
    const n = this.of(t);
    return this.forms.some((q) => q === n.full || q === n.base || compact(q) === compact(n.base));
  }

  namesArtist(name: string): boolean {
    const a = fold(name), short = withoutThe(a);
    return this.forms.some((q) => q === a || q === short || compact(q) === compact(a));
  }
}

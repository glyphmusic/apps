// Listening statistics in the browser (mirrors glyph_core::stats).
// Stored locally under `glyph.web.stats` while `config.stats.enabled` is on,
// and synced as `stats` items keyed `<install_id>:<YYYY-MM>` when signed in.
import type { StatsRange, StatsRecap, StatsSummary } from "../pages/stats/types";
import { primaryArtist, trackKey, type Track } from "./types";
import { cancelSoon, load, loadBig, remove, saveSoon } from "./web-store";
import { detectDeviceName, detectPlatform } from "./web-account";

const MAX_ARTISTS = 500;
const MAX_TRACKS = 1000;
const MAX_ALBUMS = 300;
const KEEP_MONTHS = 25;

export interface ArtistStat {
  ms: number;
  plays: number;
  /** First and last time heard this month (unix seconds, 0 = unknown). */
  first?: number;
  last?: number;
}

export interface TrackStat {
  track: Track;
  ms: number;
  plays: number;
  /** Skipped within 30 s. */
  skips?: number;
  first?: number;
  last?: number;
}

/** The device a month was counted on (one month = one device). */
export interface DeviceInfo {
  /** "phone" or "desktop". */
  kind: string;
  /** "web" here; the apps write "android", "windows", ... */
  platform: string;
  name: string;
}

/** Listening of one device over a time range. */
export interface DeviceUse {
  /** "this" for this browser, else the synced device id. */
  id: string;
  device: DeviceInfo | null;
  stats: MonthStats;
}

let thisDevice: DeviceInfo | null = null;
function deviceInfo(): DeviceInfo {
  if (!thisDevice) {
    const p = detectPlatform();
    thisDevice = { kind: p === "android" || p === "ios" ? "phone" : "desktop", platform: "web", name: detectDeviceName() };
  }
  return thisDevice;
}

export interface AlbumStat {
  name: string;
  artist: string;
  cover?: string | null;
  ms: number;
  plays: number;
}

export interface MonthStats {
  ms: number;
  plays: number;
  skips: number;
  artists: Record<string, [string, ArtistStat]>;
  tracks: Record<string, TrackStat>;
  hours: number[];
  weekdays: number[];
  days: number[];
  /** `album|artist` -> stats. */
  albums: Record<string, AlbumStat>;
  /** Listening time per source ("deezer", "local", ...). */
  sources: Record<string, number>;
  device?: DeviceInfo | null;
}

interface StatsData {
  timeline?: [number, string, string, string | null][];
  months: Record<string, MonthStats>;
  remote: Record<string, MonthStats>;
}

function emptyMonth(): MonthStats {
  return {
    ms: 0,
    plays: 0,
    skips: 0,
    artists: {},
    tracks: {},
    hours: new Array<number>(24).fill(0),
    weekdays: new Array<number>(7).fill(0),
    days: new Array<number>(31).fill(0),
    albums: {},
    sources: {},
  };
}

const num = (v: unknown) => Number(v) || 0;
/** Earliest of two times, 0 meaning unknown. */
const earliest = (a = 0, b = 0) => (!a ? b : !b ? a : Math.min(a, b));
function seen(e: { first?: number; last?: number }, at: number) {
  e.first = earliest(e.first, at);
  e.last = Math.max(e.last ?? 0, at);
}
function mergeSeen(e: { first?: number; last?: number }, o: { first?: number; last?: number }) {
  e.first = earliest(e.first, o.first);
  e.last = Math.max(e.last ?? 0, o.last ?? 0);
}
const unixNow = () => Math.floor(Date.now() / 1000);

function albumKey(track: Track): [string, string, string] | null {
  const album = track.album?.trim();
  if (!album) return null;
  const [ak, an] = creditedArtists(track.artist)[0] ?? ["", ""];
  return [`${album.toLowerCase()}|${ak}`, album, an];
}

function normalizeMonth(raw: Partial<MonthStats> | null | undefined): MonthStats {
  const m = emptyMonth();
  if (!raw || typeof raw !== "object") return m;
  m.ms = Number(raw.ms) || 0;
  m.plays = Number(raw.plays) || 0;
  m.skips = Number(raw.skips) || 0;
  if (raw.artists && typeof raw.artists === "object") {
    for (const [k, v] of Object.entries(raw.artists)) {
      if (Array.isArray(v) && v.length === 2 && typeof v[0] === "string" && v[1]) {
        m.artists[k] = [v[0], { ms: num(v[1].ms), plays: num(v[1].plays), first: num(v[1].first), last: num(v[1].last) }];
      }
    }
  }
  if (raw.tracks && typeof raw.tracks === "object") {
    for (const [k, v] of Object.entries(raw.tracks)) {
      if (v && typeof v === "object" && v.track) {
        m.tracks[k] = { track: v.track, ms: num(v.ms), plays: num(v.plays), skips: num(v.skips), first: num(v.first), last: num(v.last) };
      }
    }
  }
  if (raw.albums && typeof raw.albums === "object") {
    for (const [k, v] of Object.entries(raw.albums)) {
      if (v && typeof v === "object" && typeof v.name === "string") {
        m.albums[k] = { name: v.name, artist: String(v.artist ?? ""), cover: v.cover ?? null, ms: num(v.ms), plays: num(v.plays) };
      }
    }
  }
  if (raw.sources && typeof raw.sources === "object") {
    for (const [k, v] of Object.entries(raw.sources)) m.sources[k] = num(v);
  }
  const d = raw.device;
  if (d && typeof d === "object" && typeof d.kind === "string") {
    m.device = { kind: d.kind, platform: String(d.platform ?? ""), name: String(d.name ?? "") };
  }
  if (Array.isArray(raw.hours)) for (let i = 0; i < 24; i++) m.hours[i] = Number(raw.hours[i]) || 0;
  if (Array.isArray(raw.weekdays)) for (let i = 0; i < 7; i++) m.weekdays[i] = Number(raw.weekdays[i]) || 0;
  if (Array.isArray(raw.days)) for (let i = 0; i < 31; i++) m.days[i] = Number(raw.days[i]) || 0;
  return m;
}

function trimMonth(m: MonthStats) {
  const ak = Object.entries(m.artists);
  if (ak.length > MAX_ARTISTS) {
    ak.sort((a, b) => b[1][1].ms - a[1][1].ms);
    m.artists = Object.fromEntries(ak.slice(0, MAX_ARTISTS));
  }
  const tk = Object.entries(m.tracks);
  if (tk.length > MAX_TRACKS) {
    tk.sort((a, b) => b[1].ms - a[1].ms);
    m.tracks = Object.fromEntries(tk.slice(0, MAX_TRACKS));
  }
  const al = Object.entries(m.albums);
  if (al.length > MAX_ALBUMS) {
    al.sort((a, b) => b[1].ms - a[1].ms);
    m.albums = Object.fromEntries(al.slice(0, MAX_ALBUMS));
  }
}

function addInto(dst: MonthStats, src: MonthStats) {
  dst.ms += src.ms;
  dst.plays += src.plays;
  dst.skips += src.skips;
  for (const [k, [name, a]] of Object.entries(src.artists)) {
    const cur = dst.artists[k] ?? (dst.artists[k] = [name, { ms: 0, plays: 0 }]);
    cur[1].ms += a.ms;
    cur[1].plays += a.plays;
    mergeSeen(cur[1], a);
  }
  for (const [k, t] of Object.entries(src.tracks)) {
    const cur = dst.tracks[k];
    if (cur) {
      cur.ms += t.ms;
      cur.plays += t.plays;
      cur.skips = (cur.skips ?? 0) + (t.skips ?? 0);
      mergeSeen(cur, t);
    } else {
      dst.tracks[k] = { ...t };
    }
  }
  for (const [k, a] of Object.entries(src.albums ?? {})) {
    const cur = dst.albums[k];
    if (cur) {
      cur.ms += a.ms;
      cur.plays += a.plays;
      cur.cover ??= a.cover;
    } else {
      dst.albums[k] = { ...a };
    }
  }
  for (const [k, ms] of Object.entries(src.sources ?? {})) dst.sources[k] = (dst.sources[k] ?? 0) + ms;
  for (let i = 0; i < 24; i++) dst.hours[i] = (dst.hours[i] ?? 0) + (src.hours[i] ?? 0);
  for (let i = 0; i < 7; i++) dst.weekdays[i] = (dst.weekdays[i] ?? 0) + (src.weekdays[i] ?? 0);
  for (let i = 0; i < 31; i++) dst.days[i] = (dst.days[i] ?? 0) + (src.days[i] ?? 0);
}

function mergeMaxInto(dst: MonthStats, src: MonthStats) {
  dst.ms = Math.max(dst.ms, src.ms);
  dst.plays = Math.max(dst.plays, src.plays);
  dst.skips = Math.max(dst.skips, src.skips);
  for (const [k, [name, a]] of Object.entries(src.artists)) {
    const cur = dst.artists[k] ?? (dst.artists[k] = [name, { ms: 0, plays: 0 }]);
    cur[1].ms = Math.max(cur[1].ms, a.ms);
    cur[1].plays = Math.max(cur[1].plays, a.plays);
    mergeSeen(cur[1], a);
  }
  for (const [k, t] of Object.entries(src.tracks)) {
    const cur = dst.tracks[k];
    if (cur) {
      cur.ms = Math.max(cur.ms, t.ms);
      cur.plays = Math.max(cur.plays, t.plays);
      cur.skips = Math.max(cur.skips ?? 0, t.skips ?? 0);
      mergeSeen(cur, t);
    } else {
      dst.tracks[k] = { ...t };
    }
  }
  for (const [k, a] of Object.entries(src.albums ?? {})) {
    const cur = dst.albums[k];
    if (cur) {
      cur.ms = Math.max(cur.ms, a.ms);
      cur.plays = Math.max(cur.plays, a.plays);
    } else {
      dst.albums[k] = { ...a };
    }
  }
  for (const [k, ms] of Object.entries(src.sources ?? {})) dst.sources[k] = Math.max(dst.sources[k] ?? 0, ms);
  dst.device ??= src.device ?? null;
  for (let i = 0; i < 24; i++) dst.hours[i] = Math.max(dst.hours[i] ?? 0, src.hours[i] ?? 0);
  for (let i = 0; i < 7; i++) dst.weekdays[i] = Math.max(dst.weekdays[i] ?? 0, src.weekdays[i] ?? 0);
  for (let i = 0; i < 31; i++) dst.days[i] = Math.max(dst.days[i] ?? 0, src.days[i] ?? 0);
  trimMonth(dst);
}

function nowParts(d = new Date()) {
  const ym = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
  const hour = d.getHours();
  const weekday = (d.getDay() + 6) % 7; // Monday = 0 .. Sunday = 6
  const day = Math.max(1, Math.min(31, d.getDate())) - 1;
  return { ym, hour, weekday, day };
}

function previousMonth(ym: string): string {
  const y = Number(ym.slice(0, 4)) || 1970;
  const m = Number(ym.slice(5, 7)) || 1;
  return m <= 1 ? `${y - 1}-12` : `${y}-${String(m - 1).padStart(2, "0")}`;
}

function creditedArtists(artist: string): [string, string][] {
  const parts = artist
    .split(/,|\s+(?:&|with|x)\s+|\s+(?:feat(?:uring)?|ft)(?:\.|\s+)|;|\//i)
    .map((s) => s.trim())
    .filter(Boolean);
  const list = parts.length ? parts.slice(0, 3) : [primaryArtist(artist)].filter(Boolean);
  const out: [string, string][] = [];
  const seen = new Set<string>();
  for (const name of list) {
    const k = name.toLowerCase();
    if (k && !seen.has(k)) {
      seen.add(k);
      out.push([k, name]);
    }
  }
  return out;
}

export class WebStats {
  /** Counted plays on this browser. Not part of the synced month records. */
  private timeline: NonNullable<StatsData["timeline"]> = [];
  private cleared = false;
  private months: Record<string, MonthStats> = {};
  private remote: Record<string, MonthStats> = {};
  private onChange?: () => void;

  constructor(onChange?: () => void) {
    this.onChange = onChange;
    const raw = load<StatsData>("stats");
    if (raw) this.take(raw);
    // Too big for localStorage: the IndexedDB mirror has it.
    else void loadBig<StatsData>("stats").then((r) => { if (r && !this.cleared) { this.take(r); this.onChange?.(); } });
  }

  private take(raw: StatsData) {
    if (Array.isArray(raw.timeline)) this.timeline = [...this.timeline, ...raw.timeline].slice(0, 500);
    // Months counted since startup (before IndexedDB answered) stay; saved ones fill the rest.
    if (raw.months) {
      for (const [k, v] of Object.entries(raw.months)) if (!this.months[k]) this.months[k] = normalizeMonth(v);
    }
    if (raw.remote) {
      for (const [k, v] of Object.entries(raw.remote)) if (!this.remote[k]) this.remote[k] = normalizeMonth(v);
    }
  }

  private persist(notify = true) {
    saveSoon("stats", () => ({ months: this.months, remote: this.remote, timeline: this.timeline }), 1500);
    if (notify) this.onChange?.();
  }

  private monthMut(ym: string): MonthStats {
    let m = this.months[ym];
    if (!m) {
      m = emptyMonth();
      this.months[ym] = m;
      const keys = Object.keys(this.months).sort();
      while (keys.length > KEEP_MONTHS) {
        const drop = keys.shift()!;
        delete this.months[drop];
      }
    }
    return m;
  }

  isEmpty(): boolean {
    return Object.keys(this.months).length === 0 && Object.keys(this.remote).length === 0;
  }

  ownMonths(): Record<string, MonthStats> {
    return JSON.parse(JSON.stringify(this.months));
  }

  mergeGuestMonths(guest: Record<string, MonthStats>) {
    for (const [ym, gm] of Object.entries(guest)) {
      const m = this.monthMut(ym);
      addInto(m, normalizeMonth(gm));
      trimMonth(m);
    }
    this.persist();
  }

  clear() {
    this.cleared = true;
    cancelSoon("stats");
    this.timeline = [];
    this.months = {};
    this.remote = {};
    remove("stats");
  }

  addTime(track: Track, ms: number) {
    const add = Math.round(ms);
    if (add <= 0) return;
    const { ym, hour, weekday, day } = nowParts();
    const m = this.monthMut(ym);
    m.device ??= deviceInfo();
    m.ms += add;
    m.hours[hour] = (m.hours[hour] ?? 0) + add;
    m.weekdays[weekday] = (m.weekdays[weekday] ?? 0) + add;
    m.days[day] = (m.days[day] ?? 0) + add;
    const at = unixNow();
    for (const [ak, display] of creditedArtists(track.artist)) {
      const e = m.artists[ak] ?? (m.artists[ak] = [display, { ms: 0, plays: 0 }]);
      e[1].ms += add;
      seen(e[1], at);
    }
    const tk = trackKey(track);
    if (tk) {
      const t = m.tracks[tk] ?? (m.tracks[tk] = { track, ms: 0, plays: 0 });
      t.ms += add;
      seen(t, at);
    }
    const ak = albumKey(track);
    if (ak) {
      const a = m.albums[ak[0]] ?? (m.albums[ak[0]] = { name: ak[1], artist: ak[2], cover: track.cover_url ?? null, ms: 0, plays: 0 });
      a.ms += add;
      a.cover ??= track.cover_url ?? null;
    }
    const src = String(track.source ?? "");
    m.sources[src] = (m.sources[src] ?? 0) + add;
    trimMonth(m);
    this.persist();
  }

  addPlay(track: Track, accountId: string | null = null) {
    const { ym } = nowParts();
    const m = this.monthMut(ym);
    m.plays += 1;
    const at = unixNow();
    for (const [ak, display] of creditedArtists(track.artist)) {
      const e = m.artists[ak] ?? (m.artists[ak] = [display, { ms: 0, plays: 0 }]);
      e[1].plays += 1;
      seen(e[1], at);
    }
    const tk = trackKey(track);
    if (tk) {
      this.timeline.unshift([at, ym, tk, accountId]);
      this.timeline.length = Math.min(this.timeline.length, 500);
      const t = m.tracks[tk] ?? (m.tracks[tk] = { track, ms: 0, plays: 0 });
      t.plays += 1;
      seen(t, at);
    }
    const ak = albumKey(track);
    if (ak) {
      const a = m.albums[ak[0]] ?? (m.albums[ak[0]] = { name: ak[1], artist: ak[2], cover: track.cover_url ?? null, ms: 0, plays: 0 });
      a.plays += 1;
    }
    trimMonth(m);
    this.persist();
  }

  /** A song skipped within 30 s (counted per song only if it is already in
   *  this month's list, so skips alone never fill it). */
  addSkip(track?: Track | null) {
    const { ym } = nowParts();
    const m = this.monthMut(ym);
    m.skips += 1;
    const tk = track ? trackKey(track) : "";
    const t = tk ? m.tracks[tk] : undefined;
    if (t) t.skips = (t.skips ?? 0) + 1;
    this.persist();
  }

  /** Listening per device for months starting with `prefix` ("2026",
   *  "2026-10", "" = all), most listened first. */
  byDevice(prefix: string): DeviceUse[] {
    const out = new Map<string, DeviceUse>();
    const add = (id: string, ym: string, s: MonthStats) => {
      if (!ym.startsWith(prefix)) return;
      let e = out.get(id);
      if (!e) out.set(id, (e = { id, device: null, stats: emptyMonth() }));
      addInto(e.stats, s);
      if (s.device) e.device = s.device;
    };
    for (const [ym, s] of Object.entries(this.months)) add("this", ym, s);
    for (const [k, s] of Object.entries(this.remote)) {
      const i = k.lastIndexOf(":");
      if (i > 0) add(k.slice(0, i), k.slice(i + 1), s);
    }
    return [...out.values()].sort((a, b) => b.stats.ms - a.stats.ms);
  }

  /** Sync items for this browser install (`<install_id>:<YYYY-MM>`). */
  syncItems(device: string): [string, MonthStats][] {
    return Object.entries(this.months).map(([ym, m]) => [`${device}:${ym}`, m]);
  }

  /** Apply a synced `stats` item from the account. */
  applyRemote(device: string, key: string, value: unknown | null): boolean {
    const prefix = `${device}:`;
    if (key.startsWith(prefix)) {
      const ym = key.slice(prefix.length);
      if (ym.length === 7 && value && typeof value === "object") {
        const m = this.monthMut(ym);
        mergeMaxInto(m, normalizeMonth(value as Partial<MonthStats>));
        this.persist(false);
      }
      return false;
    }
    if (value == null) {
      if (key in this.remote) {
        delete this.remote[key];
        this.persist(false);
        return true;
      }
      return false;
    }
    const next = normalizeMonth(value as Partial<MonthStats>);
    const prev = this.remote[key];
    const changed = JSON.stringify(prev) !== JSON.stringify(next);
    this.remote[key] = next;
    if (changed) this.persist(false);
    return changed;
  }

  private combinedByMonth(): Map<string, MonthStats> {
    const map = new Map<string, MonthStats>();
    const add = (ym: string, s: MonthStats) => {
      if (ym.length !== 7) return;
      let dst = map.get(ym);
      if (!dst) {
        dst = emptyMonth();
        map.set(ym, dst);
      }
      addInto(dst, s);
    };
    for (const [ym, s] of Object.entries(this.months)) add(ym, s);
    for (const [k, s] of Object.entries(this.remote)) {
      const idx = k.lastIndexOf(":");
      if (idx >= 0) add(k.slice(idx + 1), s);
    }
    return new Map([...map.entries()].sort((a, b) => a[0].localeCompare(b[0])));
  }

  insights(timeline: boolean, accountId: string | null = null) {
    if (timeline) return this.timeline.flatMap(([at, ym, key, owner]) => {
      if (owner !== accountId) return [];
      const track = this.months[ym]?.tracks[key]?.track;
      return track ? [{ at, track }] : [];
    });
    const now = unixNow();
    const songs = new Map<string, { track: Track; plays: number; recent: number; last: number }>();
    const months = [];
    for (const [month, m] of this.combinedByMonth()) {
      if (m.ms > 0) {
        const artists = Object.values(m.artists)
          .sort((a, b) => b[1].ms - a[1].ms || a[0].localeCompare(b[0]))
          .slice(0, 30).map(([name, s]): [string, number] => [name, s.ms]);
        months.unshift({ month, artists });
      }
      for (const [key, s] of Object.entries(m.tracks)) {
        const row = songs.get(key) ?? { track: s.track, plays: 0, recent: 0, last: 0 };
        row.plays += s.plays;
        row.last = Math.max(row.last, s.last ?? 0);
        if ((s.last ?? 0) >= now - 7 * 86400) row.recent += s.plays;
        songs.set(key, row);
      }
    }
    const ranked = (key: "plays" | "recent") => [...songs.values()]
      .filter((s) => key === "recent" ? s.recent >= 2 : s.plays >= 3 && s.last > 0 && s.last <= now - 30 * 86400)
      .sort((a, b) => b[key] - a[key] || b.last - a.last || a.track.title.localeCompare(b.track.title))
      .slice(0, 48).map((s) => s.track);
    // Songs played late at night (22 to 5 o'clock), newest first like the timeline.
    const night = new Map<string, Track>();
    for (const [at, ym, key, owner] of this.timeline) {
      if (night.size >= 48) break;
      if (owner !== accountId || night.has(key)) continue;
      const hour = new Date(at * 1000).getHours();
      const track = hour >= 22 || hour < 5 ? this.months[ym]?.tracks[key]?.track : undefined;
      if (track) night.set(key, track);
    }
    return { months: months.slice(0, 12), current: ranked("recent"), dormant: ranked("plays"), night: [...night.values()] };
  }

  private formatLists(m: MonthStats) {
    const top_tracks = Object.values(m.tracks)
      .filter((t) => t.ms > 0 || t.plays > 0)
      .sort((a, b) => b.ms - a.ms || b.plays - a.plays)
      .slice(0, 50)
      .map((t) => ({ track: t.track, plays: t.plays, ms: t.ms }));

    const top_artists = Object.values(m.artists)
      .filter(([, a]) => a.ms > 0 || a.plays > 0)
      .sort((a, b) => b[1].ms - a[1].ms || b[1].plays - a[1].plays)
      .slice(0, 50)
      .map(([name, a]) => {
        const seed = top_tracks.find((t) => t.track.artist.toLowerCase().includes(name.toLowerCase()))?.track ?? null;
        return { name, ms: a.ms, plays: a.plays, track: seed };
      });

    return { top_artists, top_tracks };
  }

  summary(range: StatsRange): StatsSummary {
    const { ym: cur } = nowParts();
    const last = previousMonth(cur);
    const yearPrefix = cur.slice(0, 4);
    const wanted = (ym: string) =>
      range === "month"
        ? ym === cur
        : range === "last_month"
          ? ym === last
          : range === "year"
            ? ym.startsWith(yearPrefix)
            : true;

    const byMonth = this.combinedByMonth();
    const tot = emptyMonth();
    let active_days = 0;
    for (const [ym, ms] of byMonth.entries()) {
      if (wanted(ym)) {
        addInto(tot, ms);
        active_days += ms.days.filter((d) => d > 0).length;
      }
    }

    const months = [...byMonth.entries()].map(([month, m]) => ({ month, ms: m.ms }));
    const yearsSet = new Set<string>();
    for (const { month, ms } of months) {
      if (ms > 0) yearsSet.add(month.slice(0, 4));
    }
    const years = [...yearsSet].sort().reverse();
    const { top_artists, top_tracks } = this.formatLists(tot);

    return {
      range,
      ms: tot.ms,
      plays: tot.plays,
      skips: tot.skips,
      artists: Object.keys(tot.artists).length,
      songs: Object.keys(tot.tracks).length,
      active_days,
      top_artists,
      top_tracks,
      hours: tot.hours,
      weekdays: tot.weekdays,
      months,
      years,
    };
  }

  recap(year: string): StatsRecap {
    const byMonth = this.combinedByMonth();
    const tot = emptyMonth();
    const months: { month: string; ms: number }[] = [];
    for (const [ym, ms] of byMonth.entries()) {
      if (ym.startsWith(year)) {
        addInto(tot, ms);
        months.push({ month: ym, ms: ms.ms });
      }
    }
    const { top_artists, top_tracks } = this.formatLists(tot);
    return {
      year,
      ms: tot.ms,
      plays: tot.plays,
      artists: Object.keys(tot.artists).length,
      songs: Object.keys(tot.tracks).length,
      top_artists,
      top_tracks,
      hours: tot.hours,
      weekdays: tot.weekdays,
      months,
    };
  }
}

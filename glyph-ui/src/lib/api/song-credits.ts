import { primaryArtist, type Track } from "./types";
import { trackPeople } from "../state/artist-cache";

export const sections = {
  artists: ["main", "featured"],
  writing: ["writer", "composer", "lyricist", "arranger"],
  production: ["producer", "co_producer", "additional_producer", "recording", "engineer", "mix", "mastering", "remixer"],
  performance: ["vocal", "backing", "instrument", "programming", "performer", "conductor"],
} as const;
export type Role = (typeof sections)[keyof typeof sections][number];
export interface Credit { name: string; roles: Role[]; portraitName?: string }
export interface SongCredits { people: Credit[]; musicBrainz: boolean }

interface Relation {
  type: string;
  artist?: { name: string };
  "target-credit"?: string;
  attributes?: string[];
  work?: { relations?: Relation[] };
}
interface Recording {
  id: string;
  title: string;
  length?: number;
  isrcs?: string[];
  releases?: unknown[];
  disambiguation?: string;
  "artist-credit"?: { name: string; artist: { name: string } }[];
  relations?: Relation[];
}

const relations = new Set<string>([...sections.writing, ...sections.production, ...sections.performance]);

export function songCredits(track: Track, recording?: Recording): SongCredits {
  const people = new Map<string, Credit>();
  function add(name: string, role: Role, portraitName?: string) {
    name = name.trim();
    if (!name) return;
    const key = name.toLowerCase();
    const person: Credit = people.get(key) ?? { name, roles: [] };
    if (portraitName && portraitName.toLowerCase() !== key) person.portraitName = portraitName;
    if (!person.roles.includes(role)) person.roles.push(role);
    people.set(key, person);
  }
  const artists = recording?.["artist-credit"] ?? [];
  // Keep a structured band name intact even if it contains a comma or ampersand.
  const lead = artists[0]?.name;
  const intact = lead && normalize(lead) === normalize(track.artist);
  if (intact) add(lead, "main");
  for (const p of trackPeople(intact ? { ...track, artist: "" } : track)) {
    add(p.name, p.main ? "main" : "featured");
  }
  for (const [i, artist] of artists.entries()) {
    if (i === 0 && people.size) continue;
    add(artist.name, i === 0 ? "main" : "featured");
  }
  function credit(r: Relation) {
    if (!r.artist || !relations.has(r.type)) return;
    let role = r.type as Role;
    if (role === "producer" && r.attributes?.includes("co")) role = "co_producer";
    if (role === "producer" && r.attributes?.includes("additional")) role = "additional_producer";
    if (role === "vocal" && r.attributes?.includes("background vocals")) role = "backing";
    // A work can credit the songwriter by legal name and the recording by stage name.
    add(r["target-credit"]?.trim() || r.artist.name, role, r.artist.name);
  }
  const links = recording?.relations ?? [];
  for (const link of links) {
    if (link.type === "performance") link.work?.relations?.forEach(credit);
  }
  links.forEach(credit);
  return { people: [...people.values()], musicBrainz: !!recording };
}

const mbid = /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i;
const normalize = (s: string) => s.normalize("NFKC").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();
const title = (s: string) => s.replace(/[([]\s*(?:feat\.?|ft\.?|featuring|with)\s+[^)\]]+[)\]]/gi, "").trim();
const quote = (s: string) => '"' + s.replace(/["\\]/g, " ") + '"';

// Keep different cuts apart, even when a search returns a live version or DJ mix first.
function choose(track: Track, results: Recording[], isrc: string) {
  const artist = normalize(primaryArtist(track.artist));
  const fullArtist = normalize(track.artist);
  const name = normalize(title(track.title));
  let best: Recording | undefined;
  let score = -Infinity;
  for (const r of results) {
    const lead = r["artist-credit"]?.[0];
    if (!lead || !mbid.test(r.id)) continue;
    const exact = !!isrc && r.isrcs?.includes(isrc);
    const delta = track.duration_ms && r.length ? Math.abs(track.duration_ms - r.length) : null;
    if (!exact && (normalize(title(r.title)) !== name ||
        ![lead.name, lead.artist.name].some(n => [artist, fullArtist].includes(normalize(n))) ||
        (delta !== null && delta > 5000) || /DJ.mix/i.test(r.disambiguation ?? ""))) continue;
    // An ISRC can be shared by several entries, even a radio edit. Prefer the
    // closest second, then the best documented entry over a one-off import.
    const seconds = Math.round((delta ?? 6000) / 1000);
    const rank = (exact ? 100 : 0) - Math.min(60, seconds) + Math.min(0.9, Math.log2(1 + (r.releases?.length ?? 0)) / 10);
    if (rank > score) { best = r; score = rank; }
  }
  return best;
}

// Share the MusicBrainz request interval across skips and repeated player opens.
let nextRequest = 0;
async function request<T>(path: string, params: Record<string, string>, signal: AbortSignal): Promise<T> {
  const url = "https://musicbrainz.org/ws/2/" + path + "?" + new URLSearchParams({ fmt: "json", ...params });
  for (let attempt = 0; ; attempt++) {
    while (Date.now() < nextRequest) {
      await new Promise(resolve => setTimeout(resolve, nextRequest - Date.now()));
      signal.throwIfAborted();
    }
    nextRequest = Date.now() + 1100;
    const res = await fetch(url, { signal, credentials: "omit" });
    if (res.status === 503 && attempt < 2) {
      nextRequest = Math.max(nextRequest, Date.now() + 1500 * (attempt + 1));
      continue;
    }
    if (!res.ok) throw new Error(String(res.status));
    return res.json();
  }
}

const cache = new Map<string, SongCredits>();
export function creditKey(track: Track) {
  return JSON.stringify([track.source, track.id, track.external_ids?.musicbrainz, track.isrc, track.title, track.artist, track.duration_ms]);
}

export async function lookupCredits(track: Track, signal: AbortSignal) {
  const key = creditKey(track);
  const cached = cache.get(key);
  if (cached) return cached;
  let id = track.source === "musicbrainz" ? track.id : track.external_ids?.musicbrainz;
  // Imports also use the MusicBrainz provider, with local, non-MBID identifiers.
  if (!id || !mbid.test(id)) {
    const artist = primaryArtist(track.artist);
    const name = title(track.title);
    if (!artist.trim() || !name) return;
    const code = track.isrc?.replace(/-/g, "").toUpperCase() ?? "";
    const isrc = /^[A-Z]{2}[A-Z0-9]{3}\d{7}$/.test(code) ? code : "";
    const query = "recording:" + quote(name) + " AND artist:" + quote(artist);
    const result = await request<{ recordings: Recording[] }>("recording", {
      query: isrc ? "isrc:" + isrc + " OR (" + query + ")" : query, limit: "25",
    }, signal);
    id = choose(track, result.recordings, isrc)?.id;
  }
  const recording = id ? await request<Recording>("recording/" + id, {
    inc: "artist-credits artist-rels work-rels work-level-rels",
  }, signal) : undefined;
  const credits = songCredits(track, recording);
  if (cache.size >= 100) cache.delete(cache.keys().next().value!);
  cache.set(key, credits);
  return credits;
}

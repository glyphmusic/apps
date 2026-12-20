import { SvelteMap } from "svelte/reactivity";
import { backend } from "../api/backend";
import { deezerLead, splitArtists, type Track } from "../api/types";
import { observeArtwork } from "../components/artwork";
import { netDown } from "../net.svelte";
import { titleFeatures } from "./artist-cache";

// Keep display metadata separate from the keys of saved tracks and downloads.
const CACHE_KEY = "glyph.track-artists.v1";
const lines = new SvelteMap<number, string>();
let generation = 0;
let saveTimer: ReturnType<typeof setTimeout> | undefined;
try {
  const saved = typeof localStorage !== "undefined" && localStorage.getItem(CACHE_KEY);
  if (saved) {
    for (const [id, line] of JSON.parse(saved).slice(-3000)) {
      if (Number.isSafeInteger(id) && typeof line === "string") lines.set(id, line);
    }
  }
} catch { /* Missing or unreadable cache. */ }

export function clearTrackArtists() {
  generation++;
  pending.clear();
  clearTimeout(saveTimer);
  lines.clear();
  try { localStorage.removeItem(CACHE_KEY); } catch { /* Memory only. */ }
}

const pending = new Map<number, number>();
const loading = new Set<number>();
let timer: ReturnType<typeof setTimeout> | undefined;

function deezerId(track: Track): number {
  const raw = track.source === "deezer" ? track.id : track.external_ids?.deezer;
  const id = Number(raw);
  return Number.isSafeInteger(id) && id > 0 && String(id) === raw ? id : 0;
}

function remember(id: number, line: string) {
  if (!id || !line.trim()) return;
  if (lines.size >= 3000 && !lines.has(id)) lines.delete(lines.keys().next().value!);
  if (lines.get(id) === line) return;
  lines.set(id, line);
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    try { localStorage.setItem(CACHE_KEY, JSON.stringify([...lines])); } catch { /* Memory only. */ }
  }, 800);
}

export function rememberArtists(tracks: Track[]) {
  for (const track of tracks) {
    if (track.source === "deezer" && deezerLead(track.artist) !== track.artist) remember(deezerId(track), track.artist);
  }
}

export function artistLine(track: Track): string {
  const id = deezerId(track);
  const known = id && lines.get(id);
  let line = track.artist;
  // Only extend a matching credit. Merged providers may name a different uploader.
  if (known && known.length > line.length && known.toLowerCase().startsWith(line.trim().toLowerCase() + ", ")) {
    line = line.trim() + known.slice(line.trim().length);
  }
  if (!track.title.includes("(") && !track.title.includes("[")) return line;
  const features = titleFeatures(track.title);
  if (!features.length) return line;
  const seen = new Set(splitArtists(line).map(name => name.toLowerCase()));
  return [line, ...features.filter(name => !seen.has(name.toLowerCase()))].filter(Boolean).join(", ");
}

export function resumeTrackArtists() {
  if (!timer && !loading.size && pending.size) timer = setTimeout(flush, 150);
}

async function flush() {
  timer = undefined;
  if (netDown() || backend().kind === "demo") return;
  const ids = [...pending.keys()].filter(id => !lines.has(id)).slice(0, 8);
  if (!ids.length) return;
  for (const id of ids) {
    pending.delete(id);
    loading.add(id);
  }
  const started = generation;
  try {
    const result = await backend().call<Record<string, string>>("track_artists", { ids });
    if (generation !== started) return;
    for (const id of ids) {
      const line = result?.[id];
      if (typeof line === "string" && !lines.has(id)) remember(id, line);
    }
  } catch { /* Older servers and offline clients keep the supplied artist. */ }
  finally {
    loading.clear();
    resumeTrackArtists();
  }
}

/** Do not fan out requests for a whole library or rows scrolled past quickly. */
export function watchArtists(node: HTMLElement, track: Track | null | undefined) {
  let release: (() => void) | undefined;
  function update(next: Track | null | undefined) {
    release?.();
    release = undefined;
    if (!next) return;
    const id = deezerId(next);
    if (!id) return;
    if (deezerLead(next.artist) !== next.artist) {
      rememberArtists([next]);
      return;
    }
    if (lines.has(id) || loading.has(id)) return;
    let queued = false;
    const cancel = () => {
      if (!queued) return;
      queued = false;
      const count = pending.get(id) ?? 0;
      if (count > 1) pending.set(id, count - 1);
      else pending.delete(id);
    };
    const stop = observeArtwork(node, visible => {
      if (!visible) return cancel();
      if (queued || lines.has(id) || loading.has(id)) return;
      queued = true;
      pending.set(id, (pending.get(id) ?? 0) + 1);
      resumeTrackArtists();
    });
    release = () => { stop(); cancel(); };
  }
  update(track);
  return { update, destroy: () => release?.() };
}

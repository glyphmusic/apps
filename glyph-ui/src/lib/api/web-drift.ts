import { audioSimilarity } from "../audio-intelligence.svelte";
import { primaryArtist, rating, trackKey, type Library, type QueueState, type Track } from "./types";
import { excludedKeys, GENRE_MOODS, lookupBuiltinGenres, type LocalTasteStore } from "./web-taste";
import { norm } from "./web-tracks";

const artist = (t: Track) => norm(primaryArtist(t.artist));

/** Undo belongs to one queue and one playback generation. Old toasts
 * cannot overwrite newer edits, account changes or subsequent clears. */
export class QueueUndo {
  private token = 0;
  private undo?: { queue: QueueState; token: number; gen: number; items: Track[]; user: number };
  clear(queue: QueueState, gen: number) {
    const at = (queue.index ?? -1) + 1;
    if (at >= queue.items.length) return;
    const token = ++this.token;
    this.undo = { queue, items: queue.items, user: queue.user, token, gen };
    queue.items = queue.items.slice(0, at);
    queue.user = 0;
    setTimeout(() => { if (this.undo?.token === token) this.undo = undefined; }, 20_000);
    return token;
  }
  restore(queue: QueueState, gen: number, token: number) {
    const u = this.undo;
    if (!u || u.token !== token || u.queue !== queue || u.gen !== gen || queue.items.length !== (queue.index ?? -1) + 1) return false;
    queue.items = u.items;
    queue.user = u.user;
    this.undo = undefined;
    return true;
  }
}

const tags = (t: Track, store: LocalTasteStore) => {
  const key = artist(t);
  const meta = store.artist_tags[key];
  const genres = meta?.genres?.length ? meta.genres : lookupBuiltinGenres(key);
  const moods = meta?.moods?.length ? meta.moods : genres.flatMap((g) => GENRE_MOODS[g] ?? []);
  return new Set([...genres, ...moods].map(norm));
};

/** Deal once so advance and preload follow the visible play order. */
export function smartOrder(tracks: Track[], library: Library, store: LocalTasteStore): Track[] {
  const recent = new Set(library.recent.slice(0, 40).flatMap((r) => r.kind === "song" ? [trackKey(r.track)] : []));
  const seen = new Set<string>();
  const groups = new Map<string, Track[]>();
  for (const t of tracks) {
    const key = artist(t);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key)!.push(t);
  }
  const slots = [...groups].flatMap(([key, group]) => {
    const start = Math.random(), vibe = tags(group[0], store);
    return group.map((t, i) => {
      const k = trackKey(t);
      const tier = (recent.has(k) ? 1 : 0) + (seen.has(k) ? 2 : 0);
      seen.add(k);
      return { t, key, vibe, tier, at: tier * 2 + (start + i + Math.random() * 0.15) / group.length };
    });
  }).sort((a, b) => a.at - b.at);
  for (let i = 1; i < slots.length; i++) {
    const prev = slots[i - 1];
    let best = i, score = -Infinity;
    for (let j = i; j < Math.min(i + 4, slots.length) && slots[i].tier === slots[j].tier; j++) {
      const { key, t, vibe } = slots[j];
      const mood = [...vibe].some((tag) => prev.vibe.has(tag)) ? 0.35 : 0;
      const fit = (audioSimilarity(prev.t, t) ?? 0.5) + mood - (key === prev.key ? 2 : 0) - 0.08 * (j - i);
      if (fit > score) { score = fit; best = j; }
    }
    [slots[i], slots[best]] = [slots[best], slots[i]];
  }
  return slots.map((s) => s.t);
}

export type DriftMode = "auto" | "stay" | "switch" | "deep" | "surprise";
export class WebDrift {
  mode: DriftMode = "auto";
  private generated = new WeakSet<Track>();
  private avoid = new Set<string>();
  private reserve: Track[] = [];
  private skips = 0;
  constructor(readonly queue: QueueState, public anchor: Track) {}

  isPick(track: Track): boolean {
    const key = trackKey(track);
    return this.queue.items.some(item => this.generated.has(item) && trackKey(item) === key);
  }

  observe(current: Track, skipped: boolean): boolean {
    if (!this.generated.has(current)) return false;
    if (skipped) {
      this.avoid.add(artist(current));
      if (++this.skips >= 2) { this.skips = 0; return true; }
    } else {
      this.skips = 0;
      if (this.mode !== "stay") this.anchor = current;
    }
    return false;
  }

  private pick(pool: Track[], mode: DriftMode, count: number, lib: Library, store: LocalTasteStore, hide: boolean, replace: Set<number>) {
    const blocked = excludedKeys(store);
    this.queue.items.forEach((t, i) => { if (!replace.has(i)) blocked.add(trackKey(t)); });
    const hidden = new Set((lib.hidden_artists ?? []).map(norm));
    const anchor = tags(this.anchor, store);
    const near = new Set((store.artist_tags[artist(this.anchor)]?.similar ?? []).map(norm));
    const options = [...pool, ...this.reserve, ...lib.liked.slice(0, 300)];
    for (const list of lib.playlists) {
      if (options.length >= 800) break;
      options.push(...list.tracks.slice(0, 800 - options.length));
    }
    const scores: { t: Track; a: string; score: number }[] = [];
    for (const [i, t] of options.entries()) {
      const k = trackKey(t), a = artist(t);
      if (blocked.has(k) || this.avoid.has(a) || hidden.has(a) || (hide && rating(t) !== "clean")) continue;
      blocked.add(k);
      const own = tags(t, store);
      const shared = [...own].filter((tag) => anchor.has(tag)).length;
      const fit = shared / Math.max(1, own.size) + (near.has(a) ? 0.45 : 0) + (audioSimilarity(this.anchor, t) ?? 0.5) - 0.5;
      const novel = 1 / (1 + (store.artist_plays[a] ?? 0));
      const rare = 1 - (t.popularity ?? 50) / 100;
      const score = 1 / (1 + i * 0.05) + ({
        auto: 1.6 * fit + 0.25 * novel,
        stay: 3.2 * fit,
        deep: 3 * fit + 1.6 * rare + novel,
        switch: -3 * fit + 0.7 * novel,
        surprise: 1 - Math.abs(fit - 0.32) + 1.4 * novel + rare + Math.random(),
      })[mode];
      scores.push({ t, a, score });
    }
    scores.sort((a, b) => b.score - a.score);
    const picked: Track[] = [];
    const uses = new Map<string, number>();
    let prev = artist(this.anchor);
    for (const { t, a } of scores) {
      if (a === prev || (uses.get(a) ?? 0) >= 2) continue;
      picked.push(t);
      uses.set(a, (uses.get(a) ?? 0) + 1);
      prev = a;
      if (picked.length >= count) break;
    }
    if (!picked.length && scores.length) picked.push(scores[0].t);
    for (const t of picked) this.generated.add(t);
    this.reserve = scores.filter(({ t }) => !this.generated.has(t)).slice(0, 80).map(({ t }) => t);
    return picked;
  }

  refill(tracks: Track[], lib: Library, store: LocalTasteStore, hide: boolean) {
    return this.pick(tracks, this.mode, 8, lib, store, hide, new Set());
  }

  steer(mode: DriftMode, lib: Library, store: LocalTasteStore, hide: boolean, automatic = false): DriftMode | null {
    const q = this.queue;
    if (q.index == null) return null;
    const slots: number[] = [];
    for (let i = q.index + 1 + q.user; i < q.items.length; i++) {
      if (this.generated.has(q.items[i])) slots.push(i);
      if (slots.length === 8) break;
    }
    if (!slots.length) return null;
    const anchor = this.anchor;
    if (!automatic && (mode === "stay" || mode === "deep")) this.anchor = q.items[q.index];
    const surprise = mode === "surprise";
    const picked = this.pick(slots.map((i) => q.items[i]), mode, surprise ? 1 : slots.length,
      lib, store, hide, new Set(surprise ? [] : slots));
    if (!picked.length) { this.anchor = anchor; return null; }
    if (mode === "switch") {
      this.anchor = picked[0];
      this.mode = "auto";
    } else if (!surprise) this.mode = mode;
    if (surprise) q.items[slots[0]] = picked[0];
    else for (let i = slots.length - 1; i >= 0; i--) {
      if (picked[i]) q.items[slots[i]] = picked[i];
      else q.items.splice(slots[i], 1);
    }
    return this.mode;
  }
}

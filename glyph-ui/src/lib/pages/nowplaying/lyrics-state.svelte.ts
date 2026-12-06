// app/lyrics.rs for the UI: other versions of the lyrics of the playing
// song (wrong lyrics: pick the right ones; the backend keeps the choice),
// and the timing offset (ms, saved per song). Reset whenever the song changes.
import { app } from "../../state.svelte";
import { backend } from "../../api/backend";
import type { Lyrics } from "../../api/types";

export const lyr = $state<{ key: string | null; alts: Lyrics[]; loading: boolean; loaded: boolean; error: string | null; editing: boolean; saving: boolean }>({ key: null, alts: [], loading: false, loaded: false, error: null, editing: false, saving: false });

/** Starts over for the song whose lyrics are in `app.lyrics`. */
export function syncKey() {
  if (lyr.key === app.lyrics.key) return;
  lyr.key = app.lyrics.key; lyr.alts = []; lyr.loading = false; lyr.loaded = false; lyr.error = null; lyr.editing = false; lyr.saving = false;
}

const same = (a: Lyrics, b: Lyrics) => a.source === b.source && a.synced === b.synced && !!a.word_synced === !!b.word_synced && a.lines.length === b.lines.length && a.lines[0]?.text === b.lines[0]?.text;

function lyricsTier(x: Lyrics): number {
  const apple = x.source === "Apple Music";
  if (apple && x.word_synced) return 4;
  if (x.word_synced) return 3;
  if (apple && x.synced) return 2;
  if (x.synced) return 1;
  return 0;
}

export async function loadAlternatives() {
  const cur = app.player.current, key = app.lyrics.key;
  if (!cur || !key || lyr.loading || lyr.loaded) return;
  lyr.loading = true;
  try {
    const r = [
      ...((await backend().call<Lyrics[]>("lyrics_alternatives", { track: cur })) ?? []),
      ...((await backend().call<Lyrics[] | undefined>("plugin_lyrics", { key })) ?? []),
    ];
    if (lyr.key !== key) return;
    r.sort((a, b) => lyricsTier(b) - lyricsTier(a) || (b.score ?? 0) - (a.score ?? 0));
    const shown = app.lyrics.lyrics;
    // What is shown now stays one of the choices (first if unknown).
    lyr.alts = shown && !r.some((a) => same(a, shown)) ? [$state.snapshot(shown) as Lyrics, ...r] : r;
    lyr.loaded = true;
  } finally {
    if (lyr.key === key) lyr.loading = false;
  }
}

export function altIndex(): number | null {
  const cur = app.lyrics.lyrics;
  if (!cur) return null;
  const i = lyr.alts.findIndex((a) => same(a, cur));
  return i < 0 ? null : i;
}

export function pick(i: number) {
  const l = lyr.alts[i], cur = app.player.current;
  if (!l || !cur) return;
  backend().call("lyrics_pick", { track: cur, lyrics: $state.snapshot(l) });
  app.lyrics = { ...app.lyrics, lyrics: $state.snapshot(l) as Lyrics };
  lyr.error = null;
}

export function cycle(step: number) {
  if (!lyr.loaded) return void loadAlternatives();
  const n = lyr.alts.length;
  if (n < 2) return;
  pick((((altIndex() ?? 0) + step) % n + n) % n);
}

export const offset = () => app.lyrics.lyrics?.offset_ms ?? 0;

export function setOffset(ms: number) {
  const cur = app.player.current;
  if (!cur || !app.lyrics.lyrics) return;
  app.lyrics.lyrics.offset_ms = ms;
  backend().call("lyrics_offset", { track: cur, offset_ms: ms });
}
export const shiftOffset = (d: number) => setOffset(offset() + d);

export function formatLrcTime(ms: number): string {
  const clamped = Math.max(0, Math.round(ms));
  const mins = Math.floor(clamped / 60000);
  const secs = Math.floor((clamped % 60000) / 1000);
  const cs = Math.floor((clamped % 1000) / 10);
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}.${String(cs).padStart(2, "0")}`;
}

export function lyricsToLrc(l: Lyrics | null | undefined): string {
  if (!l?.lines?.length) return "";
  if (!l.synced) return l.lines.map((x) => x.text).join("\n");
  return l.lines
    .map((line) => {
      if (line.time_ms == null) return line.text;
      const prefix = `[${formatLrcTime(line.time_ms)}]`;
      if (line.words?.length) {
        const body = line.words.map((w) => `<${formatLrcTime(w.time_ms)}>${w.text}`).join("");
        return `${prefix} ${body}`;
      }
      return line.text ? `${prefix} ${line.text}` : prefix;
    })
    .join("\n");
}

export async function saveEditedLyrics(text: string): Promise<boolean> {
  const cur = app.player.current;
  if (!cur || lyr.saving) return false;
  lyr.saving = true;
  try {
    const saved = await backend().call<Lyrics>("lyrics_save", { track: cur, text });
    if (saved) {
      app.lyrics = { ...app.lyrics, lyrics: saved };
      // Keep the edited version at the front of alternatives if loaded.
      if (lyr.loaded) {
        lyr.alts = [saved, ...lyr.alts.filter((a) => !same(a, saved))];
      }
    }
    lyr.editing = false;
    lyr.error = null;
    return true;
  } catch (e) {
    lyr.error = e instanceof Error ? e.message : String(e);
    return false;
  } finally {
    lyr.saving = false;
  }
}

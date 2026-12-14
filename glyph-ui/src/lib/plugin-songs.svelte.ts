// How plugins change song rows (permission "songs", glyph_core::plugins::decor):
// rules Glyph matches here (downloaded, liked, artists ...) and marks plugins
// put on single songs. The backend checked every decoration and rewrote any
// HTML into safe tags, so it is drawn as it comes; it sits in a clipped box.
//
// While a running plugin listens, rows report the songs they show (batched)
// so the plugin can read and mark them (`songs_shown`).
import { backend } from "./api/backend";
import { trackKey, type Track } from "./api/types";
import { app } from "./state.svelte";
import { pl } from "./settings/plugins-state.svelte";

export interface SongChip { text?: string | null; icon?: string | null; color?: string | null; background?: string | null; at?: "top-left" | "top-right" | "bottom-left" | "bottom-right" | null }
export interface SongDeco {
  badge?: SongChip; tag?: SongChip; title?: string; subtitle?: string;
  dim?: boolean; hide?: boolean; tint?: string; class?: string;
  html?: { cover?: string; row?: string; title?: string };
}
export interface SongWhen {
  downloaded?: boolean; liked?: boolean; explicit?: boolean; playing?: boolean;
  artists?: string[]; words?: string[]; albums?: string[]; refs?: string[]; min_s?: number; max_s?: number;
}
export interface SongDecos {
  rules: { plugin: string; when: SongWhen; deco: SongDeco }[];
  /** UI song key -> marks. */
  marks: Record<string, { plugin: string; deco: SongDeco }[]>;
}

const live = $state<{ decos: SongDecos | null }>({ decos: null });
const decos = (): SongDecos | null => live.decos ?? pl.ui.songs ?? null;

/** Rule refs are the core's track keys; this is close enough for the UI's (lowercase title|artist). */
function matches(w: SongWhen, t: Track): boolean {
  if (w.downloaded !== undefined && app.isDownloaded(t) !== w.downloaded) return false;
  if (w.liked !== undefined && app.isLiked(t) !== w.liked) return false;
  if (w.explicit !== undefined && !!t.explicit !== w.explicit) return false;
  if (w.playing !== undefined && app.isCurrent(t) !== w.playing) return false;
  if (w.artists?.length) {
    const a = t.artist.toLowerCase();
    const names = a.split(/[,;/]|\s+&\s+/).map((n) => n.split(" feat")[0].trim().replace(/\.$/, ""));
    if (!w.artists.some((x) => a === x || names.includes(x))) return false;
  }
  if (w.words?.length && !w.words.some((x) => t.title.toLowerCase().includes(x))) return false;
  if (w.albums?.length && !w.albums.some((x) => (t.album ?? "").toLowerCase().includes(x))) return false;
  if (w.refs?.length && !w.refs.includes(trackKey(t))) return false;
  const s = t.duration_ms != null ? Math.floor(t.duration_ms / 1000) : null;
  if (w.min_s != null && (s == null || s < w.min_s)) return false;
  if (w.max_s != null && (s == null || s > w.max_s)) return false;
  return true;
}

/** Every decoration for `t`, rules first, then marks; null when none. Later ones win per field. */
export function decoOf(t: Track): SongDeco | null {
  const d = decos();
  if (!d) return null;
  const marks = d.marks[trackKey(t)];
  if (!d.rules.length && !marks?.length) return null;
  const hits: SongDeco[] = [];
  for (const r of d.rules) if (matches(r.when, t)) hits.push(r.deco);
  for (const m of marks ?? []) hits.push(m.deco);
  if (!hits.length) return null;
  const out: SongDeco = {};
  const classes: string[] = [];
  const html: NonNullable<SongDeco["html"]> = {};
  for (const h of hits) {
    if (h.class) classes.push(h.class);
    if (h.html) Object.assign(html, h.html);
    Object.assign(out, h);
  }
  if (classes.length) out.class = classes.join(" ");
  out.html = Object.keys(html).length ? html : undefined;
  return out;
}

// ---- which songs show ----

const pending = new Map<string, Track>();
let timer: ReturnType<typeof setTimeout> | undefined;

/** A row shows `t`: told to listening plugins (batched, at most 200 at once). */
export function reportShown(t: Track) {
  if (!pl.ui.songs_listen) return;
  const key = trackKey(t);
  if (pending.size < 200 || pending.has(key)) pending.set(key, t);
  if (timer !== undefined) return;
  timer = setTimeout(() => {
    timer = undefined;
    const tracks = [...pending.values()];
    pending.clear();
    if (!pl.ui.songs_listen) return;
    backend().call("plugin_songs_shown", { tracks }).catch(() => { /* plugins are optional */ });
  }, 400);
}

let started = false;

/** Live decoration changes from the backend (between plugin state loads). */
export function initPluginSongs() {
  if (started) return;
  started = true;
  backend().on("plugin_songs", (e: SongDecos) => { live.decos = e; });
}

/** The plugin state was read again: its decorations are the newest. */
export function resetLiveDecos() { live.decos = null; }

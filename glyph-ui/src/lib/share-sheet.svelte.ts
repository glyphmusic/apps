// Android share sheet: "Share" or "Open with" Glyph from another app opens
// ShareActivity, a see-through window over that app whose page (`#share`)
// shows only the "Add to Glyph" sheet (overlays/AddShared.svelte). The
// sheet is up at once while the link or files are read; Done, closing or
// Back end the window and leave the other app where it was. What only the
// app can do (a jam, several links, a search) opens the app instead.
//
// Java hands over what was shared through `__GLYPH_ANDROID__.sharePayload()`
// (and `window.__glyphShare(..)` when it changes): `{ text }` or
// `{ files: [paths] }`, `{ loading: "files" }` while files are copied,
// `{ error: "files" }` when none could be copied.
//
// A video without a song by its address (TikTok, Instagram) is not sent
// anywhere on its own: the sheet asks, then Shazam gets a fingerprint.
import { app } from "./state.svelte";
import { backend } from "./api/backend";
import { t } from "./i18n.svelte";
import type { Track } from "./api/types";

type Payload = { text?: string; files?: string[]; loading?: string; error?: string };
type ErrorKind = "offline" | "unreadable" | "unavailable";
type Read = { video?: string } & (
  | { kind: "songs"; tracks: Track[]; paths?: string[] }
  | { kind: "list"; name: string; tracks: Track[]; origin?: string | null; code?: string; link?: string; author?: string | null }
  | { kind: "app" }
  | { kind: "video" }
  | { kind: "none"; error?: string; error_kind?: ErrorKind });
type Bridge = { sharePayload?: () => string | null; closeSheet?: (message: string) => void; openInApp?: () => void; searchInApp?: (query: string) => void; sheetShown?: () => void; commitFiles?: (paths: string) => string | null };

const bridge = () => (window as unknown as { __GLYPH_ANDROID__?: Bridge }).__GLYPH_ANDROID__;

/** Songs found so far while a shared playlist is read. */
export const shareProgress = $state({ done: 0, total: 0 });

let last: Payload | null = null;
let seq = 0;
let closing = false;
let readable: string[] = [];
/** The running identification, if any. */
let job = 0;

/** A short line for what was shared: the link's site, or the file name. */
function labelOf(p: Payload): string {
  if (p.files?.length) {
    const name = p.files[0].split(/[\\/]/).pop() ?? "";
    return p.files.length > 1 ? `${name} +${p.files.length - 1}` : name;
  }
  const text = (p.text ?? "").trim();
  const link = text.split(/\s+/).find((w) => /^https?:\/\//i.test(w));
  if (link) {
    try { return new URL(link).hostname.replace(/^www\./, ""); } catch { /* not a URL */ }
  }
  return text.slice(0, 80);
}

/** The sheet up at once, reading (before the app has even started). */
function showLoading(p: Payload) {
  app.ctx = null;
  app.pickSongs = { tracks: [], sheet: true, loading: true, files: !!(p.files?.length || p.loading === "files"), label: labelOf(p) };
}

function payload(): Payload | null {
  try {
    const raw = bridge()?.sharePayload?.();
    return raw ? (JSON.parse(raw) as Payload) : null;
  } catch {
    return null;
  }
}

async function take(p: Payload) {
  last = p;
  closing = false;
  const my = ++seq;
  stopIdentify();
  shareProgress.done = 0;
  shareProgress.total = 0;
  showLoading(p);
  if (p.error) {
    // The shared files could not be copied (gone, no access, too big).
    app.pickSongs = { tracks: [], sheet: true, error: t("open.file_unreadable"), errorKind: "unreadable", label: labelOf(p) };
    return;
  }
  if (p.loading || (!p.text && !p.files?.length)) return;
  const isOfflineCode = !p.files?.length && /^glyph:/i.test((p.text ?? "").trim());
  if (!p.files?.length && !isOfflineCode && typeof navigator !== "undefined" && navigator.onLine === false && backend().kind === "web") {
    app.pickSongs = { tracks: [], sheet: true, error: t("share_in.offline"), errorKind: "offline", label: labelOf(p) };
    return;
  }
  let r: Read;
  readable = [];
  try {
    r = p.files?.length
      ? await backend().call<Read>("share_read_files", { paths: p.files })
      : await backend().call<Read>("share_read", { text: p.text });
  } catch (e) {
    const off = !p.files?.length && typeof navigator !== "undefined" && navigator.onLine === false;
    r = off
      ? { kind: "none", error: t("share_in.offline"), error_kind: "offline" }
      : { kind: "none", error: String(e), error_kind: "unavailable" };
  }
  if (my !== seq) return;
  if (r.kind === "app") {
    bridge()?.openInApp?.();
    return;
  }
  if (r.kind === "songs" && r.tracks.length) {
    readable = r.paths ?? [];
    app.pickSongs = { tracks: r.tracks, sheet: true, file: !!p.files?.length, video: r.video };
  } else if (r.kind === "video") {
    app.pickSongs = { tracks: [], sheet: true, ask: true, video: r.video, label: labelOf(p) };
  } else if (r.kind === "list" && r.tracks.length) {
    app.pickSongs = {
      tracks: r.tracks,
      sheet: true,
      list: { name: r.name, origin: r.origin ?? null, code: r.code, link: r.link, author: r.author ?? null },
    };
  } else {
    const offlineFallback = !p.files?.length && !isOfflineCode && typeof navigator !== "undefined" && navigator.onLine === false;
    const errorKind = r.kind === "none" && r.error_kind ? r.error_kind : offlineFallback ? "offline" : undefined;
    const error = errorKind === "offline"
      ? (r.kind === "none" && r.error ? r.error : t("share_in.offline"))
      : (r.kind === "none" && r.error ? r.error : t("import.empty"));
    app.pickSongs = { tracks: [], sheet: true, error, errorKind, label: labelOf(p), video: errorKind === "offline" ? undefined : r.video };
  }
}

function stopIdentify() {
  if (!job) return;
  void backend().call("identify_cancel", { job }).catch(() => {});
  job = 0;
}

/** Finds the song by the sound of the shared video (Shazam). The first
 *  match is enough: the sheet then offers it like a shared song. */
export async function identifyShared() {
  const link = app.pickSongs?.video;
  if (!link) return;
  const label = last ? labelOf(last) : "";
  const my = ++seq;
  stopIdentify();
  const id = (job = Date.now());
  app.pickSongs = { tracks: [], sheet: true, loading: true, identifying: true, label };
  let off = () => {};
  const first = new Promise<Track[]>((resolve) => {
    off = backend().on("identify", (e) => { if (e.job === id && "hit" in e) resolve([e.hit[1]]); });
  });
  let tracks: Track[] = [];
  let message = "empty";
  try {
    const all = backend().call<[number, Track][]>("identify", { job: id, online: true, source: { kind: "video", link } });
    tracks = await Promise.race([first, all.then((hits) => hits.map(([, track]) => track))]);
  } catch (e) {
    message = ["link", "network", "size", "silent"].includes(String(e)) ? String(e) : "media";
  } finally {
    off();
    if (job === id) stopIdentify();
  }
  if (my !== seq) return;
  app.pickSongs = tracks.length
    ? { tracks, sheet: true }
    : { tracks: [], sheet: true, error: t(`identify.${message}`), errorTitle: t(message === "empty" ? "identify.none" : "identify.failed"), label };
}

/** Opens the app with a search for the song in the sheet. */
export function searchShared(track: Track) {
  if (closing) return;
  closing = true;
  seq++;
  bridge()?.searchInApp?.(`${track.artist} ${track.title}`.trim());
}

/** The sheet is drawn: Android drops its placeholder sheet. */
export function shareSheetShown() {
  bridge()?.sheetShown?.();
}

/** Shows the sheet at once, while the app starts behind it. */
export function showShareSheet() {
  showLoading(payload() ?? { loading: "text" });
}

/** The app could not start: the sheet says so (instead of vanishing). */
export function shareSheetFailed(error: string) {
  app.pickSongs = { tracks: [], sheet: true, error, label: last ? labelOf(last) : "" };
}

/** Starts the sheet page: reads what was shared and listens for more. */
export function startShareSheet() {
  (window as unknown as { __glyphShare?: (p: Payload) => void }).__glyphShare = (p) => void take(p);
  backend().on("share_progress", (pr) => {
    shareProgress.done = pr.done;
    shareProgress.total = pr.total;
  });
  void take(payload() ?? { loading: "text" });
}

export async function commitSharedFiles(): Promise<Track[]> {
  const raw = bridge()?.commitFiles?.(JSON.stringify(readable));
  if (!raw) return [];
  const result = await backend().call<Read>("share_read_files", { paths: JSON.parse(raw) });
  return result.kind === "songs" ? result.tracks : [];
}

export function retryShare() {
  if (last) void take(last);
}

/** Ends the share sheet window; Android says `message` once it is gone. */
export function closeShareSheet(message = "") {
  if (closing) return;
  closing = true;
  seq++;
  stopIdentify();
  // Let the sheet slide out first.
  setTimeout(() => bridge()?.closeSheet?.(message), 200);
}

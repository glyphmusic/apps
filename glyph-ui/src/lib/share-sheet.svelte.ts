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
import { app } from "./state.svelte";
import { backend } from "./api/backend";
import { t } from "./i18n.svelte";
import type { Track } from "./api/types";

type Payload = { text?: string; files?: string[]; loading?: string; error?: string };
type ErrorKind = "offline" | "unreadable" | "unavailable";
type Read =
  | { kind: "songs"; tracks: Track[] }
  | { kind: "list"; name: string; tracks: Track[]; origin?: string | null; code?: string; link?: string; author?: string | null }
  | { kind: "app" }
  | { kind: "none"; error?: string; error_kind?: ErrorKind };
type Bridge = { sharePayload?: () => string | null; closeSheet?: (message: string) => void; openInApp?: () => void; sheetShown?: () => void; sheetBusy?: (title: string | null, text: string | null, channel: string | null) => void };

const bridge = () => (window as unknown as { __GLYPH_ANDROID__?: Bridge }).__GLYPH_ANDROID__;

/** Songs found so far while a shared playlist is read. */
export const shareProgress = $state({ done: 0, total: 0 });

let last: Payload | null = null;
let seq = 0;
let closing = false;
/** The read running now (Rust `share_read` job), if any. */
let job: number | null = null;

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
  // Closing the sheet while this reads lets it go on: Rust saves it then.
  const id = Math.floor(Math.random() * 2 ** 48);
  job = id;
  // Android keeps Glyph awake with this notice if the sheet is closed now.
  bridge()?.sheetBusy?.(t("share_in.title"), p.files?.length ? t("share_in.reading_files") : t("share_in.reading"), t("share_in.channel"));
  try {
    r = p.files?.length
      ? await backend().call<Read>("share_read_files", { paths: p.files, job: id })
      : await backend().call<Read>("share_read", { text: p.text, job: id });
  } catch (e) {
    const off = !p.files?.length && typeof navigator !== "undefined" && navigator.onLine === false;
    r = off
      ? { kind: "none", error: t("share_in.offline"), error_kind: "offline" }
      : { kind: "none", error: String(e), error_kind: "unavailable" };
  }
  if (job === id) {
    job = null;
    bridge()?.sheetBusy?.(null, null, null);
  }
  if (my !== seq) return;
  if (r.kind === "app") {
    bridge()?.openInApp?.();
    return;
  }
  if (r.kind === "songs" && r.tracks.length) {
    app.pickSongs = { tracks: r.tracks, sheet: true, file: !!p.files?.length };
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
    app.pickSongs = { tracks: [], sheet: true, error, errorKind, label: labelOf(p) };
  }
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

export function retryShare() {
  if (last) void take(last);
}

/** Ends the share sheet window; Android says `message` once it is gone. */
export function closeShareSheet(message = "") {
  if (closing) return;
  closing = true;
  seq++;
  // Still reading: it goes on and is saved without the sheet.
  if (job !== null) {
    void backend().call("share_background", { job }).catch(() => {});
    job = null;
  }
  // Let the sheet slide out first.
  setTimeout(() => bridge()?.closeSheet?.(message), 200);
}

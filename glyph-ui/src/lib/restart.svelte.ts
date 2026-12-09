// One way for Glyph to restart or reload itself: `restartApp` shows the
// "Glyph is restarting" screen first, then reloads the page or restarts the
// app. The next start shows the same screen until the UI is ready, never a
// blank window. How the next start knows:
// - page reload: a mark in sessionStorage (kept over the reload);
// - desktop restart (new process): the Tauri host sets
//   `window.__GLYPH_RESTARTING__` with the texts in the user's language;
// - Android: the activity loads the page with `?restarting=1` when it
//   reloads or recreates the WebView itself.
import { connect } from "./api/backend";
import { t } from "./i18n.svelte";

const MARK = "glyph.restarting";
const TEXT = "glyph.restart.text";

type Text = { title: string; body: string };
declare global {
  interface Window { __GLYPH_RESTARTING__?: Partial<Text> | boolean }
}

function read<T>(store: () => Storage, key: string): T | null {
  try { const v = store().getItem(key); return v ? (JSON.parse(v) as T) : null; } catch { return null; }
}

/** The texts from the last start (in the user's language), if any. */
function savedText(): Partial<Text> {
  const w = typeof window !== "undefined" ? window.__GLYPH_RESTARTING__ : undefined;
  if (w && typeof w === "object") return w;
  return read<Text>(() => sessionStorage, MARK) ?? read<Text>(() => localStorage, TEXT) ?? {};
}

function startedByRestart(): boolean {
  if (typeof window === "undefined") return false;
  if (window.__GLYPH_RESTARTING__) return true;
  try { if (sessionStorage.getItem(MARK)) return true; } catch { /* blocked storage */ }
  try {
    const u = new URL(location.href);
    if (u.searchParams.get("restarting") === "1") {
      // Keep the address clean: a later plain reload is a normal start.
      u.searchParams.delete("restarting");
      history.replaceState(history.state, "", u.pathname + u.search + u.hash);
      return true;
    }
  } catch { /* no URL */ }
  return false;
}

export const restarting = $state({ on: startedByRestart(), text: savedText() });

export const restartTitle = () => restarting.text.title || t("restart.title");
export const restartBody = () => restarting.text.body || t("restart.body");

/** The UI is up: hide the screen and keep the texts in the user's language
 *  for a restart the page itself can't announce (Android WebView recovery). */
export function restartDone() {
  try { sessionStorage.removeItem(MARK); } catch { /* ignore */ }
  try { localStorage.setItem(TEXT, JSON.stringify({ title: t("restart.title"), body: t("restart.body") })); } catch { /* ignore */ }
  restarting.on = false;
  restarting.text = {};
}

/** Two frames: the screen is painted before the page goes away. */
const painted = () => new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));

/** Shows "Glyph is restarting", then reloads the page (`"reload"`) or restarts
 *  the whole app (`"app"`, desktop). `before` runs after the screen is up
 *  (e.g. leaving a mark for the next start). */
export async function restartApp(how: "reload" | "app" = "reload", before?: () => void) {
  const text = { title: t("restart.title"), body: t("restart.body") };
  restarting.text = text;
  restarting.on = true;
  try { sessionStorage.setItem(MARK, JSON.stringify(text)); } catch { /* ignore */ }
  await painted();
  before?.();
  if (how === "app") {
    try { await (await connect()).call("update_restart"); return; } catch { /* no host restart: reload */ }
  }
  location.reload();
}

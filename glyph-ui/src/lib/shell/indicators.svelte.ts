import { gstatus, inspectLatency, latency, POOR_MS, SLOW_MS, statusHost } from "../glyph-status.svelte";
import { watchYoutube, ytLatency } from "../youtube-latency.svelte";
import { t } from "../i18n.svelte";
import { app } from "../state.svelte";
import { netDown } from "../net.svelte";
import { partLocalNow, playMode, playModeNow, tempLocalParts } from "../play-mode.svelte";
import { onWeb } from "../web";

export type TitlePop = {
  kind: "mode" | "connection" | "status" | "notifications" | "disk";
  anchor: HTMLElement;
};

function pinned(key: string) {
  try { return localStorage.getItem(`glyph.pin.${key}`) === "1"; }
  catch { return false; }
}

/** Title bar buttons with a right-click menu. */
export type TitleItem = TitlePop["kind"] | "update" | "install";

/** Hidden from that menu. Only in memory, so a restart shows them again. */
export const titleHidden = $state<Partial<Record<TitleItem, boolean>>>({});

/** Right-click (long press on phones): hide until the restart and, where there is one, the "always show" setting. */
export function titleMenu(e: MouseEvent, item: TitleItem, title: string) {
  e.preventDefault();
  e.stopPropagation();
  app.closeMenus();
  const options: NonNullable<NonNullable<typeof app.controlMenu>["options"]> = [
    { icon: "eye-off", label: t("title.hide"), run: () => { titleHidden[item] = true; } },
  ];
  if (item === "connection" || item === "mode") {
    options.push({ icon: "pin", label: t("title.always_show"), on: pins[item], run: () => setPinned(item, !pins[item]) });
  }
  if (item === "notifications") {
    options.push({ icon: "ban", label: t("title.hide_keep"), run: hideBell });
  }
  app.controlMenu = { menu: "pick", x: e.clientX, y: e.clientY, title, options };
}

/** Turns the bell off in Settings > Notifications and says where it comes back. */
function hideBell() {
  void app.setConfig((c) => { c.notifications = { ...c.notifications!, bell: false }; });
  app.toast(t("title.bell_hidden"), "info", { label: t("ctx.open"), run: () => app.openSettings("notifications") });
}

export const pins = $state({ connection: pinned("connection"), mode: pinned("mode") });

export function setPinned(key: keyof typeof pins, value: boolean) {
  pins[key] = value;
  if (value) titleHidden[key] = false;
  try {
    if (value) localStorage.setItem(`glyph.pin.${key}`, "1");
    else localStorage.removeItem(`glyph.pin.${key}`);
  } catch { /* Keep the choice for this session. */ }
}

export function modeLabel() {
  const mode = onWeb() ? playMode() : playModeNow();
  if (mode === "server") return t("sp.playback.mode.server");
  const temp = !onWeb() && tempLocalParts().length > 0;
  return t(`mode.${temp ? "temp." : ""}${mode === "device" ? "local" : "mixed"}.title`);
}

/** Music comes straight from YouTube to this device, so that is the connection that counts. */
const youtubeDirect = () => !onWeb() && partLocalNow("youtube");

/** Keeps the bars measuring (the way to status.glyph.my measures itself). Call it from an $effect. */
export function watchConnection() {
  if (youtubeDirect()) return watchYoutube(SLOW_MS);
}

/** Measures more often while the card is open. Call it from an $effect. */
export function inspectConnection() {
  return youtubeDirect() ? watchYoutube(SLOW_MS, true) : inspectLatency();
}

export function connectionInfo() {
  const direct = youtubeDirect();
  const src = direct ? ytLatency : latency;
  const offline = netDown();
  const samples = offline || src.timedOut ? [] : src.samples;
  const ms = samples.at(-1);
  // Two out of three samples keep a single late frame from flashing a warning.
  const recent = samples.slice(-3).sort((a, b) => a - b);
  const median = recent[Math.floor((recent.length - 1) / 2)];
  const state = offline ? "offline"
    : src.timedOut || (!direct && !gstatus.live && gstatus.failed) ? "unreachable"
    : ms === undefined ? "unknown"
    : median >= POOR_MS ? "poor" : median >= SLOW_MS ? "slow" : "good";
  const jitter = samples.length > 1
    ? Math.round(samples.slice(1).reduce((sum, n, i) => sum + Math.abs(n - samples[i]), 0) / (samples.length - 1))
    : undefined;
  const label = state === "offline" ? t("offline.bar") : t(`connection.${state}`);
  const warn = state === "offline" || state === "unreachable" || (recent.length >= 2 && median >= SLOW_MS);
  return { host: direct ? "YouTube" : statusHost(), state, ms, jitter, samples, label, warn };
}

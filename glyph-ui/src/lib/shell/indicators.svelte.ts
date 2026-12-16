import { gstatus, latency, POOR_MS, SLOW_MS } from "../glyph-status.svelte";
import { t } from "../i18n.svelte";
import { netDown } from "../net.svelte";
import { playMode, playModeNow, tempLocalParts } from "../play-mode.svelte";
import { onWeb } from "../web";

export type TitlePop = {
  kind: "mode" | "connection" | "status" | "notifications";
  anchor: HTMLElement;
};

function pinned(key: string) {
  try { return localStorage.getItem(`glyph.pin.${key}`) === "1"; }
  catch { return false; }
}

export const pins = $state({ connection: pinned("connection"), mode: pinned("mode") });

export function setPinned(key: keyof typeof pins, value: boolean) {
  pins[key] = value;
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

export function connectionInfo() {
  const offline = netDown();
  const samples = offline || latency.timedOut ? [] : latency.samples;
  const ms = samples.at(-1);
  // Two out of three samples keep a single late frame from flashing a warning.
  const recent = samples.slice(-3).sort((a, b) => a - b);
  const median = recent[Math.floor((recent.length - 1) / 2)];
  const state = offline ? "offline"
    : latency.timedOut || (!gstatus.live && gstatus.failed) ? "unreachable"
    : ms === undefined ? "unknown"
    : median >= POOR_MS ? "poor" : median >= SLOW_MS ? "slow" : "good";
  const jitter = samples.length > 1
    ? Math.round(samples.slice(1).reduce((sum, n, i) => sum + Math.abs(n - samples[i]), 0) / (samples.length - 1))
    : undefined;
  const label = state === "offline" ? t("offline.bar") : t(`connection.${state}`);
  const warn = state === "offline" || state === "unreachable" || (recent.length >= 2 && median >= SLOW_MS);
  return { state, ms, jitter, samples, label, warn };
}

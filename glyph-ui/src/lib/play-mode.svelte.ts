// Where search, YouTube playback and recommendations run: all on the Glyph
// server, all on this device ("local mode"), or a custom mix (Advanced
// settings). Shared by the Settings pickers and the local mode mark next to
// the profile picture.
import { app } from "./state.svelte";
import { gstatus } from "./glyph-status.svelte";
import { backend } from "./api/backend";
import { onWeb } from "./web";
import { glyphOrigin } from "./service";

export type PlayMode = "server" | "device" | "custom";

export function playMode(): PlayMode {
  const pv = app.config.providers;
  const serverCollab = app.config.taste?.server_collab !== false;
  if (!pv.local_search && pv.youtube_mode === "server" && serverCollab) return "server";
  if (pv.local_search && pv.youtube_mode !== "server" && !serverCollab) return "device";
  return "custom";
}

export function setPlayMode(next: "server" | "device") {
  const useServer = next === "server";
  app.setConfig((c) => {
    c.providers.local_search = !useServer;
    c.providers.youtube_mode = useServer ? "server" : "local";
    c.taste = {
      ...c.taste,
      enabled: c.taste?.enabled ?? true,
      server_collab: useServer,
      metadata_enrichment: c.taste?.metadata_enrichment ?? true,
    };
  });
}

/** The three parts that can each run on this device or the Glyph server
 *  (Advanced settings set them one by one). */
export type PlayPart = "search" | "youtube" | "taste";
export const PLAY_PARTS: PlayPart[] = ["search", "youtube", "taste"];

/** Does this part run on this device? */
export function partLocal(part: PlayPart): boolean {
  const pv = app.config.providers;
  if (part === "search") return pv.local_search;
  if (part === "youtube") return pv.youtube_mode !== "server";
  return app.config.taste?.server_collab === false;
}

export function setPartLocal(part: PlayPart, local: boolean) {
  app.setConfig((c) => {
    if (part === "search") c.providers.local_search = local;
    else if (part === "youtube") c.providers.youtube_mode = local ? "local" : "server";
    else c.taste = {
      ...c.taste,
      enabled: c.taste?.enabled ?? true,
      server_collab: !local,
      metadata_enrichment: c.taste?.metadata_enrichment ?? true,
    };
  });
}

/** Something runs on this device: all of it (local mode) or a mix. */
export function anyLocal(): boolean {
  return PLAY_PARTS.some(partLocal);
}

const OFFICIAL_SERVER = glyphOrigin("api");

function usesOfficialServer(): boolean {
  return (app.config.server_url || OFFICIAL_SERVER).trim().replace(/\/+$/, "").toLowerCase() === OFFICIAL_SERVER;
}

function svcDown(id: string): boolean {
  const s = gstatus.data?.services.find((x) => x.id === id);
  return !!s && (s.shown_state ?? s.state) === "down";
}

/** What status.glyph.my reports down that this app leans on (only for the
 *  official server: a self-hosted one is not on that page). */
export function reportedDown(): { server: boolean; companion: boolean } {
  if (!usesOfficialServer()) return { server: false, companion: false };
  return { server: svcDown("server"), companion: svcDown("companion") };
}

/** Parts set to the Glyph server that run on this device for now, because
 *  the status page reports the server (all parts) or the Companion
 *  (YouTube) down. They go back by themselves once it is up again. */
export function tempLocalParts(): PlayPart[] {
  const d = reportedDown();
  return PLAY_PARTS.filter((p) => !partLocal(p) && (d.server || (p === "youtube" && d.companion)));
}

/** Does this part run on this device, for good or for now? */
export function partLocalNow(part: PlayPart): boolean {
  return partLocal(part) || tempLocalParts().includes(part);
}

/** Like playMode(), with the parts that run here for now. */
export function playModeNow(): PlayMode {
  const n = PLAY_PARTS.filter(partLocalNow).length;
  return n === 0 ? "server" : n === PLAY_PARTS.length ? "device" : "custom";
}

let lastReport = "";
/** Tells the app's core what the status page reports, so it switches those
 *  parts to this device (and back) on its own. Call it from an $effect: it
 *  only sends when the report changed. */
export function sendStatusReport() {
  if (onWeb()) return;
  const d = reportedDown();
  const key = `${d.server}|${d.companion}`;
  if (key === lastReport) return;
  lastReport = key;
  backend().call("set_status_report", { server_down: d.server, companion_down: d.companion }).catch(() => { lastReport = ""; });
}

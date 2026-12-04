// Where search, YouTube playback and recommendations run: all on the Glyph
// server, all on this device ("local mode"), or a custom mix (Advanced
// settings). Shared by the Settings pickers and the local mode mark next to
// the profile picture.
import { app } from "./state.svelte";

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

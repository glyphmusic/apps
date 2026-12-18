// Video mode is a beta: off by default, and hidden everywhere while off
// (Settings > Appearance > Beta). Kept on this device, like the other betas.
import { app } from "./state.svelte";

const KEY = "glyph.beta.video";

function load() {
  try { return localStorage.getItem(KEY) === "1"; }
  catch { return false; }
}

export const videoBeta = $state({ on: load() });

export function setVideoBeta(on: boolean) {
  videoBeta.on = on;
  if (!on) app.videoMode = false;
  try {
    if (on) localStorage.setItem(KEY, "1");
    else localStorage.removeItem(KEY);
  } catch { /* Keep the choice for this session. */ }
}

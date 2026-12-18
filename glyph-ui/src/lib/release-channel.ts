// Which versions in "What's new" are Stable; every other one is Latest.
// The bundled list is kept by scripts/promote-stable.ps1. A version can become
// Stable after this build was made, so the newest Stable is asked for as well:
// from the server in the web player (its CSP allows nothing else), else from GitHub.
import bundled from "./stable-releases.json";
import { onWeb } from "./web";

export async function stableVersions(): Promise<Set<string>> {
  const stable = new Set<string>(bundled);
  try {
    const url = onWeb() ? "/v1/health" : "https://api.github.com/repos/glyphmusic/apps/releases/latest";
    const r = await fetch(url, { signal: AbortSignal.timeout(5000) });
    if (r.ok) {
      const j = await r.json();
      const v = onWeb() ? j.stable_app_version : j.tag_name;
      if (typeof v === "string") stable.add(v.replace(/^v/, ""));
    }
  } catch { /* Offline: the bundled list is enough. */ }
  return stable;
}

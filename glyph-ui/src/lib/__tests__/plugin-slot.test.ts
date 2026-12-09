import { describe, expect, it } from "vitest";
import tauriConf from "../../../../crates/glyph-tauri/tauri.conf.json?raw";
import { BRIDGE, BRIDGE_HASH } from "../plugin-slot-bridge";

// The slot bridge runs only because its exact hash is allowed: by the slot's
// own policy and by the app's CSP (a srcdoc frame inherits it).
describe("plugin slot bridge", () => {
  it("matches its SHA-256 hash in desktop CSP and cannot close its script tag", async () => {
    const sum = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(BRIDGE)));
    expect(BRIDGE_HASH).toBe(`sha256-${btoa(String.fromCharCode(...sum))}`);

    const conf = JSON.parse(tauriConf);
    expect(conf.app.security.csp).toContain(`'${BRIDGE_HASH}'`);
    expect(BRIDGE.toLowerCase()).not.toContain("</script");
  });
});

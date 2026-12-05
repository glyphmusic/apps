import { describe, expect, it } from "vitest";
import tauriConf from "../../../../crates/glyph-tauri/tauri.conf.json?raw";
import { BRIDGE, BRIDGE_HASH } from "../plugin-slot-bridge";

// The slot bridge runs only because its exact hash is allowed: by the slot's
// own policy and by the app's CSP (a srcdoc frame inherits it).
describe("plugin slot bridge", () => {
  it("BRIDGE_HASH is the bridge's real SHA-256", async () => {
    const sum = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(BRIDGE)));
    expect(BRIDGE_HASH).toBe(`sha256-${btoa(String.fromCharCode(...sum))}`);
  });

  it("the desktop app's CSP allows exactly this bridge", () => {
    const conf = JSON.parse(tauriConf);
    expect(conf.app.security.csp).toContain(`'${BRIDGE_HASH}'`);
  });

  it("the bridge can't end its own script tag", () => {
    expect(BRIDGE.toLowerCase()).not.toContain("</script");
  });
});

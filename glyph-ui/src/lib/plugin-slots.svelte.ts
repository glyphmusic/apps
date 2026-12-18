// Plugin slots: fixed places where a running plugin shows its own HTML
// (`ui.slot`, glyph-core/src/plugins/slots.rs). The list comes with the
// plugin state (pl.ui.slots); `plugin_slot` updates one. Each slot is drawn
// by PluginSlot.svelte in a locked frame: sandboxed (empty origin: no access
// to Glyph's page, storage, cookies or account), a content policy that loads
// nothing at all and runs only Glyph's inline bridge (plugin-slot-bridge.ts,
// allowed by its exact hash).
import { glass } from "./glass/glass.svelte";
import { backend } from "./api/backend";
import { app } from "./state.svelte";
import { pl } from "./settings/plugins-state.svelte";
import { errText } from "./settings/util";
import { BRIDGE, BRIDGE_HASH } from "./plugin-slot-bridge";
import type { PluginSlot } from "./settings/types";

/** The same first wall as the backend's check_slot_html: nothing that runs, loads, embeds or navigates. */
const BANNED = /<\s*(script|iframe|frame|object|embed|applet|link|meta|base|portal|form)|javascript:|vbscript:|@import|http-equiv|srcdoc/i;

/** Slots of running plugins in `place` that show something (of `plugin` only, when given). */
export function slotsIn(place: string, plugin?: string): PluginSlot[] {
  // Keep the plugin’s own pages and settings available.
  if (glass.musicStyle && !app.compact && !plugin) return [];
  return (pl.ui.slots ?? []).filter((s) => s.place === place && (!plugin || s.plugin === plugin) && !!s.html && s.html.length <= 64 * 1024 && !BANNED.test(s.html));
}

/** The user pressed an element with `data-action` in a slot. */
export function slotAction(s: PluginSlot, m: { action: string; value: string; values: Record<string, unknown> }) {
  backend().call("plugin_slot_action", { plugin: s.plugin, slot: s.id, action: m.action, value: m.value, values: m.values })
    .catch((e) => app.toastProblem(errText(e)));
}

/** Colours and sizes of the app right now, for the slot's own sheet. */
function themeVars(): string {
  const cs = getComputedStyle(document.documentElement);
  const v = (k: string, d: string) => (cs.getPropertyValue(k).trim() || d).replace(/[;{}<>]/g, "");
  return `--accent:${v("--accent", "#ff5fd2")};--ink:${v("--ink", "242, 242, 242")};--k:${v("--k", "1")};--danger:${v("--danger", "hsl(355 86% 58%)")};--ok:${v("--ok", "hsl(140 55% 62%)")};`;
}

/** The page's colour scheme: a frame with another one would get an opaque backdrop. */
const scheme = () => (getComputedStyle(document.documentElement).colorScheme || "dark").replace(/[^a-z ]/g, "");

/** The whole document of a slot: policy, Glyph's base look, the plugin's HTML, the bridge. */
export function slotDoc(html: string): string {
  // A sandboxed frame has no address of its own: it loads nothing but data:.
  const csp = [
    "default-src 'none'",
    `script-src '${BRIDGE_HASH}'`,
    "style-src 'unsafe-inline'",
    "img-src data:",
    "font-src data:",
    "connect-src 'none'", "media-src 'none'", "frame-src 'none'", "worker-src 'none'",
    "object-src 'none'", "form-action 'none'", "base-uri 'none'",
  ].join("; ");
  const css = `
@layer glyph-motion {
  html[data-paused],html[data-paused] *,html[data-paused] *::before,html[data-paused] *::after,
  html[data-paused]::before,html[data-paused]::after{animation-play-state:paused!important}
}
:root{${themeVars()}--text:rgba(var(--ink),1);--dim:rgba(var(--ink),.72);--faint:rgba(var(--ink),.56);--xs:calc(11.5px*var(--k));--sm:calc(12.5px*var(--k));--md:calc(13.5px*var(--k));color-scheme:${scheme()}}
html,body{margin:0;padding:0;background:transparent;color:var(--text);font:var(--md)/1.45 Figtree,Inter,"Segoe UI",system-ui,-apple-system,sans-serif;overflow-wrap:anywhere}
#glyph-slot{display:flow-root}
h1,h2,h3,h4{margin:0 0 8px;font-weight:600}
p{margin:0 0 8px;color:var(--dim)}
a{color:var(--accent)}
[data-action]{cursor:pointer}
button{font:inherit;font-size:var(--sm);height:32px;padding:0 12px;border:0;border-radius:var(--corner-control);background:#141414;color:var(--text);cursor:pointer}
button:hover{background:#222224}
button.accent{background:var(--accent);color:#0d0d0d}
input,select,textarea{font:inherit;font-size:var(--sm);border:0;border-radius:var(--corner-control);background:#141414;color:var(--text);padding:0 10px;height:32px;box-sizing:border-box}
textarea{height:auto;padding:8px 10px}`;
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}"><style>${css}</style><script>${BRIDGE}</script></head><body><div id="glyph-slot">${html}</div></body></html>`;
}

let started = false;

/** Live updates of slots (`plugin_slot`). */
export function initPluginSlots() {
  if (started) return;
  started = true;
  backend().on("plugin_slot", (e: { plugin: string; id: string; html: string | null }) => {
    const s = (pl.ui.slots ?? []).find((x) => x.plugin === e.plugin && x.id === e.id);
    if (s) s.html = e.html;
  });
}

// On / off options that the top search can switch right in its list,
// keyed by the option's label key (see OPTIONS in pages.ts). Only plain
// config switches: options with side effects stay in Settings.
import { app } from "../state.svelte";
import { fx } from "../ui.svelte";

type Cfg = typeof app.config;
type QuickToggle = { on: () => boolean; set: (v: boolean) => void };

const cfg = (get: (c: Cfg) => boolean, put: (c: Cfg, v: boolean) => void): QuickToggle => ({
  on: () => get(app.config),
  set: (v) => app.setConfig((c) => { put(c, v); }),
});

const TOGGLES: Record<string, QuickToggle> = {
  "sp.normalize": cfg((c) => c.audio.normalize, (c, v) => { c.audio.normalize = v; }),
  "sp.explicit": cfg((c) => c.audio.hide_explicit, (c, v) => { c.audio.hide_explicit = v; }),
  "sp.stats": cfg((c) => c.stats.enabled, (c, v) => { c.stats.enabled = v; }),
  "sp.other_apps": cfg((c) => c.playback.pause_for_others !== false, (c, v) => { c.playback.pause_for_others = v; }),
  "sp.storage.saver": cfg((c) => c.storage.data_saver, (c, v) => { c.storage.data_saver = v; }),
  "sp.appearance.startup": cfg((c) => c.visuals.startup_animation, (c, v) => { c.visuals.startup_animation = v; }),
  "sp.appearance.list_glow": cfg((c) => c.ui.list_glow !== false, (c, v) => { c.ui.list_glow = v; }),
  "sp.appearance.cover_color": cfg((c) => c.ui.np_cover_color !== false, (c, v) => { c.ui.np_cover_color = v; }),
  "sp.appearance.cover_bg": cfg((c) => c.ui.np_cover_bg === true, (c, v) => { c.ui.np_cover_bg = v; }),
  "sp.system.clipboard_links": cfg((c) => c.desktop.clipboard_links !== false, (c, v) => { c.desktop.clipboard_links = v; }),
  "sp.discord": cfg((c) => c.integrations.discord_presence, (c, v) => { c.integrations.discord_presence = v; }),
  "update.auto": cfg((c) => c.updates.auto_install, (c, v) => { c.updates.auto_install = v; }),
  "sp.appearance.ascii_fx": { on: () => fx.ascii, set: (v) => app.setAsciiFx(v) },
};

/** The switch for an option, or null when it is not a plain on / off. */
export const quickToggle = (key: string): QuickToggle | null => TOGGLES[key] ?? null;

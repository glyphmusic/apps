import type { Config, Library, PlayerState } from "../api/types";
import type { NpBgMode } from "./types";

export function readFlag(key: string): boolean {
  try { return localStorage.getItem(key) === "1"; } catch { return false; }
}

export function resolveNpBg(ui: Config["ui"] | undefined | null): NpBgMode {
  const m = ui?.np_bg;
  if (m === "cover" || m === "artist" || m === "off") return m;
  return ui?.np_cover_bg === false ? "off" : "cover";
}

export const emptyLibrary = (): Library => ({ liked: [], recent: [], playlists: [], saved_albums: [], pinned: [], recent_lists: [], followed: [], downloads: [], search_history: [], hidden_sidebar: [] });
export const emptyPlayer = (): PlayerState => ({ status: "idle", current: null, position: 0, duration: null, volume: 0.8, muted: false, shuffle: false, repeat: "off", source: null, preview: false });

/** Rust omits empty strings/maps/vecs via `skip_serializing_if`; fill defaults so UI bindings never see `undefined`. */
export function normalizeConfig(c: Config): Config {
  c.lists.sort ??= {};
  c.mpd.address ??= "";
  c.ui.keys ??= {};
  c.ui.np_lyric_line ??= true;
  c.ui.np_cover_color ??= true;
  c.ui.np_bg = resolveNpBg(c.ui);
  c.ui.list_glow ??= true;
  c.ui.shake_feedback ??= true;
  c.local.folders ??= [];
  c.local.shortcuts ??= [];
  c.plugins.disabled ??= [];
  c.mcp.token ??= "";
  c.visuals.glow_shape ??= "";
  c.audio.eq_user_presets ??= [];
  c.audio.output_device ??= null;
  c.storage.download_dir ??= null;
  c.taste ??= { enabled: true, server_collab: true, metadata_enrichment: true };
  c.taste.enabled ??= true;
  c.taste.server_collab ??= true;
  c.taste.metadata_enrichment ??= true;
  c.taste.drift_radio ??= false;
  return c;
}

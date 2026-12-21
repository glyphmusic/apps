// Wire types of the settings pages (only what lib/api/types.ts does not
// already have). Field names stay snake_case, like serde writes them.

// ---- plugins (glyph_core::plugins) -----------------------------------
export interface PluginThemeColors { accent: number; glow: [number, number, number] | null; base: number }

/** A catalog entry (glyph_core::plugins::Listing) with its manifest. */
export interface PluginListing {
  id: string; name: string; author: string; description: string; version: string; license: string;
  min_app: string | null;
  /** Newest Glyph it works with ("0.14.2", "0.14" or "0.14.x"). */
  max_app?: string | null;
  /** What changed in this version. */
  changes?: string;
  /** "theme", "extension", "plugin" (everything in one) or "bundle" (other plugins together). */
  kind: string;
  repo: string; path: string; rev: string;
  checked: boolean;
  /** Made by Glyph: the repo is in the glyphmusic org (decided in Rust from
   *  the repo owner, never the author text; local plugins never). */
  official?: boolean;
  stars?: number | null;
  /** ISO date of the last update. */
  updated?: string | null;
  /** Listing::installable(). */
  installable: "ok" | "needs_newer_app" | "needs_older_app" | "broken";
  /** Has code (not data_only). */
  code: boolean;
  /** Permissions without "code": `playback`, `library`, ... and `network:<host>`. */
  permissions: string[];
  theme: PluginThemeColors | null;
  /** Settings sections it adds ("Title (page)"), menu names, number of texts, hidden row names. */
  sections: string[]; menus: string[]; strings: number; hide: string[];
  /** Command names, the title of its own page, and whether its code is JavaScript. */
  commands?: string[]; page?: string | null; script?: boolean;
  /** Its page has a button in the title bar. */
  topbar?: boolean;
  /** Places where its code shows its own HTML (plugins/slots.rs), with their titles. */
  slots?: { place: string; title: string }[];
  /** Credentials it needs, as readable lines. */
  setup: string[];
  /** What its look changes (font, corners, pictures, style sheet, app icon), if it has one. */
  look?: {
    /** Glyph's font name, "file" for the plugin's own font, or "". */
    font: string; mono?: string; app_icon?: boolean; layout?: boolean; splash?: boolean;
    radius: number | null; radii?: Record<string, number>; spacing?: number | null; spacings?: Record<string, number>; backgrounds: number; css: boolean; assets?: number; icons?: number;
    home?: boolean; sidebar?: boolean; tabs?: boolean; shell?: boolean; sidebar_position?: string;
    /** Names of the icons it replaces, and its startup animation picture. */
    icon_names?: string[]; splash_art?: string[] | null;
    /** Its files on GitHub (at the listed commit), to show them; null for local plugins. */
    preview?: { app_icon: string | null; icons: Record<string, string>; backgrounds: string[] } | null;
  } | null;
  /** Glyph's text keys it replaces. */
  replaces?: string[];
  /** Earlier checked versions, newest first (glyph_core::plugins::VersionRef). */
  versions?: PluginVersion[];
  /** The newest earlier version that fits this Glyph when the newest does not. */
  fitting?: string | null;
  /** The plugin's own picture: on GitHub for the catalog, a data: address once installed. */
  icon?: string | null;
  /** kind "bundle": the plugins it installs with it, as the catalog knows them. */
  bundle?: PluginBundleMember[] | null;
}

/** One plugin of a bundle (plugins.rs bundle_json). */
export interface PluginBundleMember {
  id: string; repo: string; name: string | null; kind: string | null;
  found: boolean; installed: boolean; installable: PluginListing["installable"] | null;
  code: boolean; checked: boolean; official?: boolean; permissions: string[];
}

export interface PluginVersion {
  version: string; rev: string; min_app: string | null; max_app: string | null; changes: string;
  code: boolean; permissions: string[];
  /** Fits this Glyph's version. */
  fits: boolean;
}

export interface PluginInstalled extends PluginListing {
  /** Dropped into the plugins folder by hand (a maker's plugin). */
  local: boolean;
  /** Kept strictly on this device (not synced across account devices). */
  local_only?: boolean;
  /** Synced across signed-in devices. */
  synced?: boolean;
  enabled: boolean;
  /** Has its own settings page (a tab under Plugins). */
  has_page: boolean;
  missing_credentials: boolean;
  /** Why its code stopped. */
  stopped: string | null;
  /** Last lines the code logged (local plugins). */
  log: string[];
  /** A newer version is in the catalog (or a newer earlier one that fits). */
  update: PluginListing | null;
  /** Newest version in the catalog. */
  latest?: string | null;
  /** Unix seconds; 0 for local plugins. */
  installed_at?: number;
  /** Parts of the look that don't work (missing file, wrong app icon size …). */
  look_problems?: string[];
}

export interface PluginCatalog { checked: PluginListing[]; community: PluginListing[]; partial: boolean }

export interface PluginItem {
  id: string;
  kind: "toggle" | "slider" | "select" | "text" | "button" | "link" | "progress" | "note";
  /** Already in the user's language and with the plugin's patches applied. */
  label: string; desc: string; caption: string; url: string; unit: string;
  min?: number; max?: number; step?: number;
  options: { value: string; label: string }[];
  value: unknown;
  status?: string | null;
  disabled?: boolean;
  secret?: boolean;
  configured?: boolean;
}

export interface PluginSection {
  plugin: string; plugin_name: string;
  /** Glyph page it joins ("playback", "playback.content", "audio", ..., "own"). */
  page: string;
  title: string;
  /** Label key of the Glyph row it goes under ("" = at the end). */
  after: string;
  items: PluginItem[];
}

export interface PluginUiState {
  /** Label keys of Glyph rows plugins hide. */
  hidden: string[];
  sections: PluginSection[];
  /** Plugins with their own settings page (tab order). */
  pages: { id: string; name: string }[];
  /** Texts plugins bring, by language. */
  strings: Record<string, Record<string, string>>;
  /** Looks of the enabled plugins (skin.ts). */
  looks?: import("../skin").PluginLook[];
  /** Menu entries, commands and pages of running plugins (plugin-extras.svelte.ts). */
  menus?: PluginMenuEntry[];
  commands?: PluginCommand[];
  views?: PluginTopView[];
  /** Slots of running plugins and what they show (plugin-slots.svelte.ts). */
  slots?: PluginSlot[];
  /** How plugins change song rows (plugins/decor.rs, plugin-songs.svelte.ts). */
  songs?: import("../plugin-songs.svelte").SongDecos;
  /** A running plugin hears which songs show (`songs_shown`). */
  songs_listen?: boolean;
  /** Own pictures of the enabled plugins, by id (data: addresses). */
  icons?: Record<string, string>;
}

/** A plugin's own page; `topbar`: it has a button in the title bar (PluginTopButton.svelte). */
export interface PluginTopView {
  id: string; title: string; topbar?: boolean;
  /** Glyph icon name of its button and sidebar entry (null: the plugin's own picture). */
  icon?: string | null;
  /** What its code shows beside the button (`ui.status`). */
  status?: { text?: string | null; icon?: string | null; color?: string | null; tip?: string } | null;
}

/** A place where a running plugin shows its own HTML in a locked box
 *  (`ui.slot`, PluginSlot.svelte); `html` null: empty, nothing is shown. */
export interface PluginSlot {
  plugin: string; plugin_name: string; id: string; place: string; title: string;
  /** Tallest it grows, in CSS pixels. */
  max_height: number;
  html: string | null;
}

/** A plugin's entry in a menu; picking it sends the plugin a `menu` event. */
export interface PluginMenuEntry { plugin: string; plugin_name: string; id: string; label: string; menu: "song" | "playlist" | "artist" | "album" }

/** A plugin command: in the quick search, optionally on a shortcut (`ctrl+shift+l`). */
export interface PluginCommand { plugin: string; plugin_name: string; id: string; label: string; shortcut: string | null }

/** What a plugin page shows (`ui.page`): plain texts only. */
export interface PluginView {
  title: string;
  text: string;
  empty: string;
  rows: { id: string; title: string; subtitle: string; value: string; actions: { id: string; label: string }[] }[];
  /** Free content, already rewritten into safe tags by the backend (plugins/decor.rs). */
  html?: string;
}

// ---- account (glyph_core::account, glyph_protocol) -------------------
export type LibraryCrypto = "guest" | "starting" | "encrypted" | "escrow" | "locked";

export interface AccountDevice { id: string; name: string; platform: string; last_seen: number; current: boolean; approximate_location?: string | null; service?: string }

export interface AccountStatus {
  /** The server offers accounts (null = not checked yet). */
  available: boolean | null;
  /** The configured server is the official one. */
  official: boolean;
  signed_in: boolean;
  handle: string;
  has_password: boolean;
  device_limit: number;
  crypto: LibraryCrypto;
  merge_pending: boolean;
  syncing: boolean;
  sync_error: string | null;
  /** Unix ms of the last sync, null = never. */
  last_sync: number | null;
  sync_pending: number;
  devices: AccountDevice[] | null;
  devices_error: string | null;
  /** Space the account uses on the server (null: unknown or no limit there). */
  storage?: { used_bytes: number; limit_bytes: number } | null;
}

export interface LoginStart { login_id: string; user_code: string; url: string; expires_in_s: number }
export type LoginPoll = { state: "pending" | "device_limit" | "expired" } | { state: "done"; handle: string };

export interface PrivacyLine { area: string; level: "encrypted" | "local" | "decryptable" | "visible" | "public"; note: string | null }
export interface PrivacyEvent { at: number; code: string; detail: string; alarm: boolean }
export interface PrivacyReport { lines: PrivacyLine[]; events: PrivacyEvent[]; has_password: boolean }

export interface ProfileSettingsData {
  display_name?: string | null;
  setup_done?: boolean | null;
  avatar: string | null; banner: string | null;
  public: boolean; show_recent: boolean;
  /** Most played songs are shown on the profile. */
  show_top?: boolean;
  /** The song playing now is shown on the profile. */
  show_now?: boolean;
  /** The top artists are shown on the profile. */
  show_artists?: boolean;
  taste_match?: import("../api/types").TasteMatchAudience;
  /** New followers must ask first and wait until I accept. */
  follow_requests?: boolean;
  blocked?: string[];
  /** Ids of the playlists shown on the profile, in order. */
  playlists: string[];
  /** Order of profile sections. */
  sections?: import("../api/types").ProfileSection[];
  /** Picture URLs (avatar, banner), if any. */
  avatar_url?: string | null; banner_url?: string | null;
  /** Links to other services, in order. */
  links?: ProfileLink[];
  /** Profile colour, `#rrggbb`. */
  color?: string | null;
  /** Supporter crown tier (1..4), if the user donated or has the supporter badge. */
  supporter_tier?: number | null;
}

/** A link on a profile (`discord`, `website`, `github`, `x`, `instagram`). */
export interface ProfileLink { kind: string; value: string; plate?: boolean }

// ---- storage ---------------------------------------------------------
export interface StorageStats {
  covers: number; downloads: number; lyrics: number; catalog: number; streams: number;
  data_dir: string; default_download_dir: string; local_songs: number;
}

// ---- yt-dlp ----------------------------------------------------------
export interface YtDlpStatus {
  path: string | null; version: string | null; js_runtime: string | null;
  can_install: boolean; managed: boolean;
  update_available: boolean | null; latest_version: string | null; update_error: string | null;
}

export interface RdlpStatus {
  path: string | null;
  version: string | null;
  can_install: boolean;
  managed: boolean;
  update_available: boolean | null;
  latest_version: string | null;
  update_error: string | null;
}

// ---- updates (UpdateStatus of the backend) ---------------------------
export type UpdateState =
  | { kind: "none" } | { kind: "up_to_date"; current: string } | { kind: "skipped" }
  | { kind: "available"; version: string; can_self_install: boolean; html_url: string; release_package: boolean; downgrade?: boolean; notes?: string };

// ---- connection / servers --------------------------------------------
export interface ConnTestResult { ok: boolean; text: string; auth_required?: boolean }

export interface DeviceDiscovery { found: number; searching: boolean; playing: string | null; error: string | null }
export interface MpdStatus { connected: string | null; error: string | null }
export interface McpSession {
  id: string;
  name: string;
  client_name: string;
  site?: string | null;
  kind: string;
  created_at: number;
  last_used_at?: number | null;
}
export interface McpInfo { url: string | null; token: string | null; config: string | null; error: string | null; relay_running: boolean; token_loading: boolean; local_override?: boolean; synced?: boolean; sessions?: McpSession[] }

// ---- migrate (glyph_core::import::accounts) --------------------------
export type MigrateService = "liner" | "spotify" | "youtube" | "soundcloud" | "deezer" | "lastfm" | "files";
export type MigrateTarget =
  | { kind: "liked" }
  | { kind: "playlist"; id: string }
  | { kind: "new_playlist"; name?: string | null; draft_id?: string | null };
export interface MigrateCollection {
  id: string;
  kind: "liked" | "playlist" | "albums" | "artists";
  name: string;
  hint: string;
  count: number | null;
  cover?: string | null;
  followed: boolean;
  default_on: boolean;
}
export interface MigrateOverview { account: string; collections: MigrateCollection[]; notes: string[]; done_before: string[] }
export interface MigrateTotals {
  songs: number;
  matched: number;
  unsure: number;
  deferred?: number;
  liked: number;
  playlists: number;
  albums: number;
  artists: number;
  failed: number;
}
export interface MigrateRunItem {
  id: string;
  name: string;
  kind: "liked" | "playlist" | "albums" | "artists";
  cover?: string | null;
  status: "queued" | "reading" | "matching" | "done" | "failed" | "skipped";
  count: number | null;
  added: number;
  matched: number;
  total_songs: number;
  deferred: number;
  playlist_id?: string | null;
  error?: string | null;
}
export interface MigrateProgress {
  state: "idle" | "running" | "finished";
  service?: MigrateService | null;
  phase?: "reading" | "matching";
  index: number;
  lists: number;
  current: string;
  done: number;
  total: number;
  elapsed_ms?: number;
  totals: MigrateTotals;
  items?: MigrateRunItem[];
  failed: [string, string][];
  notes: string[];
  cancelled: boolean;
  stopping: boolean;
  /** Short progress text of the move ("[#####-----] 12/24"). */
  bar: string;
}
export interface MigrateResume { service: MigrateService; done: number; all: number; account: string }

/** How the backend is connected (server_info). */
export interface ServerInfo {
  kind: "server" | "direct" | "incompatible" | "offline";
  url?: string; version?: string; protocol?: number; reason?: string;
  /** The server wants an access token. */
  auth_required: boolean;
  /** Settings of the discord row: a built-in application id exists. */
  discord_builtin?: boolean;
}

/** Live Discord Rich Presence status for mobile (relay and direct gateway). */
export interface DiscordStatus {
  mode: "relay" | "direct" | string;
  state: "disconnected" | "connecting" | "connected" | "auth_failed" | string;
  username: string | null;
  error: string | null;
  has_token: boolean;
  desktop_name: string | null;
  signed_in: boolean;
  can_login: boolean;
}

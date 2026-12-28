//! `config.toml` in the app config dir (`dirs::config_dir()/glyph/`).
//! API keys come from here or from env vars (`GLYPH_YOUTUBE_KEY`, ...), never from code.

use glyph_protocol::ProviderId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Public Glyph server used when `server_url` is empty, so nobody has to set
/// anything up. `server_url = "off"` switches to direct mode.
/// A test build (`GLYPH_DEBUG=1`) uses the test copy, `api.debug.glyph.my`.
pub const DEFAULT_SERVER_URL: &str = glyph_protocol::glyph_origin!("api");
/// Earlier addresses of the public server; a saved copy of either means the default.
const OLD_SERVER_URLS: &[&str] = &[
    "https://glyph-server.glyphmusic.workers.dev",
    "https://server.glyphmusic.workers.dev",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Empty = the public Glyph server ([`DEFAULT_SERVER_URL`]); "off" = direct mode.
    pub server_url: String,
    /// Service domain for links and updates ("" = `glyph.my`, see
    /// [`glyph_protocol::service`]). Never synced: it belongs to this device.
    pub service_domain: String,
    /// "" = system language; otherwise a supported code ("en", "de", "ru",
    /// "es", "fr", "pt", "it", "pl", "tr", "uk", "af").
    pub language: String,
    pub keys: ApiKeys,
    pub providers: ProvidersConfig,
    pub visuals: VisualsConfig,
    pub updates: UpdatesConfig,
    pub audio: AudioConfig,
    pub storage: StorageConfig,
    /// Connections to other apps on this computer.
    pub integrations: IntegrationsConfig,
    /// What "Copy link" / "Share" put on the clipboard.
    pub sharing: SharingConfig,
    /// Player state kept across restarts (volume, shuffle, ...).
    pub player: PlayerPrefs,
    /// How playback behaves (shuffle style).
    pub playback: PlaybackConfig,
    /// How lists are sorted.
    pub lists: ListsConfig,
    /// Opt-in listening statistics (listening time, top artists), synced
    /// across the user's devices when signed in.
    pub stats: StatsConfig,
    /// Personalized music taste engine: local profile, Daily Mixes, and
    /// optional server-side collaborative filtering (opt-out in Settings).
    pub taste: TasteConfig,
    /// Model Context Protocol server: lets AI assistants control Glyph.
    pub mcp: McpConfig,
    /// Play on an MPD (Music Player Daemon) server instead of this computer.
    pub mpd: MpdConfig,
    /// Speakers, TVs and players on the local network (Chromecast,
    /// UPnP/DLNA, Sonos, MPD, AirPlay).
    pub devices: DevicesConfig,
    /// Plugins from GitHub (Settings -> Plugins).
    pub plugins: PluginsConfig,
    /// Starting with the computer (desktop only; never synced or shared:
    /// it belongs to this machine).
    pub desktop: DesktopConfig,
    /// Player bar, Now Playing and shortcuts on this device (never synced:
    /// screens and keyboards differ between devices).
    pub ui: UiConfig,
    /// Music folders on this computer (never synced or shared).
    pub local: LocalConfig,
    /// Phone notifications (Android): a new Glyph version, new releases of
    /// artists you follow.
    pub notifications: NotificationsConfig,
    /// Which settings this device keeps for itself instead of syncing them
    /// with the account (Settings > Account > Sync). Never synced.
    pub sync: SyncPrefs,
    /// Keys as they stand in the file (before env overrides), so `save()` never
    /// writes env-provided secrets to disk.
    #[serde(skip)]
    #[doc(hidden)]
    pub file_keys: Option<ApiKeys>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiKeys {
    pub youtube: Option<String>,
    pub jamendo_client_id: Option<String>,
    pub soundcloud_client_id: Option<String>,
    pub spotify_client_id: Option<String>,
    pub spotify_client_secret: Option<String>,
    pub lastfm: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProvidersConfig {
    /// Query providers directly from this device instead of the Glyph server.
    pub local_search: bool,
    /// Where YouTube audio is resolved; kept local to this device.
    pub youtube_mode: YouTubeMode,
    pub youtube_only: bool,
    pub enabled: Vec<ProviderId>,
    /// Full-source priority for the resolver.
    pub priority: Vec<ProviderId>,
    /// Max YouTube `search.list` calls per day (each costs 100 of 10 000 quota units).
    pub youtube_daily_searches: u32,
    /// yt-dlp executable for local YouTube playback. `None` = `yt-dlp` on
    /// PATH, else the copy installed from settings (data dir).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ytdlp_path: Option<String>,
    /// Which extractor plays YouTube on this computer.
    pub extractor: Extractor,
    /// r-dlp executable. `None` = `r-dlp` on PATH, else the copy installed
    /// from settings (data dir).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rdlp_path: Option<String>,
}

/// Program that finds YouTube audio on this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Extractor {
    /// yt-dlp (Python, the reference implementation).
    YtDlp,
    /// r-dlp: Glyph's own extractor, downloaded separately when selected;
    /// it starts much faster than yt-dlp.
    #[default]
    RDlp,
}

/// Shuffle style (Settings > Playback).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShuffleStyle {
    /// Spreads artists out and keeps lately played songs for the end.
    #[default]
    Smart,
    /// Every order equally likely.
    Random,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackConfig {
    pub shuffle: ShuffleStyle,
    /// A song without a playable source is skipped (off: playback stops
    /// on it and says so).
    pub skip_unplayable: bool,
    /// Searches longer for a song's source (more tries, other search
    /// wordings, a short wait between) before giving up on it.
    pub patient_search: bool,
    /// Pause when another app starts playing sound (a video, another
    /// music app, a voice message).
    pub pause_for_others: bool,
    /// After such a pause, play on when the other sound stops: not after a
    /// music app, and not when it played longer than a few minutes.
    pub resume_after_others: bool,
    /// Extra buttons in the phone's media player. Android shows at most the
    /// first two entries because the media card has two extra slots.
    #[serde(default, deserialize_with = "deserialize_media_buttons")]
    pub media_buttons: Vec<MediaButton>,
}

/// Extra buttons in the phone's media player (notification, lock screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaButton {
    /// One button: add to / remove from Liked Songs.
    Like,
    /// Save the current song for offline playback.
    Download,
    /// Toggle shuffle.
    Shuffle,
    /// Cycle repeat mode.
    Repeat,
    /// Cycle through the Sound menu presets and saved song effects.
    #[serde(alias = "speed_up", alias = "slow_down")]
    Speed,
}

impl Default for MediaButton {
    fn default() -> Self { Self::Like }
}

pub fn deserialize_media_buttons<'de, D>(deserializer: D) -> Result<Vec<MediaButton>, D::Error>
where D: serde::Deserializer<'de> {
    use serde::de::Error;
    let value = serde_json::Value::deserialize(deserializer)?;
    let mut buttons = match value {
        serde_json::Value::String(s) => match s.as_str() {
            "like" => vec![MediaButton::Like],
            "modes" => vec![MediaButton::Shuffle, MediaButton::Repeat],
            _ => return Err(D::Error::custom("invalid media_buttons preset")),
        },
        serde_json::Value::Array(_) => serde_json::from_value(value).map_err(D::Error::custom)?,
        serde_json::Value::Null => Vec::new(),
        _ => return Err(D::Error::custom("media_buttons must be an array")),
    };
    // Aliases for the old speed buttons can collapse into the same first slot.
    buttons.dedup();
    // Android exposes exactly two custom media-action slots. Keep the saved
    // configuration aligned with what the player can actually show.
    buttons.truncate(2);
    Ok(buttons)
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            shuffle: ShuffleStyle::default(),
            skip_unplayable: true,
            patient_search: false,
            pause_for_others: true,
            resume_after_others: true,
            media_buttons: vec![MediaButton::Like],
        }
    }
}

/// Order of a list's songs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListSort {
    /// The list's own order (playlists: as arranged; liked: newest first).
    #[default]
    Custom,
    Title,
    Artist,
    Album,
    /// Shortest first.
    Duration,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListsConfig {
    /// Per list (the app's list id, e.g. `liked`, `playlist:<id>`); lists
    /// not named keep their own order.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sort: BTreeMap<String, ListSort>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MpdConfig {
    /// Songs play on MPD (Glyph is the remote).
    pub enabled: bool,
    /// `host[:port]` or `password@host[:port]`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicesConfig {
    /// Look for playback devices on the local network in the background.
    pub discovery: bool,
}

impl Default for DevicesConfig {
    fn default() -> Self {
        Self { discovery: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopConfig {
    /// Glyph starts when the user signs in to the computer.
    pub autostart: bool,
    /// Such a start stays in the background (system tray icon) instead of
    /// opening the window.
    pub start_in_tray: bool,
    /// A music link copied in another app (Spotify, YouTube, ...) is
    /// offered when the Glyph window gets the focus ("Add to Glyph?").
    pub clipboard_links: bool,
    /// The Stream Deck plugin on this computer may control Glyph.
    pub stream_deck: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self { autostart: false, start_in_tray: false, clipboard_links: true, stream_deck: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    /// Seconds one mouse-wheel notch over the seek bar jumps (0 = off).
    pub wheel_seek_s: u32,
    /// Volume change per mouse-wheel notch over the volume bar, in
    /// percent (0 = off).
    pub wheel_volume_pct: u32,
    /// Download button for the playing song in Now Playing.
    pub np_download: bool,
    /// Lyrics next to the cover in Now Playing (Ctrl+L switches too).
    pub np_lyrics: bool,
    /// Single-line synced lyric between cover and title in mobile Now Playing.
    pub np_lyric_line: bool,
    /// Cover-derived accent tint in mobile Now Playing and the mini bar.
    pub np_cover_color: bool,
    /// Slowly moving colour from the playing song's cover behind desktop
    /// Now Playing (song + lyrics, lyrics only, zen). Off: the normal background.
    pub np_cover_bg: bool,
    /// Now Playing background mode: "cover" (moving cover colors), "artist"
    /// (full-bleed artist picture), or "off" (normal background). Empty falls
    /// back to `np_cover_bg`.
    #[serde(default)]
    pub np_bg: String,
    /// Colour wash behind the top of playlists, albums and mixes (from
    /// their cover). Off: the top stays plain.
    pub list_glow: bool,
    /// Shortcuts the user changed: action id (the app's shortcut list) ->
    /// key in GPUI syntax ("ctrl-shift-z"), "" = no key. Actions not named
    /// keep their default key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<String, String>,
    /// "Show in folder" button on the toast of a finished download.
    pub reveal_downloads: bool,
    /// Text size factor (0.9 ..= 1.3).
    pub text_scale: f32,
    /// Song suggestions: "Recommended" under your own playlists and the
    /// Recommended row on the home page. Off: both are hidden.
    pub recommendations: bool,
    /// Shake the phone on mobile to open the quick feedback sheet.
    pub shake_feedback: bool,
    /// Interface font: "figtree" (default), "onest", or "inter".
    #[serde(default = "default_font")]
    pub font: String,
    /// Icon style: "filled" (default) or "outline".
    #[serde(default = "default_icon_style")]
    pub icon_style: String,
    /// Whether the one-time notice about the refreshed UI (font & icons) has
    /// already been seen or does not apply to a fresh install.
    #[serde(default)]
    pub ui_style_notice_seen: bool,
    /// Side of the sidebar (desktop) and of the profile button (mobile):
    /// "left", "right", or empty (a plugin look decides, else left).
    #[serde(default)]
    pub sidebar_side: String,
    /// Where the desktop player bar sits: "bottom", "top", or empty (a
    /// plugin look decides, else bottom).
    #[serde(default)]
    pub player_position: String,
}

fn default_font() -> String { "figtree".to_string() }
fn default_icon_style() -> String { "filled".to_string() }

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            wheel_seek_s: 5,
            wheel_volume_pct: 5,
            np_download: true,
            np_lyrics: true,
            np_lyric_line: true,
            np_cover_color: true,
            np_cover_bg: true,
            np_bg: String::new(),
            list_glow: true,
            keys: BTreeMap::new(),
            reveal_downloads: true,
            text_scale: 1.0,
            recommendations: true,
            shake_feedback: true,
            font: default_font(),
            icon_style: default_icon_style(),
            ui_style_notice_seen: false,
            sidebar_side: String::new(),
            player_position: String::new(),
        }
    }
}

impl UiConfig {
    /// Text size factor within the supported range.
    pub fn text_scale(&self) -> f32 {
        if self.text_scale.is_finite() { self.text_scale.clamp(0.9, 1.3) } else { 1.0 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalConfig {
    /// Folders whose audio files show under "Local files" (read in place,
    /// never copied or uploaded).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// Folders of "Local files" added to the library on this device, with
    /// their own name and icon; pinned ones also show in the sidebar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shortcuts: Vec<LocalShortcut>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalShortcut {
    pub path: String,
    /// Shown name; `None` = the folder's own name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Icon name; `None` = folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub pinned: bool,
    /// Library folder (its id) it sits in on this device; `None` = top level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, from = "StatsRaw")]
pub struct StatsConfig {
    /// On for new installs; the user can turn it off (which deletes them).
    pub enabled: bool,
    /// Saved after statistics became on by default (0.15.4). An older
    /// "off" (local or synced from the account) was only the old default,
    /// so it is turned on once; an "off" saved after that stays off.
    pub default_on: bool,
}

impl Default for StatsConfig {
    fn default() -> Self {
        Self { enabled: true, default_on: true }
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct StatsRaw {
    enabled: bool,
    default_on: bool,
}

impl Default for StatsRaw {
    fn default() -> Self {
        Self { enabled: true, default_on: false }
    }
}

impl From<StatsRaw> for StatsConfig {
    fn from(r: StatsRaw) -> Self {
        Self { enabled: r.enabled || !r.default_on, default_on: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TasteConfig {
    /// Master switch for music taste learning, recommendations, Radio, Search
    /// ranking, Daily Mixes, and the Taste Profile page. Default: `true`.
    pub enabled: bool,
    /// Server-first Taste Engine (default `true`): runs intent-aware
    /// recommendations, Daily Mixes, Radio continuation, tag caching, and
    /// collaborative filtering on the Glyph server. Turn off (opt-out) to keep
    /// Taste 100 % local on this device.
    pub server_collab: bool,
    /// Enrich artist affinities with genre, mood, and era tags (via server
    /// cache when server mode is on, or direct local lookup when opted out).
    pub metadata_enrichment: bool,
    /// Beta: Glyph Drift Radio. When the queue ends, radio keeps going from
    /// Glyph's own artist graph and the listener's reactions (finished songs
    /// pull, skips push away) instead of Last.fm similar tracks. Default: off.
    pub drift_radio: bool,
}

impl TasteConfig {
    /// True when Glyph Drift Radio (beta) replaces the classic radio at queue end.
    pub fn is_drift(&self) -> bool {
        self.enabled && self.drift_radio
    }

    /// True when the server-first Taste Engine is enabled (the default).
    pub fn is_server_mode(&self) -> bool {
        self.enabled && self.server_collab
    }

    /// True when the user opted out of server Taste and runs strictly locally.
    pub fn is_local_only(&self) -> bool {
        self.enabled && !self.server_collab
    }
}

impl Default for TasteConfig {
    fn default() -> Self {
        Self { enabled: true, server_collab: true, metadata_enrichment: true, drift_radio: false }
    }
}

/// Where AI assistants reach Glyph's MCP server.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpMode {
    /// `http://127.0.0.1:<port>/mcp` on this computer.
    #[default]
    Local,
    /// Through the Glyph server (signed in only): the server relays tool
    /// calls to this app.
    Server,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginsConfig {
    /// Install newer versions of installed plugins when the catalog is
    /// loaded (start-up, at most hourly). Off: they wait for "Update".
    pub auto_update: bool,
    /// The user ticked "Don't show again" on the warning before a first
    /// install (plugins come from other people, at their own risk).
    pub skip_install_warning: bool,
    /// Order of the catalog (remembered between visits).
    pub sort: crate::plugins::Sort,
    /// Installed plugins switched off (their code does not run, their texts,
    /// hidden rows, menus and settings are gone until switched on).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled: Vec<String>,
    /// Installed plugins kept at their version: no automatic updates and
    /// none from "Update all" (set when going back to an earlier version).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<String>,
    /// Plugins the user picked to win a conflict (two plugins change the
    /// same thing): earlier wins. Plugins not listed come after, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    /// Plugin ids kept strictly on this device (not synced to or from the account).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_only: Vec<String>,
    /// Parts of a plugin where the user keeps their own setting while the
    /// plugin is on ("<plugin>/<part>": font, mono, corners, splash,
    /// sidebar_position, layout, icons, texts, background); the UI leaves
    /// those parts of its look and texts out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<String>,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self {
            auto_update: true,
            skip_install_warning: false,
            sort: crate::plugins::Sort::default(),
            disabled: Vec::new(),
            held: Vec::new(),
            order: Vec::new(),
            local_only: Vec::new(),
            own: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    pub enabled: bool,
    pub mode: McpMode,
    /// When true (desktop "On this computer" mode), this device keeps its own
    /// separate MCP enabled/access settings and neither overwrites nor adopts
    /// the account-synced MCP settings.
    #[serde(default)]
    pub local_override: bool,
    /// Local port (loopback only).
    pub port: u16,
    /// Bearer token clients must send (generated on first use).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    /// What assistants may do per area (none / read / write). The app
    /// enforces it for the local server and the server relay alike.
    pub access: glyph_protocol::mcp::Permissions,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            #[cfg(target_os = "android")]
            mode: McpMode::Server,
            #[cfg(not(target_os = "android"))]
            mode: McpMode::Local,
            local_override: false,
            port: 39_571,
            token: String::new(),
            access: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YouTubeMode {
    #[default]
    Local,
    Server,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualsConfig {
    /// 0.0..=1.0
    pub intensity: f32,
    pub music_reactivity: f32,
    pub ascii_covers: bool,
    /// Particle animation that forms the logo at startup.
    pub startup_animation: bool,
    /// ASCII effects: new text and pictures decode in, loading placeholders
    /// shimmer as ASCII. Off: things just appear, placeholders are plain boxes.
    pub ascii_effects: bool,
    /// Colour theme id (accent, background glow, base): see the app's
    /// `theme::THEMES`, or `plugin:<id>` for an installed theme plugin.
    pub theme: String,
    /// Pause the glow and background videos while Glyph is inactive.
    pub throttle_unfocused: bool,
    /// Shape of the background glow: "" = a new one with every song, else
    /// one shape always ("strahl", "band", "sonnenaufgang", "horizont", "solid").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub glow_shape: String,
    /// Colour of the "solid" background as "#rrggbb"; "" = the theme's
    /// base colour.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub solid_color: String,
    /// Full effects target 60 fps. Performance mode targets 24 fps on a
    /// coarser grid and disables ASCII effects and blur behind panels.
    /// Each device keeps its own choice.
    #[serde(default)]
    pub performance_mode: bool,
    /// Who draws the background animation: "" (or "gpu") the graphics card,
    /// with the processor as the fallback where WebGL 2 is missing; "cpu"
    /// the processor only. Stays on this device (not synced), like
    /// performance mode.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub render_mode: String,
    /// The graphics card failed to draw the background on this device (a
    /// failed check, errors or a black picture), so the processor draws it
    /// and the GPU choice is locked until "Try again" in Settings >
    /// Appearance > Animations. Stays on this device (not synced).
    #[serde(default)]
    pub gpu_blocked: bool,
    /// Picture behind everything instead of the glow: "" = none,
    /// `own:<name>` (one the user added, see `backgrounds.rs`) or
    /// `plugin:<id>/<n>` (the n-th picture of a plugin's `look`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bg_image: String,
    /// How much the picture is darkened so text stays readable, 0..=0.9.
    #[serde(default = "default_bg_dim")]
    pub bg_dim: f32,
    /// Blur of the picture, 0..=1 (1 = very soft).
    #[serde(default = "default_bg_blur")]
    pub bg_blur: f32,
    /// Text contrast mode over the background: "" / "auto" (adapts to background
    /// brightness), "light" (light text), or "dark" (dark text).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub contrast: String,
    /// Explanations of settings show as small text under the label, like on
    /// phones, instead of behind an (i) you hover. Meant for plugins and AI
    /// helpers (`settings.set` / `set_settings`); phones always do this.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inline_tips: bool,
    /// Parts plugins add that the user hid (right-click > Hide), as
    /// `<plugin id>/<part>`: `page` (sidebar entry), `topbar` (title bar
    /// button), `search` (its page in search), `cmd:<id>` (a command in
    /// search). Shown again from the menu or Settings > Plugins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_hidden: Vec<String>,
}

/// Settings groups this device keeps for itself (see
/// `settings_sync::GROUPS`). Stays on this device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncPrefs {
    /// Group ids kept on this device ("background", "eq", ...).
    pub local: Vec<String>,
    /// The account's values of the kept groups, as last seen: pushed in
    /// their place so this device never overwrites the others. Kept by the
    /// app, not the UI.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub held: std::collections::BTreeMap<String, serde_json::Value>,
}

fn default_bg_dim() -> f32 {
    0.35
}

fn default_bg_blur() -> f32 {
    0.4
}

/// Settings > Notifications. The plain fields say which kinds notify you (on
/// Android each also has its own channel); the `center_*` fields say which
/// kinds show in the notification center behind the bell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationsConfig {
    /// "Glyph x.y is ready".
    pub app_updates: bool,
    /// "New from <artist>" for artists you follow.
    pub new_releases: bool,
    /// "<owner> invites you to a playlist".
    pub invites: bool,
    /// "<someone> joined your playlist".
    pub activity: bool,
    /// Show the notification bell in the top bar.
    pub bell: bool,
    /// Notification center: invites.
    pub center_invites: bool,
    /// Notification center: someone joined your playlist.
    pub center_activity: bool,
    /// Notification center: new releases from artists you follow.
    pub center_releases: bool,
    /// Notification center: a new Glyph version.
    pub center_updates: bool,
    /// Ids of notifications already seen (synced with the account, newest last).
    pub read: Vec<String>,
    /// Ids of notifications removed from the center (and new releases hidden
    /// on Home). Synced with the account, newest last.
    pub dismissed: Vec<String>,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            app_updates: true,
            new_releases: true,
            invites: true,
            activity: true,
            bell: true,
            center_invites: true,
            center_activity: true,
            center_releases: true,
            center_updates: true,
            read: Vec::new(),
            dismissed: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatesConfig {
    /// `owner/repo` on GitHub.
    pub repo: String,
    pub check_on_start: bool,
    pub auto_install: bool,
    /// "stable" | "prerelease"
    pub channel: String,
}

/// Stream quality where a source offers several (Jamendo: mp31 / mp32 / ogg).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioQuality {
    /// Choose conservatively from recent measured transfers.
    Auto,
    /// Data saver (~96 kbps MP3).
    Low,
    /// ~128–160 kbps.
    Standard,
    /// Best the source offers.
    #[default]
    High,
}

impl AudioQuality {
    pub fn effective(self) -> Self {
        if self != Self::Auto { return self; }
        match glyph_protocol::network::class() {
            glyph_protocol::network::Class::Slow => Self::Low,
            glyph_protocol::network::Class::Standard => Self::Standard,
            glyph_protocol::network::Class::Fast => Self::High,
        }
    }

    pub fn server_name(self) -> &'static str {
        match self.effective() {
            Self::Low => "low", Self::High => "high", _ => "standard",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// Seconds two songs overlap (0 = off, max 20).
    #[serde(default)]
    pub crossfade_s: u32,
    pub quality: AudioQuality,
    /// Quality of offline downloads (High = lossless where the source has it).
    pub download_quality: AudioQuality,
    /// Upper bound across all offline download batches (1..=10).
    pub download_parallelism: usize,
    /// Reduce simultaneous downloads on slow or unmeasured connections.
    pub download_adaptive: bool,
    /// Overall loudness target.
    pub level: VolumeLevel,
    /// Level every song to the same loudness (no jumps between songs).
    pub normalize: bool,
    /// Leave out songs marked explicit.
    pub hide_explicit: bool,
    /// Mono, stereo, or spatial (multichannel and binaural HRTF rendering).
    pub channels: ChannelMode,
    /// Equalizer on, chosen preset (built-in key, `user:<name>`, or "custom"
    /// after manual changes) and the
    /// ten band gains in dB (32 Hz .. 16 kHz).
    pub eq_enabled: bool,
    pub eq_preset: String,
    pub eq_gains: Vec<f32>,
    /// Equalizer presets the user saved (selected as `user:<name>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eq_user_presets: Vec<crate::eq::EqPreset>,
    /// Extra bass (low shelf around 90 Hz) on top of the curve, in dB
    /// (-12 ..= 12).
    pub eq_bass_db: f32,
    /// Level taken off before the equalizer so boosts do not clip, in dB
    /// (0 ..= 12), on top of the room Glyph leaves by itself.
    pub eq_headroom_db: f32,
    /// Output device name; None = system default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_device: Option<String>,
    /// Per-song saved playback effects (synced with the account).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub fx_tracks: std::collections::BTreeMap<String, TrackAudioFx>,
}

/// Saved playback effects for a single track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackAudioFx {
    pub speed: f32,
    pub pitch: f32,
    pub link: bool,
    pub reverb: u8,
    /// Optional official version (e.g. Slowed / Super Slowed / Sped Up) chosen for this song.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<glyph_protocol::Track>,
}

impl Default for TrackAudioFx {
    fn default() -> Self {
        Self { speed: 1.0, pitch: 0.0, link: true, reverb: 0, version: None }
    }
}

impl TrackAudioFx {
    pub fn sanitized(self) -> Self {
        Self {
            speed: if self.speed.is_finite() { self.speed.clamp(0.5, 2.0) } else { 1.0 },
            pitch: if self.pitch.is_finite() { self.pitch.clamp(-12.0, 12.0) } else { 0.0 },
            link: self.link,
            reverb: self.reverb.min(100),
            version: self.version,
        }
    }
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            crossfade_s: 0,
            quality: AudioQuality::default(),
            download_quality: AudioQuality::default(),
            download_parallelism: 5,
            download_adaptive: true,
            level: VolumeLevel::Normal,
            normalize: true,
            hide_explicit: false,
            channels: ChannelMode::Stereo,
            eq_enabled: false,
            eq_preset: "flat".into(),
            eq_gains: vec![0.0; 10],
            eq_user_presets: Vec::new(),
            eq_bass_db: 0.0,
            eq_headroom_db: 0.0,
            output_device: None,
            fx_tracks: std::collections::BTreeMap::new(),
        }
    }
}

/// Moves configs still carrying the old muddy Bass Boost curve (which also
/// lifted 250–500 Hz) onto the current Bass Boost preset.
pub fn migrate_eq(audio: &mut AudioConfig) {
    if audio.eq_preset == "bass_boost" && audio.eq_gains == [6.0, 5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0] {
        if let Some(&(_, g)) = crate::eq::BUILTIN_PRESETS.iter().find(|&&(k, _)| k == "bass_boost") {
            audio.eq_gains = g.to_vec();
        }
    }
}

/// How sound reaches the speakers / headphones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelMode {
    /// Everything on both sides (one earbud, mono speakers).
    Mono,
    /// Normal two channels; multichannel files are mixed down.
    #[default]
    Stereo,
    /// Spatial: songs with a real multichannel version (5.1 / 7.1: a local
    /// file, the song's video, or another upload of it, see
    /// [`crate::spatial`]) play from it with their speaker positions,
    /// rendered binaurally (HRTF) for headphones. Stereo songs stay plain
    /// stereo: nothing is faked.
    Spatial,
}

/// Loud / Normal / Quiet (0 / -5 / -10 dB, or -11 / -14 / -19 LUFS when normalized).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeLevel {
    Loud,
    #[default]
    Normal,
    Quiet,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    /// Cover cache limit in MB; 0 = no limit.
    pub cache_limit_mb: u64,
    /// Data saver: small covers, feeds kept for hours, slower sync.
    pub data_saver: bool,
    /// Folder for downloads; `None` = Glyph's data folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_dir: Option<String>,
}

/// Player controls as the user left them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerPrefs {
    /// 0..=1.
    pub volume: f32,
    pub shuffle: bool,
    /// "off" | "all" | "one".
    pub repeat: String,
    /// Queue panel open.
    pub show_queue: bool,
    /// Mini player stays on top. No longer read: the mini players are
    /// always on top (kept so older config files still load).
    pub mini_on_top: bool,
    /// Mini player as the big card (else the slim bar).
    pub mini_large: bool,
    /// Size of the card (the user can resize it freely).
    pub mini_card_w: f32,
    pub mini_card_h: f32,
    /// A-B sections saved per song ("title|artist", lowercased): the song
    /// then plays only that part, over and over.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub saved_loops: BTreeMap<String, [f64; 2]>,
}

impl Default for PlayerPrefs {
    fn default() -> Self {
        Self { volume: 1.0, shuffle: false, repeat: "off".into(), show_queue: false, mini_on_top: true, mini_large: false, mini_card_w: 300.0, mini_card_h: 384.0, saved_loops: BTreeMap::new() }
    }
}

impl PlayerPrefs {
    /// The section saved for a song, keyed like the UI's `trackKey`.
    pub fn saved_loop(&self, title: &str, artist: &str) -> Option<(f64, f64)> {
        let key = format!("{}|{}", title.trim().to_lowercase(), artist.trim().to_lowercase());
        self.saved_loops.get(&key).map(|[a, b]| (*a, *b)).filter(|(a, b)| b > a)
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self { cache_limit_mb: 1024, data_saver: false, download_dir: None }
    }
}

/// Optional hooks into other apps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IntegrationsConfig {
    /// Show the song Glyph is playing in the user's Discord profile
    /// (Rich Presence). On by default on desktop.
    pub discord_presence: bool,
    /// Share a "Join Jam" button with the active Jam link in Discord Rich
    /// Presence. Off by default so private Jam codes are not exposed.
    pub discord_jam_invite: bool,
    /// Discord application ID whose name and assets the presence shows.
    /// Empty = the ID built into the app (see `glyph_core::discord`).
    pub discord_client_id: String,
    /// On desktop: relay songs played on another signed-in Glyph device (such
    /// as your phone) to local Discord Rich Presence while desktop is idle.
    pub discord_relay: bool,
    /// On desktop: how Discord Rich Presence is sent: `"local"` (through the
    /// locally installed Discord app via IPC) or `"direct"` (directly to
    /// Discord Gateway with a Discord token).
    pub discord_desktop_mode: String,
    /// On mobile / web: how Discord Rich Presence is sent: `"relay"` (through a
    /// running Glyph Desktop app) or `"direct"` (directly to Discord Gateway
    /// with a Discord token).
    pub discord_mobile_mode: String,
    /// Opt-in (at your own risk): store the Discord token end-to-end encrypted
    /// in your Glyph account so Direct mode can also use it on the web player
    /// or other signed-in devices. Off by default.
    pub discord_sync_token: bool,
}

/// Default section order for user profiles (`playlists`, `recent`).
pub fn default_profile_sections() -> Vec<String> {
    glyph_protocol::PROFILE_SECTIONS.iter().map(|s| (*s).to_string()).collect()
}

/// Keeps known profile section keys in order without duplicates and appends missing defaults.
pub fn normalize_profile_sections(order: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in order {
        if glyph_protocol::PROFILE_SECTIONS.contains(&s.as_str()) && !out.contains(s) {
            out.push(s.clone());
        }
    }
    for &def in glyph_protocol::PROFILE_SECTIONS {
        if !out.iter().any(|s| s == def) {
            out.push(def.to_string());
        }
    }
    out
}

/// Sharing songs, lists and artists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharingConfig {
    /// Signed in: "Copy link" makes a Glyph link (`glyph.my/p/<id>`) that
    /// plays in the browser, in Glyph and with `yt-dlp`. Off: the song's own
    /// link on its platform, and lists as a `glyph:playlist:` code.
    pub glyph_links: bool,
    /// Signed in: count listens and saved songs anonymously toward Glyph's
    /// "Most played" and "Most saved" community charts. Off: opt out and
    /// remove previously counted likes and plays on the server.
    pub community_charts: bool,
    /// Order of sections shown on the user's profile (`playlists`, `recent`).
    #[serde(default = "default_profile_sections")]
    pub profile_sections: Vec<String>,
}

impl Default for SharingConfig {
    fn default() -> Self {
        Self { glyph_links: true, community_charts: true, profile_sections: default_profile_sections() }
    }
}

impl Default for IntegrationsConfig {
    fn default() -> Self {
        Self {
            discord_presence: true,
            discord_jam_invite: false,
            discord_client_id: String::new(),
            discord_relay: true,
            discord_desktop_mode: "local".to_string(),
            // Android uses the official Discord Social SDK RPC by default.
            // Other clients keep Desktop Relay as their safe default.
            discord_mobile_mode: if cfg!(target_os = "android") { "direct" } else { "relay" }.to_string(),
            discord_sync_token: false,
        }
    }
}

impl Default for ProvidersConfig {
    fn default() -> Self {
        use ProviderId::*;
        Self {
            local_search: false,
            // YouTube first: with a local yt-dlp it plays full songs from this
            // machine (Deezer only has 30 s previews and often the wrong cut).
            // Without yt-dlp or an API key the YouTube provider simply is not
            // built. SoundCloud (embed player) stays opt-in.
            enabled: ProviderId::ALL.into_iter().filter(|p| !matches!(p, SoundCloud)).collect(),
            priority: vec![YouTube, Audius, Jamendo, SoundCloud],
            youtube_daily_searches: 90,
            ytdlp_path: None,
            // Search goes through the server (`local_search: false`), YouTube
            // audio plays from this device with r-dlp after its optional install.
            youtube_mode: YouTubeMode::Local,
            youtube_only: false,
            extractor: Extractor::RDlp,
            rdlp_path: None,
        }
    }
}

impl Default for VisualsConfig {
    fn default() -> Self {
        Self { intensity: 0.8, music_reactivity: 1.0, ascii_covers: false, startup_animation: true, ascii_effects: true, theme: "glyph".into(), throttle_unfocused: true, glow_shape: String::new(), solid_color: String::new(), performance_mode: false, render_mode: String::new(), gpu_blocked: false, bg_image: String::new(), bg_dim: default_bg_dim(), bg_blur: default_bg_blur(), contrast: String::new(), inline_tips: false, plugin_hidden: Vec::new() }
    }
}

/// Where the release workflow publishes (the app's own repository).
pub const RELEASES_REPO: &str = "glyphmusic/apps";

impl Default for UpdatesConfig {
    fn default() -> Self {
        Self {
            repo: RELEASES_REPO.into(),
            check_on_start: true,
            auto_install: false,
            channel: "stable".into(),
        }
    }
}

impl ApiKeys {
    fn blank_to_none(&mut self) {
        for k in [
            &mut self.youtube,
            &mut self.jamendo_client_id,
            &mut self.soundcloud_client_id,
            &mut self.spotify_client_id,
            &mut self.spotify_client_secret,
            &mut self.lastfm,
        ] {
            if k.as_deref().map(|s| s.trim().is_empty()).unwrap_or(false) {
                *k = None;
            }
        }
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl Config {
    /// UI language: the configured one, or the system language when empty;
    /// unsupported languages become "en".
    pub fn resolved_language(&self) -> &'static str {
        let configured = self.language.trim();
        if configured.is_empty() {
            Self::language_from_locale(sys_locale::get_locale().as_deref())
        } else {
            Self::language_from_locale(Some(configured))
        }
    }

    /// Maps a locale tag like "de-DE" / "ru_RU.UTF-8" to a supported language.
    pub fn language_from_locale(locale: Option<&str>) -> &'static str {
        let prefix = locale
            .unwrap_or("")
            .trim()
            .split(|c: char| c == '-' || c == '_' || c == '.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match prefix.as_str() {
            "de" => "de",
            "ru" => "ru",
            "es" => "es",
            "fr" => "fr",
            "pt" => "pt",
            "it" => "it",
            "pl" => "pl",
            "tr" => "tr",
            "uk" => "uk",
            "af" => "af",
            _ => "en",
        }
    }

    pub fn dir() -> PathBuf {
        if let Some(d) = crate::paths::demo_dir() {
            return d.join("config");
        }
        dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join(crate::paths::APP_DIR)
    }

    pub fn path() -> PathBuf {
        if crate::paths::demo_dir().is_none() {
            if let Some(p) = env("GLYPH_CONFIG") {
                return PathBuf::from(p);
            }
        }
        Self::dir().join("config.toml")
    }

    /// Missing file = defaults (and writes nothing). Env vars override keys.
    pub fn load() -> anyhow::Result<Self> {
        crate::paths::repair_private_data_files()?;
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &std::path::Path) -> anyhow::Result<Self> {
        let mut cfg = match crate::paths::read_private_to_string(path) {
            Ok(text) => Self::from_toml(&text)
                .map_err(|e| anyhow::anyhow!("invalid {}: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
            Err(e) => return Err(e.into()),
        };
        // Early configs named repositories that were renamed since.
        if matches!(cfg.updates.repo.trim(), "glyphmusic/glyph" | "glyphmusic/desktop") {
            cfg.updates.repo = RELEASES_REPO.into();
        }
        // The old Bass Boost also lifted 250-500 Hz (muffled sound): move
        // configs still on it to the new curve.
        migrate_eq(&mut cfg.audio);
        cfg.keys.blank_to_none();
        cfg.file_keys = Some(cfg.keys.clone());
        cfg.apply_env();
        glyph_protocol::service::set_domain(&cfg.service_domain);
        Ok(cfg)
    }

    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    /// Applies `GLYPH_*` environment overrides (non-empty values only).
    pub fn apply_env(&mut self) {
        let k = &mut self.keys;
        if let Some(v) = env("GLYPH_YOUTUBE_KEY") {
            k.youtube = Some(v);
        }
        if let Some(v) = env("GLYPH_JAMENDO_CLIENT_ID") {
            k.jamendo_client_id = Some(v);
        }
        if let Some(v) = env("GLYPH_SOUNDCLOUD_CLIENT_ID") {
            k.soundcloud_client_id = Some(v);
        }
        if let Some(v) = env("GLYPH_SPOTIFY_CLIENT_ID") {
            k.spotify_client_id = Some(v);
        }
        if let Some(v) = env("GLYPH_SPOTIFY_CLIENT_SECRET") {
            k.spotify_client_secret = Some(v);
        }
        if let Some(v) = env("GLYPH_LASTFM_KEY") {
            k.lastfm = Some(v);
        }
        if let Some(v) = env("GLYPH_SERVER_URL") {
            self.server_url = v;
        }
        if let Some(v) = env("GLYPH_SERVICE_DOMAIN") {
            self.service_domain = v;
        }
    }

    /// The server actually used: the public one when none is set, nothing
    /// (direct mode) for "off".
    pub fn effective_server_url(&self) -> &str {
        match self.server_url.trim() {
            "" => DEFAULT_SERVER_URL,
            u if OLD_SERVER_URLS.iter().any(|old| u.trim_end_matches('/').eq_ignore_ascii_case(old)) => DEFAULT_SERVER_URL,
            u if u.eq_ignore_ascii_case("off") || u.eq_ignore_ascii_case("direct") => "",
            u => u,
        }
    }

    pub fn save(&self) -> anyhow::Result<()> {
        self.save_to(&Self::path())
    }

    /// The user's own keys: what the file holds, never values that only exist
    /// because of an env var (those are neither saved nor synced).
    pub fn persisted_keys(&self) -> ApiKeys {
        let mut k = self.keys.clone();
        if let Some(f) = &self.file_keys {
            let mut env_cfg = Config::default();
            env_cfg.apply_env();
            let e = &env_cfg.keys;
            macro_rules! keep {
                ($field:ident) => {
                    if e.$field.is_some() && k.$field == e.$field {
                        k.$field = f.$field.clone();
                    }
                };
            }
            keep!(youtube);
            keep!(jamendo_client_id);
            keep!(soundcloud_client_id);
            keep!(spotify_client_id);
            keep!(spotify_client_secret);
            keep!(lastfm);
        }
        k
    }

    /// Replace the user's own keys (env overrides still win at runtime).
    pub fn set_persisted_keys(&mut self, keys: ApiKeys) {
        let mut keys = keys;
        keys.blank_to_none();
        self.file_keys = Some(keys.clone());
        self.keys = keys;
        let url = std::mem::take(&mut self.server_url);
        self.apply_env();
        self.server_url = url;
    }

    pub fn save_to(&self, path: &std::path::Path) -> anyhow::Result<()> {
        let mut out = self.clone();
        // Do not persist keys that only exist because of an env var.
        out.keys = self.persisted_keys();
        let text = toml::to_string_pretty(&out)?;
        crate::paths::write_private_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_defaults_partial_and_legacy_backcompat() {
        let old = Config::from_toml("").unwrap();
        assert_eq!(old.audio.download_parallelism, 5);
        assert!(old.audio.download_adaptive);
        assert!(!old.providers.youtube_only);
        assert!(old.providers.enabled.contains(&ProviderId::YouTube) && !old.providers.enabled.contains(&ProviderId::SoundCloud));
        assert!(old.providers.enabled.contains(&ProviderId::Audius) && old.providers.enabled.contains(&ProviderId::LrcLib));
        assert_eq!(old.providers.priority[0], ProviderId::YouTube);

        let edited = Config::from_toml("[audio]\ndownload_parallelism = 7\ndownload_adaptive = false\n[providers]\nyoutube_only = true\n").unwrap();
        assert_eq!(edited.audio.download_parallelism, 7);
        assert!(!edited.audio.download_adaptive);
        assert!(edited.providers.youtube_only);

        let partial = Config::from_toml("server_url = \"https://x.example\"\n[keys]\nyoutube = \"abc\"").unwrap();
        assert_eq!(partial.server_url, "https://x.example");
        assert_eq!(partial.keys.youtube.as_deref(), Some("abc"));
        assert!(partial.updates.check_on_start);
        assert_eq!(partial.providers.priority.len(), 4);

        let legacy_audio: Config = toml::from_str("[audio]\nquality = \"low\"\n").unwrap();
        assert_eq!(legacy_audio.player, PlayerPrefs::default());
        assert_eq!((legacy_audio.audio.download_quality, legacy_audio.audio.quality), (AudioQuality::High, AudioQuality::Low));

        let mut vis_cfg = Config::from_toml("[visuals]\nintensity = 0.42\n").unwrap();
        assert_eq!((vis_cfg.visuals.intensity, vis_cfg.visuals.music_reactivity), (0.42, 1.0));
        vis_cfg.visuals.music_reactivity = 0.0;
        let back = Config::from_toml(&toml::to_string(&vis_cfg).unwrap()).unwrap();
        assert_eq!((back.visuals.intensity, back.visuals.music_reactivity), (0.42, 0.0));
    }

    #[test]
    fn ui_sharing_integrations_and_local_defaults() {
        let c = Config::from_toml("").unwrap();
        assert_eq!(c.ui, UiConfig::default());
        assert_eq!((c.ui.wheel_seek_s, c.ui.wheel_volume_pct), (5, 5));
        assert!(c.ui.np_lyrics && c.ui.np_lyric_line && c.ui.np_cover_color && c.ui.list_glow && c.ui.np_download && c.ui.reveal_downloads && c.ui.shake_feedback);
        assert!(c.ui.keys.is_empty());
        assert!(c.local.folders.is_empty() && c.storage.download_dir.is_none());
        assert_eq!((c.audio.eq_bass_db, c.audio.eq_headroom_db), (0.0, 0.0));
        assert!(c.sharing.glyph_links && c.sharing.community_charts);
        assert!(c.integrations.discord_presence && !c.integrations.discord_jam_invite && c.integrations.discord_client_id.is_empty());
        assert_eq!(c.integrations.discord_desktop_mode, "local");

        let edited = Config::from_toml("[ui]\ntext_scale = 9.0\n[ui.keys]\nzen = \"f11\"\n[local]\nfolders = [\"/m\"]\n[sharing]\nglyph_links = false\ncommunity_charts = false\n[integrations]\ndiscord_presence = false\ndiscord_jam_invite = true\ndiscord_client_id = \"123456789012345678\"\ndiscord_desktop_mode = \"direct\"\n").unwrap();
        assert_eq!(edited.ui.text_scale(), 1.3);
        assert_eq!(edited.ui.keys.get("zen").map(String::as_str), Some("f11"));
        assert_eq!(edited.local.folders, vec!["/m".to_string()]);
        assert!(!edited.sharing.glyph_links && !edited.sharing.community_charts);
        assert!(!edited.integrations.discord_presence && edited.integrations.discord_jam_invite);
        assert_eq!(edited.integrations.discord_client_id, "123456789012345678");
        assert_eq!(edited.integrations.discord_desktop_mode, "direct");

        let shared = crate::settings_share::to_json(&edited);
        assert!(!shared.contains("folders") && !shared.contains("text_scale"));
    }

    #[test]
    fn provider_modes_and_device_local_search() {
        let p = Config::from_toml("").unwrap().providers;
        assert!(!p.local_search);
        assert_eq!(p.youtube_mode, YouTubeMode::Local);
        assert_eq!(p.extractor, Extractor::RDlp);

        let mut config = Config::default();
        config.providers.youtube_mode = YouTubeMode::Server;
        config.providers.extractor = Extractor::YtDlp;
        config.providers.local_search = true;
        let encoded = toml::to_string(&config).unwrap();
        let back = Config::from_toml(&encoded).unwrap().providers;
        assert_eq!((back.youtube_mode, back.extractor, back.local_search), (YouTubeMode::Server, Extractor::YtDlp, true));
        let shared = crate::settings_share::to_json(&config);
        assert!(!shared.contains("local_search"));
    }

    #[test]
    fn empty_server_means_public_and_off_means_direct() {
        let mut c = Config::default();
        assert_eq!(c.effective_server_url(), DEFAULT_SERVER_URL);
        c.server_url = "OFF".into();
        assert_eq!(c.effective_server_url(), "");
        c.server_url = " https://mine.example ".into();
        assert_eq!(c.effective_server_url(), "https://mine.example");
        c.server_url = "https://glyph-server.glyphmusic.workers.dev/".into();
        assert_eq!(c.effective_server_url(), DEFAULT_SERVER_URL);
        c.server_url = "https://server.glyphmusic.workers.dev/".into();
        assert_eq!(c.effective_server_url(), DEFAULT_SERVER_URL);
    }

    #[test]
    fn defaults_roundtrip_through_toml() {
        let cfg = Config::default();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back = Config::from_toml(&text).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn language_resolution() {
        let mut c = Config::default();
        assert_eq!(Config::language_from_locale(Some("de-DE")), "de");
        assert_eq!(Config::language_from_locale(Some("ru_RU.UTF-8")), "ru");
        assert_eq!(Config::language_from_locale(Some("fr-FR")), "fr");
        assert_eq!(Config::language_from_locale(Some("ja-JP")), "en");
        assert_eq!(Config::language_from_locale(None), "en");
        c.language = "ru".into();
        assert_eq!(c.resolved_language(), "ru");
        c.language = "xx".into();
        assert_eq!(c.resolved_language(), "en");
        c.language = String::new();
        assert!(["en", "de", "ru", "es", "fr", "pt", "it", "pl", "tr", "uk", "af"].contains(&c.resolved_language()));
        assert_eq!(Config::from_toml("language = \"de\"").unwrap().language, "de");
    }

    #[test]
    fn missing_file_is_default_and_save_creates_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join("config.toml");
        let mut cfg = Config::load_from(&p).unwrap();
        assert!(!p.exists());
        cfg.keys.lastfm = Some("k".into());
        cfg.save_to(&p).unwrap();
        let again = Config::load_from(&p).unwrap();
        assert_eq!(again.keys.lastfm.as_deref(), Some("k"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(p.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn i18n_tables_are_complete_for_all_languages() {
        use std::collections::BTreeMap;

        fn parse_table(text: &str, name: &str) -> BTreeMap<String, String> {
            let mut map = BTreeMap::new();
            for (idx, line) in text.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                let rest = line
                    .strip_prefix('"')
                    .unwrap_or_else(|| panic!("{name}:{} missing leading quote: {line}", idx + 1));
                let (key, val_part) = rest
                    .split_once("\" = \"")
                    .unwrap_or_else(|| panic!("{name}:{} invalid entry format: {line}", idx + 1));
                let val = val_part
                    .strip_suffix('"')
                    .unwrap_or_else(|| panic!("{name}:{} missing trailing quote: {line}", idx + 1));
                assert!(!val.trim().is_empty(), "{name}:{} empty value for key {key}", idx + 1);
                assert!(
                    map.insert(key.to_string(), val.to_string()).is_none(),
                    "{name}:{} duplicate key {key}",
                    idx + 1
                );
            }
            map
        }

        fn placeholders(s: &str) -> Vec<String> {
            let mut out = Vec::new();
            let bytes = s.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'{' {
                    let start = i + 1;
                    let mut j = start;
                    while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                        j += 1;
                    }
                    if j > start && j < bytes.len() && bytes[j] == b'}' {
                        out.push(s[start..j].to_string());
                        i = j + 1;
                        continue;
                    }
                }
                i += 1;
            }
            out.sort();
            out
        }

        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/i18n");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", dir.display()))
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("toml"))
            .collect();
        files.sort();
        assert!(files.len() >= 2, "expected multiple locale files in {}", dir.display());

        let en_text = std::fs::read_to_string(dir.join("en.toml")).expect("read en.toml");
        let en = parse_table(&en_text, "en.toml");
        assert!(!en.is_empty(), "en.toml must not be empty");

        for path in files {
            let file_name = path.file_name().unwrap().to_string_lossy().to_string();
            let code = path.file_stem().unwrap().to_string_lossy().to_string();
            assert_eq!(
                Config::language_from_locale(Some(&code)),
                code.as_str(),
                "{file_name} is not registered in Config::language_from_locale"
            );
            if code == "en" {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read locale file");
            let table = parse_table(&text, &file_name);

            let missing: Vec<&String> = en.keys().filter(|k| !table.contains_key(*k)).collect();
            let extra: Vec<&String> = table.keys().filter(|k| !en.contains_key(*k)).collect();
            assert!(
                missing.is_empty(),
                "{file_name} is missing {} keys from en.toml (first 10: {:?})",
                missing.len(),
                &missing[..missing.len().min(10)]
            );
            assert!(
                extra.is_empty(),
                "{file_name} has {} extra keys not in en.toml (first 10: {:?})",
                extra.len(),
                &extra[..extra.len().min(10)]
            );

            for (key, en_val) in &en {
                let val = &table[key];
                assert_eq!(
                    placeholders(val),
                    placeholders(en_val),
                    "{file_name} placeholder mismatch for key {key}"
                );
            }
        }
    }
}

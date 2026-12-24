import type { ListKey, Person, Track } from "../api/types";

export type View =
  | "home" | "new" | "radio" | "search" | "library" | "now_playing" | "list" | "artist" | "profile" | "section" | "releases" | "similar" | "stats" | "taste" | "local" | "server" | "notifications"
  /** A plugin's own page (`openPlugin` names the plugin). */
  | "plugin";

export type SettingsPage =
  | "overview" | "playback" | "audio" | "appearance" | "server" | "account" | "storage" | "transfer" | "migrate" | "integrations" | "plugins" | "status" | "about" | "system" | "notifications";

export type SearchFilter = "all" | "tracks" | "albums" | "artists" | "playlists" | "people" | "plugins";

export type ControlMenu = "sleep" | "private" | "more" | "sort" | "mini" | "repeat" | "shuffle" | "back" | "forward" | "volume" | "account" | "create" | "download" | "pick";

export interface Route { view: View; list: ListKey | null; artist: string | null; profile: string | null; section: Section | null; scrollTop?: number; plugin?: string | null }
export type HomeFeed = "recs" | "trending" | "community_played" | "community_liked";
export interface Section { feed?: HomeFeed; smartRule?: string; title: string; icon: string; tracks: Track[]; subtitle?: string; tags?: string[]; canSavePlaylist?: boolean; /** Creator line ("Made for you" for mixes). */ by?: string; /** Optional accent hue (0..360) for the hero gradient before cover tint loads. */ accentHue?: number; /** Generated mix: draw the brand cover (lib/brand/MixCover). */ mix?: { id: string; label: string } }

export interface VideoPlaybackProxy {
  readonly playing: boolean;
  readonly loading: boolean;
  readonly position: number;
  readonly duration: number;
  togglePlay(): void;
  seek(sec: number): void;
  restart(): void;
}

export interface LibraryCtx {
  /** Open folder id, or null for the top-level library. */
  folder?: string | null;
  /** Current library sort order (when opened on the Library page). */
  sort?: "default" | "name" | "songs";
  onSort?: (sort: "default" | "name" | "songs") => void;
  /** Opens and focuses the inline library filter (when opened on the Library page). */
  onFilter?: () => void;
}

export interface NowPlayingCtx {
  /** Opened from the Now Playing page itself vs. the sidebar button. */
  inView?: boolean;
}

export interface QueueCtx {
  canSave: boolean;
  canClear: boolean;
  radioOn: boolean;
  onSave: () => void;
  onClear: () => void;
  onToggleRadio: () => void;
}

export interface CtxMenu {
  x: number; y: number;
  track: Track | null;
  /** List and row the song was opened from ("remove from …"). */
  from?: { list: ListKey; index: number } | null;
  artist?: string | null;
  /** Multiple credited artists when opening the desktop/mobile artist picker. */
  artists?: string[] | null;
  /** The people of a playlist made together: pick whose profile to open. */
  people?: Person[] | null;
  list?: ListKey | null;
  smartRule?: string;
  /** Library folder (its id). */
  folder?: string | null;
  /** A folder of "Local files" (its path): add to library, pin, rename, icon. */
  localDir?: string | null;
  /** Right click on the empty part of "Local files": add folder, new folder, rescan. */
  localPage?: boolean;
  /** Right-click on the library background or Library sidebar item: quick actions menu. */
  library?: LibraryCtx | null;
  /** Right-click on Now Playing background or sidebar button: view & playback quick actions. */
  nowPlayingMenu?: NowPlayingCtx | null;
  /** Right-click on empty Queue panel space: queue quick actions. */
  queueMenu?: QueueCtx | null;
  sidebar?: string | null;
  /** Queue row. */
  queueIndex?: number | null;
  /** Right-click on a heart: only the "Save to" picker (Liked Songs and playlists). */
  save?: boolean;
  /** Opened from the mobile full-screen Now Playing sheet. */
  nowPlaying?: boolean;
  /** Several picked songs (select mode on phones): opens right on "Add to playlist". */
  tracks?: Track[] | null;
  /** A new release card on Home: "Hide" (also clears its notification). */
  release?: { artist: string; title: string } | null;
  /** A part a plugin added (sidebar entry, title bar button, search row): "Hide" (plugin-parts.svelte.ts). */
  pluginPart?: { plugin: string; part: string; label: string } | null;
}

/** app.rs Toast: "Title · Sub" (sub shown in caps), check or info icon, optional undo. */
export interface Toast { id: number; title: string; sub?: string; code?: string; kind: "ok" | "info" | "plain"; at: number; life: number; undo?: { label?: string; run: () => void }; gone?: number }

export interface NameDialog {
  tracks: Track[];
  rename?: string | null;
  eqPreset?: boolean;
  initial?: string;
  title?: string;
  okLabel?: string;
  fallback?: string;
  /** Desktop field hint (default: playlist name). */
  placeholder?: string;
  nonEmpty?: boolean;
  onSubmit?: (name: string) => void | Promise<void>;
}
/** What the phone share menu shares: one song, a list, loose songs (recap),
 *  an artist, or a ready link (a Jam invite). */
export interface ShareTarget {
  track?: Track; list?: ListKey; songs?: { title: string; tracks: Track[]; kind?: "song" | "playlist" | "album" };
  artist?: string; link?: { url: string; title: string; sub?: string; icon?: string };
}

export type NpBgMode = "cover" | "artist" | "off";

export type SideItem = { kind: "list"; list: ListKey } | { kind: "artist"; name: string; track: Track | null };

/** Songs or a playlist shared or opened with Glyph (overlays/AddShared.svelte). */
export type PickSongs = {
  tracks: Track[];
  file?: boolean;
  /** A shared playlist: offered as "Save as playlist". `code` for a glyph.my playlist. */
  list?: { name: string; origin?: string | null; code?: string; link?: string; author?: string | null } | null;
  /** Android share sheet over another app (share-sheet.svelte.ts). */
  sheet?: boolean;
  /** Still reading the link / files: what was shared, shown meanwhile. */
  loading?: boolean;
  files?: boolean;
  label?: string;
  error?: string;
  errorKind?: "offline" | "unreadable" | "unavailable";
  /** Title of the error, when it is not about adding the songs. */
  errorTitle?: string;
  /** Share sheet: a video whose song can be identified from its sound. */
  video?: string;
  /** That video has no song by its address: ask whether to identify it. */
  ask?: boolean;
  /** `loading` means the song is being identified. */
  identifying?: boolean;
};

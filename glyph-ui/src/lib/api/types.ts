// Wire types shared with the Rust side (glyph-protocol / glyph-core, serde
// JSON). Field names stay snake_case as serde writes them.

export type ProviderId =
  | "audius" | "jamendo" | "archive" | "soundcloud" | "youtube" | "spotify" | "deezer" | "musicbrainz" | "lastfm" | "lrclib";

export const PROVIDER_BADGE: Record<ProviderId, string> = {
  audius: "AU", jamendo: "JA", archive: "IA", soundcloud: "SC", youtube: "YT", spotify: "SP", deezer: "DZ", musicbrainz: "MB", lastfm: "LF", lrclib: "LR",
};
export const PROVIDER_NAME: Record<ProviderId, string> = {
  audius: "Audius", jamendo: "Jamendo", archive: "Internet Archive", soundcloud: "SoundCloud", youtube: "YouTube", spotify: "Spotify", deezer: "Deezer", musicbrainz: "MusicBrainz", lastfm: "Last.fm", lrclib: "LRCLIB",
};

export interface Track {
  id: string;
  source: ProviderId;
  title: string;
  artist: string;
  album?: string;
  duration_ms?: number;
  cover_url?: string;
  isrc?: string;
  permalink?: string;
  external_ids?: Partial<Record<ProviderId, string>>;
  explicit?: boolean;
  explicit_rating?: Rating;
  popularity?: number | null;
}

/** Only split the separator used by the Deezer converter. Keep band names with "&" intact. */
export function deezerLead(line: string): string {
  const sep = line.indexOf(", ", /^Tyler, The Creator/i.test(line) ? "Tyler, The Creator".length : 0);
  return sep < 0 ? line : line.slice(0, sep);
}

/** Keep sparse Deezer rows and existing saves aligned with glyph_core::dedupe::ui_track_key. */
export function trackKey(t: Track): string {
  const artist = (t.source === "deezer" ? deezerLead(t.artist) : t.artist).trim().toLowerCase();
  return `${t.title.trim().toLowerCase()}|${artist}`;
}

/**
 * Whether two Track objects represent the same recording/release, so two
 * editions of the same song (e.g. album vs compilation) do not both match
 * as currently playing.
 */
export function sameTrack(a: Track, b: Track): boolean {
  if (a === b) return true;
  if (a.source === b.source && a.id && b.id) return a.id === b.id;
  const aIds: Partial<Record<ProviderId, string>> = { ...(a.external_ids ?? {}), ...(a.id ? { [a.source]: a.id } : {}) };
  const bIds: Partial<Record<ProviderId, string>> = { ...(b.external_ids ?? {}), ...(b.id ? { [b.source]: b.id } : {}) };
  let shared = false;
  for (const p of Object.keys(aIds) as ProviderId[]) {
    const ai = aIds[p], bi = bIds[p];
    if (ai && bi) {
      if (ai !== bi) return false;
      shared = true;
    }
  }
  if (shared) return true;
  if (a.isrc?.trim() && b.isrc?.trim()) return a.isrc.trim().toLowerCase() === b.isrc.trim().toLowerCase();
  if (trackKey(a) !== trackKey(b)) return false;
  const aa = a.album?.trim().toLowerCase(), ba = b.album?.trim().toLowerCase();
  if (aa && ba && aa !== ba) return false;
  if (a.duration_ms && b.duration_ms && Math.abs(a.duration_ms - b.duration_ms) > 2000) return false;
  return true;
}

/** True when `url` (or its `/v1/upstream?url=` target) points to a YouTube image host. */
export function isYoutubeCover(url?: string | null): boolean {
  if (!url) return false;
  const ytHost = (host: string) => {
    const h = host.toLowerCase();
    return ["ytimg.com", "youtube.com", "ggpht.com"].some((s) => h === s || h.endsWith(`.${s}`));
  };
  try {
    const parsed = new URL(url, typeof location !== "undefined" ? location.origin : "https://glyph.my");
    if (parsed.pathname.endsWith("/v1/upstream")) {
      const inner = parsed.searchParams.get("url");
      if (inner) return ytHost(new URL(inner).hostname);
    }
    return ytHost(parsed.hostname);
  } catch {
    return false;
  }
}

export function sources(t: Track): ProviderId[] {
  const v: ProviderId[] = [t.source];
  for (const p of Object.keys(t.external_ids ?? {}) as ProviderId[]) if (p !== t.source) v.push(p);
  return v;
}

export type Rating = "clean" | "explicit" | "unknown";
export function rating(t: Track): Rating {
  if (t.explicit || t.explicit_rating === "explicit") return "explicit";
  if (t.explicit_rating === "clean" || t.explicit_rating === "unknown") return t.explicit_rating;
  const rated = sources(t).some((p) => p === "deezer" || p === "spotify");
  return rated ? "clean" : "unknown";
}

/** Keep the original separators outside the interactive artist names. */
export function artistCredits(s: string): { name: string; separator: string }[] {
  const parts = s.split(/(,(?!\s*the\s+creator\b)\s*|\s+(?:&|x|and|и)\s+|\s+(?:feat(?:uring)?|ft)(?:\.\s*|\s+))/i);
  const seen = new Set<string>();
  const out: { name: string; separator: string }[] = [];
  for (let i = 0; i < parts.length; i += 2) {
    const name = parts[i].trim();
    const key = name.toLowerCase();
    if (!name || seen.has(key)) continue;
    seen.add(key);
    out.push({ name, separator: out.length ? parts[i - 1] : "" });
  }
  return out.length || !s.trim() ? out : [{ name: s.trim(), separator: "" }];
}

/** Unique artist names in credit order. */
export function splitArtists(s: string): string[] {
  return artistCredits(s).map(credit => credit.name);
}

/** First artist of "A, B", "A & B", "A feat. B" (dedupe::primary_artist). */
export function primaryArtist(s: string): string {
  return splitArtists(s)[0] ?? s;
}

export type ReleaseKind = "album" | "ep" | "single" | "compilation";

/** A "Local files" folder added to the library on this device (config.local.shortcuts). */
export interface LocalShortcut { path: string; name?: string | null; icon?: string | null; pinned?: boolean; /** Library folder it sits in on this device. */ folder?: string | null }

export type ListKey =
  | { kind: "liked" }
  | { kind: "recent" }
  | { kind: "playlist"; id: string }
  | { kind: "album"; title: string; artist: string; tracks: Track[]; cover?: Track | null; loading?: boolean; releaseKind?: ReleaseKind; expectedTracks?: number | null; deezerPlaylist?: DeezerPlaylist; playlistSource?: string; profilePlaylistId?: string; playlistCreatedAt?: number | null }
  | { kind: "artist_liked"; artist: string }
  | { kind: "downloads" }
  /** A mix made for the user (Daily Mix, "Rock Mix"); its songs come from today's mixes or the songs played from it. */
  | { kind: "mix"; id: string; title: string; hue?: number; label?: string };

export function sameList(a: ListKey | null | undefined, b: ListKey | null | undefined): boolean {
  if (!a || !b || a.kind !== b.kind) return false;
  switch (a.kind) {
    case "playlist": return a.id === (b as typeof a).id;
    case "album": {
      const other = b as typeof a;
      if (a.playlistSource && other.playlistSource) return a.playlistSource === other.playlistSource;
      return a.title.toLowerCase() === other.title.toLowerCase() && a.artist.toLowerCase() === other.artist.toLowerCase();
    }
    case "artist_liked": return a.artist.toLowerCase() === (b as typeof a).artist.toLowerCase();
    case "mix": return a.id === (b as typeof a).id;
    default: return true;
  }
}

export function listId(k: ListKey): string {
  switch (k.kind) {
    case "playlist": return `playlist:${k.id}`;
    case "album": return k.playlistSource ?? `album:${k.artist}:${k.title}`;
    case "artist_liked": return `liked:${k.artist}`;
    case "mix": return `mix:${k.id}`;
    default: return k.kind;
  }
}

export interface Playlist {
  origin?: string | null;
  owner_id?: string;
  id: string;
  name: string;
  tracks: Track[];
  /** Picture chosen by the user (data / asset URL). */
  cover?: string | null;
  description?: string | null;
  /** Shared with others / followed from someone. */
  owner?: string | null;
  public?: boolean;
  created_at?: number;
  /** Kept on this device only (not synced). */
  local_only?: boolean;
  /** New songs are downloaded for offline use. */
  auto_download?: boolean;
  /** Name of the person who shared it. */
  shared_by?: string | null;
  /** Unix ms when each song was added to this playlist, keyed by sync track id. */
  track_added_at?: Record<string, number>;
  /** Who added each song (sync track id -> user id). Missing: the owner. */
  track_added_by?: Record<string, string>;
  /** Set when other people can edit this playlist (see CollabRef). */
  collab?: CollabRef | null;
}

/** A person on the server (owner, member, song adder). `avatar` is a sha256 for `profile_image`. */
export interface Person { id: string; handle: string; avatar: string | null }

/** Link from a library playlist to its shared copy on the server. */
export interface CollabRef {
  /** Owner handle. */
  owner: string;
  owner_id: string;
  /** The owner's playlist id. */
  id: string;
  role: "owner" | "member";
}

/** The full shared playlist (`collab_get`). */
export interface CollabPlaylist {
  created_at?: number | null;
  owner: Person;
  id: string;
  name: string;
  description: string;
  cover: string | null;
  tracks: Track[];
  /** track id ("source:id") -> user id */
  added_by: Record<string, string>;
  /** track id -> unix ms */
  added_at: Record<string, number>;
  /** Without the owner. */
  members: Person[];
  /** Owner, members and everyone found in added_by. */
  people: Person[];
  role: "owner" | "member";
  /** Open invite link (owner only). */
  link: string | null;
  /** Direct invites sent by the owner that are still waiting (owner only). */
  pending?: PendingInvite[];
  /** False while the owner's device has not shared the songs yet. */
  ready: boolean;
}

export interface PendingInvite {
  code: string;
  person: Person;
}

export interface CollabSummary {
  owner: Person;
  id: string;
  name: string;
  cover: string | null;
  songs: number;
  members: number;
  role: "owner" | "member";
}

export interface InviteInfo {
  code: string;
  owner: Person;
  playlist_id: string;
  name: string;
  cover: string | null;
  songs: number;
  /** Sent to you by handle (otherwise an open link). */
  direct: boolean;
  /** Preview songs (returned by `collab_invite_info`). */
  tracks?: Track[];
  /** Current collaborators besides the owner (returned by `collab_invite_info`). */
  members?: Person[];
  /** Who added each preview song (`source:id` -> handle). */
  added_by?: Record<string, string>;
}

export interface CollabList {
  /** Playlists where I am a member. */
  playlists: CollabSummary[];
  /** Direct invites waiting for me. */
  invites: InviteInfo[];
  /** My own playlist ids that have members or an open link. */
  owned: string[];
}

export interface DeezerPlaylist {
  platform: "Deezer";
  creator?: string | null;
  creation_date?: string | null;
  id: string;
  name: string;
  songs: number;
  cover: string | null;
}

export interface PublicSearch {
  profiles?: Pick<Profile, "handle" | "avatar">[];
  playlists: PlaylistHit[];
}

export interface PlaylistHit {
  saves?: number;
  created_at?: number | null;
  owner: Person;
  id: string;
  name: string;
  cover: string | null;
  songs: number;
}

export type RecentItem =
  | { kind: "song"; track: Track; at?: number; from?: ListKey }
  | { kind: "artist"; name: string; track?: Track | null; at?: number }
  | { kind: "list"; list: ListKey; at?: number };

export interface HomeTopList { kind: "list"; list: ListKey; score: number; ms: number }
export interface HomeTopSong { kind: "song"; track: Track; score: number; ms: number }
export interface HomeTopArtist { kind: "artist"; name: string; track?: Track | null; score: number; ms: number }
export interface HomeTop {
  playlists: HomeTopList[];
  albums: HomeTopList[];
  artists: HomeTopArtist[];
  songs: HomeTopSong[];
}

export type SearchItem =
  | { kind: "song"; track: Track }
  | { kind: "query"; text: string }
  | { kind: "artist"; name: string; track?: Track | null };

export interface LibraryFolder {
  id: string;
  name: string;
  /** Playlist ids in folder order. */
  playlists: string[];
}

export interface Library {
  liked: Track[];
  /** Unix ms when each song was added to Liked Songs, keyed by sync track id. */
  liked_at?: Record<string, number>;
  /** Unix ms of the last "Clear Liked Songs" action (0 / unset = never). */
  liked_cleared_at?: number;
  recent: RecentItem[];
  playlists: Playlist[];
  saved_albums: ListKey[];
  pinned: ListKey[];
  /** Library folders holding own playlists (glyph_core LibraryFolder). */
  folders?: LibraryFolder[];
  recent_lists: ListKey[];
  followed: string[];
  downloads: Track[];
  search_history: SearchItem[];
  hidden_sidebar: string[];
  /** Deleted playlists: restore or purge. */
  playlist_trash?: { id: string; name: string; playlist?: Playlist; at?: number }[];
  /** Older saved versions of playlists. */
  playlist_versions?: { revision: string; id: string; saved_at: string }[];
  /** "Don't show this artist". */
  hidden_artists?: string[];
  /** Track keys explicitly marked "Not interested". */
  disliked_tracks?: string[];
  /** Active breaks from recommendations, in Unix seconds by track key. */
  snoozed_tracks?: Record<string, number>;
  /** Liked Songs download new songs automatically. */
  liked_auto_download?: boolean;
  /** Artist pages opened lately (sidebar), newest first. */
  recent_artists?: { name: string; track?: Track | null }[];
  /** How much each sidebar entry is used (list / artist id -> weight). */
  sidebar_weights?: Record<string, number>;
  /** Ranked candidates for Home's top cards (most listening time & activity). */
  home_top?: HomeTop;
}

export type RepeatMode = "off" | "all" | "one";
export type ShuffleStyle = "off" | "smart" | "random";
export type MediaButton = "like" | "download" | "shuffle" | "repeat" | "speed";
export type Status = "idle" | "loading" | "playing" | "paused" | "error";

export interface AudioFxWire {
  speed: number;
  pitch_st: number;
  link_speed_pitch: boolean;
  reverb_enabled: boolean;
  reverb_mix: number;
}

export interface PlayerState {
  status: Status;
  current: Track | null;
  /** Seconds. */
  position: number;
  duration: number | null;
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: RepeatMode;
  /** Source the song plays from, `[YT]`. */
  source: ProviderId | null;
  preview: boolean;
  error?: string | null;
  /** A-B loop in seconds. */
  loop_a?: number | null;
  loop_b?: number | null;
  /** Active real-time playback effects (omitted/null when neutral). */
  audio_fx?: AudioFxWire | null;
}

/** `playback_stats`: what plays on this device ("stats for nerds"). Fields the
 *  player cannot know stay null or away (a browser does not tell the codec). */
export interface PlaybackStats {
  player: "native" | "embed" | null;
  stream: {
    delivery?: "file" | "cache" | "network" | null;
    host?: string | null;
    /** Quality the Glyph server was asked for. */
    quality?: string | null;
    /** Local files only. */
    path?: string | null;
    mime?: string | null;
    container?: string | null;
    codec?: string | null;
    bits?: number | null;
    channels?: number | null;
    sample_rate?: number | null;
    bytes?: number | null;
    /** Bits per second, averaged over the file. */
    bitrate?: number | null;
    /** Bytes loaded so far. */
    loaded?: number | null;
    /** Seconds ready to play. */
    buffer?: number | null;
    stalls?: number | null;
    lufs?: number | null;
    peak_db?: number | null;
    gain_db?: number | null;
  } | null;
  output: { name: string | null; sample_rate: number; channels: number } | null;
}

export interface QueueState {
  items: Track[];
  /** Index of the current song in `items`. */
  index: number | null;
  /** Songs added with "play next" / "add to queue" (shown first). */
  user: number;
  /** Where the queue came from ("Liked Songs", an album, ...). */
  context?: string | null;
}

export interface LyricWord { time_ms: number; end_ms: number; text: string }
export interface LyricLine { time_ms: number | null; text: string; end_ms?: number | null; words?: LyricWord[] }
export interface Lyrics {
  synced: boolean;
  word_synced?: boolean;
  lines: LyricLine[];
  /** Match quality 0..1 and the source. */
  score?: number;
  source?: string;
  offset_ms?: number;
}

export interface Release {
  id: string;
  title: string;
  artist: string;
  kind: ReleaseKind;
  year?: number | null;
  date?: string | null;
  cover_url?: string | null;
  cover_low_url?: string | null;
  cover_medium_url?: string | null;
  tracks?: number | null;
}

export interface ArtistMetaItem {
  name: string;
  photo?: string | null;
  photo_low?: string | null;
  photo_medium?: string | null;
  verified?: boolean | null;
}

export interface ArtistInfo {
  name: string;
  bio?: string | null;
  photo?: string | null;
  photo_low?: string | null;
  photo_medium?: string | null;
  banner?: string | null;
  banner_low?: string | null;
  banner_medium?: string | null;
  fans?: number | null;
  glyph_fans?: number | null;
  verified?: boolean;
  total_songs?: number | null;
  total_releases?: number | null;
  listeners?: number | null;
  tags?: string[];
  links?: { label: string; url: string }[];
}

export interface ArtistPage {
  name: string;
  tracks: Track[];
  loading: boolean;
  info_loading?: boolean;
  info: ArtistInfo | null;
  similar: string[];
  similar_artists?: ArtistMetaItem[];
  releases: Release[];
}

export interface DailyMix {
  id: string;
  kind: "genre" | "time" | "discovery" | string;
  title: string;
  subtitle: string;
  tags?: string[];
  accent_hue: number;
  tracks: Track[];
}

export interface ChartTarget { artist: string; title?: string }
export interface ChartCount extends ChartTarget { count: number }
export interface ChartStats { hot?: ChartCount[]; artists: ChartCount[]; played: ChartCount[]; liked: ChartCount[] }
export interface DiscoveredProfile {
  handle: string;
  avatar?: string | null;
  follows: boolean;
  mutual: boolean;
  match_percent?: number | null;
  /** Chart rows this person is a fan of (the song, or for a song row also its artist). */
  fans: number[];
  /** Song rows whose exact song is on this person's profile; shown first. Older servers omit it. */
  song_fans?: number[];
  artists: string[];
}

/** Profiles that are fans of chart row `index`, people with the song itself first. */
export function fansOf(profiles: DiscoveredProfile[], index: number): DiscoveredProfile[] {
  if (index < 0) return [];
  const rows = profiles.filter((p) => p.fans.includes(index));
  const song = (p: DiscoveredProfile) => (p.song_fans?.includes(index) ? 0 : 1);
  return rows.sort((a, b) => song(a) - song(b));
}

export interface HomeFeeds {
  chart_stats?: ChartStats | null;
  recs: Track[];
  trending: Track[];
  community_liked?: Track[];
  community_played?: Track[];
  community_hot?: Track[];
  new_releases: Release[];
  mixes?: DailyMix[];
  loading: boolean;
}

export interface TasteConfig {
  enabled: boolean;
  server_collab: boolean;
  metadata_enrichment: boolean;
  /** Beta: Glyph Drift Radio after the queue ends (apps only). */
  drift_radio?: boolean;
}

export interface WeightedTag {
  name: string;
  score: number;
  share_pct: number;
  feedback: number;
}

export interface VersionInsight {
  style: string;
  score: number;
  plays: number;
  skips: number;
  feedback: number;
}

export interface ListeningHabits {
  time_of_day: [number, number, number, number];
  /** Genres that fit each time of day best (apps only). */
  day_genres?: [string[], string[], string[], string[]];
  peak_period: "morning" | "afternoon" | "evening" | "night";
  completion_rate: number;
  early_skip_rate: number;
  variety_score: number;
  total_plays: number;
  total_skips: number;
  total_replays?: number;
  versions: VersionInsight[];
}

export type ListeningMode =
  | "balanced"
  | "discovery"
  | "comfort"
  | "deep_focus"
  | "artist_dive"
  | "vibe_reset"
  | "high_energy"
  | "late_night_wind_down";

export interface InferredIntent {
  mode: ListeningMode;
  /** Left out by the Rust core when empty. */
  focus_genres?: string[];
  focus_moods?: string[];
  energy: number;
  novelty: number;
  vibe_pivot: boolean;
}

export interface ArtistAffinityInsight {
  name: string;
  score: number;
  reasons: string[];
  genres: string[];
}

export interface ArtistDislikeInsight {
  name: string;
  kind: "hidden" | "blocked" | "less" | "high_skips" | string;
  skips: number;
}

export interface CollabArtistRec {
  artist: string;
  score: number;
  /** Left out by the Rust core when empty. */
  because_of?: string[];
  genres?: string[];
  collaborative: boolean;
}

export interface TasteProfile {
  mode: "server" | "hybrid" | "local" | "off";
  confidence: number;
  signals_count: number;
  onboarding_done: boolean;
  top_genres: WeightedTag[];
  avoided_genres: WeightedTag[];
  moods: WeightedTag[];
  top_eras?: WeightedTag[];
  intent?: InferredIntent;
  habits: ListeningHabits;
  liked_artists: ArtistAffinityInsight[];
  disliked_artists: ArtistDislikeInsight[];
  disliked_tracks: Track[];
  onboarding_artists: string[];
  onboarding_tracks: Track[];
  onboarding_genres?: string[];
  collab_recs: CollabArtistRec[];
  collab_contributors: number;
  collab_model_ready: boolean;
}

export interface TasteRecommendResponse {
  recommendations: { track: Track; score: number; reason: string; because_of?: string[] }[];
  mixes?: DailyMix[];
  collab?: { recommendations: CollabArtistRec[]; contributors: number; model_ready: boolean };
  artist_tags?: { artist: string; genres?: string[]; moods?: string[]; eras?: string[]; tags?: string[]; similar?: string[] }[];
  intent?: InferredIntent;
  engine?: string;
}

export interface TasteThemeResponse {
  tracks: Track[];
  artist_tags?: { artist: string; genres?: string[]; moods?: string[]; eras?: string[]; tags?: string[]; similar?: string[] }[];
  mix?: DailyMix | null;
}

export interface OnboardingArtist {
  name: string;
  genre: string;
  photo?: string | null;
  sample_track?: Track | null;
}

export interface OnboardingCatalogResponse {
  genres: string[];
  artists: OnboardingArtist[];
  tracks: Track[];
}

export interface SearchResults {
  query: string;
  tracks: Track[];
  artists: { name: string; track?: Track | null; fans?: number | null }[];
  albums: Release[];
  suggestions: string[];
  lyric_hits: { track: Track; line: string }[];
  /** Mixes made for the user that fit the query (Daily Mixes, a theme mix like "Hip-Hop Mix"). */
  mixes?: DailyMix[];
  /** Number of top songs shown above artist rows when a song outranks artists. */
  lead_tracks?: number;
  /** How many of the first songs are the best matches (shown before "Show all"). */
  top?: number;
  loading: boolean;
  more: boolean;
  error?: string | null;
  errors: { source: ProviderId; message: string }[];
}

export type BackendState = { kind: "connecting" } | { kind: "ready"; mode: string } | { kind: "offline"; reason: string } | { kind: "incompatible"; version: number };

export interface Device {
  id: string;
  name: string;
  kind: "this" | "glyph" | "cast" | "airplay" | "upnp" | "account";
  active: boolean;
  /** Not reachable right now. */
  offline?: boolean;
}

export interface Account {
  handle: string;
  name?: string | null;
  avatar?: string | null;
  /** Signed in with data on this computer: merge it into the account or not. */
  merge_pending?: boolean;
  banner?: string | null;
  bio?: string | null;
  email?: string | null;
  syncing?: boolean;
  last_sync?: number | null;
  /** Supporter crown tier (1..4), if the user donated or has the supporter badge. */
  supporter_tier?: number | null;
}

/** Sections a profile can show, in the default order (glyph_protocol::PROFILE_SECTIONS). */
export const PROFILE_SECTIONS = ["now", "playlists", "top", "recent", "artists"] as const;
export type ProfileSection = (typeof PROFILE_SECTIONS)[number];
/** Known sections in the given order without duplicates, then the missing ones. */
export function normalizeProfileSections(raw?: readonly string[] | null): ProfileSection[] {
  const out: ProfileSection[] = [];
  for (const s of raw ?? []) if ((PROFILE_SECTIONS as readonly string[]).includes(s) && !out.includes(s as ProfileSection)) out.push(s as ProfileSection);
  for (const d of PROFILE_SECTIONS) if (!out.includes(d)) out.push(d);
  return out;
}

export type TasteMatchAudience = "everyone" | "mutual" | "nobody";

export type TasteShares = [string, number][];
export interface MatchSummary {
  genres: TasteShares;
  moods: TasteShares;
  eras: TasteShares;
}

/** A profile badge from the server's list. Texts are by language; built-in badges may leave them empty. */
export interface BadgeInfo {
  id: string;
  name?: Record<string, string>;
  desc?: Record<string, string>;
  /** Picture URL. */
  icon?: string | null;
  /** Avatar frame URL, drawn over the profile picture. */
  frame?: string | null;
  color?: string | null;
  builtin?: boolean;
  order?: number;
}

export interface Profile {
  handle: string;
  name: string;
  avatar?: string | null;
  banner?: string | null;
  bio?: string | null;
  followers: number;
  following: number;
  playlists: Playlist[];
  top_artists: string[];
  top_tracks: Track[];
  sections?: ProfileSection[];
  is_me: boolean;
  follows: boolean;
  /** The viewer asked to follow and waits for the owner to accept. */
  requested?: boolean;
  /** New followers must ask first. */
  follow_requests?: boolean;
  /** The first few people who are friends with both the viewer and this person. */
  mutual_friends?: { handle: string; avatar?: string | null }[];
  /** How many such people there are. */
  mutual_count?: number;
  can_match?: boolean;
  match_percent?: number | null;
  /** Account creation (ms). */
  created_at?: number;
  /** Badge ids: built-in `team`, `plugin`, `supporter`, `bugcatcher`, `early`, and ids from the server's badge list. */
  badges?: string[];
  /** The same badges with names, picture and avatar frame (newer servers). */
  badge_info?: BadgeInfo[];
  /** Supporter crown tier (1..4), if the user donated or has the supporter badge. */
  supporter_tier?: number | null;
  /** The song playing now, if the owner shares it. */
  now?: { track: Track; at: number } | null;
  /** Links to other services (`discord`, `website`, `github`, `x`, `instagram`). */
  links?: { kind: string; value: string; plate?: boolean }[];
  /** Profile colour, `#rrggbb`. */
  color?: string | null;
}

export interface PluginInfo {
  id: string;
  name: string;
  author: string;
  description: string;
  version: string;
  kind: "theme" | "source" | "lyrics" | "integration" | "other";
  installed: boolean;
  enabled: boolean;
  checked: boolean;
  stars?: number;
  update?: string | null;
  repo: string;
}

export interface MonthStats {
  month: string;
  minutes: number;
  plays: number;
  top_tracks: { track: Track; plays: number }[];
  top_artists: { name: string; plays: number; track?: Track | null }[];
  by_hour: number[];
  by_day: number[];
}

export interface UpdateInfo { version: string; notes?: string; date?: string; installed?: boolean; installing?: [number, number] | null; can_self_install?: boolean }

export interface EqPreset { name: string; gains: number[] }

/** glyph_core::Config (serde JSON). Only what the UI reads is typed. */
/** Settings > Notifications: plain fields notify you, `center_*` fill the bell's list. */
export interface NotificationsConfig {
  app_updates: boolean;
  new_releases: boolean;
  invites?: boolean;
  activity?: boolean;
  bell?: boolean;
  center_invites?: boolean;
  center_activity?: boolean;
  center_releases?: boolean;
  center_updates?: boolean;
  /** Notification ids already seen (synced with the account). */
  read?: string[];
  /** Notification ids removed (synced with the account). */
  dismissed?: string[];
}

export interface Config {
  server_url: string;
  /** Links and update checks (config.toml only; "" = glyph.my). */
  service_domain?: string;
  language: string;
  keys: Record<string, string | null>;
  providers: { local_search: boolean; youtube_mode: string; youtube_only: boolean; enabled: ProviderId[]; priority: ProviderId[]; extractor: string; ytdlp_path?: string | null; rdlp_path?: string | null };
  visuals: { intensity: number; music_reactivity: number; ascii_covers: boolean; startup_animation: boolean; ascii_effects: boolean; theme: string; throttle_unfocused: boolean; glow_shape: string; solid_color?: string; performance_mode?: boolean; render_mode?: string; gpu_blocked?: boolean; bg_image?: string; bg_dim?: number; bg_blur?: number; contrast?: "auto" | "light" | "dark" | ""; inline_tips?: boolean; plugin_hidden?: string[] };
  updates: { repo: string; check_on_start: boolean; auto_install: boolean; channel: string };
  audio: {
    crossfade_s: number; quality: string; download_quality: string; download_parallelism: number; download_adaptive: boolean; level: string; normalize: boolean;
    hide_explicit: boolean; channels: string; eq_enabled: boolean; eq_preset: string; eq_gains: number[]; eq_user_presets: EqPreset[]; eq_bass_db: number; eq_headroom_db: number; output_device: string | null; fx_tracks?: Record<string, { speed: number; pitch: number; link: boolean; reverb: number; version?: Track }>;
  };
  storage: { cache_limit_mb: number; data_saver: boolean; download_dir: string | null };
  integrations: { discord_presence: boolean; discord_jam_invite: boolean; discord_client_id: string; discord_relay: boolean; discord_desktop_mode: string; discord_mobile_mode: string; discord_sync_token: boolean };
  sharing: { glyph_links: boolean; community_charts?: boolean; profile_sections?: ProfileSection[] };
  player: { volume: number; shuffle: boolean; repeat: string; show_queue: boolean; mini_on_top: boolean; mini_large: boolean; mini_card_w?: number; mini_card_h?: number; saved_loops?: Record<string, [number, number]> };
  playback: { shuffle: ShuffleStyle; skip_unplayable: boolean; patient_search: boolean; pause_for_others?: boolean; resume_after_others?: boolean; media_buttons?: MediaButton[] | "like" | "modes"; autoplay?: boolean; gapless?: boolean };
  lists: { sort: Record<string, string> };
  stats: { enabled: boolean; default_on?: boolean };
  taste?: TasteConfig;
  mcp: { enabled: boolean; mode: string; local_override?: boolean; port: number; token: string; access?: Partial<Record<"playback" | "library" | "stats" | "settings" | "plugins", "none" | "read" | "write">> };
  mpd: { enabled: boolean; address: string };
  devices: { discovery: boolean };
  plugins: { auto_update: boolean; skip_install_warning: boolean; sort: string; disabled: string[]; held?: string[]; order?: string[]; local_only?: string[]; own?: string[] };
  desktop: { autostart: boolean; start_in_tray: boolean; close_to_tray?: boolean; clipboard_links?: boolean; stream_deck?: boolean };
  /** Phone notifications (Android, notify.rs); missing in older configs. */
  notifications?: NotificationsConfig;
  /** Settings groups this device keeps for itself instead of syncing (Settings > Account > Devices). */
  sync?: { local: string[] };
  ui: { wheel_seek_s: number; wheel_volume_pct: number; np_download: boolean; np_lyrics: boolean; np_lyric_line?: boolean; np_cover_color?: boolean; np_cover_bg?: boolean; np_bg?: "cover" | "artist" | "off" | ""; list_glow?: boolean; shake_feedback?: boolean; keys: Record<string, string>; reveal_downloads: boolean; text_scale: number; recommendations?: boolean; zen?: boolean; reduce_motion?: boolean; font?: "figtree" | "onest" | "inter"; icon_style?: "filled" | "outline"; ui_style_notice_seen?: boolean; sidebar_side?: "left" | "right" | ""; player_position?: "bottom" | "top" | "" };
  local: { folders: string[]; shortcuts?: LocalShortcut[] };
  [k: string]: unknown;
}

export interface Snapshot {
  config: Config;
  library: Library;
  queue: QueueState;
  player: PlayerState;
  backend: BackendState;
  account: Account | null;
  version: string;
  platform: "windows" | "macos" | "linux" | "android" | "ios" | "web";
  first_run: boolean;
  output_devices: string[];
  update: UpdateInfo | null;
}

/** A picture an AI assistant asked for (plugin_api.rs `screenshot`): the
 *  other pages come as `open_page` right before. */
export interface McpScreenshot {
  id: number;
  page: { plugin?: string; plugin_settings?: string; plugin_options?: string };
  wait_ms: number;
}

/** Events the backend pushes (Tauri `listen`). */
export interface BackendEvents {
  embed: { url?: string; visible: boolean };
  identify: { job: number } & ({ hit: [number, Track] } | { phase: "decode" | "lookup" | "library" | "listening"; done: number; total: number });
  player: Partial<PlayerState>;
  queue: QueueState;
  library: Library;
  config: Config;
  backend: BackendState;
  search: SearchResults;
  home: HomeFeeds;
  artist: ArtistPage;
  /** Songs of an album found so far, while the `album` command still looks for more. */
  album: { title: string; artist: string; tracks: Track[] };
  /** `better`: a slow source brought better lyrics than the ones shown first. */
  lyrics: { key: string; lyrics: Lyrics | null; loading: boolean; better?: boolean };
  /** `key`: an i18n key the UI translates (the Rust side sends keys, not words). */
  /** `sub_key`: an i18n key for the second line. `kind` "plain": title and text only, no icon. */
  toast: { text: string; key?: string; vars?: Record<string, string | number>; sub?: string; sub_key?: string; code?: string; kind?: "ok" | "info" | "warn" | "plain";
    /** A button on the toast: `key` is its i18n text, `command` the backend command it calls (e.g. "reveal_path"). */
    action?: { key: string; command: string; args?: Record<string, unknown> } };
  /** `saved` (with `done`): the song is on this device now, the downloads list itself can follow a little later. */
  download: { key: string; progress: number | null; done: boolean; saved?: boolean };
  /** The core's view of the internet (phones): rows grey out what cannot play offline. */
  net: { offline: boolean };
  /** A song's spatial check finished (`spatial_check`): `key` is "<source>:<id>"; more than 2 channels = a real 5.1 / 7.1 version. */
  spatial: { key: string; channels: number; alternative: boolean };
  /** Tracks globally marked unavailable (or cleared once found again). */
  unavailable: { unavailable?: string[]; available?: string[] };
  devices: Device[];
  account: Account | null;
  /** The jam changed on its own (ended, left, taken over): the Jam snapshot (`jam_state`). */
  jam: { jam: unknown | null; waiting: string | null };
  /** A jam link was opened: show the Jam page of the Connect panel. */
  jam_open: { code?: string };
  /** Signed in with local data: the merge question (Settings > Account). */
  account_merge: { needed: boolean };
  /** Signed in (after the merge choice) or out: reload feeds; out also goes Home. */
  covers_cleared: Record<string, never>;
  account_reset: { signed_in: boolean };
  /** The sleep timer ran out. */
  sleep: { state: "done" };
  /** Private listening ended (the "next song" one is over). */
  private: { active: false };
  /** Mobile Discord Rich Presence status update. */
  discord: { mode: string; state: string; username: string | null; error: string | null; has_token: boolean; desktop_name: string | null; signed_in: boolean; can_login: boolean };
  update: UpdateInfo | null;
  /** Update download: bytes done and total (0 = not known yet); null when it ended. */
  update_progress: [number, number] | null;
  /** A tapped notification (glyph://update, glyph://album/..): the page to show. */
  open_page: { settings?: string; album?: { artist: string; title: string }; search?: string; artist?: string; list?: ListKey; profile?: string; invite?: string; view?: string };
  /** The server takes this app version no more (or again): "Update Glyph". */
  app_outdated: { outdated: boolean; min: string | null; current: string };
  /** Web player: neither YouTube nor the glyph-server backup plays here: point to the app. */
  web_playback_help: Record<string, never>;
  spectrum: [number, number, number];
  /** Text or link shared to Glyph (deep link, share sheet). */
  shared: string;
  /** Songs shared or opened with Glyph (an audio file on the phone): ask where they go. */
  pick_songs: { tracks: Track[]; file?: boolean };
  /** The share sheet reads a shared playlist: songs found so far. */
  share_progress: { done: number; total: number };
  /** A music link was copied in another app (desktop, window focused): offer to add it. */
  clipboard_link: string;
  /** The mini player window was opened or closed (Tauri). */
  mini: boolean;
  /** A plugin (or a glyph://plugin link) asks the window to open something. */
  plugin_ui:
    | { kind: "page"; id: string }
    | { kind: "view"; id: string }
    | { kind: "open_url"; url: string; name: string }
    | { kind: "search"; query: string; filter?: "all" | "tracks" | "albums" | "artists"; run?: boolean }
    /** A page a plugin opens (ui.navigate); `id` for a playlist. */
    | { kind: "navigate"; to: string; id?: string }
    | { kind: "artist"; name: string }
    | { kind: "install"; id: string }
    /** An AI assistant changed the plugins (mcp_tools.rs plugins_changed). */
    | { kind: "changed"; what: "install" | "uninstall" | "enable" | "disable" | "own" | "sync"; name: string }
    /** A .zip in the plugins folder could not be installed (plugins.rs watch_zips). */
    | { kind: "zip_failed"; name: string; error: string };
  /** Plugins changed how song rows look (songs.mark / songs.rules). */
  plugin_songs: import("../plugin-songs.svelte").SongDecos;
  /** A plugin changed what its title bar button shows (ui.status). */
  plugin_status: { plugin: string; status: import("../settings/types").PluginTopView["status"] };
  /** A plugin updated its custom view. */
  plugin_view: { plugin: string; view: import("../settings/types").PluginView };
  /** A plugin changed what one of its slots shows (ui.slot; null: empty). */
  plugin_slot: { plugin: string; id: string; html: string | null };
  /** Lyrics a plugin published for the song with this key (the UI's trackKey). */
  plugin_lyrics: { key: string; lyrics: Lyrics };
  /** Plugins started or stopped: plugin lyrics may be gone. */
  plugin_lyrics_reset: null;
  /** An import saved a playlist: open it. */
  open_playlist: string;
  /** Reading a link / file: songs read or matched so far (0/0 when done).
   *  `device`: a list of more than 100 songs, read by this device (slower). */
  import_progress: { done: number; total: number; phase?: "reading" | "matching"; device?: boolean };
  /** Real-time progress snapshot of a running/finished library transfer. */
  migrate_progress: import("../settings/types").MigrateProgress;
  /** AI assistants waiting for the user's yes or no (relay mode). */
  mcp_approvals: { id: string; client: string; code: string }[];
  /** Emitted by the desktop memory guard when the process tree approaches its RAM cap. */
  memory_pressure: { level: "soft" | "hard" };
  /** 30-second preview playback state inside the "Not the right one" modal. */
  wrong_song_preview: WrongSongPreviewState;
  /** An AI assistant asks for a picture of the app (plugin_api.rs `screenshot`). */
  mcp_screenshot: McpScreenshot;
}

export interface MatchAlternative {
  track: Track;
  confidence: number;
  preview_url?: string | null;
  tag?: string | null;
}

export interface MatchAlternativesResponse {
  current_source?: ProviderId | null;
  current_id?: string | null;
  alternatives: MatchAlternative[];
}

export interface WrongMatchReportResponse {
  recorded: boolean;
  promoted: boolean;
  votes: number;
  threshold: number;
}

export interface WrongSongPreviewState {
  key: string | null;
  status: "loading" | "playing" | "paused" | "stopped" | "error";
  position: number;
  duration: number;
  error?: string | null;
}

export type VideoKind = "official" | "live" | "lyric" | "topic" | "video";

export interface VideoCandidate {
  id: string;
  title: string;
  channel: string;
  duration_ms?: number | null;
  thumbnail?: string | null;
  kind: VideoKind;
}

export interface VideoSearchResponse {
  query: string;
  results: VideoCandidate[];
}

export interface VideoQuality {
  label: string;
  height: number;
  url: string;
  audio_url?: string | null;
  mime?: string | null;
}

export interface VideoResolveResponse {
  id: string;
  title?: string | null;
  channel?: string | null;
  duration_ms?: number | null;
  url: string;
  audio_url?: string | null;
  mime?: string | null;
  qualities?: VideoQuality[];
}

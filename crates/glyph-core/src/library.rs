//! Local library: liked songs, recently played (last 50), playlists, per-song
//! lyrics offsets. Persisted as JSON in the app data dir. Never leaves the device.

use crate::dedupe::{same_song, track_key, TrackIndex};
use crate::paths;

/// Applies to every user playlist, including imports and re-imports.
pub const MAX_PLAYLIST_TRACKS: usize = 5_000;
static PLAYLIST_TRACK_LIMIT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(MAX_PLAYLIST_TRACKS);
pub fn playlist_track_limit() -> usize {
    PLAYLIST_TRACK_LIMIT.load(std::sync::atomic::Ordering::Relaxed)
}
pub(crate) fn set_playlist_track_limit(limit: usize) {
    PLAYLIST_TRACK_LIMIT.store(limit.clamp(1, 50_000), std::sync::atomic::Ordering::Relaxed);
}
use glyph_protocol::Track;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Default)]
struct LikedCache(Mutex<Option<(usize, TrackIndex)>>);

impl Clone for LikedCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for LikedCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Max entries in "recently played".
pub const RECENT_LIMIT: usize = 1000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    /// Unix milliseconds. Older playlists may have no recorded creation time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<u64>,
    /// Available on this installation across accounts; never uploaded by sync.
    #[serde(default)]
    pub local_only: bool,
    pub id: String,
    pub name: String,
    pub tracks: Vec<Track>,
    /// Where it was imported from (URL), so a re-import only adds new songs.
    pub origin: Option<String>,
    /// Picture chosen by the user (local file in the data dir).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// Songs in it are downloaded automatically, newly added ones included.
    /// Synced (kind `autodl`) for signed-in users.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_download: bool,
    /// Handle of whoever shared it (opened from a short link); shown as the author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_by: Option<String>,
    /// Unix ms when each song was added to this playlist, keyed by `sync::track_id`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub track_added_at: BTreeMap<String, u64>,
    /// A few words about the playlist, shown under its name. Synced.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Who added each song (track id -> user id) in a shared playlist. No entry
    /// = added by the owner. Synced, merged like `track_added_at`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub track_added_by: BTreeMap<String, String>,
    /// Set when the playlist is shared with collaborators (local metadata,
    /// never part of the synced value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collab: Option<CollabRef>,
}

/// Link of a library playlist to its shared (collaborative) copy on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollabRef {
    /// Owner's handle.
    pub owner: String,
    pub owner_id: String,
    /// Playlist id in the owner's library.
    pub id: String,
    /// `owner` or `member`.
    pub role: String,
}

impl CollabRef {
    pub fn is_member(&self) -> bool {
        self.role == "member"
    }
}

impl Playlist {
    /// Joined playlist of someone else, mirrored from the server.
    pub fn is_collab_member(&self) -> bool {
        self.collab.as_ref().is_some_and(CollabRef::is_member)
    }
}

/// Longest playlist description (characters).
pub const DESCRIPTION_MAX: usize = 300;

/// A description as it is kept: one paragraph, trimmed, at most
/// [`DESCRIPTION_MAX`] characters, no control characters.
pub fn clean_description(text: &str) -> String {
    let flat: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    flat.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(DESCRIPTION_MAX).collect()
}

/// Songs one device asked another device of the account to download
/// ("Download on another device") while that device was offline or busy.
/// Synced (kind `device_download`); the target downloads them when it next
/// syncs and then removes the request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceDownload {
    /// Random id of the request (the sync key).
    pub id: String,
    /// Account device id of the device that downloads.
    pub target: String,
    /// Name of the sending device (for the toast on the target).
    #[serde(default)]
    pub from: String,
    pub tracks: Vec<Track>,
    /// Unix ms when it was asked.
    #[serde(default)]
    pub at: u64,
}

/// A folder in the library that holds own playlists (by id), so the user can
/// sort them. Folders do not nest; a playlist sits in at most one folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryFolder {
    pub id: String,
    pub name: String,
    /// Playlist ids in the order the user put them in.
    #[serde(default)]
    pub playlists: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistRevision {
    pub playlist: Playlist,
    pub saved_at: u64,
}

/// Per-song membership operation. Timestamp + installation id give every
/// operation a stable order; a removal wins an otherwise identical tie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistMembership {
    pub at: u64,
    pub device: String,
    pub present: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct LocalPlaylistArchive {
    trash: BTreeMap<String, Playlist>,
    versions: BTreeMap<String, PlaylistRevision>,
    membership: BTreeMap<String, BTreeMap<String, PlaylistMembership>>,
}

impl PlaylistMembership {
    pub fn newer_than(&self, other: &Self) -> bool {
        (self.at, &self.device, !self.present) > (other.at, &other.device, !other.present)
    }
}

/// A song list the library can point at (sidebar "recent", saved albums).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ListKey {
    Liked,
    Recent,
    Playlist { id: String },
    Album {
        title: String,
        artist: String,
        tracks: Vec<Track>,
        #[serde(default, rename = "playlistSource", skip_serializing_if = "Option::is_none")]
        playlist_source: Option<String>,
    },
    ArtistLiked { artist: String },
    /// Songs saved for offline use.
    Downloads,
    /// A mix made for the user (Daily Mix, "Rock Mix"). Its songs are not
    /// kept here: the app finds them in today's mixes, else in the songs
    /// played from it.
    Mix {
        id: String,
        title: String,
        #[serde(default)]
        hue: u16,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        label: String,
    },
}

impl ListKey {
    /// Same list (albums compare by title + artist, not by their songs).
    pub fn same(&self, other: &ListKey) -> bool {
        match (self, other) {
            (ListKey::Album { playlist_source: Some(a), .. }, ListKey::Album { playlist_source: Some(b), .. }) => a == b,
            (ListKey::Album { title: a, artist: b, .. }, ListKey::Album { title: c, artist: d, .. }) => {
                a.eq_ignore_ascii_case(c) && b.eq_ignore_ascii_case(d)
            }
            (ListKey::Mix { id: a, .. }, ListKey::Mix { id: b, .. }) => a == b,
            _ => self == other,
        }
    }
}

/// One entry of "recent searches": a song or an artist picked from search,
/// or a query searched without picking anything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SearchItem {
    Song { track: Track },
    Artist { name: String, #[serde(default, skip_serializing_if = "Option::is_none")] track: Option<Track> },
    Query { text: String },
}

impl SearchItem {
    fn same(&self, other: &SearchItem) -> bool {
        match (self, other) {
            (SearchItem::Song { track: a }, SearchItem::Song { track: b }) => same_entry(a, b),
            (SearchItem::Artist { name: a, .. }, SearchItem::Artist { name: b, .. }) => a.eq_ignore_ascii_case(b),
            (SearchItem::Query { text: a }, SearchItem::Query { text: b }) => a.trim().eq_ignore_ascii_case(b.trim()),
            _ => false,
        }
    }
}

/// One entry of "recently played": a song, or an artist whose page started
/// playback (so Home can show the artist next to the songs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecentItem {
    Song {
        track: Track,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<ListKey>,
    },
    Artist {
        name: String,
        /// A song of theirs, for the picture until the artist page has a photo.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<Track>,
    },
}

impl RecentItem {
    /// The song behind this entry (an artist's first song as its picture).
    pub fn track(&self) -> Option<&Track> {
        match self {
            RecentItem::Song { track, .. } => Some(track),
            RecentItem::Artist { track, .. } => track.as_ref(),
        }
    }

    pub fn artist_name(&self) -> Option<&str> {
        match self {
            RecentItem::Artist { name, .. } => Some(name),
            RecentItem::Song { .. } => None,
        }
    }

    fn same(&self, other: &RecentItem) -> bool {
        match (self, other) {
            (RecentItem::Song { track: a, .. }, RecentItem::Song { track: b, .. }) => same_entry(a, b),
            (RecentItem::Artist { name: a, .. }, RecentItem::Artist { name: b, .. }) => a.eq_ignore_ascii_case(b.trim()),
            _ => false,
        }
    }
}

/// "Recently played" before it held artists was a plain list of songs; keep
/// reading those files (an entry with a `kind` is the new tagged form).
#[derive(Deserialize)]
#[serde(untagged)]
enum RecentItemCompat {
    Item(RecentItem),
    Song(Track),
}

fn deserialize_recent<'de, D>(deserializer: D) -> Result<Vec<RecentItem>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<RecentItemCompat>::deserialize(deserializer)?;
    Ok(raw
        .into_iter()
        .map(|r| match r {
            RecentItemCompat::Item(i) => i,
            RecentItemCompat::Song(track) => RecentItem::Song { track, from: None },
        })
        .collect())
}

/// An artist the user follows (shown in the library and on Home).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FollowedArtist {
    pub name: String,
    /// A song of theirs, for the picture until the artist page has a photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<Track>,
}

/// Max entries in "recently opened lists".
pub const RECENT_LISTS_LIMIT: usize = 24;

/// Local listening activity; older listens lose half their weight every week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongActivity {
    pub track: Track,
    pub score: f64,
    pub last_listened: u64,
}
impl SongActivity {
    fn weight(&self, now: u64) -> f64 {
        if !self.score.is_finite() || self.score < 0.0 { return 0.0; }
        self.score * (-((now.saturating_sub(self.last_listened)) as f64) / (7.0 * 86400.0)).exp2()
    }
}

#[derive(Debug, Clone, Default)]
pub struct LibraryPath(pub Option<PathBuf>);
impl PartialEq for LibraryPath {
    fn eq(&self, _: &Self) -> bool { true }
}

/// Runtime flag skipped during serialization and equality checks.
#[derive(Debug, Clone, Default)]
pub struct TransientFlag(pub bool);
impl PartialEq for TransientFlag {
    fn eq(&self, _: &Self) -> bool { true }
}

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

/// A song and the version the listener picked for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongMatch {
    pub original: Track,
    pub chosen: Track,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub playlist_membership: BTreeMap<String, BTreeMap<String, PlaylistMembership>>,
    /// Immutable playlist checkpoints, keyed by content hash.
    #[serde(default)]
    pub playlist_versions: BTreeMap<String, PlaylistRevision>,
    #[serde(default)]
    pub playlist_trash: BTreeMap<String, Playlist>,
    /// When this device saw each playlist go into the trash (unix seconds).
    #[serde(default)]
    pub playlist_trashed_at: BTreeMap<String, u64>,
    /// Explicit recommendation preference by normalized artist: -2 block,
    /// -1 less, +1 more. Removing an entry resets the preference.
    #[serde(default)]
    pub recommendation_feedback: BTreeMap<String, i8>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub guest_imports: std::collections::BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub guest_stats_imported: BTreeMap<String, crate::stats::MonthStats>,
    /// Captured by every asynchronous save, so account switches cannot redirect it.
    #[serde(skip)]
    pub storage_path: LibraryPath,
    /// Set when `load_from` pruned bloated playlist revisions so the file is compacted on next save.
    #[serde(skip)]
    pub compacted_on_load: TransientFlag,
    pub liked: Vec<Track>,
    /// Unix ms when each song was added to Liked Songs, keyed by `sync::track_id`.
    /// Synced with each liked song so ordering stays consistent across devices.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub liked_at: BTreeMap<String, u64>,
    /// Unix ms of the last "Clear Liked Songs" action (0 = never).
    /// Synced as a single `liked_clear` signal instead of per-song tombstones.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub liked_cleared_at: u64,
    /// Per-device activity; excluded from account sync. Capped at 500 songs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub song_activity: BTreeMap<String, SongActivity>,
    #[serde(default, deserialize_with = "deserialize_recent")]
    pub recent: Vec<RecentItem>,
    pub playlists: Vec<Playlist>,
    /// Lyrics offsets in ms, keyed by normalised `title|artist`.
    #[serde(default)]
    pub lyrics_offsets: BTreeMap<String, i64>,
    /// Versions picked with "Not the right one", keyed by the song's
    /// `source:id`. Synced, so every device of the account plays them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub song_matches: BTreeMap<String, SongMatch>,
    /// Songs picked from search, newest first (the search bar's dropdown).
    #[serde(default)]
    pub search_history: Vec<Track>,
    /// Albums saved with the heart (shown in the library).
    #[serde(default)]
    pub saved_albums: Vec<ListKey>,
    /// Lists opened recently, newest first (sidebar).
    #[serde(default)]
    pub recent_lists: Vec<ListKey>,
    /// Lists pinned to the top of the sidebar and the library.
    #[serde(default)]
    pub pinned: Vec<ListKey>,
    /// Library folders holding own playlists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<LibraryFolder>,
    /// Liked Songs was downloaded once: newly liked songs download too.
    #[serde(default)]
    pub liked_auto_download: bool,
    /// How much each list is used (listening from it, opening it): list id
    /// -> (score, last use, Unix s). Orders the sidebar; fades over weeks.
    #[serde(default)]
    pub list_activity: BTreeMap<String, (f64, u64)>,
    /// Followed artists, newest first.
    #[serde(default)]
    pub followed: Vec<FollowedArtist>,
    /// Recent searches (songs and artists), newest first. Replaces
    /// `search_history`, which is migrated on load.
    #[serde(default)]
    pub search_items: Vec<SearchItem>,
    /// Artists the user chose not to see (search, radio).
    #[serde(default)]
    pub hidden_artists: Vec<String>,
    /// Songs started per artist (normalised name), for the taste profile.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub artist_plays: BTreeMap<String, u32>,
    /// Songs skipped within 30 s per artist (normalised name).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub artist_skips: BTreeMap<String, u32>,
    /// Artist pages opened lately, newest first (sidebar next to the lists).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_artists: Vec<FollowedArtist>,
    /// Sidebar entries the user hid ([`Library::list_id`] / [`Library::artist_id`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidebar_hidden: Vec<String>,
    /// Opt-in listening statistics (empty while turned off).
    #[serde(default, skip_serializing_if = "crate::stats::Stats::is_empty")]
    pub stats: crate::stats::Stats,
    /// Local music taste profile signals, onboarding favorites, and tag cache.
    #[serde(default, skip_serializing_if = "crate::taste::TasteData::is_empty")]
    pub taste: crate::taste::TasteData,
    /// Downloads waiting for another device of the account (see [`DeviceDownload`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub device_downloads: Vec<DeviceDownload>,
    /// Transient lookup index for `liked` so `is_liked` is O(1) during UI rendering.
    #[serde(skip)]
    liked_cache: LikedCache,
}

/// Lightweight local activity snapshot persisted separately on high-frequency
/// playback and navigation events so the full library (`liked`, `playlists`,
/// `saved_albums`, etc.) is not cloned and pretty-printed on every listen.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LibraryActivity {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub song_activity: BTreeMap<String, SongActivity>,
    #[serde(default, deserialize_with = "deserialize_recent")]
    pub recent: Vec<RecentItem>,
    #[serde(default)]
    pub recent_lists: Vec<ListKey>,
    #[serde(default)]
    pub list_activity: BTreeMap<String, (f64, u64)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub artist_plays: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub artist_skips: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_artists: Vec<FollowedArtist>,
    #[serde(default, skip_serializing_if = "crate::stats::Stats::is_empty")]
    pub stats: crate::stats::Stats,
    #[serde(default, skip_serializing_if = "crate::taste::TasteActivity::is_empty")]
    pub taste: crate::taste::TasteActivity,
}

impl LibraryActivity {
    pub fn save(&self) -> anyhow::Result<()> {
        self.save_to(&Library::activity_path())
    }

    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        let bytes = serde_json::to_vec(self)?;
        paths::write_atomic(path, &bytes)
    }
}

/// Max entries in the search history.
pub const SEARCH_HISTORY_LIMIT: usize = 20;
/// Longest playlist name in characters (longer ones are cut).
pub const PLAYLIST_NAME_MAX: usize = 100;
/// Artist pages remembered for the sidebar.
const RECENT_ARTISTS_LIMIT: usize = 24;

/// A playlist name as stored: trimmed, at most [`PLAYLIST_NAME_MAX`] characters.
/// An album key without songs (nothing to play, not worth saving).
fn tracks_empty(key: &ListKey) -> bool {
    matches!(key, ListKey::Album { tracks, .. } if tracks.is_empty())
}

pub fn clean_playlist_name(name: &str) -> String {
    name.trim().chars().take(PLAYLIST_NAME_MAX).collect::<String>().trim_end().to_string()
}

/// Folder names follow the playlist name rules.
pub fn clean_folder_name(name: &str) -> String {
    clean_playlist_name(name)
}

impl Library {
    pub fn path() -> PathBuf {
        paths::data_dir().join("library.json")
    }

    pub fn guest_path() -> PathBuf {
        if paths::data_dir().join("legacy-library-account.json").exists() {
            paths::data_dir().join("guest").join("library.json")
        } else { Self::path() }
    }

    pub fn activity_path() -> PathBuf {
        Self::activity_path_for(&Self::path())
    }

    pub fn activity_path_for(path: &Path) -> PathBuf {
        path.with_extension("activity.json")
    }

    pub fn activity_snapshot(&self) -> LibraryActivity {
        LibraryActivity {
            song_activity: self.song_activity.clone(),
            recent: self.recent.clone(),
            recent_lists: self.recent_lists.clone(),
            list_activity: self.list_activity.clone(),
            artist_plays: self.artist_plays.clone(),
            artist_skips: self.artist_skips.clone(),
            recent_artists: self.recent_artists.clone(),
            stats: self.stats.clone(),
            taste: self.taste.activity_snapshot(),
        }
    }

    pub fn apply_activity(&mut self, act: LibraryActivity) {
        self.song_activity = act.song_activity;
        self.recent = act.recent;
        self.recent_lists = act.recent_lists;
        self.list_activity = act.list_activity;
        self.artist_plays = act.artist_plays;
        self.artist_skips = act.artist_skips;
        if !act.recent_artists.is_empty() {
            self.recent_artists = act.recent_artists;
        }
        if !act.stats.is_empty() {
            self.stats = act.stats;
        }
        if !act.taste.is_empty() {
            self.taste.apply_activity(act.taste);
        }
    }

    /// Missing file = empty library. A corrupt file is kept as `library.json.bak`.
    pub fn load() -> anyhow::Result<Self> {
        let account_path = crate::account::library_path();
        if account_path.is_some() && crate::account::stored_guest_merge_pending() {
            return Self::load_with_local(&Self::guest_path());
        }
        let marker = paths::data_dir().join("legacy-library-account.json");
        if let Some(path) = account_path.as_ref().filter(|path| !path.exists() && Self::path().exists() && !marker.exists()) {
            // Preserve the old files as an archive, but never expose an old
            // signed-in library as the guest's data after the migration.
            let legacy = Self::load_from(&Self::path())?;
            legacy.save_to(path)?;
            paths::write_json(&marker, &path.display().to_string())?;
        }
        Self::load_with_local(&account_path.unwrap_or_else(Self::guest_path))
    }

    /// The library at `path` with this device's own playlists. Hashing every
    /// playlist is the slow part of a start, so it runs once, at the end.
    fn load_with_local(path: &Path) -> anyhow::Result<Self> {
        let mut lib = Self::read_from(path)?;
        lib.read_local_playlists()?;
        lib.checkpoint_loaded();
        Ok(lib)
    }

    pub fn load_from(path: &Path) -> anyhow::Result<Self> {
        let mut lib = Self::read_from(path)?;
        lib.checkpoint_loaded();
        Ok(lib)
    }

    /// First checkpoint after reading the files. A file with too many old
    /// playlist versions is written again (smaller) with the next save.
    fn checkpoint_loaded(&mut self) {
        let before_versions = self.playlist_versions.len();
        self.checkpoint_playlists();
        if self.playlist_versions.len() < before_versions {
            self.compacted_on_load.0 = true;
        }
    }

    /// Reads the files only: the caller has to run `checkpoint_loaded`.
    fn read_from(path: &Path) -> anyhow::Result<Self> {
        let mut lib = match std::fs::read(path) {
            Ok(bytes) => match serde_json::from_slice::<Library>(&bytes) {
                Ok(mut lib) => {
                    // Older files only had songs in the search history.
                    if lib.search_items.is_empty() && !lib.search_history.is_empty() {
                        lib.search_items = lib.search_history.drain(..).map(|track| SearchItem::Song { track }).collect();
                    }
                    lib
                }
                Err(e) => {
                    let _ = std::fs::copy(path, path.with_extension("json.bak"));
                    return Err(anyhow::anyhow!("library file is corrupt (backup kept): {e}"));
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        if let Ok(act_bytes) = std::fs::read(Self::activity_path_for(path)) {
            if let Ok(act) = serde_json::from_slice::<LibraryActivity>(&act_bytes) {
                lib.apply_activity(act);
            }
        }
        lib.storage_path.0 = Some(path.to_path_buf());
        Ok(lib)
    }

    pub fn save(&self) -> anyhow::Result<()> {
        self.save_to(&self.storage_path.0.clone().unwrap_or_else(Self::path))?;
        paths::write_json(&paths::data_dir().join("local-playlists.json"), &self.playlists.iter().filter(|p| p.local_only).collect::<Vec<_>>())?;
        let archive = LocalPlaylistArchive {
            trash: self.playlist_trash.iter().filter(|(_, p)| p.local_only).map(|(k,v)| (k.clone(),v.clone())).collect(),
            versions: self.playlist_versions.iter().filter(|(_, v)| v.playlist.local_only).map(|(k,v)| (k.clone(),v.clone())).collect(),
            membership: self.playlist_membership.iter().filter(|(id, _)| self.playlist(id).or_else(|| self.playlist_trash.get(*id)).is_some_and(|p| p.local_only)).map(|(k,v)| (k.clone(),v.clone())).collect(),
        };
        paths::write_json(&paths::data_dir().join("local-playlist-archive.json"), &archive)
    }

    pub fn load_local_playlists(&mut self) -> anyhow::Result<()> {
        if self.read_local_playlists()? {
            self.checkpoint_playlists();
        }
        Ok(())
    }

    /// Takes over the playlists kept on this device only, without a
    /// checkpoint. `false` when there is no such file.
    fn read_local_playlists(&mut self) -> anyhow::Result<bool> {
        let path = paths::data_dir().join("local-playlists.json");
        let local: Vec<Playlist> = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        self.playlists.retain(|p| !p.local_only);
        self.playlists.extend(local.into_iter().filter(|p| p.local_only));
        match std::fs::read(paths::data_dir().join("local-playlist-archive.json")) {
            Ok(bytes) => {
                let archive: LocalPlaylistArchive = serde_json::from_slice(&bytes)?;
                self.playlist_trash.retain(|_, p| !p.local_only);
                self.playlist_versions.retain(|_, v| !v.playlist.local_only);
                self.playlist_trash.extend(archive.trash.into_iter().filter(|(_, p)| p.local_only));
                self.playlist_versions.extend(archive.versions.into_iter().filter(|(_, v)| v.playlist.local_only));
                self.playlist_membership.extend(archive.membership);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(true)
    }

    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        paths::write_json(path, self)?;
        let _ = std::fs::remove_file(Self::activity_path_for(path));
        Ok(())
    }

    pub fn save_activity(&self) -> anyhow::Result<()> {
        self.save_activity_to(&self.storage_path.0.clone().unwrap_or_else(Self::path))
    }

    pub fn save_activity_to(&self, path: &Path) -> anyhow::Result<()> {
        self.activity_snapshot().save_to(&Self::activity_path_for(path))
    }

    pub fn is_liked(&self, track: &Track) -> bool {
        if self.liked.len() <= 4 {
            return self.liked.iter().any(|t| same_entry(t, track));
        }
        let len = self.liked.len();
        if let Ok(mut guard) = self.liked_cache.0.lock() {
            let idx = match guard.as_mut() {
                Some((n, idx)) if *n == len => idx,
                _ => {
                    let built = TrackIndex::from_tracks(&self.liked);
                    *guard = Some((len, built));
                    &mut guard.as_mut().unwrap().1
                }
            };
            return idx.contains(track);
        }
        self.liked.iter().any(|t| same_entry(t, track))
    }

    /// Call after changing liked-track metadata in place (e.g. remote sync).
    pub(crate) fn invalidate_liked_index(&mut self) {
        *self.liked_cache.0.get_mut().unwrap() = None;
    }

    /// Position in `self.liked` for a song with `liked_at = ts` (newest first,
    /// deterministic tie-break by `sync::track_id`).
    pub(crate) fn liked_insert_pos(&self, id: &str, ts: u64) -> usize {
        self.liked
            .iter()
            .position(|t| {
                let tid = crate::sync::track_id(t);
                let t_ts = self.liked_at.get(&tid).copied().unwrap_or(0);
                t_ts < ts || (t_ts == ts && tid.as_str() > id)
            })
            .unwrap_or(self.liked.len())
    }

    pub fn toggle_like(&mut self, track: &Track) {
        if let Some(i) = self.liked.iter().position(|t| same_entry(t, track)) {
            let removed = self.liked.remove(i);
            self.liked_at.remove(&crate::sync::track_id(&removed));
            self.liked_at.remove(&crate::sync::track_id(track));
        } else {
            let max_ts = self.liked_at.values().copied().max().unwrap_or(0);
            let ts = paths::now_ms().max(max_ts.saturating_add(1));
            self.liked_at.insert(crate::sync::track_id(track), ts);
            self.liked.insert(0, track.clone());
        }
        if let Ok(mut g) = self.liked_cache.0.lock() {
            *g = None;
        }
    }

    /// Removes all songs from Liked Songs and bumps `liked_cleared_at` so sync
    /// sends a single `liked_clear` signal instead of one deletion per song.
    pub fn clear_liked(&mut self, now_ms: u64) {
        self.liked.clear();
        self.liked_at.clear();
        self.liked_cleared_at = now_ms.max(self.liked_cleared_at.saturating_add(1));
        if let Ok(mut g) = self.liked_cache.0.lock() {
            *g = None;
        }
    }

    /// Counts a started song for its artists (taste profile).
    pub fn record_play(&mut self, track: &Track) {
        for a in crate::taste::credited(&track.artist) {
            *self.artist_plays.entry(a).or_default() += 1;
        }
        // Keep the map small: drop the rarest when it grows.
        if self.artist_plays.len() > 2000 {
            let mut v: Vec<(String, u32)> = std::mem::take(&mut self.artist_plays).into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1));
            v.truncate(1500);
            self.artist_plays = v.into_iter().collect();
        }
    }

    /// Record a meaningful listen, once playback has reached the listening threshold.
    pub fn record_listen(&mut self, track: &Track, now: u64) {
        let key = format!("{}|{}", crate::dedupe::normalize_title(&track.title), crate::dedupe::normalize_artist(&track.artist));
        let score = self.song_activity.get(&key).map(|a| a.weight(now)).unwrap_or(0.0) + 1.0;
        self.song_activity.insert(key, SongActivity { track: track.clone(), score, last_listened: now });
        if self.song_activity.len() > 500 {
            let mut ranked: Vec<_> = std::mem::take(&mut self.song_activity).into_iter().collect();
            ranked.sort_by(|a,b| b.1.weight(now).total_cmp(&a.1.weight(now)).then(b.1.last_listened.cmp(&a.1.last_listened)));
            ranked.truncate(500);
            self.song_activity = ranked.into_iter().collect();
        }
    }

    /// Frequent and still-active songs, not the chronological recent list.
    pub fn active_tracks(&self, limit: usize, now: u64) -> Vec<Track> {
        let mut entries: Vec<_> = self.song_activity.values().map(|a| (a.weight(now), a)).filter(|(weight,_)| *weight >= 0.125).collect();
        entries.sort_by(|(wa,a),(wb,b)| wb.total_cmp(wa).then(b.last_listened.cmp(&a.last_listened)).then(a.track.title.cmp(&b.track.title)));
        entries.into_iter().take(limit).map(|(_,a)| a.track.clone()).collect()
    }

    /// Own playlists by recent listening to their songs (most active first);
    /// playlists with no recent activity are left out.
    pub fn active_playlists(&self, now: u64) -> Vec<String> {
        if self.song_activity.is_empty() {
            return Vec::new();
        }
        let mut ranked: Vec<(f64, &str)> = self
            .playlists
            .iter()
            .filter(|p| p.shared_by.is_none())
            .map(|p| {
                let w: f64 = p
                    .tracks
                    .iter()
                    .filter_map(|t| {
                        let key = format!("{}|{}", crate::dedupe::normalize_title(&t.title), crate::dedupe::normalize_artist(&t.artist));
                        self.song_activity.get(&key).map(|a| a.weight(now) as f64)
                    })
                    .sum();
                (w, p.id.as_str())
            })
            .filter(|(w, _)| *w >= 0.125)
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        ranked.into_iter().map(|(_, id)| id.to_string()).collect()
    }

    /// Counts an early skip for the song's artists.
    pub fn record_skip(&mut self, track: &Track) {
        if self.taste.temporary_skip(track, crate::paths::now_unix()) {
            return;
        }
        for a in crate::taste::credited(&track.artist) {
            *self.artist_skips.entry(a).or_default() += 1;
        }
        if self.artist_skips.len() > 2000 {
            let mut v: Vec<(String, u32)> = std::mem::take(&mut self.artist_skips).into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1));
            v.truncate(1500);
            self.artist_skips = v.into_iter().collect();
        }
    }

    /// Songs in "recently played", newest first (artists are skipped).
    pub fn recent_tracks(&self) -> impl Iterator<Item = &Track> + '_ {
        self.recent.iter().filter_map(|i| match i {
            RecentItem::Song { track, .. } => Some(track),
            RecentItem::Artist { .. } => None,
        })
    }

    /// Push to front, dedupe, cap at `RECENT_LIMIT` (keeps the list playback started from, if any).
    pub fn push_recent_from(&mut self, track: Track, from: Option<ListKey>) {
        self.push_recent_item(RecentItem::Song { track, from });
    }

    /// Push to front, dedupe, cap at `RECENT_LIMIT`.
    pub fn push_recent(&mut self, track: Track) {
        self.push_recent_from(track, None);
    }

    /// Remember that playback started from an artist's page, so the artist
    /// shows in "recently played" next to the songs.
    pub fn push_recent_artist(&mut self, name: &str, track: Option<Track>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.push_recent_item(RecentItem::Artist { name: name.to_string(), track });
    }

    fn push_recent_item(&mut self, item: RecentItem) {
        self.recent.retain(|i| !i.same(&item));
        self.recent.insert(0, item);
        self.recent.truncate(RECENT_LIMIT);
    }

    /// Removes the song from "recently played" (the artist entry stays).
    pub fn remove_recent_song(&mut self, track: &Track) {
        self.recent.retain(|i| match i {
            RecentItem::Song { track: t, .. } => !same_entry(t, track),
            RecentItem::Artist { .. } => true,
        });
    }

    /// Remember a song picked from search: front, deduped, capped.
    pub fn push_search(&mut self, track: Track) {
        self.push_search_item(SearchItem::Song { track });
    }

    /// Remember an artist opened from search.
    pub fn push_search_artist(&mut self, name: &str, track: Option<Track>) {
        self.push_search_item(SearchItem::Artist { name: name.trim().to_string(), track });
    }

    /// Remember a query that was searched but nothing picked from.
    pub fn push_search_query(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.push_search_item(SearchItem::Query { text: text.to_string() });
        }
    }

    fn push_search_item(&mut self, item: SearchItem) {
        self.search_items.retain(|i| !i.same(&item));
        self.search_items.insert(0, item);
        self.search_items.truncate(SEARCH_HISTORY_LIMIT);
    }

    pub fn remove_search(&mut self, index: usize) {
        if index < self.search_items.len() {
            self.search_items.remove(index);
        }
    }

    pub fn is_hidden(&self, artist: &str) -> bool {
        self.hidden_artists.iter().any(|a| a.eq_ignore_ascii_case(artist.trim()))
    }

    /// Hides or shows an artist again. Returns true when now hidden.
    pub fn toggle_hidden(&mut self, artist: &str) -> bool {
        if let Some(i) = self.hidden_artists.iter().position(|a| a.eq_ignore_ascii_case(artist.trim())) {
            self.hidden_artists.remove(i);
            false
        } else {
            self.hidden_artists.push(artist.trim().to_string());
            true
        }
    }

    pub fn is_following(&self, name: &str) -> bool {
        self.followed.iter().any(|a| a.name.eq_ignore_ascii_case(name))
    }

    /// Follows or unfollows an artist. Returns true when now following.
    pub fn toggle_follow(&mut self, name: &str, track: Option<Track>) -> bool {
        if let Some(i) = self.followed.iter().position(|a| a.name.eq_ignore_ascii_case(name)) {
            self.followed.remove(i);
            false
        } else {
            self.followed.insert(0, FollowedArtist { name: name.trim().to_string(), track });
            true
        }
    }

    pub fn is_saved(&self, key: &ListKey) -> bool {
        self.saved_albums.iter().any(|k| k.same(key))
    }

    /// Saves or unsaves an album. Returns true when it is now saved.
    pub fn toggle_saved(&mut self, key: ListKey) -> bool {
        if let Some(i) = self.saved_albums.iter().position(|k| k.same(&key)) {
            self.saved_albums.remove(i);
            false
        } else {
            self.saved_albums.insert(0, key);
            true
        }
    }

    /// Remembers an opened list: front, deduped, capped.
    /// Short stable id of a list for `list_activity`.
    pub fn list_id(key: &ListKey) -> String {
        match key {
            ListKey::Liked => "liked".into(),
            ListKey::Recent => "recent".into(),
            ListKey::Downloads => "downloads".into(),
            ListKey::Playlist { id } => format!("pl:{id}"),
            ListKey::Album { title, artist, .. } => format!("al:{}|{}", title.to_lowercase(), artist.to_lowercase()),
            ListKey::ArtistLiked { artist } => format!("ar:{}", artist.to_lowercase()),
            ListKey::Mix { id, .. } => format!("mix:{id}"),
        }
    }

    /// Adds `amount` of use to a list (a song listened from it: 1, opening it: less).
    pub fn record_list_use(&mut self, key: &ListKey, amount: f64, now: u64) {
        self.record_use(&Self::list_id(key), amount, now);
    }

    /// [`Library::record_list_use`] by sidebar id (lists and artist pages).
    pub fn record_use(&mut self, id: &str, amount: f64, now: u64) {
        let id = id.to_string();
        let w = self.use_weight(&id, now) + amount;
        self.list_activity.insert(id, (w, now));
        if self.list_activity.len() > 200 {
            let mut v: Vec<_> = std::mem::take(&mut self.list_activity).into_iter().collect();
            v.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
            v.truncate(150);
            self.list_activity = v.into_iter().collect();
        }
    }

    /// Current use of a list, halving every two weeks without use.
    pub fn list_weight(&self, key: &ListKey, now: u64) -> f64 {
        self.use_weight(&Self::list_id(key), now)
    }

    /// Current use by sidebar id, halving every two weeks without use.
    pub fn use_weight(&self, id: &str, now: u64) -> f64 {
        self.list_activity
            .get(id)
            .map_or(0.0, |(s, at)| s * (-((now.saturating_sub(*at)) as f64) / (14.0 * 86400.0)).exp2())
    }

    /// Sidebar id of an artist page.
    pub fn artist_id(name: &str) -> String {
        format!("artist:{}", name.trim().to_lowercase())
    }

    /// Remembers an opened artist page (sidebar): front, deduped, capped.
    pub fn push_recent_artist_page(&mut self, name: &str, track: Option<Track>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let track = track.or_else(|| self.recent_artists.iter().find(|a| a.name.eq_ignore_ascii_case(name)).and_then(|a| a.track.clone()));
        self.recent_artists.retain(|a| !a.name.eq_ignore_ascii_case(name));
        self.recent_artists.insert(0, FollowedArtist { name: name.to_string(), track });
        self.recent_artists.truncate(RECENT_ARTISTS_LIMIT);
    }

    pub fn is_sidebar_hidden(&self, id: &str) -> bool {
        self.sidebar_hidden.iter().any(|h| h == id)
    }

    /// Hides a list / artist from the sidebar or shows it again. Returns
    /// true when it is now hidden.
    pub fn toggle_sidebar_hidden(&mut self, id: &str) -> bool {
        if let Some(i) = self.sidebar_hidden.iter().position(|h| h == id) {
            self.sidebar_hidden.remove(i);
            false
        } else {
            self.sidebar_hidden.push(id.to_string());
            true
        }
    }

    pub fn push_recent_list(&mut self, key: ListKey) {
        self.recent_lists.retain(|k| !k.same(&key));
        self.recent_lists.insert(0, key);
        self.recent_lists.truncate(RECENT_LISTS_LIMIT);
    }

    pub fn create_playlist(&mut self, name: &str) -> &mut Playlist {
        self.playlists.push(Playlist {
            created_at: Some(crate::paths::now_ms()),
            local_only: false,
            id: uuid::Uuid::new_v4().simple().to_string(),
            name: clean_playlist_name(name),
            tracks: vec![],
            origin: None,
            cover: None,
            auto_download: false,
            shared_by: None,
            track_added_at: BTreeMap::new(),
            description: String::new(),
            track_added_by: BTreeMap::new(),
            collab: None,
        });
        self.playlists.last_mut().expect("just pushed")
    }

    pub fn playlist(&self, id: &str) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.id == id)
    }

    pub fn playlist_mut(&mut self, id: &str) -> Option<&mut Playlist> {
        self.playlists.iter_mut().find(|p| p.id == id)
    }

    /// New folder with `playlists` moved into it; returns its id.
    pub fn create_folder(&mut self, name: &str, playlists: &[String]) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.folders.push(LibraryFolder { id: id.clone(), name: clean_folder_name(name), playlists: vec![] });
        for p in playlists {
            self.set_playlist_folder(p, Some(&id));
        }
        id
    }

    pub fn folder(&self, id: &str) -> Option<&LibraryFolder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn rename_folder(&mut self, id: &str, name: &str) {
        if let Some(f) = self.folders.iter_mut().find(|f| f.id == id) {
            f.name = clean_folder_name(name);
        }
    }

    /// Removes the folder; its playlists go back to the top of the library.
    pub fn delete_folder(&mut self, id: &str) {
        self.folders.retain(|f| f.id != id);
    }

    /// Folder the playlist is in, if any.
    pub fn folder_of(&self, playlist: &str) -> Option<&LibraryFolder> {
        self.folders.iter().find(|f| f.playlists.iter().any(|p| p == playlist))
    }

    /// Moves a playlist into `folder` (at its end), or out of every folder
    /// with `None`. An unknown folder leaves the playlist where it was.
    pub fn set_playlist_folder(&mut self, playlist: &str, folder: Option<&str>) {
        if folder.is_some_and(|id| self.folder(id).is_none()) {
            return;
        }
        if folder.is_some() && self.folder_of(playlist).map(|f| f.id.as_str()) == folder {
            return;
        }
        for f in &mut self.folders {
            f.playlists.retain(|p| p != playlist);
        }
        if let Some(f) = folder.and_then(|id| self.folders.iter_mut().find(|f| f.id == id)) {
            f.playlists.push(playlist.to_string());
        }
    }

    pub fn rename_playlist(&mut self, id: &str, name: &str) {
        if let Some(p) = self.playlist_mut(id) {
            p.name = clean_playlist_name(name);
        }
    }

    pub fn set_playlist_cover(&mut self, id: &str, cover: Option<String>) {
        if let Some(p) = self.playlist_mut(id) {
            p.cover = cover;
        }
    }

    pub fn delete_playlist(&mut self, id: &str) {
        self.checkpoint_playlists();
        if let Some(p) = self.playlist(id).cloned() { self.playlist_trash.insert(id.to_string(), p);
            self.playlist_trashed_at.insert(id.to_string(), paths::now_unix()); }
        self.playlists.retain(|p| p.id != id);
        self.recent_lists.retain(|k| k != &ListKey::Playlist { id: id.to_string() });
    }

    pub fn checkpoint_playlists(&mut self) {
        use sha2::{Digest, Sha256};
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let mut device_id: Option<String> = None;
        let get_device = |slot: &mut Option<String>| -> String {
            slot.get_or_insert_with(crate::server_client::install_id).clone()
        };
        for p in &self.playlists {
            let fresh = !self.playlist_membership.contains_key(&p.id);
            let membership = self.playlist_membership.entry(p.id.clone()).or_default();
            let ids: std::collections::BTreeSet<_> = p.tracks.iter().map(crate::sync::track_id).collect();
            for (id, op) in membership.iter_mut() {
                let present = ids.contains(id);
                if present != op.present {
                    *op = PlaylistMembership { at: now.max(op.at.saturating_add(1)), device: get_device(&mut device_id), present };
                }
            }
            for id in ids {
                membership.entry(id).or_insert_with(|| PlaylistMembership { at: if fresh { 0 } else { now }, device: get_device(&mut device_id), present: true });
            }
            let bytes = serde_json::to_vec(p).unwrap_or_default();
            let key = format!("{:x}", Sha256::digest(bytes));
            if !self.playlist_versions.contains_key(&key) {
                // If the newest saved revision for this playlist has the exact
                // same structure (name, cover, description, local_only, track IDs
                // in the same order), only track metadata (album/cover/duration)
                // was backfilled: update that revision in place instead of
                // piling up duplicate copies of large playlists.
                let same_structure = |a: &Playlist, b: &Playlist| -> bool {
                    a.name == b.name
                        && a.description == b.description
                        && a.cover == b.cover
                        && a.local_only == b.local_only
                        && a.tracks.len() == b.tracks.len()
                        && a.tracks
                            .iter()
                            .zip(&b.tracks)
                            .all(|(x, y)| crate::sync::track_id(x) == crate::sync::track_id(y))
                };
                let replace_key = self
                    .playlist_versions
                    .iter()
                    .filter(|(_, v)| v.playlist.id == p.id)
                    .max_by(|(ka, a), (kb, b)| a.saved_at.cmp(&b.saved_at).then_with(|| ka.cmp(kb)))
                    .filter(|(_, v)| same_structure(&v.playlist, p))
                    .map(|(k, _)| k.clone());
                let saved_at = if let Some(old_k) = replace_key {
                    self.playlist_versions.remove(&old_k).map_or_else(paths::now_unix, |v| v.saved_at)
                } else {
                    paths::now_unix()
                };
                self.playlist_versions.insert(key, PlaylistRevision { playlist: p.clone(), saved_at });
            }
        }
        self.prune_playlist_versions();
    }

    /// Drops orphaned playlist revisions (for playlists neither active nor in
    /// the trash) and caps retained revisions per playlist so `library.json`
    /// never grows unboundedly for large playlists.
    pub fn prune_playlist_versions(&mut self) {
        use std::collections::{HashMap, HashSet};
        const MAX_VERSIONS_SMALL: usize = 10;
        const MAX_VERSIONS_LARGE: usize = 4;
        const LARGE_TRACK_THRESHOLD: usize = 150;

        self.purge_old_trash(paths::now_unix());

        let active: HashSet<&str> = self
            .playlists
            .iter()
            .map(|p| p.id.as_str())
            .chain(self.playlist_trash.keys().map(String::as_str))
            .collect();
        self.playlist_versions.retain(|_, v| active.contains(v.playlist.id.as_str()));

        let mut by_playlist: HashMap<String, Vec<(u64, String, usize)>> = HashMap::new();
        for (k, v) in &self.playlist_versions {
            by_playlist
                .entry(v.playlist.id.clone())
                .or_default()
                .push((v.saved_at, k.clone(), v.playlist.tracks.len()));
        }
        for (pid, mut revs) in by_playlist {
            let max_tracks = revs.iter().map(|(_, _, n)| *n).max().unwrap_or(0)
                .max(self.playlist(&pid).map_or(0, |p| p.tracks.len()));
            let cap = if max_tracks > LARGE_TRACK_THRESHOLD {
                MAX_VERSIONS_LARGE
            } else {
                MAX_VERSIONS_SMALL
            };
            if revs.len() <= cap {
                continue;
            }
            revs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
            for (_, k, _) in revs.into_iter().skip(cap) {
                self.playlist_versions.remove(&k);
            }
        }
    }

    /// Deletes playlists for good once they are 7 days in the trash.
    fn purge_old_trash(&mut self, now: u64) {
        const KEEP_SECS: u64 = 7 * 24 * 60 * 60;
        self.playlist_trashed_at.retain(|id, _| self.playlist_trash.contains_key(id));
        let old: Vec<String> = self
            .playlist_trash
            .keys()
            .filter(|id| now.saturating_sub(*self.playlist_trashed_at.entry((*id).clone()).or_insert(now)) >= KEEP_SECS)
            .cloned()
            .collect();
        for id in old {
            self.purge_playlist(&id);
            self.playlist_trashed_at.remove(&id);
        }
    }

    pub fn restore_playlist(&mut self, id: &str) -> bool {
        let Some(p) = self.playlist_trash.remove(id) else { return false };
        if self.playlist(id).is_none() { self.playlists.push(p); }
        true
    }

    /// Deletes a playlist from the trash for good (its saved versions go
    /// with it). The next sync removes it on the account too.
    pub fn purge_playlist(&mut self, id: &str) -> bool {
        if self.playlist_trash.remove(id).is_none() { return false; }
        if self.playlist(id).is_none() {
            self.playlist_versions.retain(|_, v| v.playlist.id != id);
            self.playlist_membership.remove(id);
        }
        true
    }

    pub fn restore_playlist_version(&mut self, revision: &str) -> bool {
        let Some(p) = self.playlist_versions.get(revision).map(|v| v.playlist.clone()) else { return false };
        self.checkpoint_playlists();
        self.playlist_trash.remove(&p.id);
        if let Some(current) = self.playlist_mut(&p.id) { *current = p; } else { self.playlists.push(p); }
        true
    }

    /// Appends a song unless the playlist already has it. Returns `true` if added.
    pub fn add_to_playlist(&mut self, id: &str, track: Track) -> bool {
        let Some(p) = self.playlist_mut(id) else { return false };
        if p.tracks.len() >= playlist_track_limit() || p.tracks.iter().any(|t| same_entry(t, &track)) {
            return false;
        }
        let max_ts = p.track_added_at.values().copied().max().unwrap_or(0);
        let ts = paths::now_ms().max(max_ts.saturating_add(1));
        let tid = crate::sync::track_id(&track);
        if !p.is_collab_member() { p.track_added_by.remove(&tid); }
        p.track_added_at.insert(tid, ts);
        p.tracks.push(track);
        true
    }

    pub fn remove_from_playlist(&mut self, id: &str, index: usize) {
        if let Some(p) = self.playlist_mut(id) {
            if index < p.tracks.len() {
                let removed = p.tracks.remove(index);
                let tid = crate::sync::track_id(&removed);
                if !p.tracks.iter().any(|t| crate::sync::track_id(t) == tid) {
                    p.track_added_at.remove(&tid);
                    p.track_added_by.remove(&tid);
                }
            }
        }
    }

    /// Puts a removed song back at `index` (undo). Returns `true` if added.
    pub fn insert_into_playlist(&mut self, id: &str, index: usize, track: Track) -> bool {
        let Some(p) = self.playlist_mut(id) else { return false };
        if p.tracks.len() >= playlist_track_limit() || p.tracks.iter().any(|t| same_entry(t, &track)) {
            return false;
        }
        let at = index.min(p.tracks.len());
        let tid = crate::sync::track_id(&track);
        p.tracks.insert(at, track);
        let prev = if at > 0 { p.track_added_at.get(&crate::sync::track_id(&p.tracks[at - 1])).copied() } else { None };
        let next = p.tracks.get(at + 1).and_then(|t| p.track_added_at.get(&crate::sync::track_id(t)).copied());
        let ts = match (prev, next) {
            (Some(a), Some(b)) if b > a + 1 => a + (b - a) / 2,
            (Some(a), _) => paths::now_ms().max(a.saturating_add(1)),
            (None, Some(b)) => b.saturating_sub(1).max(1),
            (None, None) => paths::now_ms(),
        };
        p.track_added_at.insert(tid, ts);
        true
    }

    /// Puts an unliked song back into Liked Songs at `index` (undo).
    pub fn insert_liked(&mut self, index: usize, track: Track) {
        if self.liked.iter().any(|t| same_entry(t, &track)) {
            return;
        }
        let at = index.min(self.liked.len());
        let tid = crate::sync::track_id(&track);
        self.liked.insert(at, track);
        let above = if at > 0 { self.liked_at.get(&crate::sync::track_id(&self.liked[at - 1])).copied() } else { None };
        let below = self.liked.get(at + 1).and_then(|t| self.liked_at.get(&crate::sync::track_id(t)).copied());
        let ts = match (above, below) {
            (Some(a), Some(b)) if a > b + 1 => b + (a - b) / 2,
            (None, Some(b)) => paths::now_ms().max(b.saturating_add(1)),
            (Some(a), None) => a.saturating_sub(1).max(1),
            (Some(a), Some(_)) => a,
            (None, None) => paths::now_ms(),
        };
        self.liked_at.insert(tid, ts);
        if let Ok(mut g) = self.liked_cache.0.lock() {
            *g = None;
        }
    }

    /// Where `track` sits in "recently played" (artists counted too).
    pub fn recent_song_index(&self, track: &Track) -> Option<usize> {
        self.recent.iter().position(|i| matches!(i, RecentItem::Song { track: t, .. } if same_entry(t, track)))
    }

    /// Puts a removed song back into "recently played" at `index` (undo).
    pub fn insert_recent_song(&mut self, index: usize, track: Track) {
        if self.recent_song_index(&track).is_some() {
            return;
        }
        let at = index.min(self.recent.len());
        self.recent.insert(at, RecentItem::Song { track, from: None });
    }

    /// Fills missing album name or upgrades a YouTube-only cover URL across library entries.
    pub fn backfill_track_meta(&mut self, target: &Track, album: Option<&str>, cover_url: Option<&str>) -> bool {
        fn patch(t: &mut Track, target: &Track, album: Option<&str>, cover_url: Option<&str>) -> bool {
            if !same_entry(t, target) {
                return false;
            }
            let mut changed = false;
            if t.album.as_deref().is_none_or(|a| a.trim().is_empty()) {
                if let Some(a) = album.map(str::trim).filter(|a| !a.is_empty()) {
                    t.album = Some(a.to_string());
                    changed = true;
                }
            }
            if let Some(c) = cover_url.map(str::trim).filter(|c| !c.is_empty() && !crate::cover::is_youtube_cover(c)) {
                if t.cover_url.as_deref().is_none_or(|cur| cur.trim().is_empty() || crate::cover::is_youtube_cover(cur)) {
                    t.cover_url = Some(c.to_string());
                    changed = true;
                }
            }
            changed
        }
        let mut changed = false;
        for t in &mut self.liked {
            changed |= patch(t, target, album, cover_url);
        }
        for pl in &mut self.playlists {
            for t in &mut pl.tracks {
                changed |= patch(t, target, album, cover_url);
            }
        }
        for r in &mut self.recent {
            if let RecentItem::Song { track, .. } = r {
                changed |= patch(track, target, album, cover_url);
            }
        }
        changed
    }

    /// Fills a missing or zero `duration_ms` across library entries once the
    /// audio container or resolver reports the real length of `target`.
    pub fn backfill_duration(&mut self, target: &Track, duration_ms: u64) -> bool {
        if duration_ms < 1_000 {
            return false;
        }
        let patch = |t: &mut Track| -> bool {
            if !same_entry(t, target) || t.duration_ms.is_some_and(|d| d >= 1_000) {
                return false;
            }
            t.duration_ms = Some(duration_ms);
            true
        };
        let mut changed = false;
        let mut liked_changed = false;
        for t in &mut self.liked {
            if patch(t) {
                changed = true;
                liked_changed = true;
            }
        }
        for pl in &mut self.playlists {
            for t in &mut pl.tracks {
                changed |= patch(t);
            }
        }
        for r in &mut self.recent {
            if let RecentItem::Song { track, .. } = r {
                changed |= patch(track);
            }
        }
        for album in &mut self.saved_albums {
            if let ListKey::Album { tracks, .. } = album {
                for t in tracks {
                    changed |= patch(t);
                }
            }
        }
        for item in &mut self.search_items {
            if let SearchItem::Song { track } = item {
                changed |= patch(track);
            }
        }
        for act in self.song_activity.values_mut() {
            changed |= patch(&mut act.track);
        }
        if liked_changed {
            self.invalidate_liked_index();
        }
        changed
    }

    /// Ranked candidates for Home's top quick-pick cards (playlists, albums,
    /// artists, and songs scored by listening time and recent activity).
    pub fn home_top(&self, now: u64) -> serde_json::Value {
        use std::collections::HashMap;
        let all = self.stats.summary(crate::stats::Range::All, crate::stats::When::now());

        let mut song_ms: HashMap<String, (Track, u64, u32)> = HashMap::new();
        for ts in all.tracks.values() {
            let k = format!(
                "{}|{}",
                crate::dedupe::normalize_title(&ts.track.title),
                crate::dedupe::normalize_artist(&ts.track.artist)
            );
            song_ms
                .entry(k)
                .and_modify(|e| {
                    e.1 = e.1.saturating_add(ts.ms);
                    e.2 = e.2.saturating_add(ts.plays);
                })
                .or_insert_with(|| (ts.track.clone(), ts.ms, ts.plays));
        }
        let song_score = |t: &Track| -> (f64, u64) {
            let k = format!(
                "{}|{}",
                crate::dedupe::normalize_title(&t.title),
                crate::dedupe::normalize_artist(&t.artist)
            );
            let ms = song_ms.get(&k).map_or(0, |v| v.1);
            let act = self.song_activity.get(&k).map_or(0.0, |a| a.weight(now));
            let score = (ms as f64) + act * 60_000.0;
            (score, ms)
        };

        // 1. Playlists ranked by list activity + constituent track listening time/activity
        let mut playlists: Vec<serde_json::Value> = self
            .playlists
            .iter()
            .filter(|p| p.shared_by.is_none())
            .map(|p| {
                let lw = self.list_weight(&ListKey::Playlist { id: p.id.clone() }, now);
                let (mut sum_score, mut sum_ms) = (lw * 120_000.0, 0u64);
                for t in &p.tracks {
                    let (s, ms) = song_score(t);
                    sum_score += s;
                    sum_ms = sum_ms.saturating_add(ms);
                }
                serde_json::json!({
                    "kind": "list",
                    "list": { "kind": "playlist", "id": p.id },
                    "score": sum_score,
                    "ms": sum_ms,
                })
            })
            .collect();
        playlists.sort_by(|a, b| {
            b["score"].as_f64().unwrap_or(0.0).total_cmp(&a["score"].as_f64().unwrap_or(0.0))
        });

        // 2. Albums (saved + albums heard in stats / activity / library)
        let mut album_acc: HashMap<String, (String, String, Option<Track>, f64, u64)> = HashMap::new();
        for al in &self.saved_albums {
            if let ListKey::Album { title, artist, tracks, .. } = al {
                let key = format!("{}|{}", title.trim().to_lowercase(), artist.trim().to_lowercase());
                let w = self.list_weight(al, now) * 120_000.0 + 30_000.0;
                album_acc.insert(key, (title.clone(), artist.clone(), tracks.first().cloned(), w, 0));
            }
        }
        let mut add_album_track = |t: &Track, extra_score: f64, extra_ms: u64| {
            let Some(al) = t.album.as_deref().map(str::trim).filter(|a| !a.is_empty()) else { return };
            let ar = crate::dedupe::primary_artist(&t.artist);
            if ar.is_empty() { return; }
            let key = format!("{}|{}", al.to_lowercase(), ar.to_lowercase());
            let entry = album_acc.entry(key).or_insert_with(|| {
                let lw = self.use_weight(&format!("al:{}|{}", al.to_lowercase(), ar.to_lowercase()), now) * 120_000.0;
                (al.to_string(), ar, Some(t.clone()), lw, 0)
            });
            if entry.2.is_none() {
                entry.2 = Some(t.clone());
            }
            entry.3 += extra_score;
            entry.4 = entry.4.saturating_add(extra_ms);
        };
        for (t, ms, _) in song_ms.values() {
            add_album_track(t, *ms as f64, *ms);
        }
        for a in self.song_activity.values() {
            add_album_track(&a.track, a.weight(now) * 60_000.0, 0);
        }
        let mut albums: Vec<serde_json::Value> = album_acc
            .into_values()
            .filter(|(_, _, _, s, ms)| *ms > 0 || *s > 0.0)
            .map(|(title, artist, cover, score, ms)| {
                serde_json::json!({
                    "kind": "list",
                    "list": { "kind": "album", "title": title, "artist": artist, "tracks": [], "cover": cover },
                    "score": score,
                    "ms": ms,
                })
            })
            .collect();
        albums.sort_by(|a, b| {
            b["score"].as_f64().unwrap_or(0.0).total_cmp(&a["score"].as_f64().unwrap_or(0.0))
        });

        // 3. Songs ranked by listening ms + decayed activity
        let mut songs_map: HashMap<String, (Track, f64, u64)> = HashMap::new();
        for (k, (t, ms, plays)) in &song_ms {
            let act = self.song_activity.get(k).map_or(0.0, |a| a.weight(now));
            let score = (*ms as f64) + (*plays as f64) * 30_000.0 + act * 60_000.0;
            songs_map.insert(k.clone(), (t.clone(), score, *ms));
        }
        for (k, a) in &self.song_activity {
            let act = a.weight(now);
            songs_map.entry(k.clone()).or_insert_with(|| (a.track.clone(), act * 60_000.0, 0));
        }
        let mut songs: Vec<(Track, f64, u64)> = songs_map.into_values().filter(|(_, s, _)| *s > 0.0).collect();
        songs.sort_by(|a, b| b.1.total_cmp(&a.1));
        let songs_json: Vec<serde_json::Value> = songs
            .into_iter()
            .take(8)
            .map(|(track, score, ms)| serde_json::json!({ "kind": "song", "track": track, "score": score, "ms": ms }))
            .collect();

        // 4. Artists ranked by listening ms + plays + page/sidebar activity
        // A cover lookup can scan the listening history and liked songs.
        // Rank first, then resolve covers only for the eight visible artists.
        struct RankedArtist<'a> {
            name: &'a str,
            use_track_name: bool,
            score: f64,
            ms: u64,
        }
        let mut artist_scores = HashMap::new();
        let find_artist_track = |norm_name: &str| -> Option<Track> {
            self.recent_artists
                .iter()
                .chain(self.followed.iter())
                .find(|a| a.name.trim().eq_ignore_ascii_case(norm_name))
                .and_then(|a| a.track.clone())
                .or_else(|| {
                    song_ms
                        .values()
                        .find(|(t, _, _)| crate::dedupe::primary_artist(&t.artist).eq_ignore_ascii_case(norm_name))
                        .map(|(t, _, _)| t.clone())
                })
                .or_else(|| {
                    self.liked
                        .iter()
                        .find(|t| crate::dedupe::primary_artist(&t.artist).eq_ignore_ascii_case(norm_name))
                        .cloned()
                })
        };
        for (norm, (display, st)) in &all.artists {
            let norm_l = norm.trim().to_lowercase();
            if norm_l.is_empty() { continue; }
            let plays = self.artist_plays.get(&norm_l).copied().unwrap_or(0).max(st.plays);
            let uw = self.use_weight(&Self::artist_id(&norm_l), now);
            let score = (st.ms as f64) + (plays as f64) * 30_000.0 + uw * 60_000.0;
            artist_scores.insert(norm_l, RankedArtist { name: display, use_track_name: false, score, ms: st.ms });
        }
        for (norm, plays) in &self.artist_plays {
            let norm_l = norm.trim().to_lowercase();
            if norm_l.is_empty() { continue; }
            artist_scores.entry(norm_l).or_insert_with_key(|key| {
                let uw = self.use_weight(&Self::artist_id(key), now);
                RankedArtist { name: norm, use_track_name: true, score: (*plays as f64) * 30_000.0 + uw * 60_000.0, ms: 0 }
            });
        }
        let mut artists: Vec<_> = artist_scores.into_iter().filter(|(_, a)| a.score > 0.0).collect();
        artists.sort_by(|(_, a), (_, b)| b.score.total_cmp(&a.score));
        let artists_json: Vec<serde_json::Value> = artists
            .into_iter()
            .take(8)
            .map(|(key, RankedArtist { name, use_track_name, score, ms })| {
                let track = find_artist_track(&key);
                let name = match &track {
                    Some(t) if use_track_name => crate::dedupe::primary_artist(&t.artist),
                    _ => name.to_owned(),
                };
                serde_json::json!({ "kind": "artist", "name": name, "track": track, "score": score, "ms": ms })
            })
            .collect();

        serde_json::json!({
            "playlists": playlists.into_iter().take(6).collect::<Vec<_>>(),
            "albums": albums.into_iter().take(6).collect::<Vec<_>>(),
            "artists": artists_json,
            "songs": songs_json,
        })
    }

    pub fn move_in_playlist(&mut self, id: &str, from: usize, to: usize) {
        if let Some(p) = self.playlist_mut(id) {
            if from < p.tracks.len() && to < p.tracks.len() {
                let t = p.tracks.remove(from);
                p.tracks.insert(to, t);
            }
        }
    }

    /// Saves imported tracks as a playlist. If a playlist with the same
    /// `origin` already exists, only songs that are not in it yet are added
    /// (re-import). Returns the playlist and how many songs were added.
    pub fn save_import(&mut self, name: &str, origin: Option<&str>, tracks: Vec<Track>) -> (&mut Playlist, usize) {
        let existing = origin.and_then(|o| self.playlists.iter().position(|p| p.origin.as_deref() == Some(o)));
        let idx = match existing {
            Some(i) => i,
            None => {
                let p = self.create_playlist(name);
                p.origin = origin.map(str::to_string);
                self.playlists.len() - 1
            }
        };
        let added = append_unique_tracks(&mut self.playlists[idx], tracks);
        (&mut self.playlists[idx], added)
    }

    /// Appends imported tracks to an existing playlist without duplicates,
    /// respecting the playlist track limit. Returns `None` if `id` is missing.
    pub fn add_imported_to_playlist(&mut self, id: &str, tracks: Vec<Track>) -> Option<(&mut Playlist, usize)> {
        let idx = self.playlists.iter().position(|p| p.id == id)?;
        let added = append_unique_tracks(&mut self.playlists[idx], tracks);
        Some((&mut self.playlists[idx], added))
    }

    /// Saves imported albums after the ones already saved (same title +
    /// artist is skipped). Returns how many were added.
    pub fn save_albums(&mut self, albums: impl IntoIterator<Item = (String, String, Vec<Track>)>) -> usize {
        let mut added = 0;
        for (title, artist, tracks) in albums {
            let key = ListKey::Album { title, artist, tracks, playlist_source: None };
            if !tracks_empty(&key) && !self.is_saved(&key) {
                self.saved_albums.push(key);
                added += 1;
            }
        }
        added
    }

    /// Follows imported artists after the ones already followed (no
    /// duplicates). Returns how many were added.
    pub fn follow_all(&mut self, names: impl IntoIterator<Item = String>) -> usize {
        let mut added = 0;
        for name in names {
            let name = name.trim();
            if !name.is_empty() && !self.is_following(name) {
                self.followed.push(FollowedArtist { name: name.to_string(), track: None });
                added += 1;
            }
        }
        added
    }

    /// Adds imported tracks to Liked Songs (no duplicates), assigning descending
    /// `liked_at` timestamps in input (link) order so synced devices keep the
    /// exact same order. Returns how many were added.
    pub fn like_all(&mut self, tracks: Vec<Track>) -> usize {
        let mut seen = TrackIndex::from_tracks(&self.liked);
        let mut to_add = Vec::new();
        for t in tracks {
            if !seen.contains(&t) {
                seen.insert(&t);
                to_add.push(t);
            }
        }
        let added = to_add.len();
        if added > 0 {
            let n = added as u64;
            let now = paths::now_ms();
            let min_existing = self
                .liked
                .iter()
                .filter_map(|t| self.liked_at.get(&crate::sync::track_id(t)).copied())
                .filter(|&ts| ts > 0)
                .min();
            let top = match min_existing {
                Some(min_ts) if min_ts > n => min_ts - 1,
                _ => now.max(n),
            };
            for (i, t) in to_add.into_iter().enumerate() {
                let ts = top.saturating_sub(i as u64).max(1);
                self.liked_at.insert(crate::sync::track_id(&t), ts);
                self.liked.push(t);
            }
            if let Ok(mut g) = self.liked_cache.0.lock() {
                *g = None;
            }
        }
        added
    }

    /// Lyrics offset in ms for a track (default 0), stepped by ±100 in the UI.
    pub fn lyrics_offset(&self, track: &Track) -> i64 {
        self.lyrics_offsets.get(&track_key(track)).copied().unwrap_or(0)
    }

    pub fn set_lyrics_offset(&mut self, track: &Track, offset_ms: i64) {
        let key = track_key(track);
        if offset_ms == 0 {
            self.lyrics_offsets.remove(&key);
        } else {
            self.lyrics_offsets.insert(key, offset_ms);
        }
    }
}

fn append_unique_tracks(p: &mut Playlist, tracks: Vec<Track>) -> usize {
    let mut seen = TrackIndex::from_tracks(&p.tracks);
    let mut to_add = Vec::new();
    let limit = playlist_track_limit();
    for t in tracks {
        if p.tracks.len() + to_add.len() >= limit {
            break;
        }
        if !seen.contains(&t) {
            seen.insert(&t);
            to_add.push(t);
        }
    }
    let added = to_add.len();
    if added > 0 {
        let max_ts = p.track_added_at.values().copied().max().unwrap_or(0);
        let base = paths::now_ms().max(max_ts.saturating_add(1));
        for (i, t) in to_add.into_iter().enumerate() {
            if !p.is_collab_member() { p.track_added_by.remove(&crate::sync::track_id(&t)); }
            p.track_added_at.insert(crate::sync::track_id(&t), base.saturating_add(i as u64));
            p.tracks.push(t);
        }
    }
    added
}

/// Same library entry: same provider id, or the same song by title/artist/duration.
pub(crate) fn same_entry(a: &Track, b: &Track) -> bool {
    (a.source == b.source && a.id == b.id)
        || a.external_ids.get(&b.source).map(|id| id == &b.id).unwrap_or(false)
        || b.external_ids.get(&a.source).map(|id| id == &a.id).unwrap_or(false)
        || same_song(a, b)
}

#[cfg(test)]
mod folder_tests {
    use super::*;

    #[test]
    fn folders_crud_and_roundtrip() {
        let mut lib = Library::default();
        let a = lib.create_playlist("A").id.clone();
        let b = lib.create_playlist("B").id.clone();
        let f = lib.create_folder("  Rock  ", &[a.clone()]);
        assert_eq!(lib.folder(&f).unwrap().name, "Rock");
        assert_eq!(lib.folder_of(&a).unwrap().id, f);
        let g = lib.create_folder("Chill", &[]);
        lib.set_playlist_folder(&a, Some(&g));
        lib.set_playlist_folder(&b, Some(&g));
        assert!(lib.folder(&f).unwrap().playlists.is_empty());
        assert_eq!(lib.folder(&g).unwrap().playlists, vec![a.clone(), b.clone()]);
        lib.set_playlist_folder(&a, Some("nope"));
        assert_eq!(lib.folder_of(&a).unwrap().id, g);
        lib.set_playlist_folder(&a, None);
        assert!(lib.folder_of(&a).is_none());
        lib.rename_folder(&g, "Calm");
        assert_eq!(lib.folder(&g).unwrap().name, "Calm");
        let back: Library = serde_json::from_str(&serde_json::to_string(&lib).unwrap()).unwrap();
        assert_eq!(back.folders, lib.folders);
        let old: Library = serde_json::from_str(r#"{"liked":[],"playlists":[]}"#).unwrap();
        assert!(old.folders.is_empty());
        lib.delete_folder(&g);
        assert!(lib.folder_of(&b).is_none());
        assert_eq!(lib.playlists.len(), 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe::test_track;
    use glyph_protocol::ProviderId;

    fn tr(id: &str, title: &str) -> Track {
        test_track(ProviderId::Audius, id, title, "Band", Some(180_000))
    }

    #[test]
    fn activity_favors_repeated_current_listens_and_preserves_recent_order() {
        let mut lib = Library::default();
        let now = 30 * 86400;
        let favorite = tr("favorite","Favorite");
        let latest = tr("latest","Latest");
        lib.push_recent(favorite.clone()); lib.push_recent(latest.clone());
        for _ in 0..5 { lib.record_listen(&favorite,now-86400); }
        lib.record_listen(&latest,now);
        assert_eq!(lib.active_tracks(2,now),vec![favorite.clone(),latest.clone()]);
        assert_eq!(lib.recent_tracks().cloned().collect::<Vec<_>>(),vec![latest.clone(),favorite.clone()]);
        let hot = tr("hot","New favorite");
        for _ in 0..3 { lib.record_listen(&hot,now+28*86400); }
        assert_eq!(lib.active_tracks(1,now+28*86400),vec![hot]);
        let mut alternate = favorite.clone(); alternate.source=ProviderId::Deezer; alternate.id="alternate".into();
        let count=lib.song_activity.len(); lib.record_listen(&alternate,now+28*86400);
        assert_eq!(lib.song_activity.len(),count,"same song on another provider is one activity entry");
        let encoded=serde_json::to_vec(&lib).unwrap();
        let decoded: Library = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded.active_tracks(5,now+28*86400),lib.active_tracks(5,now+28*86400));
        for (key,value) in &lib.song_activity { assert!((decoded.song_activity[key].score-value.score).abs()<1e-12); }
    }

    #[test]
    fn undo_puts_removed_songs_back_in_place() {
        let mut lib = Library::default();
        let (a, b, c) = (tr("a", "A"), tr("b", "B"), tr("c", "C"));
        let id = lib.create_playlist("Mix").id.clone();
        for t in [&a, &b, &c] {
            lib.add_to_playlist(&id, t.clone());
        }
        lib.remove_from_playlist(&id, 1);
        assert!(lib.insert_into_playlist(&id, 1, b.clone()));
        assert!(!lib.insert_into_playlist(&id, 0, b.clone()), "never twice");
        assert_eq!(lib.playlist(&id).unwrap().tracks, vec![a.clone(), b.clone(), c.clone()]);

        lib.liked = vec![a.clone(), b.clone(), c.clone()];
        lib.toggle_like(&b);
        lib.insert_liked(1, b.clone());
        lib.insert_liked(0, b.clone());
        assert_eq!(lib.liked, vec![a.clone(), b.clone(), c.clone()]);

        for t in [&c, &b, &a] {
            lib.push_recent(t.clone());
        }
        let at = lib.recent_song_index(&b).unwrap();
        lib.remove_recent_song(&b);
        lib.insert_recent_song(at, b.clone());
        assert_eq!(lib.recent_tracks().cloned().collect::<Vec<_>>(), vec![a, b, c]);
    }

    #[test]
    fn backfill_metadata_duration_and_home_top() {
        let mut lib = Library::default();
        let mut missing = tr("s1", "Самолет");
        missing.duration_ms = None;
        missing.album = None;
        missing.cover_url = Some("https://i.ytimg.com/vi/abc/hqdefault.jpg".into());
        let known = tr("s2", "Known");
        lib.liked = vec![missing.clone(), known.clone()];
        let pid = lib.create_playlist("Mix").id.clone();
        lib.add_to_playlist(&pid, missing.clone());
        lib.push_recent_from(missing.clone(), Some(ListKey::Liked));
        assert!(matches!(lib.recent.first(), Some(RecentItem::Song { from: Some(ListKey::Liked), .. })));

        assert!(lib.backfill_duration(&missing, 165_000));
        assert_eq!(lib.liked[0].duration_ms, Some(165_000));
        assert_eq!(lib.playlist(&pid).unwrap().tracks[0].duration_ms, Some(165_000));
        assert_eq!(lib.recent_tracks().next().unwrap().duration_ms, Some(165_000));
        assert!(!lib.backfill_duration(&missing, 170_000));
        assert!(!lib.backfill_duration(&known, 999_000));
        assert_eq!(lib.liked[1].duration_ms, Some(180_000));

        assert!(lib.backfill_track_meta(&missing, Some("Album X"), Some("https://e-cdns-images.dzcdn.net/cover.jpg")));
        assert_eq!(lib.liked[0].album.as_deref(), Some("Album X"));
        assert_eq!(lib.liked[0].cover_url.as_deref(), Some("https://e-cdns-images.dzcdn.net/cover.jpg"));

        let now = crate::paths::now_unix();
        let when = crate::stats::When::now();
        let enriched = lib.liked[0].clone();
        lib.stats.add_time(&enriched, 180_000, when.clone());
        lib.stats.add_play(&enriched, when);
        lib.record_listen(&enriched, now);
        let top = lib.home_top(now);
        assert_eq!(top["artists"].as_array().unwrap().len(), 1);
        assert_eq!(top["songs"].as_array().unwrap().len(), 1);
        assert_eq!(top["albums"].as_array().unwrap()[0]["list"]["title"], "Album X");
    }

    #[test]
    fn playlist_trash_and_version_pruning() {
        let mut lib = Library::default();
        let id = lib.create_playlist("Old").id.clone();
        lib.delete_playlist(&id);
        lib.playlist_trashed_at.insert(id.clone(), 1_000);
        lib.purge_old_trash(1_000 + 7 * 86_400 - 1);
        assert!(lib.playlist_trash.contains_key(&id));
        lib.purge_old_trash(1_000 + 7 * 86_400);
        assert!(lib.playlist_trash.is_empty() && lib.playlist_trashed_at.is_empty());

        let pid = lib.create_playlist("Big").id.clone();
        for i in 0..160 {
            lib.add_to_playlist(&pid, tr(&format!("t{i}"), &format!("Song {i}")));
        }
        let p = lib.playlist(&pid).unwrap().clone();
        for i in 0..12u64 {
            let mut rev_p = p.clone();
            rev_p.name = format!("Big v{i}");
            lib.playlist_versions.insert(format!("rev-{i}"), PlaylistRevision { saved_at: 1_000 + i, playlist: rev_p });
        }
        let mut orphan_p = p;
        orphan_p.id = "gone".into();
        orphan_p.name = "Gone".into();
        orphan_p.tracks.clear();
        lib.playlist_versions.insert("orphan".into(), PlaylistRevision { saved_at: 9_999, playlist: orphan_p });
        lib.prune_playlist_versions();
        assert!(!lib.playlist_versions.contains_key("orphan"));
        let kept: Vec<&PlaylistRevision> = lib.playlist_versions.values().collect();
        assert_eq!(kept.len(), 4);
        assert!(kept.iter().all(|r| r.saved_at >= 1_008));
    }

    #[test]
    fn saved_lists_albums_and_imported_artists() {
        let mix_a = ListKey::Mix { id: "daily-1".into(), title: "Daily Mix 1".into(), hue: 200, label: "rock".into() };
        let mix_b = ListKey::Mix { id: "daily-1".into(), title: "Daily Mix 1".into(), hue: 10, label: String::new() };
        assert!(mix_a.same(&mix_b));
        assert_eq!(Library::list_id(&mix_a), "mix:daily-1");
        assert_eq!(serde_json::to_value(&mix_a).unwrap()["kind"], "mix");
        assert_eq!(
            serde_json::from_value::<ListKey>(serde_json::json!({ "kind": "mix", "id": "x", "title": "X" })).unwrap(),
            ListKey::Mix { id: "x".into(), title: "X".into(), hue: 0, label: String::new() }
        );

        let mut lib = Library::default();
        assert!(lib.toggle_follow("Daft Punk", None));
        assert!(lib.is_following("daft punk"));
        assert!(!lib.toggle_follow("DAFT PUNK", None));
        assert!(lib.followed.is_empty());

        lib.toggle_follow("Daft Punk", None);
        let n = lib.follow_all(vec!["daft punk".into(), "Air".into(), " ".into(), "Justice".into(), "Air".into()]);
        assert_eq!(n, 2);
        let names: Vec<&str> = lib.followed.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Daft Punk", "Air", "Justice"]);
        let n = lib.save_albums(vec![
            ("RAM".to_string(), "Daft Punk".to_string(), vec![tr("1", "a")]),
            ("ram".to_string(), "daft punk".to_string(), vec![tr("2", "b")]),
            ("Empty".to_string(), "X".to_string(), vec![]),
        ]);
        assert_eq!((n, lib.saved_albums.len()), (1, 1));

        let a = ListKey::Album { playlist_source: None, title: "Discovery".into(), artist: "Daft Punk".into(), tracks: vec![tr("1", "One")] };
        let same = ListKey::Album { playlist_source: None, title: "discovery".into(), artist: "daft punk".into(), tracks: vec![] };
        assert!(lib.toggle_saved(a) && lib.is_saved(&same) && !lib.toggle_saved(same));
        assert_eq!(lib.saved_albums.len(), 1);
        for i in 0..(RECENT_LISTS_LIMIT + 2) {
            lib.push_recent_list(ListKey::Playlist { id: i.to_string() });
        }
        lib.push_recent_list(ListKey::Playlist { id: "5".into() });
        assert_eq!(lib.recent_lists.len(), RECENT_LISTS_LIMIT);
        assert_eq!(lib.recent_lists[0], ListKey::Playlist { id: "5".into() });
        lib.playlists.push(Playlist { created_at: None, local_only: false, id: "5".into(), name: "x".into(), tracks: vec![], origin: None, cover: None, auto_download: false, shared_by: None, track_added_at: BTreeMap::new(), description: String::new(), track_added_by: BTreeMap::new(), collab: None });
        lib.delete_playlist("5");
        assert!(!lib.recent_lists.contains(&ListKey::Playlist { id: "5".into() }));
    }

    fn song_title(i: &SearchItem) -> &str {
        match i {
            SearchItem::Song { track } => &track.title,
            SearchItem::Artist { name, .. } => name,
            SearchItem::Query { text } => text,
        }
    }

    #[test]
    fn search_history_migration_and_hidden_artists() {
        let mut lib = Library::default();
        for i in 0..25 {
            lib.push_search(tr(&i.to_string(), &format!("Song {i}")));
        }
        assert_eq!(lib.search_items.len(), SEARCH_HISTORY_LIMIT);
        assert_eq!(song_title(&lib.search_items[0]), "Song 24");
        lib.push_search(tr("20", "Song 20"));
        assert_eq!(song_title(&lib.search_items[0]), "Song 20");
        assert_eq!(lib.search_items.iter().filter(|t| song_title(t) == "Song 20").count(), 1);
        lib.remove_search(0);
        assert_eq!(song_title(&lib.search_items[0]), "Song 24");
        lib.remove_search(999);
        lib.push_search_artist("Daft Punk", None);
        lib.push_search_artist("daft punk", None);
        assert_eq!(lib.search_items.iter().filter(|i| matches!(i, SearchItem::Artist { .. })).count(), 1);
        lib.push_search_query("  daft punk ");
        lib.push_search_query("Daft Punk");
        lib.push_search_query("   ");
        assert_eq!(lib.search_items.iter().filter(|i| matches!(i, SearchItem::Query { .. })).count(), 1);
        assert_eq!(song_title(&lib.search_items[0]), "Daft Punk");

        assert!(lib.toggle_hidden("Spam Band"));
        assert!(lib.is_hidden("spam band "));
        assert!(!lib.toggle_hidden("SPAM BAND"));
        assert!(lib.hidden_artists.is_empty());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let mut old = Library::default();
        old.search_history = vec![tr("1", "Old")];
        old.save_to(&path).unwrap();
        let back = Library::load_from(&path).unwrap();
        assert!(back.search_history.is_empty());
        assert_eq!(song_title(&back.search_items[0]), "Old");
    }

    #[test]
    fn likes_and_recent_tracks_migration_and_cap() {
        let mut lib = Library::default();
        let t = tr("1", "Song");
        assert!(!lib.is_liked(&t));
        lib.toggle_like(&t);
        assert!(lib.is_liked(&t));
        let other = test_track(ProviderId::Deezer, "d9", "Song (Remastered)", "Band", Some(181_000));
        assert!(lib.is_liked(&other));
        lib.toggle_like(&t);
        assert!(!lib.is_liked(&t));

        let over = RECENT_LIMIT + 10;
        for i in 0..over {
            lib.push_recent(tr(&i.to_string(), &format!("Song {i}")));
        }
        assert_eq!(lib.recent.len(), RECENT_LIMIT);
        assert_eq!(lib.recent[0].track().unwrap().id, (over - 1).to_string());
        lib.push_recent(tr("30", "Song 30"));
        assert_eq!(lib.recent.len(), RECENT_LIMIT);
        assert_eq!(lib.recent[0].track().unwrap().id, "30");
        assert_eq!(lib.recent_tracks().filter(|t| t.id == "30").count(), 1);

        let mut lib2 = Library::default();
        let first = tr("1", "One");
        lib2.push_recent(first.clone());
        lib2.push_recent_artist("Daft Punk", Some(first.clone()));
        assert!(matches!(lib2.recent[0], RecentItem::Artist { .. }));
        assert_eq!((lib2.recent.len(), lib2.recent_tracks().count()), (2, 1));
        lib2.push_recent(tr("2", "Two"));
        lib2.push_recent_artist("daft punk", Some(first.clone()));
        assert_eq!(lib2.recent.len(), 3);
        assert_eq!(lib2.recent[0].artist_name(), Some("daft punk"));
        lib2.remove_recent_song(&first);
        assert_eq!(lib2.recent_tracks().count(), 1);

        let legacy = serde_json::json!({ "liked": [], "recent": [first], "playlists": [] });
        let decoded: Library = serde_json::from_value(legacy).unwrap();
        assert_eq!(decoded.recent_tracks().cloned().collect::<Vec<_>>(), vec![tr("1", "One")]);
        let decoded2: Library = serde_json::from_value(serde_json::to_value(&lib2).unwrap()).unwrap();
        assert_eq!(decoded2.recent, lib2.recent);
    }

    #[test]
    fn playlists_crud_limit_and_reimport() {
        let mut lib = Library::default();
        let id = lib.create_playlist("  Mix ").id.clone();
        assert_eq!(lib.playlist(&id).unwrap().name, "Mix");
        lib.rename_playlist(&id, "Better");
        assert!(lib.add_to_playlist(&id, tr("1", "A")));
        assert!(!lib.add_to_playlist(&id, tr("1", "A")));
        assert!(lib.add_to_playlist(&id, tr("2", "B")));
        lib.move_in_playlist(&id, 1, 0);
        assert_eq!(lib.playlist(&id).unwrap().tracks[0].id, "2");
        lib.remove_from_playlist(&id, 0);
        assert_eq!(lib.playlist(&id).unwrap().tracks.len(), 1);
        lib.delete_playlist(&id);
        assert!(lib.playlists.is_empty());

        let (p, added) = lib.save_import("Imp", Some("https://x/pl"), vec![tr("1", "A"), tr("2", "B")]);
        assert_eq!((p.tracks.len(), added), (2, 2));
        let (p, added) = lib.save_import("Imp", Some("https://x/pl"), vec![tr("2", "B"), tr("3", "C")]);
        assert_eq!((p.tracks.len(), added), (3, 1));
        let pid = p.id.clone();
        assert_eq!(lib.playlists.len(), 1);
        let (p, added) = lib.add_imported_to_playlist(&pid, vec![tr("3", "C"), tr("4", "D")]).unwrap();
        assert_eq!((p.tracks.len(), added), (4, 1));

        let (full, _) = lib.save_import("Full", Some("origin"), vec![]);
        full.tracks = (0..MAX_PLAYLIST_TRACKS).map(|i| tr(&i.to_string(), &format!("Song {i}"))).collect();
        let full_id = full.id.clone();
        assert!(!lib.add_to_playlist(&full_id, tr("extra", "Extra")));
        let (full, added) = lib.save_import("Full", Some("origin"), vec![tr("extra", "Extra")]);
        assert_eq!((added, full.tracks.len()), (0, MAX_PLAYLIST_TRACKS));
    }

    #[test]
    fn library_persistence_offsets_and_profile_paths() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        assert_eq!(Library::load_from(&path).unwrap(), Library::default());

        let mut lib = Library::default();
        let t = tr("1", "Song");
        lib.set_lyrics_offset(&t, -300);
        assert_eq!(lib.lyrics_offset(&t), -300);
        lib.toggle_like(&t);
        lib.save_to(&path).unwrap();
        let mut back = Library::load_from(&path).unwrap();
        assert_eq!(back, lib);
        back.set_lyrics_offset(&t, 0);
        assert_eq!(back.lyrics_offset(&t), 0);

        std::fs::write(&path, b"{ nope").unwrap();
        assert!(Library::load_from(&path).is_err());
        assert!(path.with_extension("json.bak").exists());

        let guest_path = dir.path().join("guest/library.json");
        let account_path = dir.path().join("account/library.json");
        let mut guest = Library::load_from(&guest_path).unwrap();
        guest.toggle_like(&tr("guest", "Guest song"));
        let pending_guest = guest.clone();
        let mut account = Library::load_from(&account_path).unwrap();
        account.toggle_like(&tr("account", "Account song"));
        account.save_to(&account.storage_path.0.clone().unwrap()).unwrap();
        pending_guest.save_to(&pending_guest.storage_path.0.clone().unwrap()).unwrap();
        assert_eq!(Library::load_from(&guest_path).unwrap().liked[0].id, "guest");
        assert_eq!(Library::load_from(&account_path).unwrap().liked[0].id, "account");
        assert_ne!(guest.storage_path.0, account.storage_path.0);
    }

    #[test]
    fn activity_sidecar_overlays_and_cleans_up_on_full_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let mut lib = Library::default();
        let liked = tr("1", "Liked");
        let played = tr("2", "Played");
        lib.toggle_like(&liked);
        lib.save_to(&path).unwrap();

        lib.push_recent(played.clone());
        lib.record_play(&played);
        lib.record_listen(&played, 1000);
        // A song skipped early in a mix Glyph made is only in the activity file too.
        let place = crate::taste::MisfitPlace { place: "mix:weekly".into(), genres: vec![] };
        lib.taste.record_misfit_skip(&played, 4_000, Some(200_000), &place, 1000);
        assert_eq!(lib.taste.misfits.len(), 1);
        lib.save_activity_to(&path).unwrap();
        assert!(Library::activity_path_for(&path).exists());

        let loaded = Library::load_from(&path).unwrap();
        assert!(loaded.is_liked(&liked));
        assert_eq!(loaded.recent_tracks().cloned().collect::<Vec<_>>(), vec![played]);
        assert_eq!(loaded.artist_plays.get("band"), Some(&1));
        assert_eq!(loaded.taste.misfits, lib.taste.misfits);

        loaded.save_to(&path).unwrap();
        assert!(!Library::activity_path_for(&path).exists());
        assert_eq!(Library::load_from(&path).unwrap().taste.misfits, lib.taste.misfits);
    }
}

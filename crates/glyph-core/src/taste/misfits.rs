//! "This song does not fit here": songs the user removed from, or skipped in
//! the first seconds of, a mix, playlist or radio queue Glyph made. They are
//! sent with every server request, so the server takes them out of that place
//! for this user and, once two people agree, for everyone.

use super::signals::TasteData;
use crate::dedupe::{normalize_artist, normalize_title, primary_artist};
use glyph_protocol::taste::{MisfitKind, MisfitSignal, MAX_MISFITS};
use glyph_protocol::Track;
use serde::{Deserialize, Serialize};

/// Playlist `origin` prefix of a playlist Glyph made (a saved mix, a song
/// radio); the rest is its place (`genre:rock`, `radio:<artist>`).
pub const MADE_PLAYLIST_ORIGIN: &str = "glyph-mix:";
/// Signals older than this are dropped.
const MAX_AGE_S: u64 = 60 * 86_400;
/// A skip this early in a song is a "does not fit" (not a mood) signal.
const EARLY_SKIP_MS: u64 = 20_000;
/// Shorter plays are a mis-tap or a quick flick through, not a judgement.
const MIN_LISTEN_MS: u64 = 1_500;

/// One stored signal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StoredMisfit {
    pub title: String,
    pub artist: String,
    pub place: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default)]
    pub kind: MisfitKind,
    pub at_s: u64,
}

/// A place Glyph filled with songs, and its genres.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MisfitPlace {
    pub place: String,
    pub genres: Vec<String>,
}

impl MisfitPlace {
    /// The place of a mix (`id` and the label shown on its cover).
    pub fn of_mix(id: &str, label: &str) -> Option<Self> {
        let label = label.trim();
        let place = if id.starts_with("daily-genre") {
            if label.is_empty() {
                return None;
            }
            return Some(Self { place: format!("genre:{label}"), genres: vec![label.to_string()] });
        } else if let Some(key) = id.strip_prefix("search-") {
            format!("theme:{key}")
        } else if id == "daily-discovery" {
            "mix:discovery".into()
        } else if id.starts_with("daily-time") {
            "mix:time".into()
        } else if id.starts_with("daily-intent") {
            "mix:intent".into()
        } else if id.contains("weekly") {
            "mix:weekly".into()
        } else {
            return None;
        };
        Some(Self { place, genres: Vec::new() })
    }

    /// The radio of `artist` (with the artist's known genres).
    pub fn of_radio(data: &TasteData, artist: &str) -> Option<Self> {
        let a = primary_artist(artist);
        if a.trim().is_empty() {
            return None;
        }
        let genres = data
            .artist_tags
            .get(&normalize_artist(&a))
            .map(|t| t.genres.iter().take(2).cloned().collect())
            .unwrap_or_default();
        Some(Self { place: format!("radio:{a}"), genres })
    }

    /// The playlist `origin` that marks a playlist made from this place.
    pub fn origin(&self) -> String {
        let mut o = format!("{MADE_PLAYLIST_ORIGIN}{}", self.place);
        if !self.genres.is_empty() {
            o.push('#');
            o.push_str(&self.genres.join(","));
        }
        o
    }

    /// The place of a playlist Glyph made, from its `origin`.
    pub fn of_origin(origin: Option<&str>) -> Option<Self> {
        let rest = origin?.strip_prefix(MADE_PLAYLIST_ORIGIN)?;
        let (place, genres) = rest.split_once('#').unwrap_or((rest, ""));
        let genres = genres.split(',').map(str::trim).filter(|g| !g.is_empty()).map(String::from).collect();
        (!place.is_empty()).then(|| Self { place: place.to_string(), genres })
    }
}

fn stored_key(m: &StoredMisfit) -> String {
    format!("{}|{}", normalize_title(&m.title), normalize_artist(&m.artist))
}

impl TasteData {
    /// Remembers that `track` does not fit `place`.
    pub fn record_misfit(&mut self, track: &Track, place: &MisfitPlace, kind: MisfitKind, now_s: u64) {
        let key = format!("{}|{}", normalize_title(&track.title), normalize_artist(&primary_artist(&track.artist)));
        self.misfits.retain(|m| {
            now_s.saturating_sub(m.at_s) <= MAX_AGE_S
                && !(m.place == place.place && stored_key(m) == key)
        });
        self.misfits.insert(0, StoredMisfit {
            title: track.title.clone(),
            artist: primary_artist(&track.artist),
            place: place.place.clone(),
            genres: place.genres.clone(),
            kind,
            at_s: now_s,
        });
        self.misfits.truncate(MAX_MISFITS);
    }

    /// Undo a removal before the next recommendation request.
    pub fn undo_misfit_removal(&mut self, track: &Track, place: &MisfitPlace) {
        let key = format!("{}|{}", normalize_title(&track.title), normalize_artist(&primary_artist(&track.artist)));
        self.misfits.retain(|m| m.kind != MisfitKind::Removed || m.place != place.place || stored_key(m) != key);
    }

    /// Remembers an early skip in a place Glyph made (only for a skip in the
    /// first seconds, not a mis-tap).
    pub fn record_misfit_skip(&mut self, track: &Track, position_ms: u64, duration_ms: Option<u64>, place: &MisfitPlace, now_s: u64) {
        if (MIN_LISTEN_MS..EARLY_SKIP_MS).contains(&position_ms)
            && duration_ms.is_none_or(|d| d == 0 || position_ms < d / 2)
        {
            // A removal already said more; keep it.
            let key = format!("{}|{}", normalize_title(&track.title), normalize_artist(&primary_artist(&track.artist)));
            let removed = self.misfits.iter().any(|m| {
                m.place == place.place
                    && m.kind == MisfitKind::Removed
                    && stored_key(m) == key
            });
            if !removed {
                self.record_misfit(track, place, MisfitKind::SkippedEarly, now_s);
            }
        }
    }

    /// The signals to send with a server request.
    pub fn misfit_signals(&self, now_s: u64) -> Vec<MisfitSignal> {
        self.misfits
            .iter()
            .filter(|m| now_s.saturating_sub(m.at_s) <= MAX_AGE_S)
            .take(MAX_MISFITS)
            .map(|m| MisfitSignal {
                title: m.title.clone(),
                artist: m.artist.clone(),
                context: m.place.clone(),
                context_genres: m.genres.clone(),
                kind: m.kind,
                age_days: (now_s.saturating_sub(m.at_s) / 86_400).min(u64::from(u16::MAX)) as u16,
            })
            .collect()
    }
}

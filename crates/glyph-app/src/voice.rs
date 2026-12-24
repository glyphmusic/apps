//! Voice assistants on the phone (Google Assistant, Bixby, ...).
//!
//! "Play my favourite songs by X on Glyph", "play X", "search for X on
//! Glyph": Android hands what was said to `MainActivity` (a
//! `MEDIA_PLAY_FROM_SEARCH` or `SEARCH_ACTION` intent) or to the media
//! session (`onPlayFromSearch`). Java turns it into `glyph-voice:` + JSON
//! ([`Ask`]); this module finds out what to play or show.
//!
//! Pause, play on, next and back need nothing here: the assistant presses
//! the media session's buttons, as the lock screen does.

use crate::controller::Core;
use glyph_protocol::Track;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Marks a voice request (`MainActivity.takeLink`, `PlaybackService`).
pub const PREFIX: &str = "glyph-voice:";

/// What the assistant asked for. Every field is optional: the assistant
/// sends the words it heard (`query`) and, when it understood them, what
/// they are (`focus`: artist, album, title, playlist, genre).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Ask {
    /// "play" or "search".
    #[serde(rename = "do")]
    pub action: String,
    pub query: String,
    pub focus: String,
    pub artist: String,
    pub album: String,
    pub title: String,
    pub playlist: String,
    pub genre: String,
}

/// Reads a `glyph-voice:` payload.
pub fn parse(raw: &str) -> Option<Ask> {
    let json = raw.strip_prefix(PREFIX)?;
    let mut ask: Ask = serde_json::from_str(json).ok()?;
    for f in [&mut ask.query, &mut ask.artist, &mut ask.album, &mut ask.title, &mut ask.playlist, &mut ask.genre] {
        *f = f.chars().filter(|c| !c.is_control()).take(300).collect::<String>().trim().to_string();
    }
    if ask.action != "search" {
        ask.action = "play".into();
    }
    Some(ask)
}

/// What a request comes down to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// "Play music on Glyph": go on where it stopped, else the liked songs.
    Resume,
    /// Liked songs, only those by `artist` when one is named.
    Liked { artist: Option<String> },
    /// A playlist of the library by name ("recent" for recently played).
    Playlist(String),
    /// Songs by an artist.
    Artist(String),
    /// An album (artist when known).
    Album { album: String, artist: Option<String> },
    /// The best hit for these words (a song name, maybe with its artist).
    Song(String),
    /// Search page with these words.
    Search(String),
    /// The artist's page ("which songs does X have").
    ArtistPage(String),
    /// Songs like these words (a radio from the best hit).
    Radio(String),
}

/// Words that mean "my liked songs", in Glyph's languages (lowercase).
const LIKED_WORDS: &[&str] = &[
    "lieblings", "liebling", "favorit", "favourit", "favorite", "favoris", "favori", "preferit", "preferid",
    "ulubion", "любим", "улюблен", "gunsteling", "liked", "gelikt", "geliked", "gelikte", "gefällt mir",
    "meine songs", "meine lieder", "meine musik", "my songs", "my music", "mes chansons", "mis canciones",
];

/// "of / by" between what and who: "Lieblingssongs von X", "songs by X".
const BY_WORDS: &[&str] = &[" von ", " by ", " from ", " de ", " di ", " du ", " des ", " od ", " van ", " от ", " від ", " tarafından "];

/// Words around a request that say nothing about the music.
const FILLER_START: &[&str] = &[
    "spiele ", "spiel ", "play ", "joue ", "reproduce ", "riproduci ", "toca ", "odtwórz ", "включи ", "увімкни ", "çal ", "speel ",
    "bitte ", "please ", "mal ", "ein paar ", "some ",
];
const FILLER_END: &[&str] = &[
    " auf glyph", " on glyph", " in glyph", " mit glyph", " bei glyph", " sur glyph", " en glyph", " su glyph", " w glyph",
    " na glyph", " op glyph", " glyph'te", " ab", " bitte", " please",
];

/// "Songs / music by X": play X.
const SONGS_OF: &[&str] = &[
    "songs", "lieder", "musik", "music", "titel", "tracks", "chansons", "canciones", "canzoni", "músicas", "piosenki", "песни", "пісні",
    "şarkılar", "liedjies", "etwas", "something",
];

/// "Songs like X": a radio from X.
const LIKE: &[&str] = &[
    "lieder wie ", "songs wie ", "musik wie ", "ähnliche lieder wie ", "ähnliche songs wie ", "ähnliches wie ", "sowas wie ",
    "etwas wie ", "songs like ", "music like ", "something like ", "songs similar to ", "music similar to ", "radio von ",
    "radio for ", "chansons comme ", "canciones como ", "canzoni come ",
];

/// "Play music": no wish, go on.
const ANY_MUSIC: &[&str] = &["musik", "music", "etwas musik", "some music", "songs", "lieder", "irgendwas", "something", "etwas", "was"];

/// "Which songs does X have": show X.
const WHICH_SONGS: &[(&str, &str)] = &[
    ("welche lieder hat ", ""),
    ("welche songs hat ", ""),
    ("welche lieder von ", ""),
    ("welche songs von ", ""),
    ("was hat ", " gemacht"),
    ("was gibt es von ", ""),
    ("what songs does ", " have"),
    ("what songs has ", ""),
    ("which songs does ", " have"),
    ("songs by ", ""),
    ("songs von ", ""),
    ("lieder von ", ""),
    ("musik von ", ""),
    ("music by ", ""),
];

fn lower(s: &str) -> String {
    s.trim().to_lowercase()
}

/// The words without "play", "on Glyph", "please", ...
fn clean(q: &str) -> String {
    let mut s = format!(" {} ", lower(q).trim_end_matches(['.', '!', '?']));
    loop {
        let before = s.clone();
        for f in FILLER_START {
            if let Some(rest) = s.trim_start().strip_prefix(f) {
                s = format!(" {rest}");
            }
        }
        for f in FILLER_END {
            if let Some(rest) = s.trim_end().strip_suffix(f) {
                s = format!("{rest} ");
            }
        }
        if s == before {
            break;
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "what by who": splits at the last "von" / "by".
fn split_by(q: &str) -> Option<(String, String)> {
    let padded = format!(" {q} ");
    BY_WORDS
        .iter()
        .filter_map(|w| padded.rfind(w).map(|i| (i, w.len())))
        .max_by_key(|(i, _)| *i)
        .map(|(i, n)| (padded[..i].trim().to_string(), padded[i + n..].trim().to_string()))
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
}

fn has_liked_word(q: &str) -> bool {
    LIKED_WORDS.iter().any(|w| q.contains(w))
}

fn none_if_empty(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

impl Plan {
    fn map(self, f: impl Fn(String) -> String) -> Plan {
        match self {
            Plan::Resume => Plan::Resume,
            Plan::Liked { artist } => Plan::Liked { artist: artist.map(&f) },
            Plan::Playlist(s) => Plan::Playlist(f(s)),
            Plan::Artist(s) => Plan::Artist(f(s)),
            Plan::Album { album, artist } => Plan::Album { album: f(album), artist: artist.map(&f) },
            Plan::Song(s) => Plan::Song(f(s)),
            Plan::Search(s) => Plan::Search(f(s)),
            Plan::ArtistPage(s) => Plan::ArtistPage(f(s)),
            Plan::Radio(s) => Plan::Radio(f(s)),
        }
    }
}

/// `piece` (lowercase, cut from `said` lowercased) as it was written in `said`.
fn restore(said: &str, piece: String) -> String {
    let lo = said.to_lowercase();
    if lo.len() != said.len() {
        return piece;
    }
    lo.find(&piece).and_then(|i| said.get(i..i + piece.len())).map_or(piece, str::to_string)
}

/// What `ask` comes down to (no library lookups yet). Names keep the
/// capital letters they were said with.
pub fn plan(ask: &Ask) -> Plan {
    plan_words(ask).map(|s| restore(&ask.query, s))
}

fn plan_words(ask: &Ask) -> Plan {
    let q = clean(&ask.query);
    let focus = ask.focus.to_ascii_lowercase();
    if let Some(what) = strip_lead(&q, LIKE) {
        return Plan::Radio(what);
    }
    if ask.action == "search" {
        for (start, end) in WHICH_SONGS {
            if let Some(name) = q.strip_prefix(start) {
                let name = name.strip_suffix(end).unwrap_or(name).trim();
                if !name.is_empty() {
                    return Plan::ArtistPage(name.to_string());
                }
            }
        }
        return Plan::Search(if q.is_empty() { ask.query.clone() } else { q });
    }

    // "My favourite songs (by X)".
    if has_liked_word(&q) {
        let artist = none_if_empty(&ask.artist).or_else(|| split_by(&q).map(|(_, who)| who));
        return Plan::Liked { artist };
    }
    if !ask.playlist.is_empty() || focus.ends_with("/playlist") {
        let name = none_if_empty(&ask.playlist).unwrap_or(q.clone());
        if !name.is_empty() {
            return Plan::Playlist(strip_word(&name, &["playlist", "wiedergabeliste"]));
        }
    }
    if let Some(name) = strip_lead(&q, &["playlist ", "die playlist ", "meine playlist ", "my playlist ", "the playlist "]) {
        return Plan::Playlist(name);
    }
    if !ask.title.is_empty() {
        let words = if ask.artist.is_empty() { ask.title.clone() } else { format!("{} {}", ask.title, ask.artist) };
        return Plan::Song(words);
    }
    if !ask.album.is_empty() || focus.ends_with("/album") {
        let album = none_if_empty(&ask.album).unwrap_or(q.clone());
        if !album.is_empty() {
            return Plan::Album { album, artist: none_if_empty(&ask.artist) };
        }
    }
    if !ask.artist.is_empty() || focus.ends_with("/artist") {
        let name = none_if_empty(&ask.artist).unwrap_or(q.clone());
        if !name.is_empty() {
            return Plan::Artist(name);
        }
    }
    if !ask.genre.is_empty() || focus.ends_with("/genre") {
        let g = none_if_empty(&ask.genre).unwrap_or(q.clone());
        if !g.is_empty() {
            return Plan::Song(g);
        }
    }
    if q.is_empty() || ANY_MUSIC.contains(&q.as_str()) {
        return Plan::Resume;
    }
    // "Songs / music by X".
    if let Some((what, who)) = split_by(&q) {
        let what = what.trim_start_matches("die ").trim_start_matches("the ").trim_start_matches("ein paar ");
        if SONGS_OF.iter().any(|w| what == *w || what.ends_with(&format!(" {w}"))) {
            return Plan::Artist(who);
        }
    }
    Plan::Song(q)
}

fn strip_lead(q: &str, leads: &[&str]) -> Option<String> {
    leads.iter().find_map(|l| q.strip_prefix(l)).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn strip_word(q: &str, words: &[&str]) -> String {
    let kept: Vec<&str> = q.split_whitespace().filter(|w| !words.iter().any(|x| w.eq_ignore_ascii_case(x))).collect();
    if kept.is_empty() { q.to_string() } else { kept.join(" ") }
}

/// Runs a voice request in the background.
pub fn apply(core: &Arc<Core>, ask: Ask) {
    let core = core.clone();
    crate::rt::spawn(async move {
        tracing::info!(?ask, "voice request");
        run(&core, ask).await;
    });
}

/// Searches need the backend; right after a cold start it may still be coming.
async fn wait_backend(core: &Core) {
    let until = Instant::now() + Duration::from_secs(20);
    while core.backend().is_none() && Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn shuffle_on(core: &Core) -> bool {
    core.player_dto().shuffle
}

fn not_found(core: &Core, what: &str) {
    crate::car::notice(core, crate::i18n::tr(core, "toast.voice_not_found").replace("{q}", what));
    core.toast_vars("toast.voice_not_found", json!({ "q": what }), "info");
}

fn matches_artist(t: &Track, name: &str) -> bool {
    glyph_core::dedupe::by_artist(&t.artist, name) || t.artist.to_lowercase().contains(&name.to_lowercase())
}

async fn artist_songs(core: &Core, name: &str) -> Vec<Track> {
    crate::mcp_tools::search(core, name, 40).await.into_iter().filter(|t| glyph_core::dedupe::by_artist(&t.artist, name)).collect()
}

async fn run(core: &Arc<Core>, ask: Ask) {
    match plan(&ask) {
        Plan::Search(q) => core.emit("open_page", json!({ "search": q })),
        Plan::ArtistPage(name) => core.emit("open_page", json!({ "artist": name })),
        Plan::Radio(words) => {
            wait_backend(core).await;
            let seeds: Vec<Track> = crate::mcp_tools::search(core, &words, 5).await.into_iter().take(1).collect();
            if seeds.is_empty() {
                not_found(core, &words);
            } else {
                crate::discover::start_radio_tracks(core, seeds, words);
            }
        }
        Plan::Resume => {
            let has_song = core.st().current.is_some();
            if has_song {
                if !core.player_state().is_some_and(|s| matches!(s.status, glyph_audio::Status::Playing)) {
                    core.toggle_play();
                }
                return;
            }
            let liked = core.st().library.liked.clone();
            if liked.is_empty() {
                let recent: Vec<Track> = core.st().library.recent_tracks().take(50).cloned().collect();
                if !recent.is_empty() {
                    crate::mcp_tools::play_all(core, recent, shuffle_on(core), None);
                }
                return;
            }
            let title = crate::i18n::tr(core, "library.liked");
            crate::mcp_tools::play_all(core, liked, true, Some(title));
        }
        Plan::Liked { artist } => {
            let liked = core.st().library.liked.clone();
            let title = crate::i18n::tr(core, "library.liked");
            match artist {
                None if liked.is_empty() => not_found(core, &title),
                None => crate::mcp_tools::play_all(core, liked, shuffle_on(core), Some(title)),
                Some(name) => {
                    let mine: Vec<Track> = liked.into_iter().filter(|t| matches_artist(t, &name)).collect();
                    if !mine.is_empty() {
                        crate::mcp_tools::play_all(core, mine, shuffle_on(core), Some(format!("{title} · {name}")));
                        return;
                    }
                    // No liked songs by them yet: their best songs instead.
                    wait_backend(core).await;
                    let songs = artist_songs(core, &name).await;
                    if songs.is_empty() {
                        not_found(core, &name);
                    } else {
                        crate::mcp_tools::play_all(core, songs, false, Some(name));
                    }
                }
            }
        }
        Plan::Playlist(name) => {
            let want = lower(&name);
            let found = {
                let st = core.st();
                let lists = &st.library.playlists;
                lists
                    .iter()
                    .find(|p| lower(&p.name) == want)
                    .or_else(|| lists.iter().find(|p| lower(&p.name).contains(&want) || want.contains(&lower(&p.name))))
                    .map(|p| (p.name.clone(), p.tracks.clone()))
            };
            match found {
                Some((title, tracks)) if !tracks.is_empty() => crate::mcp_tools::play_all(core, tracks, shuffle_on(core), Some(title)),
                _ => {
                    let recent = ["zuletzt gespielt", "recently played", "recent", "verlauf", "history"];
                    if recent.iter().any(|r| want == *r) {
                        let tracks: Vec<Track> = core.st().library.recent_tracks().take(100).cloned().collect();
                        if !tracks.is_empty() {
                            crate::mcp_tools::play_all(core, tracks, false, None);
                            return;
                        }
                    }
                    not_found(core, &name);
                }
            }
        }
        Plan::Artist(name) => {
            wait_backend(core).await;
            let songs = artist_songs(core, &name).await;
            if songs.is_empty() {
                // Maybe it was a song after all.
                play_best(core, &name).await;
            } else {
                crate::mcp_tools::play_all(core, songs, false, Some(name));
            }
        }
        Plan::Album { album, artist } => {
            wait_backend(core).await;
            let words = match &artist {
                Some(a) => format!("{album} {a}"),
                None => album.clone(),
            };
            let hits = crate::mcp_tools::search(core, &words, 40).await;
            let want = lower(&album);
            let songs: Vec<Track> = hits
                .iter()
                .filter(|t| t.album.as_deref().is_some_and(|a| lower(a) == want))
                .filter(|t| artist.as_deref().is_none_or(|a| matches_artist(t, a)))
                .cloned()
                .collect();
            if songs.is_empty() {
                match hits.into_iter().next() {
                    Some(t) => core.play_list(vec![t], 0, None),
                    None => not_found(core, &words),
                }
            } else {
                core.play_list(songs, 0, Some(album));
            }
        }
        Plan::Song(words) => {
            // A playlist of the library by this name comes first.
            let want = lower(&words);
            let list = {
                let st = core.st();
                st.library.playlists.iter().find(|p| lower(&p.name) == want).map(|p| (p.name.clone(), p.tracks.clone()))
            };
            if let Some((title, tracks)) = list.filter(|(_, t)| !t.is_empty()) {
                crate::mcp_tools::play_all(core, tracks, shuffle_on(core), Some(title));
                return;
            }
            wait_backend(core).await;
            play_best(core, &words).await;
        }
    }
}

/// The best hit for `words`; when the words are an artist's name, their songs.
async fn play_best(core: &Arc<Core>, words: &str) {
    // Whoever asked by voice waits for the music: no waiting for the slowest source.
    let hits = crate::mcp_tools::search_settled(core, words, 40, Some(Duration::from_millis(1500))).await;
    let hits = match split_by(&lower(words)) {
        // "Lose Yourself von Eminem": once more without the "von".
        Some((what, who)) if hits.is_empty() => crate::mcp_tools::search(core, &format!("{what} {who}"), 40).await,
        _ => hits,
    };
    let Some(first) = hits.first().cloned() else {
        not_found(core, words);
        return;
    };
    let by_name: Vec<Track> = hits.iter().filter(|t| glyph_core::dedupe::by_artist(&t.artist, words)).cloned().collect();
    if by_name.len() >= 3 && lower(&first.title) != lower(words) {
        crate::mcp_tools::play_all(core, by_name, false, Some(words.to_string()));
    } else {
        core.play_list(vec![first], 0, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(q: &str) -> Plan {
        plan(&Ask { action: "play".into(), query: q.into(), ..Ask::default() })
    }

    fn search(q: &str) -> Plan {
        plan(&Ask { action: "search".into(), query: q.into(), ..Ask::default() })
    }

    #[test]
    fn plans_play_requests_for_liked_songs_artists_and_albums() {
        assert_eq!(play("Lieblingssongs von Eminem"), Plan::Liked { artist: Some("Eminem".into()) });
        assert_eq!(play("spiele meine Lieblingslieder auf Glyph"), Plan::Liked { artist: None });
        assert_eq!(play("my favorite songs by Daft Punk"), Plan::Liked { artist: Some("Daft Punk".into()) });
        assert_eq!(play("liked songs"), Plan::Liked { artist: None });
        assert_eq!(play("mes chansons préférées"), Plan::Liked { artist: None });
        let ask = Ask { action: "play".into(), query: "favourite songs".into(), artist: "Adele".into(), ..Ask::default() };
        assert_eq!(plan(&ask), Plan::Liked { artist: Some("Adele".into()) });

        assert_eq!(play(""), Plan::Resume);
        assert_eq!(play("Musik auf Glyph"), Plan::Resume);
        assert_eq!(play("spiel mal etwas Musik"), Plan::Resume);
        assert_eq!(play("Lieder wie Bohemian Rhapsody"), Plan::Radio("Bohemian Rhapsody".into()));
        assert_eq!(play("some Eminem"), Plan::Song("Eminem".into()));
        assert_eq!(play("Lose Yourself von Eminem"), Plan::Song("Lose Yourself von Eminem".into()));
        assert_eq!(play("Songs von Rammstein"), Plan::Artist("Rammstein".into()));
        assert_eq!(play("music by the beatles"), Plan::Artist("the beatles".into()));
        assert_eq!(play("Playlist Workout"), Plan::Playlist("Workout".into()));
        let ask = Ask { action: "play".into(), query: "Workout".into(), focus: "vnd.android.cursor.item/playlist".into(), ..Ask::default() };
        assert_eq!(plan(&ask), Plan::Playlist("Workout".into()));
        let ask = Ask { action: "play".into(), query: "Adele".into(), focus: "vnd.android.cursor.item/artist".into(), artist: "Adele".into(), ..Ask::default() };
        assert_eq!(plan(&ask), Plan::Artist("Adele".into()));
        let ask = Ask { action: "play".into(), title: "Hello".into(), artist: "Adele".into(), focus: "audio/*".into(), ..Ask::default() };
        assert_eq!(plan(&ask), Plan::Song("Hello Adele".into()));
        let ask = Ask { action: "play".into(), album: "25".into(), artist: "Adele".into(), ..Ask::default() };
        assert_eq!(plan(&ask), Plan::Album { album: "25".into(), artist: Some("Adele".into()) });
    }

    #[test]
    fn plans_search_and_parses_voice_payloads() {
        assert_eq!(search("Welche Lieder hat Rammstein?"), Plan::ArtistPage("Rammstein".into()));
        assert_eq!(search("what songs does Adele have"), Plan::ArtistPage("Adele".into()));
        assert_eq!(search("Lieder wie Bohemian Rhapsody"), Plan::Radio("Bohemian Rhapsody".into()));
        assert_eq!(search("Bohemian Rhapsody"), Plan::Search("Bohemian Rhapsody".into()));

        let a = parse(r#"glyph-voice:{"do":"play","query":"  Eminem\n","focus":"vnd.android.cursor.item/artist"}"#).unwrap();
        assert_eq!(a.query, "Eminem");
        assert_eq!(a.action, "play");
        assert_eq!(parse(r#"glyph-voice:{"do":"search","query":"x"}"#).unwrap().action, "search");
        assert_eq!(parse("glyph-voice:nope"), None);
        assert_eq!(parse("glyph://jam/x"), None);
    }
}

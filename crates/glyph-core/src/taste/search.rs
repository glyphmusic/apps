//! Query parsing and intent-aware search ranking.

use super::{credited_named, isrc_country, Taste};
use glyph_protocol::taste::{extract_query_intent, genre_similarity, mood_similarity};
use glyph_protocol::{ProviderId, Track};

/// Splits `query` into the plain words (quotes removed, sent to the sources)
/// and the quoted phrases that must match exactly.
pub fn parse_query(query: &str) -> (String, Vec<String>) {
    let mut plain = String::new();
    let mut phrases = Vec::new();
    let mut in_quote = false;
    let mut cur = String::new();
    for c in query.chars() {
        match c {
            '"' | '\u{201c}' | '\u{201d}' | '\u{201e}' => {
                if in_quote {
                    let p = cur.trim().to_lowercase();
                    if !p.is_empty() {
                        phrases.push(p);
                    }
                    plain.push(' ');
                    plain.push_str(cur.trim());
                    plain.push(' ');
                    cur.clear();
                }
                in_quote = !in_quote;
            }
            _ if in_quote => cur.push(c),
            _ => plain.push(c),
        }
    }
    if in_quote && !cur.trim().is_empty() {
        phrases.push(cur.trim().to_lowercase());
        plain.push(' ');
        plain.push_str(cur.trim());
    }
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    (plain, phrases)
}

fn squash(s: &str) -> String {
    crate::dedupe::squash(s)
}

/// Penalty for noisy / long-titled YouTube-only videos (reactions, compilations,
/// tutorials, clickbait, 1-hour loops) that are not verified catalog releases.
fn youtube_video_noise_penalty(t: &Track, query: &str) -> f32 {
    if t.source != glyph_protocol::ProviderId::YouTube
        || t.sources().iter().any(|p| matches!(p, glyph_protocol::ProviderId::Deezer | glyph_protocol::ProviderId::Spotify))
    {
        return 0.0;
    }
    let q_low = query.to_lowercase();
    let t_low = t.title.to_lowercase();
    let mut pen = 0.0f32;

    // Long noisy video titles (unless the user themselves typed a long query).
    let t_chars = t.title.chars().count();
    let q_chars = query.chars().count();
    if t_chars > 52 {
        let extra = t_chars.saturating_sub(q_chars.max(38));
        if extra > 12 {
            pen += ((extra - 12) as f32 * 0.045).min(2.0);
        }
    }

    // Many extra words in the title not present in the query or artist name.
    let qw = words(query);
    let aw = words(&t.artist);
    let tw = words(&t.title);
    let extra_words = tw
        .iter()
        .filter(|w| !JOINERS.contains(&w.as_str()) && !qw.iter().any(|q| word_close(q, w)) && !aw.iter().any(|a| word_close(a, w)))
        .count();
    if extra_words > 6 {
        pen += ((extra_words - 6) as f32 * 0.22).min(1.2);
    }

    // Non-song / clickbait YouTube video markers (unless explicitly queried).
    const VIDEO_MARKERS: &[&str] = &[
        "reaction", "reacts to", "review", "tutorial", "how to", "podcast", "interview",
        "full album", "1 hour", "10 hours", "hour loop", "compilation", "playlist",
        "mashup", "behind the scenes", "making of", "vlog", "tier list", "explained",
        "analysis", "gameplay", "amv", "#shorts", "lyrics on screen", "sub español",
        "traducida", "type beat", "karaoke",
    ];
    if VIDEO_MARKERS.iter().any(|m| t_low.contains(m) && !q_low.contains(m)) {
        pen += 1.6;
    }

    // Cluttered YouTube formatting (pipes, hashtags, CJK brackets).
    let sep_count = t.title.matches('|').count() + t.title.matches('#').count() + t.title.matches("//").count();
    if sep_count >= 2 || t.title.contains('【') || t.title.contains('】') {
        pen += 0.6;
    }

    // Very long YouTube uploads (>10 min) unless the user asked for a mix/album/set/live.
    const LONG_OK: &[&str] = &["mix", "album", "set", "hour", "live", "concert", "podcast", "medley", "symphony"];
    if t.duration_ms.is_some_and(|d| d > 10 * 60_000) && !LONG_OK.iter().any(|w| q_low.contains(w)) {
        pen += 1.5;
    }

    pen.min(4.2)
}

/// Every quoted phrase appears in the title, artist or album.
pub fn matches_phrases(t: &Track, phrases: &[String]) -> bool {
    if phrases.is_empty() {
        return true;
    }
    let hay = [
        squash(&t.title),
        squash(&t.artist),
        t.album.as_deref().map(squash).unwrap_or_default(),
    ];
    phrases.iter().all(|p| {
        let p = squash(p);
        hay.iter().any(|h| h.contains(&p))
    })
}

/// Levenshtein distance, giving up (returns `max + 1`) once it passes `max`.
fn edit_distance(a: &str, b: &str, max: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            row_min = row_min.min(cur[j]);
        }
        if row_min > max {
            return max + 1;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// The same word, or a small typo of it ("beleiver" ~ "believer"). Short
/// words must match exactly so "the" never turns into "she".
pub(super) fn word_close(typed: &str, real: &str) -> bool {
    if typed == real {
        return true;
    }
    let n = typed.chars().count().min(real.chars().count());
    let max = match n {
        0..=3 => return false,
        4..=7 => 1,
        _ => 2,
    };
    edit_distance(typed, real, max) <= max
}

fn words(s: &str) -> Vec<String> {
    crate::dedupe::squash(s)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

const JOINERS: [&str; 15] = [
    "by", "von", "feat", "ft", "featuring", "x", "and", "und",
    "song", "songs", "track", "tracks", "lied", "lieder", "musik",
];

/// Words people add to a search that say nothing about the song.
const QUERY_NOISE: &[&str] = &["lyrics", "lyric", "official", "video", "audio", "songtext", "hq", "hd", "musikvideo"];

// ------------------------------------------------------------- versions

/// Style and the words that mark it, only inside brackets or after " - ":
/// "Live Forever" and "Remix to Ignition" are plain song titles.
const TAIL_MARKS: &[(&str, &str)] = &[
    ("live", "live"), ("concert", "live"), ("acoustic", "acoustic"), ("akustik", "acoustic"), ("unplugged", "acoustic"),
    ("stripped", "acoustic"), ("piano", "acoustic"), ("orchestral", "acoustic"),
    ("remix", "remix"), ("rmx", "remix"), ("mix", "remix"), ("bootleg", "remix"), ("flip", "remix"),
    ("rework", "remix"), ("dub", "remix"), ("vip", "remix"),
    ("radio", "edit"), ("edit", "edit"), ("extended", "edit"), ("short", "edit"), ("mixed", "mixed"),
    ("demo", "demo"), ("cover", "cover"), ("version", "version"), ("instrumental", "instrumental"),
    ("a cappella", "instrumental"), ("acapella", "instrumental"), ("acappella", "instrumental"),
];

/// Marks that count anywhere in the title.
const TITLE_MARKS: &[(&str, &str)] = &[
    ("karaoke", "karaoke"), ("backing track", "karaoke"), ("originally performed", "karaoke"), ("originally by", "karaoke"),
    ("made famous", "karaoke"), ("made popular", "karaoke"), ("in the style of", "karaoke"), ("ringtone", "karaoke"),
    ("tribute to", "karaoke"), ("tribute", "karaoke"), ("workout", "karaoke"), ("lullaby version", "karaoke"),
    ("nightcore", "nightcore"), ("sped up", "sped_up"), ("speed up", "sped_up"), ("slowed", "slowed"),
    ("8d audio", "8d"), ("8d", "8d"), ("lofi", "lofi"), ("lo fi", "lofi"), ("mashup", "mashup"), ("medley", "mashup"),
    ("radio edit", "edit"), ("extended mix", "edit"), ("extended version", "edit"), ("radio version", "edit"),
    ("club mix", "remix"), ("instrumental version", "instrumental"), ("live at", "live"), ("live from", "live"),
    ("live in", "live"), ("cover by", "cover"), ("cover version", "cover"), ("parody", "cover"),
];

/// Marks in the album name: compilations of copies, and concerts.
const ALBUM_MARKS: &[(&str, &str)] = &[
    ("karaoke", "karaoke"), ("tribute", "karaoke"), ("made famous", "karaoke"), ("in the style of", "karaoke"),
    ("workout", "karaoke"), ("ringtones", "karaoke"), ("lullaby", "karaoke"), ("live at", "live"),
    ("live from", "live"), ("live in", "live"), ("unplugged", "acoustic"),
];

/// "Album Version", "2011 Remaster" and so on are the song itself.
const PLAIN_VERSIONS: &[&str] = &["album version", "single version", "original version", "original mix", "remaster", "remastered"];

/// Words of a search that ask for a version. Longer phrases first.
const QUERY_MARKS: &[(&str, &str)] = &[
    ("slowed and reverb", "slowed"), ("slowed reverb", "slowed"), ("slowed down", "slowed"), ("slowed", "slowed"),
    ("sped up", "sped_up"), ("speed up", "sped_up"), ("nightcore", "nightcore"), ("radio edit", "edit"),
    ("radio version", "edit"), ("extended mix", "edit"), ("extended version", "edit"), ("extended", "edit"), ("club mix", "remix"),
    ("remix", "remix"), ("rmx", "remix"), ("mashup", "mashup"), ("karaoke", "karaoke"), ("instrumental", "instrumental"),
    ("acoustic version", "acoustic"), ("acoustic", "acoustic"), ("akustik", "acoustic"), ("unplugged", "acoustic"),
    ("live version", "live"), ("live", "live"), ("cover", "cover"), ("demo", "demo"), ("8d", "8d"), ("lofi", "lofi"), ("lo fi", "lofi"),
];

fn has_phrase(hay: &str, phrase: &str) -> bool {
    hay.match_indices(phrase).any(|(i, _)| {
        (i == 0 || hay.as_bytes()[i - 1] == b' ')
            && hay.as_bytes().get(i + phrase.len()).is_none_or(|b| *b == b' ')
    })
}

/// Letters people type without their accent, beyond the ones [`squash`] knows
/// (Vietnamese, Polish, Turkish, Romanian, Czech, Russian).
const PLAIN_LETTERS: &[(char, &str)] = &[
    ('a', "àáâãäåāăąǎǟǡǻȁȃȧḁạảấầẩẫậắằẳẵặ"),
    ('b', "ḃḅḇ"),
    ('c', "çćĉċčḉ"),
    ('d', "ďḋḍḏḑḓđ"),
    ('e', "èéêëēĕėęěȅȇȩḕḗḙḛḝẹẻẽếềểễệ"),
    ('f', "ḟ"),
    ('g', "ĝğġģǧǵḡ"),
    ('h', "ĥȟḣḥḧḩḫẖ"),
    ('i', "ìíîïĩīĭįǐȉȋḭḯỉịı"),
    ('j', "ĵǰ"),
    ('k', "ķǩḱḳḵ"),
    ('l', "ĺļľḷḹḻḽł"),
    ('m', "ḿṁṃ"),
    ('n', "ñńņňǹṅṇṉṋ"),
    ('o', "òóôõöōŏőơǒǫǭȍȏȫȭȯȱṍṏṑṓọỏốồổỗộớờởỡợø"),
    ('p', "ṕṗ"),
    ('r', "ŕŗřȑȓṙṛṝṟ"),
    ('s', "śŝşšșṡṣṥṧṩ"),
    ('t', "ţťțṫṭṯṱẗ"),
    ('u', "ùúûüũūŭůűųưǔǖǘǚǜȕȗṳṵṷṹṻụủứừửữự"),
    ('v', "ṽṿ"),
    ('w', "ŵẁẃẅẇẉẘ"),
    ('x', "ẋẍ"),
    ('y', "ýÿŷȳẏẙỳỵỷỹ"),
    ('z', "źżžẑẓẕ"),
    ('г', "ѓ"),
    ('е', "ѐё"),
    ('и', "йѝ"),
    ('к', "ќ"),
    ('у', "ў"),
    ('і', "ї"),
];

fn plain_letter(c: char) -> char {
    if c.is_ascii() {
        return c;
    }
    PLAIN_LETTERS.iter().find(|(_, accented)| accented.contains(c)).map_or(c, |(plain, _)| *plain)
}

/// [`squash`] for comparing with typed text: apostrophes join ("don't" =
/// "dont") and symbols inside names are letters ("P!nk", "A$AP Rocky").
fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut before = ' ';
    while let Some(c) = chars.next() {
        let next = chars.peek().copied().unwrap_or(' ');
        match c {
            '\'' | '\u{2019}' | '\u{2018}' | '`' | '\u{b4}' | '\u{300}'..='\u{36f}' => continue,
            '!' if before.is_alphanumeric() && next.is_alphabetic() => out.push('i'),
            '$' if before.is_alphabetic() || next.is_alphabetic() => out.push('s'),
            _ => out.push(c),
        }
        before = c;
    }
    squash(&out).chars().map(plain_letter).collect()
}

/// Chinese, Japanese and Thai are written without spaces between words.
fn unspaced(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{0e00}'..='\u{0e7f}' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}'))
}

/// The words only name a version: "2015 Remaster", "Live", not "Live Forever".
fn version_only(tail: &str) -> bool {
    let mark = |w: &str| TAIL_MARKS.iter().any(|(m, _)| *m == w) || matches!(w, "remaster" | "remastered");
    let words: Vec<&str> = tail.split(' ').collect();
    words.iter().any(|w| mark(w))
        && words.iter().all(|w| mark(w) || w.chars().all(|c| c.is_ascii_digit()) || matches!(*w, "album" | "single" | "original" | "digital" | "digitally"))
}

fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The title without brackets and " - " tails, and those parts on their own.
fn title_parts(title: &str) -> (String, Vec<String>) {
    let (mut main, mut inner, mut depth) = (String::new(), String::new(), 0usize);
    let mut tails = Vec::new();
    for c in title.chars() {
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                if depth > 1 {
                    inner.push(' ');
                }
            }
            ')' | ']' | '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    tails.push(fold(&inner));
                    inner.clear();
                }
            }
            _ if depth > 0 => inner.push(c),
            _ => main.push(c),
        }
    }
    if !inner.is_empty() {
        tails.push(fold(&inner));
    }
    // "Song - Radio Edit", "Song - Slowed": the tail names a version.
    while let Some(i) = main.rfind(" - ").or_else(|| main.rfind(" \u{2013} ")) {
        let tail = fold(main[i..].trim_start_matches([' ', '-', '\u{2013}']));
        let marks = TAIL_MARKS.iter().chain(TITLE_MARKS).any(|(w, _)| has_phrase(&tail, w))
            || PLAIN_VERSIONS.iter().any(|w| has_phrase(&tail, w));
        if !marks || main[..i].trim().is_empty() {
            break;
        }
        tails.push(tail);
        main.truncate(i);
    }
    (main, tails)
}

/// A result's title and artists, ready to compare with a search.
struct Names {
    /// The whole title.
    full: String,
    /// Without brackets, version tails and "feat.": what the song is called.
    base: String,
    /// The brackets hold more than a version or "feat." ("Hello (Turn Your Love Around)").
    subtitle: bool,
    /// Every way to write the credit; `true` for the main artist.
    artists: Vec<(String, bool)>,
    album: String,
    versions: Vec<&'static str>,
    /// What tells two recordings of the song apart ("alesso remix", "pts 6 9").
    detail: String,
}

impl Names {
    fn new(t: &Track) -> Self {
        let mut artists: Vec<(String, bool)> = Vec::new();
        let credit = t.artist.trim();
        let credit = credit.strip_suffix(" - Topic").unwrap_or(credit);
        let named = credited_named(credit);
        for (name, main) in std::iter::once((credit, true)).chain(named.iter().enumerate().map(|(i, (_, a))| (a.as_str(), i == 0))) {
            let name = fold(name);
            let short = name.strip_prefix("the ").map(str::to_string);
            for a in [Some(name), short].into_iter().flatten() {
                if !a.is_empty() && !artists.iter().any(|(x, _)| *x == a) {
                    artists.push((a, main));
                }
            }
        }
        let (typed, title) = without_artist(&t.title, &artists);
        // "ImagineDragonsVEVO": the title spells the artist the way people type it.
        if let Some(a) = typed.filter(|a| !artists.iter().any(|(x, _)| x == a)) {
            artists.push((a, true));
        }
        let (main, tails) = title_parts(title);
        let full = fold(title);
        let base = fold(without_feat(&main));
        let base = if base.is_empty() { full.clone() } else { base };
        let album = t.album.as_deref().map(fold).unwrap_or_default();
        let mut versions: Vec<&'static str> = Vec::new();
        let mut add = |v: &'static str| {
            if !versions.contains(&v) {
                versions.push(v);
            }
        };
        let mut subtitle = false;
        let mut detail: Vec<String> = Vec::new();
        for tail in &tails {
            let plain = PLAIN_VERSIONS.iter().any(|w| has_phrase(tail, w));
            let mut marked = plain;
            for (w, v) in TAIL_MARKS {
                // "2019 Remastered Version" is the song, "Live - 2019 Remaster" is not.
                if has_phrase(tail, w) && !(plain && matches!(*v, "version" | "remix")) {
                    // "10 Year Anniversary Version (Live)" is live, not two things.
                    add(v);
                    marked = true;
                }
            }
            let credit = ["feat", "ft", "featuring", "with", "prod", "from", "aus", "official", "video", "audio", "lyrics", "lyric", "explicit", "clean", "visualizer"]
                .iter()
                .any(|w| has_phrase(tail, w));
            subtitle |= !marked && !credit && !tail.is_empty();
            let words = tail.split(' ').filter(|w| !QUERY_NOISE.contains(w) && !matches!(*w, "explicit" | "clean" | "visualizer"));
            if !(plain && version_only(tail)) {
                detail.extend(words.map(str::to_string));
            }
        }
        // "Song feat. X" may be another recording than "Song".
        detail.extend(fold(&main).strip_prefix(&base).map(|f| f.trim().to_string()).filter(|f| !f.is_empty()));
        for (w, v) in TITLE_MARKS {
            if has_phrase(&full, w) {
                add(v);
            }
        }
        for (w, v) in ALBUM_MARKS {
            if has_phrase(&album, w) {
                add(v);
                detail.push(album.clone());
            }
        }
        if versions.len() > 1 {
            versions.retain(|v| *v != "version");
        }
        versions.sort_unstable();
        Self { full, base, subtitle, artists, album, versions, detail: detail.join(" ") }
    }
}

/// Cuts "feat. X" outside brackets. "with" stays: "Stay With Me" is not "Stay".
fn without_feat(title: &str) -> &str {
    // ASCII lowercase keeps byte offsets identical to `title`.
    let low = title.to_ascii_lowercase();
    let cut = [" feat.", " feat ", " ft.", " ft ", " featuring "].iter().filter_map(|p| low.find(p)).min();
    &title[..cut.unwrap_or(title.len())]
}

/// "Artist - Song" and "Artist | Song" taken apart (uploads name both).
fn without_artist<'a>(title: &'a str, artists: &[(String, bool)]) -> (Option<String>, &'a str) {
    for sep in [" - ", " \u{2013} ", " | ", ": "] {
        let Some((left, right)) = title.split_once(sep) else { continue };
        let l = compact(&fold(left));
        // "ImagineDragonsVEVO", "Helene Fischer (Official)" contain the name.
        // "Bad Company - 2015 Remaster" is the song "Bad Company".
        if l.chars().count() >= 3
            && !right.trim().is_empty()
            && !version_only(&fold(right))
            && artists.iter().any(|(a, _)| compact(a).contains(&l))
        {
            return (Some(fold(left)), right.trim());
        }
    }
    (None, title)
}

// ------------------------------------------------------------- the search

/// How well a search result matches the typed words.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum MatchTier {
    /// No words: taste leads.
    Open,
    /// A mood / genre / era search: taste counts more than a stray word in a title.
    Theme,
    /// Title or artist as typed, or title plus artist named.
    Exact,
    /// Part of the title or artist, or a close typo.
    Partial,
    /// Hardly matches the words.
    Weak,
}

impl MatchTier {
    /// Most taste can add: less than the gap to the next better tier.
    pub(super) fn taste_cap(self) -> f32 {
        match self {
            MatchTier::Open => f32::INFINITY,
            MatchTier::Theme => 3.0,
            MatchTier::Exact => 2.5,
            // "starts with" is 1.0 below an exact title.
            MatchTier::Partial => 0.8,
            MatchTier::Weak => 0.4,
        }
    }

    /// Weight of a world hit (popularity 100).
    fn popularity_weight(self) -> f32 {
        match self {
            MatchTier::Exact | MatchTier::Partial => 2.6,
            MatchTier::Open | MatchTier::Theme => 1.4,
            MatchTier::Weak => 0.5,
        }
    }
}

/// A search, taken apart once and then compared with every result.
pub struct SearchQuery {
    raw: String,
    /// Ways to read the search: as typed, without version and filler words,
    /// only the artist of "songs by X".
    forms: Vec<String>,
    /// Versions asked for: the words typed and the style ("rmx", "remix").
    wanted: Vec<(&'static str, &'static str)>,
    theme: Option<(Vec<String>, Vec<String>, Vec<String>)>,
}

/// Rows for the results page: which to show in which order, and how many of
/// the first ones are the best matches.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Arranged {
    pub order: Vec<usize>,
    pub top: usize,
}

/// Best matches shown before "Show all".
const TOP_MAX: usize = 6;
const TOP_MIN: usize = 3;
/// A song this far below the best one is no longer a best match.
const TOP_GAP: f32 = 2.2;
/// Two entries of a song whose lengths differ less are the same recording
/// (short pieces like a skit: by an eighth of their length at most).
const COPY_MS: u64 = 25_000;
/// Another version of a song already listed goes this much further down.
const VERSION_STEP: f32 = 1.5;

impl SearchQuery {
    pub fn new(query: &str) -> Self {
        let full = fold(query);
        let mut forms = vec![full.clone()];
        let mut push = |f: String| {
            if !f.is_empty() && !forms.contains(&f) {
                forms.push(f);
            }
        };
        let (mut core, mut wanted) = (full.clone(), Vec::new());
        for (w, v) in QUERY_MARKS {
            if !has_phrase(&core, w) {
                continue;
            }
            // "live" is also an ordinary word: only at the end it asks for a version.
            if matches!(*w, "live" | "cover" | "demo" | "extended") && !core.ends_with(w) {
                continue;
            }
            let rest = format!(" {core} ").replacen(&format!(" {w} "), " ", 1).trim().to_string();
            if !rest.is_empty() {
                core = rest;
                wanted.push((*w, *v));
            }
        }
        let clean = core.split(' ').filter(|w| !QUERY_NOISE.contains(w)).collect::<Vec<_>>().join(" ");
        push(clean);
        if let Some(split) = glyph_protocol::taste::split_artist_query(query) {
            match split.title {
                None => push(fold(&split.artist)),
                Some(title) => push(format!("{} {}", fold(&title), fold(&split.artist))),
            }
        }
        let theme = glyph_protocol::taste::MixTheme::from_query(query)
            .map(|_| extract_query_intent(&squash(query)));
        Self { raw: query.to_string(), forms, wanted, theme }
    }

    /// Text match of one reading of the search.
    fn text(&self, n: &Names, q: &str) -> f32 {
        let qw: Vec<&str> = q.split(' ').collect();
        let qc = compact(q);
        let same = |s: &str| s == q || (qc.chars().count() >= 3 && compact(s) == qc);
        let glued = unspaced(q);
        if glued && !same(&n.base) && !n.base.is_empty() && qc.contains(&compact(&n.base)) && n.artists.iter().any(|(a, _)| qc.contains(&compact(a))) {
            return 4.0;
        }
        let base: Vec<&str> = n.base.split(' ').collect();
        // The last word may still be typed.
        let covers = |ws: &[&str], w: &str, last: bool| {
            ws.iter().any(|x| word_close(w, x) || (last && w.chars().count() >= 2 && x.starts_with(w)))
        };
        let last = qw.len() - 1;
        let title: f32 = if same(&n.full) || (same(&n.base) && !n.subtitle) {
            3.0
        } else if same(&n.base) {
            2.6
        } else if n.base.starts_with(q) || n.full.starts_with(q) {
            // "blinding l" is on its way to "Blinding Lights"; "stay" is not "Stayin' Alive".
            let next = n.base.as_bytes().get(q.len()).or_else(|| n.full.as_bytes().get(q.len()));
            if next == Some(&b' ') || qw.len() > 1 { 2.0 } else { 1.7 }
        } else if has_phrase(&n.full, q) || format!(" {}", n.full).contains(&format!(" {q}")) {
            1.2
        } else if glued && n.full.contains(q) {
            1.6
        } else if qw.iter().all(|w| base.iter().any(|x| word_close(w, x)))
            && base.iter().all(|x| qw.iter().any(|w| word_close(w, x)))
        {
            // Only typos apart ("bohemian rapsody"): below the exact tier, a
            // correctly typed "animals" is not "Animal".
            2.3
        } else if qw.iter().enumerate().all(|(i, w)| covers(&base, w, i == last)) {
            1.5
        } else {
            0.0
        };
        let mut artist = 0.0f32;
        for (a, main) in &n.artists {
            let v = if same(a) {
                if *main { 2.5 } else { 2.0 }
            } else if a.starts_with(q) {
                1.2
            } else if has_phrase(a, q) {
                1.0
            } else if qw.len() == 1 && a.split(' ').any(|x| word_close(q, x)) {
                1.3
            } else {
                0.0
            };
            artist = artist.max(v);
        }
        // A song named like its band is no better than the song itself.
        let single = if title > 0.0 && artist > 0.0 { title.max(artist) + 0.3 } else { title + artist };
        single.max(self.title_and_artist(n, &qw))
    }

    /// "believer imagine dragons", "humble kendrick": words for both.
    fn title_and_artist(&self, n: &Names, qw: &[&str]) -> f32 {
        if qw.len() < 2 {
            return 0.0;
        }
        let last = qw.len() - 1;
        let base: Vec<&str> = n.base.split(' ').collect();
        let hit = |w: &str, i: usize, x: &str| word_close(w, x) || (i == last && w.chars().count() >= 3 && x.starts_with(w));
        let typed = |x: &str| qw.iter().enumerate().any(|(i, w)| hit(w, i, x));
        let title_typed = base.iter().filter(|x| typed(x)).count() as f32 / base.len().max(1) as f32;
        // Best credited artist: whole name typed, or a telling part of it ("kendrick").
        let mut artist_typed = 0.0f32;
        let mut artist_words: Vec<&str> = Vec::new();
        for (a, _) in &n.artists {
            let aw: Vec<&str> = a.split(' ').collect();
            let k = aw.iter().filter(|x| typed(x)).count();
            let v = if k == aw.len() {
                1.0
            } else if aw.iter().any(|x| x.chars().count() >= 4 && typed(x)) {
                0.6
            } else {
                0.0
            };
            artist_typed = artist_typed.max(v);
            artist_words.extend(aw);
        }
        let full: Vec<&str> = n.full.split(' ').chain(n.album.split(' ')).collect();
        let missing = qw
            .iter()
            .enumerate()
            .filter(|(i, w)| {
                !JOINERS.contains(w)
                    && !full.iter().any(|x| hit(w, *i, x))
                    && !artist_words.iter().any(|x| hit(w, *i, x))
            })
            .count();
        // Words that only the title or only the artist explains: both were meant.
        let only_title = qw.iter().enumerate().any(|(i, w)| base.iter().any(|x| hit(w, i, x)) && !artist_words.iter().any(|x| hit(w, i, x)));
        let only_artist = qw.iter().enumerate().any(|(i, w)| artist_words.iter().any(|x| hit(w, i, x)) && !base.iter().any(|x| hit(w, i, x)));
        let s = match (only_title && title_typed > 0.0, only_artist && artist_typed > 0.0) {
            (true, true) if title_typed >= 1.0 => 3.4 + 0.6 * artist_typed,
            (true, true) => 1.4 + title_typed + 0.6 * artist_typed,
            (true, false) if title_typed >= 1.0 => 1.4,
            (true, false) => title_typed,
            (false, true) => 1.0 * artist_typed,
            _ => 0.0,
        };
        (s - missing as f32 * 0.7).max(0.0)
    }

    /// Rank of `t` (higher first). `places`: where its sources listed it (see
    /// [`Places`]), catalogs already sort by what most people mean.
    pub fn score(&self, t: &Track, taste: &Taste, places: &[(ProviderId, usize)]) -> f32 {
        let n = Names::new(t);
        let empty = self.forms.iter().all(|f| f.is_empty());
        let mut s = 0.0;
        // How sure the text match is: most searches name one song or artist
        // (about 80 % on Deezer, Salamanca et al.), so taste only breaks ties
        // between equally good matches; for a mood or genre search it leads.
        let mut tier = MatchTier::Open;
        if !empty {
            let text = self.forms.iter().map(|q| self.text(&n, q)).fold(0.0f32, f32::max);
            s += text;
            tier = if text >= 2.4 {
                MatchTier::Exact
            } else if text >= 0.8 {
                MatchTier::Partial
            } else {
                MatchTier::Weak
            };
        }

        // Musical intent ("chill late night", "90s hip hop", "traurig indie"):
        // songs whose genres, moods and eras fit the queried vibe.
        if let Some((qg, qm, qe)) = &self.theme {
            if tier != MatchTier::Exact {
                tier = MatchTier::Theme;
            }
            let (tg, tm, te) = taste.track_genres_moods_eras(t);
            let mut intent = 0.0f32;
            for want in qg {
                let best = tg.iter().map(|g| genre_similarity(g, want)).fold(0.0f32, f32::max);
                if best >= 0.70 {
                    intent += best * 1.1;
                }
            }
            for want in qm {
                let best = tm.iter().map(|m| mood_similarity(m, want)).fold(0.0f32, f32::max);
                if best >= 0.70 {
                    intent += best * 0.75;
                }
            }
            for want in qe {
                if te.iter().any(|e| e == want) {
                    intent += 0.65;
                }
            }
            s += intent.min(2.2);
        }

        s += self.version_score(&n, taste);

        // Signed artist taste + soft genre alignment + replay/like love + negative song signals.
        let mut p = 0.0;
        let aff = taste.artist_affinity(&t.artist);
        if aff >= 0.0 {
            p += aff * 2.0;
        } else {
            p += aff * 1.6;
        }
        p += taste.track_tag_affinity(t) * 0.50;
        p += taste.track_love_score(t) * 0.65;
        if taste.is_liked(t) {
            p += 1.0;
        }
        // Picked from search before: people search the same songs again.
        if taste.is_search_pick(t) {
            p += 0.8;
        }
        // New artists close to the listener's favourites rank above strangers.
        if aff >= 0.0 {
            p += taste.graph_affinity(&t.artist) * 0.6;
        }
        if taste.is_disliked_track(t) {
            p -= 1.8;
        } else {
            p -= taste.track_skip_penalty(t) * 0.9;
        }
        // A weaker match never climbs over a clearly better one on taste alone.
        s += p.clamp(-3.5, tier.taste_cap());

        // Popularity and recent demand (Deezer rank, Spotify popularity, the
        // server's search feedback). Curved: a hit and a cover of it are
        // further apart than their ranks.
        if let Some(pop) = t.popularity.filter(|&p| p > 0) {
            s += (pop.min(100) as f32 / 100.0).powf(1.4) * tier.popularity_weight();
        }
        s += source_score(t, places) * if tier == MatchTier::Weak { 0.5 } else { 1.0 };

        // Demote noisy / long-titled YouTube videos that aren't verified catalog tracks.
        s -= youtube_video_noise_penalty(t, &self.raw);

        // Proper release (ISRC) + user region lift; never a filter.
        if let Some(isrc) = t.isrc.as_deref().filter(|i| !i.trim().is_empty()) {
            s += 0.2;
            if taste.region.is_some() && isrc_country(isrc) == taste.region {
                s += 0.3;
            }
        }
        // Completeness check.
        if t.cover_url.as_deref().is_none_or(|c| c.trim().is_empty()) {
            s -= 0.6;
        }
        if t.duration_ms.is_none_or(|d| d == 0) {
            s -= 0.5;
        }
        s
    }

    /// Versions nobody asked for go down, the ones asked for go up.
    fn version_score(&self, n: &Names, taste: &Taste) -> f32 {
        // The version word is part of the name ("long live", "lofi girl"). A
        // karaoke track by "Karaoke Hits Band" is still what was asked for.
        let by = |w: &str| !self.asked(n) && n.artists.iter().any(|(a, _)| has_phrase(a, w));
        let named = self.wanted.iter().any(|(w, _)| has_phrase(&n.base, w) || by(w))
            && self.forms.first().is_some_and(|q| self.text(n, q) >= 2.4);
        if !self.wanted.is_empty() && !named {
            let rest: f32 = n.versions.iter().filter(|v| !self.wants(v)).map(|v| -0.4 * base_penalty(v)).sum();
            return if self.asked(n) { 1.6 + rest } else { rest - 1.0 };
        }
        let mut s = if named { 1.6f32 } else { 0.0 };
        let titled = self.forms.first().is_some_and(|q| *q == n.full);
        for v in n.versions.iter().filter(|_| !titled) {
            let base = base_penalty(v);
            s += match taste.version_scores.get(*v).copied() {
                Some(p) if p > 0.15 => (p * 0.7).min(0.6),
                Some(p) if p < 0.0 => -(-p * 2.7).min(2.2).max(base),
                _ => -base,
            };
        }
        s.max(-3.0)
    }

    fn wants(&self, version: &str) -> bool {
        self.wanted.iter().any(|(_, v)| *v == version)
    }

    /// It is a version the search asks for.
    fn asked(&self, n: &Names) -> bool {
        n.versions.iter().any(|v| self.wants(v))
    }

    /// `false` for results of open libraries that have nothing to do with the
    /// search: their full text search also returns podcasts and radio plays.
    pub fn relevant(&self, t: &Track) -> bool {
        use ProviderId as P;
        if self.theme.is_some() || self.forms.iter().all(|f| f.is_empty()) || !t.sources().iter().all(|p| matches!(p, P::Archive | P::Audius | P::Jamendo | P::SoundCloud)) {
            return true;
        }
        let hay = [fold(&t.title), fold(&t.artist), t.album.as_deref().map(fold).unwrap_or_default()].join(" ");
        let hay: Vec<&str> = hay.split(' ').filter(|w| !w.is_empty()).collect();
        let glued = hay.concat();
        self.forms.iter().filter(|f| !f.is_empty()).any(|q| {
            let qw: Vec<&str> = q.split(' ').filter(|w| !JOINERS.contains(w)).collect();
            let last = qw.len().saturating_sub(1);
            let found = qw
                .iter()
                .enumerate()
                .filter(|(i, w)| hay.iter().any(|x| word_close(w, x) || (*i == last && x.starts_with(**w))))
                .count();
            found * 3 >= qw.len() * 2 || ((q.chars().count() >= 4 || unspaced(q)) && glued.contains(&compact(q)))
        })
    }

    /// The results as the page shows them: rows that look the same only once,
    /// other versions of a listed song further down. `tracks` are best first.
    pub fn arrange(&self, tracks: &[Track], scores: &[f32]) -> Arranged {
        struct Known {
            detail: String,
            catalog: bool,
            rating: glyph_protocol::ExplicitRating,
            ms: Option<u64>,
        }
        let score = |i: usize| scores.get(i).copied().unwrap_or(f32::NEG_INFINITY);
        let mut songs: std::collections::HashMap<(String, String), Vec<Known>> = std::collections::HashMap::new();
        let (mut main, mut later): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        for (i, t) in tracks.iter().enumerate() {
            let n = Names::new(t);
            let artist = compact(&fold(&crate::dedupe::primary_artist(&t.artist)));
            let artist = artist.strip_prefix("the").filter(|a| !a.is_empty()).unwrap_or(&artist);
            let artist = ["vevo", "official", "music", "topic"].iter().fold(artist, |a, s| a.strip_suffix(s).filter(|a| !a.is_empty()).unwrap_or(a));
            let known = songs.entry((compact(&n.base), artist.to_string())).or_default();
            let this = Known { catalog: is_catalog(t), rating: t.rating(), ms: t.duration_ms, detail: n.detail.clone() };
            // The same recording from another album or single. A long and a
            // short cut, another remix or the explicit version stay.
            let copy = |k: &Known| {
                k.catalog && k.detail == this.detail && k.rating == this.rating
                    && k.ms.zip(this.ms).is_none_or(|(a, b)| a.abs_diff(b) <= COPY_MS.min(a.min(b) / 8))
            };
            if this.catalog && known.iter().any(copy) {
                continue;
            }
            // Later pages stay where they were added.
            if known.is_empty() || self.asked(&n) || score(i) == f32::NEG_INFINITY {
                main.push(i);
            } else {
                later.push(i);
            }
            known.push(this);
        }
        let best = main.first().map(|&i| score(i)).unwrap_or(0.0);
        let close = main.iter().take(TOP_MAX).take_while(|&&i| score(i) >= best - TOP_GAP).count();
        let mut order = main;
        for i in later {
            let sc = score(i) - VERSION_STEP;
            let at = order[close..].iter().position(|&x| score(x) < sc).map(|p| p + close).unwrap_or(order.len());
            order.insert(at, i);
        }
        let top = close.max(TOP_MIN).min(order.len());
        Arranged { order, top }
    }

    /// The search is this song's title.
    pub fn names_title(&self, t: &Track) -> bool {
        let n = Names::new(t);
        self.forms.iter().any(|q| !q.is_empty() && (*q == n.full || *q == n.base || compact(q) == compact(&n.base)))
    }

    /// The search is this artist's name.
    pub fn names_artist(&self, name: &str) -> bool {
        let (a, short) = (fold(name), fold(&crate::dedupe::normalize_artist(name)));
        self.forms.iter().any(|q| !q.is_empty() && (*q == a || *q == short || compact(q) == compact(&a)))
    }
}

fn is_catalog(t: &Track) -> bool {
    t.sources().iter().any(|p| matches!(p, glyph_protocol::ProviderId::Deezer | glyph_protocol::ProviderId::Spotify))
}

/// How far down a version goes that nobody asked for.
fn base_penalty(v: &str) -> f32 {
    match v {
        "karaoke" => 2.6,
        "edit" | "version" => 0.6,
        "live" | "acoustic" | "remix" | "demo" => 1.3,
        _ => 1.5,
    }
}

/// Where each source listed the results. Songs of several sources keep the
/// place each one gave them, whichever answered first.
#[derive(Debug, Default, Clone)]
pub struct Places(std::collections::HashMap<(ProviderId, String), Vec<(ProviderId, usize)>>);

impl Places {
    /// Notes the answer of `provider`, in the order it came. An answer from
    /// the cache holds the songs of all sources: each one is counted alone.
    /// An answer without a new song only adds details (ratings): no places.
    pub fn note(&mut self, provider: ProviderId, tracks: &[Track]) {
        if tracks.iter().all(|t| self.0.contains_key(&(t.source, t.id.clone()))) {
            return;
        }
        let mixed = tracks.iter().any(|t| !t.sources().contains(&provider));
        let mut counts: Vec<(ProviderId, usize)> = Vec::new();
        for t in tracks {
            self.0.entry((t.source, t.id.clone())).or_default();
            for p in t.sources().into_iter().filter(|p| mixed || *p == provider) {
                let at = match counts.iter_mut().find(|(x, _)| *x == p) {
                    Some((_, n)) => {
                        *n += 1;
                        *n
                    }
                    None => {
                        counts.push((p, 0));
                        0
                    }
                };
                let places = self.0.entry((t.source, t.id.clone())).or_default();
                if !places.iter().any(|(x, _)| *x == p) {
                    places.push((p, at));
                }
            }
        }
    }

    pub fn of(&self, t: &Track) -> &[(ProviderId, usize)] {
        self.0.get(&(t.source, t.id.clone())).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Where a result comes from: place in its sources, confirmation, uploads.
fn source_score(t: &Track, places: &[(ProviderId, usize)]) -> f32 {
    use ProviderId as P;
    let catalog = is_catalog(t);
    let mut s = places
        .iter()
        .map(|(p, at)| {
            let first = match p {
                P::Deezer | P::Spotify => 1.0,
                P::YouTube => 0.4,
                _ => 0.0,
            };
            first * 0.7f32.powi((*at).min(20) as i32)
        })
        .fold(0.0f32, f32::max);
    if t.sources().len() >= 2 {
        s += 0.2;
    }
    if !catalog {
        s -= match t.source {
            P::Archive => 1.4,
            P::Audius | P::Jamendo | P::SoundCloud => 0.7,
            _ => 0.0,
        };
    }
    s
}

/// Rank of `t` for `query` (higher first) without its place in the source.
pub fn score(t: &Track, query: &str, taste: &Taste) -> f32 {
    SearchQuery::new(query).score(t, taste, &[])
}

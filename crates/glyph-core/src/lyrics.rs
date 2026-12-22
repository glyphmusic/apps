//! Lyrics model + LRC parsing. Fetching lives in the backend (LRCLIB /api/get,
//! fallback /api/search) and is cached locally.

use crate::dedupe::track_key;
use crate::paths;
use glyph_protocol::{LyricLine, LyricWord, LyricsResponse, ProviderId, Track};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

mod lookup;
pub(crate) use lookup::{Lead, Lookup};

#[derive(Debug, Clone, PartialEq)]
pub struct Lyrics {
    /// e.g. "LRCLIB"
    pub provider: String,
    /// 0.0..=1.0 match score shown as `LRCLIB · 99.4% Match`.
    pub match_score: f32,
    pub synced: Vec<LyricLine>,
    pub plain: Option<String>,
    /// Instrumental track: nothing to show.
    pub instrumental: bool,
    /// The provider's id of these lyrics (LRCLIB record), empty when unknown.
    /// Tells alternatives apart.
    pub source_id: String,
}

/// Fallback duration of the last line (no following timestamp).
const LAST_LINE_MS: i64 = 5_000;

impl Lyrics {
    /// Parses `[mm:ss.xx] text` LRC and Enhanced LRC (`<mm:ss.xx>` word tags).
    /// Ignores metadata tags, supports multiple timestamps per line, sorts by time.
    pub fn parse_lrc(src: &str) -> Vec<LyricLine> {
        let mut out: Vec<LyricLine> = Vec::new();
        for raw in src.lines() {
            let mut rest = raw.trim_start_matches('\u{feff}').trim();
            let mut times: Vec<u64> = Vec::new();
            while let Some(stripped) = rest.strip_prefix('[') {
                let Some(end) = stripped.find(']') else { break };
                match parse_timestamp(&stripped[..end]) {
                    Some(t) => times.push(t),
                    // Metadata tag ([ar:..], [ti:..], [offset:..]), drop the line if no time tags.
                    None => {
                        if times.is_empty() {
                            rest = "";
                            break;
                        }
                        break;
                    }
                }
                rest = stripped[end + 1..].trim_start();
            }
            if times.is_empty() {
                continue;
            }
            let (text, raw_words) = parse_word_tags(rest);
            for t in times {
                let words = if raw_words.is_empty() {
                    Vec::new()
                } else {
                    raw_words.clone()
                };
                let end_ms = words.last().map(|w| w.end_ms).filter(|&e| e > t);
                out.push(LyricLine { time_ms: t, text: text.clone(), end_ms, words });
            }
        }
        out.sort_by_key(|l| l.time_ms); // stable
        // Fill in trailing word end times from the next line's start time.
        let len = out.len();
        for i in 0..len {
            let next_start = out.get(i + 1).map(|l| l.time_ms);
            if let Some(last_w) = out[i].words.last_mut() {
                if last_w.end_ms <= last_w.time_ms {
                    last_w.end_ms = next_start.unwrap_or(last_w.time_ms + 800).max(last_w.time_ms);
                }
            }
            if out[i].end_ms.is_none() && !out[i].words.is_empty() {
                out[i].end_ms = out[i].words.last().map(|w| w.end_ms);
            }
        }
        out
    }

    pub fn has_word_sync(&self) -> bool {
        self.synced.iter().any(|l| !l.words.is_empty())
    }

    /// Serializes synced (or enhanced word-synced) lyrics to LRC/ELRC text for editing.
    pub fn to_lrc(&self) -> String {
        if self.synced.is_empty() {
            return self.plain.clone().unwrap_or_default();
        }
        let mut out = String::new();
        for line in &self.synced {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push('[');
            out.push_str(&format_timestamp(line.time_ms));
            out.push(']');
            if !line.words.is_empty() {
                out.push(' ');
                for w in &line.words {
                    out.push('<');
                    out.push_str(&format_timestamp(w.time_ms));
                    out.push('>');
                    out.push_str(&w.text);
                }
            } else if !line.text.is_empty() {
                out.push(' ');
                out.push_str(&line.text);
            }
        }
        out
    }

    /// Builds a `Lyrics` value from user-edited LRC / Enhanced LRC / plain text.
    pub fn from_user_text(raw: &str) -> Self {
        let synced = Self::parse_lrc(raw);
        let plain = if synced.is_empty() {
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        } else {
            let joined = synced.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
            (!joined.trim().is_empty()).then_some(joined)
        };
        Lyrics {
            provider: "Custom".into(),
            match_score: 1.0,
            synced,
            plain,
            instrumental: false,
            source_id: "custom".into(),
        }
    }

    fn effective(position_ms: u64, offset_ms: i64) -> i64 {
        position_ms as i64 + offset_ms
    }

    /// Index of the active line at `position_ms` (+ offset), if any.
    pub fn active_line(&self, position_ms: u64, offset_ms: i64) -> Option<usize> {
        let pos = Self::effective(position_ms, offset_ms);
        if pos < 0 {
            return None;
        }
        let idx = self.synced.partition_point(|l| l.time_ms as i64 <= pos);
        idx.checked_sub(1)
    }

    /// 0.0..=1.0 progress inside the active line (interpolated; drives the
    /// word fill left to right).
    pub fn line_progress(&self, position_ms: u64, offset_ms: i64) -> f32 {
        let Some(i) = self.active_line(position_ms, offset_ms) else { return 0.0 };
        let pos = Self::effective(position_ms, offset_ms);
        let start = self.synced[i].time_ms as i64;
        let end = self
            .synced
            .get(i + 1)
            .map(|l| l.time_ms as i64)
            .unwrap_or(start + LAST_LINE_MS);
        let len = (end - start).max(1);
        ((pos - start) as f32 / len as f32).clamp(0.0, 1.0)
    }

    pub fn is_synced(&self) -> bool {
        !self.synced.is_empty()
    }

    pub fn is_apple(&self) -> bool {
        self.provider == "Apple Music"
    }

    /// Which lyrics win: word-synced Apple Music first, then any other
    /// word-synced, then line-synced Apple Music, then line-synced, then
    /// plain text. Word timing beats the source.
    pub fn tier(&self) -> u8 {
        if self.is_apple() && self.has_word_sync() {
            4
        } else if self.has_word_sync() {
            3
        } else if self.is_apple() && self.is_synced() {
            2
        } else if self.is_synced() {
            1
        } else {
            0
        }
    }

    /// Picks the best lyrics from a list of candidates: prefers word-by-word
    /// sync (Apple Music word-synced, then any other word-synced), then
    /// line-synced, then plain text. Respects an explicit instrumental match.
    pub fn pick_best(candidates: &[Lyrics]) -> Option<Lyrics> {
        let mut eligible: Vec<&Lyrics> = candidates
            .iter()
            .filter(|l| l.instrumental || l.match_score >= 0.55)
            .collect();
        if eligible.is_empty() {
            return None;
        }
        if let Some(inst) = eligible.iter().find(|l| l.instrumental) {
            return Some((*inst).clone());
        }
        eligible.sort_by(|a, b| Lyrics::better_first(a, b));
        eligible.into_iter().next().cloned()
    }

    /// Best first: higher tier, then the better match.
    pub fn better_first(a: &Lyrics, b: &Lyrics) -> std::cmp::Ordering {
        b.tier()
            .cmp(&a.tier())
            .then(b.match_score.partial_cmp(&a.match_score).unwrap_or(std::cmp::Ordering::Equal))
    }

    /// `LRCLIB · 99.4% Match`
    pub fn match_label(&self) -> String {
        format!("{} · {:.1}% Match", self.provider, self.match_score * 100.0)
    }

    pub fn from_response(r: &LyricsResponse, match_score: f32) -> Self {
        Lyrics {
            provider: r.provider.display_name().to_string(),
            match_score,
            synced: r.synced.clone(),
            plain: r.plain.clone(),
            instrumental: r.instrumental,
            source_id: String::new(),
        }
    }

    /// "Synced" lyrics whose lines all sit at the same time (often all at
    /// 0:00) carry no real timing: turns them into plain text. `true` when
    /// something was changed.
    pub fn drop_fake_timing(&mut self) -> bool {
        if self.synced.len() < 2 {
            return false;
        }
        let first = self.synced[0].time_ms;
        if !self.synced.iter().all(|l| l.time_ms == first) {
            return false;
        }
        let text = self.synced.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        if self.plain.as_deref().is_none_or(|p| p.trim().is_empty()) {
            self.plain = (!text.trim().is_empty()).then_some(text);
        }
        self.synced.clear();
        true
    }

    /// Short text of the first lines (the version picker shows it).
    pub fn preview(&self, n: usize) -> String {
        let lines: Vec<String> = if self.synced.is_empty() {
            self.plain.as_deref().unwrap_or("").lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
        } else {
            self.synced.iter().map(|l| l.text.trim().to_string()).filter(|l| !l.is_empty()).collect()
        };
        lines.into_iter().take(n).collect::<Vec<_>>().join(" / ")
    }

    pub fn to_response(&self) -> LyricsResponse {
        LyricsResponse {
            provider: ProviderId::LrcLib,
            synced: self.synced.clone(),
            plain: self.plain.clone(),
            instrumental: self.instrumental,
        }
    }
}

/// `mm:ss`, `mm:ss.xx`, `mm:ss:xx`, `m:ss.xxx` -> ms. Non-time tags -> None.
fn parse_timestamp(tag: &str) -> Option<u64> {
    let mut parts = tag.splitn(2, ':');
    let min: u64 = parts.next()?.trim().parse().ok()?;
    let rest = parts.next()?.trim();
    let (sec_s, frac_s) = match rest.split_once(['.', ':']) {
        Some((s, f)) => (s, f),
        None => (rest, ""),
    };
    let sec: u64 = sec_s.parse().ok()?;
    if sec >= 100 {
        return None;
    }
    let frac_ms = if frac_s.is_empty() {
        0
    } else {
        if !frac_s.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        // ".5" = 500 ms, ".50" = 500 ms, ".500" = 500 ms
        let digits: String = frac_s.chars().take(3).collect();
        let n: u64 = digits.parse().ok()?;
        n * 10u64.pow(3 - digits.len() as u32)
    };
    Some(min * 60_000 + sec * 1000 + frac_ms)
}

fn format_timestamp(ms: u64) -> String {
    let mins = ms / 60_000;
    let secs = (ms % 60_000) / 1000;
    let cs = (ms % 1000) / 10;
    format!("{mins:02}:{secs:02}.{cs:02}")
}

/// Parses enhanced-LRC word tags (`<00:12.34>word`) into plain text + timed words.
fn parse_word_tags(s: &str) -> (String, Vec<LyricWord>) {
    let mut plain = String::with_capacity(s.len());
    let mut segments: Vec<(Option<u64>, String)> = Vec::new();
    let mut cur_time: Option<u64> = None;
    let mut cur_text = String::new();
    let mut has_word_tag = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut tag = String::new();
            let mut closed = false;
            for n in chars.by_ref() {
                if n == '>' {
                    closed = true;
                    break;
                }
                tag.push(n);
            }
            if closed {
                if let Some(t) = parse_timestamp(&tag) {
                    has_word_tag = true;
                    if !cur_text.is_empty() {
                        segments.push((cur_time, std::mem::take(&mut cur_text)));
                    }
                    cur_time = Some(t);
                    continue;
                }
            }
            cur_text.push('<');
            cur_text.push_str(&tag);
            plain.push('<');
            plain.push_str(&tag);
            if closed {
                cur_text.push('>');
                plain.push('>');
            }
        } else {
            cur_text.push(c);
            plain.push(c);
        }
    }
    // A time tag after the last word (`word <00:05.32>`) is that word's end.
    let mut trailing_end: Option<u64> = None;
    if !cur_text.is_empty() {
        segments.push((cur_time, cur_text));
    } else if !segments.is_empty() {
        trailing_end = cur_time;
    }
    let clean = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if !has_word_tag {
        return (clean, Vec::new());
    }
    let mut words: Vec<LyricWord> = Vec::new();
    for (time, text) in segments {
        let Some(t) = time else { continue };
        if text.is_empty() {
            continue;
        }
        words.push(LyricWord { time_ms: t, end_ms: t, text });
    }
    for i in 0..words.len() {
        if let Some(next) = words.get(i + 1) {
            words[i].end_ms = next.time_ms.max(words[i].time_ms);
        }
    }
    if let (Some(end), Some(last)) = (trailing_end, words.last_mut()) {
        if end > last.time_ms {
            last.end_ms = end;
        }
    }
    (clean, words)
}

/// Cache file key for a song's lyrics (normalised title|artist + duration in s).
pub fn cache_key(t: &Track) -> String {
    paths::hash_hex(&format!("{}|{}", track_key(t), t.duration_ms.unwrap_or(0) / 1000))
}

/// How long "no lyrics found" is remembered.
const NEGATIVE_TTL_SECS: u64 = 24 * 3600;

#[derive(Serialize, Deserialize)]
struct CacheEntry {
    fetched: u64,
    score: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider_name: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    source_id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
    /// "Not found", but not every source answered.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    partial: bool,
    lyrics: Option<LyricsResponse>,
}

impl CacheEntry {
    fn of(l: &Lyrics) -> Self {
        CacheEntry {
            fetched: paths::now_unix(),
            score: l.match_score,
            provider_name: Some(l.provider.clone()),
            source_id: l.source_id.clone(),
            pinned: false,
            partial: false,
            lyrics: Some(l.to_response()),
        }
    }

    fn lyrics(&self) -> Option<Lyrics> {
        let mut l = Lyrics::from_response(self.lyrics.as_ref()?, self.score);
        if let Some(name) = self.provider_name.as_ref().filter(|s| !s.trim().is_empty()) {
            l.provider = name.clone();
        }
        l.source_id = self.source_id.clone();
        l.drop_fake_timing();
        Some(l)
    }
}

/// Every version of a song's lyrics found so far ("Other versions").
#[derive(Serialize, Deserialize, Default)]
struct AltsEntry {
    fetched: u64,
    /// Every source answered (one that timed out may still have more).
    #[serde(default)]
    complete: bool,
    #[serde(default)]
    items: Vec<CacheEntry>,
}

/// Saved versions: shown at once, then looked up again after this long.
pub const ALTS_RECHECK_SECS: u64 = 24 * 3600;

/// What is saved for a song, shown without waiting for any source.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    /// `None`: "not found" is saved.
    pub lyrics: Option<Lyrics>,
    /// The user's own choice, no lookup replaces it.
    pub pinned: bool,
    /// Time to look again: old, or a source did not answer last time.
    pub stale: bool,
}

/// A lookup checks for a pin and writes in one step: it must not undo a pick
/// the user makes while it runs.
static SAVING: Mutex<()> = Mutex::new(());

/// Local lyrics cache (one JSON file per song in the data dir).
pub struct LyricsCache {
    dir: PathBuf,
    lookups: lookup::Lookups,
}

impl LyricsCache {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, lookups: Default::default() }
    }

    /// The running lookup of a song; with a [`Lead`] the caller has to do it.
    pub(crate) fn join_lookup(&self, key: &str) -> (Lookup, Option<Lead>) {
        self.lookups.join(key)
    }

    /// The song was looked up a moment ago (asking again brings nothing new).
    pub(crate) fn asked_lately(&self, key: &str) -> bool {
        self.lookups.asked_lately(key)
    }

    /// What to show for a song right now. `None`: unknown, or "not found"
    /// from long ago.
    pub fn saved(&self, key: &str) -> Option<Saved> {
        let (versions, fresh) = match self.get_alts(key) {
            Some((items, complete, age)) => (items, complete && age < ALTS_RECHECK_SECS),
            None => (Vec::new(), false),
        };
        let best = Lyrics::pick_best(&versions);
        let (lyrics, pinned) = match (self.get_with_pin(key), best) {
            (Some((Some(l), true)), _) => (l, true),
            // The version list may hold better ones than the last pick.
            (Some((Some(l), false)), Some(b)) if b.tier() < l.tier() => (l, false),
            (_, Some(b)) => (b, false),
            (Some((Some(l), false)), None) => (l, false),
            (Some((None, _)), None) => {
                let partial = paths::read_json::<CacheEntry>(&self.dir.join(format!("{key}.json"))).is_some_and(|e| e.partial);
                return Some(Saved { lyrics: None, pinned: false, stale: partial && !self.asked_lately(key) });
            }
            (None, None) => return None,
        };
        Some(Saved { lyrics: Some(lyrics), pinned, stale: !fresh && !self.asked_lately(key) })
    }

    pub fn is_pinned(&self, key: &str) -> bool {
        self.get_with_pin(key).is_some_and(|(_, pinned)| pinned)
    }

    /// Saves what a lookup found (`complete`: every source answered) and
    /// returns the song's lyrics from now on. A lookup that found nothing
    /// never takes saved lyrics away, and one with sources missing only
    /// replaces them by better ones.
    pub fn save_lookup(&self, key: &str, found: &[Lyrics], complete: bool) -> Option<Lyrics> {
        let _saving = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        self.put_alts(key, found, complete);
        let old: Option<CacheEntry> = paths::read_json(&self.dir.join(format!("{key}.json")));
        let old = old.as_ref().and_then(CacheEntry::lyrics);
        let best = Lyrics::pick_best(found);
        let keep = match (&old, &best) {
            (Some(_), None) => true,
            (Some(o), Some(b)) => self.is_pinned(key) || (!complete && Lyrics::better_first(b, o).is_ge()),
            (None, _) => false,
        };
        if keep {
            return old;
        }
        self.write_entry(key, best.as_ref(), false, !complete);
        best
    }

    /// `Some((Some(l), pinned))` hit, `Some((None, false))` cached "not found",
    /// `None` unknown/expired.
    pub fn get_with_pin(&self, key: &str) -> Option<(Option<Lyrics>, bool)> {
        let e: CacheEntry = paths::read_json(&self.dir.join(format!("{key}.json")))?;
        match e.lyrics {
            Some(r) => {
                let mut l = Lyrics::from_response(&r, e.score);
                if let Some(name) = e.provider_name.filter(|s| !s.trim().is_empty()) {
                    l.provider = name;
                }
                l.source_id = e.source_id;
                let pinned = e.pinned || l.provider == "Custom" || l.provider == "AI";
                // Saved by an older version with broken timing: look again.
                if l.drop_fake_timing() && !pinned {
                    return None;
                }
                Some((Some(l), pinned))
            }
            None if paths::now_unix().saturating_sub(e.fetched) < NEGATIVE_TTL_SECS => Some((None, false)),
            None => None,
        }
    }

    /// `Some(Some(l))` hit, `Some(None)` cached "not found", `None` unknown/expired.
    pub fn get(&self, key: &str) -> Option<Option<Lyrics>> {
        self.get_with_pin(key).map(|(l, _)| l)
    }

    pub fn put(&self, key: &str, lyrics: Option<&Lyrics>) {
        self.write_entry(key, lyrics, false, false);
    }

    pub fn put_pinned(&self, key: &str, lyrics: &Lyrics) {
        let _saving = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        self.write_entry(key, Some(lyrics), true, false);
    }

    fn write_entry(&self, key: &str, lyrics: Option<&Lyrics>, pinned: bool, partial: bool) {
        let e = CacheEntry {
            fetched: paths::now_unix(),
            score: lyrics.map(|l| l.match_score).unwrap_or(0.0),
            provider_name: lyrics.map(|l| l.provider.clone()),
            source_id: lyrics.map(|l| l.source_id.clone()).unwrap_or_default(),
            pinned,
            partial: partial && lyrics.is_none(),
            lyrics: lyrics.map(Lyrics::to_response),
        };
        if let Err(err) = paths::write_json(&self.dir.join(format!("{key}.json")), &e) {
            tracing::debug!("lyrics cache write failed: {err}");
        }
    }

    /// Saved versions of this song: (versions, full search done, age in s).
    pub fn get_alts(&self, key: &str) -> Option<(Vec<Lyrics>, bool, u64)> {
        let e: AltsEntry = paths::read_json(&self.dir.join(format!("{key}.alts.json")))?;
        let items: Vec<Lyrics> = e.items.iter().filter_map(CacheEntry::lyrics).collect();
        (!items.is_empty()).then(|| (items, e.complete, paths::now_unix().saturating_sub(e.fetched)))
    }

    /// Saves found versions. A full search replaces the list; a quick one
    /// only adds to it.
    pub fn put_alts(&self, key: &str, found: &[Lyrics], complete: bool) {
        let path = self.dir.join(format!("{key}.alts.json"));
        let mut e: AltsEntry = if complete { AltsEntry::default() } else { paths::read_json(&path).unwrap_or_default() };
        for l in found {
            let same = |c: &CacheEntry| {
                c.provider_name.as_deref() == Some(l.provider.as_str())
                    && if !c.source_id.is_empty() && !l.source_id.is_empty() {
                        c.source_id == l.source_id
                    } else {
                        c.lyrics.as_ref().is_some_and(|r| {
                            r.synced.len() == l.synced.len()
                                && r.synced.iter().any(|x| !x.words.is_empty()) == l.has_word_sync()
                        })
                    }
            };
            e.items.retain(|c| !same(c));
            e.items.push(CacheEntry::of(l));
        }
        if e.items.is_empty() {
            return;
        }
        if complete || e.fetched == 0 {
            e.fetched = paths::now_unix();
        }
        e.complete |= complete;
        if let Err(err) = paths::write_json(&path, &e) {
            tracing::debug!("lyrics versions cache write failed: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lyrics(src: &str) -> Lyrics {
        Lyrics {
            provider: "LRCLIB".into(),
            match_score: 0.994,
            synced: Lyrics::parse_lrc(src),
            plain: None,
            instrumental: false,
            source_id: String::new(),
        }
    }

    #[test]
    fn parses_lrc_timestamps_word_tags_and_ignores_garbage() {
        let src = "[ar:Artist]\n[ti:Title]\n[offset:+100]\n[00:12.00] Hello\n[00:15.5]World\n[01:02:25] Third";
        let l = Lyrics::parse_lrc(src);
        assert_eq!(l.len(), 3);
        assert_eq!(l[0], LyricLine { time_ms: 12_000, text: "Hello".into(), end_ms: None, words: vec![] });
        assert_eq!((l[1].time_ms, l[2].time_ms), (15_500, 62_250));

        let multi = "[00:30.00][00:10.00] Chorus <00:10.20>la <00:10.50>la\n[00:20.00]Verse\n[00:25.00]";
        let l2 = Lyrics::parse_lrc(multi);
        assert_eq!(
            l2.iter().map(|x| (x.time_ms, x.text.as_str())).collect::<Vec<_>>(),
            vec![(10_000, "Chorus la la"), (20_000, "Verse"), (25_000, ""), (30_000, "Chorus la la")]
        );

        let w = Lyrics::parse_lrc("[00:02.04]<00:02.04>Ooh <00:05.32>\n[00:08.87]<00:08.87>I <00:09.05>saw <00:09.46>");
        assert_eq!(w[0].text, "Ooh");
        assert_eq!(w[0].words.len(), 1);
        assert_eq!(w[0].words[0].end_ms, 5_320);
        assert_eq!(w[0].end_ms, Some(5_320));
        assert_eq!(w[1].words[1].end_ms, 9_460);

        assert!(Lyrics::parse_lrc("just text\n[abc] nope\n").is_empty());
        assert!(Lyrics::parse_lrc("").is_empty());
    }

    #[test]
    fn all_lines_at_zero_become_plain() {
        let mut l = lyrics("[00:00.00] a\n[00:00.00] b\n[00:00.00] c");
        assert!(l.drop_fake_timing());
        assert!(!l.is_synced());
        assert_eq!(l.plain.as_deref(), Some("a\nb\nc"));
        let mut ok = lyrics("[00:01.00] a\n[00:02.00] b");
        assert!(!ok.drop_fake_timing());
    }

    #[test]
    fn ranks_word_sync_and_formats_match_label() {
        let mut apple = lyrics("[00:01.00] a\n[00:02.00] b");
        apple.provider = "Apple Music".into();
        apple.match_score = 0.6;
        let line = lyrics("[00:01.00] a\n[00:02.00] b");
        let word = lyrics("[00:01.00] <00:01.00>a\n[00:02.00] <00:02.00>b");
        let mut apple_word = word.clone();
        apple_word.provider = "Apple Music".into();
        apple_word.match_score = 0.6;

        let mut v = vec![apple.clone(), word.clone()];
        v.sort_by(Lyrics::better_first);
        assert!(v[0].has_word_sync() && !v[0].is_apple());
        let mut v = vec![word.clone(), apple_word];
        v.sort_by(Lyrics::better_first);
        assert!(v[0].is_apple());
        let mut v = vec![line.clone(), apple.clone()];
        v.sort_by(Lyrics::better_first);
        assert!(v[0].is_apple());

        let mut low_word = word.clone();
        low_word.match_score = 0.4;
        assert!(!Lyrics::pick_best(&[line.clone(), low_word]).unwrap().has_word_sync());
        assert!(Lyrics::pick_best(&[line, apple, word]).unwrap().has_word_sync());
        assert_eq!(lyrics("[00:01.00] x").match_label(), "LRCLIB · 99.4% Match");
    }

    #[test]
    fn cache_roundtrip_and_negative() {
        let dir = tempfile::tempdir().unwrap();
        let c = LyricsCache::new(dir.path().to_path_buf());
        assert!(c.get("k").is_none());
        let mut l = lyrics("[00:01.00] x");
        l.match_score = 0.5;
        c.put("k", Some(&l));
        let got = c.get("k").unwrap().unwrap();
        assert_eq!(got.synced, l.synced);
        assert_eq!(got.match_score, 0.5);
        c.put("none", None);
        assert_eq!(c.get("none"), Some(None));
    }

    #[test]
    fn pinned_and_versions_cache_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let c = LyricsCache::new(dir.path().to_path_buf());
        let l = lyrics("[00:01.00] x");
        c.put("auto", Some(&l));
        assert!(!c.get_with_pin("auto").unwrap().1);
        c.put_pinned("picked", &l);
        assert!(c.get_with_pin("picked").unwrap().1);

        c.put_alts("k", std::slice::from_ref(&l), false);
        let (items, complete, _) = c.get_alts("k").unwrap();
        assert_eq!(items.len(), 1);
        assert!(!complete);
        c.put_alts("k", &[l, lyrics("[00:01.00] x\n[00:02.00] y")], true);
        let (items, complete, _) = c.get_alts("k").unwrap();
        assert_eq!(items.len(), 2);
        assert!(complete);
    }

    #[test]
    fn a_lookup_never_loses_saved_lyrics() {
        let dir = tempfile::tempdir().unwrap();
        let c = LyricsCache::new(dir.path().to_path_buf());
        let with_score = |src: &str| Lyrics { match_score: 0.75, ..lyrics(src) };
        let line = with_score("[00:01.00] a\n[00:02.00] b");
        let word = with_score("[00:01.00] <00:01.00>a\n[00:02.00] <00:02.00>b");

        assert_eq!(c.save_lookup("k", std::slice::from_ref(&word), true), Some(word.clone()));
        // Only a weaker source answered, then nobody had anything.
        assert_eq!(c.save_lookup("k", std::slice::from_ref(&line), false), Some(word.clone()));
        assert_eq!(c.save_lookup("k", &[], true), Some(word.clone()));
        assert_eq!(c.saved("k"), Some(Saved { lyrics: Some(word.clone()), pinned: false, stale: false }));

        // The user's pick stays, also when it was made during the lookup.
        c.put_pinned("picked", &line);
        assert_eq!(c.save_lookup("picked", std::slice::from_ref(&word), true), Some(line.clone()));
        assert_eq!(c.saved("picked").unwrap().lyrics, Some(line.clone()));

        // A source that did not answer is asked again soon, not after a day.
        assert_eq!(c.save_lookup("new", &[], false), None);
        assert!(c.saved("new").unwrap().stale);
        assert_eq!(c.save_lookup("new", std::slice::from_ref(&line), false), Some(line.clone()));
        assert_eq!(c.saved("new"), Some(Saved { lyrics: Some(line), pinned: false, stale: true }));
    }

    #[test]
    fn active_line_offset_and_progress_interpolate() {
        let l = lyrics("[00:10.00] a\n[00:20.00] b\n[00:30.00] c");
        assert_eq!(l.active_line(5_000, 0), None);
        assert_eq!(l.active_line(10_000, 0), Some(0));
        assert_eq!(l.active_line(19_999, 0), Some(0));
        assert_eq!(l.active_line(20_000, 0), Some(1));
        assert_eq!(l.active_line(99_000, 0), Some(2));
        assert_eq!(l.active_line(19_600, 500), Some(1));
        assert_eq!(l.active_line(500, -1_000), None);

        let p = lyrics("[00:10.00] a\n[00:20.00] b");
        assert_eq!(p.line_progress(5_000, 0), 0.0);
        assert!((p.line_progress(15_000, 0) - 0.5).abs() < 1e-4);
        assert!((p.line_progress(22_500, 0) - 0.5).abs() < 1e-4);
        assert_eq!(p.line_progress(60_000, 0), 1.0);
    }
}

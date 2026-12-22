//! Listening statistics (on by default, Settings > Playback > Content).
//!
//! Only kept while the user has turned them on. Each device sums up what it
//! played per calendar month (listening time, plays, per artist, per song,
//! per hour of the day and per weekday, plus per album, per source, skips per
//! song and when a song or artist was first and last heard; enough for a
//! yearly recap). Each month also names the device it was counted on (phone
//! or desktop, platform, name), so a recap can say where you listened most.
//! Signed in, every device's months
//! sync as `stats` items keyed `<device>:<YYYY-MM>`; the statistics page adds
//! all devices up. Nothing is sent anywhere else, and turning the switch off
//! deletes them on this device and from the account.

use crate::dedupe;
use glyph_protocol::Track;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Sync kind of a device's month.
pub const SYNC_KIND: &str = "stats";
/// Kept per month: the most-played artists, songs and albums.
const MAX_ARTISTS: usize = 500;
const MAX_TRACKS: usize = 1000;
const MAX_ALBUMS: usize = 300;
const MAX_JAM_PEOPLE: usize = 100;
/// Months kept on this device (older ones fold into `earlier`).
const KEEP_MONTHS: usize = 25;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArtistStat {
    pub ms: u64,
    pub plays: u32,
    /// First and last time heard this month (unix seconds, 0 = unknown).
    #[serde(default)]
    pub first: u64,
    #[serde(default)]
    pub last: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackStat {
    pub track: Track,
    pub ms: u64,
    pub plays: u32,
    /// Skipped within 30 s.
    #[serde(default)]
    pub skips: u32,
    /// First and last time heard this month (unix seconds, 0 = unknown).
    #[serde(default)]
    pub first: u64,
    #[serde(default)]
    pub last: u64,
}

impl TrackStat {
    fn new(track: &Track) -> Self {
        TrackStat { track: track.clone(), ms: 0, plays: 0, skips: 0, first: 0, last: 0 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AlbumStat {
    pub name: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    pub ms: u64,
    pub plays: u32,
}

/// The device a month was counted on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// `"phone"` or `"desktop"`.
    pub kind: String,
    /// `"android"`, `"windows"`, `"web"`, ...
    pub platform: String,
    pub name: String,
}

impl DeviceInfo {
    /// This device.
    pub fn this() -> Self {
        static THIS: std::sync::OnceLock<DeviceInfo> = std::sync::OnceLock::new();
        THIS.get_or_init(|| {
            let platform = crate::account::platform();
            let kind = if matches!(platform, "android" | "ios") { "phone" } else { "desktop" };
            DeviceInfo { kind: kind.into(), platform: platform.into(), name: crate::account::device_name() }
        })
        .clone()
    }
}

/// Listening of one device over a time range.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceUse {
    /// `"this"` for this device, else the synced device id.
    pub id: String,
    pub device: Option<DeviceInfo>,
    /// Time, plays, and when (hours, weekdays, days) on this device.
    pub stats: MonthStats,
}

/// Earliest of two times, 0 meaning unknown.
fn earliest(a: u64, b: u64) -> u64 {
    match (a, b) {
        (0, x) | (x, 0) => x,
        (x, y) => x.min(y),
    }
}

fn seen(first: &mut u64, last: &mut u64, at: u64) {
    if at == 0 {
        return;
    }
    *first = earliest(*first, at);
    *last = (*last).max(at);
}

fn merge_seen(first: &mut u64, last: &mut u64, of_first: u64, of_last: u64) {
    *first = earliest(*first, of_first);
    *last = (*last).max(of_last);
}

/// Key of a track's album (`album|artist`), if it has one.
fn album_key(track: &Track) -> Option<(String, String)> {
    let album = track.album.as_deref().map(str::trim).filter(|a| !a.is_empty())?;
    let (akey, aname) = crate::taste::credited_named(&track.artist).into_iter().next().unwrap_or_default();
    Some((format!("{}|{}", album.to_lowercase(), akey), aname))
}

/// The provider a track was played from (`"deezer"`, `"local"`, ...).
fn source_key(track: &Track) -> String {
    serde_json::to_value(track.source).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// One month of one device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MonthStats {
    /// Listening time.
    pub ms: u64,
    /// Songs listened to past the listening threshold.
    pub plays: u32,
    /// Songs skipped within 30 s.
    #[serde(default)]
    pub skips: u32,
    /// Normalised artist name -> (display name, stats).
    #[serde(default)]
    pub artists: BTreeMap<String, (String, ArtistStat)>,
    /// Song key -> stats.
    #[serde(default)]
    pub tracks: BTreeMap<String, TrackStat>,
    /// Listening time per local hour of the day.
    #[serde(default)]
    pub hours: Vec<u64>,
    /// Listening time per weekday (0 = Monday).
    #[serde(default)]
    pub weekdays: Vec<u64>,
    /// Listening time per day of the month (1-based index - 1).
    #[serde(default)]
    pub days: Vec<u64>,
    /// `album|artist` -> stats.
    #[serde(default)]
    pub albums: BTreeMap<String, AlbumStat>,
    /// Listening time per source (`"deezer"`, `"local"`, ...).
    #[serde(default)]
    pub sources: BTreeMap<String, u64>,
    /// The device this month was counted on (one month = one device).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceInfo>,
    /// Time in a Jam with someone else while music played.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub jam_ms: u64,
    /// @handle (without `@`) -> time in a Jam together.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub jam_people: BTreeMap<String, JamPerson>,
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

/// Someone this person was in a Jam with.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JamPerson {
    pub ms: u64,
    /// sha256 of their profile picture, as last seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

impl MonthStats {
    pub(crate) fn since_guest_import(&self, baseline: &Self) -> Self {
        let mut delta = self.clone();
        delta.ms = delta.ms.saturating_sub(baseline.ms);
        delta.plays = delta.plays.saturating_sub(baseline.plays);
        delta.skips = delta.skips.saturating_sub(baseline.skips);
        for (key, (_, stat)) in &mut delta.artists {
            if let Some((_, old)) = baseline.artists.get(key) { stat.ms = stat.ms.saturating_sub(old.ms); stat.plays = stat.plays.saturating_sub(old.plays); }
        }
        for (key, stat) in &mut delta.tracks {
            if let Some(old) = baseline.tracks.get(key) { stat.ms = stat.ms.saturating_sub(old.ms); stat.plays = stat.plays.saturating_sub(old.plays); stat.skips = stat.skips.saturating_sub(old.skips); }
        }
        for (key, stat) in &mut delta.albums {
            if let Some(old) = baseline.albums.get(key) { stat.ms = stat.ms.saturating_sub(old.ms); stat.plays = stat.plays.saturating_sub(old.plays); }
        }
        for (key, ms) in &mut delta.sources {
            *ms = ms.saturating_sub(baseline.sources.get(key).copied().unwrap_or(0));
        }
        delta.jam_ms = delta.jam_ms.saturating_sub(baseline.jam_ms);
        for (key, p) in &mut delta.jam_people {
            p.ms = p.ms.saturating_sub(baseline.jam_people.get(key).map_or(0, |o| o.ms));
        }
        for (dst, old) in [(&mut delta.hours, &baseline.hours), (&mut delta.weekdays, &baseline.weekdays), (&mut delta.days, &baseline.days)] {
            for (i, d) in dst.iter_mut().enumerate() { *d = d.saturating_sub(old.get(i).copied().unwrap_or(0)); }
        }
        delta
    }
    pub(crate) fn merge_max(&mut self, other: &Self) {
        self.ms = self.ms.max(other.ms);
        self.plays = self.plays.max(other.plays);
        self.skips = self.skips.max(other.skips);
        for (k, (name, value)) in &other.artists {
            let e = self.artists.entry(k.clone()).or_insert_with(|| (name.clone(), ArtistStat::default()));
            e.1.ms = e.1.ms.max(value.ms); e.1.plays = e.1.plays.max(value.plays);
            merge_seen(&mut e.1.first, &mut e.1.last, value.first, value.last);
        }
        for (k, value) in &other.tracks {
            let e = self.tracks.entry(k.clone()).or_insert_with(|| value.clone());
            e.ms = e.ms.max(value.ms); e.plays = e.plays.max(value.plays); e.skips = e.skips.max(value.skips);
            merge_seen(&mut e.first, &mut e.last, value.first, value.last);
        }
        for (k, value) in &other.albums {
            let e = self.albums.entry(k.clone()).or_insert_with(|| value.clone());
            e.ms = e.ms.max(value.ms); e.plays = e.plays.max(value.plays);
        }
        for (k, ms) in &other.sources {
            let e = self.sources.entry(k.clone()).or_default();
            *e = (*e).max(*ms);
        }
        if self.device.is_none() {
            self.device = other.device.clone();
        }
        self.jam_ms = self.jam_ms.max(other.jam_ms);
        for (k, p) in &other.jam_people {
            let e = self.jam_people.entry(k.clone()).or_insert_with(|| p.clone());
            e.ms = e.ms.max(p.ms);
        }
        for (dst, src) in [(&mut self.hours, &other.hours), (&mut self.weekdays, &other.weekdays), (&mut self.days, &other.days)] {
            dst.resize(dst.len().max(src.len()), 0);
            for (d, s) in dst.iter_mut().zip(src) { *d = (*d).max(*s); }
        }
        self.trim();
    }

    pub(crate) fn merge_guest(&mut self, other: &Self) { self.add(other); self.trim(); }
    fn trim(&mut self) {
        if self.artists.len() > MAX_ARTISTS {
            let mut v: Vec<_> = std::mem::take(&mut self.artists).into_iter().collect();
            v.sort_by(|a, b| b.1 .1.ms.cmp(&a.1 .1.ms));
            v.truncate(MAX_ARTISTS);
            self.artists = v.into_iter().collect();
        }
        if self.tracks.len() > MAX_TRACKS {
            let mut v: Vec<_> = std::mem::take(&mut self.tracks).into_iter().collect();
            v.sort_by(|a, b| b.1.ms.cmp(&a.1.ms));
            v.truncate(MAX_TRACKS);
            self.tracks = v.into_iter().collect();
        }
        if self.albums.len() > MAX_ALBUMS {
            let mut v: Vec<_> = std::mem::take(&mut self.albums).into_iter().collect();
            v.sort_by(|a, b| b.1.ms.cmp(&a.1.ms));
            v.truncate(MAX_ALBUMS);
            self.albums = v.into_iter().collect();
        }
        if self.jam_people.len() > MAX_JAM_PEOPLE {
            let mut v: Vec<_> = std::mem::take(&mut self.jam_people).into_iter().collect();
            v.sort_by(|a, b| b.1.ms.cmp(&a.1.ms));
            v.truncate(MAX_JAM_PEOPLE);
            self.jam_people = v.into_iter().collect();
        }
    }

    fn add(&mut self, other: &MonthStats) {
        self.ms += other.ms;
        self.plays += other.plays;
        self.skips += other.skips;
        for (k, (name, a)) in &other.artists {
            let e = self.artists.entry(k.clone()).or_insert_with(|| (name.clone(), ArtistStat::default()));
            e.1.ms += a.ms;
            e.1.plays += a.plays;
            merge_seen(&mut e.1.first, &mut e.1.last, a.first, a.last);
        }
        for (k, t) in &other.tracks {
            match self.tracks.get_mut(k) {
                Some(e) => {
                    e.ms += t.ms;
                    e.plays += t.plays;
                    e.skips += t.skips;
                    merge_seen(&mut e.first, &mut e.last, t.first, t.last);
                }
                None => {
                    self.tracks.insert(k.clone(), t.clone());
                }
            }
        }
        for (k, a) in &other.albums {
            match self.albums.get_mut(k) {
                Some(e) => {
                    e.ms += a.ms;
                    e.plays += a.plays;
                    if e.cover.is_none() {
                        e.cover = a.cover.clone();
                    }
                }
                None => {
                    self.albums.insert(k.clone(), a.clone());
                }
            }
        }
        for (k, ms) in &other.sources {
            *self.sources.entry(k.clone()).or_default() += ms;
        }
        self.jam_ms += other.jam_ms;
        for (k, p) in &other.jam_people {
            let e = self.jam_people.entry(k.clone()).or_default();
            e.ms += p.ms;
            if p.avatar.is_some() {
                e.avatar = p.avatar.clone();
            }
        }
        for (dst, src) in [(&mut self.hours, &other.hours), (&mut self.weekdays, &other.weekdays), (&mut self.days, &other.days)] {
            if dst.len() < src.len() {
                dst.resize(src.len(), 0);
            }
            for (d, s) in dst.iter_mut().zip(src) {
                *d += s;
            }
        }
    }
}

/// Local calendar position of a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct When {
    /// `YYYY-MM`.
    pub month: [u8; 7],
    pub hour: u8,
    pub weekday: u8,
    pub day: u8,
    /// Unix seconds (first / last heard).
    pub unix: u64,
}

impl When {
    pub fn now() -> Self {
        use chrono::{Datelike, Local, Timelike};
        let t = Local::now();
        let m = format!("{:04}-{:02}", t.year(), t.month());
        let mut month = [0u8; 7];
        month.copy_from_slice(&m.as_bytes()[..7]);
        When { month, hour: t.hour() as u8, weekday: t.weekday().num_days_from_monday() as u8, day: t.day() as u8, unix: t.timestamp().max(0) as u64 }
    }

    pub fn month(&self) -> &str {
        std::str::from_utf8(&self.month).unwrap_or("0000-00")
    }
}

/// This device's statistics plus what other devices synced.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    /// Most recent counted plays, newest first. Only the month aggregates
    /// participate in sync. Resolve these keys against local months on demand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeline: Vec<(u64, String, String)>,
    /// `YYYY-MM` -> this device's month.
    #[serde(default)]
    pub months: BTreeMap<String, MonthStats>,
    /// `<device>:<YYYY-MM>` -> another device's month (from sync).
    #[serde(default)]
    pub remote: BTreeMap<String, MonthStats>,
}

/// The time range the statistics page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    ThisMonth,
    LastMonth,
    Year,
    All,
}

impl Stats {
    pub fn is_empty(&self) -> bool {
        self.months.is_empty() && self.remote.is_empty()
    }

    fn month_mut(&mut self, when: &When) -> &mut MonthStats {
        let m = self.months.entry(when.month().to_string()).or_default();
        if m.hours.len() != 24 {
            m.hours.resize(24, 0);
        }
        if m.weekdays.len() != 7 {
            m.weekdays.resize(7, 0);
        }
        if m.days.len() != 31 {
            m.days.resize(31, 0);
        }
        m
    }

    /// `ms` of listening to `track` (called in small steps while it plays).
    pub fn add_time(&mut self, track: &Track, ms: u64, when: When) {
        if ms == 0 {
            return;
        }
        let m = self.month_mut(&when);
        if m.device.is_none() {
            m.device = Some(DeviceInfo::this());
        }
        m.ms += ms;
        m.hours[when.hour as usize % 24] += ms;
        m.weekdays[when.weekday as usize % 7] += ms;
        m.days[(when.day.max(1) as usize - 1) % 31] += ms;
        for (key, name) in crate::taste::credited_named(&track.artist).into_iter().take(3) {
            let e = m.artists.entry(key).or_insert_with(|| (name, ArtistStat::default()));
            e.1.ms += ms;
            seen(&mut e.1.first, &mut e.1.last, when.unix);
        }
        let key = dedupe::track_key(track);
        let t = m.tracks.entry(key).or_insert_with(|| TrackStat::new(track));
        t.ms += ms;
        seen(&mut t.first, &mut t.last, when.unix);
        if let Some((key, artist)) = album_key(track) {
            let a = m.albums.entry(key).or_insert_with(|| AlbumStat {
                name: track.album.clone().unwrap_or_default().trim().to_string(),
                artist,
                ..Default::default()
            });
            a.ms += ms;
            if a.cover.is_none() {
                a.cover = track.cover_url.clone();
            }
        }
        *m.sources.entry(source_key(track)).or_default() += ms;
        m.trim();
        self.prune();
    }

    /// A song counted as listened (past the listening threshold).
    pub fn add_play(&mut self, track: &Track, when: When) {
        let key = dedupe::track_key(track);
        self.timeline.insert(0, (when.unix, when.month().to_owned(), key.clone()));
        self.timeline.truncate(500);
        let m = self.month_mut(&when);
        m.plays += 1;
        for (key, name) in crate::taste::credited_named(&track.artist).into_iter().take(3) {
            let e = m.artists.entry(key).or_insert_with(|| (name, ArtistStat::default()));
            e.1.plays += 1;
            seen(&mut e.1.first, &mut e.1.last, when.unix);
        }
        let t = m.tracks.entry(key).or_insert_with(|| TrackStat::new(track));
        t.plays += 1;
        seen(&mut t.first, &mut t.last, when.unix);
        if let Some((key, artist)) = album_key(track) {
            m.albums
                .entry(key)
                .or_insert_with(|| AlbumStat {
                    name: track.album.clone().unwrap_or_default().trim().to_string(),
                    artist,
                    cover: track.cover_url.clone(),
                    ..Default::default()
                })
                .plays += 1;
        }
        m.trim();
    }

    /// `ms` in a Jam with `people` (@handle, picture sha) while music played.
    pub fn add_jam_time(&mut self, ms: u64, people: &[(String, Option<String>)], when: When) {
        if ms == 0 || people.is_empty() {
            return;
        }
        let m = self.month_mut(&when);
        if m.device.is_none() {
            m.device = Some(DeviceInfo::this());
        }
        m.jam_ms += ms;
        for (handle, avatar) in people {
            let p = m.jam_people.entry(handle.clone()).or_default();
            p.ms += ms;
            if avatar.is_some() {
                p.avatar = avatar.clone();
            }
        }
        m.trim();
        self.prune();
    }

    /// A song skipped within 30 s (the song is counted only if it was
    /// already in this month's list, so skips alone never fill it).
    pub fn add_skip(&mut self, track: Option<&Track>, when: When) {
        let m = self.month_mut(&when);
        m.skips += 1;
        if let Some(t) = track.and_then(|t| m.tracks.get_mut(&dedupe::track_key(t))) {
            t.skips += 1;
        }
    }

    fn prune(&mut self) {
        while self.months.len() > KEEP_MONTHS {
            let first = self.months.keys().next().cloned();
            if let Some(k) = first {
                self.months.remove(&k);
            }
        }
    }

    /// Everything of `range` from every device, added up.
    pub fn summary(&self, range: Range, now: When) -> MonthStats {
        let cur = now.month().to_string();
        let last = previous_month(&cur);
        let year = &cur[..4];
        let wanted = |month: &str| match range {
            Range::ThisMonth => month == cur,
            Range::LastMonth => month == last,
            Range::Year => month.starts_with(year),
            Range::All => true,
        };
        let mut out = MonthStats::default();
        for (m, s) in &self.months {
            if wanted(m) {
                out.add(s);
            }
        }
        for (k, s) in &self.remote {
            let month = k.rsplit(':').next().unwrap_or("");
            if wanted(month) {
                out.add(s);
            }
        }
        out
    }

    /// Everything of one year (`"2026"`) from every device, added up.
    pub fn year(&self, year: &str) -> MonthStats {
        let mut out = MonthStats::default();
        let months = self.months.iter().map(|(m, s)| (m.as_str(), s));
        let remote = self.remote.iter().map(|(k, s)| (k.rsplit(':').next().unwrap_or(""), s));
        for (m, s) in months.chain(remote) {
            if m.starts_with(year) {
                out.add(s);
            }
        }
        out
    }

    /// Years with listening time, newest first.
    pub fn years(&self) -> Vec<String> {
        let mut ys: Vec<String> = self.by_month().into_iter().filter(|(_, ms)| *ms > 0).filter_map(|(m, _)| m.get(..4).map(str::to_string)).collect();
        ys.dedup();
        ys.reverse();
        ys
    }

    /// Listening per device for months starting with `prefix` (`"2026"`,
    /// `"2026-10"`, `""` = all), most listened first.
    pub fn by_device(&self, prefix: &str) -> Vec<DeviceUse> {
        let mut out: BTreeMap<String, DeviceUse> = BTreeMap::new();
        let own = self.months.iter().map(|(m, s)| ("this", m.as_str(), s));
        let remote = self.remote.iter().filter_map(|(k, s)| k.rsplit_once(':').map(|(d, m)| (d, m, s)));
        for (id, month, s) in own.chain(remote) {
            if !month.starts_with(prefix) {
                continue;
            }
            let e = out.entry(id.to_string()).or_insert_with(|| DeviceUse { id: id.to_string(), device: None, stats: MonthStats::default() });
            e.stats.add(s);
            if s.device.is_some() {
                e.device = s.device.clone();
            }
        }
        let mut v: Vec<DeviceUse> = out.into_values().collect();
        v.sort_by(|a, b| b.stats.ms.cmp(&a.stats.ms));
        v
    }

    /// Listening time per month (oldest first), all devices.
    pub fn by_month(&self) -> Vec<(String, u64)> {
        let mut m: BTreeMap<String, u64> = BTreeMap::new();
        for (k, s) in &self.months {
            *m.entry(k.clone()).or_default() += s.ms;
        }
        for (k, s) in &self.remote {
            *m.entry(k.rsplit(':').next().unwrap_or("").to_string()).or_default() += s.ms;
        }
        m.into_iter().filter(|(k, _)| k.len() == 7).collect()
    }

    /// Songs played late at night on this device (local hours 22 to 4, like
    /// the night period in Taste), newest first, each song once.
    pub fn night_tracks(&self, limit: usize) -> Vec<&Track> {
        use chrono::{Local, TimeZone, Timelike};
        let mut seen = std::collections::HashSet::new();
        self.timeline
            .iter()
            .filter(|(at, _, _)| {
                let at = i64::try_from(*at).ok().and_then(|at| Local.timestamp_opt(at, 0).single());
                at.is_some_and(|t| t.hour() >= 22 || t.hour() <= 4)
            })
            .filter_map(|(_, month, key)| {
                let song = self.months.get(month)?.tracks.get(key)?;
                seen.insert(key.as_str()).then_some(&song.track)
            })
            .take(limit)
            .collect()
    }

    /// This device's months as sync items: (key, value).
    pub fn sync_items(&self, device: &str) -> Vec<(String, serde_json::Value)> {
        self.months.iter().map(|(m, s)| (format!("{device}:{m}"), serde_json::to_value(s).unwrap_or_default())).collect()
    }

    /// A month synced from the account. Our own device's months are ours.
    pub fn apply_remote(&mut self, device: &str, key: &str, value: Option<&serde_json::Value>) -> bool {
        if key.starts_with(&format!("{device}:")) {
            return false;
        }
        match value.and_then(|v| serde_json::from_value::<MonthStats>(v.clone()).ok()) {
            Some(s) => {
                let changed = self.remote.get(key) != Some(&s);
                self.remote.insert(key.to_string(), s);
                changed
            }
            None => self.remote.remove(key).is_some(),
        }
    }
}

/// `"2026-01"` -> `"2025-12"`.
fn previous_month(m: &str) -> String {
    let y: i32 = m.get(..4).and_then(|s| s.parse().ok()).unwrap_or(1970);
    let mo: i32 = m.get(5..7).and_then(|s| s.parse().ok()).unwrap_or(1);
    if mo <= 1 {
        format!("{:04}-12", y - 1)
    } else {
        format!("{:04}-{:02}", y, mo - 1)
    }
}

/// Top `n` entries by listening time.
pub fn top_artists(s: &MonthStats, n: usize) -> Vec<(String, ArtistStat)> {
    let mut v: Vec<(String, ArtistStat)> = s.artists.values().cloned().collect();
    v.sort_by(|a, b| b.1.ms.cmp(&a.1.ms).then(b.1.plays.cmp(&a.1.plays)));
    // Statistics written by earlier versions stored the track's primary artist
    // as the display name of every credited artist, so one name could appear
    // more than once. Keep the first (biggest) entry per name.
    let mut seen = std::collections::HashSet::new();
    v.retain(|(name, _)| seen.insert(name.trim().to_lowercase()));
    v.truncate(n);
    v
}

/// The people most time was spent with in Jams.
pub fn top_jam_people(s: &MonthStats, n: usize) -> Vec<(String, JamPerson)> {
    let mut v: Vec<(String, JamPerson)> = s.jam_people.iter().map(|(k, p)| (k.clone(), p.clone())).collect();
    v.sort_by(|a, b| b.1.ms.cmp(&a.1.ms).then(a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

pub fn top_tracks(s: &MonthStats, n: usize) -> Vec<TrackStat> {
    let mut v: Vec<TrackStat> = s.tracks.values().cloned().collect();
    v.sort_by(|a, b| b.ms.cmp(&a.ms).then(b.plays.cmp(&a.plays)));
    v.truncate(n);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe::test_track;
    use glyph_protocol::ProviderId;

    fn when(month: &str, hour: u8) -> When {
        let mut m = [0u8; 7];
        m.copy_from_slice(month.as_bytes());
        When { month: m, hour, weekday: 2, day: 15, unix: 1_000 + hour as u64 }
    }

    #[test]
    fn summaries_years_months_and_device_totals() {
        let a = test_track(ProviderId::Audius, "1", "Song A", "Artist A", None);
        let b = test_track(ProviderId::Audius, "2", "Song B", "Artist B & Artist A", None);
        let mut s = Stats::default();
        s.add_time(&a, 60_000, when("2025-12", 20));
        s.add_time(&a, 60_000, when("2026-10", 20));
        s.add_time(&b, 30_000, when("2026-10", 21));
        s.add_play(&a, when("2026-10", 20));
        s.add_time(&a, 10_000, when("2026-09", 8));
        assert_eq!((s.year("2026").ms, s.year("2025").ms), (100_000, 60_000));
        assert_eq!(s.years(), vec!["2026".to_string(), "2025".to_string()]);
        assert_eq!((previous_month("2026-01"), previous_month("2026-10")), ("2025-12".into(), "2026-09".into()));

        let oct = s.summary(Range::ThisMonth, when("2026-10", 0));
        assert_eq!((oct.ms, oct.plays, oct.hours[20]), (90_000, 1, 60_000));
        let top = top_artists(&oct, 5);
        assert_eq!((top[0].0.as_str(), top[0].1.ms), ("Artist A", 90_000));
        assert_eq!(s.summary(Range::LastMonth, when("2026-10", 0)).ms, 10_000);
        assert_eq!(s.summary(Range::All, when("2026-10", 0)).ms, 160_000);

        let items = s.sync_items("dev1");
        let mut other = Stats::default();
        for (k, v) in &items {
            assert!(other.apply_remote("dev2", k, Some(v)));
        }
        assert!(!other.apply_remote("dev1", &items[0].0, Some(&items[0].1)));
        other.add_time(&a, 5_000, when("2026-10", 9));
        assert_eq!(other.summary(Range::ThisMonth, when("2026-10", 0)).ms, 95_000);
        assert_eq!(other.summary(Range::Year, when("2026-10", 0)).ms, 105_000);
        assert_eq!(
            other.by_month(),
            vec![("2025-12".to_string(), 60_000), ("2026-09".to_string(), 10_000), ("2026-10".to_string(), 95_000)]
        );
    }

    #[test]
    fn keeps_albums_sources_skips_and_first_last() {
        let mut t = test_track(ProviderId::Audius, "1", "Song", "Artist", None);
        t.album = Some("Album".into());
        let mut s = Stats::default();
        s.add_time(&t, 60_000, when("2026-10", 8));
        s.add_play(&t, when("2026-10", 9));
        s.add_time(&t, 10_000, when("2026-10", 20));
        s.add_skip(Some(&t), when("2026-10", 21));
        let m = s.summary(Range::ThisMonth, when("2026-10", 0));
        let ts = top_tracks(&m, 1).remove(0);
        assert_eq!((ts.plays, ts.skips, ts.first, ts.last), (1, 1, 1_008, 1_020));
        let a = m.albums.values().next().unwrap();
        assert_eq!((a.name.as_str(), a.ms, a.plays), ("Album", 70_000, 1));
        assert_eq!(m.sources.get("audius"), Some(&70_000));
        assert_eq!(m.skips, 1);
    }

    #[test]
    fn splits_listening_by_device() {
        let t = test_track(ProviderId::Audius, "1", "Song", "Artist", None);
        let mut phone = Stats::default();
        phone.add_time(&t, 50_000, when("2026-10", 8));
        phone.months.get_mut("2026-10").unwrap().device = Some(DeviceInfo { kind: "phone".into(), platform: "android".into(), name: "P".into() });
        let mut s = Stats::default();
        s.add_time(&t, 20_000, when("2026-10", 20));
        for (k, v) in phone.sync_items("dev2") {
            s.apply_remote("dev1", &k, Some(&v));
        }
        let d = s.by_device("2026");
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].id.as_str(), d[0].stats.ms, d[0].stats.hours[8]), ("dev2", 50_000, 50_000));
        assert_eq!(d[0].device.as_ref().unwrap().kind, "phone");
        assert_eq!((d[1].id.as_str(), d[1].stats.ms), ("this", 20_000));
        assert!(s.by_device("2025").is_empty());
    }

    #[test]
    fn top_artists_split_features_and_dedupe_old_data() {
        let t = test_track(ProviderId::Deezer, "1", "Song", "Petit Biscuit feat. XYLO", None);
        let mut s = Stats::default();
        s.add_time(&t, 60_000, when("2026-11", 12));
        s.add_play(&t, when("2026-11", 12));
        let top = top_artists(&s.summary(Range::ThisMonth, when("2026-11", 0)), 10);
        let names: Vec<&str> = top.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["Petit Biscuit", "XYLO"]);

        let mut old = MonthStats::default();
        old.artists.insert("a".into(), ("A".into(), ArtistStat { ms: 90_000, plays: 3, ..Default::default() }));
        old.artists.insert("b".into(), ("A".into(), ArtistStat { ms: 30_000, plays: 1, ..Default::default() }));
        old.artists.insert("c".into(), ("C".into(), ArtistStat { ms: 10_000, plays: 1, ..Default::default() }));
        let deduped = top_artists(&old, 10);
        assert_eq!(deduped.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), vec!["A", "C"]);
        assert_eq!(deduped[0].1.ms, 90_000);
    }
}

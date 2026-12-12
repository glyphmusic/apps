//! Play queue: "play next", "add to queue", reorder, remove, shuffle, repeat.
//!
//! Two parts, like a streaming app's queue:
//! * the *context*: the list playback started from (album, playlist, search
//!   results). `base` holds its tracks in their original order, `order` is the
//!   play order (indices into `base`; identity when shuffle is off), `pos` the
//!   position of the context's current track inside `order`.
//! * `manual`: songs the user queued by hand ("Up next"). They play before the
//!   rest of the context, in the order they were added, and survive starting
//!   another list. While one of them plays, `manual_current` holds it and
//!   `pos` still points at the context track that played before it.
//!
//! Indices in [`Queue::upcoming`] (and everything taking an "upcoming index")
//! count the manual songs first, then the context.

use glyph_protocol::Track;
use rand::seq::SliceRandom;
use rand::Rng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

/// How shuffle picks the play order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShuffleMode {
    /// Feels random: songs of one artist are spread over the whole list and
    /// songs played lately come last (the "dithering" approach Spotify
    /// described in 2014: true randomness clusters, and clusters feel wrong).
    #[default]
    Smart,
    /// Every order is equally likely (Fisher-Yates).
    Random,
}

/// Serializable queue snapshot for saving and restoring playback across restarts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueSnapshot {
    pub base: Vec<Track>,
    pub order: Vec<usize>,
    pub pos: Option<usize>,
    pub shuffle: bool,
    pub shuffle_mode: ShuffleMode,
    pub repeat: RepeatMode,
    pub manual: Vec<Track>,
    pub manual_current: Option<Track>,
    pub recent: Vec<String>,
    pub next_round: Option<Vec<usize>>,
}

impl QueueSnapshot {
    pub fn is_empty(&self) -> bool {
        self.base.is_empty() && self.manual.is_empty() && self.manual_current.is_none()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Queue {
    base: Vec<Track>,
    order: Vec<usize>,
    pos: Option<usize>,
    shuffle: bool,
    shuffle_mode: ShuffleMode,
    repeat: RepeatMode,
    manual: Vec<Track>,
    manual_current: Option<Track>,
    /// Song keys played lately (smart shuffle puts them last).
    recent: Vec<String>,
    /// Repeat all with shuffle: the order of the next round, dealt while
    /// the last song of this one plays (see `prepare_round`).
    next_round: Option<Vec<usize>>,
}

impl Queue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the context with `tracks`, start at `index`. Songs queued by
    /// hand stay queued.
    pub fn set(&mut self, tracks: Vec<Track>, index: usize) {
        self.base = tracks;
        self.order = (0..self.base.len()).collect();
        self.manual_current = None;
        if self.base.is_empty() {
            self.pos = None;
            return;
        }
        let index = index.min(self.base.len() - 1);
        if self.shuffle {
            let rest: Vec<usize> = (0..self.base.len()).filter(|i| *i != index).collect();
            let rest = self.shuffled(rest);
            self.order = std::iter::once(index).chain(rest).collect();
            self.pos = Some(0);
        } else {
            self.pos = Some(index);
        }
        self.prepare_round();
    }

    /// Replace the context with `tracks`, shuffle on, every song dealt
    /// (the first one too). Returns the song to start with.
    pub fn set_shuffled(&mut self, tracks: Vec<Track>) -> Option<&Track> {
        self.shuffle = true;
        self.base = tracks;
        self.manual_current = None;
        let all: Vec<usize> = (0..self.base.len()).collect();
        self.order = self.shuffled(all);
        self.pos = (!self.base.is_empty()).then_some(0);
        self.current()
    }

    /// Shows someone else's queue (a jam guest follows the host's): `manual`
    /// as "Up next", then `after`, nothing current. Going on from here plays
    /// them in this order.
    pub fn mirror(&mut self, manual: Vec<Track>, after: Vec<Track>) {
        self.manual = manual;
        self.manual_current = None;
        self.order = (0..after.len()).collect();
        self.base = after;
        self.pos = None;
    }

    /// Context and hand-queued songs both emptied.
    pub fn clear(&mut self) {
        self.base.clear();
        self.order.clear();
        self.pos = None;
        self.manual.clear();
        self.manual_current = None;
    }

    /// Drops only the hand-queued ("Up next") songs, keeping the current track and context.
    pub fn clear_manual(&mut self) {
        self.manual.clear();
    }

    /// Keep history and the current song, even if a manual song is playing.
    /// Compact in one pass so clearing a large playlist is linear.
    pub fn clear_upcoming(&mut self) {
        self.manual.clear();
        self.order.truncate(self.upcoming_start());
        let mut remap = vec![None; self.base.len()];
        for &i in &self.order {
            remap[i] = Some(0);
        }
        let mut next = 0;
        self.base = std::mem::take(&mut self.base).into_iter().enumerate().filter_map(|(i, t)| {
            let slot = remap[i].as_mut()?;
            *slot = next;
            next += 1;
            Some(t)
        }).collect();
        for i in &mut self.order {
            *i = remap[*i].unwrap();
        }
        self.next_round = None;
        self.prepare_round();
    }

    /// Replace only selected automatic slots. A manual song dragged into
    /// the context keeps its position, as do the current song and history.
    pub fn replace_suggestions(&mut self, positions: &[usize], tracks: Vec<Track>) {
        let start = self.upcoming_start();
        let count = tracks.len().min(positions.len());
        for (&pos, t) in positions.iter().zip(tracks) {
            if let Some(&i) = self.order.get(start + pos) {
                self.base[i] = t;
            }
        }
        for &pos in positions[count..].iter().rev() {
            self.take_context(pos);
        }
        self.next_round = None;
        self.prepare_round();
    }

    /// Songs in the context (the list playback started from).
    pub fn len(&self) -> usize {
        self.base.len()
    }

    pub fn is_empty(&self) -> bool {
        self.base.is_empty() && self.manual.is_empty() && self.manual_current.is_none()
    }

    pub fn current(&self) -> Option<&Track> {
        if let Some(t) = &self.manual_current {
            return Some(t);
        }
        self.pos.map(|p| &self.base[self.order[p]])
    }

    /// The current song was queued by hand (not part of the context).
    pub fn current_is_manual(&self) -> bool {
        self.manual_current.is_some()
    }

    /// Already played context tracks (oldest first) in play order.
    pub fn history(&self) -> Vec<&Track> {
        let end = match (self.pos, &self.manual_current) {
            (Some(p), Some(_)) => p + 1,
            (Some(p), None) => p,
            (None, _) => 0,
        };
        self.order[..end].iter().map(|&i| &self.base[i]).collect()
    }

    fn upcoming_start(&self) -> usize {
        self.pos.map(|p| p + 1).unwrap_or(0)
    }

    /// Songs queued by hand that are still to come ("Up next").
    pub fn manual_len(&self) -> usize {
        self.manual.len()
    }

    /// Upcoming tracks in play order: the hand-queued songs, then the rest
    /// of the context (respects shuffle).
    pub fn upcoming(&self) -> Vec<&Track> {
        self.upcoming_iter().collect()
    }

    /// The upcoming count and a lazy preview share the same play order.
    pub fn upcoming_len(&self) -> usize {
        self.manual.len() + (self.order.len() - self.upcoming_start())
    }

    pub fn upcoming_iter(&self) -> impl Iterator<Item = &Track> {
        self.manual.iter().chain(self.order[self.upcoming_start()..].iter().map(|&i| &self.base[i]))
    }

    /// Next in the context only (without the hand-queued songs).
    pub fn upcoming_context(&self) -> Vec<&Track> {
        self.order[self.upcoming_start()..].iter().map(|&i| &self.base[i]).collect()
    }

    fn insert_base(&mut self, at: usize, track: Track) -> usize {
        let at = at.min(self.base.len());
        self.base.insert(at, track);
        for o in &mut self.order {
            if *o >= at {
                *o += 1;
            }
        }
        at
    }

    /// Adds songs to the end of the context, after everything still to come
    /// (radio going on after a list ended). History stays as it is.
    pub fn append(&mut self, tracks: Vec<Track>) {
        let start = self.base.len();
        self.base.extend(tracks);
        self.order.extend(start..self.base.len());
    }

    /// Plays right after the current song (first of "Up next").
    pub fn play_next(&mut self, track: Track) {
        self.manual.insert(0, track);
    }

    /// Adds to the end of "Up next" (still before the rest of the context).
    pub fn push(&mut self, track: Track) {
        self.manual.push(track);
    }

    /// Removes context entry `ci` (index into the context's upcoming part).
    fn take_context(&mut self, ci: usize) -> Option<Track> {
        let at = self.upcoming_start() + ci;
        if at >= self.order.len() {
            return None;
        }
        let bi = self.order.remove(at);
        let t = self.base.remove(bi);
        for o in &mut self.order {
            if *o > bi {
                *o -= 1;
            }
        }
        Some(t)
    }

    /// Inserts `track` at context upcoming index `ci`.
    fn put_context(&mut self, ci: usize, track: Track) {
        let start = self.upcoming_start();
        let bi = self.insert_base(self.base.len(), track);
        let at = (start + ci).min(self.order.len());
        self.order.insert(at, bi);
    }

    /// Indices into `upcoming()`. A song may move between "Up next" and the
    /// context.
    pub fn move_item(&mut self, from: usize, to: usize) {
        let total = self.manual.len() + self.order.len().saturating_sub(self.upcoming_start());
        if from >= total || total == 0 {
            return;
        }
        let to = to.min(total - 1);
        if from == to {
            return;
        }
        let was_manual = from < self.manual.len();
        let item = if was_manual { Some(self.manual.remove(from)) } else { self.take_context(from - self.manual.len()) };
        let Some(item) = item else { return };
        // Right on the border between the parts the song stays where it was.
        let m = self.manual.len();
        if to < m || (to == m && was_manual) {
            self.manual.insert(to.min(m), item);
        } else {
            self.put_context(to - m, item);
        }
    }

    pub fn remove(&mut self, upcoming_index: usize) {
        if upcoming_index < self.manual.len() {
            self.manual.remove(upcoming_index);
        } else {
            self.take_context(upcoming_index - self.manual.len());
        }
    }

    /// Next context position (wraps with repeat).
    fn next_ctx_pos(&self) -> Option<usize> {
        if self.order.is_empty() {
            return None;
        }
        let next = self.upcoming_start();
        if next < self.order.len() {
            Some(next)
        } else if self.repeat == RepeatMode::All || (self.repeat == RepeatMode::One && self.pos.is_some()) {
            Some(0)
        } else {
            None
        }
    }

    fn advance(&mut self) -> Option<&Track> {
        if !self.manual.is_empty() {
            self.manual_current = Some(self.manual.remove(0));
            return self.manual_current.as_ref();
        }
        let p = self.next_ctx_pos()?;
        if self.upcoming_start() >= self.order.len() {
            // Repeat all wraps: the next round's order, when one was dealt.
            if let Some(round) = self.next_round.take().filter(|r| r.len() == self.order.len()) {
                self.order = round;
            }
        }
        self.manual_current = None;
        self.pos = Some(p);
        self.prepare_round();
        self.current()
    }

    /// Repeat all with shuffle, on the last song of a round: deals the next
    /// round now (a new order, not opened by the song that ends this one),
    /// so [`Queue::peek_next`] already knows its first song.
    fn prepare_round(&mut self) {
        let last_song = self.pos.is_some_and(|p| p + 1 >= self.order.len());
        if !(self.shuffle && self.repeat == RepeatMode::All && last_song && self.order.len() > 1) {
            self.next_round = None;
            return;
        }
        if self.next_round.as_ref().is_some_and(|r| r.len() == self.order.len()) {
            return;
        }
        let ending = self.pos.map(|p| self.order[p]);
        let mut round = self.shuffled((0..self.base.len()).collect());
        if round.first().copied() == ending {
            round.rotate_left(1);
        }
        self.next_round = Some(round);
    }

    /// Context index of the song after the current one in play order (the
    /// next round's first when repeat all wraps).
    fn next_ctx_index(&self) -> Option<usize> {
        let p = self.next_ctx_pos()?;
        let wraps = self.upcoming_start() >= self.order.len();
        Some(match &self.next_round {
            Some(r) if wraps && r.len() == self.order.len() => r[0],
            _ => self.order[p],
        })
    }

    /// Advance (auto-next or user). Honors repeat; `None` = queue finished
    /// (UI may then start radio). With `RepeatMode::One` this replays the
    /// current track, use [`Queue::skip_next`] for the user's "next" button.
    pub fn next(&mut self) -> Option<&Track> {
        if self.repeat == RepeatMode::One && self.current().is_some() {
            return self.current();
        }
        self.advance()
    }

    /// User-initiated skip: like `next()` but `RepeatMode::One` does not pin
    /// the current track.
    pub fn skip_next(&mut self) -> Option<&Track> {
        self.advance()
    }

    /// Previous track; at the very start returns the current track (restart),
    /// or wraps to the last one with `RepeatMode::All`. Leaving a hand-queued
    /// song puts it back at the front of "Up next".
    pub fn previous(&mut self) -> Option<&Track> {
        if let Some(t) = self.manual_current.take() {
            self.manual.insert(0, t);
            if self.pos.is_none() {
                // Nothing played before it: stay on it.
                self.manual_current = Some(self.manual.remove(0));
            }
            return self.current();
        }
        let p = self.pos?;
        if p > 0 {
            self.pos = Some(p - 1);
        } else if self.repeat == RepeatMode::All && self.order.len() > 1 {
            self.pos = Some(self.order.len() - 1);
        }
        self.prepare_round();
        self.current()
    }

    pub fn peek_next(&self) -> Option<&Track> {
        if self.repeat == RepeatMode::One && self.current().is_some() {
            return self.current();
        }
        if let Some(t) = self.manual.first() {
            return Some(t);
        }
        self.next_ctx_index().map(|i| &self.base[i])
    }

    /// Jump to an entry of `upcoming()`; it becomes the current track. A
    /// hand-queued song drops the ones queued before it; a context song keeps
    /// "Up next" (it plays after the picked song).
    pub fn jump_to_upcoming(&mut self, upcoming_index: usize) -> Option<&Track> {
        let m = self.manual.len();
        if upcoming_index < m {
            self.manual.drain(..upcoming_index);
            self.manual_current = Some(self.manual.remove(0));
            return self.manual_current.as_ref();
        }
        let at = self.upcoming_start() + (upcoming_index - m);
        if at >= self.order.len() {
            return None;
        }
        self.manual_current = None;
        self.pos = Some(at);
        self.prepare_round();
        self.current()
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn shuffle_mode(&self) -> ShuffleMode {
        self.shuffle_mode
    }

    pub fn set_shuffle_mode(&mut self, mode: ShuffleMode) {
        if self.shuffle_mode == mode {
            return;
        }
        self.shuffle_mode = mode;
        if self.shuffle {
            // Re-deal what is still to come with the new mode.
            let start = self.upcoming_start().min(self.order.len());
            let rest = self.order.split_off(start);
            let rest = self.shuffled(rest);
            self.order.extend(rest);
        }
    }

    /// Song keys played lately; smart shuffle deals them last.
    pub fn set_recent(&mut self, keys: Vec<String>) {
        self.recent = keys;
    }

    /// `idx` (indices into `base`) in shuffled order.
    fn shuffled(&self, mut idx: Vec<usize>) -> Vec<usize> {
        let mut rng = rand::thread_rng();
        match self.shuffle_mode {
            ShuffleMode::Random => {
                idx.shuffle(&mut rng);
                idx
            }
            ShuffleMode::Smart => smart_shuffle(&self.base, idx, &self.recent, &mut rng),
        }
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        if self.order.is_empty() {
            return;
        }
        match self.pos {
            Some(p) => {
                let cur = self.order[p];
                if on {
                    // Keep history and current, shuffle what is still to come.
                    let rest = self.order.split_off(p + 1);
                    let rest = self.shuffled(rest);
                    self.order.extend(rest);
                } else {
                    self.order = (0..self.base.len()).collect();
                    self.pos = Some(cur);
                }
            }
            None => {
                if on {
                    let all = std::mem::take(&mut self.order);
                    self.order = self.shuffled(all);
                } else {
                    self.order = (0..self.base.len()).collect();
                }
            }
        }
        self.prepare_round();
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
        self.prepare_round();
    }

    pub fn snapshot(&self) -> QueueSnapshot {
        QueueSnapshot {
            base: self.base.clone(),
            order: self.order.clone(),
            pos: self.pos,
            shuffle: self.shuffle,
            shuffle_mode: self.shuffle_mode,
            repeat: self.repeat,
            manual: self.manual.clone(),
            manual_current: self.manual_current.clone(),
            recent: self.recent.clone(),
            next_round: self.next_round.clone(),
        }
    }

    /// Restores a saved queue snapshot, validating all indices so a corrupt
    /// file can never cause out-of-bounds panics.
    pub fn restore(&mut self, snap: QueueSnapshot) {
        let n = snap.base.len();
        let valid_perm = |v: &[usize]| -> bool {
            if v.len() != n {
                return false;
            }
            let mut seen = vec![false; n];
            for &i in v {
                if i >= n || seen[i] {
                    return false;
                }
                seen[i] = true;
            }
            true
        };
        let order_ok = valid_perm(&snap.order);
        let order = if order_ok { snap.order } else { (0..n).collect() };
        let pos = if order_ok {
            snap.pos.filter(|&p| p < order.len())
        } else {
            (!snap.base.is_empty()).then_some(0)
        };
        let next_round = snap.next_round.filter(|r| valid_perm(r));
        self.base = snap.base;
        self.order = order;
        self.pos = pos;
        self.shuffle = snap.shuffle;
        self.shuffle_mode = snap.shuffle_mode;
        self.repeat = snap.repeat;
        self.manual = snap.manual;
        self.manual_current = snap.manual_current;
        self.recent = snap.recent;
        self.next_round = next_round;
        self.prepare_round();
    }
}

/// Spreads songs of each artist evenly over the list: every artist's songs get
/// evenly spaced slots with a random start and a little jitter, then all
/// slots are sorted. Recently played songs and exact duplicates are pushed
/// towards the end so they do not come right back.
fn smart_shuffle(base: &[Track], idx: Vec<usize>, recent: &[String], rng: &mut impl Rng) -> Vec<usize> {
    use std::collections::HashMap;
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for i in idx {
        let a = crate::dedupe::primary_artist(&base[i].artist).to_lowercase();
        groups.entry(a).or_default().push(i);
    }
    let recent: std::collections::HashSet<&str> = recent.iter().map(String::as_str).collect();
    let mut slots: Vec<(f32, usize)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = Default::default();
    // Sorted for a deterministic walk; the randomness comes from `rng`.
    let mut groups: Vec<(String, Vec<usize>)> = groups.into_iter().collect();
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, mut g) in groups {
        g.shuffle(rng);
        let n = g.len() as f32;
        let gap = 1.0 / n;
        let start = rng.gen_range(0.0..gap);
        for (k, i) in g.into_iter().enumerate() {
            let jitter = rng.gen_range(-0.1..0.1) * gap;
            let mut at = start + k as f32 * gap + jitter;
            let key = crate::dedupe::track_key(&base[i]);
            // Slots spread over -0.1..1.1 (jitter), so the offsets must clear that range.
            if recent.contains(key.as_str()) {
                at += 2.0;
            }
            if !seen.insert(key) {
                // The same song twice in one list: the copy goes last.
                at += 4.0;
            }
            slots.push((at, i));
        }
    }
    slots.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    // Choose between nearby slots for gentler transitions. Only swap
    // within the same recency tier, without introducing artist runs.
    let artists: Vec<_> = base.iter().map(|t| crate::dedupe::primary_artist(&t.artist).to_lowercase()).collect();
    let moods: Vec<_> = artists.iter().map(|a| {
        glyph_protocol::taste::builtin_artist_genres(a).unwrap_or_default().iter()
            .flat_map(|g| glyph_protocol::taste::genre_default_moods(g).iter().copied())
            .collect::<Vec<_>>()
    }).collect();
    for i in 1..slots.len() {
        let prev = slots[i - 1].1;
        let fit = |idx: usize| {
            let mood = moods[prev].iter().any(|m| moods[idx].contains(m));
            crate::sound::similarity(&base[prev], &base[idx]).unwrap_or(0.5)
                + if mood { 0.35 } else { 0.0 }
        };
        let mut best = i;
        let mut score = fit(slots[i].1);
        for j in i + 1..(i + 4).min(slots.len()) {
            if slots[j].0 - slots[i].0 > 0.85 {
                break;
            }
            let a = slots[i].1;
            let b = slots[j].1;
            if artists[a] == artists[b] || artists[b] == artists[prev]
                || (j > i + 1 && (artists[b] == artists[slots[i + 1].1] || artists[a] == artists[slots[j - 1].1]))
                || (j + 1 < slots.len() && artists[a] == artists[slots[j + 1].1]) {
                continue;
            }
            let candidate = fit(b) - 0.07 * (j - i) as f32;
            if candidate > score {
                score = candidate;
                best = j;
            }
        }
        slots.swap(i, best);
    }
    slots.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe::test_track;
    use glyph_protocol::ProviderId;

    fn tr(n: &str) -> Track {
        test_track(ProviderId::Audius, n, n, "a", None)
    }

    fn q(names: &[&str], idx: usize) -> Queue {
        let mut q = Queue::new();
        q.set(names.iter().map(|n| tr(n)).collect(), idx);
        q
    }

    fn names(v: Vec<&Track>) -> Vec<String> {
        v.into_iter().map(|t| t.id.clone()).collect()
    }

    #[test]
    fn mirror_shows_a_queue_in_order() {
        let mut q = q(&["x", "y"], 0);
        q.push(tr("m"));
        q.mirror(vec![tr("a"), tr("b")], vec![tr("c")]);
        assert!(q.current().is_none());
        assert_eq!(q.manual_len(), 2);
        assert_eq!(names(q.upcoming()), ["a", "b", "c"]);
        assert_eq!(q.peek_next().unwrap().id, "a");
        assert_eq!(q.next().unwrap().id, "a");
        assert_eq!(names(q.upcoming()), ["b", "c"]);
        q.mirror(vec![], vec![]);
        assert!(q.next().is_none());
    }

    #[test]
    fn playback_progression_empty_push_and_repeat_modes() {
        let mut empty = Queue::new();
        assert!(empty.current().is_none() && empty.next().is_none());
        empty.push(tr("a"));
        assert_eq!(names(empty.upcoming()), ["a"]);
        assert_eq!(empty.next().unwrap().id, "a");
        assert!(empty.upcoming().is_empty());
        assert_eq!(empty.previous().unwrap().id, "a");

        let mut q1 = q(&["a", "b", "c"], 0);
        assert_eq!(q1.current().unwrap().id, "a");
        assert_eq!(names(q1.upcoming()), ["b", "c"]);
        assert_eq!(q1.peek_next().unwrap().id, "b");
        assert_eq!(q1.next().unwrap().id, "b");
        assert_eq!(q1.next().unwrap().id, "c");
        assert!(q1.peek_next().is_none() && q1.next().is_none());
        assert_eq!(q1.current().unwrap().id, "c");

        let mut all = q(&["a", "b"], 1);
        all.set_repeat(RepeatMode::All);
        assert_eq!(all.next().unwrap().id, "a");
        assert_eq!(all.previous().unwrap().id, "b");
        let mut one = q(&["a", "b"], 0);
        one.set_repeat(RepeatMode::One);
        assert_eq!(one.next().unwrap().id, "a");
        assert_eq!(one.skip_next().unwrap().id, "b");
    }

    #[test]
    fn manual_queue_append_and_context_changes() {
        let mut q1 = q(&["a", "b", "c"], 0);
        q1.push(tr("x"));
        q1.push(tr("y"));
        q1.play_next(tr("z"));
        assert_eq!(q1.manual_len(), 3);
        assert_eq!(names(q1.upcoming()), ["z", "x", "y", "b", "c"]);
        let mut drift = q1.clone();
        assert_eq!(drift.next().unwrap().id, "z");
        drift.replace_suggestions(&[0], vec![tr("alt")]);
        assert_eq!(names(drift.upcoming()), ["x", "y", "alt", "c"]);
        drift.clear_upcoming();
        assert_eq!(drift.current().unwrap().id, "z");
        assert_eq!(names(drift.history()), ["a"]);
        assert!(drift.upcoming().is_empty());
        assert_eq!(q1.next().unwrap().id, "z");
        assert!(q1.current_is_manual());
        assert_eq!(names(q1.upcoming()), ["x", "y", "b", "c"]);
        assert_eq!(q1.previous().unwrap().id, "a");
        assert_eq!(names(q1.upcoming()), ["z", "x", "y", "b", "c"]);
        assert_eq!(q1.next().unwrap().id, "z");
        assert_eq!(q1.next().unwrap().id, "x");
        assert_eq!(q1.next().unwrap().id, "y");
        assert_eq!(q1.next().unwrap().id, "b");
        assert!(!q1.current_is_manual());

        let mut q2 = q(&["a", "b"], 0);
        assert_eq!(q2.next().unwrap().id, "b");
        assert!(q2.peek_next().is_none());
        q2.append(vec![tr("r1"), tr("r2")]);
        assert_eq!(q2.skip_next().unwrap().id, "r1");
        assert_eq!(names(q2.history()), ["a", "b"]);
        assert_eq!(names(q2.upcoming()), ["r2"]);
        assert_eq!(q2.previous().unwrap().id, "b");

        let mut m = Queue::new();
        m.push(tr("x"));
        assert_eq!(m.next().unwrap().id, "x");
        assert!(m.peek_next().is_none());
        m.append(vec![tr("r")]);
        assert_eq!(m.skip_next().unwrap().id, "r");

        let mut keep = q(&["a", "b"], 0);
        keep.push(tr("x"));
        keep.set(vec![tr("c"), tr("d")], 0);
        assert_eq!(names(keep.upcoming()), ["x", "d"]);
    }

    #[test]
    fn repeat_all_reshuffles_every_round() {
        let all: Vec<&str> = vec!["a", "b", "c", "d", "e", "f", "g", "h"];
        let mut q = q(&all, 0);
        q.set_shuffle_mode(ShuffleMode::Random);
        q.set_shuffle(true);
        q.set_repeat(RepeatMode::All);
        let mut rounds: Vec<Vec<String>> = Vec::new();
        for _ in 0..6 {
            let mut round = vec![q.current().unwrap().id.clone()];
            for _ in 1..all.len() {
                round.push(q.next().unwrap().id.clone());
            }
            let last = round.last().cloned();
            let mut sorted = round.clone();
            sorted.sort();
            assert_eq!(sorted, all, "every song once per round");
            // Wraps into the next round, never with the song that just ended,
            // and with the song announced as next (gapless preload).
            let announced = q.peek_next().unwrap().id.clone();
            let first = q.next().unwrap().id.clone();
            assert_eq!(first, announced);
            assert_ne!(first, last.unwrap());
            rounds.push(round);
        }
        // Rounds 2.. start at the wrap; with 8! orders they are not all equal.
        assert!(rounds[1..].windows(2).any(|w| w[0] != w[1]));
    }

    #[test]
    fn move_remove_and_jump_across_sections() {
        let mut q1 = q(&["a", "b", "c"], 0);
        q1.push(tr("x"));
        q1.push(tr("z"));
        assert_eq!(names(q1.upcoming()), ["x", "z", "b", "c"]);
        q1.move_item(1, 0);
        assert_eq!(names(q1.upcoming()), ["z", "x", "b", "c"]);
        q1.move_item(3, 0);
        assert_eq!(names(q1.upcoming()), ["c", "z", "x", "b"]);
        assert_eq!(q1.manual_len(), 3);
        q1.move_item(0, 3);
        assert_eq!(names(q1.upcoming()), ["z", "x", "b", "c"]);
        assert_eq!(q1.manual_len(), 2);
        q1.remove(1);
        assert_eq!(names(q1.upcoming()), ["z", "b", "c"]);
        q1.remove(2);
        assert_eq!(names(q1.upcoming()), ["z", "b"]);
        assert_eq!(q1.len(), 2);

        let mut q2 = q(&["a", "b", "c", "d"], 0);
        assert_eq!(q2.jump_to_upcoming(1).unwrap().id, "c");
        assert_eq!(names(q2.upcoming()), ["d"]);
        assert!(q2.jump_to_upcoming(5).is_none());
        q2.push(tr("x"));
        q2.push(tr("y"));
        assert_eq!(q2.jump_to_upcoming(1).unwrap().id, "y");
        assert_eq!(names(q2.upcoming()), ["d"]);
        q2.push(tr("z"));
        assert_eq!(q2.jump_to_upcoming(1).unwrap().id, "d");
        assert_eq!(names(q2.upcoming()), ["z"]);
    }

    #[test]
    fn shuffle_preserves_current_and_tracks() {
        for mode in [ShuffleMode::Smart, ShuffleMode::Random] {
            let mut q = q(&["a", "b", "c", "d", "e", "f"], 2);
            q.set_shuffle_mode(mode);
            q.set_shuffle(true);
            assert_eq!(q.current().unwrap().id, "c");
            let mut up = names(q.upcoming());
            up.sort();
            assert_eq!(up, ["d", "e", "f"].map(String::from));
            q.set_shuffle(false);
            assert_eq!(q.current().unwrap().id, "c");
            assert_eq!(names(q.upcoming()), ["d", "e", "f"]);
            assert_eq!(names(q.history()), ["a", "b"]);
        }

        let mut q = Queue::new();
        q.set_shuffle(true);
        q.set(["a", "b", "c", "d"].iter().map(|n| tr(n)).collect(), 3);
        assert_eq!(q.current().unwrap().id, "d");
        assert_eq!(q.upcoming().len(), 3);
    }

    #[test]
    fn smart_shuffle_spreads_artists() {
        // 4 songs by A, 4 by B: a smart order never has 3 of one artist in a row.
        let base: Vec<Track> = (0..8)
            .map(|i| test_track(ProviderId::Audius, &format!("s{i}"), &format!("s{i}"), if i < 4 { "A" } else { "B" }, None))
            .collect();
        let mut rng = rand::thread_rng();
        for _ in 0..200 {
            let order = smart_shuffle(&base, (0..8).collect(), &[], &mut rng);
            assert_eq!(order.len(), 8);
            let artists: Vec<&str> = order.iter().map(|&i| base[i].artist.as_str()).collect();
            assert!(!artists.windows(3).any(|w| w[0] == w[1] && w[1] == w[2]), "{artists:?}");
        }
    }

    #[test]
    fn smart_shuffle_deals_recent_songs_last() {
        let base: Vec<Track> = ["a", "b", "c", "d"].iter().map(|n| test_track(ProviderId::Audius, n, n, n, None)).collect();
        let recent = vec![crate::dedupe::track_key(&base[0])];
        let mut rng = rand::thread_rng();
        for _ in 0..50 {
            let order = smart_shuffle(&base, (0..4).collect(), &recent, &mut rng);
            assert_eq!(*order.last().unwrap(), 0);
        }
    }
}

//! Track availability, background queue checks and offline transitions.

use super::{transient_net_error, Core};
use glyph_protocol::Track;
use serde_json::json;
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

impl Core {
    /// Marks `track` as unavailable locally (emitting an immediate UI update)
    /// and optionally reports it to the server so all users see it greyed out.
    pub fn mark_unavailable(&self, track: &Track, report_server: bool, reason: Option<&'static str>) {
        if self.backend().is_some_and(|b| b.has_local_file(track)) {
            return;
        }
        let key = glyph_core::dedupe::track_key(track);
        if key.is_empty() {
            return;
        }
        self.queue_checked_ok
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        self.remember_ui_key(track);
        let inserted = self
            .unavailable
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone());
        if inserted {
            self.emit("unavailable", json!({ "unavailable": self.to_ui_keys(&[key]), "available": [] }));
        }
        if report_server {
            if let Some(b) = self.backend() {
                b.report_track_unavailable(track.clone(), true, reason);
            }
        }
    }

    /// Clears the unavailable mark for `track` locally (emitting an immediate
    /// UI update) and tells the server when the track was previously marked
    /// unavailable so the revert propagates globally.
    pub fn clear_unavailable(&self, track: &Track, report_server: bool, reason: Option<&'static str>) {
        let key = glyph_core::dedupe::track_key(track);
        if key.is_empty() {
            return;
        }
        self.queue_checked_ok
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone(), Instant::now());
        let removed = self
            .unavailable
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        self.remember_ui_key(track);
        if removed {
            self.emit("unavailable", json!({ "unavailable": [], "available": self.to_ui_keys(&[key]) }));
            if report_server {
                if let Some(b) = self.backend() {
                    b.report_track_unavailable(track.clone(), false, reason);
                }
            }
        }
    }

    /// Snapshot of all locally known unavailable songs, as UI keys.
    pub fn unavailable_keys(&self) -> Vec<String> {
        let keys: Vec<String> = self
            .unavailable
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        self.to_ui_keys(&keys)
    }

    /// The UI's key for a song (see `trackKey` in `glyph-ui/src/lib/api/types.ts`).
    fn ui_key(t: &Track) -> String {
        glyph_core::dedupe::ui_track_key(t)
    }

    /// Remembers which UI key belongs to `t`'s `track_key`.
    fn remember_ui_key(&self, t: &Track) {
        let key = glyph_core::dedupe::track_key(t);
        if key.is_empty() {
            return;
        }
        let mut map = self.ui_keys.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 20_000 {
            map.clear();
        }
        map.entry(key).or_default().insert(Self::ui_key(t));
    }

    /// `track_key`s -> every UI key seen for them (plus the key itself).
    fn to_ui_keys(&self, keys: &[String]) -> Vec<String> {
        let map = self.ui_keys.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: HashSet<String> = HashSet::new();
        for k in keys {
            out.insert(k.clone());
            if let Some(ui) = map.get(k) {
                out.extend(ui.iter().cloned());
            }
        }
        out.into_iter().collect()
    }

    /// Batch-checks global unavailability for `tracks` against the server and
    /// merges the result with local state. Returns the unavailable `track_key`s.
    pub async fn query_unavailable(self: &Arc<Self>, tracks: Vec<Track>) -> Vec<String> {
        if tracks.is_empty() {
            return Vec::new();
        }
        for t in &tracks {
            self.remember_ui_key(t);
        }
        let queried: Vec<String> = tracks
            .iter()
            .map(glyph_core::dedupe::track_key)
            .collect();
        let ui_of: Vec<String> = tracks.iter().map(Self::ui_key).collect();
        let server_hits = if let Some(b) = self.backend() {
            b.tracks_availability(tracks).await
        } else {
            None
        };
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let out = {
            let mut set = self.unavailable.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(hits) = server_hits {
                let hit_set: HashSet<String> = hits.into_iter().collect();
                for k in &queried {
                    if hit_set.contains(k) {
                        if set.insert(k.clone()) {
                            added.push(k.clone());
                        }
                    } else if set.remove(k) {
                        removed.push(k.clone());
                    }
                }
            }
            // Answer with the UI's keys: the screen matches rows by those.
            queried
                .iter()
                .zip(ui_of)
                .filter(|(k, _)| set.contains(*k))
                .map(|(_, ui)| ui)
                .collect::<HashSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        };
        if !added.is_empty() || !removed.is_empty() {
            self.emit(
                "unavailable",
                json!({ "unavailable": self.to_ui_keys(&added), "available": self.to_ui_keys(&removed) }),
            );
        }
        out
    }

    /// Pre-checks the next 10 upcoming songs in the queue to verify whether
    /// Glyph can obtain them. Sends `queue_check: true` to the server so it
    /// retries up to 5 times on failure and persists unavailable songs globally.
    pub fn schedule_queue_availability_check(self: &Arc<Self>) {
        let gen = self.queue_check_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let core = self.clone();
        crate::rt::spawn(async move {
            tokio::time::sleep(Duration::from_millis(350)).await;
            if core.queue_check_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            if glyph_core::connectivity::platform_online() == Some(false) {
                return;
            }
            let Some(backend) = core.backend() else { return };
            let upcoming: Vec<Track> = {
                let st = core.st();
                let mut seen = HashSet::new();
                let mut list = Vec::with_capacity(10);
                for t in st.queue.upcoming() {
                    let k = glyph_core::dedupe::track_key(t);
                    if seen.insert(k) {
                        list.push(t.clone());
                        if list.len() >= 10 {
                            break;
                        }
                    }
                }
                list
            };
            if upcoming.is_empty() {
                return;
            }
            // First pull the server's current unavailable status for these 10 tracks
            // so already-known unavailable tracks grey out immediately in the queue view.
            let _ = core.query_unavailable(upcoming.clone()).await;

            const CHECK_OK_TTL: Duration = Duration::from_secs(10 * 60);
            let mut to_check = Vec::new();
            for t in upcoming {
                if !core.playable(&t) {
                    continue;
                }
                if backend.has_local_file(&t) {
                    core.clear_unavailable(&t, false, None);
                    continue;
                }
                let k = glyph_core::dedupe::track_key(&t);
                let recently_ok = {
                    let mut ok_map = core.queue_checked_ok.lock().unwrap_or_else(|e| e.into_inner());
                    ok_map.retain(|_, at| at.elapsed() < CHECK_OK_TTL);
                    ok_map.contains_key(&k)
                };
                if recently_ok {
                    continue;
                }
                // If already known unavailable, don't auto-recheck on every queue edit;
                // clicking it directly will retry and clear it if found.
                if core.unavailable.lock().unwrap_or_else(|e| e.into_inner()).contains(&k) {
                    continue;
                }
                let inserted = core
                    .queue_checking
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(k.clone());
                if inserted {
                    to_check.push((k, t));
                }
            }
            if to_check.is_empty() {
                return;
            }

            use futures::StreamExt;
            futures::stream::iter(to_check)
                .map(|(k, track)| {
                    let core = core.clone();
                    let backend = backend.clone();
                    async move {
                        struct Guard(Arc<Core>, String);
                        impl Drop for Guard {
                            fn drop(&mut self) {
                                self.0
                                    .queue_checking
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .remove(&self.1);
                            }
                        }
                        let _guard = Guard(core.clone(), k);
                        if core.queue_check_gen.load(Ordering::SeqCst) != gen
                            || glyph_core::connectivity::platform_online() == Some(false)
                        {
                            return;
                        }
                        let answer = backend.check_queue_track(&track).await;
                        // While the server or its Companion is out, a miss
                        // says nothing about the song: do not gray it out.
                        if !matches!(answer, Ok(Some(_)))
                            && (glyph_core::outage::companion_out() || glyph_core::outage::switched())
                        {
                            return;
                        }
                        match answer {
                            Ok(Some(_)) => {
                                let local_only = core.st().config.providers.youtube_mode
                                    == glyph_core::config::YouTubeMode::Local;
                                core.clear_unavailable(&track, local_only, Some("resolved"));
                            }
                            Ok(None) => {
                                let local_only = core.st().config.providers.youtube_mode
                                    == glyph_core::config::YouTubeMode::Local;
                                core.mark_unavailable(&track, local_only, Some("no_source"));
                            }
                            Err(e) => {
                                let msg = e.to_string();
                                if msg == "offline" || transient_net_error(&msg) {
                                    return;
                                }
                                let yt_only = core.st().config.providers.youtube_only;
                                if msg == glyph_core::ERR_NOT_ON_YOUTUBE || msg == glyph_core::ERR_YOUTUBE_FAILED {
                                    let report_server = !yt_only && msg == glyph_core::ERR_YOUTUBE_FAILED;
                                    core.mark_unavailable(&track, report_server, Some("resolve_failed"));
                                }
                            }
                        }
                    }
                })
                .buffered(2)
                .for_each(|()| async {})
                .await;
        });
    }

    /// The connection went (phones): a preloaded song that is not saved on
    /// the device is dropped, so it does not start from the network.
    pub fn on_offline_changed(&self, offline: bool) {
        // The UI greys out songs that cannot play without internet.
        self.emit("net", serde_json::json!({ "offline": offline }));
        if !offline {
            glyph_core::outage::clear();
            if let Some(b) = self.backend() {
                b.clear_cooldowns();
            }
            return;
        }
        let stale = {
            let mut st = self.st();
            let next_unsaved = st.queue.peek_next().is_some_and(|t| !crate::storage::available_offline(self, t));
            if next_unsaved {
                st.preloaded = None;
                st.preload_attempt = None;
            }
            next_unsaved
        };
        if stale {
            if let Some(p) = &self.player {
                p.drop_next();
            }
        }
    }
}

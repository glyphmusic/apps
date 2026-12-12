//! Deny by default: a plugin never gets a raw backend, MCP, account or server API.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub fn known_function(f: &str) -> bool {
    matches!(f,
        "app.info" | "app.text" | "app.now" | "ui.get" | "ui.values" | "ui.set" | "ui.update" |
        "ui.toast" | "ui.open" | "ui.search" | "ui.open_artist" |
        "ui.open_url" | "ui.copy" | "ui.page" | "ui.open_page" | "ui.status" | "player.skip" |
        "ui.slot" | "ui.navigate" | "queue.play_next" | "player.radio" | "library.download" |
        "library.move_in_playlist" | "library.sort_playlist" | "library.dedupe_playlist" |
        "storage.get" | "storage.keys" | "storage.set" | "storage.delete" | "storage.clear" |
        "timer.set" | "timer.clear" | "net.fetch" |
        "player.state" | "player.play" | "player.pause" | "player.toggle" | "player.next" |
        "player.previous" | "player.seek" | "player.volume" | "player.shuffle" | "player.repeat" |
        "player.play_song" | "player.play_artist" | "queue.get" | "queue.add" | "queue.remove" | "queue.move" |
        "search" | "library.playlists" | "library.playlist" | "library.play_playlist" |
        "library.create_playlist" | "library.rename_playlist" | "library.delete_playlist" |
        "library.add_to_playlist" | "library.remove_from_playlist" | "library.like" | "library.unlike" |
        "lyrics.get" | "lyrics.publish" | "stats.get" | "settings.get" | "settings.set" |
        "audio.spectrum" | "audio.equalizer" | "audio.set_equalizer" |
        "songs.info" | "songs.shown" | "songs.mark" | "songs.rules" | "songs.clear")
}

/// Service calls can consume server/provider quota even when initiated through UI.
fn service_call(f: &str) -> bool {
    matches!(f, "search" | "ui.search" | "ui.open_artist" | "player.play_song" | "player.play_artist" | "queue.add" | "player.radio" | "library.download")
}

#[derive(Default)]
pub struct CallBudget {
    all: VecDeque<Instant>,
    services: VecDeque<Instant>,
    network: VecDeque<Instant>,
}

impl CallBudget {
    pub fn admit(&mut self, func: &str) -> bool {
        let now = Instant::now();
        fn trim(q: &mut VecDeque<Instant>, now: Instant, window: Duration) {
            while q.front().is_some_and(|t| now.duration_since(*t) >= window) { q.pop_front(); }
        }
        trim(&mut self.all, now, Duration::from_secs(1));
        trim(&mut self.services, now, Duration::from_secs(60));
        trim(&mut self.network, now, Duration::from_secs(60));
        if self.all.len() >= 30 || service_call(func) && self.services.len() >= 12
            || func == "net.fetch" && self.network.len() >= 30 { return false; }
        self.all.push_back(now);
        if service_call(func) { self.services.push_back(now); }
        if func == "net.fetch" { self.network.push_back(now); }
        true
    }
}

pub use glyph_protocol::network::public_ip;

/// Per plugin, allow short bursts but pace sustained work at 50 ms per second.
/// The virtual finish time advances by 20 ms per millisecond of work. Up to
/// two seconds of credit lets a 100 ms burst through without an extra wait.
#[derive(Default)]
pub(crate) struct EventBudget {
    finish: Option<Instant>,
}

impl EventBudget {
    pub fn charge(&mut self, start: Instant, work: Duration) {
        let base = self.finish.unwrap_or(start).max(start);
        self.finish = Some(base + work * 20);
    }

    pub fn delay(&self, now: Instant) -> Duration {
        self.finish.unwrap_or(now).saturating_duration_since(now).saturating_sub(Duration::from_secs(2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_events_share_credit_and_idle_time_cannot_bank_unlimited_work() {
        let mut b = EventBudget::default();
        let start = Instant::now();
        let event = Duration::from_millis(50);
        for i in 0..3 {
            b.charge(start + event * i, event);
        }
        assert_eq!(b.delay(start + event * 3), Duration::from_millis(850));
        assert!(b.delay(start + Duration::from_secs(1)).is_zero());
        let later = start + Duration::from_secs(60);
        b.charge(later, Duration::from_millis(150));
        assert_eq!(b.delay(later + Duration::from_millis(150)), Duration::from_millis(850));
    }
    #[test]
    fn raw_calls_blocked_and_ui_paths_share_budget() {
        for f in ["server.fetch", "mcp.call", "account.token", "host.stopped", "admin.config", "net.raw", "audio.raw"] {
            assert!(!known_function(f), "{f}");
        }
        assert!(known_function("audio.spectrum"));
        assert!(known_function("lyrics.publish"));
        assert!(known_function("ui.open_url") && known_function("player.skip") && known_function("library.dedupe_playlist"));
        assert!(known_function("ui.slot") && known_function("library.download") && known_function("player.radio"));
        for f in ["library.download_url", "ui.slot_eval", "account.downloads"] {
            assert!(!known_function(f), "{f}");
        }

        let mut b = CallBudget::default();
        for _ in 0..6 { assert!(b.admit("search")); assert!(b.admit("ui.search")); }
        assert!(!b.admit("player.play_song"));
        assert!(!b.admit("ui.open_artist"));
        assert!(b.admit("player.pause"));
    }
    #[test]
    fn private_and_metadata_destinations_are_blocked() {
        for ip in ["127.0.0.1", "10.0.0.1", "169.254.169.254", "100.100.100.200", "192.168.1.1", "::1", "::ffff:127.0.0.1", "fc00::1", "2001:db8::1", "224.0.0.1"] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] { assert!(public_ip(ip.parse().unwrap())); }
    }
}

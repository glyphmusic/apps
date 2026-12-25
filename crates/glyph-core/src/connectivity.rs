//! Device connectivity, independent of the availability of the Glyph server.
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

// Unknown until Android reports the capabilities of its default network.
static PLATFORM: AtomicU8 = AtomicU8::new(0);

/// When the system reported the network gone.
static LOST_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// Switching from Wi-Fi to mobile data, or waking up, looks like "offline"
/// for a few seconds.
const SWITCH_GRACE: Duration = Duration::from_secs(10);

pub fn set_platform_online(online: bool) {
    {
        let mut lost = LOST_AT.lock().unwrap_or_else(|e| e.into_inner());
        *lost = if online { None } else { lost.or_else(|| Some(Instant::now())) };
    }
    PLATFORM.store(if online { 1 } else { 2 }, Ordering::Release);
}

/// The network went away moments ago and may be back at once.
pub fn just_lost() -> bool {
    LOST_AT.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at.elapsed() < SWITCH_GRACE)
}

pub fn platform_online() -> Option<bool> {
    match PLATFORM.load(Ordering::Acquire) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

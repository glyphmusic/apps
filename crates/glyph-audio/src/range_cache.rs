//! Sparse local playback cache. Only confirmed byte intervals may be read;
//! receiving more ranges fills the same file, including after a restart.
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, OnceLock, RwLock,
    },
    time::{Duration, SystemTime},
};
use sha2::{Digest, Sha256};

static DIRECTORY: RwLock<Option<PathBuf>> = RwLock::new(None);
static IO: Mutex<()> = Mutex::new(());
const MAX_TRACK: u64 = 32 * 1024 * 1024;
const MAX_CACHE: u64 = 512 * 1024 * 1024;
const MAX_OPEN_ENTRIES: usize = 32;
/// At most this much stored means the song was only loaded ahead (prewarm).
const PRELOAD_ONLY: u64 = 1024 * 1024;
const UNPLAYED_KEEP: Duration = Duration::from_secs(2 * 86_400);

/// Songs and videos longer than this are never kept on disk: only their
/// link (the resolver's hint) is remembered, the audio streams every time.
pub const MAX_CACHED_LENGTH: Duration = Duration::from_secs(10 * 60);
static SKIPPED: Mutex<Option<std::collections::HashSet<PathBuf>>> = Mutex::new(None);
static ENTRIES: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<CachedEntry>>>>> = OnceLock::new();
static PRUNE_RUNNING: AtomicBool = AtomicBool::new(false);
static PRUNE_PENDING: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Set when a prune pass stayed above `MAX_CACHE` because live entries could
/// not be evicted; triggers a follow-up prune when a live entry is dropped.
static PRUNE_DEFERRED: AtomicBool = AtomicBool::new(false);
/// Incremented whenever the last external `Entry` reference drops, paired with
/// `PRUNE_DEFERRED` so a drop racing with `prune()` can never miss a wakeup.
static RELEASE_GEN: AtomicU64 = AtomicU64::new(0);

fn entries_map() -> &'static Mutex<HashMap<PathBuf, Arc<Mutex<CachedEntry>>>> {
    ENTRIES.get_or_init(|| Mutex::new(HashMap::new()))
}

struct CachedEntry {
    path: PathBuf,
    total: u64,
    ranges: Vec<(u64, u64)>,
    audio: Option<File>,
    manifest: Option<File>,
    valid: bool,
}

impl CachedEntry {
    fn invalidate(&mut self) {
        self.valid = false;
        self.audio = None;
        self.manifest = None;
    }

    fn audio_file(&mut self) -> Option<&mut File> {
        if self.audio.is_none() {
            let file = OpenOptions::new().read(true).write(true).open(&self.path).ok()?;
            if file.metadata().ok()?.len() != self.total {
                return None;
            }
            self.audio = Some(file);
        }
        self.audio.as_mut()
    }

    fn write_manifest(&mut self) -> Option<()> {
        let data = serde_json::to_vec(&(self.total, &self.ranges)).ok()?;
        if self.manifest.is_none() {
            let file = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .open(self.path.with_extension("json"))
                .ok()?;
            self.manifest = Some(file);
        }
        let file = self.manifest.as_mut()?;
        file.seek(SeekFrom::Start(0)).ok()?;
        file.write_all(&data).ok()?;
        file.set_len(data.len() as u64).ok()?;
        Some(())
    }
}

pub fn set_cache_dir(path: PathBuf) { *DIRECTORY.write().unwrap() = Some(path); }

fn path_for(url: &str) -> Option<PathBuf> {
    let dir = DIRECTORY.read().ok()?.clone()?;
    let hash = Sha256::digest(url.as_bytes());
    let key: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    Some(dir.join(format!("{key}.audio")))
}

fn skipped(path: &Path) -> bool {
    SKIPPED.lock().ok().is_some_and(|s| s.as_ref().is_some_and(|s| s.contains(path)))
}

fn evict_entry(path: &Path) {
    if let Ok(mut map) = entries_map().lock() {
        if let Some(old) = map.remove(path) {
            if let Ok(mut guard) = old.lock() {
                guard.invalidate();
            }
        }
    }
}

/// Drops all in-memory cache handles and invalidates live entries, then runs
/// `on_disk` while still holding `IO` so no track can reopen or recreate files
/// during storage cleanup on Windows or Unix.
pub fn clear_cache_with<F, E>(on_disk: F) -> Result<(), E>
where
    F: FnOnce() -> Result<(), E>,
{
    let _guard = IO.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(mut map) = entries_map().lock() {
        for (_, entry) in map.drain() {
            if let Ok(mut st) = entry.lock() {
                st.invalidate();
            }
        }
    }
    if let Ok(mut set) = SKIPPED.lock() {
        if let Some(s) = set.as_mut() {
            s.clear();
        }
    }
    if let Ok(mut pending) = PRUNE_PENDING.lock() {
        *pending = None;
    }
    PRUNE_DEFERRED.store(false, Ordering::Release);
    on_disk()
}

/// Drops all in-memory cache handles and invalidates live entries.
pub fn clear_cache() {
    let _ = clear_cache_with(|| Ok::<(), ()>(()));
}

/// Bytes of `url` stored so far and its full size, for an open stream.
/// Never waits: a busy entry counts as unknown.
pub fn loaded_bytes(url: &str) -> Option<(u64, u64)> {
    let path = path_for(url)?;
    let entry = entries_map().try_lock().ok()?.get(&path)?.clone();
    let st = entry.try_lock().ok()?;
    st.valid.then(|| (st.ranges.iter().map(|(a, b)| b - a).sum(), st.total))
}

/// Stops caching `url` (a long track) and drops what was already stored.
pub fn skip_cache(url: &str) {
    let Some(path) = path_for(url) else { return };
    let Ok(_guard) = IO.lock() else { return };
    evict_entry(&path);
    if let Ok(mut set) = SKIPPED.lock() {
        let set = set.get_or_insert_with(Default::default);
        if set.len() >= 256 { set.clear(); }
        set.insert(path.clone());
    }
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(path.with_extension("json"));
}

#[derive(Clone)]
pub struct Entry {
    path: PathBuf,
    pub total: u64,
    state: Option<Arc<Mutex<CachedEntry>>>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        let Some(state) = self.state.take() else { return };
        let weak = Arc::downgrade(&state);
        drop(state);
        // Once this was the last external Entry reference (only ENTRIES map or
        // nothing remains), bump RELEASE_GEN before checking PRUNE_DEFERRED so
        // an in-flight prune pass that skipped us either sees the bump or we see
        // PRUNE_DEFERRED == true.
        if weak.strong_count() <= 1 {
            // SeqCst pair with `prune()`'s store-then-load on `PRUNE_DEFERRED`
            // and `RELEASE_GEN` guarantees no missed wakeup on any architecture.
            RELEASE_GEN.fetch_add(1, Ordering::SeqCst);
            if PRUNE_DEFERRED.swap(false, Ordering::SeqCst) {
                if let Some(dir) = self.path.parent().map(Path::to_path_buf) {
                    Self::schedule_prune(dir);
                }
            }
        }
    }
}
type Manifest = (u64, Vec<(u64, u64)>);

impl Entry {
    pub fn open(url: &str, total: Option<u64>) -> Option<Self> {
        // Stable server URLs include the selected quality. Signed provider
        // URLs intentionally get separate entries when their identity changes.
        let path = path_for(url)?;
        if skipped(&path) { return None; }
        Self::at(path, total)
    }

    fn at(path: PathBuf, total: Option<u64>) -> Option<Self> {
        let _guard = IO.lock().ok()?;
        // Fast path: entry already loaded in memory with matching total size.
        let existing = entries_map().lock().ok()?.get(&path).cloned();
        if let Some(existing) = existing {
            let mut st = existing.lock().ok()?;
            if st.valid && total.is_none_or(|t| t == st.total) {
                let sz = st.total;
                if let Some(f) = st.audio.as_ref() {
                    let _ = f.set_modified(SystemTime::now());
                }
                drop(st);
                return Some(Self { path, total: sz, state: Some(existing) });
            }
            // Representation changed: close cached handles before truncating on disk.
            st.invalidate();
            drop(st);
            entries_map().lock().ok()?.remove(&path);
        }

        let previous = Self::manifest(&path);
        let size = total.or_else(|| previous.as_ref().map(|m| m.0))?;
        if size == 0 || size > MAX_TRACK { return None; }
        if let Some((prev_size, prev_ranges)) = previous {
            if prev_size == size && fs::metadata(&path).is_ok_and(|meta| meta.len() == size) {
                if let Ok(file) = OpenOptions::new().write(true).open(&path) {
                    let _ = file.set_modified(SystemTime::now());
                }
                let state = Arc::new(Mutex::new(CachedEntry {
                    path: path.clone(),
                    total: size,
                    ranges: prev_ranges,
                    audio: None,
                    manifest: None,
                    valid: true,
                }));
                Self::cache_insert(&path, Arc::clone(&state));
                return Some(Self { path, total: size, state: Some(state) });
            }
        }
        total?;
        let dir = path.parent()?.to_path_buf();
        fs::create_dir_all(&dir).ok()?;
        let file = OpenOptions::new().create(true).truncate(true).write(true).open(&path).ok()?;
        file.set_len(size).ok()?;
        drop(file);
        fs::write(path.with_extension("json"), serde_json::to_vec(&(size, Vec::<(u64, u64)>::new())).ok()?).ok()?;
        let state = Arc::new(Mutex::new(CachedEntry {
            path: path.clone(),
            total: size,
            ranges: Vec::new(),
            audio: None,
            manifest: None,
            valid: true,
        }));
        Self::cache_insert(&path, Arc::clone(&state));
        Self::schedule_prune(dir);
        Some(Self { path, total: size, state: Some(state) })
    }

    fn cache_insert(path: &Path, state: Arc<Mutex<CachedEntry>>) {
        if let Ok(mut map) = entries_map().lock() {
            if map.len() >= MAX_OPEN_ENTRIES && !map.contains_key(path) {
                // Only evict idle entries (no live Entry clones); never evict an
                // actively referenced entry, which would split its shared mutex.
                let idle_keys: Vec<PathBuf> = map
                    .iter()
                    .filter(|(_, v)| Arc::strong_count(v) == 1)
                    .map(|(k, _)| k.clone())
                    .collect();
                let mut excess = map.len() + 1 - MAX_OPEN_ENTRIES;
                for k in idle_keys {
                    if excess == 0 {
                        break;
                    }
                    if let Some(old) = map.remove(&k) {
                        if let Ok(mut st) = old.lock() {
                            st.audio = None;
                            st.manifest = None;
                        }
                        excess -= 1;
                    }
                }
            }
            map.insert(path.to_path_buf(), state);
        }
    }

    fn manifest(path: &Path) -> Option<Manifest> {
        let manifest: Manifest = serde_json::from_slice(&fs::read(path.with_extension("json")).ok()?).ok()?;
        let (total, ranges) = &manifest;
        if *total == 0 || *total > MAX_TRACK || ranges.len() > 4096 { return None; }
        if ranges.iter().any(|(a, b)| a >= b || b > total)
            || ranges.windows(2).any(|w| w[0].1 >= w[1].0) { return None; }
        Some(manifest)
    }

    pub fn read(&self, at: u64, count: u64) -> Option<Vec<u8>> {
        let mut st = self.state.as_ref()?.lock().ok()?;
        if !st.valid || st.total != self.total { return None; }
        let end = st.ranges.iter().find(|(a, b)| *a <= at && at < *b)?.1;
        let file = st.audio_file()?;
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut bytes = vec![0; count.min(end - at) as usize];
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    pub fn write(&self, at: u64, bytes: &[u8]) {
        let _ = self.store(at, bytes);
    }

    fn store(&self, at: u64, bytes: &[u8]) -> Option<()> {
        let end = at.checked_add(bytes.len() as u64)?;
        if bytes.is_empty() || end > self.total { return None; }
        let mut st = self.state.as_ref()?.lock().ok()?;
        if !st.valid || st.total != self.total || skipped(&st.path) { return None; }
        let file = st.audio_file()?;
        file.seek(SeekFrom::Start(at)).ok()?;
        file.write_all(bytes).ok()?;
        st.ranges.push((at, end));
        st.ranges.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(st.ranges.len());
        for &(a, b) in &st.ranges {
            if let Some(last) = merged.last_mut().filter(|last| last.1 >= a) {
                last.1 = last.1.max(b);
            } else {
                merged.push((a, b));
            }
        }
        st.ranges = merged;
        // Publishing intervals follows the writes: holes never count as audio.
        st.write_manifest()?;
        Some(())
    }

    fn schedule_prune(dir: PathBuf) {
        if let Ok(mut pending) = PRUNE_PENDING.lock() {
            *pending = Some(dir);
        }
        if PRUNE_RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        if std::thread::Builder::new()
            .name("glyph-rc-prune".into())
            .spawn(move || {
                loop {
                    let next = PRUNE_PENDING.lock().ok().and_then(|mut p| p.take());
                    match next {
                        Some(d) => Self::prune(&d),
                        None => {
                            PRUNE_RUNNING.swap(false, Ordering::SeqCst);
                            // Re-check after clearing flag so a racing open is never missed.
                            let has_more = PRUNE_PENDING.lock().ok().is_some_and(|p| p.is_some());
                            if !has_more || PRUNE_RUNNING.swap(true, Ordering::SeqCst) {
                                break;
                            }
                        }
                    }
                }
            })
            .is_err()
        {
            PRUNE_RUNNING.swap(false, Ordering::SeqCst);
        }
    }

    /// Removes `path` only if it is not currently held by any live `Entry`.
    /// Closes any idle cached file handles under `IO` first so Windows removes
    /// the file immediately.
    fn try_evict_file(path: &Path) -> bool {
        let Ok(_guard) = IO.lock() else { return false };
        if let Ok(mut map) = entries_map().lock() {
            if let Some(existing) = map.get(path) {
                if Arc::strong_count(existing) > 1 {
                    return false;
                }
                if let Some(old) = map.remove(path) {
                    if let Ok(mut st) = old.lock() {
                        st.invalidate();
                    }
                }
            }
        }
        if fs::remove_file(path).is_ok() {
            let _ = fs::remove_file(path.with_extension("json"));
            true
        } else {
            false
        }
    }

    /// Single-pass eviction: drops idle prewarm-only files and enforces `MAX_CACHE`.
    /// Live entries (including a newly opened file) are protected by
    /// `try_evict_file()`'s strong-count check under `IO`, so no path exemption
    /// can keep an already-released file over budget.
    fn prune(dir: &Path) {
        loop {
            let gen_before = RELEASE_GEN.load(Ordering::SeqCst);
            let Ok(entries) = fs::read_dir(dir) else { return };
            let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("audio") { continue; }
                let Ok(meta) = entry.metadata() else { continue };
                let Ok(modified) = meta.modified() else { continue };
                let len = meta.len();
                if modified.elapsed().is_ok_and(|age| age > UNPLAYED_KEEP) {
                    let stored = Self::manifest(&path)
                        .map(|(_, ranges)| ranges.iter().map(|(a, b)| b - a).sum::<u64>())
                        .unwrap_or(0);
                    if stored <= PRELOAD_ONLY && Self::try_evict_file(&path) {
                        continue;
                    }
                }
                files.push((modified, len, path));
            }
            files.sort_by_key(|v| v.0);
            let mut size: u64 = files.iter().map(|v| v.1).sum();
            for (_, len, path) in files {
                if size <= MAX_CACHE { break; }
                if Self::try_evict_file(&path) {
                    size = size.saturating_sub(len);
                }
            }
            if size > MAX_CACHE {
                // SeqCst store-then-load paired with Entry::drop guarantees
                // either we see a concurrent release or Entry::drop sees true.
                PRUNE_DEFERRED.store(true, Ordering::SeqCst);
                if RELEASE_GEN.load(Ordering::SeqCst) != gen_before
                    && PRUNE_DEFERRED.swap(false, Ordering::SeqCst)
                {
                    continue;
                }
            } else {
                PRUNE_DEFERRED.store(false, Ordering::SeqCst);
            }
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_merge_and_survive_reopen_without_exposing_holes() {
        let dir = std::env::temp_dir().join(format!("glyph-range-cache-{}", std::process::id()));
        let path = dir.join("test.audio");
        let entry = Entry::at(path.clone(), Some(10)).unwrap();
        entry.write(0, b"abc");
        entry.write(7, b"hij");
        assert_eq!(entry.read(0, 10).unwrap(), b"abc");
        assert!(entry.read(3, 4).is_none());
        let reopened = Entry::at(path.clone(), None).unwrap();
        reopened.write(3, b"defg");
        assert_eq!(reopened.read(0, 20).unwrap(), b"abcdefghij");
        assert_eq!(Entry::manifest(&path).unwrap().1, vec![(0,10)]);
        // A changed representation invalidates all previously received bytes.
        let changed = Entry::at(path.clone(), Some(11)).unwrap();
        assert!(changed.read(0, 10).is_none());
        fs::remove_file(&path).unwrap();
        fs::remove_file(path.with_extension("json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

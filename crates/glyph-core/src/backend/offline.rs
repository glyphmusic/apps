use crate::{
    cover, dedupe, downloads, import, local_library, outage, storage, stream_cached, ytdlp, Backend,
    BrokenFile, Inner,
};
use anyhow::anyhow;
use glyph_protocol::{ProviderId, Track};
use std::path::PathBuf;
use std::sync::Arc;

impl Backend {
    pub fn can_download(&self) -> bool {
        self.cur().server.is_none() || self.account().is_some()
    }

    /// Saves `track` for offline use if a source allows it. `Ok(None)`: no
    /// source offers a download for this song.
    ///
    /// Uses `audio.download_quality`; [`Backend::download_progress`] follows it.
    pub async fn download(&self, track: &Track) -> anyhow::Result<Option<PathBuf>> {
        if let Some((p, _)) = self.local_file(track) {
            return Ok(Some(p));
        }
        if !self.can_download() { return Ok(None); }
        let saved_track = track.clone();
        let (inner, dl, track) = (self.cur(), self.downloads.clone(), track.clone());
        let job = downloads::Job { progress: Arc::default(), quality: inner.config.audio.download_quality.effective() };
        let key = dedupe::track_key(&track);
        let progress = job.progress.clone();
        self.dl_progress.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone(), progress.clone());
        let queue = self.download_queue.clone();
        struct DownloadGuard {
            handle: tokio::task::JoinHandle<anyhow::Result<Option<PathBuf>>>,
            dl_progress: Arc<std::sync::Mutex<std::collections::HashMap<String, Arc<downloads::Progress>>>>,
            key: String,
            progress: Arc<downloads::Progress>,
        }
        impl Drop for DownloadGuard {
            fn drop(&mut self) {
                self.handle.abort();
                let mut map = self.dl_progress.lock().unwrap_or_else(|e| e.into_inner());
                if map.get(&self.key).is_some_and(|p| Arc::ptr_eq(p, &self.progress)) {
                    map.remove(&self.key);
                }
            }
        }
        let handle = self.rt.as_ref().expect("runtime alive").spawn(downloads::run_job(job, async move {
                let _location = dl.relocation.read().await;
                let _permit = queue.acquire().await;
                let Some((provider, url)) = inner.download_url(&track).await? else { return Ok(None) };
                // YouTube songs already sit in the audio cache: copy the file.
                let local = std::path::Path::new(&url);
                if provider == ProviderId::YouTube && local.is_absolute() && local.is_file() {
                    let stored = dl.store_copy(&track, provider, local);
                    // Data-saver files are only fetched for this download.
                    if local.starts_with(ytdlp::small_audio_dir()) {
                        let _ = std::fs::remove_file(local);
                    }
                    return stored.map(Some);
                }
                // Already played completely at the same quality: copy straight
                // from the playback range cache with zero network traffic.
                let mut cache_urls = Vec::with_capacity(3);
                if url.contains("/v1/download/") {
                    let play_url = url.replacen("/v1/download/", "/v1/audio/", 1);
                    if play_url.contains('?') {
                        cache_urls.push(format!("{play_url}&adaptive=1"));
                    }
                    cache_urls.push(play_url);
                }
                cache_urls.push(url.clone());
                if let Some((cached, ext)) = downloads::cached_audio_range(&storage::audio_ranges_dir(), &cache_urls) {
                    downloads::report(|p| p.finish());
                    return dl.store_file(&track, provider, &cached, ext).map(Some);
                }
                if provider == ProviderId::Jamendo {
                    if let Some(alt) = downloads::jamendo_format_url(&url, downloads::job_quality()) {
                        match dl.fetch(&inner.http, &track, provider, &alt, inner.server.as_ref()).await {
                            Ok(p) => return Ok(Some(p)),
                            Err(e) => tracing::info!("Jamendo {alt} failed, taking the MP3: {e:#}"),
                        }
                        downloads::report(|p| p.reset());
                    }
                }
                match downloads::fetch_with_retry(&dl, &inner.http, &track, provider, &url, inner.server.as_ref()).await {
                    Ok(p) => Ok(Some(p)),
                    Err(e) => {
                        // If a direct server download failed because the official
                        // server went down, trip outage detection and retry locally.
                        if let Some(server) = inner.live_server() {
                            if outage::note_companion(server.base_url(), &e) || outage::note(server.base_url(), &e).await.is_some() {
                                tracing::info!("official server out or refused during download, retrying locally");
                                downloads::report(|p| p.reset());
                                let Some((p2, u2)) = inner.download_url(&track).await? else { return Ok(None) };
                                let local2 = std::path::Path::new(&u2);
                                if p2 == ProviderId::YouTube && local2.is_absolute() && local2.is_file() {
                                    let stored = dl.store_copy(&track, p2, local2);
                                    if local2.starts_with(ytdlp::small_audio_dir()) {
                                        let _ = std::fs::remove_file(local2);
                                    }
                                    return stored.map(Some);
                                }
                                return downloads::fetch_with_retry(&dl, &inner.http, &track, p2, &u2, None).await.map(Some);
                            }
                        }
                        Err(e)
                    }
                }
            }));
        let mut guard = DownloadGuard { handle, dl_progress: self.dl_progress.clone(), key, progress };
        let res = (&mut guard.handle).await.map_err(|e| anyhow!("backend task failed: {e}"));
        drop(guard);
        let res = res?;
        if matches!(res, Ok(Some(_))) {
            // Album, cover and lyrics are saved too, so the song is complete offline.
            if let Some(rt) = &self.rt {
                rt.spawn(save_download_extras(self.cur(), self.downloads.clone(), saved_track));
            }
        }
        res
    }

    /// `None` when no download of `track` runs; else 0..=1, or `Some(None)`
    /// while its size is unknown (yt-dlp still resolving).
    pub fn download_progress(&self, track: &Track) -> Option<Option<f32>> {
        let map = self.dl_progress.lock().unwrap();
        if map.is_empty() {
            return None;
        }
        map.get(&dedupe::track_key(track)).map(|p| p.fraction())
    }

    /// Index lookup only (cheap enough for every rendered row). Imported
    /// files count as downloaded.
    pub fn is_downloaded(&self, track: &Track) -> bool {
        self.downloads.contains(track) || self.imports.contains(track) || self.local.contains(track)
    }

    /// Slow maintenance stays entirely separate from the local playback path.
    pub fn refresh_downloads(&self) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static RUNNING: AtomicBool = AtomicBool::new(false);
        let Some(rt) = &self.rt else { return };
        let inner = self.cur();
        if inner.config.storage.data_saver || RUNNING.swap(true, Ordering::SeqCst) { return; }
        let downloads = self.downloads.clone();
        rt.spawn(async move {
            struct Running;
            impl Drop for Running { fn drop(&mut self) { RUNNING.store(false, Ordering::SeqCst); } }
            let _running = Running;
            let _location = downloads.relocation.read().await;
            // Songs saved before extras were kept (or while offline) get them now.
            static TRIED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::LazyLock::new(Default::default);
            let todo: Vec<Track> = downloads.missing_extras(64).into_iter()
                .filter(|t| TRIED.lock().unwrap_or_else(|e| e.into_inner()).insert(dedupe::track_key(t)))
                .take(4)
                .collect();
            for t in todo {
                save_download_extras(inner.clone(), downloads.clone(), t).await;
            }
            for entry in downloads.claim_refresh(2) {
                let job = downloads::Job { progress: Arc::default(), quality: entry.revision.quality };
                downloads::run_job(job, async {
                    if let Ok(Some((provider, url))) = inner.download_url(&entry.track).await {
                        if provider == entry.provider && url.starts_with("https://") {
                            if let Err(e) = downloads.refresh(&inner.http, entry, &url, inner.server.as_ref()).await {
                                tracing::debug!("download freshness check deferred: {e}");
                            }
                        }
                    }
                }).await;
            }
        });
    }

    /// The downloaded or imported file of `track`, or its file in a music
    /// folder.
    pub fn has_local_file(&self, track: &Track) -> bool {
        self.local_file(track).is_some()
    }

    pub fn local_file_path(&self, track: &Track) -> Option<PathBuf> {
        self.local_file(track).map(|(p, _)| p)
    }

    /// Fills a missing `duration_ms` in the downloads/imports index for `track`.
    pub fn backfill_download_duration(&self, track: &Track, duration_ms: u64) -> bool {
        self.downloads.update_duration(track, duration_ms) || self.imports.update_duration(track, duration_ms)
    }

    pub(crate) fn local_file(&self, track: &Track) -> Option<(PathBuf, ProviderId)> {
        self.downloads
            .local(track)
            .or_else(|| self.imports.local(track))
            .or_else(|| self.local.local(track).map(|p| (p, ProviderId::MusicBrainz)))
    }

    /// The music folders on this computer ("Local files").
    pub fn local_library(&self) -> Arc<local_library::LocalLibrary> {
        self.local.clone()
    }

    /// Reads the music folders again (new, changed and removed files).
    pub async fn scan_local(&self, folders: Vec<PathBuf>) -> anyhow::Result<local_library::ScanReport> {
        let local = self.local.clone();
        self.spawn(async move {
            tokio::task::spawn_blocking(move || {
                if folders.is_empty() {
                    local.clear();
                    return local_library::ScanReport::default();
                }
                local.scan(&folders)
            })
            .await
        })
        .await?
        .map_err(|e| anyhow!("scan failed: {e}"))
    }

    /// Moves the downloads into `dir` (`None`: Glyph's own folder) and keeps
    /// saving there.
    pub async fn set_download_dir(&self, dir: Option<PathBuf>) -> anyhow::Result<downloads::MoveReport> {
        let downloads = self.downloads.clone();
        let target = dir.clone().unwrap_or_else(storage::default_downloads_dir);
        let report = self
            .spawn(async move {
                let location = downloads.relocation.write().await;
                let files = downloads.clone();
                let result = tokio::task::spawn_blocking(move || files.move_to(target)).await;
                drop(location);
                result
            })
            .await?
            .map_err(|e| anyhow!("move failed: {e}"))??;
        storage::set_downloads_dir(dir);
        Ok(report)
    }

    /// The folder downloads go to now.
    pub fn download_dir(&self) -> PathBuf {
        self.downloads.dir()
    }

    /// Imports dropped audio files / folders (tags, embedded cover, copy
    /// into the imports folder). The songs come back in drop order.
    pub async fn import_local(&self, paths: Vec<PathBuf>) -> anyhow::Result<import::local::LocalImport> {
        let imports = self.imports.clone();
        self.spawn(async move {
            tokio::task::spawn_blocking(move || import::local::import_files(&imports, &paths)).await
        })
        .await?
        .map_err(|e| anyhow!("import failed: {e}"))
    }

    /// Downloaded songs, newest first.
    pub fn downloaded_tracks(&self) -> Vec<Track> {
        self.downloads.tracks()
    }

    pub fn downloaded_snapshot(&self) -> Arc<Vec<Track>> {
        self.downloads.tracks_snapshot()
    }

    pub fn downloaded_bytes(&self, tracks: &[Track]) -> u64 { self.downloads.saved_bytes(tracks) }

    pub fn remove_download(&self, track: &Track) -> bool {
        let gone = self.downloads.remove(track);
        if gone {
            downloads::forget_cover(track);
        }
        gone
    }

    /// Drops the local file a song plays from after it failed to decode
    /// (truncated or damaged): its download, else its copy in the cache of
    /// songs played lately. Imported files are the user's own and stay.
    /// `None`: the song has no such file.
    pub fn forget_broken_file(&self, track: &Track) -> Option<BrokenFile> {
        if self.downloads.local(track).is_some() {
            if !self.can_download() { return None; }
            let gone = self.downloads.remove(track);
            if gone {
                downloads::forget_cover(track);
            }
            return gone.then_some(BrokenFile::Download);
        }
        if self.imports.local(track).is_some() || self.local.local(track).is_some() {
            return None;
        }
        let p = stream_cached(track)?;
        std::fs::remove_file(&p).ok().map(|_| BrokenFile::CachedStream)
    }

    /// Re-reads the download index (after the folder was cleared).
    pub fn reload_downloads(&self) {
        self.downloads.reload();
    }
}

/// Saves what belongs to a downloaded song besides its audio: the album name
/// (also remembered in the download index), the cover (kept apart from the
/// cover cache so it is never pruned) and the lyrics (lyrics cache). Best
/// effort: a failure only means the song shows less while offline.
async fn save_download_extras(inner: Arc<Inner>, dl: Arc<downloads::Downloads>, track: Track) {
    let mut full = track.clone();
    if full.album.as_deref().is_none_or(|a| a.trim().is_empty()) {
        match inner.covers.resolve_meta(&full).await {
            Ok(Some((cover_url, album))) => {
                dl.update_meta(&track, album.as_deref(), cover_url.as_deref());
                if album.is_some() {
                    full.album = album;
                }
                if let Some(u) = cover_url.filter(|u| !cover::is_youtube_cover(u)) {
                    if full.cover_url.as_deref().is_none_or(cover::is_youtube_cover) {
                        full.cover_url = Some(u);
                    }
                }
            }
            Ok(None) => {}
            Err(e) => tracing::debug!("album lookup for download failed: {e:#}"),
        }
    }
    if !downloads::kept_cover_path(&track).is_file() {
        match inner.covers.get_with_meta(&full).await {
            Ok(Some(found)) => {
                if found.album.is_some() || found.cover_url.is_some() {
                    dl.update_meta(&track, found.album.as_deref(), found.cover_url.as_deref());
                }
                if let Err(e) = downloads::keep_cover(&track, &found.path) {
                    tracing::debug!("could not keep cover of download: {e:#}");
                }
            }
            Ok(None) => {}
            Err(e) => tracing::debug!("cover for download failed: {e:#}"),
        }
    }
    if let Err(e) = inner.lyrics(&full).await {
        tracing::debug!("lyrics for download failed: {e:#}");
    }
}

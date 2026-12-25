use crate::{
    config, flume_like, import, inner, library, providers, Backend, ImportInput, ImportProgress,
    ImportResult, Inner,
};
use glyph_protocol::Track;
use std::sync::Arc;

impl Backend {
    pub async fn import(
        &self,
        input: ImportInput,
        progress: flume_like::Sender<ImportProgress>,
    ) -> anyhow::Result<ImportResult> {
        let inner = self.cur();
        self.spawn(async move {
            if inner.server_providers.as_ref().is_none_or(|p| p.is_empty()) {
                if let Some(server) = &inner.server {
                    if let Ok(health) = server.health().await {
                        library::set_playlist_track_limit(health.playlist_max_tracks);
                    }
                }
            }
            let (list, origin) = import::fetch_list_with_progress(&input, &inner.providers, inner.server.as_ref(), &inner.http, &inner.config.keys, Some(&progress)).await?;
            if list.tracks.len() > library::playlist_track_limit() {
                anyhow::bail!("Playlists may contain at most {} songs", library::playlist_track_limit());
            }
            let worker = inner.clone();
            let guard = Arc::new(inner::ImportMatchGuard::new());
            let result = import::match_all(list, origin, progress, move |t| {
                let inner = worker.clone();
                let guard = guard.clone();
                async move { inner.match_for_import_guarded(&t, &guard).await }
            })
            .await;
            inner.resolver.cache().flush();
            Ok(result)
        })
        .await?
    }

    /// The picture of an imported list as WebP bytes (see `import::covers`).
    pub async fn import_cover(&self, known: Option<String>, link: Option<String>) -> anyhow::Result<Vec<u8>> {
        let http = self.cur().http.clone();
        self.spawn(async move { import::covers::fetch(&http, known.as_deref(), link.as_deref()).await }).await?
    }

    /// The library of a connected service (`keys`: the app's current keys,
    /// which may be newer than the backend's).
    pub fn library_source(
        &self,
        service: import::accounts::Service,
        login: import::accounts::Login,
        keys: config::ApiKeys,
    ) -> anyhow::Result<Arc<dyn import::accounts::LibrarySource>> {
        let inner = self.cur();
        let ctx = import::accounts::SourceCtx {
            http: inner.http.clone(),
            keys,
            lastfm: inner.providers.lastfm.clone(),
            deezer: inner.providers.deezer.clone(),
            reader: Arc::new(InnerReader(inner.clone())),
        };
        import::accounts::source(service, login, ctx)
    }

    /// Song lists in pasted text (many links copied in Spotify & co.):
    /// (single songs, lists). Used to tell a pasted link list from a search.
    pub fn pasted_links(text: &str) -> (usize, usize) {
        let p = import::keyless::parse_pasted(text);
        (p.songs.len(), p.lists.len())
    }

    /// `text` is exactly one song link (Spotify, YouTube, Deezer), nothing else.
    pub fn is_song_link(text: &str) -> bool {
        let p = import::keyless::parse_pasted(text);
        p.songs.len() == 1 && p.lists.is_empty() && text.split_whitespace().count() == 1
    }

    /// The songs behind pasted song links, in order (unreadable ones left out).
    pub async fn songs_from_links(&self, text: &str) -> anyhow::Result<Vec<Track>> {
        self.songs_from_links_with_progress(text, None).await
    }

    /// Same as [`Self::songs_from_links`], emitting reading progress as songs arrive.
    pub async fn songs_from_links_with_progress(
        &self,
        text: &str,
        progress: Option<flume_like::Sender<ImportProgress>>,
    ) -> anyhow::Result<Vec<Track>> {
        use import::accounts::LinkReader;
        let songs = import::keyless::parse_pasted(text).songs;
        if songs.is_empty() {
            return Ok(Vec::new());
        }
        let inner = self.cur();
        self.spawn(async move { InnerReader(inner).songs_with_progress(songs, progress.as_ref(), None).await }).await
    }

    /// What the connected account holds (counts, playlists).
    pub async fn library_overview(&self, src: Arc<dyn import::accounts::LibrarySource>) -> anyhow::Result<import::accounts::Overview> {
        self.spawn(async move { src.overview().await }).await?
    }

    /// Moves the picked collections one after the other: reads each (reporting
    /// live reading progress), matches its songs (8 in parallel, metadata-only)
    /// and reports it as `MigrationEvent::Done` for the app to save. `cancel`
    /// stops immediately; a cancelled collection is not reported as done.
    pub async fn migrate(
        &self,
        src: Arc<dyn import::accounts::LibrarySource>,
        collections: Vec<import::accounts::Collection>,
        events: flume_like::Sender<import::accounts::MigrationEvent>,
        cancel: Arc<std::sync::atomic::AtomicBool>,
    ) -> anyhow::Result<()> {
        use import::accounts::{Fetched, Kind, MigrationEvent as Ev, MigrationPhase, Migrated};
        use std::sync::atomic::Ordering;
        let inner = self.cur();
        self.spawn(async move {
            if inner.server_providers.as_ref().is_none_or(|p| p.is_empty()) {
                if let Some(server) = &inner.server {
                    if let Ok(health) = server.health().await {
                        library::set_playlist_track_limit(health.playlist_max_tracks);
                    }
                }
            }
            let total = collections.len();
            // Sum known track counts up front so transferring e.g. 15 playlists
            // of 70 songs (= 1,050 songs) immediately defers matching to playback
            // instead of firing 1,050 resolve/search requests.
            let known_total: usize = collections
                .iter()
                .filter(|c| matches!(c.kind, Kind::Liked | Kind::Playlist))
                .filter_map(|c| c.count)
                .sum();
            let mut eager_matched: usize = 0;
            let match_guard = Arc::new(inner::ImportMatchGuard::new());
            let stopped = || cancel.load(Ordering::Relaxed);
            for (index, c) in collections.into_iter().enumerate() {
                if stopped() {
                    let _ = events.send(Ev::Finished { cancelled: true });
                    return;
                }
                let _ = events.send(Ev::Collection { index, total, collection: c.clone() });
                let (rtx, mut rrx) = flume_like::channel::<ImportProgress>();
                let read_events = events.clone();
                let read_fwd = tokio::spawn(async move {
                    while let Some(p) = rrx.recv().await {
                        let _ = read_events.send(Ev::Progress { phase: MigrationPhase::Reading, done: p.done, total: p.total });
                    }
                });
                let fetched = src.fetch_with_progress(&c, Some(&rtx), Some(&cancel)).await;
                drop(rtx);
                let _ = read_fwd.await;
                if stopped() {
                    let _ = events.send(Ev::Finished { cancelled: true });
                    return;
                }
                let result = match fetched {
                    Err(e) => {
                        let _ = events.send(Ev::Failed { collection: c, error: format!("{e:#}") });
                        continue;
                    }
                    Ok(fetched @ (Fetched::Tracks(_) | Fetched::Named(..))) => {
                        let (name, tracks) = match fetched {
                            Fetched::Named(name, tracks) if c.name.trim().is_empty() => (name, tracks),
                            Fetched::Named(_, tracks) | Fetched::Tracks(tracks) => (c.name.clone(), tracks),
                            _ => unreachable!(),
                        };
                        if c.kind != Kind::Liked && tracks.len() > library::playlist_track_limit() {
                            let _ = events.send(Ev::Failed { collection: c, error: format!("Playlists may contain at most {} songs", library::playlist_track_limit()) });
                            continue;
                        }
                        let defer = known_total > import::MAX_EAGER_MATCH_TRACKS
                            || eager_matched.saturating_add(tracks.len()) > import::MAX_EAGER_MATCH_TRACKS;
                        if !defer {
                            eager_matched = eager_matched.saturating_add(tracks.len());
                        }
                        let (ptx, mut prx) = flume_like::channel::<ImportProgress>();
                        let fwd_events = events.clone();
                        let fwd = tokio::spawn(async move {
                            while let Some(p) = prx.recv().await {
                                let _ = fwd_events.send(Ev::Progress { phase: MigrationPhase::Matching, done: p.done, total: p.total });
                            }
                        });
                        let kind = match c.kind {
                            Kind::Liked => "liked",
                            _ => "playlist",
                        };
                        let list = import::files::ParsedList { name, label: format!("{}/{kind}", src.service().key()), tracks };
                        let worker = inner.clone();
                        let guard = match_guard.clone();
                        let res = import::match_all_with_options(list, c.origin.clone(), ptx, Some(cancel.clone()), defer, move |t| {
                            let inner = worker.clone();
                            let guard = guard.clone();
                            async move { inner.match_for_import_guarded(&t, &guard).await }
                        })
                        .await;
                        let _ = fwd.await;
                        inner.resolver.cache().flush();
                        if stopped() {
                            let _ = events.send(Ev::Finished { cancelled: true });
                            return;
                        }
                        Migrated::Tracks(res)
                    }
                    Ok(Fetched::Albums(a)) => Migrated::Albums(a),
                    Ok(Fetched::Artists(a)) => Migrated::Artists(a),
                };
                let _ = events.send(Ev::Done { collection: c, result });
            }
            let _ = events.send(Ev::Finished { cancelled: false });
        })
        .await
    }
}

/// Reads links and files for the library move like a pasted link import.
struct InnerReader(Arc<Inner>);

#[async_trait::async_trait]
impl import::accounts::LinkReader for InnerReader {
    async fn list(&self, input: ImportInput) -> anyhow::Result<import::files::ParsedList> {
        self.list_with_progress(input, None, None).await
    }

    async fn songs(&self, songs: Vec<import::keyless::SongLink>) -> Vec<Track> {
        self.songs_with_progress(songs, None, None).await
    }

    async fn list_with_progress(
        &self,
        input: ImportInput,
        progress: Option<&flume_like::Sender<ImportProgress>>,
        cancel: Option<&Arc<std::sync::atomic::AtomicBool>>,
    ) -> anyhow::Result<import::files::ParsedList> {
        let i = &self.0;
        Ok(import::fetch_list_with_options(&input, &i.providers, i.server.as_ref(), &i.http, &i.config.keys, progress, cancel).await?.0)
    }

    async fn songs_with_progress(
        &self,
        songs: Vec<import::keyless::SongLink>,
        progress: Option<&flume_like::Sender<ImportProgress>>,
        cancel: Option<&Arc<std::sync::atomic::AtomicBool>>,
    ) -> Vec<Track> {
        let i = &self.0;
        let dz = i.providers.deezer.clone().unwrap_or_else(|| Arc::new(providers::deezer::Deezer::new(i.http.clone())));
        import::keyless::read_songs_with_progress(&songs, i.providers.spotify.as_ref(), &dz, &i.http, progress, cancel).await
    }

    async fn peek_link(&self, url: &str, src: &import::RemoteSource) -> Option<(String, Option<String>, Option<usize>)> {
        import::keyless::peek_link_meta(&self.0.http, url, src).await
    }

    async fn fill_takeout(
        &self,
        tracks: Vec<Track>,
        progress: Option<&flume_like::Sender<ImportProgress>>,
        cancel: Option<&Arc<std::sync::atomic::AtomicBool>>,
    ) -> Vec<Track> {
        import::keyless::fill_takeout_with_progress(&self.0.http, tracks, progress, cancel).await
    }
}

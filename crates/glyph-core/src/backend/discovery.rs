use crate::{artist, catalog, cover, providers, server_client, Backend};
use futures::StreamExt;
use glyph_protocol::Track;
use std::path::PathBuf;
use std::sync::Arc;

impl Backend {
    pub async fn deezer_playlists(&self, query: String, id: Option<String>) -> anyhow::Result<serde_json::Value> {
        let inner = self.cur();
        self.spawn(async move {
            let server = inner.server.as_ref().ok_or_else(|| anyhow::anyhow!("offline"))?;
            if let Some(id) = id {
                anyhow::ensure!(!id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()), "invalid playlist id");
                let list = server.import(&format!("https://www.deezer.com/playlist/{id}")).await?;
                return Ok(serde_json::to_value(list.tracks)?);
            }
            server.deezer_playlists(&query).await
        }).await?
    }

    pub async fn video_search(
        &self,
        track: &Track,
        query: Option<String>,
    ) -> anyhow::Result<glyph_protocol::VideoSearchResponse> {
        let (inner, track) = (self.cur(), track.clone());
        self.spawn(async move { inner.video_search(&track, query).await })
            .await?
    }

    pub async fn video_resolve(
        &self,
        id: &str,
    ) -> anyhow::Result<glyph_protocol::VideoResolveResponse> {
        let (inner, id) = (self.cur(), id.to_string());
        self.spawn(async move { inner.video_resolve(&id).await })
            .await?
    }

    /// Whether the connected server advertises `capability::TASTE`.
    pub fn server_taste_available(&self) -> bool {
        let inner = self.cur();
        (inner.server_taste || inner.server_taste_engine) && inner.live_server().is_some()
    }

    /// Whether the connected server advertises `capability::TASTE_ENGINE` (`POST /v1/taste/recommend`).
    pub fn server_taste_engine_available(&self) -> bool {
        let inner = self.cur();
        inner.server_taste_engine && inner.live_server().is_some()
    }

    /// Whether the connected server advertises `capability::TASTE_THEME` (`POST /v1/taste/theme`).
    pub fn server_taste_theme_available(&self) -> bool {
        let inner = self.cur();
        inner.server_taste_theme && inner.live_server().is_some()
    }

    /// Shared songs for a searched theme and, with `req.taste`, a personal
    /// theme mix (`POST /v1/taste/theme`). `None` on an older server.
    pub async fn taste_theme(
        &self,
        req: glyph_protocol::TasteThemeRequest,
    ) -> anyhow::Result<Option<glyph_protocol::TasteThemeResponse>> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_theme(&req).await })
            .await?
    }

    /// Fetches fresh theme songs directly from Deezer (editorial playlists,
    /// mood radio, and top tracks of `taste_artists`) without the Glyph server.
    pub async fn local_theme_tracks(
        &self,
        theme: glyph_protocol::MixTheme,
        taste_artists: Vec<String>,
    ) -> Vec<Track> {
        let inner = self.cur();
        self.spawn(async move {
            let dz = inner
                .providers
                .deezer
                .clone()
                .unwrap_or_else(|| Arc::new(providers::deezer::Deezer::new(inner.http.clone())));
            dz.theme_tracks(&theme, &taste_artists).await
        })
        .await
        .unwrap_or_default()
    }

    /// Fetches canonical genres, moods, tags and similar artists for `artists`.
    pub async fn taste_tags(
        &self,
        artists: Vec<String>,
        use_server: bool,
    ) -> anyhow::Result<Vec<glyph_protocol::ArtistTags>> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_tags(artists, use_server).await })
            .await?
    }

    /// Queries server collaborative filtering (when enabled & supported).
    pub async fn taste_collab(
        &self,
        req: glyph_protocol::TasteCollabRequest,
    ) -> anyhow::Result<Option<glyph_protocol::TasteCollabResponse>> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_collab(&req).await })
            .await?
    }

    /// Runs the server-side intent-aware music taste engine (`POST /v1/taste/recommend`).
    pub async fn taste_recommend(
        &self,
        req: glyph_protocol::TasteRecommendRequest,
    ) -> anyhow::Result<Option<glyph_protocol::TasteRecommendResponse>> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_recommend(&req).await })
            .await?
    }

    /// Fetches starter artists and tracks for onboarding taste calibration.
    pub async fn taste_onboarding(
        &self,
    ) -> anyhow::Result<glyph_protocol::OnboardingCatalogResponse> {
        let inner = self.cur();
        self.spawn(async move { inner.taste_onboarding().await })
            .await?
    }

    /// Fans + verified profile of an artist (direct fallback when no server is configured).
    pub async fn artist_stats(&self, name: &str) -> anyhow::Result<Option<catalog::ArtistStats>> {
        let (inner, name) = (self.cur(), name.to_string());
        self.spawn(async move { catalog::artist_stats(&inner.http, &name).await }).await?
    }

    /// Reports a follow/unfollow to the configured Glyph server so Glyph followers count toward fans.
    pub async fn set_artist_follow(&self, name: &str, on: bool) -> Option<u64> {
        let (inner, name) = (self.cur(), name.to_string());
        self.spawn(async move {
            let srv = inner.live_server()?;
            srv.set_artist_follow(&name, on).await.ok()
        })
        .await
        .ok()
        .flatten()
    }

    /// Syncs the user's current followed artist names to the configured Glyph server for fan counting.
    pub async fn sync_artist_follows(&self, names: Vec<String>) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.sync_artist_follows(&names).await;
                }
            })
            .await;
    }

    /// Most liked and most listened-to songs across Glyph listeners.
    pub async fn community_charts(&self, limit: usize) -> server_client::CommunityCharts {
        let inner = self.cur();
        self.spawn(async move {
            let Some(srv) = inner.live_server() else {
                return server_client::CommunityCharts::default();
            };
            srv.community_charts(limit).await.unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    }

    /// Reports a like/unlike to the configured Glyph server for community charts.
    pub async fn set_community_like(&self, track: Track, on: bool) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.set_community_like(&track, on).await;
                }
            })
            .await;
    }

    /// Syncs the listener's liked songs to the configured Glyph server for community charts.
    pub async fn sync_community_likes(&self, tracks: Vec<Track>) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.sync_community_likes(&tracks).await;
                }
            })
            .await;
    }

    /// Reports a play to the configured Glyph server for community charts.
    pub async fn record_community_play(&self, track: Track) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.record_community_play(&track).await;
                }
            })
            .await;
    }

    /// Removes the caller's counted likes and plays from the configured Glyph server.
    pub async fn clear_community_data(&self) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.clear_community_data().await;
                }
            })
            .await;
    }

    /// Reports anonymous satisfied search-click listen feedback to the server.
    pub async fn record_search_pick(&self, req: glyph_protocol::SearchPickRequest) {
        let inner = self.cur();
        let _ = self
            .spawn(async move {
                if let Some(srv) = inner.live_server() {
                    let _ = srv.record_search_pick(&req).await;
                }
            })
            .await;
    }

    /// Batch service-based artist verification + portraits. Uses the server's
    /// `/v1/artists/meta` as the single source of truth when connected, falling
    /// back to direct multi-service checks only in local/no-server mode.
    pub async fn artists_meta(&self, names: Vec<String>) -> anyhow::Result<Vec<glyph_protocol::ArtistMetaItem>> {
        let inner = self.cur();
        self.spawn(async move {
            if names.is_empty() {
                return Ok(Vec::new());
            }
            if let Some(srv) = inner.live_server() {
                if let Ok(resp) = srv.artists_meta(&names).await {
                    return Ok(resp.items);
                }
            }
            let http = inner.http.clone();
            let futs = names.into_iter().map(move |name| {
                let http = http.clone();
                async move { catalog::verify_artist_direct(&http, &name).await }
            });
            Ok(futures::stream::iter(futs).buffer_unordered(4).collect().await)
        })
        .await?
    }

    /// An artist's whole discography (Deezer catalog), newest first.
    pub async fn artist_releases(&self, name: &str) -> anyhow::Result<Vec<providers::deezer::Release>> {
        let (inner, name) = (self.cur(), name.to_string());
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.artist_releases(&name).await
        })
        .await?
    }

    /// Releases of `artists` that came out in the last `days` days, newest
    /// first (Deezer catalog). Artists are asked one after another with a
    /// short pause, so a long follow list stays under the catalog's rate limit.
    pub async fn new_releases(&self, artists: Vec<String>, days: u32) -> anyhow::Result<Vec<providers::deezer::Release>> {
        let inner = self.cur();
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            let (since, today) = (catalog::date_days_ago(days), catalog::date_days_ago(0));
            // A few artists side by side: the per-host throttle in
            // `send_json` keeps Deezer's rate limit, so no pause per artist
            // (40 artists one after another took about 20 s).
            let (since, today) = (&since, &today);
            let mut out: Vec<providers::deezer::Release> = futures::stream::iter(artists)
                .map(|name| {
                    let d = d.clone();
                    async move { d.artist_new_releases(&name, since, today).await.unwrap_or_default() }
                })
                .buffer_unordered(4)
                .concat()
                .await;
            out.sort_by(|a, b| b.released.cmp(&a.released));
            out.dedup_by(|a, b| a.id == b.id);
            Ok(out)
        })
        .await?
    }

    /// The songs of one release.
    pub async fn release_tracks(&self, release: &providers::deezer::Release) -> anyhow::Result<Vec<Track>> {
        let (inner, release) = (self.cur(), release.clone());
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.album_tracks(&release).await
        })
        .await?
    }

    /// Release year + type (album, EP, single) of an album.
    pub async fn album_meta(&self, title: &str, artist: &str) -> anyhow::Result<Option<catalog::AlbumMeta>> {
        let (inner, title, artist) = (self.cur(), title.to_string(), artist.to_string());
        self.spawn(async move { catalog::album_meta(&inner.http, &title, &artist).await }).await?
    }

    /// Songs popular right now (public Deezer chart, cached by the caller).
    pub async fn trending(&self, limit: usize) -> anyhow::Result<Vec<Track>> {
        let inner = self.cur();
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.chart(limit).await
        })
        .await?
    }

    /// The server's cached artist page data (profile, popular songs,
    /// discography, related artists); `None` without a server or when it
    /// does not know the artist. One lookup serves every app for 14 days.
    /// Asks for the same artist at the same time (a hover preload, then the
    /// click) share one request; a found answer is reused for two minutes.
    pub async fn artist_server(&self, name: &str, lang: &str) -> Option<server_client::ServerArtist> {
        type Cell = Arc<tokio::sync::OnceCell<Option<server_client::ServerArtist>>>;
        type Asks = std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Cell)>>;
        static ASKS: std::sync::LazyLock<Asks> = std::sync::LazyLock::new(Default::default);
        const KEEP: std::time::Duration = std::time::Duration::from_secs(120);
        let key = format!("{}|{lang}", name.to_lowercase());
        let cell = {
            let mut asks = ASKS.lock().unwrap_or_else(|e| e.into_inner());
            asks.retain(|_, (at, c)| at.elapsed() < KEEP && !matches!(c.get(), Some(None)));
            asks.entry(key).or_insert_with(|| (std::time::Instant::now(), Arc::default())).1.clone()
        };
        let (inner, name, lang) = (self.cur(), name.to_string(), lang.to_string());
        cell.get_or_init(|| {
            // Only the first ask sends the request; the others wait for it.
            let asked = self.spawn(async move {
                let srv = inner.server.as_ref()?;
                srv.artist(&name, &lang).await.ok().flatten()
            });
            async move { asked.await.ok().flatten() }
        })
        .await
        .clone()
    }

    /// Bio + photo for the artist page (Wikipedia in `lang`, then English).
    pub async fn artist_info(&self, name: &str, lang: &str) -> anyhow::Result<Option<artist::ArtistInfo>> {
        self.artist_info_with_server(name, lang, None).await
    }

    /// Bio + photo + banner for the artist page, reusing an already-fetched
    /// `/v1/artist` payload when available.
    pub async fn artist_info_with_server(
        &self,
        name: &str,
        lang: &str,
        server_info: Option<artist::ServerArtistInfo>,
    ) -> anyhow::Result<Option<artist::ArtistInfo>> {
        let (inner, name, lang) = (self.cur(), name.to_string(), lang.to_string());
        self.spawn(async move {
            artist::lookup_with_server(&inner.http, &name, &lang, server_info, inner.server.as_ref()).await
        })
        .await?
    }

    pub async fn artist_info_low_with_server(
        &self,
        server_info: artist::ServerArtistInfo,
    ) -> anyhow::Result<artist::ArtistInfo> {
        let inner = self.cur();
        self.spawn(async move {
            artist::resolve_server_info_low(&inner.http, &server_info, inner.server.as_ref()).await
        })
        .await
    }

    pub async fn artist_info_medium_with_server(
        &self,
        server_info: artist::ServerArtistInfo,
    ) -> anyhow::Result<artist::ArtistInfo> {
        let inner = self.cur();
        self.spawn(async move {
            artist::resolve_server_info_medium(&inner.http, &server_info, inner.server.as_ref()).await
        })
        .await
    }

    pub async fn artist_photo(&self, name: &str, lang: &str) -> anyhow::Result<Option<PathBuf>> {
        let pair = self.artist_photo_pair(name, lang).await?;
        Ok(if cover::data_saver() { pair.low } else { pair.high.or(pair.medium).or(pair.low) })
    }

    pub async fn artist_photo_pair(&self, name: &str, lang: &str) -> anyhow::Result<artist::ArtistPhotoPair> {
        let (inner, name, lang) = (self.cur(), name.to_string(), lang.to_string());
        self.spawn(async move {
            static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
            // Let the server combine portrait and verification requests before
            // acquiring a slot for image downloads and direct fallbacks.
            let portrait = match inner.live_server() {
                Some(srv) => srv.artists_meta(std::slice::from_ref(&name)).await.ok()
                    .and_then(|resp| resp.items.into_iter().next()),
                None => None,
            };
            let _permit = SLOTS.acquire().await?;
            if let Some(item) = portrait {
                if let Some(u) = item.photo {
                    let pair = artist::fetch_photo_pair(
                        &inner.http, &u, item.photo_low.as_deref(), item.photo_medium.as_deref(), inner.server.as_ref(),
                    ).await;
                    if pair.low.is_some() || pair.medium.is_some() || pair.high.is_some() {
                        return Ok(pair);
                    }
                }
            }
            // 2. Direct real portrait fallback (Deezer, then Wikipedia).
            if let Ok(pair) = artist::portrait_pair(&inner.http, &name).await {
                if pair.low.is_some() || pair.medium.is_some() || pair.high.is_some() {
                    return Ok(pair);
                }
            }
            if let Ok(Some(info)) = artist::lookup(&inner.http, &name, &lang).await {
                let pair = artist::ArtistPhotoPair { low: info.image_low, medium: info.image_medium, high: info.image };
                if pair.low.is_some() || pair.medium.is_some() || pair.high.is_some() {
                    return Ok(pair);
                }
            }
            // 3. Last-resort release/song artwork fallback so the artist tile is never blank.
            Ok(artist::fallback_cover_pair(&inner.http, &name).await)
        }).await?
    }

    /// Whether radio can actually deliver something. With a server the single
    /// source of truth is its `/v1/similar` (a wrong or missing Last.fm key
    /// leaves it empty, and the UI greys the switch out); without one the app's
    /// own providers answer.
    pub async fn radio_available(&self) -> anyhow::Result<bool> {
        let inner = self.cur();
        if inner.server.is_none() {
            // Own Last.fm key or the Deezer related-artist fallback.
            return Ok(true);
        }
        self.spawn(async move {
            let Some(server) = &inner.server else { return true };
            // Canonical, always-known track: an empty answer means the server
            // side of radio is not configured.
            matches!(server.similar("Daft Punk", "Get Lucky").await, Ok(r) if !r.tracks.is_empty())
        })
        .await
    }

    /// Radio: similar tracks (Last.fm track.getSimilar), not yet resolved.
    pub async fn similar(&self, track: &Track) -> anyhow::Result<Vec<Track>> {
        let (inner, track) = (self.cur(), track.clone());
        self.spawn(async move {
            // Server (Last.fm there) -> own Last.fm key -> Deezer related
            // artists (needs no key), so radio always has something.
            if let Some(server) = &inner.server {
                match server.similar(&track.artist, &track.title).await {
                    Ok(r) if !r.tracks.is_empty() => return Ok(r.tracks),
                    Ok(_) => {}
                    Err(e) => tracing::info!("server similar unavailable, falling back: {e:#}"),
                }
            }
            if let Some(lf) = &inner.providers.lastfm {
                match lf.similar(&track.artist, &track.title).await {
                    Ok(v) if !v.is_empty() => return Ok(v),
                    Ok(_) => {}
                    Err(e) => tracing::info!("Last.fm similar failed, falling back: {e:#}"),
                }
            }
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.related_tracks(&track).await
        })
        .await?
    }

    /// Artists similar to `artist`: the app's own Last.fm key first, then
    /// Deezer's related artists (needs no key). Empty when nothing is known.
    pub async fn similar_artists(&self, artist: &str) -> anyhow::Result<Vec<String>> {
        let (inner, artist) = (self.cur(), artist.to_string());
        self.spawn(async move {
            if let Some(lf) = &inner.providers.lastfm {
                match lf.similar_artists(&artist).await {
                    Ok(v) if !v.is_empty() => return Ok(v),
                    Ok(_) => {}
                    Err(e) => tracing::info!("Last.fm similar artists failed, falling back: {e:#}"),
                }
            }
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            d.related_artists(&artist).await
        })
        .await?
    }
}

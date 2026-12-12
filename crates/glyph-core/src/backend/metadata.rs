use crate::{cover, downloads, import, lyrics, lyricsearch, providers, rating, Backend, Lyrics};
use glyph_protocol::Track;
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl Backend {
    pub async fn lyrics(&self, track: &Track) -> anyhow::Result<Option<Lyrics>> {
        let (inner, track_owned, ratings) = (self.cur(), track.clone(), self.ratings.clone());
        let res = self.spawn(async move { inner.lyrics(&track_owned).await }).await??;
        if let Some(ly) = &res {
            let mut text = ly.plain.clone().unwrap_or_default();
            for line in &ly.synced {
                text.push('\n');
                text.push_str(&line.text);
            }
            rating::remember_lyrics(&ratings, track, &text, ly.instrumental);
        }
        Ok(res)
    }

    /// Songs whose lyrics contain `query` (a remembered line), with the line.
    pub async fn search_lyrics(&self, query: &str) -> anyhow::Result<Vec<lyricsearch::LyricHit>> {
        let (inner, q) = (self.cur(), query.trim().to_string());
        self.spawn(async move {
            let d = match &inner.providers.deezer {
                Some(d) => d.clone(),
                None => Arc::new(providers::deezer::Deezer::new(inner.http.clone())),
            };
            lyricsearch::search(&inner.http, &d, &q, 5).await
        })
        .await?
    }

    /// Other versions of a song's lyrics (LyricsPlus, lrc.red, LRCLIB),
    /// Apple Music first, then word-synced, for when the shown ones are wrong.
    /// Saved versions show at once; they are looked up again in the
    /// background once a day.
    pub async fn lyrics_candidates(&self, track: &Track) -> anyhow::Result<Vec<Lyrics>> {
        let (inner, track) = (self.cur(), track.clone());
        let key = lyrics::cache_key(&track);
        let saved = inner.lyrics_cache.get_alts(&key);
        if let Some((mut items, true, age)) = saved.clone() {
            if age >= lyrics::ALTS_RECHECK_SECS {
                self.refresh_lyrics_versions(&track);
            }
            items.sort_by(Lyrics::better_first);
            return Ok(items);
        }
        let res = self.spawn(async move { inner.fetch_all_lyrics(&track).await }).await?;
        match (res, saved) {
            (Ok(v), _) => Ok(v),
            (Err(e), Some((mut items, _, _))) => {
                tracing::debug!("lyrics versions lookup failed, showing saved ones: {e:#}");
                items.sort_by(Lyrics::better_first);
                Ok(items)
            }
            (Err(e), None) => Err(e),
        }
    }

    /// Looks up every version of the song's lyrics in the background and
    /// saves them, so "Other versions" needs no waiting.
    fn refresh_lyrics_versions(&self, track: &Track) {
        if let Some(rt) = self.rt.as_ref() {
            let (inner, track) = (self.cur(), track.clone());
            rt.spawn(async move { inner.fetch_all_lyrics(&track).await });
        }
    }

    /// The user picked these lyrics for `track`: they stay its lyrics.
    pub fn pin_lyrics(&self, track: &Track, lyrics: &Lyrics) {
        self.cur().lyrics_cache.put_pinned(&lyrics::cache_key(track), lyrics);
    }

    /// Local path of the (cached, size-normalised) cover, following the
    /// fallback chain provider → Spotify/Deezer → Cover Art Archive.
    /// `None` = UI draws a generated ASCII pattern.
    pub async fn cover(&self, track: &Track) -> anyhow::Result<Option<PathBuf>> {
        Ok(self.cover_with_meta(track).await?.map(|r| r.path))
    }

    pub async fn cover_with_meta(&self, track: &Track) -> anyhow::Result<Option<cover::CoverResult>> {
        if let Some(p) = self.own_cover(track) {
            return Ok(Some(cover::CoverResult { path: p, album: None, cover_url: None }));
        }
        let (inner, t) = (self.cur(), track.clone());
        let found = self.spawn(async move { inner.covers.get_with_meta(&t).await }).await??;
        // A downloaded song whose cover was missing when it was saved keeps
        // the one found now, so it shows offline from then on.
        if let Some(f) = &found {
            self.keep_download_cover(track, &f.path);
        }
        Ok(found)
    }

    pub async fn cover_low_with_meta(&self, track: &Track) -> anyhow::Result<Option<cover::CoverResult>> {
        if let Some(p) = self.own_cover(track) {
            return Ok(Some(cover::CoverResult { path: p, album: None, cover_url: None }));
        }
        let (inner, t) = (self.cur(), track.clone());
        let found = self.spawn(async move { inner.covers.get_low_with_meta(&t).await }).await??;
        if let Some(f) = &found {
            self.keep_download_cover(track, &f.path);
        }
        Ok(found)
    }

    pub async fn cover_medium_with_meta(&self, track: &Track) -> anyhow::Result<Option<cover::CoverResult>> {
        if cover::data_saver() {
            return Ok(None);
        }
        if let Some(p) = self.own_cover(track) {
            return Ok(Some(cover::CoverResult { path: p, album: None, cover_url: None }));
        }
        let (inner, t) = (self.cur(), track.clone());
        let found = self.spawn(async move { inner.covers.get_medium_with_meta(&t).await }).await??;
        if let Some(f) = &found {
            self.keep_download_cover(track, &f.path);
        }
        Ok(found)
    }

    pub async fn cover_high_with_meta(&self, track: &Track) -> anyhow::Result<Option<cover::CoverResult>> {
        if cover::data_saver() {
            return Ok(None);
        }
        if let Some(p) = self.own_cover(track) {
            return Ok(Some(cover::CoverResult { path: p, album: None, cover_url: None }));
        }
        let (inner, t) = (self.cur(), track.clone());
        let found = self.spawn(async move { inner.covers.get_high_with_meta(&t).await }).await??;
        if let Some(f) = &found {
            self.keep_download_cover(track, &f.path);
        }
        Ok(found)
    }

    pub fn cover_pair_on_disk(&self, track: &Track) -> cover::CoverPair {
        if let Some(p) = self.own_cover(track) {
            return cover::CoverPair { low: Some(p.clone()), medium: Some(p.clone()), high: Some(p) };
        }
        self.cur().covers.cached_pair(track)
    }

    /// Copies `src` as the kept cover of `track` when it is a downloaded song
    /// that has none yet. Returns the kept file.
    fn keep_download_cover(&self, track: &Track, src: &Path) -> Option<PathBuf> {
        if !self.downloads.contains(track) {
            return None;
        }
        let kept = downloads::kept_cover_path(track);
        if kept.is_file() {
            return Some(kept);
        }
        match downloads::keep_cover(track, src) {
            Ok(()) => Some(kept),
            Err(e) => {
                tracing::debug!("could not keep cover of download: {e:#}");
                None
            }
        }
    }

    /// A cover the app keeps itself: local files, imports and downloaded songs.
    fn own_cover(&self, track: &Track) -> Option<PathBuf> {
        if let Some(p) = self.local.cover(track) {
            return Some(p);
        }
        if self.imports.contains(track) {
            let p = import::local::cover_path(&self.imports, track);
            if p.is_file() {
                return Some(p);
            }
        }
        if self.downloads.contains(track) {
            let p = downloads::kept_cover_path(track);
            if p.is_file() {
                return Some(p);
            }
            // Saved before its cover was found (or while offline): any cover
            // in the cache becomes the kept one, without the network.
            if let Some(src) = self.cur().covers.cached_any(track) {
                return self.keep_download_cover(track, &src).or(Some(src));
            }
        }
        None
    }

    /// A cover that is already on this device (own covers or the cover cache).
    /// Never asks the network, so it answers right away.
    pub fn cover_on_disk(&self, track: &Track) -> Option<PathBuf> {
        self.own_cover(track).or_else(|| self.cur().covers.cached_now(track))
    }

    /// How long the server still asks us to wait before the next cover lookup.
    pub fn covers_busy_for(&self) -> Option<std::time::Duration> {
        self.cur().covers.busy_for()
    }

    /// Progressively resolves missing album / upgraded cover metadata via the cover chain.
    pub async fn resolve_track_meta(&self, track: &Track) -> anyhow::Result<Option<(Option<String>, Option<String>)>> {
        let (inner, track) = (self.cur(), track.clone());
        self.spawn(async move { inner.covers.resolve_meta(&track).await }).await?
    }
}

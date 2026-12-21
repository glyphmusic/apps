//! Artist and album pages, photos and verification caches.

use super::{err, now_s, Res, C};
use crate::controller::Core;
use crate::dto;
use futures::{FutureExt, StreamExt};
use glyph_core::providers::deezer::Release;
use glyph_protocol::{SearchEvent, Track};
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::{Duration, Instant};

/// The page as the UI shows it; `info` stays null until the lookup answers.
struct ArtistBuild {
    name: String,
    tracks: Vec<Track>,
    loading: bool,
    songs_done: bool,
    info_loading: bool,
    info: Option<Value>,
    stats: Option<glyph_core::catalog::ArtistStats>,
    similar: Vec<String>,
    similar_artists: Vec<glyph_protocol::ArtistMetaItem>,
    releases: Vec<Release>,
    tags: Vec<String>,
    links: Vec<glyph_core::server_client::ServerArtistLink>,
    total_songs: Option<u32>,
    total_releases: Option<u32>,
}

impl ArtistBuild {
    fn json(&self) -> Value {
        let has_meta = self.info.is_some()
            || self.stats.is_some()
            || !self.tags.is_empty()
            || !self.links.is_empty()
            || self.total_songs.is_some()
            || self.total_releases.is_some();
        let info = if !has_meta {
            Value::Null
        } else {
            let mut v = self.info.clone().unwrap_or_else(|| json!({ "name": self.name, "bio": Value::Null, "photo": Value::Null, "links": [] }));
            let fans = self.stats.as_ref().map(|s| s.fans).filter(|f| *f > 0);
            v["fans"] = json!(fans);
            v["verified"] = json!(self.stats.as_ref().is_some_and(|s| s.verified));
            if !self.tags.is_empty() {
                v["tags"] = json!(self.tags);
            }
            if !self.links.is_empty() {
                v["links"] = json!(self.links);
            }
            if let Some(n) = self.total_songs {
                v["total_songs"] = json!(n);
            }
            if let Some(n) = self.total_releases {
                v["total_releases"] = json!(n);
            }
            v
        };
        json!({
            "name": self.name, "tracks": self.tracks, "loading": self.loading, "info_loading": self.info_loading, "info": info,
            "similar": self.similar, "similar_artists": self.similar_artists,
            "releases": self.releases.iter().map(dto::release).collect::<Vec<_>>(),
        })
    }
}

/// Artist pages loaded lately, in memory and on disk (`page_cache`).
/// Opening one again shows it at once instead of asking six services again.
pub(super) fn artist_pages() -> &'static crate::page_cache::PageCache {
    static PAGES: std::sync::LazyLock<crate::page_cache::PageCache> =
        std::sync::LazyLock::new(|| crate::page_cache::PageCache::new("artists", 32));
    &PAGES
}

/// Album track lists loaded lately (title + artist).
fn album_pages() -> &'static crate::page_cache::PageCache {
    static PAGES: std::sync::LazyLock<crate::page_cache::PageCache> =
        std::sync::LazyLock::new(|| crate::page_cache::PageCache::new("albums", 64));
    &PAGES
}

/// An artist page this young is shown without asking again.
const ARTIST_FRESH_S: u64 = 30 * 60;
const ARTIST_PARTIAL_FRESH_S: u64 = 5 * 60;
/// Older ones still show first while the page loads again behind them.
const ARTIST_KEEP_S: u64 = 14 * 24 * 3600;
/// Album track lists rarely change.
const ALBUM_FRESH_S: u64 = 7 * 24 * 3600;

/// Drops the remembered pages from memory under memory pressure.
pub(crate) fn trim_artist_cache() {
    artist_pages().trim();
    album_pages().trim();
}

/// A release from the server's artist page in the app's own shape.
fn server_release(r: glyph_core::server_client::ServerRelease, artist: &str) -> Release {
    let year = r.released.as_deref().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok()).filter(|y| *y > 1900);
    Release {
        id: r.id,
        title: r.title,
        artist: artist.to_string(),
        cover_url: r.cover_url,
        year,
        released: r.released,
        kind: r.record_type.as_deref().and_then(glyph_core::catalog::AlbumKind::parse).unwrap_or(glyph_core::catalog::AlbumKind::Album),
        tracks: r.tracks,
    }
}

/// `quiet`: an older copy of the page shows already; only the finished page
/// replaces it (half-loaded steps would make it jump).
fn artist_event(core: &Core, page: &std::sync::Mutex<ArtistBuild>, quiet: bool) {
    if quiet {
        return;
    }
    let v = page.lock().unwrap_or_else(|e| e.into_inner()).json();
    core.emit("artist", v);
}

/// Preserves already-cached artist media and metadata when a background refresh
/// transiently fails to re-fetch them, so a banner, portrait, or fan count never
/// disappears after already being displayed.
fn preserve_cached_artist_info(fresh: &mut Value, cached: &Value) {
    let Some(old_info) = cached.get("info").and_then(Value::as_object) else {
        return;
    };
    if fresh.get("info").is_none_or(Value::is_null) {
        fresh["info"] = Value::Object(old_info.clone());
        return;
    }
    let Some(new_info) = fresh.get_mut("info").and_then(Value::as_object_mut) else {
        return;
    };
    let is_empty_str = |v: Option<&Value>| match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        _ => false,
    };
    for key in ["photo", "photo_medium", "photo_low", "banner", "banner_medium", "banner_low", "bio"] {
        if is_empty_str(new_info.get(key)) && !is_empty_str(old_info.get(key)) {
            if let Some(old_v) = old_info.get(key) {
                new_info.insert(key.into(), old_v.clone());
            }
        }
    }
    if new_info.get("fans").and_then(Value::as_u64).unwrap_or(0) == 0 {
        if let Some(old_fans) = old_info.get("fans").and_then(Value::as_u64).filter(|n| *n > 0) {
            new_info.insert("fans".into(), json!(old_fans));
        }
    }
    for key in ["links", "tags"] {
        let new_empty = new_info.get(key).and_then(Value::as_array).is_none_or(Vec::is_empty);
        if new_empty {
            if let Some(old_arr) = old_info.get(key).and_then(Value::as_array).filter(|a| !a.is_empty()) {
                new_info.insert(key.into(), Value::Array(old_arr.clone()));
            }
        }
    }
    for key in ["total_songs", "total_releases"] {
        if new_info.get(key).is_none_or(Value::is_null) {
            if let Some(old_v) = old_info.get(key).filter(|v| !v.is_null()) {
                new_info.insert(key.into(), old_v.clone());
            }
        }
    }
}

/// Opens the artist profile: the songs, the facts and the discography load
/// side by side; every part that is ready goes to the UI as an `artist` event.
/// `quiet`: not remembered in the sidebar (restoring a page or background preload).
pub async fn artist(core: C<'_>, name: String, quiet: Option<bool>) -> Res<Value> {
    // The caller selected one profile. Its name can contain credit separators.
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err("no artist".into());
    }
    let is_quiet = quiet.unwrap_or(false);
    // Artist pages show in the sidebar next to the lists.
    if !is_quiet {
        {
            let mut st = core.st();
            st.library.push_recent_artist_page(&name, None);
            st.library.record_use(&glyph_core::Library::artist_id(&name), 0.25, now_s());
        }
        core.library_changed_soon();
    }
    let lang = core.st().config.resolved_language().to_string();
    let data_saver = core.st().config.storage.data_saver;
    let cache_key = format!("v8|{}|{lang}|ds={}", name.to_lowercase(), u8::from(data_saver));
    let cached = artist_pages().get(&cache_key).filter(|(age, _)| *age < ARTIST_KEEP_S);
    if let Some((age, v)) = &cached {
        let has_bio = v["info"]["bio"].as_str().is_some_and(|s| !s.trim().is_empty());
        let complete = has_bio && v["catalog_complete"] != false;
        let fresh_for = if complete { ARTIST_FRESH_S } else { ARTIST_PARTIAL_FRESH_S };
        if *age < fresh_for {
            return Ok(v.clone());
        }
        core.emit("artist", v.clone());
    }
    // An opening during playback preload still records the visit, but shares
    // all subsequent work, including image downloads and fallback searches.
    type Request = tokio::sync::OnceCell<Res<Value>>;
    static REQUESTS: LazyLock<Mutex<std::collections::HashMap<String, Weak<Request>>>> = LazyLock::new(Default::default);
    let request = {
        let mut requests = REQUESTS.lock().unwrap_or_else(|e| e.into_inner());
        requests.retain(|_, entry| entry.strong_count() > 0);
        let entry = requests.entry(cache_key.clone()).or_default();
        entry.upgrade().unwrap_or_else(|| {
            let request = Arc::new(Request::new());
            *entry = Arc::downgrade(&request);
            request
        })
    };
    request
        .get_or_init(|| load_artist(core.clone(), name, lang, data_saver, cache_key, cached, is_quiet))
        .await
        .clone()
}

async fn load_artist(
    core: Arc<Core>, name: String, lang: String, data_saver: bool,
    cache_key: String, cached: Option<(u64, Value)>, is_quiet: bool,
) -> Res<Value> {
    let refresh = cached.is_some();
    let suppress_partial = refresh || is_quiet;
    // Offline or still starting: the older copy is better than nothing.
    let b = match (core.backend_or_err(), &cached) {
        (Ok(b), _) => b,
        (Err(_), Some((_, v))) => return Ok(v.clone()),
        (Err(e), None) => return Err(e),
    };
    let page = std::sync::Mutex::new(ArtistBuild {
        name: name.clone(),
        tracks: vec![],
        loading: true,
        songs_done: false,
        info_loading: true,
        info: None,
        stats: None,
        similar: vec![],
        similar_artists: vec![],
        releases: vec![],
        tags: vec![],
        links: vec![],
        total_songs: None,
        total_releases: None,
    });
    let lock = || page.lock().unwrap_or_else(|e| e.into_inner());
    // The server owns the complete artist catalog (popular + album tracks,
    // discography, related artists, service-based verification, total song
    // count) and caches/incrementally updates it for every app.
    let from_server = tokio::time::timeout(Duration::from_secs(10), b.artist_server(&name, &lang)).await.ok().flatten();
    let catalog_complete = from_server.as_ref().map(|s| s.catalog_complete);
    let server_info = from_server.as_ref().map(|s| glyph_core::artist::ServerArtistInfo {
        bio: s.bio.clone(),
        url: s.url.clone(),
        photo: s.photo.clone(),
        photo_low: s.photo_low.clone(),
        photo_medium: s.photo_medium.clone(),
        banner: s.banner.clone(),
        banner_low: s.banner_low.clone(),
        banner_medium: s.banner_medium.clone(),
    });
    let (mut have_songs, mut have_stats, mut have_similar, mut have_releases) = (false, false, false, false);
    // The server's own picture links show at once (straight from the CDN)
    // while the sharp copies download into the cache.
    let mut shown_remote = false;
    if let Some(mut s) = from_server {
        // Seed persistent local verified cache (both true and false) from server.
        {
            let mut entries = Vec::with_capacity(2 + s.similar_artists.len());
            entries.push((name.to_lowercase(), s.verified));
            if !s.name.trim().is_empty() {
                entries.push((s.name.trim().to_lowercase(), s.verified));
            }
            for sim in &s.similar_artists {
                if let Some(v) = sim.verified {
                    let k = sim.name.trim().to_lowercase();
                    if !k.is_empty() {
                        entries.push((k, v));
                    }
                }
            }
            put_verified_entries(entries);
        }
        b.apply_cached_ratings(&mut s.top);
        b.remember_ratings(&s.top);
        let mut p = lock();
        if !s.top.is_empty() {
            p.tracks = s.top;
            p.songs_done = true;
            p.loading = false;
            have_songs = true;
        }
        p.stats = Some(glyph_core::catalog::ArtistStats { fans: s.fans.unwrap_or(0), verified: s.verified });
        have_stats = true;
        if !s.tags.is_empty() {
            p.tags = s.tags;
        }
        if !s.links.is_empty() {
            p.links = s.links;
        }
        p.total_songs = s.total_songs;
        p.total_releases = s.total_releases;
        if p.info.is_none() {
            use glyph_protocol::images::{low_banner_url, low_quality_url, medium_banner_url, medium_quality_url};
            let web = |u: &Option<String>| u.as_deref().map(str::trim).filter(|u| u.starts_with("https://")).map(str::to_string);
            let photo_low = web(&s.photo_low).or_else(|| web(&s.photo).map(|u| low_quality_url(&u)));
            let banner_low = web(&s.banner_low).or_else(|| web(&s.banner).map(|u| low_banner_url(&u))).or_else(|| photo_low.clone());
            let (photo_medium, banner_medium) = if data_saver {
                (None, None)
            } else {
                let pm = web(&s.photo_medium).or_else(|| web(&s.photo).map(|u| medium_quality_url(&u)));
                let bm = web(&s.banner_medium).or_else(|| web(&s.banner).map(|u| medium_banner_url(&u))).or_else(|| pm.clone());
                (pm, bm)
            };
            shown_remote = banner_low.is_some() || banner_medium.is_some();
            // The text is known now too: it never waits for the pictures.
            if shown_remote || s.bio.as_deref().is_some_and(|b| !b.trim().is_empty()) {
                let url = s.url.clone().unwrap_or_default();
                let links: Vec<Value> = if url.is_empty() { vec![] } else { vec![json!({ "label": "Wikipedia", "url": url })] };
                p.info = Some(json!({
                    "name": name,
                    "bio": s.bio.clone().unwrap_or_default(),
                    "photo": Value::Null,
                    "photo_low": photo_low,
                    "photo_medium": photo_medium,
                    "banner": Value::Null,
                    "banner_low": banner_low,
                    "banner_medium": banner_medium,
                    "links": links,
                }));
            }
        }
        let similar: Vec<String> = s.similar.into_iter().filter(|n| !n.eq_ignore_ascii_case(&name)).collect();
        if !similar.is_empty() {
            p.similar = similar;
            have_similar = true;
        }
        let similar_artists: Vec<glyph_protocol::ArtistMetaItem> = s
            .similar_artists
            .into_iter()
            .filter(|a| !a.name.eq_ignore_ascii_case(&name))
            .collect();
        if !similar_artists.is_empty() {
            p.similar_artists = similar_artists;
        }
        if !s.releases.is_empty() {
            p.releases = s.releases.into_iter().map(|r| server_release(r, &name)).collect();
            have_releases = true;
        }
        if let Some((_, old)) = &cached {
            // An open About dialog should receive new text before the local
            // artwork downloads or the fallback song search have completed.
            if old["info"]["bio"].as_str().is_none_or(|b| b.trim().is_empty())
                && s.bio.as_deref().is_some_and(|b| !b.trim().is_empty())
            {
                let mut preview = old.clone();
                preview["info"]["bio"] = json!(s.bio);
                if !p.links.is_empty() {
                    preview["info"]["links"] = json!(p.links);
                }
                drop(p);
                core.emit("artist", preview);
            }
        } else {
            drop(p);
            artist_event(&core, &page, false);
        }
    }
    // Load the discography once alongside search. The song fallback can join
    // that lookup or use releases already supplied by the server.
    let releases = async {
        if !have_releases {
            if let Ok(v) = b.artist_releases(&name).await {
                lock().releases = v;
                artist_event(&core, &page, suppress_partial);
            }
        }
    }.shared();
    let song_releases = releases.clone();
    // Songs (direct/no-server fallback only): search + fill from releases when few hits came back.
    let songs = async {
        if have_songs {
            return;
        }
        let mut found: Vec<Track> = Vec::new();
        let mut titles = std::collections::HashSet::new();
        let mut stream = b.search(&name);
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(Some(ev)) = tokio::time::timeout(left, stream.next()).await else { break };
            match ev {
                SearchEvent::Results { tracks, .. } => {
                    let mut changed = false;
                    for tr in tracks {
                        if glyph_core::dedupe::by_artist(&tr.artist, &name) && titles.insert(glyph_core::dedupe::normalize_title(&tr.title)) {
                            found.push(tr);
                            changed = true;
                        }
                    }
                    if changed {
                        let mut p = lock();
                        let first = p.tracks.is_empty();
                        p.tracks = found.clone();
                        drop(p);
                        artist_event(&core, &page, refresh || (is_quiet && !first));
                    }
                }
                SearchEvent::Done => break,
                _ => {}
            }
        }
        // Pull unique songs from releases whenever search returned few songs (direct mode).
        if found.len() < 20 {
            song_releases.await;
            let albums: Vec<_> = lock().releases.iter().take(12).cloned().collect();
            // Overlap requests but retain release order and first-match deduplication.
            let requests: Vec<_> = albums.iter().map(|r| b.release_tracks(r)).collect();
            let mut lists = futures::stream::iter(requests).buffered(3);
            while let Some(result) = lists.next().await {
                let Ok(tracks) = result else { continue };
                let first = found.is_empty();
                found.extend(tracks.into_iter().filter(|tr| titles.insert(glyph_core::dedupe::normalize_title(&tr.title))));
                if found.len() >= 40 {
                    break;
                }
                if first && !found.is_empty() {
                    lock().tracks = found.clone();
                    artist_event(&core, &page, suppress_partial);
                }
            }
        }
        if found.is_empty() {
            let st = core.st();
            let mut push_local = |tr: &Track| {
                if glyph_core::dedupe::by_artist(&tr.artist, &name)
                    && titles.insert(glyph_core::dedupe::normalize_title(&tr.title))
                {
                    found.push(tr.clone());
                }
            };
            for tr in &st.library.liked {
                push_local(tr);
            }
            for pl in &st.library.playlists {
                for tr in &pl.tracks {
                    push_local(tr);
                }
            }
            for item in &st.library.recent {
                if let Some(tr) = item.track() {
                    push_local(tr);
                }
            }
        }
        {
            let mut p = lock();
            if p.tracks.len() < found.len() {
                p.tracks = found;
            }
            p.songs_done = true;
            p.loading = false;
        }
        artist_event(&core, &page, suppress_partial);
    };
    let stats = async {
        if have_stats {
            return;
        }
        let local_follow = u64::from(core.st().library.is_following(&name));
        match b.artist_stats(&name).await {
            Ok(Some(mut s)) => {
                s.fans = s.fans.saturating_add(local_follow);
                lock().stats = Some(s);
                artist_event(&core, &page, suppress_partial);
            }
            _ if local_follow > 0 => {
                lock().stats = Some(glyph_core::catalog::ArtistStats { fans: local_follow, verified: false });
                artist_event(&core, &page, suppress_partial);
            }
            _ => {}
        }
    };
    let similar = async {
        if have_similar {
            return;
        }
        if let Ok(v) = b.similar_artists(&name).await {
            // The artist itself is never its own suggestion.
            lock().similar = v.into_iter().filter(|n| !n.eq_ignore_ascii_case(&name)).collect();
            artist_event(&core, &page, suppress_partial);
        }
    };
    let info = async {
        // Phase 1: fast low-quality preview so the hero banner & portrait appear
        // almost immediately. Under Data Saver this is the only network fetch
        // (while any locally cached high-res files are still reused in Phase 2).
        if let Some(sa) = server_info.clone().filter(|_| !shown_remote) {
            if let Ok(low_info) = b.artist_info_low_with_server(sa).await {
                let photo_low = low_info.image_low.as_ref().map(|p| crate::host::asset_url(p));
                let banner_low = low_info.banner_low.as_ref().map(|p| crate::host::asset_url(p)).or_else(|| photo_low.clone());
                let links: Vec<Value> = if low_info.url.is_empty() { vec![] } else { vec![json!({ "label": "Wikipedia", "url": low_info.url })] };
                {
                    let mut p = lock();
                    p.info = Some(json!({
                        "name": name,
                        "bio": low_info.about,
                        "photo": Value::Null,
                        "photo_low": photo_low,
                        "banner": Value::Null,
                        "banner_low": banner_low,
                        "links": links,
                    }));
                }
                artist_event(&core, &page, suppress_partial);
            }
        }

        // Phase 2: full high-resolution photo & banner (under Data Saver this
        // never downloads high-res, but still surfaces locally cached high-res).
        let res = b.artist_info_with_server(&name, &lang, server_info).await;
        {
            let mut p = lock();
            p.info_loading = false;
            p.loading = !p.songs_done && p.tracks.is_empty();
            if let Ok(Some(i)) = res {
                let photo_low = i.image_low.as_ref().map(|p| crate::host::asset_url(p));
                let banner_low = i.banner_low.as_ref().map(|p| crate::host::asset_url(p)).or_else(|| photo_low.clone());
                let photo_medium = i.image_medium.as_ref().map(|p| crate::host::asset_url(p));
                let banner_medium = i.banner_medium.as_ref().map(|p| crate::host::asset_url(p));
                let photo = i.image.as_ref().map(|p| crate::host::asset_url(p)).or_else(|| photo_medium.clone()).or_else(|| photo_low.clone());
                let banner = i.banner.as_ref().map(|p| crate::host::asset_url(p)).or_else(|| photo.clone()).or_else(|| banner_medium.clone()).or_else(|| banner_low.clone());
                let links: Vec<Value> = if i.url.is_empty() { vec![] } else { vec![json!({ "label": "Wikipedia", "url": i.url })] };
                p.info = Some(json!({
                    "name": name,
                    "bio": i.about,
                    "photo": photo,
                    "photo_low": photo_low,
                    "photo_medium": photo_medium,
                    "banner": banner,
                    "banner_low": banner_low,
                    "banner_medium": banner_medium,
                    "links": links,
                }));
            }
        }
        artist_event(&core, &page, suppress_partial);
    };
    futures::join!(songs, stats, similar, releases, info);
    {
        let mut p = lock();
        p.loading = false;
        p.info_loading = false;
    }
    let mut v = lock().json();
    v["catalog_complete"] = json!(catalog_complete);
    if let Some((_, old)) = &cached {
        preserve_cached_artist_info(&mut v, old);
    }
    // A page without songs (all lookups failed, offline) is not kept, and
    // never replaces an older one that had songs.
    if v["tracks"].as_array().is_some_and(|t| !t.is_empty()) {
        artist_pages().put(&cache_key, &v);
    } else if let Some((_, old)) = cached {
        return Ok(old);
    }
    if suppress_partial {
        core.emit("artist", v.clone());
    }
    Ok(v)
}

/// The artist's picture for tiles, without loading the page. `None`: none known.
pub async fn artist_photo(core: C<'_>, name: String) -> Res<Option<String>> {
    let b = core.backend_or_err()?;
    let lang = core.st().config.resolved_language().to_string();
    let name = name.trim().to_owned();
    Ok(b.artist_photo(&name, &lang).await.map_err(err)?.map(|p| crate::host::asset_url(&p)))
}

/// Low, medium, and high resolution cached artist portraits (`medium`/`high` are `null` under Data Saver).
pub async fn artist_photo_pair(core: C<'_>, name: String) -> Res<Value> {
    let b = core.backend_or_err()?;
    let lang = core.st().config.resolved_language().to_string();
    let name = name.trim().to_owned();
    let pair = b.artist_photo_pair(&name, &lang).await.map_err(err)?;
    Ok(json!({
        "low": pair.low.as_ref().map(|p| crate::host::asset_url(p)),
        "medium": pair.medium.as_ref().map(|p| crate::host::asset_url(p)),
        "high": pair.high.as_ref().map(|p| crate::host::asset_url(p)),
    }))
}

const VERIFIED_CACHE_FILE: &str = "artist-verified-v1.json";
const VERIFIED_TTL_S: u64 = 14 * 86_400;
const VERIFIED_MAX_ENTRIES: usize = 2000;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct VerifiedEntry {
    verified: bool,
    #[serde(default)]
    saved_at_s: u64,
}

fn verified_now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn verified_is_fresh(e: &VerifiedEntry, now: u64) -> bool {
    e.saved_at_s == 0 || now.saturating_sub(e.saved_at_s) < VERIFIED_TTL_S
}

fn verified_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, VerifiedEntry>> {
    static KNOWN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, VerifiedEntry>>> =
        std::sync::OnceLock::new();
    KNOWN.get_or_init(|| {
        let path = glyph_core::paths::cache_dir().join(VERIFIED_CACHE_FILE);
        let now = verified_now_s();
        let mut map: std::collections::HashMap<String, VerifiedEntry> =
            glyph_core::paths::read_json(&path).unwrap_or_default();
        map.retain(|_, v| verified_is_fresh(v, now));
        std::sync::Mutex::new(map)
    })
}

fn get_verified_entry(key: &str) -> Option<bool> {
    let now = verified_now_s();
    verified_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
        .filter(|e| verified_is_fresh(e, now))
        .map(|e| e.verified)
}

fn put_verified_entries(entries: Vec<(String, bool)>) {
    if entries.is_empty() {
        return;
    }
    let now = verified_now_s();
    let snap: Option<std::collections::HashMap<String, VerifiedEntry>> = {
        let mut k = verified_cache().lock().unwrap_or_else(|e| e.into_inner());
        let mut dirty = false;
        for (key, verified) in entries {
            if key.is_empty() {
                continue;
            }
            let unchanged = k.get(&key).is_some_and(|e| e.verified == verified && verified_is_fresh(e, now));
            if !unchanged {
                k.insert(key, VerifiedEntry { verified, saved_at_s: now });
                dirty = true;
            }
        }
        if dirty {
            k.retain(|_, v| verified_is_fresh(v, now));
            if k.len() > VERIFIED_MAX_ENTRIES {
                let mut by_age: Vec<(String, u64)> = k.iter().map(|(key, v)| (key.clone(), v.saved_at_s)).collect();
                by_age.sort_by_key(|(_, ts)| *ts);
                let drop_n = k.len() - VERIFIED_MAX_ENTRIES;
                for (key, _) in by_age.into_iter().take(drop_n) {
                    k.remove(&key);
                }
            }
            Some(k.clone())
        } else {
            None
        }
    };
    if let Some(snap) = snap {
        let path = glyph_core::paths::cache_dir().join(VERIFIED_CACHE_FILE);
        std::thread::spawn(move || {
            let _ = glyph_core::paths::write_json(&path, &snap);
        });
    }
}

/// Drops cached artist-verification lookups under memory pressure (disk cache stays intact).
pub(crate) fn trim_verified_cache(aggressive: bool) {
    let mut k = verified_cache().lock().unwrap_or_else(|e| e.into_inner());
    if aggressive || k.len() > 512 {
        k.clear();
        k.shrink_to_fit();
    }
}

/// Batch service-based artist verification + portrait lookup. Uses the server's
/// `/v1/artists/meta` as the single source of truth; transient errors (`None`)
/// are never cached as `false`, while definitive `true`/`false` answers persist locally.
pub async fn artists_meta(core: C<'_>, names: Vec<String>) -> Res<Vec<glyph_protocol::ArtistMetaItem>> {
    let mut cleaned: Vec<(String, String)> = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();
    for raw in names {
        let who = raw.trim().to_owned();
        let key = who.to_lowercase();
        if !key.is_empty() && seen_keys.insert(key.clone()) {
            cleaned.push((who, key));
        }
    }
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }

    let mut out: Vec<glyph_protocol::ArtistMetaItem> = Vec::with_capacity(cleaned.len());
    let mut missing: Vec<String> = Vec::new();
    let now = verified_now_s();
    {
        let k = verified_cache().lock().unwrap_or_else(|e| e.into_inner());
        for (who, key) in &cleaned {
            if let Some(v) = k.get(key).filter(|e| verified_is_fresh(e, now)).map(|e| e.verified) {
                out.push(glyph_protocol::ArtistMetaItem { name: who.clone(), photo: None, photo_low: None, photo_medium: None, verified: Some(v) });
            } else {
                missing.push(who.clone());
            }
        }
    }
    if missing.is_empty() {
        return Ok(out);
    }

    let data_saver = core.st().config.storage.data_saver;
    let b = core.backend_or_err()?;
    let mut fetched = b.artists_meta(missing).await.map_err(err)?;
    let mut to_save = Vec::new();
    for item in &mut fetched {
        if let Some(u) = item.photo.as_deref() {
            let high = glyph_protocol::images::high_quality_url(u);
            let low = item
                .photo_low
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| glyph_protocol::images::low_quality_url(&high));
            let medium = item
                .photo_medium
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| glyph_protocol::images::medium_quality_url(&high));
            item.photo_low = Some(low.clone());
            item.photo_medium = Some(if data_saver { low.clone() } else { medium });
            item.photo = Some(if data_saver { low } else { high });
        }
        if let Some(v) = item.verified {
            let key = item.name.trim().to_lowercase();
            if !key.is_empty() {
                to_save.push((key, v));
            }
        }
    }
    put_verified_entries(to_save);
    out.extend(fetched);
    Ok(out)
}

/// Is the artist verified? Uses the same server-backed batch lookup + persistent cache.
pub async fn artist_verified(core: C<'_>, name: String) -> Res<bool> {
    let who = name.trim().to_owned();
    let key = who.to_lowercase();
    if key.is_empty() {
        return Ok(false);
    }
    if let Some(v) = get_verified_entry(&key) {
        return Ok(v);
    }
    let items = artists_meta(core, vec![who]).await?;
    Ok(items.into_iter().next().and_then(|i| i.verified).unwrap_or(false))
}

/// The songs of an album: from the catalog, else a search for "artist album".
/// The songs of an album; kept a week (`album_pages`), and an older copy is
/// used when the lookup finds nothing (offline, a service down).
pub async fn album(core: C<'_>, title: String, artist: String) -> Res<Vec<Track>> {
    let artist = glyph_core::dedupe::primary_artist(&artist);
    let key = format!("{}|{}", title.trim().to_lowercase(), artist.trim().to_lowercase());
    let cached: Option<(u64, Vec<Track>)> = album_pages()
        .get(&key)
        .and_then(|(age, v)| Some((age, serde_json::from_value::<Vec<Track>>(v).ok()?)))
        .filter(|(_, t)| !t.is_empty());
    if let Some((age, tracks)) = &cached {
        if *age < ALBUM_FRESH_S {
            return Ok(tracks.clone());
        }
    }
    match album_lookup(core, &title, &artist).await {
        Ok(found) if !found.is_empty() => {
            album_pages().put(&key, &json!(found));
            Ok(found)
        }
        other => match cached {
            Some((_, tracks)) => Ok(tracks),
            None => other,
        },
    }
}

async fn album_lookup(core: C<'_>, title: &str, artist: &str) -> Res<Vec<Track>> {
    let b = core.backend_or_err()?;
    let (title, artist) = (title.to_string(), artist.to_string());
    // The server's cached discography first; the catalog itself when it has none.
    let lang = core.st().config.resolved_language().to_string();
    let from_server: Vec<Release> = tokio::time::timeout(Duration::from_secs(4), b.artist_server(&artist, &lang))
        .await
        .ok()
        .flatten()
        .map(|s| s.releases.into_iter().map(|r| server_release(r, &artist)).collect())
        .unwrap_or_default();
    let releases = if from_server.iter().any(|r| r.title.eq_ignore_ascii_case(&title)) {
        from_server
    } else {
        b.artist_releases(&artist).await.unwrap_or_default()
    };
    if let Some(r) = releases.iter().find(|r| r.title.eq_ignore_ascii_case(&title)) {
        if let Ok(tracks) = b.release_tracks(r).await {
            if !tracks.is_empty() {
                return Ok(tracks);
            }
        }
    }
    let mut stream = b.search(&format!("{artist} {title}"));
    let mut found: Vec<Track> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok(Some(ev)) = tokio::time::timeout(left, stream.next()).await else { break };
        match ev {
            SearchEvent::Results { tracks, .. } => {
                for t in tracks {
                    if t.album.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&title)) && glyph_core::dedupe::by_artist(&t.artist, &artist) {
                        let n = glyph_core::dedupe::normalize_title(&t.title);
                        if !found.iter().any(|x| glyph_core::dedupe::normalize_title(&x.title) == n) {
                            found.push(t);
                        }
                    }
                }
            }
            SearchEvent::Done => break,
            _ => {}
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::preserve_cached_artist_info;
    use serde_json::json;

    #[test]
    fn preserve_cached_artist_info_keeps_missing_fields_and_prefers_fresh() {
        let cached = json!({
            "name": "Daft Punk",
            "info": {
                "name": "Daft Punk",
                "bio": "French electronic duo.",
                "photo": "asset://photo.webp",
                "banner": "asset://banner.webp",
                "fans": 6900000,
                "links": [{ "label": "Wikipedia", "url": "https://en.wikipedia.org/wiki/Daft_Punk" }],
                "tags": ["electronic"]
            }
        });
        let mut fresh_missing = json!({
            "name": "Daft Punk",
            "info": {
                "name": "Daft Punk",
                "bio": null,
                "photo": null,
                "banner": null,
                "fans": null,
                "links": [],
                "tags": []
            }
        });
        preserve_cached_artist_info(&mut fresh_missing, &cached);
        assert_eq!(fresh_missing["info"]["photo"], json!("asset://photo.webp"));
        assert_eq!(fresh_missing["info"]["banner"], json!("asset://banner.webp"));
        assert_eq!(fresh_missing["info"]["bio"], json!("French electronic duo."));
        assert_eq!(fresh_missing["info"]["fans"], json!(6900000));
        assert_eq!(fresh_missing["info"]["tags"], json!(["electronic"]));

        let mut fresh_present = json!({
            "name": "Daft Punk",
            "info": {
                "name": "Daft Punk",
                "photo": "asset://new-photo.webp",
                "banner": "asset://new-banner.webp",
                "fans": 7000000
            }
        });
        preserve_cached_artist_info(&mut fresh_present, &cached);
        assert_eq!(fresh_present["info"]["photo"], json!("asset://new-photo.webp"));
        assert_eq!(fresh_present["info"]["banner"], json!("asset://new-banner.webp"));
        assert_eq!(fresh_present["info"]["fans"], json!(7000000));
    }
}

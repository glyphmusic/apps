//! Track availability, lyrics and cover artwork.

use super::{err, Res, C};
use crate::dto;
use glyph_core::dedupe::ui_track_key;
use glyph_protocol::Track;
use serde_json::{json, Value};

/// Batch-checks which tracks are currently marked unavailable globally.
pub async fn unavailable_tracks(core: C<'_>, tracks: Vec<Track>) -> Vec<String> {
    core.query_unavailable(tracks).await
}

/// Returns the locally cached set of unavailable track keys (for initial UI hydrate).
pub fn unavailable_state(core: C<'_>) -> Vec<String> {
    core.unavailable_keys()
}

/// The lyrics to show now. Better ones from a slow source follow as a `lyrics`
/// event marked `better`: the page keeps what a plugin gave or the user picked.
pub async fn lyrics(core: C<'_>, track: Track) -> Res<Option<Value>> {
    let b = core.backend_or_err()?;
    let (now, later) = b.lyrics_now(&track).await.map_err(err)?;
    let offset = core.st().library.lyrics_offset(&track);
    if let Some(later) = later {
        let core = core.clone();
        crate::rt::spawn(async move {
            let Some(better) = later.await else { return };
            let key = ui_track_key(&track);
            // Another song by now: these are saved and show next time.
            if core.player_dto().current.is_none_or(|t| ui_track_key(&t) != key) {
                return;
            }
            let offset = core.st().library.lyrics_offset(&track);
            core.emit("lyrics", json!({ "key": key, "lyrics": dto::lyrics(&better, offset), "loading": false, "better": true }));
        });
    }
    Ok(now.map(|l| dto::lyrics(&l, offset)))
}

/// A cover already on this device (downloaded songs, local files, the cover
/// cache). Never waits for the network, so the UI asks it before queueing.
pub fn cover_local(core: C, track: Track) -> Option<String> {
    let b = core.backend()?;
    b.cover_on_disk(&track).map(|p| p.to_string_lossy().into_owned())
}

/// Low, medium, and high resolution covers already cached on disk (zero network).
pub fn cover_local_pair(core: C, track: Track) -> Value {
    let pair = core.backend().map(|b| b.cover_pair_on_disk(&track)).unwrap_or_default();
    json!({
        "low": pair.low.map(|p| p.to_string_lossy().into_owned()),
        "medium": pair.medium.map(|p| p.to_string_lossy().into_owned()),
        "high": pair.high.map(|p| p.to_string_lossy().into_owned()),
    })
}

/// Error text when the server asked us to slow down: `cover_busy:<ms>`. The UI
/// then tries again quietly after that time instead of showing "no cover".
pub const COVER_BUSY: &str = "cover_busy";

fn finish_cover_res(core: C<'_>, track: &Track, res: glyph_core::cover::CoverResult) -> String {
    if res.album.is_some() || res.cover_url.is_some() {
        let changed = {
            let mut st = core.st();
            st.library.backfill_track_meta(track, res.album.as_deref(), res.cover_url.as_deref())
        };
        if changed {
            core.library_changed_soon();
        }
    }
    res.path.to_string_lossy().into_owned()
}

pub async fn cover_path(core: C<'_>, track: Track) -> Res<Option<String>> {
    let b = core.backend_or_err()?;
    let Some(res) = b.cover_with_meta(&track).await.map_err(err)? else {
        if let Some(wait) = b.covers_busy_for() {
            return Err(format!("{COVER_BUSY}:{}", wait.as_millis()));
        }
        return Ok(None);
    };
    Ok(Some(finish_cover_res(core, &track, res)))
}

/// Fast low-quality cover (~200 px) for immediate display and Data Saver.
pub async fn cover_low_path(core: C<'_>, track: Track) -> Res<Option<String>> {
    let b = core.backend_or_err()?;
    let Some(res) = b.cover_low_with_meta(&track).await.map_err(err)? else {
        if let Some(wait) = b.covers_busy_for() {
            return Err(format!("{COVER_BUSY}:{}", wait.as_millis()));
        }
        return Ok(None);
    };
    Ok(Some(finish_cover_res(core, &track, res)))
}

/// Medium-quality cover (~512 px) loaded between low and high. Returns `None` under Data Saver.
pub async fn cover_medium_path(core: C<'_>, track: Track) -> Res<Option<String>> {
    if core.st().config.storage.data_saver {
        return Ok(None);
    }
    let b = core.backend_or_err()?;
    let Some(res) = b.cover_medium_with_meta(&track).await.map_err(err)? else {
        if let Some(wait) = b.covers_busy_for() {
            return Err(format!("{COVER_BUSY}:{}", wait.as_millis()));
        }
        return Ok(None);
    };
    Ok(Some(finish_cover_res(core, &track, res)))
}

/// High-quality cover (up to 1000 px). Returns `None` under Data Saver.
pub async fn cover_high_path(core: C<'_>, track: Track) -> Res<Option<String>> {
    if core.st().config.storage.data_saver {
        return Ok(None);
    }
    let b = core.backend_or_err()?;
    let Some(res) = b.cover_high_with_meta(&track).await.map_err(err)? else {
        if let Some(wait) = b.covers_busy_for() {
            return Err(format!("{COVER_BUSY}:{}", wait.as_millis()));
        }
        return Ok(None);
    };
    Ok(Some(finish_cover_res(core, &track, res)))
}

pub async fn track_album(core: C<'_>, track: Track) -> Res<Option<String>> {
    let b = core.backend_or_err()?;
    let Some((cover_url, album)) = b.resolve_track_meta(&track).await.map_err(err)? else {
        return Ok(None);
    };
    let changed = {
        let mut st = core.st();
        st.library.backfill_track_meta(&track, album.as_deref(), cover_url.as_deref())
    };
    if changed {
        core.library_changed_soon();
    }
    Ok(album)
}

//! "Not the right one" workflow: fetch replacement candidates, play and scrub
//! the full song of any candidate, save the listener's personal override +
//! re-download the chosen version immediately, and submit the vote to the
//! server's consensus store.

use crate::controller::Core;
use glyph_audio::{PlayerController, PlayerEvent, Status};
use glyph_protocol::{
    MatchAlternativesResponse, PlaybackSource, ProviderId, Track, WrongMatchReportRequest,
    WrongMatchReportResponse,
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const PREWARM_CANDIDATES: usize = 3;
const RESOLVED_CACHE_MAX: usize = 48;

struct PreviewSlot {
    player: Option<Arc<PlayerController>>,
    seq: u64,
    warm_seq: u64,
    active_key: Option<String>,
    active_duration: f64,
    resolved_cache: HashMap<String, PlaybackSource>,
}

static PREVIEW: OnceLock<Mutex<PreviewSlot>> = OnceLock::new();

fn slot() -> &'static Mutex<PreviewSlot> {
    PREVIEW.get_or_init(|| {
        Mutex::new(PreviewSlot {
            player: None,
            seq: 0,
            warm_seq: 0,
            active_key: None,
            active_duration: 0.0,
            resolved_cache: HashMap::new(),
        })
    })
}

fn provider_slug(p: ProviderId) -> String {
    serde_json::to_value(p)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".into())
}

fn candidate_key(t: &Track) -> String {
    format!("{}:{}", provider_slug(t.source), t.id)
}

fn track_duration_s(t: &Track) -> f64 {
    t.duration_ms.map(|ms| ms as f64 / 1000.0).unwrap_or(0.0)
}

fn emit_preview(
    core: &Core,
    key: Option<&str>,
    status: &str,
    position: f64,
    duration: f64,
    error: Option<&str>,
) {
    core.emit(
        "wrong_song_preview",
        json!({
            "key": key,
            "status": status,
            "position": position,
            "duration": duration,
            "error": error,
        }),
    );
}

fn ensure_player_warm() {
    let has_player = slot().lock().unwrap_or_else(|e| e.into_inner()).player.is_some();
    if has_player {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("glyph-wrong-song-warm".into())
        .spawn(|| {
            if let Ok(p) = PlayerController::new() {
                let mut g = slot().lock().unwrap_or_else(|e| e.into_inner());
                if g.player.is_none() {
                    g.player = Some(Arc::new(p));
                }
            }
        });
}

fn stream_url(source: &PlaybackSource) -> Option<&str> {
    match source {
        PlaybackSource::Stream { url, .. } | PlaybackSource::Preview { url, .. }
            if url.starts_with("http://") || url.starts_with("https://") =>
        {
            Some(url.as_str())
        }
        _ => None,
    }
}

async fn resolve_candidate(
    backend: &Arc<glyph_core::Backend>,
    track: &Track,
    preview_url: Option<&str>,
) -> Result<PlaybackSource, String> {
    if track.source == ProviderId::YouTube && backend.account().is_none() {
        return backend.resolve_exact(track).await.map_err(|e| e.to_string())?
            .map(|r| r.source).ok_or_else(|| "invalid video id".into());
    }
    let key = candidate_key(track);
    if let Some(cached) = slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .resolved_cache
        .get(&key)
        .cloned()
    {
        return Ok(cached);
    }

    let http_url = preview_url
        .map(str::trim)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"));

    // For YouTube, prefer resolve_exact first so local r-dlp/yt-dlp mode is
    // respected (and server mode returns the proxy URL in 0ms without a network
    // round-trip). For other providers, use a provided HTTP URL immediately.
    let source = if track.source != ProviderId::YouTube {
        if let Some(url) = http_url {
            PlaybackSource::Stream {
                provider: track.source,
                url: url.to_string(),
                mime: None,
            }
        } else {
            match backend.resolve_exact(track).await {
                Ok(Some(resolved)) => resolved.source,
                Ok(None) => return Err("no stream available for this candidate".into()),
                Err(e) => return Err(e.to_string()),
            }
        }
    } else {
        match backend.resolve_exact(track).await {
            Ok(Some(resolved)) => resolved.source,
            Ok(None) => match http_url {
                Some(url) => PlaybackSource::Stream {
                    provider: track.source,
                    url: url.to_string(),
                    mime: None,
                },
                None => return Err("no stream available for this candidate".into()),
            },
            Err(e) => match http_url {
                Some(url) => PlaybackSource::Stream {
                    provider: track.source,
                    url: url.to_string(),
                    mime: None,
                },
                None => return Err(e.to_string()),
            },
        }
    };

    let mut g = slot().lock().unwrap_or_else(|e| e.into_inner());
    if g.resolved_cache.len() >= RESOLVED_CACHE_MAX {
        g.resolved_cache.clear();
    }
    g.resolved_cache.insert(key, source.clone());
    Ok(source)
}

/// Fetches candidate replacement matches for `track` (server + local fallback)
/// and warms up the top candidates in the background so playback starts faster.
pub async fn alternatives(
    core: &Arc<Core>,
    track: Track,
    query: Option<String>,
) -> Result<MatchAlternativesResponse, String> {
    ensure_player_warm();
    let backend = core.backend_or_err()?;
    let resp = backend
        .match_alternatives(&track, query)
        .await
        .map_err(|e| e.to_string())?;

    let warm_seq = {
        let mut g = slot().lock().unwrap_or_else(|e| e.into_inner());
        g.warm_seq = g.warm_seq.wrapping_add(1);
        g.warm_seq
    };

    // Pre-resolve and prewarm the first few non-current candidates in the
    // background so clicking play starts almost immediately.
    let to_warm: Vec<(Track, Option<String>)> = resp
        .alternatives
        .iter()
        .filter(|a| a.tag.as_deref() != Some("current"))
        .chain(resp.alternatives.iter().filter(|a| a.tag.as_deref() == Some("current")))
        .take(PREWARM_CANDIDATES)
        .map(|a| (a.track.clone(), a.preview_url.clone()))
        .collect();

    if !to_warm.is_empty() {
        let backend_warm = backend.clone();
        crate::rt::spawn(async move {
            for (cand, url) in to_warm {
                if slot().lock().unwrap_or_else(|e| e.into_inner()).warm_seq != warm_seq {
                    return;
                }
                if let Ok(source) = resolve_candidate(&backend_warm, &cand, url.as_deref()).await {
                    if let Some(http_url) = stream_url(&source) {
                        glyph_audio::http::prewarm(http_url.to_string());
                    }
                }
            }
        });
    }

    Ok(resp)
}

/// Stops any running candidate playback.
pub fn preview_stop(core: &Arc<Core>) {
    let player = {
        let mut g = slot().lock().unwrap_or_else(|e| e.into_inner());
        g.seq = g.seq.wrapping_add(1);
        g.active_key = None;
        g.active_duration = 0.0;
        g.player.clone()
    };
    if let Some(p) = player {
        p.stop();
    }
    emit_preview(core, None, "stopped", 0.0, 0.0, None);
}

/// Seeks inside the currently playing candidate track.
pub fn preview_seek(core: &Arc<Core>, position: f64) {
    if !position.is_finite() {
        return;
    }
    let (player, key, fallback_dur) = {
        let g = slot().lock().unwrap_or_else(|e| e.into_inner());
        (g.player.clone(), g.active_key.clone(), g.active_duration)
    };
    let (Some(player), Some(key)) = (player, key) else {
        return;
    };
    let st = player.state();
    let dur = st
        .duration
        .map(|d| d.as_secs_f64())
        .filter(|&d| d > 0.0)
        .unwrap_or(fallback_dur);
    let clamped = if dur > 0.0 {
        position.clamp(0.0, dur)
    } else {
        position.max(0.0)
    };
    player.seek(Duration::from_secs_f64(clamped));
    let status = match st.status {
        Status::Loading => "loading",
        Status::Playing => "playing",
        Status::Paused => "paused",
        Status::Ended | Status::Idle => "stopped",
    };
    emit_preview(core, Some(&key), status, clamped, dur, None);
}

/// Plays the full song of a candidate replacement track.
pub async fn preview_start(
    core: &Arc<Core>,
    track: Track,
    preview_url: Option<String>,
) -> Result<(), String> {
    let key = candidate_key(&track);
    let fallback_dur = track_duration_s(&track);
    let (seq, old_player) = {
        let mut g = slot().lock().unwrap_or_else(|e| e.into_inner());
        g.seq = g.seq.wrapping_add(1);
        g.active_key = Some(key.clone());
        g.active_duration = fallback_dur;
        (g.seq, g.player.clone())
    };
    if let Some(p) = old_player {
        p.prepare_switch();
        p.stop();
    }
    // Pause main playback so candidate audio never collides with the active song.
    if let Some(main) = &core.player {
        if main.state().status == Status::Playing {
            main.pause();
        }
    }
    emit_preview(core, Some(&key), "loading", 0.0, fallback_dur, None);

    let backend = core.backend_or_err()?;
    let source = match resolve_candidate(&backend, &track, preview_url.as_deref()).await {
        Ok(src) => src,
        Err(msg) => {
            emit_preview(core, Some(&key), "error", 0.0, fallback_dur, Some(&msg));
            return Err(msg);
        }
    };

    // Abort if the user already stopped or switched to another candidate while loading.
    let player = {
        let mut g = slot().lock().unwrap_or_else(|e| e.into_inner());
        if g.seq != seq {
            return Ok(());
        }
        if g.player.is_none() {
            let p = PlayerController::new().map_err(|e| e.to_string())?;
            g.player = Some(Arc::new(p));
        }
        g.player.clone().unwrap()
    };

    let vol = core
        .player
        .as_ref()
        .map(|p| p.state().volume)
        .unwrap_or_else(|| core.st().config.player.volume);
    player.set_volume(vol);
    player.load(track.clone(), source);
    player.play();

    let core_task = core.clone();
    let key_task = key.clone();
    crate::rt::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(150));
        loop {
            tick.tick().await;
            if slot().lock().unwrap_or_else(|e| e.into_inner()).seq != seq {
                return;
            }
            // Drain events first to catch decode/network errors or natural end.
            while let Ok(ev) = player.events().try_recv() {
                match ev {
                    PlayerEvent::Ended => {
                        player.stop();
                        emit_preview(&core_task, None, "stopped", 0.0, 0.0, None);
                        return;
                    }
                    PlayerEvent::Error(msg) => {
                        player.stop();
                        emit_preview(&core_task, Some(&key_task), "error", 0.0, fallback_dur, Some(&msg));
                        return;
                    }
                    _ => {}
                }
            }
            let st = player.state();
            let pos = st.position.as_secs_f64();
            let dur = st
                .duration
                .map(|d| d.as_secs_f64())
                .filter(|&d| d > 0.0)
                .unwrap_or(fallback_dur);
            if dur > 0.0 {
                slot().lock().unwrap_or_else(|e| e.into_inner()).active_duration = dur;
            }
            let status = match st.status {
                Status::Loading => "loading",
                Status::Playing => "playing",
                Status::Paused => "paused",
                Status::Ended | Status::Idle => "stopped",
            };
            emit_preview(&core_task, Some(&key_task), status, pos, dur, None);
            if status == "stopped" && pos > 0.0 {
                return;
            }
        }
    });

    Ok(())
}

/// Applies the user's chosen replacement locally, removes any old wrong download,
/// starts downloading the newly selected version immediately, reloads playback
/// if this track is currently playing, and submits the vote to the server
/// consensus store (never switching other users on a single vote).
pub async fn select(
    core: &Arc<Core>,
    original: Track,
    chosen: Track,
    wrong_provider: Option<ProviderId>,
    wrong_id: Option<String>,
) -> Result<WrongMatchReportResponse, String> {
    preview_stop(core);
    let backend = core.backend_or_err()?;

    // 1. Save personal pinned override so playback & downloads use `chosen` right away,
    //    and remember it with the account so every device plays it.
    backend.set_pinned_match(&original, &chosen);
    core.st().library.song_matches.insert(
        glyph_core::sync::track_id(&original),
        glyph_core::library::SongMatch { original: original.clone(), chosen: chosen.clone() },
    );
    core.library_changed();

    // 2. A downloaded song is downloaded again in the new version; one that
    //    was not downloaded is only played from the new version (no download).
    let was_downloaded = backend.can_download() && backend.remove_download(&original);
    backend.clear_stream_cache_for(&original);
    core.emit_library();
    if was_downloaded {
        crate::storage::download_tracks(core, vec![original.clone()], false);
    }

    // 4. If this track is currently playing/loaded, switch playback seamlessly.
    let is_current = core
        .st()
        .current
        .as_ref()
        .is_some_and(|c| glyph_core::dedupe::track_key(c) == glyph_core::dedupe::track_key(&original));
    if is_current {
        core.start_track(original.clone());
    }

    // 5. Submit anonymous vote to the server (stored without switching everyone
    //    until enough distinct listeners agree & the server verifies it).
    let report = backend
        .report_wrong_match(WrongMatchReportRequest {
            track: original.clone(),
            wrong_provider,
            wrong_id,
            chosen: chosen.clone(),
        })
        .await
        .ok()
        .flatten()
        .unwrap_or(WrongMatchReportResponse {
            recorded: false,
            promoted: false,
            votes: 0,
            threshold: 3,
        });

    if report.promoted {
        core.toast_sub("toast.wrong_song_promoted", &original.title, "ok");
    } else if was_downloaded {
        core.toast_sub("toast.wrong_song_saved", &original.title, "ok");
    } else {
        core.toast_sub("toast.wrong_song_used", &original.title, "ok");
    }

    Ok(report)
}

/// Versions picked on other devices of the account (synced in the library)
/// are used here too: playback, and a download of that song if there is one.
/// Songs already set to that version are left alone.
pub fn apply_synced(core: &Arc<Core>) {
    let Some(backend) = core.backend() else { return };
    let matches: Vec<glyph_core::library::SongMatch> = core.st().library.song_matches.values().cloned().collect();
    let mut redownload = Vec::new();
    for m in matches {
        let same = backend
            .pinned_match(&m.original)
            .is_some_and(|p| p.source == m.chosen.source && p.id == m.chosen.id);
        if same {
            continue;
        }
        backend.set_pinned_match(&m.original, &m.chosen);
        if backend.can_download() && backend.remove_download(&m.original) {
            redownload.push(m.original.clone());
        }
    }
    if !redownload.is_empty() {
        core.emit_library();
        crate::storage::download_tracks(core, redownload, false);
    }
}

//! The commands the Svelte UI calls (`backend().call(name, args)`).
//! Arguments arrive in snake_case, as the UI writes them. The full list the
//! UI uses is in `glyph-ui/src/lib/api/demo*.ts`; `docs/TAURI.md` says
//! which ones are here yet.

mod artists;
mod feeds;
mod library;
mod search;
mod tracks;

use crate::controller::{Core, PlayFrom};
use glyph_core::Config;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::sync::Arc;

pub use artists::{album, artist, artist_photo, artist_photo_pair, artist_verified, artists_meta};
pub(crate) use artists::{trim_artist_cache, trim_verified_cache};
pub use feeds::{follow_changed, home, load_feeds, reload_feeds};
pub(crate) use feeds::{forget_saved_mixes, settle_mixes, ForgetMixes};
pub use library::{
    clear_liked, folder_create, folder_delete, folder_rename, folder_set, follow, hide_artist,
    hide_sidebar, like, like_many, list_insert, list_opened, lyrics_offset, pin, playlist_add,
    playlist_saves, playlist_check_feedback, playlist_create, playlist_create_from_mix, playlist_delete, playlist_move, playlist_purge, playlist_remove,
    playlist_remove_many, playlist_rename, playlist_restore, playlist_set_smart_tracks, recent_remove, recent_remove_track,
    save_album, search_history_add, search_history_remove, search_pick_feedback, set_follow,
};
pub(crate) use library::{is_member_playlist, on_community_toggle};
pub use search::{deezer_playlists, paste_kind, release_search, search, search_more, search_paste_kind};
pub(crate) use search::{forget_theme_mixes, mix_tracks};
pub use tracks::{
    cover_high_path, cover_local, cover_local_pair, cover_low_path, cover_medium_path, cover_path,
    lyrics, track_album, unavailable_state, unavailable_tracks, COVER_BUSY,
};

type Res<T = ()> = Result<T, String>;
type C<'a> = &'a Arc<Core>;

fn err(e: impl Into<anyhow::Error>) -> String {
    glyph_core::errors::format_coded(&e.into(), glyph_errors::codes::GX_CFG_002)
}

fn hidden_artist(lib: &glyph_core::Library, credit: &str) -> bool {
    !lib.hidden_artists.is_empty() && lib.hidden_artists.iter().any(|h| glyph_core::dedupe::by_artist(credit, h))
}

fn now_s() -> u64 {
    glyph_core::paths::now_unix()
}

fn scope_of(core: &Core) -> std::path::PathBuf {
    core.st().library.storage_path.0.clone().unwrap_or_else(glyph_core::Library::guest_path)
}

// ---- start ----

pub fn sound_frames(core: C, source: glyph_protocol::ProviderId, id: String) -> Value {
    if !core.st().config.taste.enabled {
        return Value::Null;
    }
    core.player.as_ref().map_or(Value::Null, |p| serde_json::json!(p.sound_frames(source, id)))
}

/// "Stats for nerds": what plays right now, as the player sees it. Links can
/// be signed, so only their host and quality leave this function.
pub async fn playback_stats(core: C<'_>) -> Value {
    use glyph_audio::http::Delivery;
    let Some(rx) = core.player.as_ref().map(|p| p.stats()) else { return Value::Null };
    let wait = std::time::Duration::from_millis(800);
    let Ok(Ok(s)) = tokio::time::timeout(wait, rx.recv_async()).await else { return Value::Null };
    let stream = s.stream.map(|s| {
        let media = s.media;
        let delivery = media.map(|m| m.source.delivery);
        let link = reqwest::Url::parse(&s.url).ok().filter(|u| matches!(u.scheme(), "http" | "https"));
        let bytes = media.and_then(|m| m.source.bytes).or(s.loaded.map(|l| l.1));
        let secs = s.duration.map(|d| d.as_secs_f64()).filter(|d| *d > 0.0);
        json!({
            "delivery": delivery.map(|d| match d { Delivery::File => "file", Delivery::Cache => "cache", Delivery::Network => "network" }),
            "host": link.as_ref().and_then(|u| u.host_str()),
            "quality": link.as_ref().and_then(|u| u.query_pairs().find(|(k, _)| k == "quality").map(|(_, v)| v.into_owned())),
            "path": link.is_none().then(|| s.url.strip_prefix("file://").unwrap_or(&s.url)),
            "mime": s.mime,
            "container": media.and_then(|m| m.source.container),
            "codec": media.and_then(|m| m.codec),
            "bits": media.and_then(|m| m.bits),
            "channels": media.and_then(|m| m.channels),
            "sample_rate": s.rate,
            "bytes": bytes,
            "bitrate": bytes.zip(secs).map(|(b, d)| (b as f64 * 8.0 / d).round()),
            "loaded": s.loaded.map(|l| l.0),
            "buffer": s.buffer.map(|b| b.as_secs_f64()),
            "stalls": s.stalls,
            "lufs": s.loudness.map(|l| l.lufs),
            "peak_db": s.loudness.map(|l| l.peak_db),
            "gain_db": s.gain_db,
        })
    });
    json!({
        "player": s.backend.map(|b| match b { glyph_audio::BackendKind::Native => "native", glyph_audio::BackendKind::Embed => "embed" }),
        "stream": stream,
        "output": s.output.map(|o| json!({ "name": o.name, "sample_rate": o.rate, "channels": o.channels })),
    })
}

pub fn snapshot(core: C) -> Value {
    core.snapshot()
}

// ---- playback ----

pub fn play(core: C, tracks: Vec<Track>, index: usize, context: Option<String>, from: Option<PlayFrom>) {
    core.play_list_from(tracks, index, context, from.unwrap_or_default());
}

pub fn play_shuffled(core: C, tracks: Vec<Track>, context: Option<String>, from: Option<PlayFrom>) {
    core.play_shuffled(tracks, context, from.unwrap_or_default());
}

pub fn previous_song(core: C) {
    core.previous_song();
}

pub fn play_recent(core: C) {
    core.play_recent();
}

pub fn toggle_play(core: C) {
    core.toggle_play();
}

pub fn pause(core: C) {
    core.pause();
}

pub fn resume(core: C) {
    core.resume();
}

pub fn next(core: C) {
    core.next(false);
}

pub fn previous(core: C) {
    core.previous();
}

pub fn seek(core: C, position: f64) {
    core.seek(position);
}

pub fn set_volume(core: C, volume: f32) {
    core.set_volume(volume);
}

pub fn toggle_mute(core: C) {
    core.toggle_mute();
}

pub fn set_shuffle(core: C, on: bool) {
    core.set_shuffle(on);
}

pub fn set_repeat(core: C, mode: String) {
    core.set_repeat(&mode);
}

pub fn set_loop(core: C, a: Option<f64>, b: Option<f64>) {
    core.set_loop(a, b);
}

// ---- queue ----

pub fn queue_add(core: C, tracks: Vec<Track>, next: bool) {
    core.queue_add(tracks, next);
}

pub fn queue_remove(core: C, index: usize) {
    core.queue_remove(index);
}

pub fn queue_move(core: C, from: usize, to: usize) {
    core.queue_move(from, to);
}

pub fn queue_jump(core: C, index: usize) {
    core.queue_jump(index);
}

pub fn queue_clear(core: C) -> Option<u32> {
    core.clear_upcoming(true)
}

// ---- settings, system ----

/// Applies `cfg` to in-memory state, player, theme icon, disk, UI events, and backend sync.
pub(crate) async fn commit_config(core: &Arc<Core>, mut cfg: Config, preserve_player_controls: bool) -> Res {
    let (stats_was, shuffle_was, taste_was, community_was) = {
        let mut st = core.st();
        let was = (
            st.config.stats.enabled,
            st.config.playback.shuffle,
            st.config.taste.clone(),
            st.config.sharing.community_charts,
        );
        if preserve_player_controls {
            // Volume, shuffle and repeat are the player's own: the UI's copy may be older.
            cfg.player.volume = st.config.player.volume;
            cfg.player.shuffle = st.config.player.shuffle;
            cfg.player.repeat = st.config.player.repeat.clone();
        }
        // What this device keeps for itself (Settings > Account > Sync).
        glyph_core::settings_sync::update_kept(&mut cfg, &st.config);
        st.config = cfg.clone();
        was
    };
    if shuffle_was != cfg.playback.shuffle {
        core.apply_shuffle_style();
    }
    if stats_was != cfg.stats.enabled {
        crate::discover::on_stats_toggle(core, cfg.stats.enabled);
    }
    if taste_was != cfg.taste {
        crate::taste::on_taste_config_changed(core, &taste_was, &cfg.taste);
    }
    on_community_toggle(core, community_was, cfg.sharing.community_charts);
    crate::settings::apply_to_player(core, &cfg);
    core.config_changed();
    crate::deck::sync(core);
    crate::theme_icon::sync_host_icon(core);
    if let Some(b) = core.backend() {
        b.set_config(cfg).await.map_err(err)?;
    }
    Ok(())
}

pub async fn set_config(core: C<'_>, config: Value) -> Res {
    let cfg: Config = serde_json::from_value(config).map_err(err)?;
    commit_config(core, cfg, true).await
}

pub fn output_devices() -> Vec<String> {
    glyph_audio::PlayerController::output_devices()
}

/// The outputs with their kind: `[{ name, kind }]`, kind = "speaker",
/// "bluetooth", "wired", "usb", "hdmi" or "other".
pub fn audio_outputs() -> Value {
    Value::Array(
        glyph_audio::PlayerController::outputs()
            .into_iter()
            .map(|o| json!({ "name": o.name, "kind": o.kind.as_str() }))
            .collect(),
    )
}

pub fn open_url(url: String) -> Res {
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:") || url.starts_with("sms:")) {
        return Err("unsupported link".into());
    }
    crate::host::get().open_url(&url)
}

/// Hands `text` to the system share sheet (phone share menu, "More").
pub fn share_system(text: String, title: Option<String>) -> Res {
    crate::host::get().share_text(&text, title.as_deref())
}

/// Shares or saves a picture the UI drew (`data`: base64 PNG).
pub fn share_image(name: String, data: String, save: bool) -> Res {
    use base64::Engine as _;
    let png = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") || name.contains(['/', '\\']) || !name.ends_with(".png") {
        return Err("not a picture".into());
    }
    crate::host::get().share_image(&png, &name, save)
}

/// Puts `text` on the clipboard (phone share menu, "Copy link").
pub fn copy_text(text: String) -> Res {
    crate::host::get().write_clipboard(&text)
}

pub fn reveal_data_dir() -> Res {
    crate::host::get().open_path(&glyph_core::paths::data_dir())
}

pub fn downloaded_bytes(core: C, tracks: Vec<Track>) -> u64 {
    core.backend().map_or(0, |b| b.downloaded_bytes(&tracks))
}

// ---- mcp ----

pub async fn mcp_server_token(core: C<'_>, name: Option<String>) -> Res {
    crate::mcp_tools::request_server_token(core, name).await;
    Ok(())
}

pub async fn mcp_sessions(core: C<'_>) -> Res<Vec<glyph_protocol::mcp::Session>> {
    crate::mcp_tools::sessions(core).await
}

pub async fn mcp_rename_session(core: C<'_>, id: String, name: String) -> Res<glyph_protocol::mcp::Session> {
    crate::mcp_tools::rename_session(core, id, name).await
}

pub async fn mcp_revoke_session(core: C<'_>, id: String) -> Res {
    crate::mcp_tools::revoke_session(core, id).await
}

pub async fn mcp_claim_oauth(core: C<'_>, id: String) -> Res<glyph_protocol::mcp::Approval> {
    crate::mcp_tools::claim_oauth(core, id).await
}

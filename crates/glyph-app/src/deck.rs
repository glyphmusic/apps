//! Control for the Stream Deck plugin (`glyph-stream-deck/`).
//!
//! While the switch in Settings > Integrations is on, a tiny HTTP server on
//! `127.0.0.1:<random port>/deck` takes one JSON command per POST. Port and
//! token change with every start; the plugin reads both from
//! `stream-deck.json` in the data dir, which only exists while this runs.
//! Independent of the AI assistant settings, and limited to [`run`]'s list.

use crate::controller::Core;
use crate::mcp::LocalServer;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

static SERVER: Mutex<Option<LocalServer>> = Mutex::new(None);

fn file() -> PathBuf {
    glyph_core::paths::data_dir().join("stream-deck.json")
}

/// Starts or stops the control server as the setting says.
pub fn sync(core: &Arc<Core>) {
    if cfg!(target_os = "android") {
        return;
    }
    let on = core.st().config.desktop.stream_deck;
    let mut server = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    if on == server.is_some() {
        return;
    }
    if !on {
        *server = None;
        let _ = std::fs::remove_file(file());
        return;
    }
    let token = crate::mcp::new_token();
    let c = core.clone();
    let started = crate::mcp::start_server(0, token.clone(), "/deck", Arc::new(move |m: &Value| Some(answer(&c, m))));
    match started {
        Ok(s) => match save(s.port, &token) {
            Ok(()) => *server = Some(s),
            Err(e) => tracing::warn!("Stream Deck control: could not write its file: {e}"),
        },
        Err(e) => tracing::warn!("Stream Deck control could not start: {e}"),
    }
}

/// The token lets a program control playback, so only this user may read it.
fn save(port: u16, token: &str) -> anyhow::Result<()> {
    let path = file();
    glyph_core::paths::write_atomic(&path, json!({ "port": port, "token": token }).to_string().as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn answer(core: &Arc<Core>, m: &Value) -> Value {
    match run(core, m["cmd"].as_str().unwrap_or(""), m) {
        Ok(v) => json!({ "ok": true, "result": v }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

fn run(core: &Arc<Core>, cmd: &str, args: &Value) -> Result<Value, String> {
    match cmd {
        "state" => {}
        "toggle_play" => core.toggle_play(),
        "next" => core.next(false),
        "previous" => core.previous(),
        "volume" => {
            let by = args["by"].as_f64().ok_or("volume needs `by`")?;
            // While muted this is the volume from before.
            core.set_volume((f64::from(core.player_dto().volume) + by / 100.0).clamp(0.0, 1.0) as f32);
        }
        "mute" => core.toggle_mute(),
        "shuffle" => core.set_shuffle(!core.player_dto().shuffle),
        "repeat" => core.set_repeat(match core.player_dto().repeat {
            "off" => "all",
            "all" => "one",
            _ => "off",
        }),
        "like" => {
            let track = core.player_dto().current.ok_or("Nothing is playing.")?;
            let on = !core.st().library.is_liked(&track);
            crate::commands::like(core, track, on);
        }
        "playlists" => return tool(core, "list_playlists", &json!({})),
        "play_playlist" => return tool(core, "play_playlist", &json!({ "id": args["id"], "shuffle": args["shuffle"] })),
        "outputs" => return Ok(outputs(core)),
        "set_output" => {
            let name = args["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string);
            if let Some(n) = &name {
                if !crate::commands::output_devices().contains(n) {
                    return Err(format!("{n} is not connected."));
                }
            }
            let mut cfg = core.st().config.clone();
            cfg.audio.output_device = name;
            crate::rt::block_on(crate::commands::commit_config(core, cfg, true))?;
            return Ok(outputs(core));
        }
        _ => return Err(format!("unknown command: {cmd}")),
    }
    Ok(state(core))
}

/// Runs one of the assistant tools and unpacks its answer.
fn tool(core: &Arc<Core>, name: &str, args: &Value) -> Result<Value, String> {
    let r = crate::rt::block_on(crate::mcp_tools::call(core, name, args));
    let text = r["content"][0]["text"].as_str().unwrap_or("");
    if r["isError"] == true {
        return Err(text.to_string());
    }
    Ok(serde_json::from_str(text).unwrap_or_else(|_| json!(text)))
}

/// `current: null` = the system default.
fn outputs(core: &Core) -> Value {
    json!({ "outputs": crate::commands::audio_outputs(), "current": core.st().config.audio.output_device })
}

fn state(core: &Core) -> Value {
    let p = core.player_dto();
    let liked = p.current.as_ref().is_some_and(|t| core.st().library.is_liked(t));
    json!({
        "song": p.current.as_ref().map(|t| json!({ "title": t.title, "artist": t.artist, "cover": t.cover_url })),
        "status": p.status,
        "position": p.position,
        "duration": p.duration,
        "volume": (p.volume * 100.0).round(),
        "muted": p.muted,
        "shuffle": p.shuffle,
        "repeat": p.repeat,
        "liked": liked,
    })
}

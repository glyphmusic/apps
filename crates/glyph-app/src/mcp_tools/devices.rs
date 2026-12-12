//! Playback routing for local, account and network devices.

use super::{fail, list_of, ok, play_all, search, song, track_json};
use crate::controller::Core;
use glyph_protocol::Track;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

fn shuffle_tracks(tracks: &mut [Track]) {
    let mut s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64).max(1);
    for i in (1..tracks.len()).rev() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let j = (s as usize) % (i + 1);
        tracks.swap(i, j);
    }
}

pub(super) enum ResolvedDevice {
    Local,
    Account(glyph_protocol::playback::Output),
    Network { id: String, name: String, protocol: String },
}

fn device_entry_json(core: &Core, o: &glyph_protocol::playback::Output, selected: Option<&str>) -> Value {
    json!({
        "id": o.device.id,
        "name": o.device.name,
        "platform": o.device.platform,
        "current": o.device.current,
        "online": o.online,
        "available": o.online && o.state.available,
        "selected": selected == Some(o.device.id.as_str()),
        "playing": o.online && o.state.playing,
        "volume": (o.state.volume * 100.0).round(),
        "song": o.state.track.as_ref().map(|t| track_json(core, t)),
        "last_seen": o.device.last_seen,
        "location": o.device.approximate_location,
    })
}

pub(super) fn resolve_device(core: &Core, query: &str) -> Result<ResolvedDevice, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("device is empty".into());
    }
    let ql = q.to_lowercase();
    if matches!(ql.as_str(), "local" | "this" | "this_computer" | "here") {
        return Ok(ResolvedDevice::Local);
    }
    let (outputs, _) = crate::account::outputs_snapshot(core);
    if let Some(o) = outputs.iter().find(|o| o.device.id == q) {
        return Ok(if o.device.current { ResolvedDevice::Local } else { ResolvedDevice::Account(o.clone()) });
    }
    let all_devs = crate::jam::devices_json(core);
    let net: Vec<(String, String, String)> = all_devs
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| !matches!(d["kind"].as_str(), Some("this") | Some("account")))
        .filter_map(|d| Some((d["id"].as_str()?.to_string(), d["name"].as_str()?.to_string(), d["protocol"].as_str().unwrap_or("").to_string())))
        .collect();
    if let Some((id, name, protocol)) = net.iter().find(|(id, _, _)| id == q).cloned() {
        return Ok(ResolvedDevice::Network { id, name, protocol });
    }
    let mut matches: Vec<ResolvedDevice> = outputs
        .iter()
        .filter(|o| o.device.name.eq_ignore_ascii_case(q))
        .map(|o| if o.device.current { ResolvedDevice::Local } else { ResolvedDevice::Account(o.clone()) })
        .collect();
    matches.extend(net.iter().filter(|(_, n, _)| n.eq_ignore_ascii_case(q)).cloned().map(|(id, name, protocol)| ResolvedDevice::Network { id, name, protocol }));
    if matches.is_empty() {
        matches = outputs
            .iter()
            .filter(|o| o.device.name.to_lowercase().contains(&ql))
            .map(|o| if o.device.current { ResolvedDevice::Local } else { ResolvedDevice::Account(o.clone()) })
            .collect();
        matches.extend(
            net.iter()
                .filter(|(_, n, _)| n.to_lowercase().contains(&ql))
                .cloned()
                .map(|(id, name, protocol)| ResolvedDevice::Network { id, name, protocol }),
        );
    }
    match matches.len() {
        1 => Ok(matches.into_iter().next().unwrap()),
        0 => {
            let names: Vec<String> = outputs.iter().map(|o| o.device.name.clone()).chain(net.iter().map(|(_, n, _)| n.clone())).collect();
            if names.is_empty() {
                Err(format!("No device \"{q}\" found (no signed-in account devices or network devices available)."))
            } else {
                Err(format!("No device \"{q}\" found. Available: {}.", names.join(", ")))
            }
        }
        _ => {
            let desc: Vec<String> = matches
                .iter()
                .map(|d| match d {
                    ResolvedDevice::Local => "This device (local)".into(),
                    ResolvedDevice::Account(o) => format!("{} ({})", o.device.name, o.device.id),
                    ResolvedDevice::Network { id, name, .. } => format!("{name} ({id})"),
                })
                .collect();
            Err(format!("Multiple devices match \"{q}\": {}. Use the device id.", desc.join(", ")))
        }
    }
}

async fn resolve_play_tracks(core: &Arc<Core>, args: &Value) -> Result<(Vec<Track>, Option<String>), String> {
    if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let Some((title, tracks)) = list_of(core, id) else {
            return Err(format!("No playlist {id}."));
        };
        if tracks.is_empty() {
            return Err("The playlist is empty.".into());
        }
        return Ok((tracks, Some(title)));
    }
    if let Some(artist) = args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let songs: Vec<Track> = search(core, artist, 40)
            .await
            .into_iter()
            .filter(|t| glyph_core::dedupe::by_artist(&t.artist, artist))
            .collect();
        if songs.is_empty() {
            return Err(format!("No songs by {artist} found."));
        }
        return Ok((songs, Some(artist.to_string())));
    }
    match song(core, args).await {
        Some(t) => Ok((vec![t], None)),
        None => Err("Give ref, query, artist, or playlist_id.".into()),
    }
}

async fn send_remote_transfer(core: &Arc<Core>, target: &glyph_protocol::playback::Output, tracks: Vec<Track>) -> Result<(), String> {
    use glyph_protocol::playback::{Command, Send as PlaySend};
    let Some(b) = core.backend() else {
        return Err("Glyph is still starting; try again in a moment.".into());
    };
    let send = PlaySend {
        request_id: None,
        target: target.device.id.clone(),
        command: Command::Transfer { tracks, index: 0, position_ms: 0, playing: true },
    };
    if target.state.acknowledgements {
        match tokio::time::timeout(Duration::from_secs(18), b.playback_command(send)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err(format!("{} did not confirm playback in time.", target.device.name)),
        }
    } else {
        let rx = b.playback_send(send);
        match tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10))).await {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(e))) => Err(e.to_string()),
            _ => Err(format!("Could not send playback command to {}.", target.device.name)),
        }
    }
}

/// This device's id in the account (`None` when signed out).
pub(super) fn this_device_id(core: &Core) -> Option<String> {
    core.backend().and_then(|b| b.account()).map(|a| a.device_id)
}

pub(super) fn list_devices(core: &Arc<Core>) -> Value {
    let (outputs, selected) = crate::account::outputs_snapshot(core);
    let all = crate::jam::devices_json(core);
    let account_devices: Vec<Value> = outputs.iter().map(|o| device_entry_json(core, o, selected.as_deref())).collect();
    let network_devices: Vec<Value> = all
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| !matches!(d["kind"].as_str(), Some("this") | Some("account")))
        .cloned()
        .collect();
    let active_output = all
        .as_array()
        .and_then(|arr| arr.iter().find(|d| d["active"].as_bool() == Some(true)).cloned())
        .unwrap_or_else(|| json!({ "id": "this", "name": "This computer", "kind": "this", "active": true }));
    let signed_in = core.backend().is_some_and(|b| b.account().is_some());
    ok(json!({
        "signed_in": signed_in,
        "active_output": active_output,
        "account_devices": account_devices,
        "network_devices": network_devices,
    }))
}

pub(super) async fn play_on_device(core: &Arc<Core>, args: &Value) -> Value {
    let target_q = args["device"].as_str().unwrap_or("");
    let target = match resolve_device(core, target_q) {
        Ok(t) => t,
        Err(e) => return fail(e),
    };
    if let ResolvedDevice::Account(ref o) = target {
        if !o.online {
            return fail(format!("{} is currently offline.", o.device.name));
        }
        if !o.state.available {
            return fail(format!("{} is currently busy or in a Jam.", o.device.name));
        }
    }
    let (mut tracks, context) = match resolve_play_tracks(core, args).await {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let shuffle = args["shuffle"].as_bool().unwrap_or(false);
    let control = args["control"].as_bool().unwrap_or(false);
    match target {
        ResolvedDevice::Local => {
            crate::account::release_output(core);
            crate::jam::use_local_output(core);
            let first = track_json(core, &tracks[0]);
            let count = tracks.len();
            play_all(core, tracks, shuffle, context);
            ok(json!({ "device": { "id": "this", "name": "This computer", "kind": "local" }, "playing": first, "count": count }))
        }
        ResolvedDevice::Network { id, name, protocol } => {
            if let Err(e) = crate::jam::select_output_id(core, id.clone()) {
                return fail(format!("Could not select {name}: {e}"));
            }
            let first = track_json(core, &tracks[0]);
            let count = tracks.len();
            play_all(core, tracks, shuffle, context);
            ok(json!({ "device": { "id": id, "name": name, "kind": "network", "protocol": protocol }, "playing": first, "count": count }))
        }
        ResolvedDevice::Account(o) => {
            if shuffle && tracks.len() > 1 {
                shuffle_tracks(&mut tracks);
            }
            tracks.truncate(100);
            let first = track_json(core, &tracks[0]);
            let count = tracks.len();
            if let Err(e) = send_remote_transfer(core, &o, tracks).await {
                return fail(e);
            }
            if control {
                crate::account::select_output_now(core, o.device.id.clone());
            }
            ok(json!({
                "device": { "id": o.device.id, "name": o.device.name, "platform": o.device.platform, "kind": "account" },
                "playing": first,
                "count": count,
                "controlling": control,
            }))
        }
    }
}

pub(super) fn select_device(core: &Arc<Core>, args: &Value) -> Value {
    let target_q = args["device"].as_str().unwrap_or("");
    let target = match resolve_device(core, target_q) {
        Ok(t) => t,
        Err(e) => return fail(e),
    };
    match target {
        ResolvedDevice::Local => match crate::jam::use_local_output_now(core) {
            Ok(_) => ok(json!({ "device": { "id": "this", "name": "This computer", "kind": "local" } })),
            Err(e) => fail(e),
        },
        ResolvedDevice::Account(o) => {
            if !o.online {
                return fail(format!("{} is currently offline.", o.device.name));
            }
            if !o.state.available {
                return fail(format!("{} is currently busy or in a Jam.", o.device.name));
            }
            match crate::jam::select_output_id(core, o.device.id.clone()) {
                Ok(_) => ok(json!({ "device": { "id": o.device.id, "name": o.device.name, "platform": o.device.platform, "kind": "account" } })),
                Err(e) => fail(e),
            }
        }
        ResolvedDevice::Network { id, name, protocol } => match crate::jam::select_output_id(core, id.clone()) {
            Ok(_) => ok(json!({ "device": { "id": id, "name": name, "protocol": protocol, "kind": "network" } })),
            Err(e) => fail(e),
        },
    }
}

pub(super) async fn rename_device(core: &Arc<Core>, args: &Value) -> Value {
    let new_name = args["name"].as_str().unwrap_or("").to_string();
    let id = match resolve_device(core, args["device"].as_str().unwrap_or("")) {
        Ok(ResolvedDevice::Account(o)) => o.device.id,
        Ok(ResolvedDevice::Local) => match this_device_id(core) {
            Some(id) => id,
            None => return fail("This device is not signed in to a Glyph account."),
        },
        Ok(ResolvedDevice::Network { name, .. }) => return fail(format!("{name} is a network speaker; only account devices can be renamed here.")),
        Err(e) => return fail(e),
    };
    match crate::account::account_rename_device(core, id.clone(), new_name).await {
        Ok(d) => ok(json!({ "id": id, "name": d["name"] })),
        Err(e) => fail(e),
    }
}

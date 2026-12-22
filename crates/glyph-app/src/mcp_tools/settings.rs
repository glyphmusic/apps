//! Settings snapshots, validated patches and equalizer presets.

use super::{fail, ok};
use crate::controller::Core;
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn get_settings(core: &Arc<Core>, args: &Value) -> Value {
    let installed = core.plugins().as_deref().map(crate::plugins::installed_theme_ids).unwrap_or_default();
    let backgrounds = background_ids(core);
    let cfg = core.st().config.clone();
    match settings_snapshot_from(&cfg, &installed, &backgrounds, args["section"].as_str()) {
        Ok(v) => ok(v),
        Err(e) => fail(e),
    }
}

pub(super) async fn set_settings(core: &Arc<Core>, args: &Value) -> Value {
    let installed = core.plugins().as_deref().map(crate::plugins::installed_theme_ids).unwrap_or_default();
    let (mut cfg, prev_shuffle, prev_repeat) = {
        let st = core.st();
        (st.config.clone(), st.config.player.shuffle, st.config.player.repeat.clone())
    };
    let backgrounds = background_ids(core);
    let updated = match apply_settings_patch_with(&mut cfg, &installed, &backgrounds, args) {
        Ok(u) => u,
        Err(e) => return fail(e),
    };
    let new_shuffle = cfg.player.shuffle;
    let new_repeat = cfg.player.repeat.clone();
    if let Err(e) = crate::commands::commit_config(core, cfg.clone(), false).await {
        return fail(e);
    }
    if new_shuffle != prev_shuffle {
        crate::commands::set_shuffle(core, new_shuffle);
    }
    if new_repeat != prev_repeat {
        crate::commands::set_repeat(core, new_repeat);
    }
    let final_cfg = core.st().config.clone();
    match settings_snapshot_from(&final_cfg, &installed, &backgrounds, None) {
        Ok(mut v) => {
            v["updated"] = json!(updated);
            ok(v)
        }
        Err(e) => fail(e),
    }
}

pub(super) fn list_eq_presets(core: &Arc<Core>) -> Value {
    let a = core.st().config.audio.clone();
    let builtin: Vec<Value> = glyph_core::eq::BUILTIN_PRESETS.iter().map(|(k, g)| json!({ "key": k, "gains": g })).collect();
    let own: Vec<Value> = a.eq_user_presets.iter().map(|p| json!({ "key": format!("user:{}", p.name), "name": p.name, "gains": p.gains() })).collect();
    ok(json!({ "enabled": a.eq_enabled, "current": a.eq_preset, "gains": glyph_core::eq::sanitize(&a.eq_gains), "builtin": builtin, "own": own }))
}

pub(super) async fn save_eq_preset(core: &Arc<Core>, args: &Value) -> Value {
    let name = args["name"].as_str().unwrap_or("").trim().to_string();
    let mut cfg = core.st().config.clone();
    let gains = match args.get("gains").filter(|g| !g.is_null()) {
        Some(g) => {
            let Some(arr) = g.as_array().filter(|a| a.len() == glyph_core::eq::BANDS) else {
                return fail(format!("gains must be {} numbers", glyph_core::eq::BANDS));
            };
            let mut raw = Vec::with_capacity(arr.len());
            for (i, v) in arr.iter().enumerate() {
                match parse_clamped_f32(v, &format!("gains[{i}]"), -glyph_core::eq::MAX_DB, glyph_core::eq::MAX_DB) {
                    Ok(x) => raw.push(x),
                    Err(e) => return fail(e),
                }
            }
            glyph_core::eq::sanitize(&raw)
        }
        None => glyph_core::eq::sanitize(&cfg.audio.eq_gains),
    };
    let p = glyph_core::eq::EqPreset::new(&name, gains);
    if p.name.is_empty() {
        return fail("name is empty");
    }
    let a = &mut cfg.audio;
    match a.eq_user_presets.iter_mut().find(|e| e.name.eq_ignore_ascii_case(&p.name)) {
        Some(e) => *e = p.clone(),
        None => a.eq_user_presets.push(p.clone()),
    }
    a.eq_enabled = true;
    a.eq_preset = format!("user:{}", p.name);
    a.eq_gains = p.gains().to_vec();
    if let Err(e) = crate::commands::commit_config(core, cfg, true).await {
        return fail(e);
    }
    ok(json!({ "saved": p.name, "key": format!("user:{}", p.name), "gains": p.gains() }))
}

pub(super) async fn delete_eq_preset(core: &Arc<Core>, args: &Value) -> Value {
    let name = args["name"].as_str().unwrap_or("").trim().trim_start_matches("user:").to_string();
    let mut cfg = core.st().config.clone();
    let before = cfg.audio.eq_user_presets.len();
    cfg.audio.eq_user_presets.retain(|p| !p.name.eq_ignore_ascii_case(&name));
    if cfg.audio.eq_user_presets.len() == before {
        return fail(format!("No own preset \"{name}\"; see list_eq_presets."));
    }
    if cfg.audio.eq_preset.strip_prefix("user:").is_some_and(|n| n.eq_ignore_ascii_case(&name)) {
        cfg.audio.eq_preset = "custom".into();
    }
    if let Err(e) = crate::commands::commit_config(core, cfg, true).await {
        return fail(e);
    }
    ok(json!({ "deleted": name }))
}

const SUPPORTED_LANGS: &[&str] = &["en", "af", "de", "es", "fr", "it", "pl", "pt", "ru", "tr", "uk"];
const BUILTIN_THEMES: &[&str] = &["glyph", "ember", "ocean", "forest", "violet", "crimson", "mono"];
const GLOW_SHAPES: &[&str] = &["auto", "strahl", "band", "sonnenaufgang", "horizont", "solid"];
/// Settings `get_settings` shows that stay on the device that answers
/// (`settings_sync` does not sync them).
const THIS_DEVICE_FIELDS: &[&str] = &[
    "appearance.text_size",
    "appearance.list_glow",
    "audio.channels",
    "audio.data_saver",
    "player.np_download",
    "player.np_lyrics",
    "player.np_lyric_line",
    "player.np_cover_color",
    "player.np_cover_bg",
    "player.np_bg",
    "recommendations.suggestions",
    "notifications.app_updates",
    "notifications.new_releases",
    "notifications.invites",
    "notifications.activity",
    "notifications.bell",
    "notifications.center_invites",
    "notifications.center_activity",
    "notifications.center_releases",
    "notifications.center_updates",
    "plugins.auto_update",
];

/// Background pictures the user can pick (`own:<name>`, `plugin:<id>/<n>`).
fn background_ids(core: &Arc<Core>) -> Vec<String> {
    crate::backgrounds::backgrounds_list(core)["items"]
        .as_array()
        .map(|v| v.iter().filter_map(|i| i["id"].as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// `#rrggbb` (lower case), or `None`.
fn parse_hex_color(s: &str) -> Option<String> {
    let h = s.trim().strip_prefix('#')?;
    (h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_lowercase()))
}

fn settings_snapshot_from(cfg: &glyph_core::config::Config, installed_themes: &[String], backgrounds: &[String], section: Option<&str>) -> Result<Value, String> {
    let pick = section.unwrap_or("all").trim().to_ascii_lowercase();
    let sections = serde_json::Map::from_iter([
        ("general".to_string(), json!({ "language": if cfg.language.is_empty() { "system" } else { cfg.language.as_str() } })),
        (
            "appearance".to_string(),
            json!({
                "theme": cfg.visuals.theme,
                "glow_shape": if cfg.visuals.glow_shape.is_empty() { "auto" } else { cfg.visuals.glow_shape.as_str() },
                "intensity": cfg.visuals.intensity,
                "music_reactivity": cfg.visuals.music_reactivity,
                "ascii_covers": cfg.visuals.ascii_covers,
                "ascii_effects": cfg.visuals.ascii_effects,
                "startup_animation": cfg.visuals.startup_animation,
                "throttle_unfocused": cfg.visuals.throttle_unfocused,
                "solid_color": cfg.visuals.solid_color,
                "background_image": cfg.visuals.bg_image,
                "background_dim": cfg.visuals.bg_dim,
                "background_blur": cfg.visuals.bg_blur,
                "contrast": if cfg.visuals.contrast.is_empty() { "auto" } else { cfg.visuals.contrast.as_str() },
                "text_size": cfg.ui.text_scale(),
                "list_glow": cfg.ui.list_glow,
                "inline_tips": cfg.visuals.inline_tips,
            }),
        ),
        (
            "audio".to_string(),
            json!({
                "quality": cfg.audio.quality,
                "download_quality": cfg.audio.download_quality,
                "crossfade_s": cfg.audio.crossfade_s,
                "level": cfg.audio.level,
                "normalize": cfg.audio.normalize,
                "hide_explicit": cfg.audio.hide_explicit,
                "eq_enabled": cfg.audio.eq_enabled,
                "eq_preset": cfg.audio.eq_preset,
                "eq_gains": glyph_core::eq::sanitize(&cfg.audio.eq_gains),
                "eq_bass_db": cfg.audio.eq_bass_db,
                "eq_headroom_db": cfg.audio.eq_headroom_db,
                "eq_user_presets": cfg.audio.eq_user_presets.iter().map(|p| &p.name).collect::<Vec<_>>(),
                "channels": cfg.audio.channels,
                "data_saver": cfg.storage.data_saver,
            }),
        ),
        (
            "playback".to_string(),
            json!({
                "shuffle_style": cfg.playback.shuffle,
                "skip_unplayable": cfg.playback.skip_unplayable,
                "patient_search": cfg.playback.patient_search,
                "pause_for_others": cfg.playback.pause_for_others,
                "resume_after_others": cfg.playback.resume_after_others,
                "media_buttons": cfg.playback.media_buttons,
            }),
        ),
        (
            "player".to_string(),
            json!({
                "shuffle": cfg.player.shuffle,
                "repeat": cfg.player.repeat,
                "show_queue": cfg.player.show_queue,
                "mini_large": cfg.player.mini_large,
                "np_download": cfg.ui.np_download,
                "np_lyrics": cfg.ui.np_lyrics,
                "np_lyric_line": cfg.ui.np_lyric_line,
                "np_cover_color": cfg.ui.np_cover_color,
                "np_cover_bg": cfg.ui.np_cover_bg,
                "np_bg": match cfg.ui.np_bg.as_str() {
                    "cover" | "artist" | "off" => cfg.ui.np_bg.as_str(),
                    _ if cfg.ui.np_cover_bg => "cover",
                    _ => "off",
                },
            }),
        ),
        (
            "recommendations".to_string(),
            json!({
                "taste": cfg.taste.enabled,
                "server_taste": cfg.taste.server_collab,
                "artist_tags": cfg.taste.metadata_enrichment,
                "drift_radio": cfg.taste.drift_radio,
                "suggestions": cfg.ui.recommendations,
            }),
        ),
        (
            "notifications".to_string(),
            {
                let n = &cfg.notifications;
                json!({
                    "app_updates": n.app_updates, "new_releases": n.new_releases, "invites": n.invites, "activity": n.activity, "bell": n.bell,
                    "center_invites": n.center_invites, "center_activity": n.center_activity, "center_releases": n.center_releases, "center_updates": n.center_updates,
                })
            },
        ),
        ("plugins".to_string(), json!({ "auto_update": cfg.plugins.auto_update })),
        ("stats".to_string(), json!({ "enabled": cfg.stats.enabled })),
        (
            "sharing".to_string(),
            json!({
                "glyph_links": cfg.sharing.glyph_links,
                "community_charts": cfg.sharing.community_charts,
                "profile_sections": cfg.sharing.profile_sections,
            }),
        ),
        (
            "integrations".to_string(),
            json!({
                "discord_presence": cfg.integrations.discord_presence,
                "discord_jam_invite": cfg.integrations.discord_jam_invite,
                "discord_client_id": cfg.integrations.discord_client_id,
                "discord_relay": cfg.integrations.discord_relay,
                "discord_desktop_mode": cfg.integrations.discord_desktop_mode,
                "discord_mobile_mode": cfg.integrations.discord_mobile_mode,
                "discord_sync_token": cfg.integrations.discord_sync_token,
            }),
        ),
        (
            "providers".to_string(),
            json!({
                "enabled": cfg.providers.enabled,
                "priority": cfg.providers.priority,
                "youtube_daily_searches": cfg.providers.youtube_daily_searches,
            }),
        ),
        (
            "updates".to_string(),
            json!({
                "check_on_start": cfg.updates.check_on_start,
                "auto_install": cfg.updates.auto_install,
                "channel": cfg.updates.channel,
            }),
        ),
        ("lists".to_string(), json!({ "sort": cfg.lists.sort })),
    ]);

    let selected = if pick.is_empty() || pick == "all" {
        Value::Object(sections)
    } else if let Some(v) = sections.get(&pick) {
        json!({ pick: v })
    } else {
        return Err(format!("Unknown settings section \"{}\".", section.unwrap_or("")));
    };

    let mut themes: Vec<String> = BUILTIN_THEMES.iter().map(|s| (*s).to_string()).collect();
    themes.extend(installed_themes.iter().cloned());
    let mut eq_presets: Vec<String> = glyph_core::eq::BUILTIN_PRESETS.iter().map(|&(k, _)| k.to_string()).collect();
    eq_presets.extend(cfg.audio.eq_user_presets.iter().map(|p| format!("user:{}", p.name)));
    let mut langs = vec!["system".to_string()];
    langs.extend(SUPPORTED_LANGS.iter().map(|s| (*s).to_string()));

    Ok(json!({
        "settings": selected,
        "this_device": THIS_DEVICE_FIELDS,
        "available": {
            "backgrounds": backgrounds,
            "contrasts": ["auto", "light", "dark"],
            "channels": ["mono", "stereo", "spatial"],
            "media_buttons": ["like", "download", "shuffle", "repeat", "speed"],
            "text_size": { "min": 0.9, "max": 1.3 },
            "languages": langs,
            "themes": themes,
            "glow_shapes": GLOW_SHAPES,
            "qualities": ["auto", "low", "standard", "high"],
            "levels": ["loud", "normal", "quiet"],
            "eq_presets": eq_presets,
            "shuffle_styles": ["smart", "random"],
            "repeats": ["off", "all", "one"],
            "profile_sections": glyph_protocol::PROFILE_SECTIONS,
            "providers": glyph_protocol::ProviderId::ALL,
            "channels": ["stable", "prerelease"],
            "list_sorts": ["custom", "title", "artist", "album", "duration"],
        }
    }))
}

fn parse_bool(v: &Value, field: &str) -> Result<bool, String> {
    v.as_bool().ok_or_else(|| format!("{field} must be a boolean"))
}

fn parse_enum(v: &Value, field: &str, allowed: &[&str]) -> Result<String, String> {
    let s = v.as_str().ok_or_else(|| format!("{field} must be a string"))?.trim().to_ascii_lowercase();
    if allowed.contains(&s.as_str()) {
        Ok(s)
    } else {
        Err(format!("Invalid {field} (expected {}).", allowed.join(", ")))
    }
}

fn parse_clamped_f32(v: &Value, field: &str, min: f32, max: f32) -> Result<f32, String> {
    let n = v.as_f64().ok_or_else(|| format!("{field} must be a number"))? as f32;
    if !n.is_finite() {
        return Err(format!("{field} must be finite"));
    }
    Ok(n.clamp(min, max))
}

fn parse_audio_quality(v: &Value, field: &str) -> Result<glyph_core::config::AudioQuality, String> {
    serde_json::from_value(json!(v.as_str().ok_or_else(|| format!("{field} must be a string"))?.trim().to_ascii_lowercase()))
        .map_err(|_| format!("Invalid {field} (expected auto, low, standard, or high)."))
}

fn parse_provider_list(v: &Value, field: &str) -> Result<Vec<glyph_protocol::ProviderId>, String> {
    let arr = v.as_array().ok_or_else(|| format!("{field} must be an array"))?;
    let mut out = Vec::new();
    for item in arr {
        let s = item.as_str().ok_or_else(|| format!("{field} items must be strings"))?.trim().to_ascii_lowercase();
        let id: glyph_protocol::ProviderId = serde_json::from_value(json!(s)).map_err(|_| format!("Unknown provider \"{s}\"."))?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

pub(super) fn apply_settings_patch_with(cfg: &mut glyph_core::config::Config, installed_themes: &[String], backgrounds: &[String], args: &Value) -> Result<Vec<String>, String> {
    let mut updated = Vec::new();

    if let Some(v) = args.get("general").and_then(|g| g.get("language")).or_else(|| args.get("language")) {
        let code = v.as_str().ok_or("general.language must be a string")?.trim().to_ascii_lowercase();
        if code.is_empty() || code == "system" {
            cfg.language.clear();
        } else if SUPPORTED_LANGS.contains(&code.as_str()) {
            cfg.language = code;
        } else {
            return Err(format!("Unsupported language \"{code}\"."));
        }
        updated.push("general.language".into());
    }

    let app = args.get("appearance").or_else(|| args.get("visuals"));
    if let Some(v) = app.and_then(|a| a.get("theme")).or_else(|| args.get("theme")) {
        let t = v.as_str().ok_or("appearance.theme must be a string")?.trim();
        let ok_builtin = BUILTIN_THEMES.iter().any(|b| b.eq_ignore_ascii_case(t));
        let ok_plugin = installed_themes.iter().any(|p| p == t);
        if ok_builtin {
            cfg.visuals.theme = t.to_ascii_lowercase();
        } else if ok_plugin || t.starts_with("plugin:") && installed_themes.is_empty() {
            cfg.visuals.theme = t.to_string();
        } else {
            return Err(format!("Unknown theme \"{t}\"."));
        }
        updated.push("appearance.theme".into());
    }
    if let Some(v) = app.and_then(|a| a.get("glow_shape")).or_else(|| args.get("glow_shape")) {
        let g = v.as_str().ok_or("appearance.glow_shape must be a string")?.trim().to_ascii_lowercase();
        if g.is_empty() || g == "auto" {
            cfg.visuals.glow_shape.clear();
        } else if GLOW_SHAPES.contains(&g.as_str()) {
            cfg.visuals.glow_shape = g;
        } else {
            return Err(format!("Unknown glow_shape \"{g}\"."));
        }
        updated.push("appearance.glow_shape".into());
    }
    if let Some(a) = app.and_then(Value::as_object) {
        if let Some(v) = a.get("intensity") {
            cfg.visuals.intensity = parse_clamped_f32(v, "appearance.intensity", 0.0, 1.0)?;
            updated.push("appearance.intensity".into());
        }
        if let Some(v) = a.get("music_reactivity") {
            cfg.visuals.music_reactivity = parse_clamped_f32(v, "appearance.music_reactivity", 0.0, 1.0)?;
            updated.push("appearance.music_reactivity".into());
        }
        if let Some(v) = a.get("ascii_covers") {
            cfg.visuals.ascii_covers = parse_bool(v, "appearance.ascii_covers")?;
            updated.push("appearance.ascii_covers".into());
        }
        if let Some(v) = a.get("ascii_effects") {
            cfg.visuals.ascii_effects = parse_bool(v, "appearance.ascii_effects")?;
            updated.push("appearance.ascii_effects".into());
        }
        if let Some(v) = a.get("startup_animation") {
            cfg.visuals.startup_animation = parse_bool(v, "appearance.startup_animation")?;
            updated.push("appearance.startup_animation".into());
        }
        if let Some(v) = a.get("throttle_unfocused") {
            cfg.visuals.throttle_unfocused = parse_bool(v, "appearance.throttle_unfocused")?;
            updated.push("appearance.throttle_unfocused".into());
        }
        if let Some(v) = a.get("solid_color") {
            let c = v.as_str().ok_or("appearance.solid_color must be a string")?.trim();
            cfg.visuals.solid_color = if c.is_empty() {
                String::new()
            } else {
                parse_hex_color(c).ok_or_else(|| format!("Invalid appearance.solid_color \"{c}\" (expected #rrggbb)."))?
            };
            updated.push("appearance.solid_color".into());
        }
        if let Some(v) = a.get("background_image") {
            let id = v.as_str().ok_or("appearance.background_image must be a string")?.trim();
            if !id.is_empty() && !backgrounds.iter().any(|b| b == id) {
                return Err(format!("Unknown background \"{id}\"; pick one from available.backgrounds or ''."));
            }
            cfg.visuals.bg_image = id.to_string();
            updated.push("appearance.background_image".into());
        }
        if let Some(v) = a.get("background_dim") {
            cfg.visuals.bg_dim = parse_clamped_f32(v, "appearance.background_dim", 0.0, 0.9)?;
            updated.push("appearance.background_dim".into());
        }
        if let Some(v) = a.get("background_blur") {
            cfg.visuals.bg_blur = parse_clamped_f32(v, "appearance.background_blur", 0.0, 1.0)?;
            updated.push("appearance.background_blur".into());
        }
        if let Some(v) = a.get("contrast") {
            let c = v.as_str().ok_or("appearance.contrast must be a string")?.trim().to_ascii_lowercase();
            cfg.visuals.contrast = match c.as_str() {
                "" | "auto" => String::new(),
                "light" | "dark" => c,
                _ => return Err(format!("Invalid appearance.contrast \"{c}\" (expected auto, light or dark).")),
            };
            updated.push("appearance.contrast".into());
        }
        if let Some(v) = a.get("text_size") {
            cfg.ui.text_scale = (parse_clamped_f32(v, "appearance.text_size", 0.9, 1.3)? * 20.0).round() / 20.0;
            updated.push("appearance.text_size".into());
        }
        if let Some(v) = a.get("list_glow") {
            cfg.ui.list_glow = parse_bool(v, "appearance.list_glow")?;
            updated.push("appearance.list_glow".into());
        }
        if let Some(v) = a.get("inline_tips") {
            cfg.visuals.inline_tips = parse_bool(v, "appearance.inline_tips")?;
            updated.push("appearance.inline_tips".into());
        }
    }

    if let Some(a) = args.get("audio").and_then(Value::as_object) {
        if let Some(v) = a.get("quality") {
            cfg.audio.quality = parse_audio_quality(v, "audio.quality")?;
            updated.push("audio.quality".into());
        }
        if let Some(v) = a.get("download_quality") {
            cfg.audio.download_quality = parse_audio_quality(v, "audio.download_quality")?;
            updated.push("audio.download_quality".into());
        }
        if let Some(v) = a.get("crossfade_s") {
            cfg.audio.crossfade_s = parse_clamped_f32(v, "audio.crossfade_s", 0.0, 20.0)?.round() as u32;
            updated.push("audio.crossfade_s".into());
        }
        if let Some(v) = a.get("level") {
            let s = v.as_str().ok_or("audio.level must be a string")?.trim().to_ascii_lowercase();
            cfg.audio.level = serde_json::from_value(json!(s)).map_err(|_| format!("Invalid audio.level \"{s}\"."))?;
            updated.push("audio.level".into());
        }
        if let Some(v) = a.get("normalize") {
            cfg.audio.normalize = parse_bool(v, "audio.normalize")?;
            updated.push("audio.normalize".into());
        }
        if let Some(v) = a.get("hide_explicit") {
            cfg.audio.hide_explicit = parse_bool(v, "audio.hide_explicit")?;
            updated.push("audio.hide_explicit".into());
        }
        if let Some(v) = a.get("eq_gains") {
            let arr = v.as_array().ok_or("audio.eq_gains must be an array of 10 numbers")?;
            if arr.len() != glyph_core::eq::BANDS {
                return Err(format!("audio.eq_gains must have exactly {} numbers", glyph_core::eq::BANDS));
            }
            let mut raw = Vec::with_capacity(glyph_core::eq::BANDS);
            for (i, item) in arr.iter().enumerate() {
                raw.push(parse_clamped_f32(item, &format!("audio.eq_gains[{i}]"), -glyph_core::eq::MAX_DB, glyph_core::eq::MAX_DB)?);
            }
            cfg.audio.eq_gains = glyph_core::eq::sanitize(&raw).to_vec();
            if !a.contains_key("eq_enabled") {
                cfg.audio.eq_enabled = true;
            }
            if !a.contains_key("eq_preset") {
                cfg.audio.eq_preset = "custom".into();
            }
            updated.push("audio.eq_gains".into());
        }
        if let Some(v) = a.get("eq_preset") {
            let key = v.as_str().ok_or("audio.eq_preset must be a string")?.trim();
            if key.eq_ignore_ascii_case("custom") {
                cfg.audio.eq_preset = "custom".into();
            } else if let Some((canon, gains)) = glyph_core::eq::resolve_preset(key, &cfg.audio.eq_user_presets) {
                cfg.audio.eq_preset = canon;
                if !a.contains_key("eq_gains") {
                    cfg.audio.eq_gains = gains.to_vec();
                }
                if !a.contains_key("eq_enabled") {
                    cfg.audio.eq_enabled = true;
                }
            } else {
                return Err(format!("Unknown EQ preset \"{key}\"."));
            }
            updated.push("audio.eq_preset".into());
        }
        if let Some(v) = a.get("eq_enabled") {
            cfg.audio.eq_enabled = parse_bool(v, "audio.eq_enabled")?;
            updated.push("audio.eq_enabled".into());
        }
        if let Some(v) = a.get("eq_bass_db") {
            cfg.audio.eq_bass_db = (parse_clamped_f32(v, "audio.eq_bass_db", -12.0, 12.0)? * 2.0).round() / 2.0;
            updated.push("audio.eq_bass_db".into());
        }
        if let Some(v) = a.get("eq_headroom_db") {
            cfg.audio.eq_headroom_db = (parse_clamped_f32(v, "audio.eq_headroom_db", 0.0, 12.0)? * 2.0).round() / 2.0;
            updated.push("audio.eq_headroom_db".into());
        }
        if let Some(v) = a.get("channels") {
            let c = v.as_str().ok_or("audio.channels must be a string")?.trim().to_ascii_lowercase();
            cfg.audio.channels = serde_json::from_value(json!(c)).map_err(|_| format!("Invalid audio.channels \"{c}\" (expected mono, stereo or spatial)."))?;
            updated.push("audio.channels".into());
        }
        if let Some(v) = a.get("data_saver") {
            cfg.storage.data_saver = parse_bool(v, "audio.data_saver")?;
            updated.push("audio.data_saver".into());
        }
    }

    if let Some(pb) = args.get("playback").and_then(Value::as_object) {
        if let Some(v) = pb.get("shuffle_style").or_else(|| pb.get("shuffle")) {
            let s = v.as_str().ok_or("playback.shuffle_style must be a string")?.trim().to_ascii_lowercase();
            cfg.playback.shuffle = serde_json::from_value(json!(s)).map_err(|_| format!("Invalid playback.shuffle_style \"{s}\"."))?;
            updated.push("playback.shuffle_style".into());
        }
        if let Some(v) = pb.get("skip_unplayable") {
            cfg.playback.skip_unplayable = parse_bool(v, "playback.skip_unplayable")?;
            updated.push("playback.skip_unplayable".into());
        }
        if let Some(v) = pb.get("patient_search") {
            cfg.playback.patient_search = parse_bool(v, "playback.patient_search")?;
            updated.push("playback.patient_search".into());
        }
        if let Some(v) = pb.get("pause_for_others") {
            cfg.playback.pause_for_others = parse_bool(v, "playback.pause_for_others")?;
            updated.push("playback.pause_for_others".into());
        }
        if let Some(v) = pb.get("resume_after_others") {
            cfg.playback.resume_after_others = parse_bool(v, "playback.resume_after_others")?;
            updated.push("playback.resume_after_others".into());
        }
        if let Some(v) = pb.get("media_buttons") {
            let value = match v.as_str().map(str::to_ascii_lowercase).as_deref() {
                Some("like") => json!(["like"]),
                Some("modes") => json!(["shuffle", "repeat"]),
                _ => v.clone(),
            };
            cfg.playback.media_buttons = glyph_core::config::deserialize_media_buttons(value).map_err(|_| "Invalid playback.media_buttons (use an array of like, download, shuffle, repeat or speed).".to_string())?;
            updated.push("playback.media_buttons".into());
        }
    }

    if let Some(pl) = args.get("player").and_then(Value::as_object) {
        if let Some(v) = pl.get("shuffle") {
            cfg.player.shuffle = parse_bool(v, "player.shuffle")?;
            updated.push("player.shuffle".into());
        }
        if let Some(v) = pl.get("repeat") {
            let r = v.as_str().ok_or("player.repeat must be a string")?.trim().to_ascii_lowercase();
            if !matches!(r.as_str(), "off" | "all" | "one") {
                return Err(format!("Invalid player.repeat \"{r}\"."));
            }
            cfg.player.repeat = r;
            updated.push("player.repeat".into());
        }
        if let Some(v) = pl.get("show_queue") {
            cfg.player.show_queue = parse_bool(v, "player.show_queue")?;
            updated.push("player.show_queue".into());
        }
        if let Some(v) = pl.get("mini_large") {
            cfg.player.mini_large = parse_bool(v, "player.mini_large")?;
            updated.push("player.mini_large".into());
        }
        for (field, slot) in [
            ("np_download", &mut cfg.ui.np_download),
            ("np_lyrics", &mut cfg.ui.np_lyrics),
            ("np_lyric_line", &mut cfg.ui.np_lyric_line),
            ("np_cover_color", &mut cfg.ui.np_cover_color),
            ("np_cover_bg", &mut cfg.ui.np_cover_bg),
        ] {
            if let Some(v) = pl.get(field) {
                *slot = parse_bool(v, &format!("player.{field}"))?;
                updated.push(format!("player.{field}"));
            }
        }
        if let Some(v) = pl.get("np_bg") {
            let s = parse_enum(v, "player.np_bg", &["cover", "artist", "off"])?;
            cfg.ui.np_bg = s.clone();
            cfg.ui.np_cover_bg = s != "off";
            updated.push("player.np_bg".into());
        }
    }

    if let Some(r) = args.get("recommendations").and_then(Value::as_object) {
        for (field, slot) in [
            ("taste", &mut cfg.taste.enabled),
            ("server_taste", &mut cfg.taste.server_collab),
            ("artist_tags", &mut cfg.taste.metadata_enrichment),
            ("drift_radio", &mut cfg.taste.drift_radio),
            ("suggestions", &mut cfg.ui.recommendations),
        ] {
            if let Some(v) = r.get(field) {
                *slot = parse_bool(v, &format!("recommendations.{field}"))?;
                updated.push(format!("recommendations.{field}"));
            }
        }
    }

    if let Some(n) = args.get("notifications").and_then(Value::as_object) {
        let c = &mut cfg.notifications;
        for (field, slot) in [
            ("app_updates", &mut c.app_updates),
            ("new_releases", &mut c.new_releases),
            ("invites", &mut c.invites),
            ("activity", &mut c.activity),
            ("bell", &mut c.bell),
            ("center_invites", &mut c.center_invites),
            ("center_activity", &mut c.center_activity),
            ("center_releases", &mut c.center_releases),
            ("center_updates", &mut c.center_updates),
        ] {
            if let Some(v) = n.get(field) {
                *slot = parse_bool(v, &format!("notifications.{field}"))?;
                updated.push(format!("notifications.{field}"));
            }
        }
    }

    if let Some(v) = args.get("plugins").and_then(|p| p.get("auto_update")) {
        cfg.plugins.auto_update = parse_bool(v, "plugins.auto_update")?;
        updated.push("plugins.auto_update".into());
    }

    if let Some(v) = args.get("stats").and_then(|s| s.get("enabled")) {
        cfg.stats.enabled = parse_bool(v, "stats.enabled")?;
        updated.push("stats.enabled".into());
    }

    if let Some(sh) = args.get("sharing").and_then(Value::as_object) {
        if let Some(v) = sh.get("glyph_links") {
            cfg.sharing.glyph_links = parse_bool(v, "sharing.glyph_links")?;
            updated.push("sharing.glyph_links".into());
        }
        if let Some(v) = sh.get("community_charts") {
            cfg.sharing.community_charts = parse_bool(v, "sharing.community_charts")?;
            updated.push("sharing.community_charts".into());
        }
        if let Some(v) = sh.get("profile_sections") {
            let arr = v.as_array().ok_or("sharing.profile_sections must be an array")?;
            let mut order = Vec::new();
            for item in arr {
                let s = item.as_str().ok_or("sharing.profile_sections items must be strings")?.trim().to_ascii_lowercase();
                if !glyph_protocol::PROFILE_SECTIONS.contains(&s.as_str()) {
                    return Err(format!("Unknown profile_section \"{s}\"."));
                }
                order.push(s);
            }
            cfg.sharing.profile_sections = glyph_core::config::normalize_profile_sections(&order);
            updated.push("sharing.profile_sections".into());
        }
    }

    if let Some(intg) = args.get("integrations").and_then(Value::as_object) {
        if let Some(v) = intg.get("discord_presence") {
            cfg.integrations.discord_presence = parse_bool(v, "integrations.discord_presence")?;
            updated.push("integrations.discord_presence".into());
        }
        if let Some(v) = intg.get("discord_jam_invite") {
            cfg.integrations.discord_jam_invite = parse_bool(v, "integrations.discord_jam_invite")?;
            updated.push("integrations.discord_jam_invite".into());
        }
        if let Some(v) = intg.get("discord_client_id") {
            cfg.integrations.discord_client_id = v.as_str().ok_or("integrations.discord_client_id must be a string")?.trim().to_string();
            updated.push("integrations.discord_client_id".into());
        }
        if let Some(v) = intg.get("discord_relay") {
            cfg.integrations.discord_relay = parse_bool(v, "integrations.discord_relay")?;
            updated.push("integrations.discord_relay".into());
        }
        if let Some(v) = intg.get("discord_desktop_mode") {
            let m = v.as_str().ok_or("integrations.discord_desktop_mode must be a string")?.trim();
            if m != "local" && m != "direct" {
                return Err("integrations.discord_desktop_mode must be 'local' or 'direct'".into());
            }
            cfg.integrations.discord_desktop_mode = m.to_string();
            updated.push("integrations.discord_desktop_mode".into());
        }
        if let Some(v) = intg.get("discord_mobile_mode") {
            let m = v.as_str().ok_or("integrations.discord_mobile_mode must be a string")?.trim();
            if m != "relay" && m != "direct" {
                return Err("integrations.discord_mobile_mode must be 'relay' or 'direct'".into());
            }
            cfg.integrations.discord_mobile_mode = m.to_string();
            updated.push("integrations.discord_mobile_mode".into());
        }
        if let Some(v) = intg.get("discord_sync_token") {
            cfg.integrations.discord_sync_token = parse_bool(v, "integrations.discord_sync_token")?;
            updated.push("integrations.discord_sync_token".into());
        }
    }

    if let Some(prov) = args.get("providers").and_then(Value::as_object) {
        if let Some(v) = prov.get("enabled") {
            cfg.providers.enabled = parse_provider_list(v, "providers.enabled")?;
            updated.push("providers.enabled".into());
        }
        if let Some(v) = prov.get("priority") {
            let mut p = parse_provider_list(v, "providers.priority")?;
            for id in &cfg.providers.priority {
                if !p.contains(id) {
                    p.push(*id);
                }
            }
            cfg.providers.priority = p;
            updated.push("providers.priority".into());
        }
        if let Some(v) = prov.get("youtube_daily_searches") {
            cfg.providers.youtube_daily_searches = parse_clamped_f32(v, "providers.youtube_daily_searches", 0.0, 100_000.0)?.round() as u32;
            updated.push("providers.youtube_daily_searches".into());
        }
    }

    if let Some(upd) = args.get("updates").and_then(Value::as_object) {
        if let Some(v) = upd.get("check_on_start") {
            cfg.updates.check_on_start = parse_bool(v, "updates.check_on_start")?;
            updated.push("updates.check_on_start".into());
        }
        if let Some(v) = upd.get("auto_install") {
            cfg.updates.auto_install = parse_bool(v, "updates.auto_install")?;
            updated.push("updates.auto_install".into());
        }
        if let Some(v) = upd.get("channel") {
            let ch = v.as_str().ok_or("updates.channel must be a string")?.trim().to_ascii_lowercase();
            if !matches!(ch.as_str(), "stable" | "prerelease") {
                return Err(format!("Invalid updates.channel \"{ch}\"."));
            }
            cfg.updates.channel = ch;
            updated.push("updates.channel".into());
        }
    }

    if let Some(map) = args.get("lists").and_then(|l| l.get("sort")).and_then(Value::as_object) {
        for (k, v) in map {
            let s = v.as_str().ok_or("lists.sort values must be strings")?.trim().to_ascii_lowercase();
            let mode: glyph_core::config::ListSort =
                serde_json::from_value(json!(s)).map_err(|_| format!("Invalid lists.sort value \"{s}\" for \"{k}\"."))?;
            cfg.lists.sort.insert(k.clone(), mode);
        }
        updated.push("lists.sort".into());
    }

    if updated.is_empty() {
        return Err("Provide at least one setting section or field to update.".into());
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glyph_core::config::{AudioQuality, Config, ListSort, ShuffleStyle};

    #[test]
    fn settings_permissions_and_snapshot_filtering() {
        use glyph_protocol::mcp::{Access, Permissions};
        let mut p = Permissions::default();

        p.settings = Access::None;
        assert!(!p.allows("get_settings") && !p.allows("set_settings"));
        p.settings = Access::Read;
        assert!(p.allows("get_settings") && !p.allows("set_settings"));
        p.settings = Access::Write;
        assert!(p.allows("get_settings") && p.allows("set_settings"));

        let cfg = Config::default();
        let installed = vec!["plugin:midnight".to_string()];
        let all = settings_snapshot_from(&cfg, &installed, &[], None).unwrap();
        assert!(all["settings"]["appearance"].is_object() && all["settings"]["audio"].is_object());
        assert!(all["available"]["themes"].as_array().unwrap().iter().any(|t| t == "plugin:midnight"));

        let only = settings_snapshot_from(&cfg, &installed, &[], Some("appearance")).unwrap();
        assert_eq!(only["settings"].as_object().unwrap().len(), 1);
        assert!(only["settings"]["appearance"].is_object());
        assert!(settings_snapshot_from(&cfg, &installed, &[], Some("nope")).is_err());
    }

    #[test]
    fn settings_patch_updates_reads_back_and_rejects_invalid() {
        let mut cfg = Config::default();
        cfg.audio.output_device = Some("Desk DAC".into());
        cfg.player.volume = 0.42;
        cfg.storage.download_dir = Some("C:/Music".into());
        let installed = vec!["plugin:midnight".to_string()];
        let bgs = vec!["own:sky.jpg".to_string()];

        let updated = apply_settings_patch_with(
            &mut cfg,
            &installed,
            &bgs,
            &json!({
                "general": { "language": "de" },
                "appearance": {
                    "theme": "ocean",
                    "glow_shape": "solid",
                    "intensity": 1.5,
                    "ascii_covers": false,
                    "background_image": "own:sky.jpg",
                    "background_dim": 2.0,
                    "contrast": "light",
                    "text_size": 1.13,
                    "solid_color": "#AABBCC"
                },
                "audio": {
                    "quality": "high",
                    "eq_preset": "rock",
                    "crossfade_s": 5,
                    "channels": "spatial",
                    "data_saver": true
                },
                "playback": { "shuffle_style": "random", "patient_search": true, "pause_for_others": false, "media_buttons": "modes" },
                "player": { "np_lyrics": false },
                "recommendations": { "drift_radio": true, "suggestions": false },
                "notifications": { "new_releases": false },
                "plugins": { "auto_update": false },
                "sharing": { "profile_sections": ["recent"] },
                "lists": { "sort": { "liked": "title" } }
            }),
        )
        .unwrap();

        assert!(updated.contains(&"appearance.theme".to_string()));
        assert_eq!(cfg.language, "de");
        assert_eq!(cfg.visuals.theme, "ocean");
        assert_eq!(cfg.visuals.glow_shape, "solid");
        assert_eq!(cfg.visuals.intensity, 1.0);
        assert!(!cfg.visuals.ascii_covers);
        assert_eq!(cfg.audio.quality, AudioQuality::High);
        assert!(cfg.audio.eq_enabled);
        assert_eq!(cfg.audio.eq_preset, "rock");
        assert_eq!(cfg.audio.eq_gains[0], 4.0);
        assert_eq!(cfg.audio.crossfade_s, 5);
        assert_eq!(cfg.playback.shuffle, ShuffleStyle::Random);
        assert!(cfg.playback.patient_search);
        assert_eq!(cfg.sharing.profile_sections, vec!["recent".to_string(), "now".to_string(), "playlists".to_string(), "top".to_string(), "artists".to_string()]);
        assert_eq!(cfg.lists.sort.get("liked"), Some(&ListSort::Title));

        // Device-local settings must never be modified.
        assert_eq!(cfg.audio.output_device.as_deref(), Some("Desk DAC"));
        assert!((cfg.player.volume - 0.42).abs() < 1e-6);
        assert_eq!(cfg.storage.download_dir.as_deref(), Some("C:/Music"));

        let v = settings_snapshot_from(&cfg, &installed, &bgs, None).unwrap()["settings"].clone();
        assert_eq!(v["appearance"]["background_image"], "own:sky.jpg");
        assert_eq!(v["appearance"]["background_dim"].as_f64().unwrap() as f32, 0.9);
        assert_eq!(v["appearance"]["contrast"], "light");
        assert_eq!(v["appearance"]["text_size"].as_f64().unwrap() as f32, 1.15);
        assert_eq!(v["appearance"]["solid_color"], "#aabbcc");
        assert_eq!((v["audio"]["channels"].as_str(), v["audio"]["data_saver"].as_bool()), (Some("spatial"), Some(true)));
        assert_eq!(v["playback"]["pause_for_others"].as_bool(), Some(false));
        assert_eq!(v["playback"]["media_buttons"], json!(["shuffle", "repeat"]));
        assert_eq!(v["player"]["np_lyrics"], false);
        assert_eq!((v["recommendations"]["drift_radio"].as_bool(), v["recommendations"]["suggestions"].as_bool()), (Some(true), Some(false)));
        assert_eq!(v["notifications"]["new_releases"], false);
        assert_eq!(v["plugins"]["auto_update"], false);
        // Device-bound settings stay out.
        assert!(v["audio"].get("output_device").is_none() && v.get("storage").is_none());

        // Bad values are refused (set_settings then commits nothing).
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({})).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "appearance": { "theme": "nonexistent" } })).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "audio": { "eq_gains": [1.0, 2.0] } })).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "appearance": { "background_image": "own:nope.jpg" } })).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "audio": { "channels": "quad" } })).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "appearance": { "solid_color": "red" } })).is_err());
    }
}

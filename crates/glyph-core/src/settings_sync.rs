//! Settings and API keys that follow the account (see `docs/ACCOUNTS.md`).
//!
//! Settings sync as a few `setting` items, one per section, so a change to the
//! equalizer on one device and to the language on another do not overwrite
//! each other. Device-bound values stay local: server address, paths (yt-dlp,
//! downloads, cache size), output device, volume and the mini player's
//! window (always-on-top, size); its style (bar or card) syncs.
//!
//! API keys sync as one `secret` item, sealed with XChaCha20-Poly1305 under a
//! [`Vault`] derived from the library's data key (`e2e::DataKey::vault`), and
//! like every item end-to-end encrypted on top. They only sync while the
//! server cannot read the data key, i.e. on accounts with a password. Copies
//! from older versions were sealed with a password-derived key; a device that
//! still has that key opens them once and pushes them in the new form.

use crate::config::{ApiKeys, AudioQuality, Config, IntegrationsConfig, TrackAudioFx, UpdatesConfig, VisualsConfig, VolumeLevel};
use crate::sync::{Key, SyncState};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use glyph_protocol::{sync_kind as kind, ProviderId, SyncItem};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// Key of the one encrypted item.
pub const API_KEYS: &str = "api_keys";
pub const DISCORD_TOKEN: &str = "discord_token";

pub fn secret_key() -> Key {
    (kind::SECRET.to_string(), API_KEYS.to_string())
}

fn setting(name: &str) -> Key {
    (kind::SETTING.to_string(), name.to_string())
}

#[derive(Serialize, Deserialize)]
struct General {
    language: String,
}

#[derive(Serialize, Deserialize)]
struct Providers {
    enabled: Vec<ProviderId>,
    priority: Vec<ProviderId>,
    youtube_daily_searches: u32,
}

#[derive(Serialize, Deserialize)]
struct Audio {
    crossfade_s: u32,
    quality: AudioQuality,
    download_quality: AudioQuality,
    level: VolumeLevel,
    normalize: bool,
    hide_explicit: bool,
    eq_enabled: bool,
    eq_preset: String,
    eq_gains: Vec<f32>,
    /// `None`: sent by an older version (left as it is here).
    #[serde(default)]
    eq_bass_db: Option<f32>,
    #[serde(default)]
    eq_headroom_db: Option<f32>,
    #[serde(default)]
    fx_tracks: Option<std::collections::BTreeMap<String, TrackAudioFx>>,
}

#[derive(Serialize, Deserialize)]
struct Player {
    shuffle: bool,
    repeat: String,
    show_queue: bool,
    /// Mini player as the card (`None`: sent by an older version).
    #[serde(default)]
    mini_large: Option<bool>,
}

/// Notifications seen or removed, on every device of the account.
#[derive(Serialize, Deserialize)]
struct NotifSeen {
    #[serde(default)]
    read: Vec<String>,
    #[serde(default)]
    dismissed: Vec<String>,
}

/// Most ids kept per list (oldest go first).
const NOTIF_SEEN_MAX: usize = 300;

/// Both devices' ids (one never loses what the other marked), newest last.
fn merge_seen(local: &mut Vec<String>, remote: Vec<String>) {
    for id in remote {
        if !local.contains(&id) {
            local.push(id);
        }
    }
    if local.len() > NOTIF_SEEN_MAX {
        local.drain(..local.len() - NOTIF_SEEN_MAX);
    }
}

#[derive(Serialize, Deserialize)]
struct McpSynced {
    enabled: bool,
    access: glyph_protocol::mcp::Permissions,
}

fn json<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or_default()
}

/// Encryption key for the synced API keys.
#[derive(Clone, PartialEq, Eq)]
pub struct Vault([u8; 32]);

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Vault(..)")
    }
}

impl Vault {
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        <[u8; 32]>::try_from(b).ok().map(Self)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// Deterministic (nonce from key + plaintext): the same keys give the same
    /// item, so an unchanged value is never pushed again.
    pub fn seal(&self, plain: &[u8]) -> Value {
        let mut h = Sha256::new();
        h.update(self.0);
        h.update(b"glyph-nonce-v1");
        h.update(plain);
        let nonce = h.finalize();
        let nonce = &XNonce::try_from(&nonce[..24]).expect("SHA-256 output is 32 bytes");
        let ct = XChaCha20Poly1305::new((&self.0).into()).encrypt(nonce, plain).unwrap_or_default();
        serde_json::json!({ "v": 1, "nonce": b64(nonce), "ct": b64(&ct) })
    }

    /// `None`: wrong key or damaged item.
    pub fn open(&self, v: &Value) -> Option<Vec<u8>> {
        if v["v"].as_u64() != Some(1) {
            return None;
        }
        let nonce = unb64(v["nonce"].as_str()?)?;
        let ct = unb64(v["ct"].as_str()?)?;
        if nonce.len() != 24 {
            return None;
        }
        XChaCha20Poly1305::new((&self.0).into()).decrypt(&XNonce::try_from(nonce.as_slice()).ok()?, ct.as_slice()).ok()
    }
}

fn b64(b: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

fn unb64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s).ok()
}

/// A group of settings the user can keep on one device (Settings > Account >
/// Sync): parts of sections, as (section, fields); no fields = the whole
/// section.
pub struct Group {
    pub id: &'static str,
    pub parts: &'static [(&'static str, &'static [&'static str])],
}

/// Every group the user can keep on one device.
pub const GROUPS: &[Group] = &[
    Group { id: "background", parts: &[("visuals", &["bg_image", "bg_dim", "bg_blur", "contrast"])] },
    Group {
        id: "look",
        parts: &[(
            "visuals",
            &["theme", "intensity", "music_reactivity", "ascii_covers", "startup_animation", "ascii_effects", "throttle_unfocused", "glow_shape", "solid_color", "inline_tips", "plugin_hidden"],
        )],
    },
    Group { id: "eq", parts: &[("audio", &["eq_enabled", "eq_preset", "eq_gains", "eq_bass_db", "eq_headroom_db"])] },
    Group { id: "sound", parts: &[("audio", &["crossfade_s", "quality", "download_quality", "level", "normalize", "hide_explicit", "fx_tracks"])] },
    Group { id: "playback", parts: &[("playback", &[]), ("player", &[]), ("lists", &[])] },
    Group { id: "sources", parts: &[("providers", &[])] },
    Group { id: "language", parts: &[("general", &[])] },
    Group { id: "privacy", parts: &[("stats", &[]), ("taste", &[]), ("sharing", &[])] },
    Group { id: "apps", parts: &[("updates", &[]), ("integrations", &[])] },
];

fn group(id: &str) -> Option<&'static Group> {
    GROUPS.iter().find(|g| g.id == id)
}

/// The groups this device keeps, with their parts.
fn kept(cfg: &Config) -> impl Iterator<Item = &'static Group> + '_ {
    cfg.sync.local.iter().filter_map(|id| group(id))
}

/// `fields` of `v` (all of it for no fields).
fn extract(v: &Value, fields: &[&str]) -> Value {
    if fields.is_empty() {
        return v.clone();
    }
    let mut out = serde_json::Map::new();
    for f in fields {
        if let Some(x) = v.get(*f) {
            out.insert((*f).to_string(), x.clone());
        }
    }
    Value::Object(out)
}

/// Puts `part` (from [`extract`]) into `target`. A field missing in `part`
/// is removed (its default then applies).
fn overlay(target: &mut Value, part: &Value, fields: &[&str]) {
    if fields.is_empty() {
        *target = part.clone();
        return;
    }
    let Some(obj) = target.as_object_mut() else { return };
    for f in fields {
        match part.get(*f) {
            Some(x) => {
                obj.insert((*f).to_string(), x.clone());
            }
            None => {
                obj.remove(*f);
            }
        }
    }
}

fn held_part<'a>(cfg: &'a Config, group: &str, section: &str) -> Option<&'a Value> {
    cfg.sync.held.get(group)?.get(section)
}

/// The synced parts of `cfg`. The API keys only with a vault. Groups this
/// device keeps carry the account's values, not this device's.
pub fn items(cfg: &Config, vault: Option<&Vault>) -> Vec<(Key, Value)> {
    let mut v = raw_items(cfg, vault);
    for g in kept(cfg) {
        for (section, fields) in g.parts {
            let Some(part) = held_part(cfg, g.id, section) else { continue };
            if let Some((_, val)) = v.iter_mut().find(|(k, _)| *k == setting(section)) {
                overlay(val, part, fields);
            }
        }
    }
    v
}

/// After the user changed which groups this device keeps (`old` -> `cfg`):
/// a newly kept group remembers the account's values (this device's, which
/// still matched them); a group synced again takes the account's values.
pub fn update_kept(cfg: &mut Config, old: &Config) {
    let mut seen = HashSet::new();
    cfg.sync.local.retain(|id| group(id).is_some() && seen.insert(id.clone()));
    let mut held = old.sync.held.clone();
    held.retain(|id, _| cfg.sync.local.contains(id));
    let old_raw = raw_items(old, None);
    for g in kept(cfg) {
        if held.contains_key(g.id) {
            continue;
        }
        let mut parts = serde_json::Map::new();
        for (section, fields) in g.parts {
            if let Some((_, v)) = old_raw.iter().find(|(k, _)| *k == setting(section)) {
                parts.insert((*section).to_string(), extract(v, fields));
            }
        }
        held.insert(g.id.to_string(), Value::Object(parts));
    }
    cfg.sync.held = held;
    // Synced again: take the account's values as they were last seen.
    let back: Vec<&Group> = old.sync.local.iter().filter(|id| !cfg.sync.local.contains(id)).filter_map(|id| group(id)).collect();
    if back.is_empty() {
        return;
    }
    // Kept groups go in with the account's values too, so applying leaves
    // their remembered values as they are.
    let mut raw = items(cfg, None);
    let mut wire = Vec::new();
    for g in back {
        for (section, fields) in g.parts {
            let Some(part) = held_part(old, g.id, section) else { continue };
            if let Some((_, v)) = raw.iter_mut().find(|(k, _)| *k == setting(section)) {
                overlay(v, part, fields);
                wire.push(setting(section));
            }
        }
    }
    let wire: Vec<SyncItem> = raw
        .into_iter()
        .filter(|(k, _)| wire.contains(k))
        .map(|((kind, key), value)| SyncItem { kind, key, value: Some(value), updated_at: 0, deleted: false, rev: 0 })
        .collect();
    apply(cfg, &mut SyncState::default(), &wire, None, None);
}

/// Like [`items`], with this device's own values everywhere.
fn raw_items(cfg: &Config, vault: Option<&Vault>) -> Vec<(Key, Value)> {
    let a = &cfg.audio;
    let mut v = vec![
        (setting("general"), json(&General { language: cfg.language.clone() })),
        (
            setting("providers"),
            json(&Providers {
                enabled: cfg.providers.enabled.clone(),
                priority: cfg.providers.priority.clone(),
                youtube_daily_searches: cfg.providers.youtube_daily_searches,
            }),
        ),
        (setting("visuals"), json(&cfg.visuals)),
        (setting("updates"), json(&cfg.updates)),
        (setting("integrations"), json(&cfg.integrations)),
        (setting("sharing"), json(&cfg.sharing)),
        (setting("stats"), json(&cfg.stats)),
        (setting("taste"), json(&cfg.taste)),
        (setting("playback"), json(&cfg.playback)),
        (setting("lists"), json(&cfg.lists)),
        (
            setting("notif_seen"),
            json(&NotifSeen { read: cfg.notifications.read.clone(), dismissed: cfg.notifications.dismissed.clone() }),
        ),
        (
            setting("audio"),
            json(&Audio {
                crossfade_s: a.crossfade_s,
                quality: a.quality,
                download_quality: a.download_quality,
                level: a.level,
                normalize: a.normalize,
                hide_explicit: a.hide_explicit,
                eq_enabled: a.eq_enabled,
                eq_preset: a.eq_preset.clone(),
                eq_gains: a.eq_gains.clone(),
                eq_bass_db: Some(a.eq_bass_db),
                eq_headroom_db: Some(a.eq_headroom_db),
                fx_tracks: Some(a.fx_tracks.clone()),
            }),
        ),
        (
            setting("player"),
            json(&Player {
                shuffle: cfg.player.shuffle,
                repeat: cfg.player.repeat.clone(),
                show_queue: cfg.player.show_queue,
                mini_large: Some(cfg.player.mini_large),
            }),
        ),
    ];
    // Sync account-wide MCP rules (enabled + permissions) across all devices,
    // unless this computer explicitly opted into separate "On this computer" mode.
    if !cfg.mcp.local_override {
        v.push((setting("mcp"), json(&McpSynced { enabled: cfg.mcp.enabled, access: cfg.mcp.access })));
    }
    if let Some(vault) = vault {
        let plain = serde_json::to_vec(&cfg.persisted_keys()).unwrap_or_default();
        v.push((secret_key(), vault.seal(&plain)));
        if cfg.integrations.discord_sync_token && !cfg!(target_os = "android") {
            if let Some(tok) = crate::discord::load_token() {
                if let Ok(plain) = serde_json::to_vec(&tok) {
                    v.push(((kind::SECRET.to_string(), DISCORD_TOKEN.to_string()), vault.seal(&plain)));
                }
            }
        }
    }
    v
}

fn parse<T: for<'de> Deserialize<'de>>(v: &Value) -> Option<T> {
    serde_json::from_value(v.clone()).ok()
}

/// What applying remote settings did.
#[derive(Debug, Default, PartialEq)]
pub struct SettingsApplied {
    /// `cfg` changed (save it and apply it to the running app).
    pub changed: bool,
    /// Keys or sources changed: providers need rebuilding.
    pub providers_changed: bool,
    /// Keys arrived that no key on this device opens (left alone).
    pub locked: bool,
    /// Encrypted Discord token arrived from another device and was stored locally.
    pub discord_token_changed: bool,
}

/// Apply remote `setting` / `secret` items to `cfg` and record the result as
/// agreed. `legacy` opens keys sealed by older versions; those are not
/// agreed, so the next push replaces them with the current form.
pub fn apply(cfg: &mut Config, state: &mut SyncState, items_in: &[SyncItem], vault: Option<&Vault>, legacy: Option<&Vault>) -> SettingsApplied {
    apply_preserving(cfg, state, items_in, vault, legacy, &HashSet::new())
}

/// Like [`apply`], but keeps any section in `preserve` untouched on `cfg`
/// (sections edited locally while the sync round was in flight) while still
/// recording the remote value as agreed so the local edit pushes next.
pub fn apply_preserving(
    cfg: &mut Config,
    state: &mut SyncState,
    items_in: &[SyncItem],
    vault: Option<&Vault>,
    legacy: Option<&Vault>,
    preserve: &HashSet<Key>,
) -> SettingsApplied {
    let before = cfg.clone();
    let mut out = SettingsApplied::default();
    let mut touched: Vec<Key> = Vec::new();
    for i in items_in {
        let key = (i.kind.clone(), i.key.clone());
        let Some(v) = i.value.as_ref().filter(|_| !i.deleted) else {
            // Settings are never deleted; a tombstone just ends the agreement.
            if i.kind == kind::SETTING || i.kind == kind::SECRET {
                state.forget(&key);
            }
            continue;
        };
        // Groups this device keeps: remember the account's values, and go on
        // with this device's own in their place.
        let mut own = None;
        if i.kind == kind::SETTING {
            let mut mixed = v.clone();
            let mut any = false;
            let local_raw = raw_items(cfg, None);
            for g in kept(cfg).collect::<Vec<_>>() {
                for (section, fields) in g.parts.iter().filter(|(s, _)| *s == i.key) {
                    let part = extract(v, fields);
                    let slot = cfg.sync.held.entry(g.id.to_string()).or_insert_with(|| Value::Object(Default::default()));
                    if let Some(obj) = slot.as_object_mut() {
                        obj.insert((*section).to_string(), part);
                    }
                    if let Some((_, lv)) = local_raw.iter().find(|(k, _)| *k == key) {
                        overlay(&mut mixed, &extract(lv, fields), fields);
                    }
                    any = true;
                }
            }
            if any {
                own = Some(mixed);
            }
        }
        let v = own.as_ref().unwrap_or(v);
        if preserve.contains(&key) {
            if i.kind == kind::SETTING {
                // The account's value as it came, kept groups included.
                state.agree(&key, i.value.as_ref());
            } else if i.kind == kind::SECRET {
                if vault.and_then(|k| k.open(v)).is_some() {
                    state.agree(&key, Some(v));
                } else {
                    state.forget(&key);
                }
            }
            continue;
        }
        match (i.kind.as_str(), i.key.as_str()) {
            (kind::SETTING, "general") => {
                let Some(g) = parse::<General>(v) else { continue };
                cfg.language = g.language;
            }
            (kind::SETTING, "providers") => {
                let Some(p) = parse::<Providers>(v) else { continue };
                cfg.providers.enabled = p.enabled;
                cfg.providers.priority = p.priority;
                cfg.providers.youtube_daily_searches = p.youtube_daily_searches;
            }
            (kind::SETTING, "visuals") => {
                let Some(x) = parse::<VisualsConfig>(v) else { continue };
                // Performance mode, who draws the background, and a locked
                // graphics card belong to this device; background picture,
                // dim/blur, and contrast sync across devices.
                let perf = cfg.visuals.performance_mode;
                let render = std::mem::take(&mut cfg.visuals.render_mode);
                let gpu_blocked = cfg.visuals.gpu_blocked;
                cfg.visuals = x;
                cfg.visuals.performance_mode = perf;
                cfg.visuals.render_mode = render;
                cfg.visuals.gpu_blocked = gpu_blocked;
            }
            (kind::SETTING, "updates") => {
                let Some(x) = parse::<UpdatesConfig>(v) else { continue };
                cfg.updates = x;
            }
            (kind::SETTING, "integrations") => {
                let Some(x) = parse::<IntegrationsConfig>(v) else { continue };
                cfg.integrations = x;
            }
            (kind::SETTING, "sharing") => {
                let Some(x) = parse::<crate::config::SharingConfig>(v) else { continue };
                cfg.sharing = x;
            }
            (kind::SETTING, "stats") => {
                let Some(x) = parse::<crate::config::StatsConfig>(v) else { continue };
                cfg.stats = x;
            }
            (kind::SETTING, "taste") => {
                let Some(x) = parse::<crate::config::TasteConfig>(v) else { continue };
                cfg.taste = x;
            }
            (kind::SETTING, "playback") => {
                let Some(x) = parse::<crate::config::PlaybackConfig>(v) else { continue };
                cfg.playback = x;
            }
            (kind::SETTING, "lists") => {
                let Some(x) = parse::<crate::config::ListsConfig>(v) else { continue };
                cfg.lists = x;
            }
            (kind::SETTING, "notif_seen") => {
                let Some(x) = parse::<NotifSeen>(v) else { continue };
                merge_seen(&mut cfg.notifications.read, x.read);
                merge_seen(&mut cfg.notifications.dismissed, x.dismissed);
            }
            (kind::SETTING, "audio") => {
                let Some(x) = parse::<Audio>(v) else { continue };
                let a = &mut cfg.audio;
                a.crossfade_s = x.crossfade_s.min(20);
                a.quality = x.quality;
                a.download_quality = x.download_quality;
                a.level = x.level;
                a.normalize = x.normalize;
                a.hide_explicit = x.hide_explicit;
                a.eq_enabled = x.eq_enabled;
                a.eq_preset = x.eq_preset;
                if x.eq_gains.len() == 10 {
                    a.eq_gains = x.eq_gains.into_iter().map(|g| g.clamp(-12.0, 12.0)).collect();
                }
                crate::config::migrate_eq(a);
                if let Some(b) = x.eq_bass_db.filter(|b| b.is_finite()) {
                    a.eq_bass_db = b.clamp(-12.0, 12.0);
                }
                if let Some(h) = x.eq_headroom_db.filter(|h| h.is_finite()) {
                    a.eq_headroom_db = h.clamp(0.0, 12.0);
                }
                if let Some(ft) = x.fx_tracks {
                    a.fx_tracks = ft.into_iter().map(|(k, v)| (k, v.sanitized())).collect();
                }
            }
            (kind::SETTING, "player") => {
                let Some(x) = parse::<Player>(v) else { continue };
                cfg.player.shuffle = x.shuffle;
                cfg.player.repeat = x.repeat;
                cfg.player.show_queue = x.show_queue;
                if let Some(big) = x.mini_large {
                    cfg.player.mini_large = big;
                }
            }
            (kind::SETTING, "mcp") => {
                // Devices that opted into separate "On this computer" mode keep
                // their own local MCP rules untouched.
                if cfg.mcp.local_override {
                    continue;
                }
                let Some(x) = parse::<McpSynced>(v) else { continue };
                cfg.mcp.enabled = x.enabled;
                cfg.mcp.access = x.access;
                if x.enabled {
                    cfg.mcp.mode = crate::config::McpMode::Server;
                }
            }
            (kind::SECRET, API_KEYS) => {
                let open = |k: Option<&Vault>| k.and_then(|k| k.open(v)).and_then(|p| serde_json::from_slice::<ApiKeys>(&p).ok());
                if let Some(keys) = open(vault) {
                    cfg.set_persisted_keys(keys);
                } else {
                    // Not agreed either way: an old copy is pushed again in
                    // the current form; one nothing here opens is neither
                    // overwritten nor deleted by this device.
                    match open(legacy) {
                        Some(keys) => cfg.set_persisted_keys(keys),
                        None => out.locked = true,
                    }
                    state.forget(&key);
                    continue;
                }
            }
            (kind::SECRET, DISCORD_TOKEN) => {
                if cfg!(target_os = "android") {
                    // Android uses the official Social SDK RPC and must not
                    // import a Discord user token from another device.
                    state.forget(&key);
                    continue;
                }
                let open = |k: Option<&Vault>| k.and_then(|k| k.open(v)).and_then(|p| serde_json::from_slice::<String>(&p).ok());
                if let Some(tok) = open(vault) {
                    if crate::discord::load_token().as_deref() != Some(tok.as_str()) {
                        if crate::discord::save_token(&tok).is_ok() {
                            out.discord_token_changed = true;
                        }
                    }
                } else {
                    match open(legacy) {
                        Some(tok) => {
                            if crate::discord::load_token().as_deref() != Some(tok.as_str()) {
                                if crate::discord::save_token(&tok).is_ok() {
                                    out.discord_token_changed = true;
                                }
                            }
                        }
                        None => out.locked = true,
                    }
                    state.forget(&key);
                    continue;
                }
            }
            // Sections from newer app versions are left alone.
            _ => continue,
        }
        touched.push(key);
    }
    let after = items(cfg, vault);
    for key in touched {
        let v = after.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
        state.agree(&key, v);
    }
    out.changed = *cfg != before;
    out.providers_changed = cfg.providers != before.providers || cfg.persisted_keys() != before.persisted_keys();
    out
}

/// Open keys that arrived while this device had no (current) vault.
pub fn restore_local_preferences(cfg: &mut Config, source: &Config) {
    let wire: Vec<_> = items(source, None).into_iter().map(|((kind, key), value)| SyncItem {
        kind, key, value: Some(value), updated_at: 0, deleted: false, rev: 0,
    }).collect();
    apply(cfg, &mut SyncState::default(), &wire, None, None);
    cfg.set_persisted_keys(source.persisted_keys());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &Key, v: Value) -> SyncItem {
        SyncItem { kind: key.0.clone(), key: key.1.clone(), value: Some(v), updated_at: 1, deleted: false, rev: 1 }
    }

    fn vault(seed: u8) -> Vault {
        Vault([seed; 32])
    }

    #[test]
    fn sections_roundtrip_and_device_values_stay() {
        let mut a = Config::default();
        a.language = "de".into();
        a.audio.eq_enabled = true;
        a.audio.output_device = Some("Headphones".into());
        a.player.volume = 0.3;
        a.player.shuffle = true;
        a.server_url = "https://mine.example".into();
        a.providers.ytdlp_path = Some("C:/yt-dlp.exe".into());
        a.providers.youtube_mode = crate::config::YouTubeMode::Server;
        a.storage.cache_limit_mb = 50;

        let mut b = Config::default();
        b.player.volume = 0.9;
        let mut st = SyncState::default();
        let remote: Vec<SyncItem> = items(&a, None).iter().map(|(k, v)| item(k, v.clone())).collect();
        let r = apply(&mut b, &mut st, &remote, None, None);
        assert!(r.changed && !r.locked);
        assert_eq!((b.language.as_str(), b.audio.eq_enabled, b.player.shuffle), ("de", true, true));
        // Device-bound values are untouched.
        assert_eq!(b.player.volume, 0.9);
        assert_eq!(b.audio.output_device, None);
        assert_eq!(b.server_url, "");
        assert_eq!(b.providers.ytdlp_path, None);
        assert_eq!(b.providers.youtube_mode, crate::config::YouTubeMode::Local);
        assert_eq!(b.storage.cache_limit_mb, Config::default().storage.cache_limit_mb);
        // Agreed: nothing to push back.
        let snap = crate::sync::Snapshot { items: items(&b, None), ..Default::default() };
        assert!(st.changes(&snap, 2).is_empty());
    }

    #[test]
    fn keys_are_encrypted_and_need_the_same_vault() {
        let mut a = Config::default();
        a.keys.lastfm = Some("lastfm-secret".into());
        a.file_keys = Some(a.keys.clone());
        let sealed = items(&a, Some(&vault(1)));
        let (_, blob) = sealed.iter().find(|(k, _)| *k == secret_key()).unwrap();
        assert!(!blob.to_string().contains("lastfm-secret"));
        // Same input, same item: no needless pushes.
        assert_eq!(items(&a, Some(&vault(1))), sealed);

        // Right vault: keys arrive.
        let mut b = Config::default();
        let mut st = SyncState::default();
        let r = apply(&mut b, &mut st, &[item(&secret_key(), blob.clone())], Some(&vault(1)), None);
        assert!(r.providers_changed && !r.locked);
        assert_eq!(b.keys.lastfm.as_deref(), Some("lastfm-secret"));

        // No vault: left alone, nothing pushed or deleted.
        let mut c = Config::default();
        let mut st = SyncState::default();
        let r = apply(&mut c, &mut st, &[item(&secret_key(), blob.clone())], None, None);
        assert!(r.locked && c.keys.lastfm.is_none());
        let snap = crate::sync::Snapshot { items: items(&c, None), ..Default::default() };
        assert!(st.changes(&snap, 2).iter().all(|i| i.kind != kind::SECRET));

        // An old copy opens with the old key and goes up again in the new form.
        let mut d = Config::default();
        let mut st = SyncState::default();
        let r = apply(&mut d, &mut st, &[item(&secret_key(), blob.clone())], Some(&vault(3)), Some(&vault(1)));
        assert!(!r.locked);
        assert_eq!(d.keys.lastfm.as_deref(), Some("lastfm-secret"));
        let snap = crate::sync::Snapshot { items: items(&d, Some(&vault(3))), ..Default::default() };
        assert!(st.changes(&snap, 2).iter().any(|i| i.kind == kind::SECRET));
    }

    #[test]
    fn kept_groups_stay_on_this_device_and_never_overwrite_the_others() {
        // This device keeps its own background and equalizer.
        let mut mine = Config::default();
        mine.visuals.bg_image = "own:a.jpg".into();
        mine.audio.eq_preset = "rock".into();
        let old = mine.clone();
        mine.sync.local = vec!["background".into(), "eq".into()];
        update_kept(&mut mine, &old);
        mine.visuals.bg_image = "own:mine.jpg".into();
        mine.audio.eq_preset = "jazz".into();

        // What it pushes carries the account's values for those, not its own.
        let pushed = items(&mine, None);
        let visuals = &pushed.iter().find(|(k, _)| *k == setting("visuals")).unwrap().1;
        let audio = &pushed.iter().find(|(k, _)| *k == setting("audio")).unwrap().1;
        assert_eq!(visuals["bg_image"], "own:a.jpg");
        assert_eq!(audio["eq_preset"], "rock");

        // Another device changes background, EQ and theme: only the theme arrives.
        let mut other = Config::default();
        other.visuals.bg_image = "own:b.jpg".into();
        other.visuals.theme = "blue".into();
        other.audio.eq_preset = "pop".into();
        let mut st = SyncState::default();
        let remote: Vec<SyncItem> = items(&other, None).iter().map(|(k, v)| item(k, v.clone())).collect();
        apply(&mut mine, &mut st, &remote, None, None);
        assert_eq!(mine.visuals.bg_image, "own:mine.jpg");
        assert_eq!(mine.audio.eq_preset, "jazz");
        assert_eq!(mine.visuals.theme, "blue");
        // Agreed with the account: nothing goes back up.
        let snap = crate::sync::Snapshot { items: items(&mine, None), ..Default::default() };
        assert!(st.changes(&snap, 2).iter().all(|i| i.key != "visuals" && i.key != "audio"));

        // Syncing the EQ again takes the account's EQ.
        let old = mine.clone();
        mine.sync.local = vec!["background".into()];
        update_kept(&mut mine, &old);
        assert_eq!(mine.audio.eq_preset, "pop");
        assert_eq!(mine.visuals.bg_image, "own:mine.jpg");
    }

    #[test]
    fn bad_remote_and_in_flight_edit_with_echo() {
        let mut c = Config::default();
        let mut st = SyncState::default();
        let r = apply(&mut c, &mut st, &[item(&setting("audio"), serde_json::json!({"nonsense": 1})), item(&setting("future"), serde_json::json!({}))], None, None);
        assert!(!r.changed);
        assert_eq!(c, Config::default());

        let mut remote_cfg = Config::default();
        remote_cfg.audio.eq_enabled = true;
        let remote_audio = items(&remote_cfg, None).into_iter().find(|(k, _)| *k == setting("audio")).unwrap();

        // User turned EQ off locally while a sync round was in flight.
        let mut local_cfg = Config::default();
        local_cfg.audio.eq_enabled = false;
        let mut st = SyncState::default();
        let preserve = HashSet::from([setting("audio")]);
        let r = apply_preserving(&mut local_cfg, &mut st, &[item(&remote_audio.0, remote_audio.1.clone())], None, None, &preserve);
        assert!(!r.changed);
        assert!(!local_cfg.audio.eq_enabled);
        // Server's old state is recorded as agreed, so local `eq_enabled = false` will push next.
        assert!(st.matches_known(&setting("audio"), Some(&remote_audio.1)));
        let snap = crate::sync::Snapshot { items: items(&local_cfg, None), ..Default::default() };
        assert!(st.changes(&snap, 10).iter().any(|i| i.kind == kind::SETTING && i.key == "audio"));

        let mut cfg = Config::default();
        cfg.audio.eq_enabled = true;
        let mut st = SyncState::default();
        let snap_on = crate::sync::Snapshot { items: items(&cfg, None), ..Default::default() };
        let pushed = st.enqueue(&snap_on, 10);
        st.mark_pushed(&pushed);
        let echoed = pushed.into_iter().find(|i| i.kind == kind::SETTING && i.key == "audio").unwrap();

        // User turns EQ off locally before the next sync pulls back the echo.
        cfg.audio.eq_enabled = false;
        assert!(st.matches_known(&setting("audio"), echoed.value.as_ref()));
        // A genuinely different remote change does NOT match known.
        let mut other = cfg.clone();
        other.audio.eq_preset = "rock".into();
        let other_val = items(&other, None).into_iter().find(|(k, _)| *k == setting("audio")).unwrap().1;
        assert!(!st.matches_known(&setting("audio"), Some(&other_val)));
    }
}

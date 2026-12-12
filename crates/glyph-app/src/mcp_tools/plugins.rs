//! Plugin catalog, package validation and installation.

use super::settings::apply_settings_patch_with;
use super::{fail, ok, signed_in};
use crate::controller::Core;
use serde_json::{json, Value};
use std::sync::Arc;

/// The own plugin an assistant sends: `zip_base64`, `files` (path -> text,
/// binary as `base64:<data>`) or `path` of a .zip on this device.
async fn own_package(args: &Value) -> Result<glyph_core::plugins::Package, String> {
    if let Some(data) = args["zip_base64"].as_str().filter(|s| !s.trim().is_empty()) {
        let data = data.to_string();
        return crate::rt::spawn_blocking(move || glyph_core::plugins::read_zip_base64(&data).map_err(|e| format!("{e:#}")))
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Some(files) = args["files"].as_object().filter(|m| !m.is_empty()) {
        let mut out = Vec::with_capacity(files.len());
        for (path, v) in files {
            let Some(text) = v.as_str() else { return Err(format!("files.{path} must be a string")) };
            out.push((path.clone(), text.to_string()));
        }
        return crate::rt::spawn_blocking(move || glyph_core::plugins::from_text_files(out).map_err(|e| format!("{e:#}")))
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Some(path) = args["path"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let p = std::path::PathBuf::from(path);
        if !p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
            return Err("path must name a .zip file".into());
        }
        return crate::rt::spawn_blocking(move || {
            let meta = std::fs::metadata(&p).map_err(|_| format!("no file at {}", p.display()))?;
            if meta.len() as usize > glyph_core::plugins::MAX_ZIP {
                return Err(format!("the .zip is larger than {} MB", glyph_core::plugins::MAX_ZIP / (1024 * 1024)));
            }
            let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            glyph_core::plugins::read_zip(&bytes).map_err(|e| format!("{e:#}"))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    Err("send the plugin as zip_base64, files or path".into())
}

/// The parts of a plugin listing an assistant needs.
fn plugin_brief(l: &Value) -> Value {
    let mut v = json!({
        "id": l["id"], "name": l["name"], "author": l["author"], "description": l["description"],
        "version": l["version"], "kind": l["kind"], "checked": l["checked"], "runs_code": l["code"],
        "permissions": l["permissions"],
    });
    if let Some(on) = l.get("enabled") {
        v["enabled"] = on.clone();
    }
    if let Some(loc) = l.get("local") {
        v["local"] = loc.clone();
    }
    if let Some(lo) = l.get("local_only") {
        v["local_only"] = lo.clone();
    }
    if let Some(sy) = l.get("synced") {
        v["synced"] = sy.clone();
    }
    v
}

fn installed_ids(core: &Arc<Core>) -> Vec<String> {
    crate::plugins::plugins_state(core)["installed"]
        .as_array()
        .map(|v| v.iter().filter_map(|p| p["id"].as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn installed_plugin(core: &Arc<Core>, id: &str) -> Option<Value> {
    crate::plugins::plugins_state(core)["installed"].as_array().and_then(|v| v.iter().find(|p| p["id"] == id)).cloned()
}

/// Tells the open app that an assistant changed the plugins (it reloads its
/// list and says so in a toast).
fn plugins_changed(core: &Core, what: &str, name: &str) {
    core.emit("plugin_ui", json!({ "kind": "changed", "what": what, "name": name }));
}

pub(super) fn list_plugins(core: &Arc<Core>) -> Value {
    let st = crate::plugins::plugins_state(core);
    let items: Vec<Value> = st["installed"].as_array().map(|v| v.iter().map(plugin_brief).collect()).unwrap_or_default();
    let theme = core.st().config.visuals.theme.clone();
    ok(json!({ "plugins": items, "theme": theme }))
}

pub(super) async fn browse_plugins(core: &Arc<Core>, args: &Value) -> Value {
    let cat = match crate::plugins::plugins_catalog(core, None).await {
        Ok(c) => c,
        Err(e) => return fail(format!("The plugin marketplace could not be reached ({e}).")),
    };
    let installed = installed_ids(core);
    let q = args["query"].as_str().unwrap_or("").trim().to_lowercase();
    let kind = args["kind"].as_str().unwrap_or("any");
    let want = |l: &Value| {
        let k = l["kind"].as_str().unwrap_or("");
        let kind_ok = match kind {
            "theme" => k == "theme",
            "plugin" => k != "theme",
            _ => true,
        };
        let text = format!("{} {} {} {}", l["id"], l["name"], l["author"], l["description"]).to_lowercase();
        kind_ok && (q.is_empty() || q.split_whitespace().all(|w| text.contains(w)))
    };
    let list = |key: &str| -> Vec<Value> {
        cat[key]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter(|l| want(l))
                    .take(40)
                    .map(|l| {
                        let mut b = plugin_brief(l);
                        b["installed"] = json!(l["id"].as_str().is_some_and(|id| installed.iter().any(|i| i == id)));
                        b["installable"] = l["installable"].clone();
                        b
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    ok(json!({ "checked": list("checked"), "community": list("community") }))
}

pub(super) async fn install_plugin(core: &Arc<Core>, args: &Value) -> Value {
    let Some(id) = args["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { return fail("id is missing") };
    let cat = match crate::plugins::plugins_catalog(core, None).await {
        Ok(c) => c,
        Err(e) => return fail(format!("The plugin marketplace could not be reached ({e}).")),
    };
    let find = |key: &str| cat[key].as_array().and_then(|v| v.iter().find(|l| l["id"] == id)).cloned();
    // Only plugins Glyph checked: community ones need the user's own OK in the app.
    let Some(l) = find("checked") else {
        return fail(if find("community").is_some() {
            format!("\"{id}\" is a community plugin that Glyph has not checked. Only the user can install it, in Glyph: Settings > Plugins.")
        } else {
            format!("No plugin \"{id}\" in the marketplace; use browse_plugins.")
        });
    };
    if l["installable"] != "ok" {
        return fail(format!("\"{id}\" cannot be installed here ({}).", l["installable"].as_str().unwrap_or("broken")));
    }
    let repo = l["repo"].as_str().unwrap_or("").to_string();
    let path = l["path"].as_str().map(String::from);
    let rev = l["rev"].as_str().map(String::from);
    if let Err(e) = crate::plugins::plugin_install(core, id.to_string(), repo, path, rev).await {
        return fail(format!("Installing \"{id}\" failed: {e}"));
    }
    crate::plugins::plugin_enable(core, id.to_string(), true);
    let name = l["name"].as_str().unwrap_or(id).to_string();
    let mut applied = false;
    if l["kind"] == "theme" && args["apply"].as_bool().unwrap_or(true) {
        let themes = core.plugins().as_deref().map(crate::plugins::installed_theme_ids).unwrap_or_default();
        let mut cfg = core.st().config.clone();
        if apply_settings_patch_with(&mut cfg, &themes, &[], &json!({ "theme": format!("plugin:{id}") })).is_ok()
            && crate::commands::commit_config(core, cfg, false).await.is_ok()
        {
            applied = true;
        }
    }
    plugins_changed(core, "install", &name);
    let setup = l["setup"].as_array().filter(|v| !v.is_empty()).cloned();
    ok(json!({ "installed": id, "name": name, "kind": l["kind"], "theme_applied": applied, "needs_setup": setup }))
}

pub(super) async fn check_own_plugin(args: &Value) -> Value {
    match own_package(args).await {
        Ok(pkg) => match crate::rt::spawn_blocking(move || pkg.check().map_err(|e| format!("{e:#}"))).await {
            Ok(Ok(r)) => ok(json!({ "ok": true, "plugin": crate::plugins::report_json(&r), "next": "install_own_plugin with the same input installs it." })),
            Ok(Err(e)) => fail(format!("Not ready to install: {e}")),
            Err(e) => fail(format!("Not ready to install: {e}")),
        },
        Err(e) => fail(e),
    }
}

pub(super) async fn install_own_plugin(core: &Arc<Core>, args: &Value) -> Value {
    let pkg = match own_package(args).await {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    let local_only = args["local_only"].as_bool().unwrap_or(false);
    let target_devices: Option<Vec<String>> = args["devices"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all")).map(String::from).collect::<Vec<_>>())
        .filter(|v| !v.is_empty());
    let theme = pkg.manifest.theme.is_some();
    let id = pkg.manifest.id.clone();
    if local_only {
        let mut st = core.st();
        if !st.config.plugins.local_only.contains(&id) {
            st.config.plugins.local_only.push(id.clone());
        }
    }
    // Code an assistant brought runs only once the user turned it on.
    let r = match crate::plugins::install_package_opts(core, pkg, false, !local_only, target_devices).await {
        Ok(r) => r,
        Err(e) => return fail(format!("Installing \"{id}\" failed: {e}")),
    };
    let mut applied = false;
    if theme && args["apply"].as_bool().unwrap_or(true) {
        let themes = core.plugins().as_deref().map(crate::plugins::installed_theme_ids).unwrap_or_default();
        let mut cfg = core.st().config.clone();
        if apply_settings_patch_with(&mut cfg, &themes, &[], &json!({ "theme": format!("plugin:{id}") })).is_ok()
            && crate::commands::commit_config(core, cfg, false).await.is_ok()
        {
            applied = true;
        }
    }
    let name = r["name"].as_str().unwrap_or(&id).to_string();
    plugins_changed(core, "own", &name);
    let synced = signed_in(core) && !local_only;
    let mut note = if synced {
        "Installed and synced across your signed-in devices; visible in Glyph: Settings > Plugins.".to_string()
    } else {
        "Installed as a local-only plugin on this device; visible in Glyph: Settings > Plugins.".to_string()
    };
    if r["enabled"] == false {
        note.push_str(" It runs code, so it stays off until the user turns it on there.");
    }
    ok(json!({ "installed": id, "plugin": r, "theme_applied": applied, "synced": synced, "local_only": local_only, "note": note }))
}

pub(super) async fn uninstall_plugin(core: &Arc<Core>, args: &Value) -> Value {
    let Some(id) = args["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { return fail("id is missing") };
    let Some(p) = installed_plugin(core, id) else { return fail(format!("\"{id}\" is not installed; use list_plugins.")) };
    let local_only = args["local_only"].as_bool().unwrap_or(false);
    if local_only {
        let mut st = core.st();
        if !st.config.plugins.local_only.iter().any(|x| x == id) {
            st.config.plugins.local_only.push(id.to_string());
        }
    }
    // A theme in use goes back to the default first.
    if core.st().config.visuals.theme == format!("plugin:{id}") {
        let mut cfg = core.st().config.clone();
        cfg.visuals.theme = "glyph".into();
        let _ = crate::commands::commit_config(core, cfg, false).await;
    }
    if let Err(e) = crate::plugins::plugin_uninstall(core, id.to_string()).await {
        return fail(format!("Removing \"{id}\" failed: {e}"));
    }
    plugins_changed(core, "uninstall", p["name"].as_str().unwrap_or(id));
    ok(json!({ "removed": id, "local_only": local_only }))
}

pub(super) fn enable_plugin(core: &Arc<Core>, args: &Value) -> Value {
    let Some(id) = args["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { return fail("id is missing") };
    let Some(on) = args["on"].as_bool() else { return fail("on is missing") };
    let Some(p) = installed_plugin(core, id) else { return fail(format!("\"{id}\" is not installed; use list_plugins.")) };
    // Security: an assistant must never enable arbitrary own WASM code without user approval.
    if on && p["local"] == true && p["code"] == true {
        return fail("Own plugins that run code can only be enabled by the user directly in Glyph: Settings > Plugins.");
    }
    crate::plugins::plugin_enable(core, id.to_string(), on);
    plugins_changed(core, if on { "enable" } else { "disable" }, p["name"].as_str().unwrap_or(id));
    ok(json!({ "id": id, "on": on }))
}

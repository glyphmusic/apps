//! For AI assistants that make plugins (MCP tools, mcp_tools.rs):
//!
//! - `plugin_api_search`: searches everything a plugin can use or change
//!   (manifest fields, permissions, functions, events, look parts, style
//!   sheet hooks, icon names, Glyph's text keys, the plugin docs). The data is
//!   `reference.json` of the plugins repo on GitHub, like the catalog read
//!   straight from GitHub and kept for a few hours.
//! - `screenshot`: a picture of the app as it shows now, after opening a page
//!   (also a plugin's own page or its settings). The UI draws it
//!   (lib/mcp-screenshot.ts) and sends it back with `mcp_screenshot_done`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use glyph_protocol::mcp::text_result;
use serde_json::{json, Value};
use tokio::sync::oneshot;

use crate::controller::Core;

fn ok(v: Value) -> Value {
    text_result(&v, false)
}

fn fail(msg: impl Into<String>) -> Value {
    text_result(&Value::String(msg.into()), true)
}

// ---- plugin_api_search ---------------------------------------------------------

const KEEP_FOR: Duration = Duration::from_secs(6 * 3600);

fn cache() -> &'static Mutex<Option<(Instant, Arc<Value>)>> {
    static C: OnceLock<Mutex<Option<(Instant, Arc<Value>)>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

async fn reference(core: &Arc<Core>) -> Result<Arc<Value>, String> {
    let kept = cache().lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((at, v)) = &kept {
        if at.elapsed() < KEEP_FOR {
            return Ok(v.clone());
        }
    }
    let Some(b) = core.backend() else { return Err("Glyph is still starting; try again in a moment.".into()) };
    match b.plugin_reference().await {
        Ok(v) => {
            let v = Arc::new(v);
            *cache().lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), v.clone()));
            Ok(v)
        }
        // Offline: an older copy is better than nothing.
        Err(e) => kept.map(|(_, v)| v).ok_or_else(|| format!("The plugin reference could not be loaded from GitHub ({e}).")),
    }
}

/// Code-facing things first; Glyph's texts and icons are many, so they come later.
fn weight(kind: &str) -> i64 {
    match kind {
        "function" | "event" | "field" | "permission" => 6,
        "script" | "spacing part" | "corner part" | "home part" | "sidebar part" | "tab part" | "settings page" | "row type" | "menu" | "css hook" | "css variable" => 5,
        "sidebar position" => 4,
        "wasm" => 3,
        "doc" | "icon" => 2,
        _ => 1,
    }
}

/// The entries matching `query` (and `kind`), best first; the same ranking
/// as scripts/api.mjs. Returns (results, how many matched, how many words each has).
pub fn search<'a>(entries: &'a [Value], query: &str, kind: &str, limit: usize) -> (Vec<&'a Value>, usize, usize) {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let kind = kind.trim().to_lowercase();
    let pool: Vec<&Value> = entries
        .iter()
        .filter(|e| {
            let k = e["kind"].as_str().unwrap_or("");
            kind.is_empty() || k.starts_with(kind.as_str()) || k.contains(kind.as_str())
        })
        .collect();
    let score = |e: &Value, need: usize| -> i64 {
        let name = e["name"].as_str().unwrap_or("").to_lowercase();
        let text = e["text"].as_str().unwrap_or("").to_lowercase();
        let k = e["kind"].as_str().unwrap_or("");
        let (mut s, mut hits) = (0i64, 0usize);
        for w in &words {
            let (in_name, in_text) = (name.contains(w.as_str()), text.contains(w.as_str()));
            if !in_name && !in_text {
                continue;
            }
            hits += 1;
            s += if in_name {
                20 + if name == *w { 60 } else { 0 } + if name.split(|c: char| ".-_ ›[]".contains(c)).any(|p| p == w.as_str()) { 15 } else { 0 }
            } else {
                3
            };
        }
        if hits < need {
            return 0;
        }
        // Texts plugins may not touch go last.
        s + weight(k) * 4 - if k == "text" && text.contains("(protected") { 3 } else { 0 }
    };
    let mut need = words.len();
    let mut found: Vec<(i64, &Value)> = Vec::new();
    if words.is_empty() {
        found = pool.iter().map(|e| (1, *e)).collect();
    }
    while need > 0 {
        found = pool.iter().map(|e| (score(e, need), *e)).filter(|(s, _)| *s > 0).collect();
        if !found.is_empty() {
            break;
        }
        need -= 1;
    }
    let key = |e: &Value| (e["kind"].as_str().unwrap_or("").to_string(), e["name"].as_str().unwrap_or("").to_string());
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| key(a.1).cmp(&key(b.1))));
    let total = found.len();
    (found.into_iter().take(limit).map(|(_, e)| e).collect(), total, need)
}

pub async fn api_search(core: &Arc<Core>, args: &Value) -> Value {
    let query = args["query"].as_str().unwrap_or("").trim().to_string();
    let kind = args["kind"].as_str().unwrap_or("").to_string();
    if query.is_empty() && kind.is_empty() {
        return fail("query is missing (a few English words, like \"spacing\" or \"toast\").");
    }
    let limit = args["limit"].as_u64().unwrap_or(25).clamp(1, 100) as usize;
    let r = match reference(core).await {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let entries = r["entries"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let (hits, total, need) = search(entries, &query, &kind, limit);
    let words = query.split_whitespace().count();
    let results: Vec<Value> = hits
        .iter()
        .map(|e| {
            let mut o = json!({ "kind": e["kind"], "name": e["name"], "text": e["text"] });
            for k in ["perm", "url"] {
                if let Some(v) = e[k].as_str().filter(|v| !v.is_empty() && *v != "none") {
                    o[k] = json!(v);
                }
            }
            o
        })
        .collect();
    let mut out = json!({ "query": query, "results": results, "more": total.saturating_sub(hits.len()) });
    if !kind.is_empty() {
        out["kind"] = json!(kind);
    }
    if need < words {
        out["note"] = json!(format!("Nothing has all the words; these have {need} of {words}."));
    }
    if hits.is_empty() {
        out["note"] = json!("Nothing found. Try fewer or other English words, or another kind.");
    }
    ok(out)
}

// ---- screenshot ------------------------------------------------------------------

type Shot = Result<String, String>;

fn waiting() -> &'static Mutex<HashMap<u64, oneshot::Sender<Shot>>> {
    static W: OnceLock<Mutex<HashMap<u64, oneshot::Sender<Shot>>>> = OnceLock::new();
    W.get_or_init(Default::default)
}

/// Pages only this tool opens: a plugin's own page, its card in Settings ›
/// Plugins and its own settings page.
const PLUGIN_PAGES: &[&str] = &["plugin", "plugin_settings", "plugin_options"];

pub async fn screenshot(core: &Arc<Core>, args: &Value) -> Value {
    if cfg!(not(any(target_os = "windows", target_os = "macos", target_os = "linux", target_os = "android"))) {
        return fail("This Glyph cannot take pictures of itself.");
    }
    let mut page = json!({});
    if let Some(p) = args["page"].as_str().map(str::trim).filter(|p| !p.is_empty()) {
        if PLUGIN_PAGES.contains(&p) {
            let Some(id) = args["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                return fail(format!("page {p} needs `id` (the plugin's id, from list_plugins)."));
            };
            if !crate::plugins::plugins_state(core)["installed"].as_array().is_some_and(|a| a.iter().any(|x| x["id"] == id)) {
                return fail(format!("No plugin \"{id}\" is installed (install_own_plugin installs yours)."));
            }
            page[p] = json!(id);
        } else {
            match crate::mcp_tools::page_request(args) {
                Ok(req) => core.emit("open_page", req),
                Err(e) => return fail(e),
            }
        }
    }
    // A hidden or minimised window has nothing to draw.
    core.host.focus_main_window();
    let id = {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    };
    let (tx, rx) = oneshot::channel();
    waiting().lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
    // A page needs a moment to load its pictures before the picture is taken.
    let wait_ms = args["wait_ms"].as_u64().unwrap_or(if args["page"].is_string() { 1500 } else { 300 }).min(10_000);
    core.emit("mcp_screenshot", json!({ "id": id, "page": page, "wait_ms": wait_ms }));
    let answer = tokio::time::timeout(Duration::from_millis((wait_ms + 15_000).min(24_000)), rx).await;
    waiting().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    let data = match answer {
        Ok(Ok(Ok(d))) => d,
        Ok(Ok(Err(e))) => return fail(format!("The picture could not be taken: {e}")),
        _ => return fail("Glyph's window did not answer. Open Glyph (not only the tray) and try again."),
    };
    let Some((mime, b64)) = data.strip_prefix("data:").and_then(|d| d.split_once(";base64,")) else {
        return fail("The window sent no picture.");
    };
    json!({
        "content": [
            { "type": "text", "text": "Glyph as it shows now. Plugin code runs here too. Pictures from other sites (covers) may be missing in it." },
            { "type": "image", "data": b64, "mimeType": mime },
        ],
        "isError": false,
    })
}

/// The UI's answer to `mcp_screenshot`: a `data:` address, or what went wrong.
pub fn screenshot_done(id: u64, data: Option<String>, error: Option<String>) {
    if let Some(tx) = waiting().lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
        let shot = match data.filter(|d| d.starts_with("data:image/")) {
            Some(d) => Ok(d),
            None => Err(error.unwrap_or_else(|| "no picture".into())),
        };
        let _ = tx.send(shot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(kind: &str, name: &str, text: &str) -> Value {
        json!({ "kind": kind, "name": name, "text": text })
    }

    #[test]
    fn search_ranks_names_and_code_first() {
        let all = vec![
            e("text", "sp.toast", "\"A toast\""),
            e("function", "ui.toast", "Shows a toast"),
            e("doc", "api › toasts", "about toasts"),
            e("spacing part", "rows", "look.spacings key"),
            e("text", "plugins.x", "\"rows\" (protected: plugins can neither replace nor hide it)"),
        ];
        let (hits, total, need) = search(&all, "toast", "", 10);
        assert_eq!(hits[0]["name"], "ui.toast");
        assert_eq!((total, need), (3, 1));
        let (hits, _, _) = search(&all, "rows", "spacing", 10);
        assert_eq!(hits.len(), 1);
        // No entry has both words: the best with one of them.
        let (hits, _, need) = search(&all, "toast nowhere", "", 2);
        assert_eq!((hits.len(), need), (2, 1));
        assert!(search(&all, "zzz", "", 5).0.is_empty());
    }

    #[test]
    fn a_late_or_unknown_picture_is_dropped() {
        screenshot_done(999_999, Some("data:image/jpeg;base64,AAAA".into()), None);
        let (tx, rx) = oneshot::channel();
        waiting().lock().unwrap().insert(7, tx);
        screenshot_done(7, Some("not a picture".into()), Some("hidden".into()));
        assert_eq!(rx.blocking_recv().unwrap(), Err("hidden".to_string()));
    }
}

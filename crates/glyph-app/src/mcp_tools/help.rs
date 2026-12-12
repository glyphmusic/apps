//! Error catalog lookups and documentation requests.

use super::{fail, ok};
use crate::controller::Core;
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn error_lookup(args: &Value) -> Value {
    let mut wanted: Vec<String> = Vec::new();
    if let Some(c) = args.get("code").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        wanted.push(c.to_string());
    }
    if let Some(arr) = args.get("codes").and_then(Value::as_array) {
        for v in arr.iter().take(20) {
            if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if !wanted.iter().any(|x| x.eq_ignore_ascii_case(s)) { wanted.push(s.to_string()); }
            }
        }
    }
    if wanted.is_empty() { return fail("Provide `code` (e.g. \"GX-PLAY-012\") or `codes`."); }
    let mut results = Vec::new();
    let mut missing = Vec::new();
    for raw in &wanted {
        if let Some(spec) = glyph_errors::lookup(raw) {
            let lower = glyph_errors::display_code(spec.code);
            results.push(json!({
                "code": spec.code,
                "display_code": lower,
                "area": spec.area.as_str(),
                "area_name": spec.area.name(),
                "title": spec.title,
                "what_happened": spec.what_happened,
                "what_to_do": spec.what_to_do,
                "when_to_report": spec.when_to_report,
                "url": glyph_protocol::service::url(&format!("/errors/{lower}")),
                "docs_url": glyph_errors::docs_url(&spec.code),
            }));
        } else {
            missing.push(raw.clone());
        }
    }
    if results.is_empty() {
        return fail(format!("Unknown Glyph error code(s): {}", missing.join(", ")));
    }
    ok(json!({ "results": results, "missing": missing }))
}

pub(super) fn error_search(args: &Value) -> Value {
    let query = args.get("query").and_then(Value::as_str).unwrap_or("").trim();
    if query.is_empty() { return fail("Provide a non-empty `query`."); }
    let area = args.get("area").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        .map(|s| glyph_errors::Area::from_code_str(&s.to_ascii_uppercase()));
    if let Some(None) = area { return fail("Unknown `area`."); }
    let area = area.flatten();
    let limit = args.get("limit").and_then(Value::as_u64).map(|n| (n as usize).clamp(1, 25)).unwrap_or(8);
    let q = query.to_ascii_lowercase();
    let toks: Vec<&str> = q.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|t| t.len() >= 2).collect();
    let mut hits: Vec<(u32, &'static glyph_errors::ErrorSpec)> = Vec::new();
    for spec in glyph_errors::CATALOG {
        if area.is_some_and(|a| spec.area != a) { continue; }
        let (cl, tl, wl, dl) = (
            spec.code.to_ascii_lowercase(),
            spec.title.to_ascii_lowercase(),
            spec.what_happened.to_ascii_lowercase(),
            spec.what_to_do.to_ascii_lowercase(),
        );
        let mut sc = 0u32;
        if cl == q { sc += 100; } else if cl.contains(&q) { sc += 40; }
        if tl.contains(&q) { sc += 25; }
        if wl.contains(&q) || dl.contains(&q) { sc += 12; }
        for t in &toks {
            if cl.contains(t) { sc += 15; }
            if tl.contains(t) { sc += 8; }
            if wl.contains(t) { sc += 4; }
            if dl.contains(t) { sc += 3; }
        }
        if sc > 0 { hits.push((sc, spec)); }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.code.cmp(b.1.code)));
    hits.truncate(limit);
    let results: Vec<Value> = hits.into_iter().map(|(_, spec)| {
        let lower = glyph_errors::display_code(spec.code);
        json!({
            "code": spec.code,
            "display_code": lower,
            "area": spec.area.as_str(),
            "title": spec.title,
            "what_happened": spec.what_happened,
            "what_to_do": spec.what_to_do,
            "url": glyph_protocol::service::url(&format!("/errors/{lower}")),
            "docs_url": glyph_errors::docs_url(&spec.code),
        })
    }).collect();
    ok(json!({ "query": query, "results": results }))
}

pub(super) async fn docs(core: &Arc<Core>, name: &str, args: &Value) -> Value {
    let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
    let tool = if name == "docs_search" { "search_docs" } else { "read_doc" };
    match b.docs_tool(tool, args.clone()).await {
        Ok(v) => v,
        Err(e) => fail(format!("The Glyph docs could not be reached ({e}). They are also at {}", glyph_protocol::service::url("/docs"))),
    }
}

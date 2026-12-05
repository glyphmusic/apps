//! How plugins change song rows and covers (`songs.mark`, `songs.rules`,
//! permission `songs`): a badge on the cover, a tag next to the title, a
//! title or second line of their own, a dimmed or hidden row, a colour,
//! CSS classes for their style sheet and small pieces of HTML.
//!
//! Everything is checked here and handed to the UI as plain JSON. HTML is
//! never passed on as written: it is read into tags Glyph knows and written
//! out again, so no script, event handler, link or outside file gets
//! through. Pictures in it are the plugin's own look assets, sent as
//! `data:` addresses. The UI draws plugin HTML in a box it clips, so it
//! cannot cover anything outside the cover or the row.

use super::*;
use serde_json::{json, Map, Value};

/// Longest plugin HTML (one slot) before it is read.
pub const MAX_HTML: usize = 4000;
/// Deepest nesting of plugin HTML.
const MAX_DEPTH: usize = 16;
/// Most class names on one element or one decoration.
const MAX_CLASSES: usize = 10;
/// Where a badge sits on the cover.
pub const BADGE_SPOTS: &[&str] = &["top-left", "top-right", "bottom-left", "bottom-right"];
/// Tags plugin HTML may use; `br`, `hr` and `img` stand alone.
const TAGS: &[&str] = &["span", "div", "b", "i", "u", "s", "em", "strong", "small", "mark", "sup", "sub", "br", "img"];
/// More tags for a plugin's own page (`ui.page` with `html`).
const PAGE_TAGS: &[&str] = &[
    "p", "h1", "h2", "h3", "h4", "ul", "ol", "li", "hr", "blockquote", "code", "pre",
    "table", "thead", "tbody", "tr", "th", "td", "section", "header", "footer", "button",
];
const VOID: &[&str] = &["br", "img", "hr"];
/// Longest page HTML (`ui.page`).
pub const MAX_PAGE_HTML: usize = 64 * 1024;
/// Things an inline style may not use (see `check_css`): loading,
/// old script hooks, escapes that could hide them.
const STYLE_BANNED: &[&str] = &["url(", "@", "expression(", "javascript:", "-moz-binding", "behavior", "\\", "<", ">", "{", "}", "image-set(", "image(", "element("];

/// What a song decoration may hold; anything else is an error for the plugin.
const DECO_KEYS: &[&str] = &["badge", "tag", "title", "subtitle", "dim", "hide", "tint", "class", "html"];

/// A plugin's colour: `#rgb`, `#rrggbb`, `#rrggbbaa`, or `accent`.
fn color(v: &Value, what: &str) -> std::result::Result<Option<String>, String> {
    let Some(s) = v.as_str() else {
        return if v.is_null() { Ok(None) } else { Err(format!("{what} must be a colour like #ff7a6b")) };
    };
    let s = s.trim();
    if s == "accent" {
        return Ok(Some("var(--accent)".into()));
    }
    let h = s.strip_prefix('#').unwrap_or("");
    if matches!(h.len(), 3 | 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(Some(format!("#{}", h.to_ascii_lowercase())))
    } else {
        Err(format!("{what} must be a colour like #ff7a6b (or \"accent\")"))
    }
}

/// A short text (counted in characters), trimmed.
fn text(v: &Value, what: &str, max: usize) -> std::result::Result<Option<String>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s.chars().count() <= max => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
        _ => Err(format!("{what} must be a text of up to {max} characters")),
    }
}

/// Class names: 1-40 of `a-z A-Z 0-9 _ -`, separated by spaces.
fn classes(s: &str, what: &str) -> std::result::Result<Vec<String>, String> {
    let names: Vec<String> = s.split_whitespace().map(str::to_string).collect();
    if names.len() > MAX_CLASSES || names.iter().any(|n| n.len() > 40 || !n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')) {
        return Err(format!("{what}: up to {MAX_CLASSES} class names of a-z, 0-9, _ and -"));
    }
    Ok(names)
}

/// A Glyph icon name (or one a look adds with `look.icons`).
fn icon(v: &Value, what: &str) -> std::result::Result<Option<String>, String> {
    match v.as_str() {
        None if v.is_null() => Ok(None),
        Some(s) if valid_icon_name(s) => Ok(Some(s.to_string())),
        _ => Err(format!("{what} must be an icon name like \"download\" or \"star\"")),
    }
}

/// A badge or tag: `"text"` or `{ text, icon, color, background, at }`.
fn chip(v: &Value, what: &str, max: usize, spot: bool) -> std::result::Result<Option<Value>, String> {
    if v.is_null() {
        return Ok(None);
    }
    if v.is_string() {
        return Ok(text(v, what, max)?.map(|t| json!({ "text": t, "at": spot.then_some("top-right") })));
    }
    let o = v.as_object().ok_or(format!("{what} must be a text or an object"))?;
    if let Some(k) = o.keys().find(|k| !(matches!(k.as_str(), "text" | "icon" | "color" | "background") || (spot && *k == "at"))) {
        return Err(format!("{what}: unknown \"{k}\" (text, icon, color, background{})", if spot { ", at" } else { "" }));
    }
    let null = Value::Null;
    let t = text(o.get("text").unwrap_or(&null), &format!("{what}.text"), max)?;
    let i = icon(o.get("icon").unwrap_or(&null), &format!("{what}.icon"))?;
    if t.is_none() && i.is_none() {
        return Err(format!("{what} needs a text or an icon"));
    }
    let at = match o.get("at") {
        None | Some(Value::Null) => "top-right",
        Some(a) => match a.as_str().and_then(|a| BADGE_SPOTS.iter().find(|s| **s == a)) {
            Some(spot) => spot,
            None => return Err(format!("{what}.at must be one of {}", BADGE_SPOTS.join(", "))),
        },
    };
    Ok(Some(json!({
        "text": t, "icon": i,
        "color": color(o.get("color").unwrap_or(&null), &format!("{what}.color"))?,
        "background": color(o.get("background").unwrap_or(&null), &format!("{what}.background"))?,
        "at": spot.then_some(at),
    })))
}

/// Checks a decoration from `songs.mark` / `songs.rules` and gives it back
/// as the UI draws it. `asset` gives one of the plugin's look assets as a
/// `data:` address (for `<img>` in its HTML).
pub fn check_deco(v: &Value, asset: &dyn Fn(&str) -> Option<String>) -> std::result::Result<Value, String> {
    let o = v.as_object().ok_or("a decoration must be an object")?;
    if let Some(k) = o.keys().find(|k| !DECO_KEYS.contains(&k.as_str())) {
        return Err(format!("unknown \"{k}\" in a decoration ({})", DECO_KEYS.join(", ")));
    }
    let null = Value::Null;
    let get = |k: &str| o.get(k).unwrap_or(&null);
    let flag = |k: &str| match get(k) {
        Value::Null => Ok(false),
        Value::Bool(b) => Ok(*b),
        _ => Err(format!("{k} must be true or false")),
    };
    let mut out = Map::new();
    if let Some(b) = chip(get("badge"), "badge", 12, true)? {
        out.insert("badge".into(), b);
    }
    if let Some(t) = chip(get("tag"), "tag", 24, false)? {
        out.insert("tag".into(), t);
    }
    if let Some(t) = text(get("title"), "title", 200)? {
        out.insert("title".into(), json!(t));
    }
    if let Some(t) = text(get("subtitle"), "subtitle", 200)? {
        out.insert("subtitle".into(), json!(t));
    }
    if flag("dim")? {
        out.insert("dim".into(), json!(true));
    }
    if flag("hide")? {
        out.insert("hide".into(), json!(true));
    }
    if let Some(c) = color(get("tint"), "tint")? {
        out.insert("tint".into(), json!(c));
    }
    match get("class") {
        Value::Null => {}
        Value::String(s) => {
            let c = classes(s, "class")?;
            if !c.is_empty() {
                out.insert("class".into(), json!(c.join(" ")));
            }
        }
        _ => return Err("class must be a text of class names".into()),
    }
    match get("html") {
        Value::Null => {}
        Value::Object(h) => {
            if let Some(k) = h.keys().find(|k| !matches!(k.as_str(), "cover" | "row" | "title")) {
                return Err(format!("html: unknown \"{k}\" (cover, row, title)"));
            }
            let mut html = Map::new();
            for (slot, v) in h {
                let s = v.as_str().ok_or(format!("html.{slot} must be a text"))?;
                let clean = sanitize_html(s, asset).map_err(|e| format!("html.{slot}: {e}"))?;
                if !clean.is_empty() {
                    html.insert(slot.clone(), json!(clean));
                }
            }
            if !html.is_empty() {
                out.insert("html".into(), Value::Object(html));
            }
        }
        _ => return Err("html must be an object like { \"cover\": \"<b>Hi</b>\" }".into()),
    }
    Ok(Value::Object(out))
}

/// What a rule from `songs.rules` matches (all given parts must fit).
const WHEN_KEYS: &[&str] = &["downloaded", "liked", "explicit", "playing", "artists", "words", "albums", "refs", "min_s", "max_s"];

/// Checks one rule (`{ when, deco }`) and gives it back normalised: lists
/// lowercased, numbers within a day.
pub fn check_rule(v: &Value, asset: &dyn Fn(&str) -> Option<String>) -> std::result::Result<Value, String> {
    let o = v.as_object().ok_or("a rule must be an object { when, deco }")?;
    if let Some(k) = o.keys().find(|k| !matches!(k.as_str(), "when" | "deco")) {
        return Err(format!("unknown \"{k}\" in a rule (when, deco)"));
    }
    let deco = check_deco(o.get("deco").ok_or("a rule needs a deco")?, asset)?;
    let empty = Map::new();
    let when = match o.get("when") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(w)) => w,
        Some(_) => return Err("when must be an object".into()),
    };
    if let Some(k) = when.keys().find(|k| !WHEN_KEYS.contains(&k.as_str())) {
        return Err(format!("unknown \"{k}\" in when ({})", WHEN_KEYS.join(", ")));
    }
    let mut w = Map::new();
    for k in ["downloaded", "liked", "explicit", "playing"] {
        match when.get(k) {
            None | Some(Value::Null) => {}
            Some(Value::Bool(b)) => {
                w.insert(k.into(), json!(b));
            }
            Some(_) => return Err(format!("when.{k} must be true or false")),
        }
    }
    for (k, max) in [("artists", 500), ("words", 100), ("albums", 200), ("refs", 5000)] {
        let Some(v) = when.get(k).filter(|v| !v.is_null()) else { continue };
        let a = v.as_array().ok_or(format!("when.{k} must be a list of texts"))?;
        if a.len() > max {
            return Err(format!("when.{k}: at most {max}"));
        }
        let list: Vec<String> = a.iter().filter_map(Value::as_str).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty() && s.chars().count() <= 200).collect();
        if !list.is_empty() {
            w.insert(k.into(), json!(list));
        }
    }
    for k in ["min_s", "max_s"] {
        match when.get(k) {
            None | Some(Value::Null) => {}
            Some(v) => match v.as_u64().filter(|s| *s <= 24 * 3600) {
                Some(s) => {
                    w.insert(k.into(), json!(s));
                }
                None => return Err(format!("when.{k} must be seconds (0 to 86400)")),
            },
        }
    }
    Ok(json!({ "when": w, "deco": deco }))
}

fn escape_into(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '&' => out.push_str("&amp;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
}

/// Text between tags: written out escaped; entities (`&amp;`, `&#9733;`)
/// are kept as they are.
fn text_into(out: &mut String, s: &str) {
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        escape_into(out, &rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail.find(';').filter(|e| (1..=10).contains(e) && tail[..*e].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#'));
        match end {
            Some(e) => {
                out.push('&');
                out.push_str(&tail[..=e]);
                rest = &tail[e + 1..];
            }
            None => {
                out.push_str("&amp;");
                rest = tail;
            }
        }
    }
    escape_into(out, rest);
}

/// An inline `style`: short, and nothing that loads or escapes.
fn check_style(s: &str) -> std::result::Result<(), String> {
    let low = s.to_ascii_lowercase();
    if s.len() > 500 {
        return Err("a style may have 500 characters".into());
    }
    if let Some(b) = STYLE_BANNED.iter().find(|b| low.contains(*b)) {
        return Err(format!("a style may not use {b}"));
    }
    Ok(())
}

/// Reads `html` into tags Glyph allows and writes it out again (see the
/// module docs). Errors name what is not allowed, for the plugin's maker.
pub fn sanitize_html(html: &str, asset: &dyn Fn(&str) -> Option<String>) -> std::result::Result<String, String> {
    clean_html(html, asset, false)
}

/// [`sanitize_html`] for a plugin's own page: longer, more tags (headings,
/// paragraphs, lists, tables, buttons), and `data-action="id"` on any tag:
/// clicking it sends the plugin a `page` event with that action.
pub fn sanitize_page_html(html: &str, asset: &dyn Fn(&str) -> Option<String>) -> std::result::Result<String, String> {
    clean_html(html, asset, true)
}

fn clean_html(html: &str, asset: &dyn Fn(&str) -> Option<String>, page: bool) -> std::result::Result<String, String> {
    let max = if page { MAX_PAGE_HTML } else { MAX_HTML };
    if html.len() > max {
        return Err(format!("at most {max} characters"));
    }
    let b = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut open: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let Some(off) = html[i..].find('<') else {
            text_into(&mut out, &html[i..]);
            break;
        };
        text_into(&mut out, &html[i..i + off]);
        i += off;
        if html[i..].starts_with("<!--") {
            i = html[i..].find("-->").map(|e| i + e + 3).ok_or("a comment is not closed")?;
            continue;
        }
        let end = html[i..].find('>').map(|e| i + e).ok_or("a tag is not closed")?;
        let inner = &html[i + 1..end];
        i = end + 1;
        if let Some(name) = inner.strip_prefix('/') {
            let name = name.trim().to_ascii_lowercase();
            match open.last() {
                Some(top) if *top == name => {
                    open.pop();
                    out.push_str("</");
                    out.push_str(&name);
                    out.push('>');
                }
                _ => return Err(format!("</{name}> closes a tag that is not open")),
            }
            continue;
        }
        let self_closed = inner.trim_end().ends_with('/');
        let inner = inner.trim_end().trim_end_matches('/');
        let name_end = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
        let name = inner[..name_end].to_ascii_lowercase();
        let Some(tag) = TAGS.iter().chain(if page { PAGE_TAGS } else { &[] }).find(|t| **t == name) else {
            let all: Vec<&str> = TAGS.iter().chain(if page { PAGE_TAGS } else { &[] }).copied().collect();
            return Err(format!("<{name}> is not allowed (allowed: {})", all.join(", ")));
        };
        out.push('<');
        out.push_str(tag);
        if *tag == "button" {
            out.push_str(" type=\"button\"");
        }
        let mut has_src = false;
        for (k, v) in attributes(&inner[name_end..])? {
            match (k.as_str(), *tag) {
                ("class", _) => {
                    let c = classes(&v, "class")?;
                    if !c.is_empty() {
                        out.push_str(" class=\"");
                        escape_into(&mut out, &c.join(" "));
                        out.push('"');
                    }
                }
                ("title" | "alt", _) if v.chars().count() <= 200 => {
                    out.push(' ');
                    out.push_str(&k);
                    out.push_str("=\"");
                    escape_into(&mut out, &v);
                    out.push('"');
                }
                ("style", _) => {
                    check_style(&v)?;
                    out.push_str(" style=\"");
                    escape_into(&mut out, &v);
                    out.push('"');
                }
                ("src", "img") => {
                    let data = asset(&v).ok_or(format!("<img src=\"{v}\">: src must be one of the plugin's look assets (a picture)"))?;
                    if !data.starts_with("data:image/") {
                        return Err("<img> shows pictures only".into());
                    }
                    out.push_str(" src=\"");
                    escape_into(&mut out, &data);
                    out.push('"');
                    has_src = true;
                }
                ("data-action", _) if page && valid_key(&v) => {
                    out.push_str(" data-action=\"");
                    out.push_str(&v);
                    out.push('"');
                }
                ("width" | "height", "img") if v.parse::<u16>().is_ok_and(|n| n <= 512) => {
                    out.push(' ');
                    out.push_str(&k);
                    out.push_str("=\"");
                    out.push_str(&v);
                    out.push('"');
                }
                _ => return Err(format!("the attribute {k} is not allowed on <{tag}> (class, title, style{}; img: src, alt, width, height)", if page { ", data-action" } else { "" })),
            }
        }
        if *tag == "img" && !has_src {
            return Err("<img> needs a src".into());
        }
        out.push('>');
        if !VOID.contains(tag) && !self_closed {
            if open.len() >= MAX_DEPTH {
                return Err(format!("tags nested deeper than {MAX_DEPTH}"));
            }
            open.push(*tag);
        } else if !VOID.contains(tag) {
            out.push_str("</");
            out.push_str(tag);
            out.push('>');
        }
    }
    while let Some(tag) = open.pop() {
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
    }
    Ok(out)
}

/// `name="value"` pairs of a tag (`'`, `"` or no quotes; a bare name is
/// an empty value), names lowercased.
fn attributes(s: &str) -> std::result::Result<Vec<(String, String)>, String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return Ok(out);
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' {
            i += 1;
        }
        let name = s[start..i].to_ascii_lowercase();
        if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
            return Err(format!("\"{}\" is not an attribute", &s[start..i]));
        }
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            out.push((name, String::new()));
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let value = if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
            let q = b[i] as char;
            let end = s[i + 1..].find(q).ok_or(format!("the value of {name} is not closed"))?;
            let v = s[i + 1..i + 1 + end].to_string();
            i += end + 2;
            v
        } else {
            let start = i;
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
            s[start..i].to_string()
        };
        if out.iter().any(|(n, _)| *n == name) {
            return Err(format!("the attribute {name} is there twice"));
        }
        out.push((name, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn html_keeps_only_safe_tags() {
        assert_eq!(sanitize_html("<b class='x y'>Hi</b> & <i>you</i>", &none).unwrap(), "<b class=\"x y\">Hi</b> &amp; <i>you</i>");
        assert_eq!(sanitize_html("<span>&#9733; 4.5", &none).unwrap(), "<span>&#9733; 4.5</span>");
        assert!(sanitize_html("<script>alert(1)</script>", &none).is_err());
        assert!(sanitize_html("<b onclick='x()'>Hi</b>", &none).is_err());
        assert!(sanitize_html("<a href='https://x'>x</a>", &none).is_err());
        assert!(sanitize_html("<span style='background:url(x)'>x</span>", &none).is_err());
        assert!(sanitize_html("<span style='color:red'>x</span>", &none).is_ok());
        assert!(sanitize_html("<img src='https://evil/x.png'>", &none).is_err());
        assert!(sanitize_html("<b>x</i>", &none).is_err());
        let asset = |n: &str| (n == "star.png").then(|| "data:image/png;base64,AAAA".to_string());
        assert_eq!(sanitize_html("<img src=star.png alt=\"*\">", &asset).unwrap(), "<img src=\"data:image/png;base64,AAAA\" alt=\"*\">");
        assert_eq!(sanitize_html("a < b", &none).err(), Some("a tag is not closed".into()));
        assert_eq!(sanitize_html("<br/>x<br>", &none).unwrap(), "<br>x<br>");
        assert!(sanitize_html("<h1>x</h1>", &none).is_err());
        assert_eq!(sanitize_page_html("<h1>Hi</h1><button data-action=\"go\">Go</button>", &none).unwrap(), "<h1>Hi</h1><button type=\"button\" data-action=\"go\">Go</button>");
        assert!(sanitize_page_html("<button onclick=x>Go</button>", &none).is_err());
        assert!(sanitize_page_html("<p data-action=\"Bad Id\">x</p>", &none).is_err());
        assert!(sanitize_page_html("<form><input></form>", &none).is_err());
    }

    #[test]
    fn decorations_are_checked() {
        let d = check_deco(&json!({ "badge": "HQ", "tag": { "text": "Saved", "icon": "download", "color": "accent" }, "dim": true, "class": "mine big" }), &none).unwrap();
        assert_eq!(d["badge"]["text"], "HQ");
        assert_eq!(d["badge"]["at"], "top-right");
        assert_eq!(d["tag"]["color"], "var(--accent)");
        assert_eq!(d["class"], "mine big");
        assert!(check_deco(&json!({ "sparkle": true }), &none).is_err());
        assert!(check_deco(&json!({ "badge": { "text": "x", "at": "middle" } }), &none).is_err());
        assert!(check_deco(&json!({ "tint": "red" }), &none).is_err());
        assert!(check_deco(&json!({ "html": { "cover": "<script>" } }), &none).is_err());
        let r = check_rule(&json!({ "when": { "downloaded": true, "artists": ["  Daft Punk "] }, "deco": { "badge": { "icon": "download" } } }), &none).unwrap();
        assert_eq!(r["when"]["artists"][0], "daft punk");
        assert!(check_rule(&json!({ "when": { "mood": "happy" }, "deco": {} }), &none).is_err());
    }
}

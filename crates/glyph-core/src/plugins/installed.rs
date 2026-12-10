use super::*;

// ------------------------------------------------------------------ installed

/// Where an installed plugin came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub repo: String,
    #[serde(default)]
    pub path: String,
    pub rev: String,
    #[serde(default)]
    pub checked: bool,
    pub installed_at: u64,
}

/// `repo` of plugins put into the plugins folder by hand (no
/// `origin.json`): plugin makers testing their work before publishing.
pub const LOCAL_REPO: &str = "local";

impl Origin {
    pub(super) fn local() -> Self {
        Self { repo: LOCAL_REPO.into(), path: String::new(), rev: "local".into(), checked: false, installed_at: 0 }
    }

    /// Put into the plugins folder by hand, not installed from GitHub.
    pub fn is_local(&self) -> bool {
        self.repo == LOCAL_REPO
    }

    /// Installed from a repo of the `glyphmusic` org; local plugins never.
    pub fn official(&self) -> bool {
        !self.is_local() && official_repo(&self.repo)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub manifest: Manifest,
    pub origin: Origin,
}

impl Installed {
    /// The catalog's listing of this plugin when it is newer (same repo),
    /// or the same version listed at another commit with a different
    /// manifest: an older Glyph saved it without the fields it did not know
    /// yet (like a look's app icon), so it is installed again in full.
    pub fn update_in<'a>(&self, catalog: &'a Catalog) -> Option<&'a Listing> {
        let l = self.listing_in(catalog)?;
        let newer = is_newer(&l.manifest.version, &self.manifest.version);
        let refresh = l.checked && l.manifest.version == self.manifest.version && l.rev != self.origin.rev && l.manifest != self.manifest;
        ((newer || refresh) && l.installable().is_ok()).then_some(l)
    }

    /// When the newest version does not fit this Glyph: the newest earlier
    /// one that does and is newer than this (or, for a plugin this Glyph
    /// paused, any that fits).
    pub fn fitting_update_in<'a>(&self, catalog: &'a Catalog) -> Option<(&'a Listing, &'a VersionRef)> {
        let l = self.listing_in(catalog)?;
        let v = l.fitting_version()?;
        let paused = !self.fits();
        (paused || is_newer(&v.version, &self.manifest.version)).then_some((l, v))
    }

    fn listing_in<'a>(&self, catalog: &'a Catalog) -> Option<&'a Listing> {
        catalog.find(&self.manifest.id).filter(|l| l.repo.eq_ignore_ascii_case(&self.origin.repo))
    }

    /// Fits this Glyph's version (see [`installed_unfit`] for those that do not).
    pub fn fits(&self) -> bool {
        self.manifest.validate(app_version()).is_ok()
    }
}

/// Installed plugins that are still valid for this Glyph, sorted by name.
pub fn installed() -> Vec<Installed> {
    scan().into_iter().filter_map(|(p, ok)| ok.is_ok().then_some(p)).collect()
}

/// Installed plugins this Glyph's version does not fit (`min_app` or
/// `max_app`), with why: kept but paused until an update (of Glyph or of
/// the plugin) fits.
pub fn installed_unfit() -> Vec<(Installed, Invalid)> {
    scan()
        .into_iter()
        .filter_map(|(p, ok)| match ok {
            Err(e @ (Invalid::NeedsNewerApp | Invalid::NeedsOlderApp)) => Some((p, e)),
            _ => None,
        })
        .collect()
}

/// Puts `v` (sorted by name) in the user's order: plugins in `order` first,
/// as listed, the rest after them by name. The first plugin wins when two
/// change the same thing (font, icon, text …).
pub fn sort_by_order(v: &mut [Installed], order: &[String]) {
    v.sort_by_key(|p| order.iter().position(|id| *id == p.manifest.id).unwrap_or(usize::MAX));
}

/// The order after the user picked `id` to win over `over`: `id` moves
/// right before `over`; everything else keeps its place. `current` is the
/// installed plugins' ids in their order now.
pub fn prefer(current: &[String], id: &str, over: &str) -> Vec<String> {
    let mut v: Vec<String> = current.iter().filter(|x| *x != id).cloned().collect();
    let at = v.iter().position(|x| x == over).unwrap_or(0);
    v.insert(at, id.to_string());
    v
}

fn scan() -> Vec<(Installed, Result<(), Invalid>)> {
    let Ok(dir) = std::fs::read_dir(plugins_dir()) else { return Vec::new() };
    let mut out: Vec<(Installed, Result<(), Invalid>)> = dir
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let p = e.path();
            let manifest: Manifest = paths::read_json(&p.join(MANIFEST_FILE))?;
            // No origin.json: copied in by hand to try it out (local).
            let origin: Origin = paths::read_json(&p.join("origin.json")).unwrap_or_else(Origin::local);
            // The folder name is the id; anything else was tampered with.
            if e.file_name().to_str() != Some(manifest.id.as_str()) {
                return None;
            }
            let ok = manifest.validate(app_version());
            Some((Installed { manifest, origin }, ok))
        })
        .collect();
    out.sort_by_key(|a| a.0.manifest.name.to_lowercase());
    out
}

impl Installed {
    /// The plugin's code, if it has some: `code.wasm` / `code.js` for
    /// installed plugins, the manifest's `main` for local ones.
    pub fn code_path(&self) -> Option<PathBuf> {
        let main = self.manifest.main.as_ref()?;
        let dir = plugins_dir().join(&self.manifest.id);
        Some(if self.origin.is_local() { dir.join(main) } else { dir.join(code_file(main)) })
    }

    pub fn dir(&self) -> PathBuf {
        plugins_dir().join(&self.manifest.id)
    }

    /// A file of the plugin's look on disk: in `look/` for installed
    /// plugins, next to the manifest for local ones.
    pub fn look_file(&self, name: &str) -> Option<PathBuf> {
        if !self.manifest.files().iter().any(|f| *f == name) || !valid_path(name) {
            return None;
        }
        let dir = self.dir();
        Some(if self.origin.is_local() { dir.join(name) } else { dir.join(LOOK_DIR).join(name) })
    }

    /// A look file's bytes when they pass [`check_look_file`].
    fn look_bytes(&self, name: &str) -> Option<Vec<u8>> {
        let bytes = std::fs::read(self.look_file(name)?).ok()?;
        match check_plugin_file(&self.manifest, name, &bytes) {
            Ok(()) => Some(bytes),
            Err(e) => {
                tracing::warn!(plugin = %self.manifest.id, "look: {e:#}");
                None
            }
        }
    }

    /// The look's style sheet, checked, with its assets inlined as `data:`
    /// addresses (so the UI loads nothing).
    pub fn look_css(&self) -> Option<String> {
        let name = self.manifest.look.as_ref()?.css.as_ref()?;
        let css = String::from_utf8(self.look_bytes(name)?).ok()?;
        let out = inline_css(&css, |a| self.look_bytes(a));
        if out.is_none() {
            tracing::warn!(plugin = %self.manifest.id, "look: a file the style sheet uses is missing");
        }
        out
    }

    /// The icons the look replaces: name -> SVG text.
    pub fn look_icons(&self) -> BTreeMap<String, String> {
        let Some(look) = &self.manifest.look else { return BTreeMap::new() };
        look.icons
            .iter()
            .filter_map(|(name, file)| {
                let svg = String::from_utf8(self.look_bytes(file)?).ok()?;
                (svg.len() <= MAX_ICON).then(|| (name.clone(), svg))
            })
            .collect()
    }

    /// Optional hover-state SVGs per icon name: name -> SVG text.
    pub fn look_icons_hover(&self) -> BTreeMap<String, String> {
        let Some(look) = &self.manifest.look else { return BTreeMap::new() };
        look.icons_hover
            .iter()
            .filter_map(|(name, file)| {
                let svg = String::from_utf8(self.look_bytes(file)?).ok()?;
                (svg.len() <= MAX_ICON).then(|| (name.clone(), svg))
            })
            .collect()
    }

    /// A font file of the look (`font` or `mono`) as a `data:` address, so
    /// the UI loads nothing; `None` for Glyph's own fonts.
    pub fn look_font_data(&self, font: &str) -> Option<String> {
        use base64::Engine;
        if !is_font_file(font) {
            return None;
        }
        let bytes = self.look_bytes(font)?;
        Some(format!("data:{};base64,{}", mime_of(font)?, base64::engine::general_purpose::STANDARD.encode(bytes)))
    }

    /// The look's app icon (.png bytes), checked.
    pub fn look_app_icon(&self) -> Option<Vec<u8>> {
        self.look_bytes(self.manifest.look.as_ref()?.app_icon.as_ref()?)
    }

    /// A look file as a `data:` address (for the plugin page's preview),
    /// when it passes [`check_look_file`].
    pub fn look_data_url(&self, name: &str) -> Option<String> {
        use base64::Engine;
        let bytes = self.look_bytes(name)?;
        Some(format!("data:{};base64,{}", mime_of(name)?, base64::engine::general_purpose::STANDARD.encode(bytes)))
    }

    /// What of the look does not work, one line each (a missing file, an
    /// app icon of the wrong size …), for the plugin page. Glyph skips
    /// these parts and uses its own.
    pub fn look_problems(&self) -> Vec<String> {
        self.manifest.files()
            .into_iter()
            .filter_map(|name| {
                let Some(path) = self.look_file(name) else { return Some(format!("{name}: not a file of the plugin")) };
                let Ok(bytes) = std::fs::read(&path) else { return Some(format!("{name}: missing")) };
                check_plugin_file(&self.manifest, name, &bytes).err().map(|e| format!("{e:#}"))
            })
            .collect()
    }

    /// The plugin's own picture as a `data:` address, checked.
    pub fn icon_data_url(&self) -> Option<String> {
        self.look_data_url(self.manifest.icon.as_ref()?)
    }

    /// The look's background pictures that are on disk, in manifest order
    /// (index, file).
    pub fn look_backgrounds(&self) -> Vec<(usize, PathBuf)> {
        let Some(look) = &self.manifest.look else { return Vec::new() };
        look.backgrounds.iter().enumerate().filter_map(|(i, b)| self.look_file(b).filter(|p| p.is_file()).map(|p| (i, p))).collect()
    }
}

/// Folder of an installed plugin's look files.
pub const LOOK_DIR: &str = "look";

/// Checks that `bytes` are the code `main` names: a WebAssembly module or a
/// JavaScript file (UTF-8 text), of acceptable size.
pub fn check_code(main: &str, bytes: &[u8]) -> Result<()> {
    if is_script(main) {
        if bytes.len() > MAX_SCRIPT {
            bail!("the script is larger than {} MiB", MAX_SCRIPT / (1024 * 1024));
        }
        let text = std::str::from_utf8(bytes).map_err(|_| anyhow!("the script is not UTF-8 text"))?;
        if text.contains('\0') {
            bail!("the script contains a NUL character");
        }
        return Ok(());
    }
    if bytes.len() > MAX_CODE {
        bail!("plugin code is larger than {} MiB", MAX_CODE / (1024 * 1024));
    }
    if !bytes.starts_with(b"\0asm") {
        bail!("plugin code is not a WebAssembly module");
    }
    Ok(())
}

/// Downloads the code of `listing` (its `main`, at the listed commit);
/// `None` for plugins without code.
pub async fn fetch_code(http: &reqwest::Client, listing: &Listing) -> Result<Option<Vec<u8>>> {
    let Some(main) = &listing.manifest.main else { return Ok(None) };
    if !valid_repo(&listing.repo) || !valid_path(&listing.path) || !valid_path(main) || !listing.rev.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b)) {
        bail!("invalid plugin location");
    }
    let file = if listing.path.is_empty() { main.clone() } else { format!("{}/{main}", listing.path) };
    let url = format!("https://raw.githubusercontent.com/{}/{}/{file}", listing.repo, listing.rev);
    let r = http.get(url).send().await?.error_for_status()?;
    if r.content_length().is_some_and(|n| n as usize > MAX_CODE) {
        bail!("plugin code is larger than {} MiB", MAX_CODE / (1024 * 1024));
    }
    let mut body = r.bytes_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = body.next().await {
        bytes.extend_from_slice(&chunk?);
        if bytes.len() > MAX_CODE {
            bail!("plugin code is larger than {} MiB", MAX_CODE / (1024 * 1024));
        }
    }
    check_code(main, &bytes)?;
    Ok(Some(bytes))
}

/// Checks one file of `look`: the style sheet with [`check_css`], fonts and
/// pictures by size and type.
pub fn check_look_file(look: &LookSpec, name: &str, bytes: &[u8]) -> Result<()> {
    let max = look.max_size(name);
    if bytes.len() > max {
        bail!("{name}: at most {} KB", max / 1024);
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let ok = match ext.as_str() {
        "css" => {
            let css = std::str::from_utf8(bytes).map_err(|_| anyhow!("{name}: the style sheet is not UTF-8 text"))?;
            return check_css(css, &look.assets).map_err(|e| anyhow!("{name}: {e}"));
        }
        "png" if look.app_icon.as_deref() == Some(name) => return check_app_icon(bytes).map_err(|e| anyhow!("{name}: {e}")),
        "png" | "jpg" | "jpeg" | "webp" => crate::backgrounds::image_ext(bytes).is_some(),
        "gif" => bytes.starts_with(b"GIF8"),
        "mp4" | "webm" => crate::backgrounds::media_ext(bytes) == Some(ext.as_str()),
        "svg" => std::str::from_utf8(bytes).is_ok_and(|s| s.contains("<svg")),
        "woff2" => bytes.starts_with(b"wOF2"),
        "woff" => bytes.starts_with(b"wOFF"),
        "ttf" => bytes.starts_with(&[0, 1, 0, 0]) || bytes.starts_with(b"true"),
        "otf" => bytes.starts_with(b"OTTO"),
        _ => false,
    };
    if !ok {
        bail!("{name}: not a {ext} file");
    }
    Ok(())
}

/// Checks one file of the plugin (from [`Manifest::files`]): as a file of
/// its look, and as its icon.
pub fn check_plugin_file(m: &Manifest, name: &str, bytes: &[u8]) -> Result<()> {
    if let Some(look) = m.look.as_ref().filter(|l| l.files().iter().any(|f| *f == name)) {
        check_look_file(look, name, bytes)?;
    }
    if m.icon.as_deref() == Some(name) {
        check_icon(name, bytes)?;
    }
    if !m.files().iter().any(|f| *f == name) {
        bail!("{name}: not a file of the plugin");
    }
    Ok(())
}

/// Checks a plugin's own picture: small, a square PNG ([`ICON_SIDES`]
/// pixels), a WebP or an SVG.
pub fn check_icon(name: &str, bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_PLUGIN_ICON {
        bail!("{name}: the icon may have {} KB", MAX_PLUGIN_ICON / 1024);
    }
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("png") => {
            let (w, h) = png_size(bytes).ok_or_else(|| anyhow!("{name}: not a PNG file"))?;
            if w != h || !ICON_SIDES.contains(&w) {
                bail!("{name}: the icon must be square, {} to {} pixels (it is {w} x {h})", ICON_SIDES.start(), ICON_SIDES.end());
            }
        }
        Some("webp") if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" => {}
        Some("svg") if std::str::from_utf8(bytes).is_ok_and(|s| s.contains("<svg") && !s.to_ascii_lowercase().contains("<script")) => {}
        _ => bail!("{name}: the icon is not a .png, .webp or .svg file"),
    }
    Ok(())
}

/// Width and height of a PNG.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    Some((u32::from_be_bytes(bytes[16..20].try_into().ok()?), u32::from_be_bytes(bytes[20..24].try_into().ok()?)))
}

/// Checks an app icon: a PNG, square, [`APP_ICON_SIDES`] pixels.
pub fn check_app_icon(bytes: &[u8]) -> Result<()> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        bail!("the app icon is not a PNG file");
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().expect("4 bytes"));
    let h = u32::from_be_bytes(bytes[20..24].try_into().expect("4 bytes"));
    if w != h || !APP_ICON_SIDES.contains(&w) {
        bail!("the app icon must be square, {} to {} pixels (it is {w} x {h})", APP_ICON_SIDES.start(), APP_ICON_SIDES.end());
    }
    Ok(())
}

/// Downloads the files of `listing`'s look (style sheet, pictures, fonts,
/// icons, at the listed commit), checked; empty without a look.
pub async fn fetch_look(http: &reqwest::Client, listing: &Listing) -> Result<Vec<(String, Vec<u8>)>> {
    let m = &listing.manifest;
    if m.files().is_empty() {
        return Ok(Vec::new());
    }
    if !valid_repo(&listing.repo) || !valid_path(&listing.path) || !listing.rev.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b)) {
        bail!("invalid plugin location");
    }
    let mut out = Vec::new();
    let mut total = 0usize;
    for name in m.files() {
        if !valid_path(name) {
            bail!("invalid look file");
        }
        let file = if listing.path.is_empty() { name.clone() } else { format!("{}/{name}", listing.path) };
        let url = format!("https://raw.githubusercontent.com/{}/{}/{file}", listing.repo, listing.rev);
        let r = http.get(url).send().await?.error_for_status()?;
        let max = m.max_file_size(name);
        if r.content_length().is_some_and(|n| n as usize > max) {
            bail!("{name} is too large");
        }
        let mut body = r.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = body.next().await {
            bytes.extend_from_slice(&chunk?);
            if bytes.len() > max {
                bail!("{name} is too large");
            }
        }
        total += bytes.len();
        if total > MAX_LOOK_TOTAL {
            bail!("the look's files are larger than {} MB together", MAX_LOOK_TOTAL / (1024 * 1024));
        }
        check_plugin_file(m, name, &bytes)?;
        out.push((name.clone(), bytes));
    }
    Ok(out)
}

/// Installs (or updates) `listing` with its `code` (from [`fetch_code`]).
/// Another repo's plugin with the same id is refused rather than replaced.
pub fn install(listing: &Listing, code: Option<&[u8]>) -> Result<Installed> {
    install_with_look(listing, code, &[])
}

/// [`install`] with the files of the plugin's look (from [`fetch_look`]).
pub fn install_with_look(listing: &Listing, code: Option<&[u8]>, look: &[(String, Vec<u8>)]) -> Result<Installed> {
    listing.installable().map_err(|e| anyhow!("{}: {e}", listing.manifest.id))?;
    let id = &listing.manifest.id;
    let dir = plugins_dir().join(id);
    if let Some(origin) = paths::read_json::<Origin>(&dir.join("origin.json")) {
        if !origin.repo.eq_ignore_ascii_case(&listing.repo) {
            bail!("another plugin ({}) already uses the id {id}", origin.repo);
        }
    }
    match (&listing.manifest.main, code) {
        (Some(main), Some(code)) => check_code(main, code)?,
        (Some(_), None) => bail!("{id}: the plugin's code is missing"),
        (None, _) => {}
    }
    // Every file the look names, checked, and nothing else.
    let wanted: Vec<&String> = listing.manifest.files();
    if look.iter().map(|(_, b)| b.len()).sum::<usize>() > MAX_LOOK_TOTAL {
        bail!("{id}: the look's files are too large together");
    }
    for name in &wanted {
        let Some((_, bytes)) = look.iter().find(|(n, _)| n == *name) else { bail!("{id}: {name} of the look is missing") };
        check_plugin_file(&listing.manifest, name, bytes)?;
    }
    // An update cannot reuse a key under a changed destination declaration.
    if let Some(old) = paths::read_json::<Manifest>(&dir.join(MANIFEST_FILE)).filter(|m| m.id == *id) {
        for item in old.settings.iter().flat_map(|s| &s.items).filter(|i| i.secret && i.credential.is_some()) {
            if listing.manifest.item(&item.id).is_none_or(|new| !new.secret || new.credential != item.credential) {
                crate::plugin_credentials::store(id, item, "")?;
            }
        }
    }
    let origin = Origin {
        repo: listing.repo.clone(),
        path: listing.path.clone(),
        rev: listing.rev.clone(),
        checked: listing.checked,
        installed_at: paths::now_unix(),
    };
    std::fs::create_dir_all(&dir)?;
    // One kind of code at a time: the other file goes.
    let keep = listing.manifest.main.as_deref().map(code_file);
    for f in [CODE_FILE, SCRIPT_FILE] {
        if Some(f) != keep && dir.join(f).exists() {
            std::fs::remove_file(dir.join(f))?;
        }
    }
    if let (Some(code), Some(file)) = (code, keep) {
        // Written beside, then moved: a running copy never reads half a file.
        let tmp = dir.join(format!("{file}.part"));
        std::fs::write(&tmp, code)?;
        std::fs::rename(&tmp, dir.join(file))?;
    }
    // The look's files replace the old ones (written beside, then swapped).
    let look_dir = dir.join(LOOK_DIR);
    let fresh = dir.join("look.part");
    if fresh.exists() {
        std::fs::remove_dir_all(&fresh)?;
    }
    if !wanted.is_empty() {
        for name in &wanted {
            let (_, bytes) = look.iter().find(|(n, _)| n == *name).expect("checked above");
            let to = fresh.join(name);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(to, bytes)?;
        }
    }
    if look_dir.exists() {
        std::fs::remove_dir_all(&look_dir)?;
    }
    if !wanted.is_empty() {
        std::fs::rename(&fresh, &look_dir)?;
    }
    paths::write_json(&dir.join(MANIFEST_FILE), &listing.manifest)?;
    paths::write_json(&dir.join("origin.json"), &origin)?;
    Ok(Installed { manifest: listing.manifest.clone(), origin })
}

/// Values of a plugin's settings items (`values.json`), by item id.
pub fn load_values(id: &str) -> serde_json::Map<String, serde_json::Value> {
    if !valid_id(id) {
        return Default::default();
    }
    paths::read_json(&plugins_dir().join(id).join("values.json")).unwrap_or_default()
}

pub fn save_values(id: &str, values: &serde_json::Map<String, serde_json::Value>) -> Result<()> {
    if !valid_id(id) {
        bail!("invalid plugin id");
    }
    paths::write_json(&plugins_dir().join(id).join("values.json"), values)
}

/// The value of `item` in `values`, else its default, else the type's
/// empty value.
pub fn item_value(item: &SettingItem, values: &serde_json::Map<String, serde_json::Value>) -> serde_json::Value {
    if let Some(v) = values.get(&item.id) {
        return v.clone();
    }
    if let Some(d) = &item.default {
        return d.clone();
    }
    match item.kind.as_str() {
        "toggle" => serde_json::Value::Bool(false),
        "slider" => serde_json::json!(item.min.unwrap_or(0.0)),
        "select" => item.options.first().map(|o| serde_json::Value::String(o.value.clone())).unwrap_or_default(),
        "text" => serde_json::Value::String(String::new()),
        _ => serde_json::Value::Null,
    }
}

/// `value` fits `item` (a plugin or the UI setting it); sliders are
/// clamped and snapped to their step.
pub fn coerce_value(item: &SettingItem, value: &serde_json::Value) -> Option<serde_json::Value> {
    match item.kind.as_str() {
        "toggle" => value.as_bool().map(serde_json::Value::Bool),
        "slider" => {
            let (min, max) = (item.min.unwrap_or(0.0), item.max.unwrap_or(100.0));
            let mut x = value.as_f64()?.clamp(min, max);
            if let Some(step) = item.step {
                x = (min + ((x - min) / step).round() * step).clamp(min, max);
            }
            Some(serde_json::json!(x))
        }
        "select" => value.as_str().filter(|s| item.options.iter().any(|o| o.value == *s)).map(|s| serde_json::Value::String(s.into())),
        "text" => value.as_str().map(|s| serde_json::Value::String(s.chars().take(500).collect())),
        _ => None,
    }
}

/// Settings rows hidden by `plugins` (label keys).
pub fn hidden_rows(plugins: &[&Manifest]) -> Vec<String> {
    let mut out: Vec<String> = plugins.iter().flat_map(|m| m.hide.iter().cloned()).collect();
    out.sort();
    out.dedup();
    out
}

/// A plugin's folder (`None` for an invalid id).
pub fn plugin_dir(id: &str) -> Option<PathBuf> {
    valid_id(id).then(|| plugins_dir().join(id))
}

pub fn uninstall(id: &str) -> Result<()> {
    if !valid_id(id) {
        bail!("invalid plugin id");
    }
    let dir = plugins_dir().join(id);
    if let Some(m) = paths::read_json::<Manifest>(&dir.join(MANIFEST_FILE)).filter(|m| m.id == id) {
        for i in m.settings.iter().flat_map(|s| &s.items).filter(|i| i.secret) {
            crate::plugin_credentials::store(id, i, "")?;
        }
    }
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    Ok(())
}

/// Theme id under which a theme plugin appears in the config.
pub fn theme_id(plugin_id: &str) -> String {
    format!("plugin:{plugin_id}")
}

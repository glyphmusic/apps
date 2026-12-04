//! Own plugins: a plugin packed as a `.zip` (or handed over file by file by
//! an AI assistant), installed without GitHub. It lands in the plugins
//! folder like a plugin maker's local folder (no `origin.json`), so it shows
//! as "local" and can be removed like any other.

use super::*;
use std::io::Read;

/// A packed plugin bigger than this is refused.
pub const MAX_ZIP: usize = 48 * 1024 * 1024;
/// All files of a packed plugin together, unpacked.
const MAX_UNPACKED: usize = 64 * 1024 * 1024;
/// Files in a packed plugin.
const MAX_ENTRIES: usize = 2000;
/// Picked up from the plugins folder: `<anything>.zip`.
pub const ZIP_EXT: &str = "zip";

/// A plugin read from a `.zip` or from loose files: its manifest and its
/// files by path (relative to the manifest).
#[derive(Debug, Clone)]
pub struct Package {
    pub manifest: Manifest,
    manifest_bytes: Vec<u8>,
    files: BTreeMap<String, Vec<u8>>,
}

/// What a check found: the plugin, and whether installing it replaces one.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub kind: String,
    /// Runs code (`main`).
    pub code: bool,
    pub permissions: Vec<String>,
    pub network: Vec<String>,
    /// An own plugin with this id is installed now and gets replaced.
    pub replaces: Option<String>,
    /// Files in the package nothing uses (left out when installing).
    pub unused: Vec<String>,
}

/// Reads a packed plugin. The manifest may be at the root of the `.zip` or
/// in one folder (a zipped plugin folder).
pub fn read_zip(bytes: &[u8]) -> Result<Package> {
    if bytes.len() > MAX_ZIP {
        bail!("the .zip is larger than {} MB", MAX_ZIP / (1024 * 1024));
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| anyhow!("this is not a .zip file"))?;
    if zip.len() > MAX_ENTRIES {
        bail!("the .zip has more than {MAX_ENTRIES} files");
    }
    let mut files = Vec::new();
    let mut total = 0usize;
    for i in 0..zip.len() {
        let f = zip.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        let Ok(name) = f.name().map(|n| n.replace('\\', "/")) else { continue };
        // Things macOS and Windows add when zipping.
        if name.starts_with("__MACOSX/") || name.ends_with(".DS_Store") || name.ends_with("Thumbs.db") {
            continue;
        }
        let declared = f.size() as usize;
        if declared > MAX_UNPACKED || total + declared > MAX_UNPACKED {
            bail!("the plugin's files are larger than {} MB unpacked", MAX_UNPACKED / (1024 * 1024));
        }
        let mut buf = Vec::with_capacity(declared.min(1024 * 1024));
        // Never more than the zip said (a lying header cannot fill the disk).
        f.take(declared as u64 + 1).read_to_end(&mut buf)?;
        if buf.len() > declared {
            bail!("{name}: broken .zip entry");
        }
        total += buf.len();
        files.push((name, buf));
    }
    from_files(files)
}

/// [`read_zip`] of base64 text (a `data:` address works too).
pub fn read_zip_base64(data: &str) -> Result<Package> {
    use base64::Engine;
    // Base64 is 4/3 the size: refuse oversize text before decoding it.
    if data.len() > MAX_ZIP / 3 * 4 + 8 {
        bail!("the .zip is larger than {} MB", MAX_ZIP / (1024 * 1024));
    }
    let raw = data.trim();
    let raw = raw.split_once("base64,").map(|(_, b)| b).unwrap_or(raw);
    let bytes = base64::engine::general_purpose::STANDARD.decode(raw.trim()).map_err(|_| anyhow!("the .zip is not valid base64"))?;
    read_zip(&bytes)
}

/// A plugin from loose files (`path` -> bytes), as an AI assistant sends it.
/// Like [`read_zip`], the manifest may sit in one folder.
pub fn from_files(files: Vec<(String, Vec<u8>)>) -> Result<Package> {
    let manifests: Vec<&String> = files.iter().map(|(n, _)| n).filter(|n| n.rsplit('/').next() == Some(MANIFEST_FILE)).collect();
    let depth = |n: &str| n.matches('/').count();
    let Some(min) = manifests.iter().map(|n| depth(n)).min() else {
        bail!("no {MANIFEST_FILE} found (it belongs at the top of the .zip or of its one folder)");
    };
    let top: Vec<&&String> = manifests.iter().filter(|n| depth(n) == min).collect();
    if top.len() > 1 {
        bail!("more than one plugin in it ({}); pack one plugin per .zip", top.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
    }
    let prefix = top[0].strip_suffix(MANIFEST_FILE).unwrap_or("").to_string();
    let mut manifest_bytes = None;
    let mut out = BTreeMap::new();
    for (name, bytes) in files {
        let Some(rel) = name.strip_prefix(&prefix) else { continue };
        let rel = rel.trim_start_matches("./").to_string();
        if rel == MANIFEST_FILE {
            manifest_bytes = Some(bytes);
        } else if !rel.is_empty() {
            out.insert(rel, bytes);
        }
    }
    let manifest_bytes = manifest_bytes.expect("found above");
    if manifest_bytes.len() > MAX_MANIFEST {
        bail!("{MANIFEST_FILE} is larger than {} KB", MAX_MANIFEST / 1024);
    }
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes).map_err(|e| anyhow!("{MANIFEST_FILE} is not valid: {e}"))?;
    Ok(Package { manifest, manifest_bytes, files: out })
}

/// [`from_files`] of text files as an AI assistant writes them: binary
/// files (fonts, pictures, code) as `base64:<data>`.
pub fn from_text_files(files: Vec<(String, String)>) -> Result<Package> {
    use base64::Engine;
    let mut out = Vec::new();
    let mut total = 0usize;
    for (path, text) in files {
        let bytes = match text.strip_prefix("base64:") {
            Some(b) => base64::engine::general_purpose::STANDARD.decode(b.trim()).map_err(|_| anyhow!("{path}: not valid base64"))?,
            None => text.into_bytes(),
        };
        total += bytes.len();
        if total > MAX_UNPACKED {
            bail!("the files are larger than {} MB together", MAX_UNPACKED / (1024 * 1024));
        }
        out.push((path.replace('\\', "/"), bytes));
    }
    from_files(out)
}

impl Package {
    /// Everything Glyph checks before it installs: the manifest for this
    /// Glyph, the code, every file of the look, and that the id is free.
    pub fn check(&self) -> Result<Report> {
        let m = &self.manifest;
        m.validate(app_version()).map_err(|e| anyhow!("{MANIFEST_FILE}: {e}"))?;
        if let Some(main) = &m.main {
            let code = self.files.get(main).ok_or_else(|| anyhow!("the code file {main} (\"main\") is missing"))?;
            check_code(main, code).map_err(|e| anyhow!("{main}: {e}"))?;
        }
        if let Some(look) = &m.look {
            let mut total = 0usize;
            for name in look.files() {
                let bytes = self.files.get(name.as_str()).ok_or_else(|| anyhow!("{name} of the look is missing"))?;
                check_look_file(look, name, bytes)?;
                total += bytes.len();
            }
            if total > MAX_LOOK_TOTAL {
                bail!("the look's files are larger than {} MB together", MAX_LOOK_TOTAL / (1024 * 1024));
            }
        }
        let dir = plugins_dir().join(&m.id);
        if let Some(origin) = paths::read_json::<Origin>(&dir.join("origin.json")) {
            bail!("a plugin from GitHub ({}) already uses the id {}; remove it first or give yours another id", origin.repo, m.id);
        }
        let replaces = paths::read_json::<Manifest>(&dir.join(MANIFEST_FILE)).filter(|o| o.id == m.id).map(|o| o.version);
        let used = self.used();
        let unused = self.files.keys().filter(|k| !used.contains(k)).cloned().collect();
        Ok(Report {
            id: m.id.clone(),
            name: m.name.clone(),
            version: m.version.clone(),
            author: m.author.clone(),
            description: m.description.clone(),
            kind: m.kind.clone(),
            code: m.main.is_some(),
            permissions: m.permissions.clone(),
            network: m.network.clone(),
            replaces,
            unused,
        })
    }

    /// The files the plugin uses: its code and its look's files.
    fn used(&self) -> Vec<String> {
        let mut v: Vec<String> = self.manifest.main.iter().cloned().collect();
        if let Some(look) = &self.manifest.look {
            v.extend(look.files().into_iter().cloned());
        }
        v
    }

    /// Checks, then installs (or replaces an own plugin of the same id).
    /// Its settings values and data stay.
    pub fn install(&self) -> Result<(Installed, Report)> {
        let report = self.check()?;
        self.install_checked(report)
    }

    /// Installs an already-checked package (avoids running `check()` twice)
    /// with a rollback-safe swap on Windows.
    pub fn install_checked(&self, report: Report) -> Result<(Installed, Report)> {
        let m = &self.manifest;
        let root = plugins_dir();
        std::fs::create_dir_all(&root)?;
        let dir = root.join(&m.id);
        // Built beside (the folder name is not an id, so nothing reads it), then swapped.
        let fresh = root.join(format!("{}.part", m.id));
        if fresh.exists() {
            std::fs::remove_dir_all(&fresh)?;
        }
        std::fs::create_dir_all(&fresh)?;
        std::fs::write(fresh.join(MANIFEST_FILE), &self.manifest_bytes)?;
        for name in self.used() {
            if !valid_path(&name) {
                bail!("{name}: not a valid file path");
            }
            let to = fresh.join(&name);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(to, &self.files[&name])?;
        }
        let backup = root.join(format!("{}.old", m.id));
        if backup.exists() {
            let _ = std::fs::remove_dir_all(&backup);
        }
        let had_old = dir.exists();
        if had_old {
            // A key whose destination changed is not reused.
            if let Some(old) = paths::read_json::<Manifest>(&dir.join(MANIFEST_FILE)).filter(|o| o.id == m.id) {
                for item in old.settings.iter().flat_map(|s| &s.items).filter(|i| i.secret && i.credential.is_some()) {
                    if m.item(&item.id).is_none_or(|new| !new.secret || new.credential != item.credential) {
                        crate::plugin_credentials::store(&m.id, item, "")?;
                    }
                }
            }
            for keep in ["values.json", "storage.json"] {
                let from = dir.join(keep);
                if from.is_file() {
                    std::fs::copy(&from, fresh.join(keep))?;
                }
            }
            // Move old aside first so a failed rename never leaves the plugin deleted on Windows.
            if std::fs::rename(&dir, &backup).is_err() {
                std::fs::remove_dir_all(&dir)?;
            }
        }
        if let Err(e) = std::fs::rename(&fresh, &dir) {
            if backup.exists() && !dir.exists() {
                let _ = std::fs::rename(&backup, &dir);
            }
            return Err(e.into());
        }
        if backup.exists() {
            let _ = std::fs::remove_dir_all(&backup);
        }
        Ok((Installed { manifest: m.clone(), origin: Origin::local() }, report))
    }

    /// Packs this package's manifest and used files into a `.zip` byte vector
    /// for syncing across the user's devices.
    pub fn to_zip_bytes(&self) -> Result<Vec<u8>> {
        use std::io::Write;
        let mut cur = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut cur);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            z.start_file(MANIFEST_FILE, opts)?;
            z.write_all(&self.manifest_bytes)?;
            for name in self.used() {
                if let Some(bytes) = self.files.get(&name) {
                    z.start_file(&name, opts)?;
                    z.write_all(bytes)?;
                }
            }
            z.finish()?;
        }
        Ok(cur.into_inner())
    }
}

/// Packs an already-installed own plugin directory (manifest + used files,
/// excluding `values.json` / `storage.json`) into a `.zip` for account sync.
pub fn pack_installed_dir(dir: &std::path::Path) -> Result<Vec<u8>> {
    use std::io::Write;
    let manifest_bytes = std::fs::read(dir.join(MANIFEST_FILE))?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    let mut used: Vec<String> = manifest.main.iter().cloned().collect();
    if let Some(look) = &manifest.look {
        used.extend(look.files().into_iter().cloned());
    }
    let mut cur = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut cur);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file(MANIFEST_FILE, opts)?;
        z.write_all(&manifest_bytes)?;
        for name in used {
            if !valid_path(&name) {
                continue;
            }
            let p = dir.join(&name);
            if p.is_file() {
                let bytes = std::fs::read(&p)?;
                z.start_file(&name, opts)?;
                z.write_all(&bytes)?;
            }
        }
        z.finish()?;
    }
    Ok(cur.into_inner())
}

/// Hex-encoded SHA-256 of `bytes` (for synced plugin blobs).
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// `.zip` files lying in the plugins folder (put there to be installed).
pub fn dropped_zips() -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(plugins_dir()) else { return Vec::new() };
    let mut v: Vec<PathBuf> = dir
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ZIP_EXT)))
        .collect();
    v.sort();
    v
}

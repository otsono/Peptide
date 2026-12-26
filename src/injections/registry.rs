//! the registry: a public repository that lists the injections anybody can install. its
//! `index.json` names each one, its files and their checksums; nothing is installed that does
//! not match.
//!
//! a row is the injection's newest version. its `"older"` list holds the versions before it,
//! newest first, each with its own manifest fields, files and `base` (where those files are
//! kept). Peptide offers the newest one it can run, so a Peptide too old for the latest still
//! gets the last version made for it. a Peptide from before the list reads only the row.

use std::path::Path;

use super::manifest::{is_built_in, too_old_for};
use super::manifest::valid_id;
use super::{injections_dir, read, Injection};

/// The registry's index, unless `PEPTIDE_INJECTIONS_INDEX` names another (a fork, or a file
/// while working on one).
/// The page that lists the registry's injections for a person to read.
pub const MARKETPLACE_URL: &str = "https://otsono.github.io/Peptide-Injections/";
pub const INDEX_URL: &str = "https://raw.githubusercontent.com/otsono/Peptide-Injections/main/index.json";

pub fn index_url() -> String {
    super::settings::get("PEPTIDE_INJECTIONS_INDEX").filter(|u| !u.trim().is_empty()).unwrap_or_else(|| INDEX_URL.into())
}

/// One injection as the registry lists it: what its manifest says, and its files by checksum.
pub struct Listed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub category: String,
    pub description: String,
    pub engines: Vec<String>,
    pub online_safe: super::manifest::OnlineSafe,
    /// the oldest Peptide it runs on, if it says
    pub needs_peptide: String,
    /// the newest version and the Peptide it needs, when that is not the one offered here
    pub held_back: Option<(String, String)>,
    /// what it brings, a few words each, as the index says
    pub adds: Vec<String>,
    /// (file name, sha256 as hex)
    files: Vec<(String, String)>,
    /// where its files are: `<base>/<id>/<file>`
    base: String,
}

impl Listed {
    /// the files it is made of, by name
    pub fn file_names(&self) -> Vec<String> {
        self.files.iter().map(|(name, _)| name.clone()).collect()
    }
}

pub fn fetch_index() -> Result<Vec<Listed>, String> {
    let url = index_url();
    let text = String::from_utf8(fetch(&url)?).map_err(|_| "the index is not text".to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("the index does not read: {e}"))?;
    // `base` is a full address, or a path beside the index
    let base = match v.get("base").and_then(|b| b.as_str()).unwrap_or("injections") {
        b if b.contains("://") => b.trim_end_matches('/').to_string(),
        b => format!("{}/{}", url.rsplit_once('/').map(|(dir, _)| dir).unwrap_or(""), b.trim_matches('/')),
    };
    let mut out = Vec::new();
    for newest in v.get("injections").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
        // the version offered: the newest this Peptide runs, or the newest of all when it runs none
        let needs = |r: &serde_json::Value| r.get("needs_peptide").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let older = newest.get("older").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        let chosen = std::iter::once(&newest).chain(&older).find(|r| too_old_for(&needs(r)).is_none()).unwrap_or(&newest);
        let held_back = (!std::ptr::eq(chosen, &newest))
            .then(|| (newest.get("version").and_then(|x| x.as_str()).unwrap_or("").to_string(), needs(&newest)));
        // what the chosen version says, over the newest's word where it says nothing; its files
        // are kept where its own `base` says
        let mut row = newest.clone();
        let from = if held_back.is_some() { chosen.as_object().cloned() } else { None };
        let base = match from.as_ref().and_then(|f| f.get("base")).and_then(|b| b.as_str()) {
            Some(b) => b.trim_end_matches('/').to_string(),
            None => base.clone(),
        };
        if let (Some(into), Some(from)) = (row.as_object_mut(), from) {
            into.extend(from);
        }
        let s = |k: &str| row.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let id = s("id");
        // a row that could not be installed safely is not offered
        if !valid_id(&id) || is_built_in(&id) { continue }
        let files: Vec<(String, String)> = row.get("files").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|f| {
            Some((f.get("path")?.as_str()?.to_string(), f.get("sha256")?.as_str()?.to_lowercase()))
        }).collect()).unwrap_or_default();
        if files.is_empty() || files.iter().any(|(name, sum)| !plain_file_name(name) || sum.len() != 64) { continue }
        out.push(Listed {
            name: if s("name").is_empty() { id.clone() } else { s("name") },
            id,
            version: s("version"),
            author: s("author"),
            category: if s("category").is_empty() { "Other".into() } else { s("category") },
            description: s("description"),
            engines: engines_of(&row),
            online_safe: super::manifest::OnlineSafe::of(&row).unwrap_or(super::manifest::OnlineSafe::No),
            needs_peptide: s("needs_peptide"),
            held_back,
            adds: row.get("adds").and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            files,
            base,
        });
    }
    Ok(out)
}

/// Download one listed injection and install it. Every file must match the checksum the index
/// gives for it, and the folder must read as the injection the index named, before anything
/// already installed under that id is replaced.
pub fn install_listed(id: &str) -> Result<Injection, String> {
    let listed = fetch_index()?.into_iter().find(|l| l.id == id).ok_or_else(|| format!("the registry lists no {id}"))?;
    if let Some(why) = too_old_for(&listed.needs_peptide) {
        return Err(why);
    }
    // downloaded into a folder of its own first, named for the injection so it reads as one
    let scratch = std::env::temp_dir().join(format!("peptide-injection-{}-{}", std::process::id(), listed.id));
    let stage = scratch.join(&listed.id);
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let result = (|| {
        for (name, sum) in &listed.files {
            let bytes = fetch(&format!("{}/{}/{}", listed.base, listed.id, name))?;
            if sha256_hex(&bytes) != *sum {
                return Err(format!("{name} is not the file the registry lists (its checksum differs)"));
            }
            std::fs::write(stage.join(name), bytes).map_err(|e| e.to_string())?;
        }
        let got = read(&stage)?;
        if got.id != listed.id {
            return Err(format!("the download says it is {}, not {}", got.id, listed.id));
        }
        let to = injections_dir().join(&got.id);
        if to.exists() {
            std::fs::remove_dir_all(&to).map_err(|e| e.to_string())?;
        }
        copy_dir(&stage, &to).map_err(|e| e.to_string())?;
        Ok(got)
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// Delete an installed injection (never a built-in one).
pub fn remove(id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err(format!("{id:?} is not an injection id"));
    }
    if is_built_in(id) {
        return Err(format!("{id} is built into Peptide: leave it out of a launch instead"));
    }
    let dir = injections_dir().join(id);
    if !dir.join("injection.jsonc").exists() {
        return Err(format!("no injection {id} in {}", injections_dir().display()));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())
}

/// The engines a row of the index names.
fn engines_of(row: &serde_json::Value) -> Vec<String> {
    let Some(items) = row.get("engines").and_then(|x| x.as_array()) else { return Vec::new() };
    items.iter().filter_map(|x| x.as_str().map(String::from)).collect()
}

/// Fetch a url's bytes with the system's `curl` (https only), giving up after a few seconds: a
/// menu must not hang on a dead network. a `file://` address (an index being worked on) is read as it is.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    if let Some(path) = url.strip_prefix("file://") {
        return std::fs::read(local_path(path)).map_err(|e| format!("could not fetch {url}: {e}"));
    }
    if !url.starts_with("https://") {
        return Err(format!("{url} is not an https address"));
    }
    let out = crate::platform::no_console(std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "15", "--proto", "=https", url]))
        .output().map_err(|e| format!("curl did not run ({e})"))?;
    if !out.status.success() {
        return Err(format!("could not fetch {url}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(out.stdout)
}

/// the file a `file://` address names: its `%20`s read, and no slash before a Windows drive
fn local_path(path: &str) -> std::path::PathBuf {
    let path = match path.as_bytes() { [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &path[1..], _ => path };
    let hex = |h: Option<&[u8]>| h.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
    let (from, mut out, mut i) = (path.as_bytes(), Vec::new(), 0);
    while i < from.len() {
        match (from[i], hex(from.get(i + 1..i + 3))) {
            (b'%', Some(b)) => { out.push(b); i += 3; }
            (b, _) => { out.push(b); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned().into()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// a file of an injection: a plain name, nothing reached by a path
fn plain_file_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains("..") && !name.contains('/') && !name.contains('\\')
}

pub(super) fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        if e.path().is_dir() { copy_dir(&e.path(), &dest)?; } else { std::fs::copy(e.path(), dest)?; }
    }
    Ok(())
}

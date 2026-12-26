//! Cross-platform host integration: locating the Fraymakers and SSF2 installs, and editing a
//! converted character's publish settings.
//!
//! All paths are computed per-OS (Windows / macOS / Linux). A project stores publish-folder
//! paths with forward slashes, so the relative path we emit always uses `/` regardless of host.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// `bytes` in a unique temp file beside the file they are for, ready to be renamed over it: the temp file, and the
/// file itself (a link followed).
fn write_beside(path: &Path, bytes: &[u8]) -> std::io::Result<(PathBuf, PathBuf)> {
    // a link is written through to the file it names (the link stays a link), and the file keeps its permissions
    let linked = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    let real = if linked { std::fs::canonicalize(path)? } else { path.to_path_buf() };
    let path = real.as_path();
    let perms = std::fs::metadata(path).ok().map(|m| m.permissions());
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".peptide.tmp.{}.{}", std::process::id(), seq));
    let write_res = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        if let Some(p) = &perms { f.set_permissions(p.clone())?; }
        let _ = f.sync_all();
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok((tmp, path.to_path_buf()))
}

/// Write `bytes` to `path` via a unique sibling temp file and atomic rename so a crash or
/// disk-full error never leaves a truncated user file behind.
pub fn write_atomic(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    let (tmp, path) = write_beside(path, bytes.as_ref())?;
    std::fs::rename(&tmp, path).inspect_err(|_| { let _ = std::fs::remove_file(&tmp); })
}

/// several files written as `write_atomic` writes one, or none of them: every one is on the disk beside its place before
/// the first is put there, and one that cannot be put there puts back the ones before it. the error names the file.
pub fn write_all_atomic(files: &[(&Path, &[u8])]) -> Result<(), String> {
    let mut ready: Vec<(PathBuf, PathBuf, Option<Vec<u8>>)> = Vec::new();
    let mut failed = None;
    for (path, bytes) in files {
        match write_beside(path, bytes) {
            Ok((tmp, real)) => { let was = std::fs::read(&real).ok(); ready.push((tmp, real, was)); }
            Err(e) => { failed = Some(format!("{}: {e}", path.display())); break; }
        }
    }
    let mut put = 0;
    while failed.is_none() && put < ready.len() {
        let (tmp, real, _) = &ready[put];
        match std::fs::rename(tmp, real) { Ok(()) => put += 1, Err(e) => failed = Some(format!("{}: {e}", real.display())) }
    }
    let Some(e) = failed else { return Ok(()) };
    for (tmp, _, _) in &ready[put..] { let _ = std::fs::remove_file(tmp); }
    for (_, real, was) in &ready[..put] {
        let back = match was { Some(b) => write_atomic(real, b), None => std::fs::remove_file(real) };
        if let Err(b) = back { return Err(format!("{e} (and {} could not be put back: {b})", real.display())); }
    }
    Err(e)
}

/// Default SSF2 install path if found on disk. SSF2 ships as a standalone
/// Adobe AIR app. macOS: the `.app` bundle. Windows: the install directory
/// (SSF2.swf and SSF2.exe sit at its root — the patcher needs the directory,
/// not the exe). a test is told of no install.
pub fn default_ssf2_app() -> Option<PathBuf> {
    if cfg!(test) { return None; }
    #[cfg(target_os = "macos")]
    {
        let direct = PathBuf::from("/Applications/SSF2.app");
        if direct.exists() {
            return Some(direct);
        }
        if let Some(home) = dirs::home_dir() {
            if let Ok(rd) = std::fs::read_dir(home.join("Downloads")) {
                for e in rd.flatten() {
                    if e.file_name().to_string_lossy().starts_with("SSF2") {
                        let app = e.path().join("SSF2.app");
                        if app.exists() {
                            return Some(app);
                        }
                    }
                }
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        // Installer puts it under "Super Smash Flash 2 Beta [version]" in x86 Program Files.
        // Return the directory (not the .exe) — the patcher needs the root of the install.
        let candidates = [
            "C:\\Program Files (x86)\\Super Smash Flash 2 Beta 1.4",
            "C:\\Program Files (x86)\\Super Smash Flash 2 Beta",
            "C:\\Program Files\\Super Smash Flash 2 Beta 1.4",
            "C:\\Program Files\\Super Smash Flash 2 Beta",
            "C:\\Program Files\\SSF2",
            "C:\\SSF2",
        ];
        for dir in &candidates {
            let d = PathBuf::from(dir);
            if d.join("SSF2.exe").is_file() {
                return Some(d);
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // the linux build is a folder with the game's own program (`SSF2`) and SSF2.swf at its root,
        // unpacked wherever the user put it: the usual places, then any SSF2* folder in Downloads
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(data) = dirs::data_dir() {
            candidates.extend(["SSF2", "Super Smash Flash 2"].map(|n| data.join(n)));
        }
        if let Some(home) = dirs::home_dir() {
            candidates.extend(["SSF2", "Games/SSF2", "Games/Super Smash Flash 2", "Applications/SSF2"].map(|n| home.join(n)));
            if let Ok(rd) = std::fs::read_dir(home.join("Downloads")) {
                let mut found: Vec<PathBuf> = rd.flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("SSF2"))
                    .map(|e| e.path()).collect();
                found.sort();
                candidates.extend(found);
            }
        }
        candidates.push(PathBuf::from("/opt/SSF2"));
        if let Some(d) = candidates.into_iter().find(|d| d.join("SSF2").is_file() && d.join("SSF2.swf").is_file()) {
            return Some(d);
        }
    }
    None
}

/// The user-facing SSF2 install path to display/pre-fill in Setup if found.
pub fn detected_ssf2_path() -> Option<PathBuf> {
    default_ssf2_app()
}

// ─── Fraymakers install ────────────────────────────────────────────────────────

/// Steam's own install folders for this OS, most likely first. Windows puts it under the
/// 32-bit Program Files by default (never %APPDATA%, where Steam doesn't place games); Linux has
/// the native, Flatpak and Snap installs.
fn steam_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "windows")]
    {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        for (var, fallback) in [("ProgramFiles(x86)", "Program Files (x86)"), ("ProgramFiles", "Program Files")] {
            let base = std::env::var_os(var).map(PathBuf::from)
                .unwrap_or_else(|| Path::new(&format!("{drive}\\")).join(fallback));
            out.push(base.join("Steam"));
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(h) = dirs::home_dir() {
        out.push(h.join("Library/Application Support/Steam"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(h) = dirs::home_dir() {
        for rel in [".local/share/Steam", ".steam/steam", ".steam/root",
                    ".var/app/com.valvesoftware.Steam/.local/share/Steam", "snap/steam/common/.local/share/Steam"] {
            out.push(h.join(rel));
        }
    }
    out
}

/// every Steam library folder: each Steam install plus the extra libraries its
/// `steamapps/libraryfolders.vdf` lists (a game on another drive lives in one of those).
fn steam_libraries() -> Vec<PathBuf> {
    let mut libs: Vec<PathBuf> = Vec::new();
    for root in steam_roots() {
        if !libs.contains(&root) { libs.push(root.clone()); }
        let Ok(vdf) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) else { continue };
        for lib in library_paths(&vdf) {
            if !libs.contains(&lib) { libs.push(lib); }
        }
    }
    libs
}

/// the `"path"` entries of a `libraryfolders.vdf` (Steam escapes backslashes in it)
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines().filter_map(|line| {
        let mut q = line.split('"').skip(1).step_by(2);
        match (q.next(), q.next()) {
            (Some("path"), Some(v)) => Some(PathBuf::from(v.replace("\\\\", "\\"))),
            _ => None,
        }
    }).collect()
}

/// the Fraymakers folder: the first Steam library that has it, else where the default
/// library would hold it (what Setup offers before anything is installed).
fn fraymakers_root_raw() -> Option<PathBuf> {
    if cfg!(test) { return None; }
    let candidates: Vec<PathBuf> = steam_libraries().into_iter()
        .map(|l| l.join("steamapps").join("common").join("Fraymakers")).collect();
    candidates.iter().find(|d| d.is_dir()).cloned().or_else(|| candidates.into_iter().next())
}

/// the game folder a Setup entry means. it forgives the usual slips: surrounding quotes and
/// spaces (Explorer's "Copy as path" adds quotes), a file inside the folder (the executable or
/// `hlboot.dat`), or a folder above it (the Steam folder, `steamapps` or `common`). an entry that
/// fits none of those is kept as typed, so the error names what was entered.
pub fn game_folder(entered: &str, game: &str) -> PathBuf {
    let typed = PathBuf::from(entered.trim().trim_matches(|c| c == '"' || c == '\''));
    let dir = if typed.is_file() { typed.parent().map(Path::to_path_buf).unwrap_or(typed.clone()) } else { typed.clone() };
    let holds_boot = |d: &Path| ["hlboot-sdl.dat", "hlboot.dat"].iter().any(|n| d.join(n).is_file());
    if holds_boot(&dir) { return dir; }
    for below in [PathBuf::from(game), Path::new("common").join(game), Path::new("steamapps").join("common").join(game)] {
        let d = dir.join(below);
        if holds_boot(&d) { return d; }
    }
    if dir.is_dir() { dir } else { typed }
}

/// the SSF2 install a Setup entry means: the app bundle on macOS, the folder holding the game
/// elsewhere. it forgives quotes and spaces, and a file picked inside the install (the
/// executable, which is what a Browse dialog on Windows hands back, or the game's own file):
/// that is the bundle it sits in, else the folder it sits in. anything else is kept as typed.
pub fn ssf2_install(entered: &str) -> PathBuf {
    let typed = PathBuf::from(entered.trim().trim_matches(|c| c == '"' || c == '\''));
    if !typed.is_file() { return typed; }
    let bundle = typed.ancestors().find(|a| a.extension().is_some_and(|x| x == "app"));
    bundle.or_else(|| typed.parent()).map(Path::to_path_buf).unwrap_or(typed)
}

/// the closest folder to `hint` that exists: the path itself when it's a folder, its parent
/// when it's a file, else the nearest existing ancestor. where a Browse dialog opens.
pub fn nearest_existing_dir(hint: &Path) -> Option<PathBuf> {
    hint.ancestors().find(|a| !a.as_os_str().is_empty() && a.is_dir()).map(Path::to_path_buf)
}

/// The Fraymakers Steam install dir, if it exists on this machine.
pub fn fraymakers_root() -> Option<PathBuf> {
    fraymakers_root_raw().filter(|d| d.is_dir())
}

/// The per-OS default Fraymakers install path, whether or not it exists yet.
/// Used by `Config::fraymakers_root` as the last-resort default (the harness
/// used to read this from `ui.rs::default_install_dir`).
/// the Fraymakers install to use: `FRAY_DIR`, then the saved config, then this OS's usual place
/// (empty when none of them is there)
#[cfg(not(target_os = "macos"))]
pub fn fraymakers_root_or_default() -> PathBuf {
    crate::config::Config::load().fraymakers_root().or_else(default_fraymakers_root).unwrap_or_default()
}

pub fn default_fraymakers_root() -> Option<PathBuf> {
    fraymakers_root_raw()
}

/// Per-user Peptide home folder (`~/.peptide`, falling back to temp dir if home is unknown).
pub fn peptide_home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(std::env::temp_dir).join(".peptide")
}

/// `custom/<CharacterName>` under the Fraymakers install (not necessarily
/// existing yet).
pub fn fraymakers_custom_dir(char_name: &str) -> Option<PathBuf> {
    crate::config::Config::load().fraymakers_root().map(|r| r.join("custom").join(char_name))
}

// ─── Installed packages ──────────────────────────────────────────────────────────

/// the content a package declares, as `(id, type)` pairs, read from the manifest in its header.
/// only the header is read, so this is cheap on a package of any size.
pub fn fra_content(path: &Path) -> Vec<(String, String)> {
    use std::io::Read;
    // only the script list is kept: the entities (most of a header, megabytes on a big package)
    // are skipped over unparsed
    #[derive(serde::Deserialize)]
    struct Head { #[serde(default)] scripts: Vec<Script> }
    #[derive(serde::Deserialize)]
    struct Script { #[serde(default)] id: String, #[serde(default)] value: serde_json::Value }
    const MAX_HEADER_BYTES: u64 = 64 * 1024 * 1024;
    let read = || -> Option<Vec<(String, String)>> {
        let mut f = std::fs::File::open(path).ok()?;
        let file_len = f.metadata().ok()?.len();
        let mut len = [0u8; 4];
        f.read_exact(&mut len).ok()?;
        let header_len = u32::from_be_bytes(len) as u64;
        if header_len == 0 || header_len > MAX_HEADER_BYTES || header_len > file_len.saturating_sub(4) {
            return None;
        }
        let mut head = vec![0u8; header_len as usize];
        f.read_exact(&mut head).ok()?;
        let h: Head = serde_json::from_slice(&head).ok().or_else(|| {
            use base64::Engine;
            let raw = base64::engine::general_purpose::STANDARD.decode(&head).ok()?;
            serde_json::from_slice(&raw).ok()
        })?;
        let manifest = h.scripts.into_iter().find(|s| s.id == "manifest")?;
        let m: serde_json::Value = serde_json::from_str(manifest.value.as_str()?).ok()?;
        Some(m["content"].as_array()?.iter().filter_map(|c| Some((
            c["id"].as_str()?.to_string(), c["type"].as_str().unwrap_or("").to_string(),
        ))).collect())
    };
    read().unwrap_or_default()
}

/// the fighters, stages and assists a package declares, `(id, kind)`, from a cache keyed by the
/// file's size and modification time, so a launch reads a package's header once rather than on
/// every boot
fn contents_cached(path: &Path, cache: &mut serde_json::Map<String, serde_json::Value>, dirty: &mut bool) -> Vec<(String, String)> {
    let stamp = std::fs::metadata(path).ok().map(|m| {
        let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos()).unwrap_or(0);
        format!("{}:{t}", m.len())
    }).unwrap_or_default();
    let key = path.display().to_string();
    if let Some(e) = cache.get(&key) {
        if e["stamp"] == stamp.as_str() {
            if let Some(list) = e["content"].as_array() {
                return list.iter().filter_map(|v| Some((v[0].as_str()?.to_string(), v[1].as_str()?.to_string()))).collect();
            }
        }
    }
    let content: Vec<(String, String)> = fra_content(path).into_iter()
        .filter(|(_, kind)| LAUNCHABLE.contains(&kind.as_str())).collect();
    cache.insert(key, serde_json::json!({ "stamp": stamp, "content": content }));
    *dirty = true;
    content
}

/// the content kinds a launch names: what `custom_packages` indexes
const LAUNCHABLE: [&str; 3] = ["character", "stage", "assist"];

/// every package under a `custom` folder, at any depth, with the fighters, stages and assists it
/// holds: `(content id, kind, package path)`. a package can sit in any folder in there, whatever
/// the folder or the file is called, so this is where a launch learns which file holds what.
pub fn custom_packages(custom: &Path) -> Vec<(String, String, PathBuf)> {
    fn walk(d: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() { if depth < 4 { walk(&p, depth + 1, out); } }
            else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("fra")) { out.push(p); }
        }
    }
    let mut files = Vec::new();
    walk(custom, 0, &mut files);
    // (a test's is in the folder it reads, not the user's own)
    let cache_file = if cfg!(test) { Some(custom.join("packages.json")) } else { dirs::cache_dir().map(|d| d.join("peptide").join("packages.json")) };
    let mut cache: serde_json::Map<String, serde_json::Value> = cache_file.as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut dirty = false;
    let out: Vec<(String, String, PathBuf)> = files.iter().flat_map(|p| contents_cached(p, &mut cache, &mut dirty)
        .into_iter().map(move |(id, kind)| (id, kind, p.clone()))).collect();
    // forget packages that are gone, so the cache never outgrows the folder
    let live: std::collections::HashSet<String> = files.iter().map(|p| p.display().to_string()).collect();
    let before = cache.len();
    cache.retain(|k, _| live.contains(k));
    if dirty || cache.len() != before {
        if let Some(f) = &cache_file {
            if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
            let _ = std::fs::write(f, serde_json::Value::Object(cache).to_string());
        }
    }
    out
}

/// Metadata for a music entry declared in `library/manifest.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicTrackInfo {
    pub id: String,
    pub audio_id: String,
    pub title: String,
    pub artist: String,
    pub loop_point: i64,
}

/// Primary content type declared by a `.fraytools` project's `library/manifest.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectContent {
    Character(String),
    Stage(String),
    Assist(String),
    Music { resource_id: String, tracks: Vec<MusicTrackInfo> },
}

impl ProjectContent {
    pub fn kind_str(&self) -> &'static str {
        match self {
            ProjectContent::Character(_) => "character",
            ProjectContent::Stage(_) => "stage",
            ProjectContent::Assist(_) => "assist",
            ProjectContent::Music { .. } => "music",
        }
    }

    pub fn primary_id(&self) -> &str {
        match self {
            ProjectContent::Character(id)
            | ProjectContent::Stage(id)
            | ProjectContent::Assist(id) => id,
            ProjectContent::Music { resource_id, tracks } => {
                tracks.first().map(|t| t.id.as_str()).unwrap_or(resource_id)
            }
        }
    }
}

fn read_project_manifest(project_file: &Path) -> Option<serde_json::Value> {
    if !crate::places::sealed_card(project_file.parent()?) { return None; }
    let manifest = project_file.parent()?.join("library").join("manifest.json");
    serde_json::from_str(&std::fs::read_to_string(manifest).ok()?).ok()
}

/// First declared `content[].id` in `library/manifest.json` matching `kind`.
pub fn project_content_id(project_file: &Path, kind: &str) -> Option<String> {
    let m = read_project_manifest(project_file)?;
    m["content"].as_array()?.iter()
        .find(|c| c["type"] == kind)
        .and_then(|c| c["id"].as_str())
        .map(str::to_string)
}

/// Classify a `.fraytools` project by its `library/manifest.json` content declarations.
/// Priority: `character` > `stage` > `assist` > `music` (stages often bundle music tracks).
pub fn project_content(project_file: &Path) -> Option<ProjectContent> {
    let m = read_project_manifest(project_file)?;
    let content = m["content"].as_array()?;
    let first_of = |kind: &str| -> Option<String> {
        content.iter()
            .find(|c| c["type"] == kind)
            .and_then(|c| c["id"].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if let Some(id) = first_of("character") {
        return Some(ProjectContent::Character(id));
    }
    if let Some(id) = first_of("stage") {
        return Some(ProjectContent::Stage(id));
    }
    if let Some(id) = first_of("assist") {
        return Some(ProjectContent::Assist(id));
    }
    let tracks: Vec<MusicTrackInfo> = content.iter()
        .filter(|c| c["type"] == "music")
        .filter_map(|c| {
            let id = c["id"].as_str().filter(|s| !s.is_empty())?.to_string();
            let audio_id = c["audioId"].as_str().filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
            let title = c["title"].as_str()
                .or_else(|| c["name"].as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&id)
                .to_string();
            let artist = c["artist"].as_str().unwrap_or("").to_string();
            let loop_point = c["loopPoint"].as_i64().unwrap_or(0);
            Some(MusicTrackInfo { id, audio_id, title, artist, loop_point })
        })
        .collect();
    if !tracks.is_empty() {
        let resource_id = m["resourceId"].as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| tracks[0].id.clone());
        return Some(ProjectContent::Music { resource_id, tracks });
    }
    None
}

/// the fighter a project builds: the character its library's manifest declares. a
/// project's file name says nothing about it (one started from the character template keeps the
/// template's id until someone changes it), so a launch asks the manifest.
pub fn project_fighter_id(project_file: &Path) -> Option<String> {
    project_content_id(project_file, "character")
}

/// the project under `out` that builds the fighter `id`: `<out>/<id>/<id>.fraytools` or
/// `<out>/<id>.fraytools` by name, else whichever project's manifest declares that fighter.
pub fn find_project_for(out: &Path, id: &str) -> Option<PathBuf> {
    if let Some(p) = find_project_file(&out.join(id)) { return Some(p); }
    let top = out.join(format!("{id}.fraytools"));
    if top.is_file() { return Some(top); }
    std::fs::read_dir(out).ok()?.flatten().map(|e| e.path()).filter_map(|p| {
        if p.is_dir() { find_project_file(&p) }
        else { p.extension().is_some_and(|x| x == "fraytools").then_some(p) }
    }).find(|p| project_fighter_id(p).as_deref() == Some(id))
}

/// the package that holds the `kind` (`character`, `stage`, `assist`) called `id`:
/// `<id>/<id>.fra` when it is there, else whichever package under `custom` declares it.
pub fn find_custom_package(custom: &Path, id: &str, kind: &str) -> Option<PathBuf> {
    let direct = custom.join(id).join(format!("{id}.fra"));
    if direct.is_file() { return Some(direct); }
    custom_packages(custom).into_iter().find(|(c, k, _)| c == id && k == kind).map(|(_, _, p)| p)
}

// ─── Relative path (forward-slash, for a project's publishFolders) ─────────────────

/// POSIX-style (`/`-separated) relative path from `base` to `target`, both
/// absolute. a project's publishFolder paths are relative to the project dir, so
/// this is what we must emit.
pub fn relative_path(base: &Path, target: &Path) -> String {
    // (windows paths name the same folder whatever their case: `C:\Users` is `c:\users`)
    relative_path_folding(base, target, cfg!(windows))
}

fn relative_path_folding(base: &Path, target: &Path, fold_case: bool) -> String {
    let b: Vec<String> = base.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let t: Vec<String> = target.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let same = |x: &str, y: &str| if fold_case { x.to_lowercase() == y.to_lowercase() } else { x == y };
    let mut i = 0;
    while i < b.len() && i < t.len() && same(&b[i], &t[i]) {
        i += 1;
    }
    if i == 0 {
        return target.to_string_lossy().replace('\\', "/");
    }
    let mut comps: Vec<String> = std::iter::repeat_n("..".to_string(), b.len() - i).collect();
    comps.extend(t[i..].iter().cloned());
    if comps.is_empty() { ".".into() } else { comps.join("/") }
}

// ─── Publish-settings edit ────────────────────────────────────────────────────────

/// Create the Fraymakers `custom/<Char>` folder (if missing) and add it to the
/// character's `.fraytools` `publishFolders` as a relative path, unless an
/// entry already resolves to that folder. Idempotent and best-effort.
///
/// Returns the relative path that is present in publishFolders on success, or
/// an error string.
pub fn ensure_fraymakers_publish_folder(char_name: &str, char_output_path: &Path) -> Result<String, String> {
    let custom_dir = fraymakers_custom_dir(char_name)
        .ok_or_else(|| "Fraymakers install not found".to_string())?;

    std::fs::create_dir_all(&custom_dir)
        .map_err(|e| format!("create {}: {e}", custom_dir.display()))?;

    // Find the .fraytools project file in the character output dir.
    let proj = find_project_file(char_output_path)
        .ok_or_else(|| format!("no .fraytools in {}", char_output_path.display()))?;

    let text = std::fs::read_to_string(&proj).map_err(|e| format!("read {}: {e}", proj.display()))?;
    let mut obj: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("parse {}: {e}", proj.display()))?;

    let rel = relative_path(char_output_path, &custom_dir);

    let folders = obj
        .get_mut("publishFolders")
        .and_then(|v| v.as_array_mut())
        .ok_or_else(|| "publishFolders missing or not an array".to_string())?;

    // Already present? (same relative string, or resolves to the same dir)
    let custom_canon = custom_dir.to_string_lossy().replace('\\', "/");
    let already = folders.iter().any(|e| {
        e.get("path").and_then(|p| p.as_str()).is_some_and(|p| {
            if p == rel {
                return true;
            }
            let resolved = char_output_path.join(p);
            // best-effort normalization
            resolved.to_string_lossy().replace('\\', "/").contains("custom")
                && custom_canon.ends_with(&format!("custom/{char_name}"))
                && resolved.file_name().map(|n| n == char_name).unwrap_or(false)
        })
    });
    if already {
        return Ok(rel);
    }

    folders.push(serde_json::json!({ "id": "fraymakers", "path": rel }));

    let out = serde_json::to_string_pretty(&obj).map_err(|e| format!("serialize: {e}"))?;
    write_atomic(&proj, out).map_err(|e| format!("write {}: {e}", proj.display()))?;
    Ok(rel)
}

/// Find the `.fraytools` project file inside a converted character directory.
pub fn find_project_file(char_output_path: &Path) -> Option<PathBuf> {
    crate::native_project::project_file(char_output_path)
}

// ─── Windows console re-attach ───────────────────────────────────────────────

/// Re-attach the process to its launching terminal's console and rebind the
/// standard streams to it.
///
/// Release builds link as a GUI-subsystem app (`windows_subsystem = "windows"`)
/// so launching the .exe never flashes a console window. The cost is that a CLI
/// subcommand starts with no console and no valid std handles. Calling this from
/// a CLI entry point hooks stdout/stderr/stdin back up to the cmd/PowerShell
/// window that invoked us. It is a no-op when there is no parent console (e.g.
/// double-clicked, or already attached as in a debug/console build).
#[cfg(windows)]
pub fn attach_parent_console() {
    use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE,
    };

    // NUL-terminated UTF-16 for a CreateFileW path.
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe {
        // a handle the launcher handed us is a redirect (`2> log.txt`, a pipe); read before
        // attaching, since a GUI-subsystem process starts with none of its own
        let given = |which| {
            let h = GetStdHandle(which);
            !h.is_null() && h != INVALID_HANDLE_VALUE
        };
        let (in_given, out_given, err_given) =
            (given(STD_INPUT_HANDLE), given(STD_OUTPUT_HANDLE), given(STD_ERROR_HANDLE));

        // Borrow the parent's console. Fails (returns 0) when launched without
        // one, e.g. from Explorer — leave the (absent) handles as they are.
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }

        // Rust's std fetches the OS std handles via GetStdHandle on each access,
        // so pointing them at the console's CONOUT$/CONIN$ is enough for
        // println!/eprintln!/stdin to work.
        let conout = wide("CONOUT$");
        let out = CreateFileW(
            conout.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        // a stream the caller already redirected (a file, a pipe) is left as it is
        if out != INVALID_HANDLE_VALUE {
            if !out_given { SetStdHandle(STD_OUTPUT_HANDLE, out); }
            if !err_given { SetStdHandle(STD_ERROR_HANDLE, out); }
        }

        let conin = wide("CONIN$");
        let inp = CreateFileW(
            conin.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if inp != INVALID_HANDLE_VALUE && !in_given {
            SetStdHandle(STD_INPUT_HANDLE, inp);
        }
    }
}



// ─── Launching a game behind what the user is doing ─────────────────────────────────

/// A game the command line started (a session, a test run) opens its window without taking the
/// user's foreground: when the game's process comes to the front on its own, the app that was in
/// front before it is put back there. The game keeps running and drawing behind it (hiding it
/// would let the OS throttle it). Only the launch that asked for it is watched, and only while the
/// game starts up, so a window the user brings forward later is theirs. A launch from Peptide's own
/// window stays in front and does not call this.
///
/// Uses LaunchServices (`lsappinfo`) and AppKit, and nothing that needs an automation permission: a
/// pending permission prompt freezes a booting engine.
#[cfg(target_os = "macos")]
pub fn keep_behind(pid: u32) {
    use std::process::Command;
    use std::time::{Duration, Instant};
    fn front() -> Option<u32> {
        let asn = Command::new("lsappinfo").arg("front").output().ok()?;
        let asn = String::from_utf8_lossy(&asn.stdout).trim().to_string();
        if asn.is_empty() { return None }
        let info = Command::new("lsappinfo").args(["info", "-only", "pid", &asn]).output().ok()?;
        let text = String::from_utf8_lossy(&info.stdout).to_string();
        text.split("\"pid\"=").nth(1)?.split_whitespace().next()?.trim().parse().ok()
    }
    let Some(was_pid) = front() else { return };
    if was_pid == pid { return }
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut put_back: Option<Instant> = None;
        // the start-up: a game can come forward more than once as its windows open (its loader,
        // then its match), so it is watched a little past the first time it is put back
        while start.elapsed() < Duration::from_secs(90) {
            if put_back.is_some_and(|t| t.elapsed() > Duration::from_secs(8)) { break }
            if let Some(now) = front() {
                if now == pid {
                    // the running app itself, by its process: `open` on its bundle starts a second copy
                    // of an app that was started without LaunchServices (a game a session started), and
                    // that copy takes the first one's place
                    #[allow(deprecated)]
                    if let Some(app) = objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(was_pid as i32) {
                        app.activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::empty());
                    }
                    put_back.get_or_insert(Instant::now());
                }
            }
            // no event says a window came forward: a short poll is the only way to see it
            std::thread::sleep(Duration::from_millis(150));
        }
    });
}

/// A program Peptide starts gets no console window of its own. Peptide's app has no console, and on Windows a
/// program that reads or writes text (the game, `curl`) started from it would open one, in front of everything.
pub fn no_console(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// The same on Windows: the window that was in front when the game was launched is brought back
/// each time a window of the game's process takes its place.
#[cfg(windows)]
pub fn keep_behind(pid: u32) {
    if let Some(watch) = keep_behind_watch(pid, std::time::Duration::from_secs(90)) {
        std::thread::spawn(watch);
    }
}

/// The watch [`keep_behind`] runs, for a caller that has nothing else to stay alive for (a
/// command that only launches the game) to run itself. None when there is nothing to put back.
#[cfg(windows)]
pub fn keep_behind_watch(pid: u32, at_most: std::time::Duration) -> Option<impl FnOnce() + Send + 'static> {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
    };
    /// the window in front, with the process and the thread it belongs to
    fn front() -> Option<(isize, u32, u32)> {
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() { return None }
            let mut pid = 0u32;
            let thread = GetWindowThreadProcessId(window, &mut pid);
            Some((window as isize, pid, thread))
        }
    }
    let (was, was_pid, _) = front()?;
    // one of this program's own windows in front is a launch from Peptide's window: left alone
    if was_pid == pid || was_pid == std::process::id() { return None }
    Some(move || {
        let start = Instant::now();
        let mut put_back: Option<Instant> = None;
        while start.elapsed() < at_most && crate::session::pid_alive(pid) {
            if put_back.is_some_and(|t| t.elapsed() > Duration::from_secs(8)) { break }
            if let Some((_, now, game_thread)) = front() {
                if now == pid {
                    unsafe {
                        if IsWindow(was as _) == 0 { break }
                        // only the thread that has the foreground may hand it on, so this one
                        // shares the game's input state for the length of the call
                        let me = GetCurrentThreadId();
                        AttachThreadInput(me, game_thread, 1);
                        SetForegroundWindow(was as _);
                        AttachThreadInput(me, game_thread, 0);
                    }
                    put_back.get_or_insert(Instant::now());
                }
            }
            // no event says a window came forward: a short poll is the only way to see it
            std::thread::sleep(Duration::from_millis(150));
        }
    })
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn keep_behind(_pid: u32) {}

// ─── Holding a game still ──────────────────────────────────────────────────────────

/// a process held where it is (stopped, as a debugger stops it) or let go on again.
#[cfg(unix)]
pub fn hold_process(pid: u32, on: bool) {
    // SAFETY: a signal to a process this app started.
    unsafe { libc::kill(pid as libc::pid_t, if on { libc::SIGSTOP } else { libc::SIGCONT }); }
}
#[cfg(windows)]
pub fn hold_process(pid: u32, on: bool) {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};
    // (every thread of the process at once, the way a debugger holds it)
    #[link(name = "ntdll", kind = "raw-dylib")]
    extern "system" {
        fn NtSuspendProcess(process: HANDLE) -> i32;
        fn NtResumeProcess(process: HANDLE) -> i32;
    }
    // SAFETY: a handle opened here and closed here; the calls only take the handle.
    unsafe {
        let process = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        if process.is_null() { return; }
        if on { NtSuspendProcess(process); } else { NtResumeProcess(process); }
        CloseHandle(process);
    }
}
#[cfg(not(any(unix, windows)))]
pub fn hold_process(_pid: u32, _on: bool) {}

// ─── Telling a process from another that later got its number ─────────────────────

/// when the process `pid` started, as a number only compared with itself: a pid written down
/// earlier is the same process now only if this still matches. `None` when there is no such
/// process (or it can't be asked).
#[cfg(target_os = "macos")]
pub fn process_start_time(pid: u32) -> Option<u64> {
    if pid == 0 { return None; }
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the kernel fills at most `size` bytes of a zeroed struct of that size.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let got = libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size);
        (got == size).then(|| info.pbi_start_tvsec.wrapping_mul(1_000_000).wrapping_add(info.pbi_start_tvusec))
    }
}
#[cfg(all(unix, not(target_os = "macos")))]
pub fn process_start_time(pid: u32) -> Option<u64> {
    if pid == 0 { return None; }
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // field 22 is the start time; the name (field 2) is in parentheses and may hold spaces, so
    // the count starts after it, at field 3
    stat.rsplit_once(')')?.1.split_whitespace().nth(22 - 3)?.parse().ok()
}
#[cfg(windows)]
pub fn process_start_time(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    if pid == 0 { return None; }
    // SAFETY: a handle opened here and closed here; the times are written into locals.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() { return None; }
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        let asked = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        CloseHandle(process);
        (asked != 0).then_some(((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64)
    }
}
#[cfg(not(any(unix, windows)))]
pub fn process_start_time(_pid: u32) -> Option<u64> { None }

// ─── A game that ends with the process that started it ─────────────────────────────

/// start `cmd` so the game it runs ends when this process does, crash included: windows puts it in
/// a job that ends with this process, linux has it signalled when its parent goes, and macos, which
/// has no such tie, has a small guard process watch the two and end the game when this one goes.
pub fn spawn_tied(cmd: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: plain calls that ask the kernel for ids.
        let (main, parent) = unsafe { (libc::gettid() == libc::getpid(), libc::getpid()) };
        // the signal comes when the THREAD that started the child ends, not the process: a game
        // started from a worker thread would end with that thread, so only the main thread ties
        if main {
            // SAFETY: between fork and exec only async-signal-safe calls are made, and nothing allocates.
            unsafe {
                cmd.pre_exec(move || {
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM as libc::c_ulong) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    // (the parent went before the tie was made: the signal will never come)
                    if libc::getppid() != parent { return Err(std::io::Error::from_raw_os_error(libc::ESRCH)); }
                    Ok(())
                });
            }
        }
    }
    let child = cmd.spawn()?;
    #[cfg(windows)]
    end_with_this_process(&child);
    #[cfg(target_os = "macos")]
    guard_child(child.id());
    Ok(child)
}

/// the argument a guard process is started with (`peptide <GUARD_ARG> <starter pid> <game pid>`)
#[cfg(target_os = "macos")]
pub const GUARD_ARG: &str = "__guard";

/// a guard for the game just started: this program again, watching this process and the game
#[cfg(target_os = "macos")]
fn guard_child(game: u32) {
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = std::process::Command::new(exe).arg(GUARD_ARG).arg(std::process::id().to_string()).arg(game.to_string())
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()
        // (waited on, so a guard that has finished leaves nothing behind)
        .map(|mut g| std::thread::spawn(move || { let _ = g.wait(); }));
}

/// the guard itself: it waits in the kernel until the starter or the game exits. the game going first
/// ends the guard; the starter going first ends the game, asked to stop and, if it is still there
/// two seconds on, made to
#[cfg(target_os = "macos")]
pub fn guard(starter: u32, game: u32) {
    // SAFETY: kqueue and kevent over plain structs this function owns; the pids are only watched and signalled.
    unsafe {
        let kq = libc::kqueue();
        if kq < 0 { return; }
        let watch = |pid: u32| libc::kevent { ident: pid as usize, filter: libc::EVFILT_PROC, flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_EXIT, data: 0, udata: std::ptr::null_mut() };
        let changes = [watch(starter), watch(game)];
        // (a pid already gone cannot be watched: that one has ended, which is the answer)
        let mut out: [libc::kevent; 2] = std::mem::zeroed();
        let n = libc::kevent(kq, changes.as_ptr(), 2, out.as_mut_ptr(), 2, std::ptr::null());
        let ended = |pid: u32| (0..n.max(0) as usize).any(|i| out[i].ident == pid as usize && (out[i].flags & libc::EV_ERROR == 0 || out[i].data == libc::ESRCH as isize));
        if n < 0 || ended(game) || !ended(starter) { libc::close(kq); return; }
        libc::kill(game as libc::pid_t, libc::SIGTERM);
        let grace = libc::timespec { tv_sec: 2, tv_nsec: 0 };
        let again = [watch(game)];
        let gone = libc::kevent(kq, again.as_ptr(), 1, out.as_mut_ptr(), 1, &grace);
        if gone == 0 { libc::kill(game as libc::pid_t, libc::SIGKILL); }
        libc::close(kq);
    }
}

/// the child put in a job that is ended when the last handle to it closes: this process holds
/// the only one and never closes it, so the job (and the game) ends when this process does.
#[cfg(windows)]
fn end_with_this_process(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // SAFETY: the job's handle is made once and kept for the life of the process; the limits are a
    // zeroed struct of the size passed.
    let job = *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() { return 0; }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        if SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(), size) == 0 {
            CloseHandle(job);
            return 0;
        }
        job as usize
    });
    if job == 0 { return; }
    // SAFETY: both handles are live: the job's is never closed, the child's is held by `child`.
    unsafe { AssignProcessToJobObject(job as HANDLE, child.as_raw_handle() as HANDLE); }
}

// ─── Ending a game by where it runs from ───────────────────────────────────────────

/// every running process and the program it runs, as a full path
#[cfg(target_os = "macos")]
fn process_programs() -> Vec<(u32, PathBuf)> {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: a null buffer asks only for the count.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 { return Vec::new(); }
    // (room for processes started between the two calls)
    let mut pids: Vec<libc::pid_t> = vec![0; count as usize + 64];
    let bytes = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: the kernel fills at most `bytes` bytes, the buffer's size.
    let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(got.max(0) as usize);
    pids.into_iter().filter(|&p| p > 0).filter_map(|p| {
        let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the kernel writes at most `buf.len()` bytes.
        let len = unsafe { libc::proc_pidpath(p, buf.as_mut_ptr().cast(), buf.len() as u32) };
        (len > 0).then(|| (p as u32, PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..len as usize]))))
    }).collect()
}
#[cfg(all(unix, not(target_os = "macos")))]
fn process_programs() -> Vec<(u32, PathBuf)> {
    let Ok(rd) = std::fs::read_dir("/proc") else { return Vec::new() };
    rd.flatten().filter_map(|e| {
        let pid: u32 = e.file_name().to_str()?.parse().ok()?;
        Some((pid, std::fs::read_link(e.path().join("exe")).ok()?))
    }).collect()
}

/// End every process whose program path has `fragment` in it (the staged copy of a game is known
/// by the folder it runs from, whoever started it). only the program's own path counts, never its
/// arguments, so an editor or a shell that merely names the folder is left alone.
#[cfg(unix)]
pub fn end_processes_matching(fragment: &str) {
    let me = std::process::id();
    for (pid, program) in process_programs() {
        if pid == me || !program.to_string_lossy().contains(fragment) { continue; }
        // SAFETY: a signal to a process running the program named.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM); }
    }
}

#[cfg(windows)]
pub fn end_processes_matching(fragment: &str) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_TERMINATE,
    };
    let fragment = fragment.to_lowercase();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE { return }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let pid = entry.th32ProcessID;
            more = Process32NextW(snapshot, &mut entry);
            if pid == 0 || pid == std::process::id() { continue }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, 0, pid);
            if process.is_null() { continue }
            let mut path = [0u16; 1024];
            let mut len = path.len() as u32;
            if QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0
                && String::from_utf16_lossy(&path[..len as usize]).to_lowercase().contains(&fragment)
            {
                TerminateProcess(process, 1);
            }
            CloseHandle(process);
        }
        CloseHandle(snapshot);
    }
}

#[cfg(not(any(unix, windows)))]
pub fn end_processes_matching(_fragment: &str) {}

#[cfg(test)]
mod tests {
    #[test]
    fn steam_library_paths_unescape() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/home/me/Games/SteamLibrary\"\n\t}\n}\n";
        assert_eq!(library_paths(vdf), vec![
            PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("/home/me/Games/SteamLibrary")]);
    }

    #[test]
    fn game_folder_forgives_quotes_files_and_parents() {
        let root = std::env::temp_dir().join(format!("peptide-gf-{}", std::process::id()));
        let game = root.join("steamapps").join("common").join("Fraymakers");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("hlboot-sdl.dat"), b"").unwrap();
        std::fs::write(game.join("Fraymakers.exe"), b"").unwrap();
        let q = |p: &Path| format!("  \"{}\" ", p.display());
        assert_eq!(game_folder(&q(&game), "Fraymakers"), game);
        assert_eq!(game_folder(&game.join("Fraymakers.exe").display().to_string(), "Fraymakers"), game);
        assert_eq!(game_folder(&root.display().to_string(), "Fraymakers"), game);
        assert_eq!(game_folder(&root.join("steamapps").join("common").display().to_string(), "Fraymakers"), game);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ssf2_install_is_the_folder_or_bundle_a_picked_file_sits_in() {
        let root = std::env::temp_dir().join(format!("peptide-s2-{}", std::process::id()));
        let (flat, bundle) = (root.join("SSF2 portable"), root.join("SSF2.app"));
        let inner = bundle.join("Contents").join("Resources");
        std::fs::create_dir_all(&flat).unwrap();
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(flat.join("SSF2.exe"), b"").unwrap();
        std::fs::write(inner.join("SSF2.swf"), b"").unwrap();
        assert_eq!(ssf2_install(&format!(" \"{}\" ", flat.join("SSF2.exe").display())), flat);
        assert_eq!(ssf2_install(&flat.display().to_string()), flat);
        assert_eq!(ssf2_install(&inner.join("SSF2.swf").display().to_string()), bundle);
        assert_eq!(ssf2_install(&bundle.display().to_string()), bundle);
        assert_eq!(ssf2_install("/no/such/place"), PathBuf::from("/no/such/place"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nearest_dir_walks_up() {
        let tmp = std::env::temp_dir();
        assert_eq!(nearest_existing_dir(&tmp.join("no/such/folder")), Some(tmp.clone()));
    }

    use super::*;

    #[test]
    fn a_project_launches_the_fighter_its_manifest_declares_not_its_file_name() {
        let out = std::env::temp_dir().join(format!("peptide_proj_{}", std::process::id()));
        let proj = out.join("fray_fraynkie2");
        std::fs::create_dir_all(proj.join("library")).unwrap();
        std::fs::write(proj.join("fraynkie.fraytools"), "{}").unwrap();
        std::fs::write(proj.join("library").join("manifest.json"), r#"{"resourceId":"charactertemplate",
            "content":[{"id":"charactertemplateAi","type":"characterAi"},{"id":"charactertemplate","type":"character"}]}"#).unwrap();
        let file = proj.join("fraynkie.fraytools");
        assert_eq!(project_fighter_id(&file).as_deref(), Some("charactertemplate"));
        assert_eq!(find_project_for(&out, "charactertemplate"), Some(file));
        assert_eq!(find_project_for(&out, "fraynkie"), None);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[cfg(unix)]
    #[test]
    fn relative_path_unix_matches_verified_fraymakers_layout() {
        // a project in one place publishing into the game's custom folder in another, a space in its path
        let base = Path::new("/tmp/work/hero");
        let target = Path::new("/Users/example/Library/Application Support/Games/Fraymakers/custom/hero");
        assert_eq!(
            relative_path(base, target),
            "../../../Users/example/Library/Application Support/Games/Fraymakers/custom/hero"
        );
    }

    #[cfg(unix)]
    #[test]
    fn relative_path_sibling_and_identity() {
        assert_eq!(relative_path(Path::new("/a/b/proj"), Path::new("/a/b/proj/build")), "build");
        assert_eq!(relative_path(Path::new("/a/b/c"), Path::new("/a/b/c")), ".");
        assert_eq!(relative_path(Path::new("/a/b/c"), Path::new("/a/x/y")), "../../x/y");
    }

    #[cfg(unix)]
    #[test]
    fn relative_path_folds_case_where_the_system_does() {
        let (base, target) = (Path::new("/Users/Me/Proj"), Path::new("/users/me/proj/build"));
        assert_eq!(relative_path_folding(base, target, true), "build");
        assert_eq!(relative_path_folding(base, target, false), "../../../users/me/proj/build");
    }

    #[test]
    fn a_process_start_time_is_its_own_and_steady() {
        let me = std::process::id();
        let first = process_start_time(me);
        if cfg!(any(target_os = "macos", target_os = "linux", windows)) {
            assert!(first.is_some(), "this process can be asked when it started");
        }
        assert_eq!(first, process_start_time(me));
        assert_eq!(process_start_time(0), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_process_is_ended_by_its_program_path_not_its_arguments() {
        // (a process whose arguments name the fragment but whose program does not is left alone)
        let fragment = format!("peptide-not-a-program-{}", std::process::id());
        let mut bystander = std::process::Command::new("/bin/sh")
            .args(["-c", "read _; true", &fragment]).stdin(std::process::Stdio::piped()).spawn().unwrap();
        end_processes_matching(&fragment);
        assert!(process_programs().iter().any(|(pid, _)| *pid == bystander.id()), "the bystander is listed with its program");
        drop(bystander.stdin.take());
        // (a signalled process ends without success; one let go ends on its own, with it)
        assert!(bystander.wait().unwrap().success(), "a process that only names the fragment keeps running");
    }

    #[test]
    fn write_atomic_creates_overwrites_and_leaves_no_temp_files() {
        let dir = std::env::temp_dir().join(format!("peptide_atomic_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("sample.json");

        write_atomic(&target, b"first").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"first");

        write_atomic(&target, b"second-longer").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second-longer");

        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.file_name().to_string_lossy().into_owned()))
            .collect();
        assert_eq!(entries, vec!["sample.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_written_together_are_all_written_or_none() {
        let dir = std::env::temp_dir().join(format!("peptide_atomic_all_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("c/full")).unwrap();
        let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
        std::fs::write(&a, b"old").unwrap();
        // (a file cannot take a folder's place, so the third fails once the first two are in)
        assert!(write_all_atomic(&[(&a, b"new"), (&b, b"new"), (&c, b"new")]).unwrap_err().contains("c"));
        assert_eq!(std::fs::read(&a).unwrap(), b"old");
        assert!(!b.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no temp file is left");
        write_all_atomic(&[(&a, b"new"), (&b, b"new")]).unwrap();
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()), (b"new".to_vec(), b"new".to_vec()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_writes_through_a_link_and_keeps_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("peptide_atomic_link_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real")).unwrap();
        let file = dir.join("real/a.json");
        std::fs::write(&file, b"old").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        let link = dir.join("a.json");
        std::os::unix::fs::symlink(&file, &link).unwrap();

        write_atomic(&link, b"new").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o640);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// what a package holds is read once and kept: again when the file changes, forgotten when it goes
    #[test]
    fn custom_packages_are_read_once_and_kept_beside_what_a_test_reads() {
        let dir = std::env::temp_dir().join(format!("peptide_custom_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (file, index) = (dir.join("a/b/any.fra"), dir.join("packages.json"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let put = |id: &str| {
            let head = serde_json::json!({ "scripts": [{ "id": "manifest", "value": format!(r#"{{"content":[{{"id":"{id}","type":"character"}},{{"id":"tune","type":"music"}}]}}"#) }] }).to_string();
            std::fs::write(&file, [&(head.len() as u32).to_be_bytes()[..], head.as_bytes()].concat()).unwrap();
        };
        let held = || custom_packages(&dir).into_iter().map(|(id, kind, p)| { assert_eq!((kind.as_str(), &p), ("character", &file)); id }).collect::<Vec<_>>();
        put("hero");
        assert_eq!(held(), ["hero"]);
        // (told from the kept answer by changing that alone)
        std::fs::write(&index, std::fs::read_to_string(&index).unwrap().replace("hero", "kept")).unwrap();
        assert_eq!(held(), ["kept"]);
        put("another");
        assert_eq!(held(), ["another"]);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(held(), Vec::<String>::new());
        assert_eq!(std::fs::read_to_string(&index).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fra_content_rejects_corrupt_or_oversized_headers() {
        let dir = std::env::temp_dir().join(format!("peptide_fra_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("corrupt.fra");
        // ZIP header `PK\x03\x04` = 0x504B0304 (~1.35 GB) in a 16-byte file must not allocate/OOM.
        std::fs::write(&bad, b"PK\x03\x04rest-of-bytes").unwrap();
        assert!(fra_content(&bad).is_empty());
        let zero = dir.join("zero.fra");
        std::fs::write(&zero, b"\x00\x00\x00\x00{}").unwrap();
        assert!(fra_content(&zero).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_content_classifies_all_four_types_with_stage_priority_over_music() {
        let root = std::env::temp_dir().join(format!("peptide_content_cls_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write_proj = |name: &str, manifest: &str| -> PathBuf {
            let p = root.join(name);
            std::fs::create_dir_all(p.join("library")).unwrap();
            let f = p.join(format!("{name}.fraytools"));
            std::fs::write(&f, "{}").unwrap();
            std::fs::write(p.join("library").join("manifest.json"), manifest).unwrap();
            f
        };

        let ch = write_proj("hero", r#"{"resourceId":"hero","content":[{"id":"hero","type":"character"}]}"#);
        assert_eq!(project_content(&ch), Some(ProjectContent::Character("hero".into())));
        assert_eq!(project_content(&ch).unwrap().kind_str(), "character");

        // A stage that bundles its own stage music must still classify as Stage.
        let st = write_proj("sky", r#"{"resourceId":"sky","content":[{"id":"sky_bgm","type":"music"},{"id":"sky_forge","type":"stage"}]}"#);
        let cls_st = project_content(&st).unwrap();
        assert_eq!(cls_st, ProjectContent::Stage("sky_forge".into()));
        assert_eq!(cls_st.kind_str(), "stage");
        assert_eq!(cls_st.primary_id(), "sky_forge");

        let ast = write_proj("drone", r#"{"resourceId":"drone","content":[{"id":"spark_drone","type":"assist"}]}"#);
        assert_eq!(project_content(&ast), Some(ProjectContent::Assist("spark_drone".into())));

        let mus = write_proj("neon", r#"{"resourceId":"neon_pulse","content":[
            {"id":"track_a","name":"Track A","artist":"A","type":"music","audioId":"track_a_audio","loopPoint":1200},
            {"id":"track_b","title":"Track B","type":"music"}
        ]}"#);
        let cls_mus = project_content(&mus).unwrap();
        assert_eq!(cls_mus.kind_str(), "music");
        assert_eq!(cls_mus.primary_id(), "track_a");
        assert_eq!(cls_mus, ProjectContent::Music {
            resource_id: "neon_pulse".into(),
            tracks: vec![
                MusicTrackInfo { id: "track_a".into(), audio_id: "track_a_audio".into(), title: "Track A".into(), artist: "A".into(), loop_point: 1200 },
                MusicTrackInfo { id: "track_b".into(), audio_id: "track_b".into(), title: "Track B".into(), artist: String::new(), loop_point: 0 },
            ],
        });

        let empty = write_proj("empty", r#"{"resourceId":"empty","content":[]}"#);
        assert_eq!(project_content(&empty), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}

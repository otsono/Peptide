//! Cross-platform host integration: locating the Fraymakers and SSF2 installs, and editing a
//! converted character's publish settings.
//!
//! All paths are computed per-OS (Windows / macOS / Linux). A project stores publish-folder
//! paths with forward slashes, so the relative path we emit always uses `/` regardless of host.

// Some helpers (publish-folder editing, relative_path, find_project_file) are
// wired into the UI's convert/frayhook screens in Phase 5; allow them to sit
// unused until then rather than churn the warning surface.
#![allow(dead_code)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `path` via a unique sibling temp file and atomic rename so a crash or
/// disk-full error never leaves a truncated user file behind.
pub fn write_atomic(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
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
        f.write_all(bytes.as_ref())?;
        if let Some(p) = &perms { f.set_permissions(p.clone())?; }
        let _ = f.sync_all();
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Default SSF2 install path if found on disk. SSF2 ships as a standalone
/// Adobe AIR app. macOS: the `.app` bundle. Windows: the install directory
/// (SSF2.swf and SSF2.exe sit at its root — the patcher needs the directory,
/// not the exe).
pub fn default_ssf2_app() -> Option<PathBuf> {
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
    let cache_file = dirs::cache_dir().map(|d| d.join("peptide").join("packages.json"));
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

/// the fighter a project builds: the character its library's manifest declares. a
/// project's file name says nothing about it (one started from the character template keeps the
/// template's id until someone changes it), so a launch asks the manifest.
pub fn project_fighter_id(project_file: &Path) -> Option<String> {
    let manifest = project_file.parent()?.join("library").join("manifest.json");
    let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(manifest).ok()?).ok()?;
    m["content"].as_array()?.iter()
        .find(|c| c["type"] == "character")
        .and_then(|c| c["id"].as_str()).map(str::to_string)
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
    let b: Vec<String> = base.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let t: Vec<String> = target.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let mut i = 0;
    while i < b.len() && i < t.len() && b[i] == t[i] {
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
    let proj = std::fs::read_dir(char_output_path)
        .map_err(|e| format!("read dir {}: {e}", char_output_path.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().map(|x| x == "fraytools").unwrap_or(false))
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
    std::fs::read_dir(char_output_path)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().map(|x| x == "fraytools").unwrap_or(false))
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
/// Uses LaunchServices (`lsappinfo`, `open`) and nothing that needs an automation permission: a
/// pending permission prompt freezes a booting engine.
#[cfg(target_os = "macos")]
pub fn keep_behind(pid: u32) {
    use std::process::Command;
    use std::time::{Duration, Instant};
    fn front() -> Option<(u32, String)> {
        let asn = Command::new("lsappinfo").arg("front").output().ok()?;
        let asn = String::from_utf8_lossy(&asn.stdout).trim().to_string();
        if asn.is_empty() { return None }
        let info = Command::new("lsappinfo").args(["info", "-only", "pid", "-only", "bundlepath", &asn]).output().ok()?;
        let text = String::from_utf8_lossy(&info.stdout).to_string();
        let pid = text.split("\"pid\"=").nth(1)?.split_whitespace().next()?.trim().parse().ok()?;
        let path = text.split("\"LSBundlePath\"=\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("").to_string();
        Some((pid, path))
    }
    let Some((was_pid, was_path)) = front() else { return };
    // only an app bundle is put back: `open` on a bare executable (this binary, when one of its own
    // windows was in front) runs it in a new terminal window instead
    let own = std::env::current_exe().ok().map(|p| p.display().to_string()).unwrap_or_default();
    if was_pid == pid || !was_path.ends_with(".app") || was_path == own { return }
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut put_back: Option<Instant> = None;
        // the start-up: a game can come forward more than once as its windows open (its loader,
        // then its match), so it is watched a little past the first time it is put back
        while start.elapsed() < Duration::from_secs(90) {
            if put_back.is_some_and(|t| t.elapsed() > Duration::from_secs(8)) { break }
            if let Some((now, _)) = front() {
                if now == pid {
                    let _ = Command::new("open").arg(&was_path).status();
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

// ─── Ending a game by where it runs from ───────────────────────────────────────────

/// End every process whose program path has `fragment` in it (the staged copy of a game is known
/// by the folder it runs from, whoever started it).
/// a process held where it is (stopped, as a debugger stops it) or let go on again. windows has no such hold for
/// another process, so a game there is left running.
#[cfg(unix)]
pub fn hold_process(pid: u32, on: bool) {
    // SAFETY: a signal to a process this app started.
    unsafe { libc::kill(pid as libc::pid_t, if on { libc::SIGSTOP } else { libc::SIGCONT }); }
}
#[cfg(not(unix))]
pub fn hold_process(_pid: u32, _on: bool) {}

#[cfg(unix)]
pub fn end_processes_matching(fragment: &str) {
    let _ = std::process::Command::new("pkill").args(["-f", fragment]).status();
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
        // The exact case verified end-to-end on macOS: project at
        // /tmp/mario_ft/mario publishing into the Steam Fraymakers custom dir.
        let base = Path::new("/tmp/mario_ft/mario");
        let target = Path::new("/Users/example/Library/Application Support/Steam/steamapps/common/Fraymakers/custom/mario");
        assert_eq!(
            relative_path(base, target),
            "../../../Users/example/Library/Application Support/Steam/steamapps/common/Fraymakers/custom/mario"
        );
    }

    #[cfg(unix)]
    #[test]
    fn relative_path_sibling_and_identity() {
        assert_eq!(relative_path(Path::new("/a/b/proj"), Path::new("/a/b/proj/build")), "build");
        assert_eq!(relative_path(Path::new("/a/b/c"), Path::new("/a/b/c")), ".");
        assert_eq!(relative_path(Path::new("/a/b/c"), Path::new("/a/x/y")), "../../x/y");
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
}

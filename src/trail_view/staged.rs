//! a change to the library's files made whole or not at all. every file it writes is prepared in memory first; only then
//! is anything written, each file atomically, and a step that fails puts back the ones before it. what each file was
//! before goes to the project's trash with a note of the change (`journal.json`), so the change can be undone and a
//! deleted file restored. the trash is trimmed by age and size as changes are made.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// the project's trash folder, beside its library
pub const TRASH: &str = ".peptide-trash";
const JOURNAL: &str = "journal.json";
/// what the trash keeps: changes from the last month, and no more than this much of them
const TRASH_DAYS: u64 = 30;
const TRASH_BYTES: u64 = 512 << 20;

/// the files one change writes, moves and trashes, prepared before any is touched.
#[derive(Default)]
pub struct Plan {
    writes: Vec<(PathBuf, Vec<u8>)>,
    moves: Vec<(PathBuf, PathBuf)>,
    trashed: Vec<PathBuf>,
    folders: Vec<PathBuf>,
}

/// one step taken, so a failure after it can put it back
enum Done { Folder(PathBuf), Moved(PathBuf, PathBuf), Wrote(PathBuf, Option<PathBuf>) }

pub(crate) fn hash(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn now_secs() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }

/// when a trash entry was made, from its folder's name (`<seconds>` or `<seconds>.<millis>`, either with `-n` after)
fn entry_secs(name: &str) -> Option<f64> { name.split('-').next()?.parse().ok() }

impl Plan {
    /// `path` will hold these bytes (a later write to the same path replaces an earlier one)
    pub fn write(&mut self, path: impl Into<PathBuf>, bytes: impl Into<Vec<u8>>) {
        let path = path.into();
        self.writes.retain(|(p, _)| *p != path);
        self.writes.push((path, bytes.into()));
    }
    /// `path` will hold this value, written out as FrayTools writes its files
    pub fn write_json(&mut self, path: impl Into<PathBuf>, value: &Value) -> Result<(), String> {
        self.write(path, serde_json::to_string_pretty(value).map_err(|e| e.to_string())?);
        Ok(())
    }
    pub fn rename(&mut self, from: impl Into<PathBuf>, to: impl Into<PathBuf>) { self.moves.push((from.into(), to.into())); }
    pub fn trash(&mut self, path: impl Into<PathBuf>) { self.trashed.push(path.into()); }
    pub fn folder(&mut self, path: impl Into<PathBuf>) { self.folders.push(path.into()); }
    /// what the plan already has for `path`, so a later step of the same change reads what it will be
    pub fn planned(&self, path: &Path) -> Option<&[u8]> { self.writes.iter().find(|(p, _)| p == path).map(|(_, b)| b.as_slice()) }
    /// whether the file will be there once the plan is carried out (it is now and is not moved away, or the plan makes it)
    pub fn will_exist(&self, path: &Path) -> bool {
        self.planned(path).is_some() || self.moves.iter().any(|(_, to)| to == path)
            || (path.exists() && !self.trashed.iter().any(|t| t == path) && !self.moves.iter().any(|(from, _)| from == path))
    }

    /// does it all: backs up what is replaced, makes the folders, moves, trashes and writes, then notes the change in
    /// the trash as `label`. on a failure everything done is put back and nothing is noted.
    pub fn commit(self, project: &Path, label: &str) -> Result<(), String> {
        let trash = project.join(TRASH);
        let (stamp, bin) = fresh_entry(&trash)?;
        let rel = |p: &Path| p.strip_prefix(project).map(|r| r.display().to_string().replace('\\', "/")).map_err(|_| format!("{} is not in the project", p.display()));
        let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        // what each write replaces, kept first: the only copy of it once the write is made
        let mut backups: Vec<Option<PathBuf>> = Vec::new();
        let mut noted_writes = Vec::new();
        let mut done: Vec<Done> = Vec::new();
        let mut noted_moves = Vec::new();
        let mut noted_trash = Vec::new();
        let mut noted_folders = Vec::new();
        let result = (|| -> Result<(), String> {
            for (path, bytes) in &self.writes {
                let r = rel(path)?;
                let before = if path.is_file() {
                    let to = bin.join("before").join(&r);
                    if let Some(parent) = to.parent() { std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?; }
                    std::fs::copy(path, &to).map_err(|e| io(path, e))?;
                    Some(to)
                } else { None };
                noted_writes.push(json!({ "path": r, "before": before.as_ref().map(|_| format!("before/{r}")), "after": hash(bytes) }));
                backups.push(before);
            }
            for f in &self.folders {
                if f.exists() { continue; }
                std::fs::create_dir_all(f).map_err(|e| io(f, e))?;
                noted_folders.push(rel(f)?);
                done.push(Done::Folder(f.clone()));
            }
            for (from, to) in &self.moves {
                if !from.exists() { return Err(format!("{} is not there any more", rel(from)?)); }
                if to.exists() { return Err(format!("{} is already there", rel(to)?)); }
                if let Some(parent) = to.parent() { std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?; }
                std::fs::rename(from, to).map_err(|e| io(from, e))?;
                noted_moves.push(json!({ "from": rel(from)?, "to": rel(to)? }));
                done.push(Done::Moved(from.clone(), to.clone()));
            }
            for path in &self.trashed {
                let r = rel(path)?;
                let to = bin.join(&r);
                if let Some(parent) = to.parent() { std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?; }
                std::fs::rename(path, &to).map_err(|e| io(path, e))?;
                noted_trash.push(json!({ "from": r, "to": rel(&to)? }));
                done.push(Done::Moved(path.clone(), to));
            }
            for ((path, bytes), before) in self.writes.iter().zip(&backups) {
                if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?; }
                crate::platform::write_atomic(path, bytes).map_err(|e| io(path, e))?;
                done.push(Done::Wrote(path.clone(), before.clone()));
            }
            // (a change that cannot be noted cannot be undone, so it is not made)
            let journal = json!({ "label": label, "time": now_secs(), "writes": noted_writes, "moves": noted_moves, "trashed": noted_trash, "folders": noted_folders });
            crate::platform::write_atomic(&bin.join(JOURNAL), serde_json::to_string_pretty(&journal).unwrap_or_default()).map_err(|e| io(&bin, e))
        })();
        if let Err(e) = result {
            put_back(done);
            let _ = std::fs::remove_dir_all(&bin);
            return Err(e);
        }
        trim(&trash, &stamp);
        Ok(())
    }
}

/// a new folder in the trash for one change, named for when it was made
fn fresh_entry(trash: &Path) -> Result<(String, PathBuf), String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let base = format!("{}.{:03}", now.as_secs(), now.subsec_millis());
    for n in 0.. {
        let name = if n == 0 { base.clone() } else { format!("{base}-{n}") };
        let dir = trash.join(&name);
        if dir.exists() { continue; }
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        return Ok((name, dir));
    }
    unreachable!()
}

/// the steps taken, undone newest first
fn put_back(done: Vec<Done>) {
    for step in done.into_iter().rev() {
        match step {
            Done::Folder(f) => { let _ = std::fs::remove_dir(f); }
            Done::Moved(from, to) => { let _ = std::fs::rename(to, from); }
            Done::Wrote(path, Some(before)) => { if let Ok(b) = std::fs::read(before) { let _ = crate::platform::write_atomic(&path, b); } }
            Done::Wrote(path, None) => { let _ = std::fs::remove_file(path); }
        }
    }
}

/// every file under `dir`, and how many bytes they hold
fn size_of(dir: &Path) -> u64 {
    let mut all = Vec::new();
    super::every_file(dir, &mut all);
    all.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum()
}

/// whether `path` is a link or a folder with one anywhere in it
fn has_link(path: &Path) -> bool {
    path.is_symlink() || (path.is_dir() && std::fs::read_dir(path).into_iter().flatten().flatten().any(|e| has_link(&e.path())))
}

/// the trash with what is older than a month taken out, then the oldest until it holds no more than its cap. the entry
/// just made (`keep`) stays whatever it weighs.
fn trim(trash: &Path, keep: &str) {
    if trash.is_symlink() { return; }      // (another folder, whose own are not ours to clear)
    let mut entries: Vec<(f64, PathBuf, u64)> = std::fs::read_dir(trash).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name().to_str() != Some(keep))
        .filter_map(|e| { let secs = entry_secs(e.file_name().to_str()?)?; Some((secs, e.path(), size_of(&e.path()))) }).collect();
    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
    let oldest_kept = now_secs() - (TRASH_DAYS * 86_400) as f64;
    let mut total: u64 = entries.iter().map(|e| e.2).sum::<u64>() + size_of(&trash.join(keep));
    for (secs, path, size) in entries {
        if secs >= oldest_kept && total <= TRASH_BYTES { break; }
        if std::fs::remove_dir_all(&path).is_ok() { total = total.saturating_sub(size); }
    }
}

/// what the trash holds, newest first: each change's folder name, its label, when it was made, whether it was undone,
/// and whether it can be put back (a deletion from before changes were noted can be, its files moving back).
pub fn trash_list(project: &Path) -> Value {
    let trash = project.join(TRASH);
    let mut out: Vec<(f64, Value)> = Vec::new();
    for e in std::fs::read_dir(&trash).into_iter().flatten().flatten() {
        let (Some(name), true) = (e.file_name().to_str().map(str::to_string), e.path().is_dir()) else { continue };
        let Some(secs) = entry_secs(&name) else { continue };
        let journal: Option<Value> = std::fs::read_to_string(e.path().join(JOURNAL)).ok().and_then(|t| serde_json::from_str(&t).ok());
        let entry = match journal {
            Some(j) => json!({ "stamp": name, "label": j["label"], "time": secs, "undone": j["undone"].as_bool().unwrap_or(false),
                "deleted": j["trashed"].as_array().map(|a| a.iter().filter_map(|t| t["from"].as_str()).filter(|f| !f.ends_with(".meta")).collect::<Vec<_>>()).unwrap_or_default() }),
            None => {
                // (a deletion from before: the files under it are where they were in the project. what a change that never
                // finished kept of the files it was to write is not one)
                let mut files = Vec::new();
                super::every_file(&e.path(), &mut files);
                files.retain(|f| !f.starts_with(e.path().join("before")));
                let deleted: Vec<String> = files.iter().filter_map(|f| f.strip_prefix(e.path()).ok()).map(|r| r.display().to_string().replace('\\', "/"))
                    .filter(|r| !r.ends_with(".meta")).collect();
                if deleted.is_empty() { continue; }
                json!({ "stamp": name, "label": format!("Delete {}", deleted.iter().map(|d| d.rsplit('/').next().unwrap_or(d)).collect::<Vec<_>>().join(", ")),
                    "time": secs, "undone": false, "deleted": deleted })
            }
        };
        out.push((secs, entry));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    Value::Array(out.into_iter().map(|(_, v)| v).collect())
}

/// the change kept in the trash as `stamp` taken back: what it wrote goes back to what it was, what it moved or trashed
/// goes back where it was, the folders it made go if they are empty. refused when a file it wrote has changed since, or
/// something now stands where a file would go back to.
pub fn undo(project: &Path, stamp: &str) -> Result<String, String> {
    if stamp.is_empty() || stamp.contains(['/', '\\']) || stamp.starts_with('.') { return Err("that is not a change in the trash".into()); }
    let bin = project.join(TRASH).join(stamp);
    if !bin.is_dir() { return Err("that change is not in the trash any more".into()); }
    let at = |r: &str| -> Result<PathBuf, String> {
        if cfg!(windows) && r.contains(['\\', ':']) || r.split('/').any(|p| p.is_empty() || p == "..") { return Err(format!("{r} is not a place in the project")); }
        Ok(project.join(r))
    };
    // (nothing Peptide puts in the trash is a link. one that came with a project could lead anywhere)
    if project.join(TRASH).is_symlink() || bin.is_symlink() || has_link(&bin.join("before")) || has_link(&bin.join("after")) || std::fs::read_dir(&bin).into_iter().flatten().flatten().any(|e| e.path().is_symlink()) { return Err("that change holds a link to somewhere else, so it was not undone".into()); }
    let journal: Option<Value> = std::fs::read_to_string(bin.join(JOURNAL)).ok().and_then(|t| serde_json::from_str(&t).ok());
    let Some(mut journal) = journal else {
        // a deletion from before changes were noted: every file under it goes back where it was
        let mut files = Vec::new();
        super::every_file(&bin, &mut files);
        files.retain(|f| !f.starts_with(bin.join("before")));
        if files.is_empty() { return Err("that change never finished, so there is nothing to undo".into()); }
        let back: Vec<(PathBuf, PathBuf)> = files.iter().filter_map(|f| f.strip_prefix(&bin).ok().map(|r| (f.clone(), project.join(r)))).collect();
        if let Some((_, to)) = back.iter().find(|(_, to)| to.exists()) { return Err(format!("{} is there again, so nothing was put back", super::rel_of(project, to))); }
        for (from, to) in &back {
            if let Some(parent) = to.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
            std::fs::rename(from, to).map_err(|e| e.to_string())?;
        }
        if !bin.join("before").exists() { let _ = std::fs::remove_dir_all(&bin); }
        return Ok(format!("put back {} file{}", back.len(), if back.len() == 1 { "" } else { "s" }));
    };
    if journal["undone"].as_bool() == Some(true) { return Err("that change was already undone".into()); }
    let list = |k: &str| journal[k].as_array().cloned().unwrap_or_default();
    let (writes, moves, trashed, folders) = (list("writes"), list("moves"), list("trashed"), list("folders"));
    // everything is checked before anything is touched
    for w in &writes {
        let r = w["path"].as_str().unwrap_or("");
        let now = std::fs::read(at(r)?).ok().map(|b| hash(&b));
        if now.as_deref() != w["after"].as_str() { return Err(format!("{r} has changed since, so the change was not undone")); }
    }
    for m in moves.iter().chain(&trashed) {
        let (from, to) = (at(m["from"].as_str().unwrap_or(""))?, at(m["to"].as_str().unwrap_or(""))?);
        if !to.exists() { return Err(format!("{} is not where the change put it", super::rel_of(project, &to))); }
        if from.exists() { return Err(format!("{} is there again, so the change was not undone", super::rel_of(project, &from))); }
    }
    // the steps made in the order they were made, taken back newest first
    let mut done: Vec<Done> = Vec::new();
    let result = (|| -> Result<(), String> {
        for w in writes.iter().rev() {
            let path = at(w["path"].as_str().unwrap_or(""))?;
            match w["before"].as_str() {
                Some(_) => {
                    // (kept under the file's own place: what the journal calls it is not gone by, as a project can come with one)
                    let b = format!("before/{}", w["path"].as_str().unwrap_or(""));
                    let bytes = std::fs::read(bin.join(&b)).map_err(|e| format!("{b}: {e}"))?;
                    let keep = bin.join("after").join(w["path"].as_str().unwrap_or(""));
                    if let Some(parent) = keep.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
                    std::fs::copy(&path, &keep).map_err(|e| e.to_string())?;
                    crate::platform::write_atomic(&path, bytes).map_err(|e| e.to_string())?;
                    done.push(Done::Wrote(path, Some(keep)));
                }
                None => {
                    let keep = bin.join("after").join(w["path"].as_str().unwrap_or(""));
                    if let Some(parent) = keep.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
                    std::fs::rename(&path, &keep).map_err(|e| e.to_string())?;
                    done.push(Done::Moved(path, keep));
                }
            }
        }
        for m in trashed.iter().rev().chain(moves.iter().rev()) {
            let (from, to) = (at(m["from"].as_str().unwrap_or(""))?, at(m["to"].as_str().unwrap_or(""))?);
            if let Some(parent) = from.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
            std::fs::rename(&to, &from).map_err(|e| e.to_string())?;
            done.push(Done::Moved(to, from));
        }
        Ok(())
    })();
    if let Err(e) = result { put_back(done); return Err(e); }
    for f in folders.iter().rev().filter_map(|f| f.as_str()) { if let Ok(p) = at(f) { let _ = std::fs::remove_dir(p); } }
    journal["undone"] = json!(true);
    let _ = crate::platform::write_atomic(&bin.join(JOURNAL), serde_json::to_string_pretty(&journal).unwrap_or_default());
    Ok(format!("undid {}", journal["label"].as_str().unwrap_or("the change")))
}

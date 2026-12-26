//! where a project may reach on this computer. a project can come from anyone, so a location it names is read as text
//! first: what is kept of an import is relative to the project or to the SSF2 install, a publish folder is judged by
//! where it ends up, and a link that leads out of the project is refused. nothing here touches a network address a
//! project names (windows signs in to a server as soon as a path on it is looked at) until the user has allowed it.

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

const SSF2: &str = "ssf2";
/// the copies an import keeps of files that are in neither place (never sent to github: `github::DEFAULT_IGNORE`)
pub const BESIDE: &str = "source/beside";
pub const PACKAGES: &str = "source/packages";

/// a relative path that only goes down from where it starts
pub(crate) fn goes_down(rel: &Path) -> bool {
    rel.components().all(|c| match c {
        Component::CurDir => true,
        // (windows drops a name's last dots and spaces, and reads what follows a colon as another stream)
        Component::Normal(n) => !cfg!(windows) || { let n = n.to_string_lossy(); !n.ends_with(['.', ' ']) && !n.contains(':') },
        _ => false,
    })
}

/// a file of the project by the path one of its own files gives for it. one that would leave the project, by its text
/// or through a link, is a name no file can have
pub fn at(dir: &Path, rel: impl AsRef<Path>) -> PathBuf {
    let (rel, home) = (rel.as_ref(), real(dir, dir));
    let to = dir.join(rel);
    if goes_down(rel) && inside(&real(&to, dir), &home) { to } else { dir.join("\0") }
}

/// `\\?\C:\a` as `C:\a`, so the two compare as the one place they are
fn plain(path: &Path) -> PathBuf {
    if !cfg!(windows) { return path.to_path_buf(); }
    let s = path.to_string_lossy();
    let Some(r) = s.strip_prefix(r"\\?\") else { return path.to_path_buf() };
    if let Some(r) = r.get(..4).filter(|u| u.eq_ignore_ascii_case(r"UNC\")).map(|_| &r[4..]) { return PathBuf::from(format!(r"\\{r}")); }
    // (any other of these than a drive stays as it is, which `server` takes for a place that is not this computer's)
    if r.as_bytes().get(1) == Some(&b':') { PathBuf::from(r) } else { path.to_path_buf() }
}

/// a whole path, a mapped or substituted drive in it by what it stands for (the user's own drives, so they may be read)
fn whole(path: &Path) -> PathBuf {
    let path = plain(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    if !cfg!(windows) || server(&path).is_some() { return path; }
    let mut parts = path.components();
    let Some(Component::Prefix(drive)) = parts.next() else { return path };
    let root = PathBuf::from(format!(r"{}\", drive.as_os_str().to_string_lossy()));
    std::fs::canonicalize(&root).map_or(root, |r| plain(&r)).join(parts.filter(|c| *c != Component::RootDir).collect::<PathBuf>())
}

/// the server a windows path is on, where it is on one
fn server(path: &Path) -> Option<String> {
    let s = path.to_string_lossy().replace('/', "\\");
    // (a disk with no letter is this computer's all the same)
    let disk = s.get(..11).is_some_and(|v| v.eq_ignore_ascii_case(r"\\?\Volume{"));
    (cfg!(windows) && s.starts_with(r"\\") && !disk).then(|| s.split('\\').filter(|p| !p.is_empty()).take(2).collect::<Vec<_>>().join("\\").to_lowercase())
}

/// the server a folder the user opened ends up on
fn home_server(home: &Path) -> Option<String> {
    if !cfg!(windows) { return None; }
    server(&std::fs::canonicalize(home).map_or_else(|_| whole(home), |h| plain(&h)))
}

/// where a path ends up, its links followed one by one. on a server other than `home`'s it is only worked out as text
fn real(path: &Path, home: &Path) -> PathBuf {
    let (path, home) = (whole(path), home_server(home));
    let parts = |p: &Path| -> Vec<PathBuf> { p.components().rev().map(|c| PathBuf::from(c.as_os_str())).collect() };
    let (mut todo, mut out, mut links) = (parts(&path), PathBuf::new(), 0);
    while let Some(part) = todo.pop() {
        if part == Path::new(".") { continue }
        if part == Path::new("..") { out.pop(); continue }
        out.push(&part);
        // (past more links than any system follows, the path does not open either)
        if links > 64 || !matches!(part.components().next(), Some(Component::Normal(_))) || (server(&out).is_some() && server(&out) != home) { continue }
        if let Ok(to) = std::fs::read_link(&out) { links += 1; out.pop(); todo.extend(parts(&plain(&to))); }
    }
    // (windows has a short name for a folder too, `RUNNER~1`: what is there of the path, by its own name)
    if !cfg!(windows) || links > 64 || (server(&out).is_some() && server(&out) != home) { return out; }
    // (part by part: joining nothing would leave a `\` at the end)
    out.ancestors().find_map(|a| Some(plain(&std::fs::canonicalize(a).ok()?).components().chain(out.strip_prefix(a).ok()?.components()).collect())).unwrap_or(out)
}

/// whether `path` is `base` or in it, both as `real` gives them
fn inside(path: &Path, base: &Path) -> bool {
    let same = |a: Component, b: Component| { let (a, b) = (a.as_os_str().to_string_lossy(), b.as_os_str().to_string_lossy());
        a == b || (cfg!(any(windows, target_os = "macos")) && a.to_lowercase() == b.to_lowercase()) };
    let mut p = path.components();
    base.components().all(|b| p.next().is_some_and(|a| same(a, b))) && goes_down(p.as_path())
}

/// whether two paths end up at the one place
pub fn same(dir: &Path, a: &Path, b: &Path) -> bool { let (a, b) = (real(a, dir), real(b, dir)); inside(&a, &b) && inside(&b, &a) }

/// whether a path is on a server the project is not on, so nothing has been looked at there
pub fn unread(path: &Path, dir: &Path) -> bool { server(&whole(path)).is_some_and(|s| Some(s) != home_server(dir)) }

fn ssf2_data() -> Option<PathBuf> { crate::config::Config::load().ssf2_app().as_deref().and_then(ssf2_converter::shared_packages::data_of) }

/// a file as a project's notes keep it: its path in the project, or `{ "ssf2": its path in the SSF2 install }`, or not at all
pub fn name(dir: &Path, file: &Path) -> Option<Value> { name_in(dir, file, ssf2_data().as_deref()) }
fn name_in(dir: &Path, file: &Path, data: Option<&Path>) -> Option<Value> {
    let under = |base: &Path| {
        let (base, file) = (real(base, base), real(file, base));
        // (a file in it: not the place itself, whose own folder is outside)
        (inside(&file, &base) && !inside(&base, &file)).then(|| file.components().skip(base.components().count()).map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
    };
    under(dir).map(|p| json!(p)).or_else(|| Some(json!({ SSF2: under(data?)? })))
}

/// the file a project's notes keep that way. a whole path, as an earlier Peptide kept, counts only where it is in one
/// of the two places
pub fn find(dir: &Path, noted: &Value) -> Option<PathBuf> { find_in(dir, noted, ssf2_data().as_deref()) }
fn find_in(dir: &Path, noted: &Value, data: Option<&Path>) -> Option<PathBuf> {
    let (base, rel) = match noted[SSF2].as_str() { Some(rel) => (data?, rel), None => (dir, noted.as_str()?) };
    let file = if noted.is_string() && Path::new(rel).is_absolute() { PathBuf::from(rel) } else { goes_down(Path::new(rel)).then(|| base.join(rel))? };
    // (and once its links are followed)
    name_in(dir, &file, data).map(|_| file)
}

/// the locations in a project's notes as they are kept now: one that says nothing on another computer goes
pub fn tidy(dir: &Path, notes: &mut Value) {
    // (a whole path, of this system or another)
    let old = |v: &Value| v.as_str().is_some_and(|s| s.starts_with('/') || s.contains('\\') || Path::new(s).is_absolute());
    if old(&notes["from"]) {
        match find(dir, &notes["from"]).and_then(|f| name(dir, &f)) {
            Some(n) => notes["from"] = n,
            None => { if let Some(o) = notes.as_object_mut() { o.remove("from"); } }
        }
    }
    if notes["packages"].as_array().is_some_and(|a| a.iter().any(old)) {
        notes["packages"] = json!(packages(dir, notes).iter().filter_map(|p| name(dir, p)).collect::<Vec<_>>());
    }
}

/// the files picked for what an import borrows, those that are there
pub fn packages(dir: &Path, notes: &Value) -> Vec<PathBuf> {
    notes["packages"].as_array().into_iter().flatten().filter_map(|p| find(dir, p)).filter(|p| p.is_file()).collect()
}

/// the folder a project's package came from, where it still can be read, or what the import kept of it
pub fn beside(dir: &Path, notes: &Value) -> Option<PathBuf> {
    // (a plain name is all that is kept of a package from anywhere else, so in the project it is one only if it is there)
    // (and only what `source` holds is read as a folder: `sealed` looks through all of that)
    find(dir, &notes["from"]).filter(|f| notes["from"].is_object() || (f.is_file() && f.starts_with(dir.join("source")))).and_then(|f| f.parent().map(Path::to_path_buf)).filter(|p| p.is_dir())
        .or_else(|| Some(dir.join(BESIDE)).filter(|p| p.is_dir()))
}

/// a picked file as the notes keep it, copied into the project where it is in neither place
pub fn keep(dir: &Path, file: &Path) -> Result<Value> {
    if let Some(n) = name(dir, file) { return Ok(n); }
    let bytes = std::fs::read(file).map_err(|e| anyhow!("{}: {e}", file.display()))?;
    let own = file.file_name().ok_or_else(|| anyhow!("{} has no file name", file.display()))?;
    // (another file of that name goes in a folder of its own: a package is known by its name)
    let to = (1..).map(|n| if n == 1 { dir.join(PACKAGES).join(own) } else { dir.join(PACKAGES).join(n.to_string()).join(own) })
        .find(|p| !p.exists() || std::fs::read(p).is_ok_and(|b| b == bytes)).ok_or_else(|| anyhow!("no place for {}", file.display()))?;
    if let Some(p) = to.parent() { std::fs::create_dir_all(p)?; }
    if !to.exists() { std::fs::write(&to, bytes)?; }
    name(dir, &to).ok_or_else(|| anyhow!("{} is not in the project", to.display()))
}

/// a project file named to open, as a whole path: its folder's links followed, and refused before the file is looked at
/// where the project leads out of itself
pub fn project(file: &Path) -> Result<PathBuf> {
    let whole = std::path::absolute(file)?;
    let (Some(dir), Some(name)) = (whole.parent(), whole.file_name()) else { bail!("no project at {}", file.display()) };
    let dir = std::fs::canonicalize(dir).map_err(|e| anyhow!("no project at {}: {e}", file.display()))?;
    sealed(&dir)?;
    let found = dir.join(name);
    if !found.is_file() { bail!("no project at {}", file.display()) }
    Ok(found)
}

/// an error where a link in what Peptide reads and writes of a project leads out of it
pub fn sealed(dir: &Path) -> Result<()> { closed(dir, true) }

/// the same for only what a project's card says of it (its files, its manifest and its scripts' notes): quick enough
/// for every project on the home screen
pub fn sealed_card(dir: &Path) -> bool { closed(dir, false).is_ok() }

fn closed(dir: &Path, all: bool) -> Result<()> {
    let home = real(dir, dir);
    fn links(at: &Path, deep: bool, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_symlink() { out.push(e.path()); } else if deep && t.is_dir() { links(&e.path(), true, out); }
        }
    }
    let mut found = Vec::new();
    // (what else is in its folder is not Peptide's to read: only a link that is one of these, or in one, matters)
    const OURS: [&str; 5] = ["library", "source", "build", "export", crate::trail_view::staged::TRASH];
    links(dir, false, &mut found);
    found.retain(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("fraytools")));
    // (each asked for by its name, so one spelled `Library` is it wherever the disk takes the two for one)
    for f in OURS.into_iter().chain([crate::native_project::TAG]) { let p = dir.join(f); if p.is_symlink() { found.push(p); } else { links(&p, all, &mut found); } }
    if !all { links(&dir.join("library/scripts"), true, &mut found); }
    for l in found {
        let to = real(&l, dir);
        // (a folder it is published to may be a link to one the user allowed)
        let out = ["build", "export"].iter().any(|f| l.starts_with(dir.join(f)));
        if !inside(&to, &home) && !(out && allowed(dir, &to)) {
            bail!("{} is a link to {}, outside the project. put the files themselves there", l.strip_prefix(dir).unwrap_or(&l).display(), to.display());
        }
    }
    Ok(())
}

/// where a publish folder stands: written to, asked about, or turned down
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Standing { Fine, Ask, No }

/// where a file published to `file` ends up, and whether it may (`game`: the Fraymakers install, whose `custom` is its own)
pub fn standing(dir: &Path, file: &Path, game: Option<&Path>) -> (PathBuf, Standing) {
    let to = real(file, dir);
    let folder = to.parent().unwrap_or(&to).to_path_buf();
    let own = inside(&to, &real(dir, dir)) || game.is_some_and(|g| { let c = g.join("custom"); inside(&to, &real(&c, &c)) });
    let how = if own { Standing::Fine } else { match answer(dir, &folder) { Some(true) => Standing::Fine, Some(false) => Standing::No, None => Standing::Ask } };
    (folder, how)
}

fn allowed(dir: &Path, to: &Path) -> bool { to.ancestors().any(|p| answer(dir, p) == Some(true)) }

/// the answers, kept on this computer and never in a project: by project, then by folder
fn answers_file() -> Option<PathBuf> {
    if cfg!(test) { return Some(std::env::temp_dir().join(format!("peptide-folders-{}.json", std::process::id()))); }
    dirs::config_dir().map(|d| d.join("peptide/folders.json"))
}
static ANSWERS: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn answers() -> Value { answers_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({})) }
fn key(p: &Path) -> String { let k = p.to_string_lossy(); if cfg!(any(windows, target_os = "macos")) { k.to_lowercase() } else { k.into_owned() } }
fn answer(dir: &Path, folder: &Path) -> Option<bool> { answers()[key(&real(dir, dir))][key(folder)].as_bool() }

/// the user's answer for folders a project publishes to, each as the project writes it or whole
pub fn answered(dir: &Path, folders: &[String], yes: bool) -> Result<()> {
    let _one = ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut all, home) = (answers(), key(&real(dir, dir)));
    for f in folders { all[&home][key(&real(&dir.join(f), dir))] = json!(yes); }
    let file = answers_file().ok_or_else(|| anyhow!("this computer has no settings folder"))?;
    if let Some(p) = file.parent() { std::fs::create_dir_all(p)?; }
    Ok(crate::platform::write_atomic(&file, serde_json::to_string_pretty(&all)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("peptide-places-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("proj/library")).unwrap();
        std::fs::create_dir_all(d.join("game/data")).unwrap();
        d
    }

    #[test]
    fn a_location_is_kept_by_its_place_and_never_leaves_it() {
        let d = scratch("names"); let (dir, data) = (d.join("proj"), d.join("game/data"));
        for f in ["proj/source/a.ssf", "game/data/b.ssf", "else/c.ssf"] { let f = d.join(f); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, f_bytes()).unwrap(); }
        let of = |f: &str| name_in(&dir, &d.join(f), Some(&data));
        assert_eq!((of("proj/source/a.ssf"), of("game/data/b.ssf"), of("else/c.ssf")), (Some(json!("source/a.ssf")), Some(json!({ "ssf2": "b.ssf" })), None));
        assert_eq!(of("proj/../game/data/b.ssf"), Some(json!({ "ssf2": "b.ssf" })));
        let find = |v: Value| find_in(&dir, &v, Some(&data));
        assert_eq!(find(json!("source/a.ssf")), Some(dir.join("source/a.ssf")));
        assert_eq!(find(json!({ "ssf2": "b.ssf" })), Some(data.join("b.ssf")));
        for bad in ["../else/c.ssf", "../../else/c.ssf", "/etc/passwd", "", "."] { for v in [json!(bad), json!({ "ssf2": bad })] { assert_eq!(find(v), None, "{bad}"); } }
        // (whole paths, as they were kept before)
        assert_eq!(find(json!(d.join("else/c.ssf"))), None);
        assert_eq!(find(json!(data.join("b.ssf"))), Some(data.join("b.ssf")));
        assert_eq!(find_in(&dir, &json!({ "ssf2": "b.ssf" }), None), None);
        let _ = std::fs::remove_dir_all(&d);
    }
    fn f_bytes() -> &'static [u8] { b"x" }

    #[test]
    fn a_picked_file_from_elsewhere_is_copied_in_once_and_two_of_a_name_are_both_kept() {
        let d = scratch("keep"); let dir = d.join("proj");
        for (f, t) in [("a/x.ssf", "1"), ("b/x.ssf", "2")] { let f = d.join(f); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, t).unwrap(); }
        assert_eq!(keep(&dir, &d.join("a/x.ssf")).unwrap(), "source/packages/x.ssf");
        assert_eq!(keep(&dir, &d.join("a/x.ssf")).unwrap(), "source/packages/x.ssf");
        assert_eq!(keep(&dir, &d.join("b/x.ssf")).unwrap(), "source/packages/2/x.ssf");
        // (a project's own note of a file outside goes, and what is in it stays, by its place)
        let mut notes = json!({ "from": d.join("a/x.ssf"), "packages": [d.join("b/x.ssf"), dir.join("source/packages/x.ssf")] });
        tidy(&dir, &mut notes);
        assert_eq!(notes, json!({ "packages": ["source/packages/x.ssf"] }));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_publish_folder_is_judged_by_where_it_ends_up() {
        let d = scratch("publish"); let (dir, game) = (d.join("proj"), d.join("game"));
        std::fs::create_dir_all(game.join("custom")).unwrap(); std::fs::create_dir_all(d.join("else")).unwrap();
        let how = |p: &str| standing(&dir, &dir.join(p).join("x.fra"), Some(&game)).1;
        assert_eq!((how("./build"), how("../game/custom/x"), how("../else"), how("../game/custom/../../else"), how("../proj-two")),
            (Standing::Fine, Standing::Fine, Standing::Ask, Standing::Ask, Standing::Ask));
        answered(&dir, &["../else".into()], true).unwrap();
        assert_eq!((how("../else"), how("../elsewhere")), (Standing::Fine, Standing::Ask));
        // (allowed for that project, not for another)
        assert_eq!(standing(&d.join("other"), &d.join("else/x.fra"), None).1, Standing::Ask);
        answered(&dir, &["../else".into()], false).unwrap();
        assert_eq!(how("../else"), Standing::No);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a folder asked for by either of its names is the one place (the test machines' own temp folder has a short one)
    #[test]
    fn a_folder_of_two_names_is_one_place() {
        let d = scratch("spelled"); let long = std::fs::canonicalize(&d).unwrap();
        assert!(same(&d.join("proj"), &d.join("game/new/a.fra"), &long.join("game/new/a.fra")));
        answered(&d.join("proj"), &["../game".into()], true).unwrap();
        assert_eq!(standing(&long.join("proj"), &long.join("game/a.fra"), None).1, Standing::Fine);
        assert_eq!(standing(&long.join("proj"), &long.join("library/a.fra"), Some(&d)).1, Standing::Ask);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_project_is_refused_and_one_in_it_is_not() {
        use std::os::unix::fs::symlink;
        let d = scratch("links"); let dir = d.join("proj");
        std::fs::create_dir_all(dir.join("library/art")).unwrap(); std::fs::create_dir_all(d.join("else/docs")).unwrap();
        symlink("art", dir.join("library/same")).unwrap(); symlink("../else/docs", dir.join("docs")).unwrap();
        sealed(&dir).unwrap();
        // (and nothing the project names is read through one Peptide leaves alone, nor out of a file named to look refused)
        std::fs::write(d.join("else/docs/a.ssf"), "x").unwrap(); std::fs::write(dir.join(".peptide-outside"), "x").unwrap();
        for bad in ["docs/a.ssf", "../else/docs/a.ssf", "/etc/hosts"] { assert!(!at(&dir, bad).exists(), "{bad}"); }
        assert_eq!(find_in(&dir, &json!("docs/a.ssf"), None), None);
        assert!(at(&dir, "library/same").exists());
        if dir.join("LIBRARY").exists() {
            let other = d.join("cased"); std::fs::create_dir_all(&other).unwrap();
            symlink("../else", other.join("Library")).unwrap();
            assert!(sealed(&other).is_err());
        }
        for (at, to) in [("library/out", "../../else"), ("library/art/file.png", "/etc/hosts"), ("build", "../else"), ("p.fraytools", "../else/p.fraytools"), ("library/two", "hop"), ] {
            if at == "library/two" { symlink("../..", dir.join("library/hop")).unwrap(); }
            symlink(to, dir.join(at)).unwrap();
            assert!(sealed(&dir).is_err(), "{at}");
            for f in [at, "library/hop"] { let _ = std::fs::remove_file(dir.join(f)); }
        }
        sealed(&dir).unwrap();
        // (allowed to be published to is not allowed to be read from)
        answered(&dir, &["../else".into()], true).unwrap();
        symlink("../else", dir.join("export")).unwrap(); sealed(&dir).unwrap();
        symlink("../../else", dir.join("library/out")).unwrap(); assert!(sealed(&dir).is_err() && !at(&dir, "library/out/docs").exists());
        for f in ["export", "library/out"] { std::fs::remove_file(dir.join(f)).unwrap(); }
        answered(&dir, &["../else".into()], false).unwrap();
        assert!(symlink("../else/p.fraytools", dir.join("p.fraytools")).is_ok() && project(&dir.join("p.fraytools")).is_err());
        std::fs::remove_file(dir.join("p.fraytools")).unwrap();
        // (a publish folder that is a link is where it leads: refused above)
        symlink("../else", dir.join("build")).unwrap();
        assert_eq!(standing(&dir, &dir.join("build/x.fra"), None).1, Standing::No);
        // (a loop ends)
        symlink("round", dir.join("library/round")).unwrap();
        let _ = sealed(&dir);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn a_server_a_project_names_is_asked_about_without_being_reached() {
        let d = scratch("server"); let dir = d.join("proj");
        for p in [r"\\peptide.invalid\share", "//peptide.invalid/share", r"\\?\UNC\peptide.invalid\share", r"\\?\unc\peptide.invalid\share", r"\\?\GLOBALROOT\Device\Mup\peptide.invalid\share", r"\\.\UNC\peptide.invalid\share"] {
            assert!(unread(&real(&dir.join(p), &dir), &dir), "{p}");
            assert_eq!(standing(&dir, &dir.join(p).join("x.fra"), None).1, Standing::Ask, "{p}");
            assert_eq!(find_in(&dir, &json!(format!(r"{p}\a.ssf")), None), None, "{p}");
            assert!(at(&dir, p).starts_with(&dir));
        }
        assert!(find_in(&dir, &json!(r"C:\a.ssf"), None).is_none() && find_in(&dir, &json!(r"..\a.ssf"), None).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}

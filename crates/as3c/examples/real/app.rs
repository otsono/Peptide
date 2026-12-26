//! the app itself, by its own commands: real packages imported, edited and published again, and the installed
//! game's code patched. its settings, caches and projects are in a folder of their own, which goes with the run

use crate::files::{caught, each, stem, temp, unpacked, Files, Said};
use serde_json::Value;
use ssf2_converter::{abc_inject, abc_parser, declared_write, model::SourceModel, swf_parser};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// the app, built from this checkout beside this program and as it was built
pub fn app() -> &'static Path {
    static APP: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    APP.get_or_init(|| {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let target = me.ancestors().nth(3).ok_or("this program is in no build folder")?;
        let kind = me.ancestors().nth(2).and_then(Path::file_name).and_then(|n| n.to_str()).ok_or("this program is in no build folder")?;
        let ran = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into())).args(["build", "--profile", if kind == "debug" { "dev" } else { kind }, "-p", "peptide", "--bin", "peptide", "--quiet", "--target-dir"]).arg(target)
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).output().map_err(|e| format!("cargo: {e}"))?;
        if !ran.status.success() { return Err(format!("the app does not build:\n{}", String::from_utf8_lossy(&ran.stderr))) }
        Ok(target.join(kind).join(format!("peptide{}", std::env::consts::EXE_SUFFIX)))
    }).as_ref().unwrap_or_else(|e| panic!("{e}"))
}

/// one check's own home, with what the app is run in
struct Home<'a> { dir: tempfile::TempDir, files: &'a Files }

impl Home<'_> {
    fn new(files: &Files) -> Home<'_> {
        app();
        let dir = temp();
        std::fs::create_dir_all(dir.path().join("tmp")).unwrap();
        Home { dir, files }
    }
    /// what a command wrote, to its output and its errors
    fn run(&self, args: &[&dyn AsRef<std::ffi::OsStr>]) -> (String, String) {
        assert!(!args.is_empty(), "with no arguments it opens the window");
        let ran = Command::new(app()).args(args.iter().map(|a| a.as_ref())).env("HOME", self.dir.path()).env("TMPDIR", self.dir.path().join("tmp")).env("TMP", self.dir.path().join("tmp"))
            .env("PEPTIDE_SSF2_APP", &self.files.app).env_remove("XDG_CONFIG_HOME").current_dir(self.dir.path()).output().expect("the app starts");
        let (out, err) = (String::from_utf8_lossy(&ran.stdout).into_owned(), String::from_utf8_lossy(&ran.stderr).into_owned());
        assert!(ran.status.success(), "peptide {:?} failed:\n{}", args.iter().map(|a| a.as_ref()).collect::<Vec<_>>(), format!("{out}{err}").lines().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
        (out, err)
    }
    /// a package as a project kept in its own code
    fn import(&self, package: &Path) -> Kept<'_> {
        let to = self.dir.path().join("made").join(stem(package));
        self.run(&[&"import", &package, &"-o", &to, &"-y"]);
        let found = std::fs::read_dir(&to).unwrap().flatten().flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten()).map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "fraytools"));
        let project = found.unwrap_or_else(|| panic!("no project in {}", to.display()));
        let kept = Kept { home: self, dir: project.parent().unwrap().into(), project, raw: std::fs::read(package).unwrap() };
        let first = kept.export();
        assert!(first.package == kept.raw, "not edited, it is published as something else:\n{}", first.said);
        assert!(first.costumes.is_none(), "not edited, and it has a costume table:\n{}", first.said);
        kept
    }
}

/// a project, and the package it came from
struct Kept<'a> { home: &'a Home<'a>, dir: PathBuf, project: PathBuf, raw: Vec<u8> }

struct Published { package: Vec<u8>, costumes: Option<Vec<u8>>, said: String }

impl Published {
    fn swf(&self) -> Vec<u8> { ssf2_converter::ssf::decompress(&self.package).expect("a package") }
    #[track_caller]
    fn says(&self, what: &str) { assert!(self.said.contains(what), "it does not say `{what}`:\n{}", self.said) }
    /// everything edited went in
    #[track_caller]
    fn whole(&self) { assert!(!self.said.contains("not written"), "{}", self.said) }
}

impl Kept<'_> {
    fn read(&self, rel: &str) -> String { std::fs::read_to_string(self.dir.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}")) }
    fn json(&self, rel: &str) -> Value { serde_json::from_str(&self.read(rel)).unwrap_or_else(|e| panic!("{rel}: {e}")) }
    /// what the project keeps of its import
    fn notes(&self) -> Value { self.json(self.project.file_name().unwrap().to_str().unwrap())["pluginMetadata"]["com.peptide.Peptide"].clone() }
    fn export(&self) -> Published {
        let to = temp();
        let (out, said) = self.home.run(&[&"export", &"--project", &self.project, &"--out", &to.path()]);
        let mut wrote = out.lines().map(Path::new).filter(|p| p.starts_with(to.path())).map(|p| std::fs::read(p).unwrap());
        Published { package: wrote.next().unwrap_or_else(|| panic!("no package:\n{out}{said}")), costumes: wrote.next(), said }
    }
    /// what is published with these files as given, which are then put back
    fn with(&self, edits: &[(&str, String)]) -> Published {
        let was: Vec<Vec<u8>> = edits.iter().map(|(rel, _)| std::fs::read(self.dir.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))).collect();
        for ((rel, text), was) in edits.iter().zip(&was) { assert!(text.as_bytes() != &was[..], "{rel} is not edited"); std::fs::write(self.dir.join(rel), text).unwrap(); }
        let got = self.export();
        for ((rel, _), was) in edits.iter().zip(was) { std::fs::write(self.dir.join(rel), was).unwrap(); }
        got
    }
    fn renamed(&self, to: &str) -> (&'static str, String) {
        let mut m = self.json("library/manifest.json");
        m["content"].as_array_mut().unwrap().iter_mut().find(|c| c["type"] != "characterAi").unwrap()["name"] = to.into();
        ("library/manifest.json", m.to_string())
    }
}

fn classes(swf: &[u8]) -> BTreeMap<String, String> {
    swf_parser::parse(swf).unwrap().abc_blocks.iter().flat_map(|b| ssf2_converter::as3_source::classes(b).unwrap()).map(|c| (c.name, c.text)).collect()
}

/// the classes that are not the same in both
fn changed(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<String> {
    a.iter().filter(|(k, v)| b.get(*k) != Some(v)).map(|(k, _)| k.clone()).chain(b.keys().filter(|k| !a.contains_key(*k)).cloned()).collect()
}

/// what all fighters share: no fighter is made up for it, and a painted shape is in its package
pub fn shared(files: &Files) -> Said {
    let home = Home::new(files);
    let p = home.import(&files.ssf("misc"));
    assert_eq!(p.json("library/manifest.json")["content"], Value::Array(vec![]));
    let marks = p.json("source/media.json");
    let (rel, mark) = marks["shapes"].as_object().and_then(|m| m.iter().next()).expect("a picture drawn from a shape");
    let mut img = image::open(p.dir.join(rel)).unwrap().to_rgba8();
    for px in img.pixels_mut() { if px.0[3] > 0 { px.0 = [0, 255, 0, px.0[3]]; } }
    img.save(p.dir.join(rel)).unwrap();
    let got = p.export();
    got.says(rel);
    got.whole();
    let swf = got.swf();
    let buf = swf::decompress_swf(&swf[..]).unwrap();
    let drawn = swf::parse_swf(&buf).unwrap().tags.into_iter().find_map(|t| match t { swf::Tag::DefineShape(s) if s.id as u64 == mark["id"] => Some(s), _ => None }).expect("the shape is still there");
    assert!(matches!(drawn.styles.fill_styles.first(), Some(swf::FillStyle::Bitmap { .. })), "the shape is not painted with the picture");
    let table = costumes(&unpacked(&files.ssf("misc")));
    assert!(table.len() >= 40 && table.values().all(|c| !c.is_empty()), "only {} fighters in the costume table", table.len());
    Said { counts: format!("{} pictures, one painted, and the costumes of {} fighters", marks["shapes"].as_object().unwrap().len(), table.len()), wrong: vec![] }
}

fn costumes(swf: &[u8]) -> BTreeMap<String, Vec<abc_parser::CostumeData>> {
    swf_parser::parse(swf).unwrap().abc_blocks.iter().map(|b| abc_parser::scan_all_costume_methods(&abc_parser::parse(b).unwrap())).find(|t| !t.is_empty()).expect("a costume table")
}

/// a stage is a stage project, and what is moved in its layout is moved in its package
pub fn stage(files: &Files) -> Said {
    let home = Home::new(files);
    let ssf = files.ssf("stages/battlefield");
    let p = home.import(&ssf);
    let kinds: Vec<String> = p.json("library/manifest.json")["content"].as_array().unwrap().iter().map(|c| c["type"].as_str().unwrap().into()).collect();
    assert!(kinds.contains(&"stage".into()) && !kinds.contains(&"character".into()), "{kinds:?}");
    let rel = format!("library/entities/{}.entity", p.notes()["stage"]["id"].as_str().unwrap());
    let mut e = p.json(&rel);
    let mut moved = |layer: &str, by: (f64, f64)| {
        let find = |list: &str, key: &str, id: &Value| e[list].as_array().unwrap().iter().position(|x| x[key] == *id).unwrap_or_else(|| panic!("no {id} in its {list}"));
        let k = find("keyframes", "$id", &e["layers"][find("layers", "name", &layer.into())]["keyframes"][0]);
        let s = find("symbols", "$id", &e["keyframes"][k]["symbol"]);
        for (axis, by) in [("x", by.0), ("y", by.1)] { let was = e["symbols"][s][axis].as_f64().unwrap(); e["symbols"][s][axis] = (was + by).into(); }
    };
    moved("Death Box", (26.0, 0.0));
    moved("Entrance 0", (13.0, -6.5));
    let got = p.with(&[(&rel, e.to_string())]);
    for what in ["Death Box", "Entrance 0"] { got.says(&format!("put in: {what}")) }
    let out = home.dir.path().join("moved.ssf");
    std::fs::write(&out, &got.package).unwrap();
    let read = |p: &Path| ssf2_converter::parse_stage_opts(p, false).unwrap();
    let (was, now) = (read(&ssf), read(&out));
    let near = |a: f64, b: f64| (a - b).abs() < 0.2;
    let (a, b) = (was.death_box.unwrap(), now.death_box.unwrap());
    assert!(near(b.x, a.x + 26.0) && near(b.y, a.y) && near(b.w, a.w) && near(b.h, a.h), "the death box went from {a:?} to {b:?}");
    let door = |m: &ssf2_converter::stage_parser::StageModel| m.entrances.iter().find(|s| s.index == 0).map(|s| (s.x, s.y)).unwrap();
    let (a, b) = (door(&was), door(&now));
    assert!(near(b.0, a.0 + 13.0) && near(b.1, a.1 - 6.5), "the entrance went from {a:?} to {b:?}");
    assert_eq!(was.camera_box, now.camera_box);
    // (the game names a stage: a new name is said, and the package left)
    let got = p.with(&[p.renamed("Battlefield Two")]);
    assert!(got.package == p.raw && got.said.contains("not written"), "{}", got.said);
    Said { counts: format!("a stage of {} contents published as it came, and moved", kinds.len()), wrong: vec![] }
}

/// a fighter's name and its moves' labels, renamed in its package
pub fn names(files: &Files) -> Said {
    let home = Home::new(files);
    let p = home.import(&files.ssf("sandbag"));
    let got = p.with(&[p.renamed("Sandbag Two")]);
    got.whole();
    let read = SourceModel::read(&got.package).unwrap();
    let names: Vec<_> = read.fighters().iter().map(|f| f.stats.get("displayName").and_then(|v| v.str()).map(str::to_string)).collect();
    assert_eq!(names, [Some("Sandbag Two".to_string())]);
    // the labels on the fighter's own timeline are its animations
    let notes = p.notes();
    let labels = |swf: &[u8]| {
        let buf = swf::decompress_swf(swf).unwrap();
        let clip = swf::parse_swf(&buf).unwrap().tags.into_iter().find_map(|t| match t { swf::Tag::DefineSprite(s) if s.id as u64 == notes["labels"]["clip"] => Some(s), _ => None }).expect("its timeline");
        let mut all: Vec<String> = clip.tags.iter().filter_map(|t| match t { swf::Tag::FrameLabel(l) => Some(String::from_utf8_lossy(l.label.as_bytes()).into_owned()), _ => None }).collect();
        all.dedup();
        all
    };
    let rel = notes["labels"]["entity"].as_str().expect("the entity its labels are in");
    let mut e = p.json(rel);
    let mut want = labels(&unpacked(&files.ssf("sandbag")));
    assert_eq!(e["animations"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect::<Vec<_>>(), want);
    let was = notes["frameScripts"].as_array().unwrap().iter().filter_map(|s| s["anim"].as_str()).find(|a| want.iter().any(|w| w == a)).expect("a move with code on it").to_string();
    for a in e["animations"].as_array_mut().unwrap() { if a["name"] == *was { a["name"] = format!("{was}_two").into(); } }
    let got = p.with(&[(rel, e.to_string())]);
    got.says(&format!("label renamed: {was} to {was}_two"));
    let n = want.len();
    for w in &mut want { if *w == was { *w = format!("{was}_two"); } }
    assert_eq!(labels(&got.swf()), want);
    Said { counts: format!("a fighter of {n} moves published as it came, and renamed"), wrong: vec![] }
}

/// two fighters' own code, stats and frames, edited and published
pub fn scripts(files: &Files) -> Said {
    let (counts, wrong) = each(&["captainfalcon", "pichu"], |n| n.to_string(), |n, _| {
        let home = Home::new(files);
        let p = home.import(&files.ssf(n));
        home.run(&[&"check", &p.project]);
        let before = classes(&unpacked(&files.ssf(n)));
        let notes = p.notes();
        // the scripts of the fighter itself, by what its manifest names
        let m = p.json("library/manifest.json");
        let fighter = m["content"].as_array().unwrap().iter().find(|c| c["type"] == "character").unwrap().clone();
        let scripts = crate::common::files_in(&p.dir.join("library/scripts"));
        let file = |id: &Value| scripts.iter().find_map(|(at, meta)| Some(format!("library/scripts/{}", at.strip_suffix(".meta").filter(|_| serde_json::from_slice::<Value>(meta).unwrap()["id"] == *id)?))).unwrap_or_else(|| panic!("no script {id}"));
        let (code, stats) = (file(&fighter["scriptId"]), file(&fighter["objectStatsId"]));
        let read = |swf: &[u8]| serde_json::to_value(declared_write::read_from(swf, n).unwrap()).unwrap();

        // a stat, and a number its class keeps
        let text = p.read(&stats);
        let gravity = text.lines().find_map(|l| l.trim().strip_prefix("gravity: ")?.trim_end_matches(',').parse::<f64>().ok()).expect("its gravity");
        let class = p.read(&code);
        let line = class.lines().find(|l| l.contains(" var ") || l.contains(" const ")).filter(|l| l.ends_with("= 100;")).or_else(|| class.lines().find(|l| l.ends_with("= 100;"))).expect("a number its class keeps");
        let got = p.with(&[(&stats, text.replacen(&format!("gravity: {gravity},"), "gravity: 2.75,", 1)), (&code, class.replacen(line, &line.replace("= 100;", "= 123;"), 1))]);
        got.whole();
        let mut want = read(&unpacked(&files.ssf(n)));
        assert_eq!(want["stats"]["values"]["gravity"], gravity);
        want["stats"]["values"]["gravity"] = 2.75.into();
        assert_eq!(crate::read::apart(&read(&got.swf()), &want), [""; 0], "{}", got.said);
        let after = classes(&got.swf());
        let two = changed(&before, &after);
        assert!(two.len() == 2 && two.iter().any(|c| after[c].contains(&line.trim().replace("= 100;", "= 123;"))), "{two:?} changed:\n{}", got.said);

        // code on a move's frame goes into the clip the move shows, and nothing else changes
        let mut edited = 0;
        for s in notes["frameScripts"].as_array().unwrap() {
            let (rel, anim) = (s["entity"].as_str().unwrap(), s["anim"].as_str().unwrap());
            let mut e = p.json(rel);
            let shown = e["animations"].as_array().unwrap().iter().find(|a| a["name"] == anim).unwrap()["layers"].clone();
            let keys: Vec<Value> = e["layers"].as_array().unwrap().iter().filter(|l| l["type"] == "FRAME_SCRIPT" && shown.as_array().unwrap().contains(&l["$id"])).flat_map(|l| l["keyframes"].as_array().unwrap().clone()).collect();
            let Some(k) = e["keyframes"].as_array_mut().unwrap().iter_mut().find(|k| keys.contains(&k["$id"]) && k["code"].as_str().is_some_and(|c| !c.trim().is_empty())) else { continue };
            k["code"] = format!("{}\ntrace(\"on its frame\");", k["code"].as_str().unwrap()).into();
            let got = p.with(&[(rel, e.to_string())]);
            got.whole();
            let after = classes(&got.swf());
            let class = s["class"].as_str().unwrap();
            assert!(changed(&before, &after) == [class] && after[class].contains("trace(\"on its frame\")"), "{anim}: {:?} changed, not {class}:\n{}", changed(&before, &after), got.said);
            edited += 1;
            if edited == 5 { break }
        }
        assert_eq!(edited, 5, "moves with code on their frames");

        // a method taken out is said, and the package left
        let from = class.find("override public function initialize(").expect("its initialize");
        let end = class[from..].find("\n\t\t}\n").expect("its end") + from + 5;
        let got = p.with(&[(&code, format!("{}{}", &class[..from], &class[end..]))]);
        assert!(got.package == p.raw && got.said.contains("initialize: taken out"), "{}", got.said);
        before.len()
    });
    Said { counts: format!("2 fighters of {} classes published as they came, and edited", counts.iter().sum::<usize>()), wrong }
}

/// a package of two fighters: colours changed for one are its alone in the game's table, which has
/// one of them already and is given the other
pub fn colours(files: &Files) -> Said {
    let home = Home::new(files);
    let p = home.import(&files.ssf("bowser"));
    let before = costumes(&unpacked(&files.ssf("misc")));
    assert!(before.contains_key("bowser") && !before.contains_key("gigabowser"), "{:?}", before.keys());
    for (rel, who) in [("library/costumes.palettes", "bowser"), ("library/costumes2.palettes", "gigabowser")] {
        let mut v = p.json(rel);
        let map = v["maps"].as_array_mut().unwrap().iter_mut().find(|m| m["colors"].as_array().is_some_and(|c| c.iter().any(|c| c["targetColor"].is_string()))).expect("a costume");
        map["colors"][0]["targetColor"] = "0xFF12FE34".into();
        let got = p.with(&[(rel, v.to_string())]);
        got.whole();
        assert!(got.package == p.raw, "its colours changed its own package");
        let after = costumes(&ssf2_converter::ssf::decompress(got.costumes.as_ref().unwrap_or_else(|| panic!("no costume table:\n{}", got.said))).unwrap());
        let differ: Vec<&String> = before.keys().chain(after.keys().filter(|k| !before.contains_key(*k))).filter(|k| before.get(*k) != after.get(*k)).collect();
        assert!(differ == [who] && after[who].iter().any(|c| c.replacements.contains(&0xFF12FE34)), "{differ:?} changed, not {who}:\n{}", got.said);
    }
    Said { counts: format!("a costume changed in the table's {} fighters, and one more fighter's put in", before.len()), wrong: vec![] }
}

/// a song of the game's is a music project, renamed in its package
pub fn music(files: &Files) -> Said {
    let home = Home::new(files);
    let inv = ssf2_converter::ssf2_manifest::read(&files.movie(), &files.data()).unwrap();
    let song = inv.music.values().find(|e| files.data().join(&e.file_pub).is_file()).expect("a song of the game's");
    let ssf = home.dir.path().join(&song.file);
    std::fs::copy(files.data().join(&song.file_pub), &ssf).unwrap();
    let p = home.import(&ssf);
    let m = p.json("library/manifest.json");
    let content = m["content"].as_array().unwrap();
    assert!(content.len() == 1 && content[0]["type"] == "music", "{m}");
    assert!(p.dir.join(format!("library/audio/{}.ogg", content[0]["audioId"].as_str().unwrap())).is_file(), "its track is not there");
    let title = format!("{} Two", content[0]["name"].as_str().unwrap());
    let got = p.with(&[p.renamed(&title)]);
    let (track, music) = ssf2_converter::sound_extractor::music_track_in(&got.swf(), "").expect("a track");
    assert!(music && track.title == title, "it goes by {:?}:\n{}", track.title, got.said);
    Said { counts: format!("a song of {} published as it came, and renamed", inv.music.len()), wrong: vec![] }
}

/// every name the patcher looks for is in the installed game, and the patched file reads back whole
pub fn patch(files: &Files) -> Said {
    let mut wrong = vec![];
    let movie = files.movie();
    let was = abc_inject::read_blocks(&movie).unwrap();
    let names = abc_inject::verify_symbols(&was);
    wrong.extend(names.iter().filter(|(_, ok)| !ok).map(|(s, _)| format!("the game has no {}{}", s.class, s.member.map(|m| format!(".{m}")).unwrap_or_default())));
    if let Err(e) = abc_inject::preflight(&was) { wrong.push(format!("{e:#}")) }
    let checks = ssf2_converter::engine_probe::ssf2_doctor(&std::fs::read(&movie).unwrap()).expect("the game's code");
    wrong.extend(checks.iter().filter(|c| !c.ok).map(|c| format!("the game has no {} ({})", c.label, c.why)));
    let home = Home::new(files);
    // everything a session writes into it, for both ways to start
    match caught(|| home.run(&[&"ssf2", &"patchcheck", &movie])) {
        Ok((out, _)) => {
            if out.matches("blocks of code read back").count() != 2 { wrong.push(format!("it was not patched for both ways to start:\n{out}")) }
            wrong.extend(out.lines().filter(|l| l.contains("left out")).map(|l| l.trim().to_string()));
        }
        Err(e) => wrong.push(e),
    }
    let out = home.dir.path().join("marked.swf");
    home.run(&[&"ssf2", &"patch", &movie, &out]);
    let now = abc_inject::read_blocks(&out).unwrap();
    if now.len() != was.len() { wrong.push(format!("{} blocks of code were {}", now.len(), was.len())) }
    let differ = (0..was.len().min(now.len())).filter(|&i| ssf2_converter::abc_codec::write(was.block(i)) != ssf2_converter::abc_codec::write(now.block(i))).count();
    if differ != 1 { wrong.push(format!("{differ} blocks of code changed by one hook")) }
    for swf in [&movie, &out] { swf_parser::parse(&std::fs::read(swf).unwrap()).unwrap(); }
    Said { counts: format!("{} names, {} blocks of the game's code, patched for both ways to start", names.len() + checks.len(), was.len()), wrong }
}

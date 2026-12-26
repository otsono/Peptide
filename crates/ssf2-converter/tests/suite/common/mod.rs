//! what the tests share: made-up packages, converted once for the whole program and kept in memory

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use test_content::Fighter;

/// a conversion's output, read into memory (its folder is gone by the time a test has it): every
/// file by its path in the output folder (`hero/library/manifest.json`)
pub struct Project { pub files: BTreeMap<String, Vec<u8>>, pub summary: ssf2_converter::ConversionSummary }

impl Project {
    /// converts the first of `packages` (name, bytes) with the others beside it in one folder
    pub fn convert(packages: &[(&str, &[u8])], change: impl FnOnce(&mut ssf2_converter::ConvertOptions)) -> Project {
        Project::try_convert(packages, change).unwrap_or_else(|e| panic!("{} does not convert: {e:#}", packages[0].0))
    }

    pub fn try_convert(packages: &[(&str, &[u8])], change: impl FnOnce(&mut ssf2_converter::ConvertOptions)) -> anyhow::Result<Project> {
        let dir = tempfile::tempdir().expect("a folder of its own");
        let paths: Vec<PathBuf> = packages.iter().map(|(n, b)| test_content::write(&dir.path().join("in"), n, b)).collect();
        let mut opts = ssf2_converter::ConvertOptions::new(&paths[0]);
        opts.output = dir.path().join("out");
        change(&mut opts);
        let out = opts.output.clone();
        let summary = ssf2_converter::run_conversion(opts)?;
        Ok(Project { files: files_in(&out), summary })
    }

    pub fn has(&self, path: &str) -> bool { self.files.contains_key(path) }
    pub fn text(&self, path: &str) -> String {
        let b = self.files.get(path).unwrap_or_else(|| panic!("no {path} among\n{}", self.files.keys().cloned().collect::<Vec<_>>().join("\n")));
        String::from_utf8(b.clone()).unwrap_or_else(|_| panic!("{path} is not text"))
    }
    pub fn json(&self, path: &str) -> serde_json::Value { serde_json::from_str(&self.text(path)).unwrap_or_else(|e| panic!("{path}: {e}")) }
    /// the files that are text, by path
    pub fn texts(&self) -> BTreeMap<&str, &str> {
        self.files.iter().filter(|(p, _)| ["hx", "entity", "json", "meta", "palettes", "fraytools"].iter().any(|x| p.ends_with(&format!(".{x}"))))
            .map(|(p, b)| (p.as_str(), std::str::from_utf8(b).expect("text"))).collect()
    }
    /// the names in a folder of the output, of files and folders
    pub fn listed(&self, folder: &str) -> std::collections::BTreeSet<&str> {
        let at = format!("{folder}/");
        self.files.keys().filter_map(|p| p.strip_prefix(&at)).map(|p| p.split('/').next().unwrap()).collect()
    }
}

/// every file under a folder, by its path in it
pub fn files_in(root: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
    let (mut all, mut dirs) = (BTreeMap::new(), vec![root.to_path_buf()]);
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display())).flatten() {
            let p = e.path();
            if p.is_dir() { dirs.push(p); continue }
            let name = p.strip_prefix(root).unwrap().components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            all.insert(name, std::fs::read(&p).unwrap());
        }
    }
    all
}

/// the hero with a little more: a sound of its own, a picture, a two-part jab, an item held at four
/// angles, a hold point in its grab, and an effect of its own and one of the shared package's shown
pub fn hero_fighter() -> Fighter {
    Fighter::hero().edit(|f| {
        f.sounds = vec![("hero_swing".into(), test_content::tone(330.0, 0.05))];
        f.portrait = Some((24, 20, [40, 90, 160]));
        for (frame, degrees) in [0.0, 37.0, 90.0, 200.0].into_iter().enumerate() {
            let m = f.of("stand");
            *m = m.clone().turned("itemBox", degrees, 0.5, 12.0, -30.0, frame, frame);
        }
        let jab = f.of("a");
        jab.frames = 9;
        jab.boxes = vec![("hitBox".into(), [-12.0, -50.0, 12.0, 0.0], 0, 8), ("attackBox".into(), [10.0, -36.0, 34.0, -20.0], 1, 2), ("attackBox".into(), [10.0, -30.0, 38.0, -14.0], 6, 7)];
        jab.labels = vec![(0, "attack1".into()), (5, "attack2".into())];
        jab.code = vec![(1, "self.playSound(\"hero_swing\");".into()), (4, "self.endAttack();".into()), (8, "self.endAttack();".into())];
        let grab = f.of("grab");
        *grab = grab.clone().boxed("touchBox", [16.0, -34.0, 26.0, -10.0], 0, 5);
        f.of("a_forward_tilt").code.push((2, "self.attachEffect(\"hero_spark\", {x: 22, y: -28});\nself.attachEffect(\"fx_ring\");".into()));
    })
}

/// the hero's package, its landing drawn turned around on its second frame and upside down on its third
pub fn hero_package() -> &'static [u8] {
    static ONE: OnceLock<Vec<u8>> = OnceLock::new();
    ONE.get_or_init(|| {
        let hero = hero_fighter();
        let land = hero.clip_class("land");
        test_content::fighters_with(&[hero], |parts, _| {
            let clip = parts.clips.iter_mut().find(|c| c.class.as_ref() == Some(&land)).unwrap();
            clip.frames[1][0].matrix = [-1.0, 0.0, 0.0, 1.0, 13.0, -44.0];
            clip.frames[2][0].matrix = [1.0, 0.0, 0.0, -1.0, -8.0, 2.0];
        })
    })
}

/// three fighters in one package, in no alphabetical order: `zed`, with a class of its own; `alpha_two`,
/// which has none and shares its clips' labels; and `giant_morph`, another form of `zed`. each throws
/// something of its own and plays a sound of its own
pub fn trio_fighters() -> [Fighter; 3] {
    let small = |id: &str, display: &str, color: [u8; 3], damage: u32| Fighter::rival().edit(|f| {
        (f.id, f.display, f.color) = (id.into(), display.into(), color);
        f.moves.retain(|m| ["stand", "walk", "jump", "fall", "hurt", "a", "b_up"].contains(&m.label.as_str()));
        let jab = f.of("a");
        for (_, c) in &mut jab.code { *c = c.replace("hero_swing", &format!("{id}_hit")); }
        f.attacks = format!("a: {{ attackBoxes: {{ attackBox: {{ damage: {damage}, direction: 70, power: 25, kbConstant: 12, priority: 1, effect_id: \"effect_hit1\" }} }} }}");
        f.sounds = vec![(format!("{id}_hit"), test_content::tone(200.0 + damage as f64 * 10.0, 0.02))];
    });
    let shot = |name: &str, damage: u32| test_content::Shot { name: name.into(), frames: 2, class: None,
        stats: format!("width: 12, height: 12, time_max: 60, xspeed: 9, yspeed: 0, gravity: 0, attack_idle: {{ attackBoxes: {{ attackBox: {{ damage: {damage}, direction: 45, power: 40, kbConstant: 50, priority: 1, effect_id: \"effect_hit1\" }} }} }}") };
    let fires = |f: &mut Fighter, name: &str| f.moves.push(test_content::Move::new("b", 6).coded(2, &format!("self.fireProjectile(\"{}_{name}\", 20, -28);", f.id)).coded(5, "self.endAttack();"));
    [
        small("zed", "Zed", [40, 120, 60], 4).edit(|f| { f.shots = vec![shot("puff", 6)]; fires(f, "puff"); f.portrait = Some((24, 20, [40, 120, 60])); }),
        small("alpha_two", "Alpha Two", [150, 60, 130], 23).edit(|f| { f.getter = Some("Alpha_Two".into()); f.plain = true; }),
        small("giant_morph", "Zed", [90, 40, 30], 17).edit(|f| {
            (f.getter, f.form_of) = (Some("Giant_Morph".into()), Some("zed".into()));
            f.shots = vec![shot("gust", 13), shot("gust_blue", 14)];
            fires(f, "gust");
        }),
    ]
}

/// the package of the three
pub fn trio_package() -> &'static [u8] {
    static ONE: OnceLock<Vec<u8>> = OnceLock::new();
    ONE.get_or_init(|| test_content::fighters(&trio_fighters()))
}

/// the three converted into one project, with no costume table: its files are under `zed/`
pub fn trio() -> &'static Project {
    static ONE: OnceLock<Project> = OnceLock::new();
    ONE.get_or_init(|| Project::convert(&[("zed", trio_package())], |_| {}))
}

/// the costume table's package, which also has effects any fighter may show
pub fn misc_package() -> &'static [u8] {
    static ONE: OnceLock<Vec<u8>> = OnceLock::new();
    ONE.get_or_init(|| test_content::misc(&test_content::costumes()))
}

/// the hero converted with the costume table beside it: its files are under `hero/`
pub fn hero() -> &'static Project {
    static ONE: OnceLock<Project> = OnceLock::new();
    ONE.get_or_init(|| Project::convert(&[("hero", hero_package()), ("misc", misc_package())], |_| {}))
}

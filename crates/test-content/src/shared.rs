//! the packages that are no one fighter's: the costume table, clips and sounds fighters share, and music.

use crate::{flat, package, picture, source, timeline, Clip, Parts};
use ssf2_converter::sound_extractor::Pcm;
use std::collections::BTreeMap;

/// a costume: what it says it is (`base: true`, `team: "red"`, or nothing), its art's colours and what each becomes
pub struct Costume { pub says: String, pub colors: Vec<u32>, pub becomes: Vec<u32>, pub portrait: Option<(Vec<u32>, Vec<u32>)>, pub settings: String }

impl Costume {
    pub fn swap(says: &str, colors: &[u32], becomes: &[u32]) -> Costume {
        Costume { says: says.into(), colors: colors.to_vec(), becomes: becomes.to_vec(), portrait: None, settings: String::new() }
    }
    /// one stated by colour settings: `hue: -40, …`
    pub fn settings(says: &str, settings: &str) -> Costume { Costume { says: says.into(), colors: vec![], becomes: vec![], portrait: None, settings: settings.into() } }

    fn text(&self) -> String {
        let list = |l: &[u32]| l.iter().map(|c| format!("0x{:08X}", 0xFF000000 | c)).collect::<Vec<_>>().join(", ");
        let swap = |a: &[u32], b: &[u32]| format!("{{ colors: [{}], replacements: [{}] }}", list(a), list(b));
        let mut all = vec![];
        if !self.says.is_empty() { all.push(self.says.clone()); }
        if !self.settings.is_empty() { all.push(self.settings.clone()); } else { all.push(format!("paletteSwap: {}", swap(&self.colors, &self.becomes))); }
        if let Some((a, b)) = &self.portrait { all.push(format!("paletteSwapPA: {}", swap(a, b))); }
        format!("{{ {} }}", all.join(", "))
    }
}

/// the colours the table names for `hero`
pub const HERO_COLORS: [u32; 6] = [0x285AA0, 0x4C7EA0, 0x6486A0, 0x102030, 0xE0D0B0, 0x804020];

/// the costumes of a few fighters: two of lists (with teams, and a portrait's), one of settings
pub fn costumes() -> Vec<(String, Vec<Costume>)> {
    let c = HERO_COLORS;
    let tint = |by: u32| c.map(|x| x ^ by);
    let mut night = Costume::swap("", &c, &tint(0x3F3F00));
    night.portrait = Some((vec![0x112233, 0x445566, 0x778899, 0xAABBCC], vec![0x221133, 0x554466, 0x887799, 0xBBAACC]));
    let r = [0xAA3C32, 0xCE6032, 0x202020, 0xF0F0E0];
    vec![
        ("hero".into(), vec![Costume::swap("base: true", &c, &c), Costume::swap("", &c, &tint(0x00FF00)), night, Costume::swap("", &c, &tint(0x0000FF)),
            Costume::swap("team: \"red\"", &c, &tint(0x700000)), Costume::swap("team: \"green\"", &c, &tint(0x007000)), Costume::swap("team: \"blue\"", &c, &tint(0x000070))]),
        ("rival".into(), vec![Costume::swap("base: true", &r, &r), Costume::swap("", &r, &r.map(|x| x ^ 0x404040))]),
        ("shade".into(), vec![Costume::settings("", "hue: -40, saturation: -20"), Costume::settings("", "hue: 90, redMultiplier: 0.5, brightness: -12.5"), Costume::settings("team: \"red\"", "hue: 10, redOffset: 30")]),
        ("game and watch".into(), vec![Costume::swap("base: true", &r, &r), Costume::swap("", &r, &r.map(|x| x ^ 0x101010))]),
    ]
}

/// the package that holds the costume table, with effects any fighter may show: `fx_spark` (three frames) and `fx_ring` (one)
pub fn misc(costumes: &[(String, Vec<Costume>)]) -> Vec<u8> {
    let mut parts = Parts::default();
    let mut sources = vec![];
    for (class, len) in [("fx_spark", 3u32), ("fx_ring", 1)] {
        let frames = (0..len).map(|f| {
            let key = format!("{class}_{f}");
            parts.pictures.insert(key.clone(), flat(10 + f, 10, [240, 220 - f as u8 * 30, 80]));
            vec![picture(1, &key, -5.0, -5.0)]
        }).collect();
        parts.clips.push(Clip { class: Some(class.into()), frames, labels: BTreeMap::new() });
        sources.push(timeline(class, "", &[]));
    }
    let mut lines = String::new();
    for (fighter, all) in costumes {
        lines += &format!("\t\t\ttable[\"{fighter}\"] = [];\n");
        for c in all { lines += &format!("\t\t\ttable[\"{fighter}\"].push({});\n", c.text()); }
    }
    sources.push(source("Main", format!(r#"package {{
	public dynamic class Main extends SSF2Asset {{
		public function Main() {{
			super();
			register("id", "misc");
			register("guid", "{guid}");
			register("resources", {{ movieclips: ["fx_spark", "fx_ring"], sounds: [] }});
			register("costumes", getCostumeData());
		}}

		public function getCostumeData():Object {{
			var table:Object = {{}};
{lines}			return table;
		}}
	}}
}}
"#, guid = ssf2_converter::uuid_gen::det_uuid("test-content::misc"))));
    package(parts, &sources)
}

/// `seconds` of a plain tone, both channels
pub fn tone(hz: f64, seconds: f64) -> Pcm {
    let rate = 22050u32;
    let samples = (0..(seconds * rate as f64) as usize).flat_map(|i| {
        let s = ((i as f64 / rate as f64 * hz * std::f64::consts::TAU).sin() * 9000.0) as i16;
        [s, s]
    }).collect();
    Pcm { samples, channels: 2, sample_rate: rate }
}

/// a package of one track
pub fn music() -> Vec<u8> {
    let mut parts = Parts::default();
    parts.sounds.insert("tune_track".into(), tone(440.0, 0.5));
    package(parts, &[
        source("tune_track", "package {\n\timport flash.media.Sound;\n\n\tpublic dynamic class tune_track extends Sound {\n\t}\n}\n"),
        source("Main", format!(r#"package {{
	public dynamic class Main extends SSF2Asset {{
		public var track:Class = tune_track;

		public function Main() {{
			super();
			register("id", "tune");
			register("guid", "{guid}");
			register("resources", {{ movieclips: [], sounds: [] }});
			register("music", "track");
			register("musicLoop", 250);
			register("id3", {{ songName: "A Tune", artist: "Peptide" }});
		}}
	}}
}}
"#, guid = ssf2_converter::uuid_gen::det_uuid("test-content::tune"))),
    ])
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn at(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("peptide-test-content-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// the made-up stages are stages to the converter: their ground, markers, boxes, art and objects
    #[test]
    fn stages_read_as_stages() {
        let dir = at("stages");
        let read = |s: &Stage| ssf2_converter::parse_stage(&write(&dir, &s.id, &s.package())).unwrap();
        let m = read(&Stage::plain());
        assert_eq!((m.id.as_str(), m.platforms.len(), m.entrances.len(), m.respawns.len()), ("meadow", 4, 4, 4), "{:?}", m.warnings);
        assert!((m.main_floor().unwrap().rect.w - 523.0 * m.scale).abs() < 2.0);
        assert!(m.death_box.is_some() && m.camera_box.is_some() && !m.art.background.is_empty() && m.hazards.is_empty(), "{:?}", m.warnings);
        assert_eq!(m.ssf2_music, ["bgm_meadow", "bgm_night"]);
        let m = read(&Stage::yard());
        assert_eq!(m.cam_backgrounds, ["yard_bg", "yard_far"]);
        assert!(!m.hazards.is_empty(), "{:?}", m.warnings);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// the table's costumes read back as they were stated
    #[test]
    fn the_costume_table_reads_back() {
        let stated = costumes();
        let swf = ssf2_converter::ssf::decompress(&misc(&stated)).unwrap();
        let table = ssf2_converter::swf_parser::parse(&swf).unwrap().abc_blocks.iter().filter_map(|b| ssf2_converter::abc_parser::parse(b).ok())
            .map(|a| ssf2_converter::abc_parser::scan_costume_numbers(&a)).find(|t| !t.is_empty()).expect("a table");
        assert_eq!(table.len(), stated.len());
        for (who, all) in &stated { assert_eq!(table[who].len(), all.len(), "{who}"); }
        assert_eq!(table["hero"].iter().map(|n| n.costume.name.as_str()).collect::<Vec<_>>(), ["Default", "Alt 1", "Alt 2", "Alt 3", "Red", "Green", "Blue"]);
        assert_eq!((table["hero"][2].pa_colors.len(), table["shade"][1].costume.adjust["redMultiplier"]), (4, 0.5));
    }

    #[test]
    fn the_track_reads_back() {
        let swf = ssf2_converter::ssf::decompress(&music()).unwrap();
        assert!(ssf2_converter::swf_parser::parse(&swf).unwrap().abc_blocks.len() == 2);
    }
}

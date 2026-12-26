//! costumes written into a copy of the game's costume table: what an edit changes there, what it
//! leaves alone, and what it says it could not write. the table is `test_content::misc`'s, whose
//! costumes are stated in `test_content::costumes`.

use serde_json::{json, Value};
use ssf2_converter::abc_parser::{self, CostumeNumbers};
use ssf2_converter::costume_write::{write, Written};
use ssf2_converter::{image_map::META, palette_gen::costume_key, ssf, swf_parser};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use test_content::{costumes, misc, Costume, HERO_COLORS};

type Table = BTreeMap<String, Vec<CostumeNumbers>>;

fn table(archive: &[u8]) -> Table {
    swf_parser::parse(&ssf::decompress(archive).unwrap()).unwrap().abc_blocks.iter().filter_map(|b| abc_parser::parse(b).ok())
        .map(|a| abc_parser::scan_costume_numbers(&a)).find(|t| !t.is_empty()).expect("a costume table")
}

/// the table as it is stated, with one fighter more, whose costume is in a form nobody reads
fn archive() -> &'static [u8] {
    static ARCHIVE: OnceLock<Vec<u8>> = OnceLock::new();
    ARCHIVE.get_or_init(|| {
        let mut all = costumes();
        all.push(("odd".into(), vec![Costume::settings("", "tint: 3")]));
        misc(&all)
    })
}

fn argb(c: u32) -> String { format!("0xFF{c:06X}") }
fn numbers(l: &[u32]) -> Vec<f64> { l.iter().map(|c| (0xFF00_0000 | c) as f64).collect() }

/// a project's palettes: the art's colours, and costumes as (id, name, base, what each colour becomes)
fn palettes(art: &[u32], maps: &[(&str, &str, bool, Vec<u32>)]) -> Value {
    json!({
        "colors": art.iter().enumerate().map(|(i, c)| json!({ "$id": i.to_string(), "color": argb(*c) })).collect::<Vec<_>>(),
        "maps": maps.iter().map(|(id, name, base, worn)| json!({ "$id": id, "name": name, "pluginMetadata": { META: { "isBase": base } },
            "colors": worn.iter().enumerate().map(|(i, c)| json!({ "paletteColorId": i.to_string(), "targetColor": argb(*c) })).collect::<Vec<_>>() })).collect::<Vec<_>>(),
    })
}

/// hero's palettes as an import has them: `m0` its default, `m1` to `m3` its own, `m4` to `m6` its teams'
fn hero() -> Value {
    let tint = |by: u32| HERO_COLORS.map(|c| c ^ by).to_vec();
    palettes(&HERO_COLORS, &[("m0", "Default", true, HERO_COLORS.to_vec()), ("m1", "Alt 1", false, tint(0x00FF00)), ("m2", "Alt 2", false, tint(0x3F3F00)), ("m3", "Alt 3", false, tint(0x0000FF)),
        ("m4", "Red", false, tint(0x700000)), ("m5", "Green", false, tint(0x007000)), ("m6", "Blue", false, tint(0x000070))])
}

/// hero's costumes with `edit` made: the table it leaves (none when nothing was written) and what it says
fn edited(edit: impl FnOnce(&mut Value)) -> (Option<Table>, Written) {
    let was = hero();
    let mut now = was.clone();
    edit(&mut now);
    let (bytes, w) = write(archive(), "hero", &was, &now, &BTreeMap::new()).unwrap();
    (bytes.map(|b| table(&b)), w)
}

fn maps(p: &mut Value) -> &mut Vec<Value> { p["maps"].as_array_mut().unwrap() }

/// a fighter the game's table has nothing for gets an entry of its own, written as the table
/// writes the others: its costumes read back as the project has them, and every other fighter's
/// as they were
#[test]
fn a_fighter_the_table_lacks_is_given_its_costumes_and_the_others_keep_theirs() {
    let (art, none) = ([0x102030, 0x405060, 0x708090, 0xA0B0C0, 0xD0E0F0], vec![]);
    let (day, night) = ([0x112233, 0x405060, 0x708090, 0xA0B0C0, 0xD0E0F0], [0x11, 0x22, 0x33, 0x44, 0x55]);
    let was = palettes(&art, &[("m0", "Default", true, art.to_vec())]);
    let now = palettes(&art, &[("m0", "Default", true, day.to_vec()), ("m1", "Night", false, night.to_vec())]);
    // (the entry is written like that of the table's first fighter: with a portrait's lists where that has them)
    for portrait in [false, true] {
        let mut all = costumes();
        if portrait { for (_, l) in all.iter_mut().filter(|(who, _)| who == "game and watch") { for c in l { c.portrait = Some((c.colors.clone(), c.becomes.clone())); } } }
        let archive = misc(&all);
        let before = table(&archive);
        assert_eq!(costume_key(before.keys(), "newt"), None);
        let (bytes, w) = write(&archive, "newt", &was, &now, &BTreeMap::new()).unwrap();
        assert_eq!((w.not_written.len(), w.changed.len()), (0, 2), "{w:?}");
        let mut after = table(&bytes.expect("something is written"));
        assert_eq!(costume_key(after.keys(), "newt").as_deref(), Some("newt"), "an import finds them as any other's");
        let got = after.remove("newt").unwrap();
        assert_eq!(got.iter().map(|n| (n.costume.name.as_str(), n.costume.team)).collect::<Vec<_>>(), [("Default", false), ("Alt 1", false)]);
        for (n, worn) in got.iter().zip([&day, &night]) {
            assert_eq!((&n.colors, &n.replacements), (&numbers(&art), &numbers(worn)));
            // (the bigger art wears the same)
            assert_eq!((&n.pa_colors, &n.pa_replacements), if portrait { (&n.colors, &n.replacements) } else { (&none, &none) });
        }
        assert_eq!(after, before);
    }
}

/// one the table names, with costumes of another form than lists of colours, keeps those
#[test]
fn costumes_in_a_form_nobody_reads_are_kept() {
    let art = [0x102030, 0x405060];
    let (was, now) = (palettes(&art, &[("m0", "Default", true, art.to_vec())]), palettes(&art, &[("m0", "Default", true, vec![1, 2])]));
    assert_eq!(costume_key(table(archive()).keys(), "odd"), None);
    let (bytes, w) = write(archive(), "odd", &was, &now, &BTreeMap::new()).unwrap();
    assert!(bytes.is_none() && w.changed.is_empty());
    assert_eq!(w.not_written, ["the colours: the table keeps odd's costumes in a form that is not lists of colours"]);
}

#[test]
fn a_renamed_costume_keeps_its_place() {
    let named = ["Default", "Alt 1", "Alt 2", "Alt 3", "Red", "Green", "Blue"];
    let (after, w) = edited(|p| for m in maps(p) { m["name"] = json!(format!("My {}", m["name"].as_str().unwrap())); });
    assert!(after.is_none() && w.changed.is_empty());
    assert_eq!(w.not_written, named.map(|n| format!("costume {n}: renamed My {n}, and the game keeps no names for costumes")));
    // and one renamed and recoloured is recoloured where it is
    let (after, w) = edited(|p| { maps(p)[2]["name"] = json!("Dusk"); maps(p)[2]["colors"][4]["targetColor"] = json!("0xFF12FE34"); });
    assert_eq!(w.changed, ["costume Alt 2: E0D0B0 worn as 12FE34 (was DFEFB0)"]);
    assert_eq!(w.not_written, ["costume Alt 2: renamed Dusk, and the game keeps no names for costumes"]);
    let mut want = table(archive());
    let n = &mut want.get_mut("hero").unwrap()[2];
    n.replacements[4] = 0xFF12FE34u32 as f64;
    n.costume.replacements[4] = 0xFF12FE34;
    assert_eq!(after.unwrap(), want, "one number, and nothing else");
}

/// an ordinary costume taken out leaves the list; the default's and a team's stay, and that is said
#[test]
fn a_costume_taken_out_goes_unless_the_game_needs_it() {
    let (after, w) = edited(|p| { maps(p).remove(2); });
    assert_eq!((w.changed, w.not_written), (vec!["costume Alt 2: taken out".to_string()], vec![]));
    let mut want = table(archive());
    want.get_mut("hero").unwrap().remove(2);
    // (costumes have no names of their own there: the one after it is read as the second now)
    want.get_mut("hero").unwrap()[2].costume.name = "Alt 2".into();
    assert_eq!(after.unwrap(), want);
    let (after, w) = edited(|p| { maps(p).remove(4); maps(p).remove(0); });
    assert!(after.is_none() && w.changed.is_empty());
    assert_eq!(w.not_written, ["Default", "Red"].map(|n| format!("costume {n}: taken out, but it stays: a fighter needs its default and its teams' costumes")));
}

#[test]
fn what_the_table_has_no_place_for_is_said() {
    let (after, w) = edited(|p| maps(p).swap(1, 2));
    assert!(after.is_none() && w.changed.is_empty());
    assert_eq!(w.not_written, ["the costumes' order: the game's list keeps its own, with new costumes at its end"]);
    let (after, w) = edited(|p| { p["colors"].as_array_mut().unwrap().remove(0); for m in maps(p) { m["colors"].as_array_mut().unwrap().remove(0); } });
    assert!(after.is_none() && w.changed.is_empty());
    assert_eq!(w.not_written, ["colour 285AA0: taken out of the palette, but the art has it and the costumes still swap it"]);
}

/// a new costume goes at the end of the fighter's own, and an edited colour of the art into every costume
#[test]
fn a_new_costume_and_a_new_colour_of_the_art() {
    let dusk = [0x010203, 0x040506, 0x070809, 0x0A0B0C, 0x0D0E0F, 0x101112];
    let (after, w) = edited(|p| { let m = palettes(&HERO_COLORS, &[("n", "Dusk", false, dusk.to_vec())])["maps"][0].clone(); maps(p).push(m); });
    assert_eq!((w.changed.len(), w.not_written.len()), (1, 0), "{w:?}");
    let (mut after, mut before) = (after.unwrap(), table(archive()));
    let (mut got, had) = (after.remove("hero").unwrap(), before.remove("hero").unwrap());
    assert_eq!(after, before);
    let at = got.iter().position(|n| n.replacements == numbers(&dusk)).expect("the new costume");
    let new = got.remove(at);
    assert_eq!((new.costume.team, &new.colors), (false, &numbers(&HERO_COLORS)));
    assert_eq!(got.iter().map(|n| (&n.colors, &n.replacements, n.costume.team)).collect::<Vec<_>>(), had.iter().map(|n| (&n.colors, &n.replacements, n.costume.team)).collect::<Vec<_>>());
    let (after, w) = edited(|p| p["colors"][3]["color"] = json!("0xFF778899"));
    assert_eq!((w.changed.len(), w.not_written.len()), (7, 0), "{w:?}");
    for (n, was) in after.unwrap()["hero"].iter().zip(&had) {
        assert_eq!((n.colors[3], &n.colors[..3], &n.colors[4..], &n.replacements), (0xFF778899u32 as f64, &was.colors[..3], &was.colors[4..], &was.replacements));
    }
}

/// a fighter the table states by colour settings is read with them, and an edited, a new and a
/// taken-out costume of its go into its entry and nobody else's
#[test]
fn costumes_stated_as_settings_are_read_and_written_back() {
    type Set = BTreeMap<String, f64>;
    let set = |l: &[(&str, f64)]| -> Set { l.iter().map(|(k, v)| (k.to_string(), *v)).collect() };
    let before = table(archive());
    let kept = |l: &[CostumeNumbers]| l.iter().map(|n| (n.costume.name.clone(), n.costume.team, n.costume.adjust.clone())).collect::<Vec<_>>();
    let stated = [set(&[("hue", -40.0), ("saturation", -20.0)]), set(&[("hue", 90.0), ("redMultiplier", 0.5), ("brightness", -12.5)]), set(&[("hue", 10.0), ("redOffset", 30.0)])];
    assert_eq!(kept(&before["shade"]).into_iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(), [false, false, true].into_iter().zip(stated.clone()).collect::<Vec<_>>());
    let map = |id: &str, name: &str, s: Option<&Set>| json!({ "$id": id, "name": name, "colors": [], "pluginMetadata": s.map_or(json!({}), |s| json!({ META: { "adjust": s } })) });
    let mut was = vec![map("base", "Default", None)];
    was.extend(before["shade"].iter().enumerate().map(|(i, n)| map(&i.to_string(), &n.costume.name, Some(&n.costume.adjust))));
    let write = |now: &[Value]| write(archive(), "shade", &json!({ "colors": [], "maps": was }), &json!({ "colors": [], "maps": now }), &BTreeMap::new()).unwrap();
    assert!(write(&was).0.is_none());
    // the first: a setting changed, one added, one gone. the second taken out. two new ones
    let (first, night) = (set(&[("hue", -123.5), ("alphaOffset", -7.0)]), set(&[("saturation", -100.0), ("redMultiplier", 0.25)]));
    let now = [was[0].clone(), map("new-a", "Night", Some(&night)), map("0", &before["shade"][0].costume.name, Some(&first)), was[3].clone(), map("new-b", "Plain", Some(&Set::new()))];
    let (bytes, w) = write(&now);
    // (one of the new ones was put second, and the game's list takes it last)
    assert_eq!(w.not_written, ["the costumes' order: the game's list keeps its own, with new costumes at its end"]);
    let mut after = table(&bytes.expect("something is written"));
    // (one with no settings has to say something to be a costume: a hue that changes nothing)
    assert_eq!(kept(&after.remove("shade").unwrap()).into_iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(), [(false, first), (true, stated[2].clone()), (false, night), (false, set(&[("hue", 0.0)]))]);
    let mut others = before.clone();
    others.remove("shade");
    assert_eq!(after, others);
    // a costume of single colours has no place there, and that is said
    let mut now = was.clone();
    now.push(map("list", "Listed", None));
    let (bytes, w) = write(&now);
    assert!(bytes.is_none());
    assert_eq!(w.not_written, ["costume Listed: a list of colours, where shade's costumes are settings over the whole art"]);
}

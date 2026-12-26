//! the player shows a picture as the converter's tests want it read, whichever way its package keeps it

use crate::common::{loaded, Load};
use ssf2_converter::clip_frames::{abcs_of, render_def, ClipDef};
use swf::*;
use test_content::media::{each_way, morphs, tags_of, Kept, RATIOS};

pub fn check() {
    let all = each_way();
    // (a point well inside each of its four colours)
    let points = [(4, 4), (28, 4), (4, 32), (28, 32)];
    let mut text = String::from("package {\n import flash.display.BitmapData;\n public class Seen {\n");
    for n in 0..all.len() { for p in 0..points.len() { text += &format!("  public var p{n}_{p}:uint;\n"); } }
    text += "  public function Seen() {\n   var b:BitmapData;\n";
    for n in 0..all.len() {
        text += &format!("   b = new Pic{n}(0, 0);\n");
        for (p, (x, y)) in points.iter().enumerate() { text += &format!("   p{n}_{p} = b.getPixel32({x}, {y});\n"); }
    }
    text += "  }\n }\n}\n";
    let mut sources = vec![as3c::Source { path: "Seen.as".into(), text }];
    sources.extend((0..all.len()).map(|n| as3c::Source { path: format!("Pic{n}.as"),
        text: format!("package {{\n import flash.display.BitmapData;\n public class Pic{n} extends BitmapData {{\n  public function Pic{n}(w:int, h:int) {{ super(w, h); }}\n }}\n}}\n") }));
    let names: Vec<String> = (0..all.len()).map(|n| format!("Pic{n}")).collect();
    let seen = seen(&sources, tags_of(&all), &names.iter().enumerate().map(|(n, c)| (n as u16 + 1, c.as_str())).collect::<Vec<_>>());
    let seen: std::collections::BTreeMap<&str, u32> = seen.split(';').map(|f| f.split_once('=').unwrap()).map(|(k, v)| (k, v.parse().unwrap())).collect();
    let mut wrong = vec![];
    for (n, (img, how)) in all.iter().enumerate() {
        for (p, (x, y)) in points.iter().enumerate() {
            let [a, r, g, b] = seen[format!("p{n}_{p}").as_str()].to_be_bytes();
            let want = how.shown(img.get_pixel(*x, *y));
            if a != want[3] || [r, g, b].iter().zip(&want.0).any(|(c, w)| c.abs_diff(*w) > how.near()) { wrong.push(format!("{how:?} at {x}, {y}: {:?}, not {want:?}", [r, g, b, a])); }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// a movie of these tags and this code, its classes linked to the ids given
pub fn movie(sources: &[as3c::Source], tags: Vec<Tag>, links: &[(u16, &str)]) -> Vec<u8> {
    let code = as3c::compile_bytes(sources).unwrap_or_else(|e| panic!("{}", e.join("\n")));
    let mut all = vec![Tag::FileAttributes(FileAttributes::IS_ACTION_SCRIPT_3)];
    all.extend(tags);
    all.push(Tag::DoAbc2(DoAbc2 { flags: DoAbc2Flag::empty(), name: SwfStr::from_utf8_str(""), data: &code }));
    all.push(Tag::SymbolClass(links.iter().map(|(id, c)| SymbolClassLink { id: *id, class_name: SwfStr::from_utf8_str(c) }).collect()));
    all.push(Tag::ShowFrame);
    let header = Header { compression: Compression::Zlib, version: 29, stage_size: Rectangle { x_min: Twips::ZERO, x_max: Twips::from_pixels(100.0), y_min: Twips::ZERO, y_max: Twips::from_pixels(100.0) }, frame_rate: Fixed8::from_f32(30.0), num_frames: 1 };
    let mut out = vec![];
    write_swf(&header, &all, &mut out).unwrap();
    out
}

/// what the class `Seen` of such a movie has in its fields once it is made
fn seen(sources: &[as3c::Source], tags: Vec<Tag>, links: &[(u16, &str)]) -> String { told(movie(sources, tags, links)) }

pub fn told(swf: Vec<u8>) -> String {
    let said = loaded(&[Load { name: "pictures".into(), swf, class: "Seen".into(), init: false, update: false, fields: true }], &[0]).remove(0);
    said.strip_prefix("OK made ").unwrap_or_else(|| panic!("{said}")).to_string()
}

/// a shape, and a morph part of the way along, is drawn as the player draws it, a pixel in every two across and down
pub fn morphing() {
    let (picture, all) = (each_way().into_iter().find(|p| p.1 == Kept::Full).unwrap(), morphs(1));
    // (each at every ratio, and its start as a plain shape)
    let shown: Vec<(String, u16, Option<u16>)> = all.iter().enumerate().flat_map(|(n, (name, _))| {
        let name = name[..1].to_uppercase() + &name[1..];
        RATIOS.iter().enumerate().map(|(r, ratio)| (format!("{name}{r}"), 10 + n as u16, Some(*ratio))).chain([(format!("{name}Still"), 50 + n as u16, None)]).collect::<Vec<_>>()
    }).collect();
    let mut sources: Vec<as3c::Source> = shown.iter().map(|(c, ..)| as3c::Source { path: format!("{c}.as"),
        text: format!("package {{\n import flash.display.Sprite;\n public class {c} extends Sprite {{\n  public function {c}() {{ super(); }}\n }}\n}}\n") }).collect();
    let mut text = String::from("package {\n import flash.display.BitmapData;\n import flash.display.DisplayObject;\n import flash.display.Sprite;\n import flash.events.Event;\n public class Seen extends Sprite {\n");
    for (c, ..) in &shown { text += &format!("  public var p{c}:String;\n"); }
    // (a morph has no outline until the player has run a frame with it)
    text += "  public function Seen() {\n";
    for (c, ..) in &shown { text += &format!("   addChild(new {c}());\n"); }
    text += "   addEventListener(Event.ENTER_FRAME, late);\n  }\n  private function late(e:Event):void {\n";
    for (k, (c, ..)) in shown.iter().enumerate() { text += &format!("   p{c} = look(getChildAt({k}));\n"); }
    text += "  }\n  private function look(what:DisplayObject):String {\n   var b:BitmapData = new BitmapData(64, 64, true, 0);\n   b.draw(what);\n   var out:Array = [];\n   for (var y:int = 0; y < 64; y += 2) { for (var x:int = 0; x < 64; x += 2) { out.push(b.getPixel32(x, y)); } }\n   return out.join(\",\");\n  }\n }\n}\n";
    sources.push(as3c::Source { path: "Seen.as".into(), text });
    let mut tags = vec![picture.1.tag(1, &picture.0)];
    tags.extend(all.iter().enumerate().map(|(n, (_, m))| Tag::DefineMorphShape(Box::new(DefineMorphShape { id: 10 + n as u16, ..m.clone() }))));
    tags.extend(all.iter().enumerate().map(|(n, (_, m))| Tag::DefineShape(Box::new(ssf2_converter::morph::shape(&DefineMorphShape { id: 50 + n as u16, ..m.clone() }, 0)))));
    let place = |id, ratio| Tag::PlaceObject(Box::new(PlaceObject { version: 2, action: PlaceObjectAction::Place(id), depth: 1, matrix: Some(Matrix::IDENTITY), color_transform: None, ratio, name: None, clip_depth: None, class_name: None, filters: None, background_color: None, blend_mode: None, clip_actions: None, has_image: false, is_bitmap_cached: None, is_visible: None, amf_data: None }));
    tags.extend(shown.iter().enumerate().map(|(k, (_, id, ratio))| Tag::DefineSprite(Sprite { id: 100 + k as u16, num_frames: 1, tags: vec![place(*id, *ratio), Tag::ShowFrame] })));
    let links: Vec<(u16, &str)> = shown.iter().enumerate().map(|(k, (c, ..))| (100 + k as u16, c.as_str())).collect();
    let swf = movie(&sources, tags, &links);
    let ours: Vec<image::RgbaImage> = {
        let buf = decompress_swf(&swf[..]).unwrap();
        let (read, code) = (parse_swf(&buf).unwrap(), abcs_of(&swf));
        shown.iter().map(|(c, ..)| {
            let f = render_def(&read, &code, &ClipDef::of(c)).unwrap_or_else(|e| panic!("{c}: {e}"));
            let mut whole = image::RgbaImage::new(64, 64);
            image::imageops::replace(&mut whole, &f.pictures[0], f.origin.0 as i64, f.origin.1 as i64);
            whole
        }).collect()
    };
    let said = told(swf);
    let theirs: std::collections::BTreeMap<&str, Vec<[u8; 4]>> = said.split(';').map(|f| f.split_once('=').unwrap())
        .map(|(k, v)| (&k[1..], v.trim_matches('"').split(',').map(|n| { let [a, r, g, b] = n.parse::<u32>().unwrap_or_else(|_| panic!("{k}: {n}")).to_be_bytes(); [r, g, b, a] }).collect())).collect();
    let mut wrong = vec![];
    for ((name, ..), ours) in shown.iter().zip(&ours) {
        let (mut looked, mut off) = (0, vec![]);
        for (at, want) in theirs[name.as_str()].iter().enumerate() {
            let (x, y) = (at as u32 % 32 * 2, at as u32 / 32 * 2);
            let got = ours.get_pixel(x, y).0;
            // (the two smooth an edge each in its own way: a pixel beside one is left out. and the player's
            // gradients are up to half a pixel off ours, which the steepest here turns into 15 of 255)
            let beside = (-2i64..=2).flat_map(|i| (-2i64..=2).map(move |j| (x as i64 + i, y as i64 + j))).filter(|(x, y)| (0..64).contains(x) && (0..64).contains(y))
                .any(|(i, j)| { let p = ours.get_pixel(i as u32, j as u32).0; p[3] != got[3] || (0..3).any(|c| p[c].abs_diff(got[c]) > 60) });
            if beside || !matches!(want[3], 0 | 255) { continue }
            looked += 1;
            if (0..4).any(|c| got[c].abs_diff(want[c]) > if name.starts_with("Linear") || name.starts_with("Radial") { 16 } else { 8 }) { off.push(format!("{x}, {y}: {got:?}, not {want:?}")); }
        }
        if looked < 500 { wrong.push(format!("{name}: only {looked} pixels to look at")); }
        if !off.is_empty() { wrong.push(format!("{name}: {} of {looked} pixels: {}", off.len(), off[..off.len().min(4)].join("; "))); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

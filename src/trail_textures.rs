//! images of the user's own that a trail is wrapped in. each is a png in `library/sprites/trails`, known by its name
//! there. Fraymakers draws one as `SLICES` pictures of an entity of the same name, cut from it here and cut again when it
//! changes; an SSF2 package takes it whole as it is published.

use crate::trail_view::staged::Plan;
use image::{imageops::FilterType, RgbaImage};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// as `IMAGE_SLICES` in Trail.hx
const SLICES: u32 = 16;
/// the most of a texture that is used, and the least it is drawn at (a smaller one is made bigger, so it stays crisp)
const MOST: (u32, u32) = (1024, 256);
const LEAST: u32 = 256;
/// how big the drawer takes a slice to be, as `PIECE_LENGTH` in Trail.hx
const PIECE: f64 = 64.0;
pub const FOLDER: &str = "library/sprites/trails";
/// the texture `SWORD_TRAIL_TEXTURE` starts with, and the sample to draw over
pub const FIRE: &str = "trail_fire";

/// and the one a lunge's starts with: a round front, and flames on both sides
const LUNGE: &str = "trail_fire_lunge";
/// and the one a sword pushed straight out starts with: a leaf of fire that comes to a point
const DIRECT: &str = "trail_fire_direct";
const OURS: [&str; 3] = [FIRE, LUNGE, DIRECT];

fn built_in(name: &str) -> Option<&'static [u8]> { OURS.contains(&name).then(|| crate::plugins::file(&format!("trail/fraymakers/sprites/trails/{name}.png"))).flatten() }
pub fn fire() -> &'static [u8] { crate::plugins::file("trail/fraymakers/sprites/trails/trail_fire.png").unwrap_or_default() }

/// a texture as it is drawn: no bigger than it needs to be, its width a whole number of slices, and what is clear given
/// the colour of what is beside it, so no edge picks up a dark line
pub fn read(png: &[u8]) -> Result<RgbaImage, String> {
    let img = image::load_from_memory(png).map_err(|e| format!("the texture could not be read: {e}"))?.to_rgba8();
    let (w, h) = img.dimensions();
    if !img.pixels().any(|p| p[3] > 0) { return Err("the texture is empty".into()); }
    let up = if w < LEAST { LEAST.div_ceil(w).min((MOST.1 / h).max(1)) } else { 1 };
    let to = ((w * up).min(MOST.0).max(SLICES).next_multiple_of(SLICES), (h * up).min(MOST.1));
    // (made bigger by whole pixels, smaller smoothly)
    let mut out = if to == (w, h) { img } else if to.0 < w || to.1 < h { smaller(&img, to) } else { image::imageops::resize(&img, to.0, to.1, FilterType::Nearest) };
    for _ in 0..3 {
        let was = out.clone();
        for (x, y, p) in out.enumerate_pixels_mut().filter(|(_, _, p)| p[3] == 0 && p.0[..3] == [0; 3]) {
            let beside = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)].iter().filter_map(|(dx, dy)| was.get_pixel_checked(x.checked_add_signed(*dx)?, y.checked_add_signed(*dy)?)).find(|q| q[3] > 0 || q.0[..3] != [0; 3]);
            if let Some(q) = beside { p.0 = [q[0], q[1], q[2], 0]; }
        }
    }
    Ok(out)
}

/// shrunk with each pixel counting for as much as it shows, so what is clear darkens nothing beside it
fn smaller(img: &RgbaImage, to: (u32, u32)) -> RgbaImage {
    let seen = image::Rgba32FImage::from_fn(img.width(), img.height(), |x, y| { let p = img.get_pixel(x, y).0.map(|v| f32::from(v) / 255.0); let a = p[3]; image::Rgba([p[0] * a, p[1] * a, p[2] * a, a]) });
    let small = image::imageops::resize(&seen, to.0, to.1, FilterType::Triangle);
    RgbaImage::from_fn(to.0, to.1, |x, y| { let p = small.get_pixel(x, y).0; let a = (p[3] * 255.0).round() as u8; if a == 0 { image::Rgba([0; 4]) } else { let own = |v: f32| (v / p[3] * 255.0).round() as u8; image::Rgba([own(p[0]), own(p[1]), own(p[2]), a]) } })
}

/// its slices, from the sword to the tail
pub fn slices(img: &RgbaImage) -> Vec<RgbaImage> {
    let wide = img.width() / SLICES;
    (0..SLICES).map(|i| image::imageops::crop_imm(img, img.width() - (i + 1) * wide, 0, wide, img.height()).to_image()).collect()
}

/// the colour most of it is, the strong ones counting for more: what a trail's `color` is measured from
pub fn color(img: &RgbaImage) -> u32 {
    let mut bins = std::collections::BTreeMap::<[u8; 3], [f64; 4]>::new();
    for p in img.pixels() {
        let (most, least) = (p.0[..3].iter().max().copied().unwrap_or(0) as f64, p.0[..3].iter().min().copied().unwrap_or(0) as f64);
        let weight = p[3] as f64 * (0.1 + most - least);
        let bin = bins.entry([p[0] >> 5, p[1] >> 5, p[2] >> 5]).or_default();
        for (at, v) in [p[0] as f64, p[1] as f64, p[2] as f64, 1.0].iter().enumerate() { bin[at] += v * weight; }
    }
    let Some(b) = bins.values().max_by(|a, b| a[3].total_cmp(&b[3])).filter(|b| b[3] > 0.0) else { return 0xFFFFFF };
    (0..3).fold(0, |c, i| c << 8 | (b[i] / b[3]).round() as u32)
}

pub fn png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn digest(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn beside(p: &Path) -> PathBuf { PathBuf::from(format!("{}.meta", p.display())) }
fn read_json(p: &Path) -> Option<Value> { serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok() }

fn meta(guid: &str, cut: Option<&str>) -> Value {
    let mut m = json!({ "export": false, "guid": guid, "id": "", "pluginMetadata": {}, "plugins": [], "tags": [], "version": 2 });
    if let Some(c) = cut { m["pluginMetadata"][crate::native_project::NOTES] = json!({ "cut": c }); }
    m
}

/// a texture's files in the library: the png, and for Fraymakers (`cut`) its slices and the entity that holds them
fn files(lib: &Path, name: &str, bytes: &[u8], cut: bool, guid: &dyn Fn(&str) -> String, plan: &mut Plan) -> Result<(), String> {
    let img = read(bytes)?;
    // (each part keeps the one id it is first given: its files and its entity name each other by them)
    let given = std::cell::RefCell::new(std::collections::HashMap::<String, String>::new());
    let guid = |part: &str| given.borrow_mut().entry(part.to_string()).or_insert_with(|| guid(part)).clone();
    let at = lib.join(format!("sprites/trails/{name}.png"));
    plan.write(&at, bytes);
    plan.write_json(beside(&at), &meta(&guid("png"), cut.then(|| digest(bytes)).as_deref()))?;
    if !cut { return Ok(()); }
    for (i, slice) in slices(&img).iter().enumerate() {
        let file = lib.join(format!("sprites/trails/cut/{name}_{i}.png"));
        plan.write(&file, png(slice)?);
        plan.write_json(beside(&file), &meta(&guid(&format!("picture{i}")), None))?;
    }
    plan.write_json(lib.join(format!("entities/{name}.entity")), &entity(name, &img, &guid)?)
}

/// the entity Fraymakers draws a texture from: a frame a slice
pub fn entity(name: &str, img: &RgbaImage, guid: &dyn Fn(&str) -> String) -> Result<Value, String> {
    let kit = crate::plugins::file("trail/fraymakers/entities/trail_pieces.entity").ok_or("the trail's pieces are not built in")?;
    let mut entity: Value = serde_json::from_slice(kit).map_err(|e| e.to_string())?;
    entity["id"] = json!(name);
    entity["guid"] = json!(guid("entity"));
    let id = |part: &str, i: u32| guid(&format!("{part}{i}"));
    entity["symbols"] = (0..SLICES).map(|i| json!({ "$id": id("symbol", i), "alpha": 1, "imageAsset": id("picture", i), "pivotX": 0, "pivotY": 0, "pluginMetadata": {}, "rotation": 0,
        "scaleX": PIECE / (img.width() / SLICES) as f64, "scaleY": PIECE / img.height() as f64, "type": "IMAGE", "x": 0, "y": 0 })).collect();
    entity["keyframes"] = (0..SLICES).map(|i| json!({ "$id": id("keyframe", i), "length": 1, "pluginMetadata": {}, "symbol": id("symbol", i), "tweenType": "LINEAR", "tweened": false, "type": "IMAGE" })).collect();
    entity["layers"] = json!([{ "$id": guid("layer"), "hidden": false, "keyframes": (0..SLICES).map(|i| id("keyframe", i)).collect::<Vec<_>>(), "locked": false, "name": "Image", "pluginMetadata": {}, "type": "IMAGE" }]);
    entity["animations"] = json!([{ "$id": guid("animation"), "layers": [guid("layer")], "name": "slices", "pluginMetadata": {} }]);
    Ok(entity)
}

/// the picture at `from` made a texture of the project's. the name it got
pub fn add(dir: &Path, from: &Path, ids: &HashSet<String>, plan: &mut Plan) -> Result<String, String> {
    let bytes = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("{} could not be read: {e}", from.display()))?;
    // (kept as a png whatever it came as)
    let bytes = if image::guess_format(&bytes).is_ok_and(|f| f == image::ImageFormat::Png) { bytes } else { png(&img.to_rgba8())? };
    let own: String = from.file_stem().unwrap_or_default().to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let base = match own.trim_matches('_') { "" => "texture".to_string(), b if b.starts_with(|c: char| c.is_ascii_digit()) => format!("texture_{b}"), b => b.to_string() };
    let lib = dir.join("library");
    let taken = |n: &str| ids.contains(n) || built_in(n).is_some() || ["sprites/trails", "entities"].iter().zip(["png", "entity"]).any(|(d, e)| lib.join(d).join(format!("{n}.{e}")).exists());
    let name = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}_{n}"))).find(|n| !taken(n)).unwrap_or(base);
    let cut = crate::native_project::require(dir, "trailKit").is_ok();
    files(&lib, &name, &bytes, cut, &|part| crate::trail_view::fresh_guid(&format!("{name}/{part}")), plan)?;
    Ok(name)
}

/// the textures called `names` that are the project's own, put under the same names in another project, one just made
pub fn carry(from: &Path, to: &Path, names: &[String]) -> Result<(), String> {
    let mut plan = Plan::default();
    for (name, png) in all(from).into_iter().filter(|(n, _)| names.contains(n) || built_in(n).is_some()) {
        let bytes = std::fs::read(&png).map_err(|e| format!("{}: {e}", png.display()))?;
        // (the kit's own is there already. one painted over is the project's)
        if all(to).iter().any(|(n, p)| *n == name && std::fs::read(p).is_ok_and(|b| b == bytes)) { continue }
        let cut = crate::native_project::require(to, "trailKit").is_ok();
        files(&to.join("library"), &name, &bytes, cut, &|part| crate::trail_view::fresh_guid(&format!("{name}/{part}")), &mut plan)?;
    }
    plan.commit(to, "Add Trail Textures")?;
    // (a project just made has nothing to undo)
    let _ = std::fs::remove_dir_all(to.join(crate::trail_view::staged::TRASH));
    Ok(())
}

/// the project's textures, by name: the pngs in its folder for them
pub fn all(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(dir.join(FOLDER)).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_string(), p.clone()))).filter(|(n, _)| !n.starts_with('.')).collect();
    out.sort();
    out
}

/// the pixels of the texture called `name`: the project's own, else the one built in
pub fn bytes(dir: &Path, name: &str) -> Option<Vec<u8>> {
    all(dir).into_iter().find(|(n, _)| n == name).and_then(|(_, p)| std::fs::read(p).ok()).or_else(|| built_in(name).map(<[u8]>::to_vec))
}

/// slices the textures again whose png was changed since they were cut. whether any was
pub fn refresh(dir: &Path) -> Result<bool, String> {
    let mut plan = Plan::default();
    let mut any = false;
    for (name, path) in all(dir) {
        let Some(mut noted) = read_json(&beside(&path)) else { continue };
        let Some(cut) = noted["pluginMetadata"][crate::native_project::NOTES]["cut"].as_str().map(str::to_string) else { continue };
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let now = digest(&bytes);
        if now == cut { continue; }
        let entity_at = dir.join(format!("library/entities/{name}.entity"));
        let Some(mut entity) = read_json(&entity_at) else { continue };
        let img = read(&bytes).map_err(|e| format!("{name}.png: {e}"))?;
        let cuts = slices(&img);
        let file = |i: usize| dir.join(format!("{FOLDER}/cut/{name}_{i}.png"));
        // (each is known by its .meta: one moved or renamed is left as it is)
        if (0..cuts.len()).any(|i| !beside(&file(i)).exists()) { continue; }
        for (i, slice) in cuts.iter().enumerate() { plan.write(file(i), png(slice)?); }
        for s in entity["symbols"].as_array_mut().into_iter().flatten() {
            s["scaleX"] = json!(PIECE / cuts[0].width() as f64);
            s["scaleY"] = json!(PIECE / cuts[0].height() as f64);
        }
        plan.write_json(&entity_at, &entity)?;
        noted["pluginMetadata"][crate::native_project::NOTES]["cut"] = json!(now);
        plan.write_json(beside(&path), &noted)?;
        any = true;
    }
    if any { plan.commit(dir, "Cut Trail Textures")?; }
    Ok(any)
}

/// what the page shows of them: `{ name: { color, picture, own } }`, the built-in one too
pub fn shown(dir: &Path) -> Value {
    use base64::Engine;
    let mut out = serde_json::Map::new();
    // (Fraymakers draws one by its slices: a png put in the folder by hand has none)
    let sliced = |n: &str| crate::native_project::require(dir, "trailKit").is_err() || dir.join(format!("library/entities/{n}.entity")).is_file();
    let own = all(dir).into_iter().filter(|(n, _)| sliced(n)).filter_map(|(n, p)| Some((n, std::fs::read(p).ok()?, true)));
    for (name, bytes, own) in OURS.into_iter().filter(|n| *n == FIRE || sliced(n)).filter_map(|n| Some((n.to_string(), built_in(n)?.to_vec(), false))).chain(own) {
        let Ok(img) = read(&bytes) else { continue };
        out.insert(name, json!({ "color": color(&img), "own": own, "picture": format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)) }));
    }
    Value::Object(out)
}

/// the names of the textures some of the list's text asks for
pub fn asked(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (at, word) in text.match_indices("texture") {
        let rest = text[at + word.len()..].trim_start_matches(['"', '\'']).trim_start();
        let Some(rest) = rest.strip_prefix(':').map(str::trim_start) else { continue };
        let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else { continue };
        if let Some(end) = rest[1..].find(quote) {
            let name = &rest[1..1 + end];
            if !name.is_empty() && !out.iter().any(|o| o == name) { out.push(name.to_string()); }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32) -> Vec<u8> { png(&RgbaImage::from_fn(w, h, |x, y| image::Rgba(if y < h / 2 { [(x * 255 / w) as u8, 40, 200, 255] } else { [0, 0, 0, 0] }))).unwrap() }

    /// the kit's own textures are cut as any other is. `PEPTIDE_RECORD_TRAIL=1` cuts them again and fails: the run after
    /// it checks
    #[test]
    fn the_fire_is_cut_as_ours_are() {
        let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/trail/fraymakers");
        let recording = std::env::var("PEPTIDE_RECORD_TRAIL").is_ok_and(|v| v == "1");
        for name in OURS {
            let guid = |part: &str| {
                use sha2::Digest;
                let h: String = sha2::Sha256::digest(format!("peptide/{name}/{part}")).iter().map(|b| format!("{b:02x}")).collect();
                format!("{}-{}-5{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..32])
            };
            let source = std::fs::read(kit.join(format!("sprites/trails/{name}.png"))).unwrap();
            let mut plan = Plan::default();
            files(&kit, name, &source, true, &guid, &mut plan).unwrap();
            let mut made = vec![kit.join(format!("entities/{name}.entity")), beside(&kit.join(format!("sprites/trails/{name}.png")))];
            made.extend((0..SLICES).map(|i| kit.join(format!("sprites/trails/cut/{name}_{i}.png"))).flat_map(|p| [beside(&p), p]));
            for file in made {
                let want = plan.planned(&file).unwrap();
                if recording {
                    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                    std::fs::write(&file, want).unwrap();
                    continue;
                }
                let have = std::fs::read(&file).unwrap_or_default();
                let same = if file.extension().is_some_and(|e| e == "png") { image::load_from_memory(&have).ok().map(|i| i.to_rgba8()) == image::load_from_memory(want).ok().map(|i| i.to_rgba8()) }
                    else { String::from_utf8_lossy(&have).replace("\r\n", "\n").as_bytes() == want };
                assert!(same, "{} is not as it would be cut now", file.display());
            }
        }
        assert!(!recording, "cut again: run it once more without PEPTIDE_RECORD_TRAIL");
    }

    #[test]
    fn any_picture_is_sized_to_be_cut() {
        for (w, h, to) in [(512, 128, (512, 128)), (64, 16, (256, 64)), (3000, 900, (1024, 256)), (500, 100, (512, 100)), (5, 200, (16, 200))] {
            let img = read(&picture(w, h)).unwrap();
            assert_eq!(img.dimensions(), to, "{w}x{h}");
            assert_eq!(slices(&img).len(), SLICES as usize);
        }
        // the first slice is the sword's end, the right edge
        let img = read(&picture(512, 128)).unwrap();
        assert_eq!(slices(&img)[0].get_pixel(31, 0), img.get_pixel(511, 0));
        // what is clear has the colour of what it is beside, and stays clear
        assert_eq!(img.get_pixel(300, 64)[3], 0);
        assert_ne!(img.get_pixel(300, 64).0[..3], [0, 0, 0]);
        assert!(read(&png(&RgbaImage::new(8, 8)).unwrap()).is_err());
    }

    #[test]
    fn the_colour_is_the_one_most_of_it_is() {
        let c = color(&read(fire()).unwrap());
        assert!((c >> 16) > 0xE0 && (c & 255) < 0x60, "{c:06X}");
        let grey = RgbaImage::from_pixel(16, 16, image::Rgba([200, 200, 200, 255]));
        assert_eq!(color(&grey), 0xC8C8C8);
    }

    #[test]
    fn textures_asked_for_are_found_wherever_they_are_written() {
        assert_eq!(asked("{ mode: \"X\", texture: \"ice\" } { name: \"A\", recipe: { \"texture\": 'fire' , textures: 2, texture: \"ice\", texture: \"\" } }"), ["ice", "fire"]);
        // (a name can have the word in it, or be it)
        assert_eq!(asked("{ texture: \"my_texture\", size: 1 } { texture: \"texture_1\" } { texture: \"texture\" }"), ["my_texture", "texture_1", "texture"]);
    }

    #[test]
    fn a_bright_edge_stays_bright_when_it_is_shrunk() {
        let big = RgbaImage::from_fn(1500, 300, |_, y| image::Rgba(if y < 151 { [250, 200, 30, 255] } else { [0; 4] }));
        for p in read(&png(&big).unwrap()).unwrap().pixels().filter(|p| p[3] > 0) { assert!(p[0].abs_diff(250) < 3 && p[1].abs_diff(200) < 3, "{p:?}"); }
    }

    #[test]
    fn a_changed_texture_is_cut_again() {
        let dir = std::env::temp_dir().join(format!("peptide-texture-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library")).unwrap();
        let from = dir.join("9 my art!.png");
        std::fs::write(&from, picture(512, 128)).unwrap();
        let mut plan = Plan::default();
        let name = add(&dir, &from, &HashSet::new(), &mut plan).unwrap();
        assert_eq!(name, "texture_9_my_art");
        plan.commit(&dir, "Add Texture").unwrap();
        assert_eq!(refresh(&dir), Ok(false));
        // every part its entity names is there
        let e = read_json(&dir.join("library/entities/texture_9_my_art.entity")).unwrap();
        let has = |list: &str, id: &Value| e[list].as_array().unwrap().iter().any(|x| x["$id"] == *id);
        assert!(has("layers", &e["animations"][0]["layers"][0]));
        assert!(e["layers"][0]["keyframes"].as_array().unwrap().iter().all(|k| has("keyframes", k)));
        assert!(e["keyframes"].as_array().unwrap().iter().all(|k| has("symbols", &k["symbol"])));
        for i in 0..SLICES as usize { assert_eq!(e["symbols"][i]["imageAsset"], read_json(&dir.join(FOLDER).join(format!("cut/texture_9_my_art_{i}.png.meta"))).unwrap()["guid"]); }
        let cut = dir.join(FOLDER).join("cut/texture_9_my_art_3.png");
        let was = (std::fs::read(&cut).unwrap(), std::fs::read(beside(&cut)).unwrap());
        std::fs::write(dir.join(FOLDER).join("texture_9_my_art.png"), picture(256, 64)).unwrap();
        assert_eq!(refresh(&dir), Ok(true));
        assert_eq!(refresh(&dir), Ok(false));
        assert!(std::fs::read(&cut).unwrap() != was.0 && std::fs::read(beside(&cut)).unwrap() == was.1);
        let entity = read_json(&dir.join("library/entities/texture_9_my_art.entity")).unwrap();
        assert_eq!(entity["symbols"][0]["scaleX"], 4.0);
        // a second of the same name is given another
        assert_eq!(add(&dir, &from, &HashSet::new(), &mut Plan::default()).unwrap(), "texture_9_my_art_2");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

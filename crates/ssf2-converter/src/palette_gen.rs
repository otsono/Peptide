/// Palette generation for Fraymakers costumes.
///
/// Two modes:
/// 1. **Real SSF2 data** (preferred): loads costume data extracted from misc.ssf via
///    the `extract_costumes` binary. Each SSF2 costume has `colors` (source palette, same for all
///    costumes) and `replacements` (what those colors become). These map directly to
///    Fraymakers palette color slots + maps.
///
/// 2. **Fallback k-means**: when no misc.ssf data is available, samples idle sprites,
///    quantizes to PALETTE_SIZE colors, and generates hue-shifted alt costumes.

use image::{GenericImageView, ImageBuffer, Rgba};
use serde_json::{json, Value};
use std::path::Path;
use std::fs;

const PALETTE_SIZE: usize = 32;
const KMEANS_ITER:  usize = 30;

// ─── UUID helper ──────────────────────────────────────────────────────────────

fn det_uuid(seed: &str) -> String {
    crate::uuid_gen::det_uuid(seed)
}

// ─── Result ───────────────────────────────────────────────────────────────────

pub struct PaletteResult {
    pub palettes_json:      String,
    pub palettes_meta_json: String,
    pub preview_png:        Vec<u8>,
    pub preview_meta_json:  String,
    pub collection_guid:    String,
    pub base_map_id:        String,
    /// the colours of the bigger art (the portrait) that swap apart from the in-match art's, each
    /// with the key colour its slot is given: `(its colour, the key)`, RGB. the portrait is drawn
    /// in the keys so the one palette swaps both as the game does
    pub portrait_keys:      Vec<(u32, u32)>,
}

/// the portrait slots of the palettes made while recording: each slot's id, and the colour of the
/// portrait it stands for (RGB), and each palettes file's guid with the fighter it was made for.
/// `native_project` keeps them to write an edit back to the right list of the right fighter.
use std::collections::BTreeMap;
type Slots = (BTreeMap<String, u32>, BTreeMap<String, String>);
static PORTRAIT_SLOTS: std::sync::Mutex<Option<Slots>> = std::sync::Mutex::new(None);

/// recording portrait slots until dropped
pub struct PortraitGuard;
impl Drop for PortraitGuard {
    fn drop(&mut self) { if let Ok(mut s) = PORTRAIT_SLOTS.lock() { *s = None; } }
}
pub fn record_portrait_slots() -> PortraitGuard {
    if let Ok(mut s) = PORTRAIT_SLOTS.lock() { *s = Some(Default::default()); }
    PortraitGuard
}
pub fn take_portrait_slots() -> Slots {
    PORTRAIT_SLOTS.lock().ok().and_then(|mut s| s.as_mut().map(std::mem::take)).unwrap_or_default()
}

// ─── SSF2 costume data (from extract_costumes binary output) ────────────────
//
// Same shape and meaning as the costume payload `abc_parser` decodes straight
// from the misc.ssf bytecode, so we reuse that one canonical type instead of
// defining a parallel struct here.
pub use crate::abc_parser::CostumeData as Ssf2Costume;

/// the fighter a costume table files `char_name`'s costumes under: the name as it is, else the one
/// that differs from it only in case or spaces
pub fn costume_key<'a>(keys: impl Iterator<Item = &'a String> + Clone, char_name: &str) -> Option<String> {
    let plain = |s: &str| s.replace(' ', "").to_lowercase();
    keys.clone().find(|k| *k == char_name).or_else(|| keys.clone().find(|k| plain(k) == plain(char_name))).cloned()
}

/// Load costume data for a character from ssf2_costumes.json.
/// Returns None if the file doesn't exist or the character isn't found.
pub fn load_ssf2_costumes(json_path: &Path, char_name: &str) -> Option<Vec<Ssf2Costume>> {
    let raw = fs::read_to_string(json_path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let key = costume_key(v.as_object()?.keys(), char_name)?;
    let arr = v.get(&key)?.as_array()?;

    let costumes = arr.iter().filter_map(|entry| {
        let name = entry.get("name").and_then(|n| n.as_str())?.to_string();
        let colors: Vec<u32> = entry.get("colors")?.as_array()?
            .iter().filter_map(|c| c.as_u64().map(|n| n as u32)).collect();
        let replacements: Vec<u32> = entry.get("replacements")?.as_array()?
            .iter().filter_map(|c| c.as_u64().map(|n| n as u32)).collect();
        let adjust: BTreeMap<String, f64> = entry.get("adjust").and_then(|a| serde_json::from_value(a.clone()).ok()).unwrap_or_default();
        if colors.len() != replacements.len() || (colors.is_empty() && adjust.is_empty()) { return None; }
        let team = entry.get("team").and_then(|t| t.as_bool()).unwrap_or(false);
        let list = |k: &str| -> Vec<u32> { entry.get(k).and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|c| c.as_u64().map(|n| n as u32)).collect()).unwrap_or_default() };
        let (pa_colors, pa_replacements) = (list("pa_colors"), list("pa_replacements"));
        let (pa_colors, pa_replacements) = if pa_colors.len() == pa_replacements.len() { (pa_colors, pa_replacements) } else { (vec![], vec![]) };
        Some(Ssf2Costume { name, colors, replacements, team, pa_colors, pa_replacements, adjust })
    }).collect::<Vec<_>>();

    if costumes.is_empty() { None } else { Some(costumes) }
}

fn argb_to_fm_hex(argb: u32) -> String {
    // SSF2 stores ARGB as 0xAARRGGBB
    // Fraymakers uses "0xFFRRGGBB" format
    let r = (argb >> 16) & 0xFF;
    let g = (argb >>  8) & 0xFF;
    let b =  argb        & 0xFF;
    format!("0xFF{:02X}{:02X}{:02X}", r, g, b)
}

// ─── Real SSF2 data path ──────────────────────────────────────────────────────

fn build_from_ssf2(
    char_id:   &str,
    char_name: &str,
    costumes:  &[Ssf2Costume],
) -> anyhow::Result<PaletteResult> {

    // Use the base costume's source colors as palette slots.
    // SSF2's `colors` array is identical across all costumes — it's the base sprite palette.
    let base = costumes.iter().find(|c| c.name == "Default")
        .or_else(|| costumes.first())
        .ok_or_else(|| anyhow::anyhow!("no costumes"))?;

    let slot_count = base.colors.len();
    log::info!("palette_gen (ssf2): {} color slots, {} costumes", slot_count, costumes.len());

    // Color slot declarations
    let mut color_slots: Vec<Value> = base.colors.iter().enumerate().map(|(i, &argb)| {
        let slot_id = det_uuid(&format!("{}::palette_color_{}", char_id, i));
        json!({
            "$id": slot_id,
            "color": argb_to_fm_hex(argb),
            "name": format!("color_{:02}", i),
            "pluginMetadata": {}
        })
    }).collect();

    // Build a map for each costume. The "Default" costume is forced to the front of
    // the exported list (Fraymakers shows the first map as the character's default);
    // a stable sort keeps every other costume in its original relative order.
    let mut ordered: Vec<&Ssf2Costume> = costumes.iter().collect();
    ordered.sort_by_key(|c| c.name != "Default");

    let mut maps: Vec<Value> = Vec::new();
    let base_map_id = det_uuid(&format!("{}::palette_map_base", char_id));

    // the portrait's colours that the in-match slots cannot stand for: one the in-match art does
    // not have, or one some costume swaps differently in the portrait than in the match. each gets
    // a slot of its own, keyed by a colour a shade off that no slot has.
    let rgb = |c: u32| c & 0xFF_FFFF;
    let worn = |c: &Ssf2Costume, art: u32| -> Option<u32> { c.colors.iter().position(|x| rgb(*x) == art).and_then(|i| c.replacements.get(i).copied()) };
    let pa_worn = |c: &Ssf2Costume, k: usize| -> u32 { c.pa_replacements.get(k).copied().unwrap_or(base.pa_colors[k]) };
    let mut taken: std::collections::BTreeSet<u32> = base.colors.iter().chain(&base.pa_colors).map(|c| rgb(*c)).collect();
    let mut portrait: Vec<(usize, u32, u32)> = Vec::new(); // (index in the portrait list, its colour, key)
    for (k, &pc) in base.pa_colors.iter().enumerate() {
        let pc = rgb(pc);
        let apart = !base.colors.iter().any(|c| rgb(*c) == pc)
            || costumes.iter().any(|c| worn(c, pc).map(rgb) != Some(rgb(pa_worn(c, k))));
        if !apart || portrait.iter().any(|p| p.1 == pc) { continue }
        let key = (1..=255u32).flat_map(|d| [pc ^ d, pc ^ (d << 8)]).find(|c| !taken.contains(c)).unwrap_or(pc);
        taken.insert(key);
        portrait.push((k, pc, key));
    }
    for (n, (_, _, key)) in portrait.iter().enumerate() {
        let slot_id = det_uuid(&format!("{}::palette_portrait_color_{}", char_id, n));
        if let Ok(mut s) = PORTRAIT_SLOTS.lock() { if let Some(m) = s.as_mut() { m.0.insert(slot_id.clone(), portrait[n].1); } }
        color_slots.push(json!({ "$id": slot_id, "color": argb_to_fm_hex(*key), "name": format!("portrait_{:02}", n), "pluginMetadata": {} }));
    }

    for (ci, costume) in ordered.iter().enumerate() {
        let is_base = costume.name == "Default" || (ci == 0 && ordered.iter().all(|c| c.name != "Default"));
        let map_id = if is_base {
            base_map_id.clone()
        } else {
            det_uuid(&format!("{}::palette_map_{}", char_id, ci))
        };

        // Map slot[i] → replacement[i] for this costume
        let map_colors: Vec<Value> = base.colors.iter().enumerate().map(|(i, _)| {
            let slot_id = det_uuid(&format!("{}::palette_color_{}", char_id, i));
            // Use this costume's replacement; fall back to base color if out of range
            let target = costume.replacements.get(i)
                .copied()
                .unwrap_or(base.colors[i]);
            json!({ "paletteColorId": slot_id, "targetColor": argb_to_fm_hex(target) })
        }).chain(portrait.iter().enumerate().map(|(n, (k, _, _))| {
            let slot_id = det_uuid(&format!("{}::palette_portrait_color_{}", char_id, n));
            json!({ "paletteColorId": slot_id, "targetColor": argb_to_fm_hex(pa_worn(costume, *k)) })
        })).collect();

        maps.push(json!({
            "$id": map_id,
            "colors": map_colors,
            "name": costume.name,
            "pluginMetadata": {
                "com.fraymakers.FraymakersMetadata": { "isBase": is_base }
            }
        }));
    }

    // Build preview PNG: slot_count × 1, one pixel per color slot
    let preview_img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(slot_count as u32, 1, |x, _| {
        let argb = base.colors[x as usize];
        let r = ((argb >> 16) & 0xFF) as u8;
        let g = ((argb >>  8) & 0xFF) as u8;
        let b =  (argb        & 0xFF) as u8;
        Rgba([r, g, b, 255])
    });
    let mut preview_png = Vec::new();
    preview_img.write_to(&mut std::io::Cursor::new(&mut preview_png), image::ImageFormat::Png)?;

    let mut out = build_output(char_id, char_name, color_slots, maps, preview_png, &base_map_id)?;
    out.portrait_keys = portrait.iter().map(|(_, c, k)| (*c, *k)).collect();
    Ok(out)
}

// ─── K-means fallback path ────────────────────────────────────────────────────

/// how many colours a costume of settings is worked into: near the most a costume swaps anywhere, and
/// enough that a fighter reads as drawn
const SWAPPED: usize = 192;

fn dist_sq(a: &[u8; 3], b: &[u8; 3]) -> u32 {
    let dr = a[0] as i32 - b[0] as i32;
    let dg = a[1] as i32 - b[1] as i32;
    let db = a[2] as i32 - b[2] as i32;
    (dr*dr + dg*dg + db*db) as u32
}

fn nearest(rgb: &[u8; 3], palette: &[[u8; 3]]) -> usize {
    palette.iter().enumerate()
        .min_by_key(|(_, c)| dist_sq(rgb, c))
        .map(|(i, _)| i).unwrap_or(0)
}

fn kmeans(samples: &[[u8; 3]], k: usize) -> Vec<[u8; 3]> {
    if samples.is_empty() { return vec![[128u8; 3]; k]; }
    let step = (samples.len() / k).max(1);
    let mut centroids: Vec<[u8; 3]> = (0..k)
        .map(|i| samples[(i * step).min(samples.len()-1)]).collect();
    for _ in 0..KMEANS_ITER {
        let mut sums   = vec![[0u64; 3]; k];
        let mut counts = vec![0u64; k];
        for s in samples {
            let idx = nearest(s, &centroids);
            sums[idx][0] += s[0] as u64; sums[idx][1] += s[1] as u64; sums[idx][2] += s[2] as u64;
            counts[idx] += 1;
        }
        let mut changed = false;
        for i in 0..k {
            if counts[i] > 0 {
                let nc = [(sums[i][0]/counts[i]) as u8, (sums[i][1]/counts[i]) as u8, (sums[i][2]/counts[i]) as u8];
                if nc != centroids[i] { changed = true; }
                centroids[i] = nc;
            }
        }
        if !changed { break; }
    }
    centroids.sort_by_key(|c| (c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114) / 1000);
    centroids
}

/// hue in degrees, saturation and value of an ARGB colour
pub(crate) fn hsv(argb: u32) -> (f32, f32, f32) {
    let (r, g, b) = (((argb >> 16) & 255) as f32 / 255.0, ((argb >> 8) & 255) as f32 / 255.0, (argb & 255) as f32 / 255.0);
    let max = r.max(g).max(b); let delta = max - r.min(g).min(b);
    let h = if delta < 0.001 { 0.0 }
        else if (max - r).abs() < 0.001 { 60.0 * (((g - b) / delta) % 6.0) }
        else if (max - g).abs() < 0.001 { 60.0 * ((b - r) / delta + 2.0) }
        else { 60.0 * ((r - g) / delta + 4.0) };
    ((h % 360.0 + 360.0) % 360.0, if max < 0.001 { 0.0 } else { delta / max }, max)
}

/// The colour pulled to a tint: the tint's hue, saturation halfway to the tint's, its own
/// brightness and alpha. Shading survives because brightness does.
pub(crate) fn tint(argb: u32, hue: f32, sat: f32) -> u32 {
    let (_, s, v) = hsv(argb);
    let s = s + (sat - s) * 0.5;
    let c = v * s;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if hue < 60.0 { (c, x, 0.0) } else if hue < 120.0 { (x, c, 0.0) }
        else if hue < 180.0 { (0.0, c, x) } else if hue < 240.0 { (0.0, x, c) }
        else if hue < 300.0 { (x, 0.0, c) } else { (c, 0.0, x) };
    let ch = |f: f32| ((f + m) * 255.0).round() as u32;
    (argb & 0xFF00_0000) | (ch(r) << 16) | (ch(g) << 8) | ch(b)
}

fn rotate_hue(rgb: [u8; 3], deg: f32) -> [u8; 3] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b); let min = r.min(g).min(b); let delta = max - min;
    let h = if delta < 0.001 { 0.0 }
        else if (max - r).abs() < 0.001 { 60.0 * (((g - b) / delta) % 6.0) }
        else if (max - g).abs() < 0.001 { 60.0 * ((b - r) / delta + 2.0) }
        else { 60.0 * ((r - g) / delta + 4.0) };
    let h = ((h + deg) % 360.0 + 360.0) % 360.0;
    let s = if max < 0.001 { 0.0 } else { delta / max };
    let v = max; let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r2, g2, b2) = if h < 60.0 { (c,x,0.0) } else if h < 120.0 { (x,c,0.0) }
        else if h < 180.0 { (0.0,c,x) } else if h < 240.0 { (0.0,x,c) }
        else if h < 300.0 { (x,0.0,c) } else { (c,0.0,x) };
    [((r2+m)*255.0).round() as u8, ((g2+m)*255.0).round() as u8, ((b2+m)*255.0).round() as u8]
}

/// a colour (RGB) under a costume's colour settings: brightness, contrast, saturation and hue the way
/// Flash's own colour adjustment works them out, then the multipliers and offsets
pub fn adjusted(rgb: u32, settings: &BTreeMap<String, f64>) -> u32 {
    // (how much a contrast over nothing steepens, per point of it)
    const STEEPER: [f64; 101] = [0.0, 0.01, 0.02, 0.04, 0.05, 0.06, 0.07, 0.08, 0.1, 0.11, 0.12, 0.14, 0.15, 0.16, 0.17, 0.18, 0.2, 0.21, 0.22, 0.24,
        0.25, 0.27, 0.28, 0.3, 0.32, 0.34, 0.36, 0.38, 0.4, 0.42, 0.44, 0.46, 0.48, 0.5, 0.53, 0.56, 0.59, 0.62, 0.65, 0.68, 0.71, 0.74, 0.77, 0.8, 0.83,
        0.86, 0.89, 0.92, 0.95, 0.98, 1.0, 1.06, 1.12, 1.18, 1.24, 1.3, 1.36, 1.42, 1.48, 1.54, 1.6, 1.66, 1.72, 1.78, 1.84, 1.9, 1.96, 2.0, 2.12, 2.25,
        2.37, 2.5, 2.62, 2.75, 2.87, 3.0, 3.2, 3.4, 3.6, 3.8, 4.0, 4.3, 4.7, 4.9, 5.0, 5.5, 6.0, 6.5, 6.8, 7.0, 7.3, 7.5, 7.8, 8.0, 8.4, 8.7, 9.0, 9.4,
        9.6, 9.8, 10.0];
    let g = |k: &str, d: f64| settings.get(k).copied().unwrap_or(d);
    let (bright, con, sat, hue) = (g("brightness", 0.0), g("contrast", 0.0).clamp(-100.0, 100.0), g("saturation", 0.0), g("hue", 0.0).to_radians());
    let slope = if con > 0.0 { 1.0 + STEEPER[con as usize] } else { 1.0 + con / 100.0 };
    let sat = if sat > 0.0 { 1.0 + 3.0 * sat / 100.0 } else { 1.0 + sat / 100.0 };
    let c = [16u32, 8, 0].map(|s| (((rgb >> s) & 0xFF) as f64 + bright) * slope + 63.5 * (1.0 - slope));
    let grey = (1.0 - sat) * (0.3086 * c[0] + 0.6094 * c[1] + 0.082 * c[2]);
    let c = c.map(|v| v * sat + grey);
    let (cos, sin) = (hue.cos(), hue.sin());
    let luma = 0.213 * c[0] + 0.715 * c[1] + 0.072 * c[2];
    let turned = [-0.213 * c[0] - 0.715 * c[1] + 0.928 * c[2], 0.143 * c[0] + 0.14 * c[1] - 0.283 * c[2], -0.787 * c[0] + 0.715 * c[1] + 0.072 * c[2]];
    let mut out = 0u32;
    for (i, name) in ["red", "green", "blue"].iter().enumerate() {
        let v = (luma + (c[i] - luma) * cos + turned[i] * sin).clamp(0.0, 255.0).round();
        let v = (v * g(&format!("{name}Multiplier"), 1.0) + g(&format!("{name}Offset"), 0.0)).clamp(0.0, 255.0).round();
        out = (out << 8) | v as u32;
    }
    out
}

fn build_from_sprites(
    char_id:     &str,
    char_name:   &str,
    sprites_dir: &Path,
    settings:    &[Ssf2Costume],
) -> anyhow::Result<PaletteResult> {
    let all_pngs: Vec<_> = fs::read_dir(sprites_dir)?
        .filter_map(|e| e.ok()).map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "png").unwrap_or(false)).collect();

    let idle_pngs: Vec<_> = all_pngs.iter().filter(|p| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        n.contains("_i") || n.contains("stand") || n.contains("idle")
    }).cloned().collect();

    let source_pngs = if idle_pngs.len() >= 3 { &idle_pngs } else { &all_pngs };
    log::info!("palette_gen (kmeans): sampling {} sprites", source_pngs.len());

    let per_sprite = (20_000 / source_pngs.len().max(1)).max(10);
    let mut pixels: Vec<[u8; 3]> = Vec::new();
    for path in source_pngs {
        let img = match image::open(path) { Ok(i) => i, Err(_) => continue };
        let total = (img.width() * img.height()) as usize;
        let step = (total / per_sprite).max(1);
        for (i, (_, _, px)) in img.pixels().enumerate() {
            if i % step == 0 && px[3] > 64 { pixels.push([px[0], px[1], px[2]]); }
        }
    }
    if pixels.is_empty() { pixels = vec![[220,50,50],[50,50,220],[50,180,50]]; }

    // a project that keeps its colours for the game (it is recording them) keeps what the art has:
    // its own colours as they are, the most used first, and no costume made up. the game swaps a
    // colour only where the art has that very colour
    let kept = PORTRAIT_SLOTS.lock().is_ok_and(|s| s.is_some());
    let palette = if kept {
        let mut used: BTreeMap<[u8; 3], usize> = BTreeMap::new();
        for px in &pixels { *used.entry(*px).or_default() += 1; }
        let mut by_use: Vec<([u8; 3], usize)> = used.into_iter().collect();
        by_use.sort_by_key(|c| std::cmp::Reverse(c.1));
        by_use.into_iter().take(PALETTE_SIZE).map(|c| c.0).collect()
    } else { kmeans(&pixels, PALETTE_SIZE) };

    let mut preview_img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(palette.len().max(1) as u32, 1);
    for (i, rgb) in palette.iter().enumerate() {
        preview_img.put_pixel(i as u32, 0, Rgba([rgb[0], rgb[1], rgb[2], 255]));
    }
    let mut preview_png = Vec::new();
    preview_img.write_to(&mut std::io::Cursor::new(&mut preview_png), image::ImageFormat::Png)?;

    let color_slots: Vec<Value> = palette.iter().enumerate().map(|(i, rgb)| {
        let slot_id = det_uuid(&format!("{}::palette_color_{}", char_id, i));
        json!({ "$id": slot_id, "color": format!("0xFF{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
                "name": format!("color_{:02}", i), "pluginMetadata": {} })
    }).collect();

    let base_map_id = det_uuid(&format!("{}::palette_map_base", char_id));

    let build_map_colors = |hue_rot: f32| -> Vec<Value> {
        palette.iter().enumerate().map(|(i, rgb)| {
            let slot_id = det_uuid(&format!("{}::palette_color_{}", char_id, i));
            let c = if hue_rot.abs() < 0.1 { *rgb } else { rotate_hue(*rgb, hue_rot) };
            json!({ "paletteColorId": slot_id, "targetColor": format!("0xFF{:02X}{:02X}{:02X}", c[0], c[1], c[2]) })
        }).collect()
    };

    let mut maps: Vec<Value> = vec![json!({
        "$id": base_map_id,
        "colors": build_map_colors(0.0),
        "name": "Default",
        "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "isBase": true } }
    })];

    // costumes stated as settings over the whole art: what each makes of every slot, and, in a
    // project kept for the game, the settings themselves
    for (idx, c) in settings.iter().enumerate() {
        let colors: Vec<Value> = palette.iter().enumerate().map(|(i, rgb)| json!({
            "paletteColorId": det_uuid(&format!("{}::palette_color_{}", char_id, i)),
            "targetColor": format!("0xFF{:06X}", adjusted(u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]), &c.adjust)) })).collect();
        let mut meta = json!({ "com.fraymakers.FraymakersMetadata": { "isBase": false } });
        // (a Fraymakers project's are worked into its palette once its art is laid out: `write_previews`)
        meta[crate::image_map::META] = json!({ "adjust": c.adjust });
        maps.push(json!({ "$id": det_uuid(&format!("{}::palette_map_alt{}", char_id, idx)), "colors": colors, "name": c.name, "pluginMetadata": meta }));
    }

    for (idx, (name, hue)) in [
        ("Alt 1 (Red)",    180.0f32),
        ("Alt 2 (Green)",  120.0),
        ("Alt 3 (Blue)",    60.0),
        ("Alt 4 (Yellow)", -60.0),
        ("Alt 5 (White)",    0.0),
    ].iter().enumerate().filter(|_| !kept && settings.is_empty()) {
        let map_id = det_uuid(&format!("{}::palette_map_alt{}", char_id, idx));
        let colors = if *name == "Alt 5 (White)" {
            palette.iter().enumerate().map(|(i, rgb)| {
                let slot_id = det_uuid(&format!("{}::palette_color_{}", char_id, i));
                let g = (rgb[0] as u32 * 299 + rgb[1] as u32 * 587 + rgb[2] as u32 * 114) / 1000;
                json!({ "paletteColorId": slot_id, "targetColor": format!("0xFF{:02X}{:02X}{:02X}", g, g, g) })
            }).collect::<Vec<_>>()
        } else { build_map_colors(*hue) };
        maps.push(json!({
            "$id": map_id, "colors": colors, "name": name,
            "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "isBase": false } }
        }));
    }

    build_output(char_id, char_name, color_slots, maps, preview_png, &base_map_id)
}

// ─── Shared output builder ────────────────────────────────────────────────────

fn build_output(
    char_id:      &str,
    char_name:    &str,
    color_slots:  Vec<Value>,
    maps:         Vec<Value>,
    preview_png:  Vec<u8>,
    base_map_id:  &str,
) -> anyhow::Result<PaletteResult> {
    let collection_guid    = det_uuid(&format!("{}::palettes_guid",       char_id));
    let preview_meta_guid  = det_uuid(&format!("{}::palette_preview_meta", char_id));
    let palettes_meta_guid = det_uuid(&format!("{}::palettes_file_meta",   char_id));
    if let Ok(mut s) = PORTRAIT_SLOTS.lock() { if let Some(m) = s.as_mut() { m.1.insert(collection_guid.clone(), char_name.to_string()); } }

    let palettes_json = serde_json::to_string_pretty(&json!({
        "colors": color_slots,
        "export": true,
        "guid": collection_guid,
        "id": format!("{}Costumes", char_name),
        "imageAsset": preview_meta_guid,
        "maps": maps,
        "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "version": "0.3.1" } },
        "plugins": ["com.fraymakers.FraymakersMetadata"],
        "tags": [],
        "version": 1
    }))?;

    let palettes_meta_json = serde_json::to_string_pretty(&json!({
        "export": true,
        "guid": palettes_meta_guid,
        "id": format!("{}Costumes", char_name),
        "pluginMetadata": {}, "plugins": [], "tags": [], "version": 2
    }))?;

    let preview_meta_json = serde_json::to_string_pretty(&json!({
        "export": false,
        "guid": preview_meta_guid,
        // Unique per char (was ""). One library/sprites/ is shared across a
        // multi-char project, so an empty id on two previews is ambiguous.
        "id": format!("{}PalettePreview", char_name),
        "pluginMetadata": {}, "plugins": [], "tags": [], "version": 2
    }))?;

    Ok(PaletteResult {
        palettes_json, palettes_meta_json, preview_png, preview_meta_json,
        collection_guid, base_map_id: base_map_id.to_string(), portrait_keys: Vec::new(),
    })
}

// ─── Public entry point ───────────────────────────────────────────────────────

/// Generate palette data for a character.
///
/// If `costumes_json` points to a valid ssf2_costumes.json and the character
/// is found in it, use real SSF2 data. Otherwise fall back to k-means from sprites.
pub fn generate_palettes_and_remap(
    char_id:      &str,
    char_name:    &str,
    filed_under:  &str,
    sprites_dir:  &Path,
    costumes_json: Option<&Path>,
) -> anyhow::Result<PaletteResult> {
    // Try real SSF2 data first
    let result = if let Some(costumes) = costumes_json
        .and_then(|json_path| load_ssf2_costumes(json_path, filed_under))
    {
        log::info!("palette_gen: using real SSF2 costume data ({} costumes) for {}", costumes.len(), char_name);
        if costumes.iter().any(|c| !c.adjust.is_empty()) {
            // (its pictures keep every colour they have: the slots are a sample of them)
            return build_from_sprites(char_id, char_name, sprites_dir, &costumes);
        }
        build_from_ssf2(char_id, char_name, &costumes)?
    } else {
        if costumes_json.is_some() {
            log::warn!("palette_gen: '{}' not found in costumes json, falling back to k-means", filed_under);
        }
        log::info!("palette_gen: using k-means sprite sampling for {}", char_name);
        build_from_sprites(char_id, char_name, sprites_dir, &[])?
    };

    Ok(result)
}

/// gives every palette file of a finished project its preview picture: the art that wears the
/// palette, in the colours it is stored in, so a costume can be judged on it and any colour picked
/// off it. an entity wears a palette by naming its collection, so the pictures are the ones those
/// entities place (the fighter, its menu art, its projectiles). each such entity gives the picture
/// of its that shows the most palette colours, and then whichever picture adds the most colours
/// not yet shown joins until every colour any of them shows is on the sheet
pub fn write_previews(project: &Path) {
    use std::collections::{BTreeSet, HashMap};
    use std::path::PathBuf;
    fn files(d: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(d) else { return };
        let mut inside: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        inside.sort();
        for p in inside { if p.is_dir() { files(&p, out) } else { out.push(p) } }
    }
    let mut all = Vec::new();
    files(project, &mut all);
    let ends = |p: &Path, ext: &str| p.to_string_lossy().ends_with(ext);
    let json = |p: &Path| fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let by_guid: HashMap<String, PathBuf> = all.iter().filter(|p| ends(p, ".png.meta"))
        .filter_map(|m| Some((json(m)?["guid"].as_str()?.to_string(), m.with_extension("")))).collect();
    let mut entities: Vec<(&PathBuf, Value)> = all.iter().filter(|p| ends(p, ".entity")).filter_map(|p| Some((p, json(p)?))).collect();
    for file in all.iter().filter(|p| ends(p, ".palettes")) {
        let Some(mut pal) = json(file) else { continue };
        // costumes stated as settings over the whole art, in a project that has only lists of
        // colours: the fighter's pictures are brought to as many colours as a costume can swap, and
        // each costume swaps every one of them. what it fires wears none of it in the source
        let set = |m: &Value| -> Option<BTreeMap<String, f64>> { serde_json::from_value(m["pluginMetadata"][crate::image_map::META]["adjust"].clone()).ok() };
        if !PORTRAIT_SLOTS.lock().is_ok_and(|s| s.is_some()) && pal["maps"].as_array().is_some_and(|m| m.iter().any(|m| set(m).is_some())) {
            use rayon::prelude::*;
            let collection = pal["guid"].clone();
            let mut pictures: BTreeSet<&PathBuf> = BTreeSet::new();
            for (path, e) in entities.iter_mut().filter(|(_, e)| !collection.is_null() && e["paletteMap"]["paletteCollection"] == collection) {
                if e["pluginMetadata"]["com.fraymakers.FraymakersMetadata"]["objectType"] == "PROJECTILE" {
                    e["paletteMap"] = json!({});
                    if let Err(x) = fs::write(&**path, serde_json::to_string(e).unwrap_or_default()) { log::warn!("{}: {x}", path.display()); }
                    continue
                }
                pictures.extend(e["symbols"].as_array().into_iter().flatten().filter_map(|s| by_guid.get(s["imageAsset"].as_str()?)));
            }
            let read: Vec<(&PathBuf, image::RgbaImage)> = pictures.into_par_iter().filter_map(|p| Some((p, image::open(p).ok()?.to_rgba8()))).collect();
            let mut used: BTreeMap<[u8; 3], u64> = BTreeMap::new();
            for (_, img) in &read { for p in img.pixels().filter(|p| p[3] > 0) { *used.entry([p[0], p[1], p[2]]).or_default() += 1; } }
            // (a colour counts by the root of how much of it there is, so a rare one still has its say)
            let seen: Vec<([u8; 3], f64)> = used.iter().map(|(c, n)| (*c, (*n as f64).sqrt())).collect();
            let mut picked: Vec<[u8; 3]> = seen.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|c| c.0).into_iter().collect();
            let mut far: Vec<u32> = vec![u32::MAX; seen.len()];
            while picked.len() < SWAPPED.min(seen.len()) {
                let last = picked[picked.len() - 1];
                for (d, (c, _)) in far.iter_mut().zip(&seen) { *d = (*d).min(dist_sq(c, &last)); }
                let Some(i) = (0..seen.len()).max_by(|a, b| (far[*a] as f64 * seen[*a].1).total_cmp(&(far[*b] as f64 * seen[*b].1))).filter(|i| far[*i] > 0) else { break };
                picked.push(seen[i].0);
            }
            for _ in 0..if seen.len() > picked.len() { 8 } else { 0 } {
                let at: Vec<usize> = seen.par_iter().map(|(c, _)| nearest(c, &picked)).collect();
                let mut sums = vec![([0f64; 3], 0f64); picked.len()];
                for ((c, w), i) in seen.iter().zip(at) { for (s, v) in sums[i].0.iter_mut().zip(c) { *s += *v as f64 * w; } sums[i].1 += w; }
                for (c, (s, w)) in picked.iter_mut().zip(sums) { if w > 0.0 { *c = s.map(|v| (v / w).round() as u8); } }
            }
            picked.sort_by_key(|c| (c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114, *c));
            picked.dedup();
            let to: HashMap<[u8; 3], [u8; 3]> = seen.par_iter().map(|(c, _)| (*c, picked[nearest(c, &picked)])).collect();
            read.into_par_iter().for_each(|(path, mut img)| {
                for p in img.pixels_mut().filter(|p| p[3] > 0) { let c = to[&[p[0], p[1], p[2]]]; p.0[..3].copy_from_slice(&c); }
                if let Err(e) = img.save(path) { log::warn!("{}: {e}", path.display()); }
            });
            let ids: Vec<String> = (0..picked.len()).map(|i| det_uuid(&format!("{}::swapped_{i}", collection.as_str().unwrap_or("")))).collect();
            let hex = |c: &[u8; 3]| u32::from_be_bytes([0, c[0], c[1], c[2]]);
            pal["colors"] = picked.iter().zip(&ids).enumerate().map(|(i, (c, id))| json!({ "$id": id, "color": format!("0xFF{:06X}", hex(c)), "name": format!("color_{i:02}"), "pluginMetadata": {} })).collect();
            for m in pal["maps"].as_array_mut().into_iter().flatten() {
                let by = set(m).unwrap_or_default();
                m["colors"] = picked.iter().zip(&ids).map(|(c, id)| json!({ "paletteColorId": id, "targetColor": format!("0xFF{:06X}", adjusted(hex(c), &by)) })).collect();
                if let Some(p) = m["pluginMetadata"].as_object_mut() { p.remove(crate::image_map::META); }
            }
            if let Err(e) = fs::write(file, serde_json::to_string_pretty(&pal).unwrap_or_default()) { log::warn!("{}: {e}", file.display()); }
        }
    }
    if !PORTRAIT_SLOTS.lock().is_ok_and(|s| s.is_some()) { keys_apart(&all, &by_guid, &entities); }
    for file in all.iter().filter(|p| ends(p, ".palettes")) {
        let Some(pal) = json(file) else { continue };
        let (Some(collection), Some(out)) = (pal["guid"].as_str(), pal["imageAsset"].as_str().and_then(|g| by_guid.get(g))) else { continue };
        let slot: HashMap<[u8; 3], usize> = pal["colors"].as_array().into_iter().flatten().enumerate().filter_map(|(i, c)| {
            let v = u32::from_str_radix(c["color"].as_str()?.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()?;
            Some(([(v >> 16) as u8, (v >> 8) as u8, v as u8], i))
        }).collect();
        // which palette colours each picture shows and on how many pixels, by the entity placing it
        let mut seen: Vec<(usize, PathBuf, BTreeSet<usize>, u64)> = Vec::new();
        for (wearer, entity) in entities.iter().map(|e| &e.1).filter(|e| e["paletteMap"]["paletteCollection"] == collection).enumerate() {
            let placed: BTreeSet<&PathBuf> = entity["symbols"].as_array().into_iter().flatten()
                .filter_map(|s| by_guid.get(s["imageAsset"].as_str()?)).filter(|p| *p != out).collect();
            for path in placed {
                if seen.iter().any(|(_, p, _, _)| p == path) { continue }
                let Ok(img) = image::open(path) else { continue };
                let img = img.to_rgba8();
                let (mut has, mut count, mut last): (BTreeSet<usize>, u64, Option<([u8; 3], Option<usize>)>) = (BTreeSet::new(), 0, None);
                for p in img.pixels() {
                    if p[3] == 0 { continue }
                    let rgb = [p[0], p[1], p[2]];
                    let at = match last { Some((c, at)) if c == rgb => at, _ => { let at = slot.get(&rgb).copied(); last = Some((rgb, at)); at } };
                    if let Some(i) = at { has.insert(i); count += 1; }
                }
                if !has.is_empty() { seen.push((wearer, path.clone(), has, count)); }
            }
        }
        let (mut covered, mut picks): (BTreeSet<usize>, Vec<PathBuf>) = (BTreeSet::new(), Vec::new());
        let wearers: BTreeSet<usize> = seen.iter().map(|s| s.0).collect();
        let mut firsts: Vec<&(usize, PathBuf, BTreeSet<usize>, u64)> = wearers.iter()
            .filter_map(|w| seen.iter().filter(|s| s.0 == *w).max_by_key(|s| (s.2.len(), s.3))).collect();
        firsts.sort_by_key(|s| std::cmp::Reverse((s.2.len(), s.3)));
        for (_, path, has, _) in firsts { covered.extend(has.iter().copied()); picks.push(path.clone()); }
        while let Some((_, path, has, _)) = seen.iter().filter(|s| s.2.difference(&covered).next().is_some())
            .max_by_key(|s| (s.2.difference(&covered).count(), s.3)) {
            covered.extend(has.iter().copied());
            picks.push(path.clone());
        }
        log::info!("palette preview {}: {} pictures show {} of {} colours", out.display(), picks.len(), covered.len(), slot.len());
        // each picture cut to what it shows, set in rows
        let cuts: Vec<image::RgbaImage> = picks.iter().filter_map(|path| {
            let img = image::open(path).ok()?.to_rgba8();
            let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
            for (x, y, p) in img.enumerate_pixels() { if p[3] != 0 { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y); } }
            (x0 <= x1).then(|| image::imageops::crop_imm(&img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image())
        }).collect();
        if cuts.is_empty() { continue }
        const GAP: u32 = 8;
        let wide = cuts.iter().map(|c| c.width()).max().unwrap_or(0).max(640) + 2 * GAP;
        let (mut places, mut x, mut y, mut row) = (Vec::new(), GAP, GAP, 0u32);
        for cut in &cuts {
            if x > GAP && x + cut.width() + GAP > wide { x = GAP; y += row + GAP; row = 0; }
            places.push((x, y));
            x += cut.width() + GAP;
            row = row.max(cut.height());
        }
        let width = places.iter().zip(&cuts).map(|(p, c)| p.0 + c.width()).max().unwrap_or(0) + GAP;
        let mut sheet = image::RgbaImage::new(width, y + row + GAP);
        for ((x, y), cut) in places.iter().zip(&cuts) { image::imageops::overlay(&mut sheet, cut, *x as i64, *y as i64); }
        if let Err(e) = sheet.save(out) { log::warn!("palette preview {} was not written: {e}", out.display()); }
    }
}

/// the game finds a colour in a costume by its red and green alone, so two that differ only in blue are
/// one to it: a costume's colour whose red and green another has is given a key of its own a shade or two
/// off, in the table and in the art, and so is a colour no costume swaps that would be taken for one
fn keys_apart(all: &[std::path::PathBuf], by_guid: &std::collections::HashMap<String, std::path::PathBuf>, entities: &[(&std::path::PathBuf, Value)]) {
    use rayon::prelude::*;
    use std::collections::{BTreeSet, HashMap};
    let hex = |v: &Value| u32::from_str_radix(v.as_str()?.trim_start_matches("0x").trim_start_matches("0X"), 16).ok().map(|c| c & 0xFF_FFFF);
    let mut tables: Vec<(&std::path::PathBuf, Value)> = all.iter().filter(|p| p.extension().is_some_and(|x| x == "palettes"))
        .filter_map(|p| Some((p, serde_json::from_str(&fs::read_to_string(p).ok()?).ok()?))).collect();
    let worn = |e: &Value| tables.iter().any(|t| !t.1["guid"].is_null() && e["paletteMap"]["paletteCollection"] == t.1["guid"]);
    let pictures: BTreeSet<&std::path::PathBuf> = entities.iter().filter(|(_, e)| worn(e))
        .flat_map(|(_, e)| e["symbols"].as_array().into_iter().flatten()).filter_map(|s| by_guid.get(s["imageAsset"].as_str()?)).collect();
    let read: Vec<(&std::path::PathBuf, image::RgbaImage)> = pictures.into_par_iter().filter_map(|p| Some((p, image::open(p).ok()?.to_rgba8()))).collect();
    let rgb = |p: &Rgba<u8>| u32::from_be_bytes([0, p[0], p[1], p[2]]);
    // each colour of the art, by how much it is seen through
    let art: BTreeSet<(u32, u8)> = read.par_iter().map(|(_, img)| img.pixels().filter(|p| p[3] > 0).map(|p| (rgb(p), p[3])).collect::<BTreeSet<_>>())
        .reduce(BTreeSet::new, |mut a, mut b| { a.append(&mut b); a });
    // where the game looks a colour up: its red and green
    let place = |c: u32| -> u32 { c >> 8 };
    // what each colour becomes, in every costume of every table that has it
    let mut becomes: BTreeMap<u32, Vec<(usize, usize, u32)>> = BTreeMap::new();
    for (t, (_, pal)) in tables.iter().enumerate() {
        let ids: HashMap<&str, u32> = pal["colors"].as_array().into_iter().flatten().filter_map(|c| Some((c["$id"].as_str()?, hex(&c["color"])?))).collect();
        for c in ids.values() { becomes.entry(*c).or_default(); }
        for (m, map) in pal["maps"].as_array().into_iter().flatten().enumerate() {
            for c in map["colors"].as_array().into_iter().flatten() {
                let (Some(from), Some(to)) = (c["paletteColorId"].as_str().and_then(|i| ids.get(i)), hex(&c["targetColor"])) else { continue };
                becomes.entry(*from).or_default().push((t, m, to));
            }
        }
    }
    let keys: BTreeSet<u32> = becomes.keys().map(|c| place(*c)).collect();
    let mut taken: BTreeSet<u32> = art.iter().map(|c| c.0).chain(becomes.keys().copied()).map(place).collect();
    let free = |c: u32, step: i32, taken: &dyn Fn(u32) -> bool| -> Option<u32> {
        let (r, g) = ((c >> 16) as i32, (c >> 8 & 255) as i32);
        (1..=24i32).flat_map(|d| (-d..=d).flat_map(move |x| { let y = d - x.abs(); [(x, y), (x, -y)] }))
            .map(|(x, y)| (r + x * step, g + y * step)).find(|(r, g)| (0..256).contains(r) && (0..256).contains(g) && !taken((r << 16 | g << 8) as u32))
            .map(|(r, g)| (r << 16 | g << 8) as u32 | (c & 255))
    };
    let mut to: HashMap<u32, u32> = HashMap::new();
    let mut first: HashMap<u32, u32> = HashMap::new();
    for (c, as_) in &becomes {
        let kept = *first.entry(place(*c)).or_insert(*c);
        if kept == *c || becomes[&kept] == *as_ { continue }
        if let Some(k) = free(*c, 1, &|c| taken.contains(&place(c))) { taken.insert(place(k)); to.insert(*c, k); }
    }
    let keys: BTreeSet<u32> = keys.into_iter().chain(to.values().map(|c| place(*c))).collect();
    let mut key = vec![false; 1 << 16];
    for k in &keys { key[*k as usize] = true; }
    // (a pixel that is seen through is kept multiplied by its alpha, in whole steps, so what the game reads
    // back is the nearest of the few colours it can say at that alpha)
    let read_as_key = |c: u32, a: u8| -> bool {
        if a == 255 { return key[place(c) as usize] }
        let said = |v: u32| { let k = v * a as u32; [k / 255, (k + 127) / 255].into_iter().flat_map(|k| { let v = k * 255; [v / a as u32, v.div_ceil(a as u32)] }).map(|v| v.min(255)).collect::<Vec<u32>>() };
        let (r, g) = (said(c >> 16), said(c >> 8 & 255));
        r.iter().any(|r| g.iter().any(|g| key[place(r << 16 | g << 8) as usize]))
    };
    let soft: HashMap<(u32, u8), u32> = art.par_iter().filter(|(c, a)| !becomes.contains_key(c) && read_as_key(*c, *a))
        .filter_map(|(c, a)| Some(((*c, *a), free(*c, (255 / *a as i32 / 2).max(1), &|c| read_as_key(c, *a))?))).collect();
    if to.is_empty() && soft.is_empty() { return }
    read.into_par_iter().for_each(|(path, mut img)| {
        let mut any = false;
        for p in img.pixels_mut().filter(|p| p[3] > 0) { if let Some(k) = to.get(&rgb(p)).or_else(|| soft.get(&(rgb(p), p[3]))) { p.0[..3].copy_from_slice(&k.to_be_bytes()[1..]); any = true; } }
        if any { if let Err(e) = img.save(path) { log::warn!("{}: {e}", path.display()); } }
    });
    for (path, pal) in &mut tables {
        let mut any = false;
        for c in pal["colors"].as_array_mut().into_iter().flatten() { if let Some(k) = hex(&c["color"]).and_then(|c| to.get(&c)) { c["color"] = json!(argb_to_fm_hex(*k)); any = true; } }
        if any { if let Err(e) = fs::write(&**path, serde_json::to_string_pretty(pal).unwrap_or_default()) { log::warn!("{}: {e}", path.display()); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// whether a project keeps its colours is one setting for the whole program: one test at a time
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// a fighter the game's costume table has nothing for: a conversion makes up costumes to pick
    /// between; a project that keeps its colours for the game keeps the one the art is drawn in
    #[test]
    fn a_costume_of_settings_swaps_every_colour_of_the_fighter_and_none_of_what_it_fires() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("peptide-swapped-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("library")).unwrap();
        let picture = |name: &str| {
            image::RgbaImage::from_fn(40, 40, |x, y| image::Rgba([(x * 6) as u8, (y * 6) as u8, 90, if x == 0 { 0 } else { 255 }])).save(dir.join(format!("library/{name}.png"))).unwrap();
            fs::write(dir.join(format!("library/{name}.png.meta")), json!({ "guid": name }).to_string()).unwrap();
        };
        for n in ["body", "shot", "sheet"] { picture(n); }
        for (n, kind) in [("body", "CHARACTER"), ("shot", "PROJECTILE")] {
            fs::write(dir.join(format!("library/{n}.entity")), json!({ "paletteMap": { "paletteCollection": "pal", "paletteMap": "base" }, "symbols": [{ "imageAsset": n }],
                "pluginMetadata": { "com.fraymakers.FraymakersMetadata": { "objectType": kind } } }).to_string()).unwrap();
        }
        let map = |id: &str, adjust: Option<Value>| { let mut m = json!({ "$id": id, "name": id, "colors": [], "pluginMetadata": {} }); if let Some(a) = adjust { m["pluginMetadata"][crate::image_map::META] = json!({ "adjust": a }); } m };
        fs::write(dir.join("library/a.palettes"), json!({ "guid": "pal", "imageAsset": "sheet", "colors": [], "maps": [map("base", None), map("grey", Some(json!({ "saturation": -100.0 })))] }).to_string()).unwrap();
        write_previews(&dir);
        let pal: Value = serde_json::from_str(&fs::read_to_string(dir.join("library/a.palettes")).unwrap()).unwrap();
        let slots: Vec<String> = pal["colors"].as_array().unwrap().iter().map(|c| c["color"].as_str().unwrap()[4..].to_string()).collect();
        assert!(slots.len() > 100 && slots.len() <= SWAPPED, "{}", slots.len());
        let shown = |n: &str| image::open(dir.join(format!("library/{n}.png"))).unwrap().to_rgba8();
        for p in shown("body").pixels().filter(|p| p[3] > 0) { assert!(slots.contains(&format!("{:02X}{:02X}{:02X}", p[0], p[1], p[2]))); }
        assert_eq!(shown("shot").get_pixel(7, 9).0, [42, 54, 90, 255]);
        assert!(fs::read_to_string(dir.join("library/shot.entity")).unwrap().contains(r#""paletteMap":{}"#));
        for (m, grey) in pal["maps"].as_array().unwrap().iter().zip([false, true]) {
            assert!(m["pluginMetadata"].as_object().unwrap().is_empty());
            for (c, s) in m["colors"].as_array().unwrap().iter().zip(&slots) {
                let t = &c["targetColor"].as_str().unwrap()[4..];
                assert!(if grey { t[..2] == t[2..4] && t[2..4] == t[4..] } else { t == s }, "{t} {s}");
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// a costume list read back says of each costume what it was written with
    #[test]
    fn costumes_are_read_as_their_file_has_them() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("costumes.json");
        fs::write(&file, json!({ "Night Owl": [
            { "name": "Default", "colors": [1, 2], "replacements": [3, 4], "team": false, "pa_colors": [5], "pa_replacements": [6], "adjust": {} },
            { "name": "Red", "colors": [1, 2], "replacements": [7, 8], "team": true, "pa_colors": [5, 9], "pa_replacements": [6], "adjust": {} },
            { "name": "Grey", "colors": [], "replacements": [], "adjust": { "hue": 4.5 } },
            { "name": "nothing", "colors": [], "replacements": [] }, { "name": "uneven", "colors": [1], "replacements": [] }] }).to_string()).unwrap();
        let costume = |name: &str, replacements: &[u32], team: bool, portrait: bool, hue: Option<f64>| Ssf2Costume { name: name.into(), colors: if replacements.is_empty() { vec![] } else { vec![1, 2] }, replacements: replacements.to_vec(), team,
            pa_colors: if portrait { vec![5] } else { vec![] }, pa_replacements: if portrait { vec![6] } else { vec![] }, adjust: hue.map(|h| ("hue".to_string(), h)).into_iter().collect() };
        // (portrait lists that do not pair up are left out)
        let want = vec![costume("Default", &[3, 4], false, true, None), costume("Red", &[7, 8], true, false, None), costume("Grey", &[], false, false, Some(4.5))];
        assert_eq!(load_ssf2_costumes(&file, "nightowl"), Some(want));
        assert_eq!(load_ssf2_costumes(&file, "owl"), None);
    }

    #[test]
    fn colours_the_game_would_take_for_one_another_get_keys_of_their_own() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("peptide-apart-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("library")).unwrap();
        // two of a costume's colours apart only in blue, and white, which no costume swaps, beside a yellow one
        let art = [0x8C0083u32, 0x8C00FF, 0xFFFFFF, 0xFFFF12, 0x102030];
        image::RgbaImage::from_fn(5, 1, |x, _| { let c = art[x as usize].to_be_bytes(); image::Rgba([c[1], c[2], c[3], 255]) }).save(dir.join("library/body.png")).unwrap();
        fs::write(dir.join("library/body.png.meta"), json!({ "guid": "body" }).to_string()).unwrap();
        fs::write(dir.join("library/body.entity"), json!({ "paletteMap": { "paletteCollection": "pal" }, "symbols": [{ "imageAsset": "body" }] }).to_string()).unwrap();
        let table = [("a", 0x8C0083u32, 0x8C0083u32), ("b", 0x8C00FF, 0xFFFF12), ("c", 0xFFFF12, 0xFFFF12)];
        fs::write(dir.join("library/a.palettes"), json!({ "guid": "pal", "colors": table.map(|(i, c, _)| json!({ "$id": i, "color": argb_to_fm_hex(c) })),
            "maps": [{ "colors": table.map(|(i, _, t)| json!({ "paletteColorId": i, "targetColor": argb_to_fm_hex(t) })) }] }).to_string()).unwrap();
        write_previews(&dir);
        let pal: Value = serde_json::from_str(&fs::read_to_string(dir.join("library/a.palettes")).unwrap()).unwrap();
        let by_key: std::collections::HashMap<String, usize> = pal["colors"].as_array().unwrap().iter().enumerate().map(|(i, c)| (c["color"].as_str().unwrap()[4..8].to_string(), i)).collect();
        assert_eq!(by_key.len(), 3);
        let img = image::open(dir.join("library/body.png")).unwrap().to_rgba8();
        let found: Vec<Option<usize>> = img.pixels().map(|p| by_key.get(&format!("{:02X}{:02X}", p[0], p[1])).copied()).collect();
        assert_eq!(found, [Some(0), Some(1), None, Some(2), None]);
        for (p, c) in img.pixels().zip(art) { let c = c.to_be_bytes(); assert!(p[2] == c[3] && p[0].abs_diff(c[1]) + p[1].abs_diff(c[2]) <= 1); }
        assert_eq!(pal["maps"][0]["colors"][1]["targetColor"], "0xFFFFFF12");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn colour_settings_move_a_colour_the_way_flash_does() {
        let on = |rgb: u32, s: &[(&str, f64)]| format!("{:06X}", adjusted(rgb, &s.iter().map(|(k, v)| (k.to_string(), *v)).collect()));
        assert_eq!(on(0x3C82F6, &[]), "3C82F6");
        assert_eq!(on(0x3C82F6, &[("saturation", -100.0)]), "767676");
        assert_eq!(on(0x3C82F6, &[("brightness", 20.0)]), "5096FF");
        assert_eq!(on(0x3C82F6, &[("contrast", -100.0)]), "404040");
        assert_eq!(on(0x102030, &[("redMultiplier", 2.0), ("greenOffset", -40.0), ("blueOffset", 300.0)]), "2000FF");
        // (grey has no hue to turn)
        assert_eq!(on(0x808080, &[("hue", 137.0)]), "808080");
    }

    #[test]
    fn with_no_costumes_of_its_own_a_kept_palette_is_the_art_as_drawn_and_nothing_made_up() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("peptide-palette-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // (two flat colours and a soft edge between them)
        let art = [[200u8, 30, 30], [20, 40, 220]];
        let img = ImageBuffer::from_fn(40, 40, |x, _| if x == 20 { Rgba([110u8, 35, 125, 255]) } else { let c = art[usize::from(x > 20)]; Rgba([c[0], c[1], c[2], 255]) });
        img.save(dir.join("hero_idle.png")).unwrap();
        let maps = |r: &PaletteResult| -> (Vec<String>, Vec<Value>) {
            let p: Value = serde_json::from_str(&r.palettes_json).unwrap();
            (p["maps"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect(), vec![p["colors"].clone(), p["maps"][0]["colors"].clone()])
        };
        let made_up = generate_palettes_and_remap("hero", "hero", "hero", &dir, None).unwrap();
        assert!(maps(&made_up).0.len() > 1);
        let kept = { let _keep = record_portrait_slots(); generate_palettes_and_remap("hero", "hero", "hero", &dir, None).unwrap() };
        let (names, lists) = maps(&kept);
        assert_eq!(names, ["Default"]);
        let slots: Vec<&str> = lists[0].as_array().unwrap().iter().map(|c| c["color"].as_str().unwrap()).collect();
        assert_eq!(&slots[..2], ["0xFFC81E1E", "0xFF1428DC"], "the art's own colours, the most used first: {slots:?}");
        let worn: Vec<&str> = lists[1].as_array().unwrap().iter().map(|c| c["targetColor"].as_str().unwrap()).collect();
        assert_eq!(worn, slots);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

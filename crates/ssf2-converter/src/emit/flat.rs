//! big pictures of one colour (a light over the whole stage, fading from one frame to the next)
//! kept small and shown at the size they were: at full size each takes megabytes once loaded

use anyhow::Result;
use rayon::prelude::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// how many pixels a picture has before it is worth it: a megabyte of them
const BIG: u64 = 512 * 512;
/// the side of what one is kept as
const SIDE: u32 = 8;

fn files(dir: &Path, ending: &str, out: &mut Vec<PathBuf>) {
    let Ok(all) = std::fs::read_dir(dir) else { return };
    for p in all.flatten().map(|e| e.path()) {
        if p.is_dir() { files(&p, ending, out) } else if p.to_string_lossy().ends_with(ending) { out.push(p) }
    }
}

/// The picture's colour and size, when it is big and all one colour (its outermost pixels aside:
/// a shape ends part of the way across them).
fn flat(png: &[u8]) -> Option<(image::Rgba<u8>, u32, u32)> {
    let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png).into_dimensions().ok()?;
    if w as u64 * (h as u64) < BIG { return None }
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let color = *img.get_pixel(w / 2, h / 2);
    img.enumerate_pixels().all(|(x, y, p)| *p == color || x == 0 || y == 0 || x == w - 1 || y == h - 1).then_some((color, w, h))
}

/// Every such picture in the library made small, and what shows it scaled to match.
pub fn shrink(lib: &Path) -> Result<()> {
    let (mut pngs, mut entities) = (vec![], vec![]);
    files(&lib.join("sprites"), ".png", &mut pngs);
    files(&lib.join("entities"), ".entity", &mut entities);
    let found: Vec<(PathBuf, String, image::Rgba<u8>, u32, u32)> = pngs.into_par_iter().filter_map(|p| {
        let meta: Value = serde_json::from_slice(&std::fs::read(format!("{}.meta", p.display())).ok()?).ok()?;
        let (color, w, h) = flat(&std::fs::read(&p).ok()?)?;
        Some((p, meta["guid"].as_str()?.to_string(), color, w, h))
    }).collect();
    if found.is_empty() { return Ok(()) }
    let sizes: HashMap<&str, (u32, u32)> = found.iter().map(|(_, guid, _, w, h)| (guid.as_str(), (*w, *h))).collect();
    for path in entities {
        let mut entity: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        let mut changed = false;
        for s in entity["symbols"].as_array_mut().into_iter().flatten() {
            let Some((w, h)) = s["imageAsset"].as_str().and_then(|g| sizes.get(g)).copied() else { continue };
            for (scale, pivot, side) in [("scaleX", "pivotX", w), ("scaleY", "pivotY", h)] {
                let k = side as f64 / SIDE as f64;
                s[scale] = (s[scale].as_f64().unwrap_or(1.0) * k).into();
                // (a pivot is in the picture's own pixels)
                if let Some(at) = s[pivot].as_f64().filter(|p| *p != 0.0) { s[pivot] = (at / k).into(); }
            }
            changed = true;
        }
        if changed { crate::stage_emit::write_json(&path, &entity)?; }
    }
    for (path, _, color, ..) in &found { image::RgbaImage::from_pixel(SIDE, SIDE, *color).save(path)?; }
    log::info!("{} big pictures of one colour kept small", found.len());
    Ok(())
}

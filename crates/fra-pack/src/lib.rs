//! The package the engine loads, built from a project's library held in memory. The library
//! comes from the files on disk (`peptide pack`), and the same library always turns into the
//! same bytes.
//!
//! The package is one file: a big-endian length, a JSON header, then the binary blobs the
//! header points at (spritesheets, audio) by offset from the end of the header. Scripts,
//! the manifest and the palettes ride in the header as text; entities ride in it in a
//! compact form of the editor's own `.entity` (symbols inlined into their keyframes as a
//! number array, images replaced by an index into a packed spritesheet).
//!
//! Decoding the pictures and encoding the sheets is most of the work, and every picture and
//! every sheet is its own job: they run on rayon's pool (all cores natively, the worker pool
//! in the browser). Results are collected in order, so the bytes do not depend on the threads.

use anyhow::{anyhow, bail, Context, Result};
use image::RgbaImage;
use rayon::prelude::*;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};

const PACKAGE_VERSION: &str = "0.0.17";
const FM_META: &str = "com.fraymakers.FraymakersMetadata";
/// the largest texture the engine takes; a sheet grows to the next power of two below it
const SHEET_MAX: u32 = 4096;
const GAP: u32 = 1;
/// deflate's effort on the sheets: measured on the largest fighter and stage, 3 is nearly as fast
/// as 1 and gives a stage's sheets a third less room, where 6 doubles a stage's time
const PNG_LEVEL: u32 = 3;
/// the effort when the smallest sheets are asked for (`Options::png_max`), as the editor's own
/// exporter compresses with its PNG compression on
const PNG_LEVEL_MAX: u32 = 9;
/// rows a sheet is compressed in at a time: 64 bands to a full sheet, small enough to spread
/// over any pool and large enough that the joins cost nothing
const PNG_BAND_ROWS: usize = 64;

/// A project's library, in memory. Lists are in library order (paths sorted), which is the
/// order the package keeps.
#[derive(Default)]
pub struct Library {
    /// each picture's file bytes, by the guid its `.meta` gives it
    pub images: HashMap<String, Vec<u8>>,
    /// every `.entity`, as the editor writes it
    pub entities: Vec<Value>,
    /// every script file and its `.meta`
    pub scripts: Vec<Script>,
    /// `manifest.json` and its `.meta`
    pub manifest: Value,
    pub manifest_meta: Value,
    /// every `.palettes` file and its `.meta` (an empty object when it has none)
    pub palettes: Vec<(Value, Value)>,
    /// every sound file
    pub audio: Vec<Audio>,
}

pub struct Script { pub meta: Value, pub text: String }
pub struct Audio { pub meta: Value, pub format: String, pub bytes: Vec<u8> }

pub struct Built {
    pub name: String,
    pub bytes: Vec<u8>,
    pub entities: usize,
    pub scripts: usize,
    pub audio: usize,
    pub sheets: usize,
    /// what was packed anyway, worth telling whoever published: an entity's image symbol whose
    /// picture is not in the library (drawn as the editor's placeholder), and what the manifest names that is not in it
    pub warnings: Vec<String>,
}

/// the engine-facing plugin metadata of a library object, or an empty object
fn fm_meta(v: &Value) -> Value {
    v.get("pluginMetadata").and_then(|p| p.get(FM_META)).cloned().unwrap_or_else(|| json!({}))
}

/// the plugin key Peptide keeps its own settings under on a library object: the editor carries
/// it through a save untouched, and nothing under it reaches the package
pub const PEPTIDE_META: &str = "com.peptide.PeptideMetadata";

/// how many frames each step of a tweened keyframe holds (its `tweenStep`): 1 unless it says more
pub fn tween_step(keyframe: &Value) -> u64 {
    keyframe.get("pluginMetadata").and_then(|p| p.get(PEPTIDE_META)).and_then(|m| m.get("tweenStep")).and_then(Value::as_u64).filter(|n| *n >= 1).unwrap_or(1)
}

/// the layer types a tween moves
pub fn tweens(layer_type: &str) -> bool { matches!(layer_type, "IMAGE" | "COLLISION_BOX" | "COLLISION_BODY" | "POINT" | "LINE_SEGMENT") }

/// the symbol a tweened keyframe shows on frame `i` of its `len`, on the way from its own symbol
/// to `to` (the next keyframe's, or the layer's first after its last), by its `tweenType` and step
pub fn tween_frame(from: &Value, to: &Value, layer_type: &str, tween_type: &str, i: u64, len: u64, step: u64) -> Value {
    let at = i - i % step.max(1);
    if at == 0 || len == 0 { from.clone() } else { tween_symbol(from, to, layer_type, at as f64 / len as f64, Ease::of(tween_type)) }
}

fn exported(meta: &Value) -> bool {
    meta.get("export").and_then(Value::as_bool).unwrap_or(true)
}

/// each thing the manifest's content names by id (its `...Id` fields) that the package will not hold: the game
/// finds nothing there when it loads the content. a name in another package (`pkg::id`) is that package's to hold
fn manifest_gaps(lib: &Library, entities: &[&Value]) -> Vec<String> {
    let mut ids: std::collections::BTreeSet<&str> = entities.iter().filter_map(|e| e["id"].as_str()).collect();
    ids.extend(lib.scripts.iter().filter(|s| exported(&s.meta)).filter_map(|s| s.meta["id"].as_str()));
    ids.extend(lib.palettes.iter().filter(|(_, m)| exported(m)).filter_map(|(p, _)| p["id"].as_str()));
    let sounds: std::collections::BTreeSet<&str> = lib.audio.iter().filter(|a| exported(&a.meta)).filter_map(|a| a.meta["id"].as_str()).collect();
    // (in the library, but marked to stay out of the package)
    let held = |id: &str| lib.scripts.iter().map(|s| &s.meta).chain(lib.audio.iter().map(|a| &a.meta)).any(|m| !exported(m) && m["id"] == id);
    // (and the manifest's own content: one entry can name another, as a character names its ai)
    ids.extend(lib.manifest["content"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str()));
    let mut out = Vec::new();
    for c in lib.manifest["content"].as_array().into_iter().flatten() {
        let Some(fields) = c.as_object() else { continue };
        let name = c["id"].as_str().unwrap_or("?");
        for (k, v) in fields {
            let Some(want) = v.as_str() else { continue };
            if k == "id" || !k.ends_with("Id") || want.is_empty() || want.contains("::") { continue; }
            // (a track is a sound and nothing else, not even an entry of the same id)
            let there = if k == "audioId" { &sounds } else { &ids };
            if there.contains(want) { continue; }
            out.push(format!("manifest: {name}'s {k} names {want:?}, which {}", if held(want) { "its .meta keeps out of the package (\"export\": false)" } else { "is not in the library" }));
        }
    }
    out
}

fn group_of(e: &Value) -> String {
    fm_meta(e).get("spritesheetGroup").and_then(Value::as_str).unwrap_or("default").to_string()
}

fn num(v: &Value, k: &str, default: f64) -> f64 { v.get(k).and_then(Value::as_f64).unwrap_or(default) }
fn num_or_null(v: &Value, k: &str) -> Value {
    match v.get(k) { Some(Value::Number(n)) => Value::Number(n.clone()), _ => Value::Null }
}

/// one image's place: which sheet of its group, its frame index there, and the trim it got
struct Placed { sheet: usize, frame: usize, trim_x: f64, trim_y: f64 }

/// How the work is spread. Pictures and sheets always go on the pool: few, large allocations.
/// The JSON steps are millions of small ones, which go on the pool only where the allocator
/// lets threads allocate side by side; in the browser one lock serialises them and the threads
/// make those steps many times slower than one thread.
///
/// `header` and `png_max` are the editor's own exporter settings (its JSON compression type and
/// PNG compression), so a package can be asked for the way that exporter would write it.
#[derive(Clone, Copy)]
pub struct Options { pub parallel_json: bool, pub header: HeaderText, pub png_max: bool }

impl Default for Options { fn default() -> Self { Options { parallel_json: true, header: HeaderText::Raw, png_max: false } } }

/// how the header's JSON is written: compact, base64 of the compact text, or indented two spaces
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum HeaderText { #[default] Raw, Base64, Pretty }

impl HeaderText {
    /// by the editor exporter's name for it (`raw`, `base64`, `prettify`); anything else is raw
    pub fn named(name: &str) -> Self {
        match name { "base64" => HeaderText::Base64, "prettify" => HeaderText::Pretty, _ => HeaderText::Raw }
    }
}

pub fn build(lib: &Library) -> Result<Built> {
    build_timed(lib, Options::default(), &|| 0.0).map(|(b, _)| b)
}

/// `build`, with how long each step took by `clock` (milliseconds): the browser build has no
/// clock of its own, so the caller lends one
pub fn build_timed(lib: &Library, opts: Options, clock: &dyn Fn() -> f64) -> Result<(Built, Vec<(&'static str, f64)>)> {
    let mut steps: Vec<(&'static str, f64)> = Vec::new();
    let mut last = clock();
    let mut step = |name: &'static str| { let now = clock(); steps.push((name, now - last)); last = now; };
    let entities: Vec<&Value> = lib.entities.iter()
        .filter(|e| e.get("export").and_then(Value::as_bool) != Some(false)).collect();

    // the sheet groups each image is drawn in, across every entity
    let mut usage: BTreeMap<String, BTreeMap<String, ()>> = BTreeMap::new();
    for e in &entities {
        let group = group_of(e);
        for s in e["symbols"].as_array().into_iter().flatten() {
            if s["type"] == "IMAGE" {
                // an image symbol with no asset still gets a frame: a blank picture, as the
                // editor's publish gives it
                let g = s["imageAsset"].as_str().unwrap_or("");
                usage.entry(g.to_string()).or_default().insert(group.clone(), ());
            }
        }
    }

    // an image symbol whose picture is not in the library is packed anyway, as the editor packs it
    let mut warnings: Vec<String> = usage.iter()
        .filter(|(g, _)| !g.is_empty() && !lib.images.contains_key(*g))
        .map(|(g, groups)| format!("image {g} (in {}) is not in the library: drawn as a pink square", groups.keys().cloned().collect::<Vec<_>>().join(", ")))
        .collect();
    warnings.extend(manifest_gaps(lib, &entities));

    // ---- every picture decoded and trimmed to its opaque bounds, side by side ----
    // only each picture's trimmed size, offset and fingerprint are kept: the pixels are decoded
    // again when their sheet is drawn, so a library never has every picture in memory at once
    let used: Vec<(&String, &BTreeMap<String, ()>)> = usage.iter().collect();
    let decoded: Vec<(u32, u32, u32, u32, u64)> = used.par_iter().map(|(guid, _)| -> Result<_> {
        let (img, tx, ty) = picture(lib, guid)?;
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (img.width(), img.height()).hash(&mut h); img.as_raw().hash(&mut h); h.finish()
        };
        Ok((img.width(), img.height(), tx, ty, hash))
    }).collect::<Result<_>>()?;

    step("decode");
    // ---- sheets: one per group, identical pictures packed once, shelf-packed ----
    struct Item { guids: Vec<(String, u32, u32)>, w: u32, h: u32 }
    let mut per_group: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    let mut same: HashMap<(String, u64), usize> = HashMap::new(); // (group, picture hash) -> item
    for ((guid, groups), (w, h, tx, ty, hash)) in used.iter().zip(decoded) {
        for g in groups.keys() {
            let items = per_group.entry(g.clone()).or_default();
            match same.get(&(g.clone(), hash)) {
                Some(&i) => items[i].guids.push(((*guid).clone(), tx, ty)),
                None => { same.insert((g.clone(), hash), items.len()); items.push(Item { guids: vec![((*guid).clone(), tx, ty)], w, h }); }
            }
        }
    }

    // the layout is decided in order; each sheet is then drawn and encoded on its own
    struct Sheet<'a> { group: String, items: &'a [Item], at: Vec<(usize, u32, u32)>, w: u32, h: u32 }
    let mut placed: HashMap<(String, String), Placed> = HashMap::new(); // (group, guid) -> place
    let mut layout: Vec<Sheet> = Vec::new();
    for items in per_group.values_mut() {
        // tallest first, then a shelf per row; a group that does not fit one texture goes on
        // as many as it takes, each a sheet of the same group, and a keyframe names its sheet
        items.sort_by(|a, b| b.h.cmp(&a.h).then(a.guids[0].0.cmp(&b.guids[0].0)));
    }
    for (group, items) in &per_group {
        let mut sheet_no = 0usize;
        let mut pending: Vec<(usize, u32, u32)> = Vec::new(); // item, x, y
        let (mut x, mut y, mut row_h, mut used_w) = (0u32, 0u32, 0u32, 0u32);
        let mut close = |sheet_no: usize, pending: &mut Vec<(usize, u32, u32)>, used_w: u32, used_h: u32| {
            for (fi, &(it, _, _)) in pending.iter().enumerate() {
                for (guid, tx, ty) in &items[it].guids {
                    placed.insert((group.clone(), guid.clone()), Placed { sheet: sheet_no, frame: fi, trim_x: *tx as f64, trim_y: *ty as f64 });
                }
            }
            layout.push(Sheet { group: group.clone(), items, at: std::mem::take(pending),
                w: pot(used_w.max(1)), h: pot(used_h.max(1)) });
        };
        for (idx, it) in items.iter().enumerate() {
            let (w, h) = (it.w, it.h);
            if w > SHEET_MAX || h > SHEET_MAX { bail!("pack: a picture in sheet group {group:?} is larger than a {SHEET_MAX}x{SHEET_MAX} texture"); }
            if x > 0 && x + w > SHEET_MAX { x = 0; y += row_h + GAP; row_h = 0; }
            if y + h > SHEET_MAX {
                close(sheet_no, &mut pending, used_w, y + row_h);
                sheet_no += 1;
                x = 0; y = 0; row_h = 0; used_w = 0;
            }
            pending.push((idx, x, y));
            x += w + GAP; row_h = row_h.max(h); used_w = used_w.max(x - GAP);
        }
        if !pending.is_empty() {
            close(sheet_no, &mut pending, used_w, y + row_h);
        }
    }
    step("layout");
    // one sheet at a time, each drawn and encoded by every thread: a full sheet is 64 MB of
    // pixels, so sheets side by side would cost that again per thread
    let sheets: Vec<(String, Vec<u32>, Vec<u8>)> = layout.iter().map(|s| -> Result<_> {
        let pictures: Vec<RgbaImage> = s.at.par_iter()
            .map(|&(it, _, _)| picture(lib, &s.items[it].guids[0].0).map(|(img, _, _)| img))
            .collect::<Result<_>>()?;
        let mut sheet = RgbaImage::new(s.w, s.h);
        let mut frames: Vec<u32> = Vec::with_capacity(s.at.len() * 4);
        for (&(_, rx, ry), img) in s.at.iter().zip(pictures) {
            image::imageops::replace(&mut sheet, &img, rx as i64, ry as i64);
            frames.extend([rx, ry, img.width(), img.height()]);
        }
        Ok((s.group.clone(), frames, encode_png(&sheet, if opts.png_max { PNG_LEVEL_MAX } else { PNG_LEVEL })))
    }).collect::<Result<_>>()?;

    step("sheets");
    // ---- entities, compiled ----
    let out_entities: Vec<Value> = if opts.parallel_json {
        entities.par_iter().map(|e| compile_entity(e, &group_of(e), &placed, true)).collect::<Result<_>>()?
    } else {
        entities.iter().map(|e| compile_entity(e, &group_of(e), &placed, false)).collect::<Result<_>>()?
    };

    step("entities");
    // ---- scripts: every exported script file, the manifest, the palettes ----
    let mut out_scripts: Vec<Value> = Vec::new();
    for s in &lib.scripts {
        let m = &s.meta;
        if !exported(m) { continue; }
        // a script file with no language named is hscript, as the editor takes it
        let language = m.get("language").and_then(Value::as_str).filter(|l| !l.is_empty()).unwrap_or("hscript");
        out_scripts.push(json!({
            "guid": m["guid"], "id": m["id"], "language": language,
            "metadata": fm_meta(m), "tags": m.get("tags").cloned().unwrap_or_else(|| json!([])),
            "value": s.text, "version": m.get("version").cloned().unwrap_or_else(|| json!(1)),
        }));
    }
    let name = lib.manifest["resourceId"].as_str().ok_or_else(|| anyhow!("pack: manifest.json names no resourceId"))?.to_string();
    {
        let m = &lib.manifest_meta;
        out_scripts.push(json!({
            "guid": m["guid"], "id": m.get("id").cloned().unwrap_or_else(|| json!("manifest")), "language": "json",
            "metadata": fm_meta(m), "tags": m.get("tags").cloned().unwrap_or_else(|| json!([])),
            "value": serde_json::to_string(&lib.manifest)?, "version": m.get("version").cloned().unwrap_or_else(|| json!(1)),
        }));
    }
    for (pal, m) in &lib.palettes {
        if !exported(m) { continue; }
        out_scripts.push(json!({
            "guid": pal["guid"], "id": pal["id"], "language": "json", "metadata": json!({}),
            "tags": pal.get("tags").cloned().unwrap_or_else(|| json!([])),
            "value": serde_json::to_string(&compile_palettes(pal))?,
            "version": pal.get("version").cloned().unwrap_or_else(|| json!(1)),
        }));
    }
    out_scripts.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));

    // ---- blobs: the sheets, then the sounds themselves, placed by offset and copied once ----
    let mut blobs: Vec<&[u8]> = Vec::new();
    let mut at = 0usize;
    let mut out_sheets: Vec<Value> = Vec::new();
    for (group, frames, png) in &sheets {
        out_sheets.push(json!({ "bytesLength": png.len(), "bytesOffset": at, "frames": frames, "group": group, "version": 1 }));
        at += png.len();
        blobs.push(png);
    }
    let mut out_audio: Vec<Value> = Vec::new();
    for a in &lib.audio {
        let m = &a.meta;
        if !exported(m) { continue; }
        out_audio.push(json!({
            "bytesLength": a.bytes.len(), "bytesOffset": at, "format": a.format,
            "guid": m["guid"], "id": m["id"], "metadata": fm_meta(m),
            "tags": m.get("tags").cloned().unwrap_or_else(|| json!([])), "version": m.get("version").cloned().unwrap_or_else(|| json!(1)),
        }));
        at += a.bytes.len();
        blobs.push(&a.bytes);
    }

    let header = json!({
        "audio": out_audio, "binary": [], "entities": out_entities, "images": [], "nineSlices": [],
        "scripts": out_scripts, "spritesheets": out_sheets, "version": PACKAGE_VERSION,
    });
    step("scripts");
    let mut head = Vec::new();
    match opts.header {
        HeaderText::Pretty => serde_json::to_writer_pretty(&mut head, &header)?,
        _ if opts.parallel_json => write_json(&header, &mut head)?,
        _ => serde_json::to_writer(&mut head, &header)?,
    }
    if opts.header == HeaderText::Base64 { head = base64(&head); }
    step("header");
    let mut bytes = Vec::with_capacity(4 + head.len() + at);
    bytes.extend_from_slice(&(head.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&head);
    for b in blobs { bytes.extend_from_slice(b); }
    step("assemble");
    Ok((Built { name, bytes, entities: entities.len(), scripts: lib.scripts.len() + 1 + lib.palettes.len(),
               audio: lib.audio.len(), sheets: sheets.len(), warnings }, steps))
}

/// standard base64 (with padding) of `b`
fn base64(b: &[u8]) -> Vec<u8> {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(A[(n >> 18) as usize & 63]);
        out.push(A[(n >> 12) as usize & 63]);
        out.push(if c.len() > 1 { A[(n >> 6) as usize & 63] } else { b'=' });
        out.push(if c.len() > 2 { A[n as usize & 63] } else { b'=' });
    }
    out
}

/// `serde_json`'s compact text of `v`, byte for byte, with the elements of every long array
/// written side by side: a fighter's header is one entity of hundreds of animations, and
/// writing it out is otherwise one long serial pass
fn write_json(v: &Value, out: &mut Vec<u8>) -> Result<()> {
    match v {
        Value::Array(a) if a.len() > 8 => {
            let parts: Vec<Vec<u8>> = a.par_iter()
                .map(|e| { let mut b = Vec::new(); write_json(e, &mut b).map(|_| b) }).collect::<Result<_>>()?;
            out.push(b'[');
            for (i, p) in parts.iter().enumerate() {
                if i > 0 { out.push(b','); }
                out.extend_from_slice(p);
            }
            out.push(b']');
        }
        Value::Object(m) => {
            out.push(b'{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 { out.push(b','); }
                serde_json::to_writer(&mut *out, k)?;
                out.push(b':');
                write_json(x, out)?;
            }
            out.push(b'}');
        }
        _ => serde_json::to_writer(&mut *out, v)?,
    }
    Ok(())
}

/// A PNG of `img`, its rows compressed in bands side by side. One picture is one compressed
/// stream, so a sheet otherwise compresses on one thread however many there are; here each band
/// of rows is filtered and deflated on its own and the bands are joined into the one stream
/// (each but the last ends on a flush, so the next starts on a byte), as pigz does. Rows only
/// look left, never up, so a band needs nothing from the one before it.
fn encode_png(img: &RgbaImage, level: u32) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let stride = w as usize * 4;
    let raw = img.as_raw();
    // a fixed band, not one sized by the threads, so every machine writes the same bytes
    let band = PNG_BAND_ROWS;
    let starts: Vec<usize> = (0..h as usize).step_by(band).collect();
    let parts: Vec<(Vec<u8>, u32, usize)> = starts.par_iter().map(|&y0| {
        let y1 = (y0 + band).min(h as usize);
        let mut filtered = Vec::with_capacity((y1 - y0) * (stride + 1));
        let mut row = vec![0u8; stride];
        for y in y0..y1 {
            sub_filter(&raw[y * stride..(y + 1) * stride], &mut row);
            filtered.push(1);
            filtered.extend_from_slice(&row);
        }
        let last = y1 == h as usize;
        let mut z = flate2::Compress::new(flate2::Compression::new(level), false);
        let mut out = Vec::with_capacity(filtered.len() / 2 + 64);
        let flush = if last { flate2::FlushCompress::Finish } else { flate2::FlushCompress::Sync };
        loop {
            let before = z.total_in() as usize;
            out.reserve(filtered.len() / 2 + 1024);
            let status = z.compress_vec(&filtered[before..], &mut out, flush).expect("deflate");
            if (last && status == flate2::Status::StreamEnd) || (!last && z.total_in() as usize == filtered.len() && out.capacity() > out.len()) { break; }
        }
        (out, adler32(&filtered), filtered.len())
    }).collect();
    let mut idat = vec![0x78, 0x9c];
    let mut adler = 1u32;
    for (data, a, len) in &parts {
        idat.extend_from_slice(data);
        adler = adler32_combine(adler, *a, *len);
    }
    idat.extend_from_slice(&adler.to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bits, RGBA, deflate, per-row filters, no interlace
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &idat);
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let mut c = crc32fast::Hasher::new();
    c.update(kind);
    c.update(data);
    png.extend_from_slice(&c.finalize().to_be_bytes());
}

/// the row with the Sub filter: each byte less the one a pixel to its left. Measured against
/// choosing a filter per row, Sub on every row packs sheets as small or smaller, in one pass
fn sub_filter(cur: &[u8], out: &mut [u8]) {
    const BPP: usize = 4;
    out[..BPP].copy_from_slice(&cur[..BPP]);
    for i in BPP..cur.len() { out[i] = cur[i].wrapping_sub(cur[i - BPP]); }
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let (mut a, mut b) = (1u32, 0u32);
    for block in data.chunks(5552) {
        for &x in block { a += x as u32; b += a; }
        a %= MOD; b %= MOD;
    }
    (b << 16) | a
}

/// the adler32 of two runs of bytes joined, from each run's own and the second's length
fn adler32_combine(a1: u32, a2: u32, len2: usize) -> u32 {
    const MOD: u64 = 65521;
    let rem = (len2 as u64) % MOD;
    let (s1a, s2a) = ((a1 & 0xffff) as u64, (a1 >> 16) as u64);
    let (s1b, s2b) = ((a2 & 0xffff) as u64, (a2 >> 16) as u64);
    let s1 = (s1a + s1b + MOD - 1) % MOD;
    let s2 = (s2a + s2b + (rem * s1a) % MOD + MOD - rem) % MOD;
    ((s2 as u32) << 16) | s1 as u32
}

fn pot(n: u32) -> u32 { let mut p = 1; while p < n { p <<= 1; } p }

/// The picture `guid` as it goes on a sheet: decoded, its colours stored as the editor stores
/// them, and trimmed to its opaque bounds, with where the trim starts. No guid is the blank
/// picture an image symbol with no asset draws.
fn picture(lib: &Library, guid: &str) -> Result<(RgbaImage, u32, u32)> {
    let mut full = if guid.is_empty() {
        RgbaImage::new(1, 1)
    } else {
        match lib.images.get(guid) {
            Some(bytes) => image::load_from_memory(bytes).with_context(|| format!("decoding image {guid}"))?.to_rgba8(),
            // a picture the library does not have: the editor packs its placeholder in its place
            None => missing_picture(),
        }
    };
    as_the_editor_stores(&mut full);
    Ok(trimmed(&full))
}

/// what the editor packs for an image symbol whose picture is not in the library: a square of solid
/// pink, which the symbol stretches to its own size (read from the editor's own package)
fn missing_picture() -> RgbaImage {
    RgbaImage::from_pixel(100, 100, image::Rgba([255, 20, 147, 255]))
}

/// The colours a picture has once the editor has drawn it: it holds pictures with their colour
/// multiplied by their alpha, a byte each, so a faint pixel keeps only as many shades of colour
/// as its alpha allows and a clear one keeps none. Measured against the editor's own packages:
/// every pixel the same. The engine draws them the same either way; the sheets compress far
/// smaller, since a stage is mostly soft, see-through art.
fn as_the_editor_stores(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let a = p[3] as u32;
        match a {
            0 => { p[0] = 0; p[1] = 0; p[2] = 0; }
            255 => {}
            _ => for c in 0..3 {
                let held = (p[c] as u32 * a + 127) / 255;
                p[c] = ((held * 255 + a / 2) / a).min(255) as u8;
            },
        }
    }
}

/// the image cut to its opaque bounds, and how far the cut moved its top-left corner
fn trimmed(full: &RgbaImage) -> (RgbaImage, u32, u32) {
    let (w, h) = full.dimensions();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
    for (x, y, p) in full.enumerate_pixels() {
        if p[3] != 0 { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x + 1); y1 = y1.max(y + 1); }
    }
    if x1 <= x0 || y1 <= y0 { return (RgbaImage::new(1, 1), 0, 0); }
    (image::imageops::crop_imm(full, x0, y0, x1 - x0, y1 - y0).to_image(), x0, y0)
}

fn compile_palettes(pal: &Value) -> Value {
    let colors: HashMap<&str, &str> = pal["colors"].as_array().into_iter().flatten()
        .filter_map(|c| Some((c["$id"].as_str()?, c["color"].as_str()?))).collect();
    let palettes: Vec<Value> = pal["maps"].as_array().into_iter().flatten().map(|m| {
        let mut map = Map::new();
        for c in m["colors"].as_array().into_iter().flatten() {
            if let (Some(src), Some(dst)) = (c["paletteColorId"].as_str().and_then(|i| colors.get(i)), c["targetColor"].as_str()) {
                map.entry(src.to_string()).or_insert_with(|| json!(dst));
            }
        }
        json!({ "name": m["name"], "colors": Value::Object(map) })
    }).collect();
    json!({ "indexed": { "base": 0, "red": -1, "green": -1, "blue": -1 }, "palettes": palettes })
}

fn compile_entity(e: &Value, group: &str, placed: &HashMap<(String, String), Placed>, parallel: bool) -> Result<Value> {
    let by_id = |key: &str| -> HashMap<String, &Value> {
        e[key].as_array().into_iter().flatten().filter_map(|v| Some((v["$id"].as_str()?.to_string(), v))).collect()
    };
    let symbols = by_id("symbols");
    let keyframes = by_id("keyframes");
    let layers = by_id("layers");
    let eid = e["id"].as_str().unwrap_or("?");
    let empty = Vec::new();
    let compile_anim = |a: &Value| -> Result<Value> {
        let mut out_layers: Vec<Value> = Vec::new();
        for lid in a["layers"].as_array().into_iter().flatten() {
            let l = layers.get(lid.as_str().unwrap_or("")).ok_or_else(|| anyhow!("{eid}: animation {} names a layer it does not have", a["name"]))?;
            let ltype = l["type"].as_str().unwrap_or("");
            let mut out_kfs: Vec<Value> = Vec::new();
            let kids: Vec<&Value> = l["keyframes"].as_array().into_iter().flatten().collect();
            // the symbol a keyframe shows, by the keyframe's place in the layer
            let symbol_at = |i: usize| kids.get(i).and_then(|kid| keyframes.get(kid.as_str().unwrap_or("")))
                .and_then(|k| k.get("symbol").and_then(Value::as_str)).and_then(|s| symbols.get(s).copied());
            for (ki, kid) in kids.iter().enumerate() {
                let k = keyframes.get(kid.as_str().unwrap_or("")).ok_or_else(|| anyhow!("{eid}: layer {} names a keyframe it does not have", l["name"]))?;
                let mut kf = Map::new();
                kf.insert("length".into(), k.get("length").cloned().unwrap_or_else(|| json!(1)));
                kf.insert("metadata".into(), fm_meta(k));
                match ltype {
                    "LABEL" => { kf.insert("name".into(), k.get("name").cloned().unwrap_or_else(|| json!(""))); }
                    "FRAME_SCRIPT" => {
                        if let Some(code) = k.get("code").and_then(Value::as_str) { kf.insert("code".into(), json!(code)); }
                    }
                    "CONTAINER" => {}
                    _ => {
                        let sym = match k.get("symbol").and_then(Value::as_str).and_then(|s| symbols.get(s)) {
                            Some(s) => compile_symbol(s, ltype, group, placed).with_context(|| format!("{eid} {} layer {}", a["name"], l["name"]))?,
                            None => Value::Null,
                        };
                        kf.insert("symbol".into(), sym);
                    }
                }
                // a tweened keyframe plays one frame per frame of its length, each eased from its
                // own symbol toward the next keyframe's (the layer's first, after its last)
                let tweened = k.get("tweened").and_then(Value::as_bool) == Some(true) && tweens(ltype);
                let len = k.get("length").and_then(Value::as_u64).unwrap_or(1);
                let from = k.get("symbol").and_then(Value::as_str).and_then(|s| symbols.get(s).copied());
                let to = symbol_at(ki + 1).or_else(|| symbol_at(0));
                if let (true, true, Some(from), Some(to)) = (tweened, len > 1, from, to) {
                    let ease = Ease::of(k.get("tweenType").and_then(Value::as_str).unwrap_or("LINEAR"));
                    // each step holds `tweenStep` frames: one, as the editor's own publish writes
                    // a tween, unless the keyframe asks for more
                    let step = tween_step(k);
                    kf.insert("length".into(), json!(step.min(len)));
                    out_kfs.push(Value::Object(kf.clone()));
                    let mut i = step;
                    while i < len {
                        let between = tween_symbol(from, to, ltype, i as f64 / len as f64, ease);
                        let sym = compile_symbol(&between, ltype, group, placed).with_context(|| format!("{eid} {} layer {}", a["name"], l["name"]))?;
                        let mut f = kf.clone();
                        f.insert("symbol".into(), sym);
                        f.insert("length".into(), json!(step.min(len - i)));
                        out_kfs.push(Value::Object(f));
                        i += step;
                    }
                    continue;
                }
                out_kfs.push(Value::Object(kf));
            }
            let mut ol = Map::new();
            ol.insert("keyframes".into(), Value::Array(out_kfs));
            if ltype == "FRAME_SCRIPT" {
                let lang = l.get("language").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("hscript");
                ol.insert("language".into(), json!(lang));
            }
            ol.insert("metadata".into(), fm_meta(l));
            ol.insert("name".into(), l.get("name").cloned().unwrap_or_else(|| json!("")));
            ol.insert("type".into(), json!(ltype));
            out_layers.push(Value::Object(ol));
        }
        Ok(json!({ "layers": out_layers, "metadata": fm_meta(a), "name": a["name"] }))
    };
    let all = e["animations"].as_array().unwrap_or(&empty);
    let anims: Vec<Value> = if parallel { all.par_iter().map(compile_anim).collect::<Result<_>>()? }
        else { all.iter().map(compile_anim).collect::<Result<_>>()? };
    Ok(json!({
        "animations": anims, "guid": e["guid"], "id": e["id"], "metadata": fm_meta(e),
        "tags": e.get("tags").cloned().unwrap_or_else(|| json!([])), "version": e.get("version").cloned().unwrap_or_else(|| json!(1)),
    }))
}

/// a tween's easing, by the keyframe's `tweenType` (anything else is linear)
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ease { Linear, InQuad, OutQuad, InOutQuad, InCubic, OutCubic, InOutCubic, InQuart, OutQuart, InOutQuart, InQuint, OutQuint, InOutQuint }

impl Ease {
    fn of(name: &str) -> Ease {
        match name {
            "EASE_IN_QUAD" => Ease::InQuad, "EASE_OUT_QUAD" => Ease::OutQuad, "EASE_IN_OUT_QUAD" => Ease::InOutQuad,
            "EASE_IN_CUBIC" => Ease::InCubic, "EASE_OUT_CUBIC" => Ease::OutCubic, "EASE_IN_OUT_CUBIC" => Ease::InOutCubic,
            "EASE_IN_QUART" => Ease::InQuart, "EASE_OUT_QUART" => Ease::OutQuart, "EASE_IN_OUT_QUART" => Ease::InOutQuart,
            "EASE_IN_QUINT" => Ease::InQuint, "EASE_OUT_QUINT" => Ease::OutQuint, "EASE_IN_OUT_QUINT" => Ease::InOutQuint,
            _ => Ease::Linear,
        }
    }

    /// the share of the way from `from` to `to` at `t` (0 to 1)
    fn at(self, from: f64, to: f64, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        let u = t - 1.0;
        let k = match self {
            Ease::Linear => t,
            Ease::InQuad => t * t,
            Ease::OutQuad => t * (2.0 - t),
            Ease::InOutQuad => if t < 0.5 { 2.0 * t * t } else { -1.0 + (4.0 - 2.0 * t) * t },
            Ease::InCubic => t * t * t,
            Ease::OutCubic => u * u * u + 1.0,
            Ease::InOutCubic => if t < 0.5 { 4.0 * t * t * t } else { u * (2.0 * t - 2.0) * (2.0 * t - 2.0) + 1.0 },
            Ease::InQuart => t * t * t * t,
            Ease::OutQuart => 1.0 - u * u * u * u,
            Ease::InOutQuart => if t < 0.5 { 8.0 * t * t * t * t } else { 1.0 - 8.0 * u * u * u * u },
            Ease::InQuint => t * t * t * t * t,
            Ease::OutQuint => 1.0 + u * u * u * u * u,
            Ease::InOutQuint => if t < 0.5 { 16.0 * t * t * t * t * t } else { 1.0 + 16.0 * u * u * u * u * u },
        };
        from + (to - from) * k
    }
}

/// where a point at `pivot` from `origin` is once the origin turns by `degrees` (counter-clockwise,
/// y up)
fn pivot_at(origin: (f64, f64), pivot: (f64, f64), degrees: f64) -> (f64, f64) {
    if degrees % 360.0 == 0.0 { return (origin.0 + pivot.0, origin.1 + pivot.1) }
    let len = (pivot.0 * pivot.0 + pivot.1 * pivot.1).sqrt();
    let a = libm::atan2(pivot.1, pivot.0) + degrees.to_radians();
    (origin.0 + len * libm::cos(a), origin.1 + len * libm::sin(a))
}

/// where a symbol's origin is part of the way through a tween: it turns about its pivot by the
/// eased rotation, and the pivot itself moves from where it is on one keyframe to where it is on
/// the next (a collision box's pivot is its size, not scaled with it)
fn tweened_position(a: &Value, b: &Value, t: f64, ease: Ease, unscaled_pivot: bool) -> (f64, f64) {
    let (ax, ay, arot) = (num(a, "x", 0.0), num(a, "y", 0.0), num(a, "rotation", 0.0));
    let (bx, by, brot) = (num(b, "x", 0.0), num(b, "y", 0.0), num(b, "rotation", 0.0));
    let (asx, asy, bsx, bsy) = (num(a, "scaleX", 1.0), num(a, "scaleY", 1.0), num(b, "scaleX", 1.0), num(b, "scaleY", 1.0));
    let (apx, apy, bpx, bpy) = (num(a, "pivotX", 0.0), num(a, "pivotY", 0.0), num(b, "pivotX", 0.0), num(b, "pivotY", 0.0));
    let sx = ease.at(asx, bsx, t);
    let sy = ease.at(asy, bsy, t);
    let rot = ease.at(arot, brot, t);
    // (worked in y-up space, angles counter-clockwise)
    let pivot = if unscaled_pivot { (ease.at(apx, bpx, t), -ease.at(apy, bpy, t)) }
        else { (ease.at(apx * sx, bpx * sx, t), -ease.at(apy * sy, bpy * sy, t)) };
    let origin = (ax, -ay);
    // turned about the pivot from its own rotation to the eased one
    let moved = if arot == rot { origin } else {
        let abs = pivot_at(origin, pivot, -arot);
        let len = (pivot.0 * pivot.0 + pivot.1 * pivot.1).sqrt();
        let back = libm::atan2(pivot.1, pivot.0) - std::f64::consts::PI - rot.to_radians();
        (abs.0 + len * libm::cos(back), abs.1 + len * libm::sin(back))
    };
    // and carried with its pivot, which moves between the two keyframes
    let own = |x: f64, y: f64, px: f64, py: f64, sx: f64, sy: f64, r: f64| {
        let p = if unscaled_pivot { (px, -py) } else { (px * sx, -py * sy) };
        let q = pivot_at((x, -y), p, -r);
        (q.0, -q.1)
    };
    let p1 = own(ax, ay, apx, apy, asx, asy, arot);
    let p2 = own(bx, by, bpx, bpy, bsx, bsy, brot);
    (moved.0 + ease.at(p1.0, p2.0, t) - p1.0, -moved.1 + ease.at(p1.1, p2.1, t) - p1.1)
}

/// a symbol part of the way (`t`) from one keyframe's to the next's
fn tween_symbol(a: &Value, b: &Value, ltype: &str, t: f64, ease: Ease) -> Value {
    let mut s = a.clone();
    let mut set = |k: &str, v: f64| { if let Some(o) = s.as_object_mut() { o.insert(k.into(), json!(v)); } };
    let lerp = |k: &str, d: f64| ease.at(num(a, k, d), num(b, k, d), t);
    match ltype {
        "IMAGE" | "COLLISION_BOX" => {
            let (x, y) = tweened_position(a, b, t, ease, ltype == "COLLISION_BOX");
            set("x", x); set("y", y);
            for (k, d) in [("alpha", 1.0), ("pivotX", 0.0), ("pivotY", 0.0), ("rotation", 0.0), ("scaleX", 1.0), ("scaleY", 1.0)] { set(k, lerp(k, d)); }
        }
        "POINT" => for (k, d) in [("x", 0.0), ("y", 0.0), ("alpha", 1.0), ("rotation", 0.0)] { set(k, lerp(k, d)); },
        "LINE_SEGMENT" => set("alpha", lerp("alpha", 1.0)),
        "COLLISION_BODY" => for k in ["head", "hipWidth", "hipXOffset", "hipYOffset", "foot"] { set(k, lerp(k, 0.0)); },
        _ => {}
    }
    s
}

fn compile_symbol(s: &Value, ltype: &str, group: &str, placed: &HashMap<(String, String), Placed>) -> Result<Value> {
    let alpha = num_or_null(s, "alpha");
    Ok(match ltype {
        "IMAGE" => {
            let guid = s["imageAsset"].as_str().unwrap_or("");
            let p = placed.get(&(group.to_string(), guid.to_string())).ok_or_else(|| anyhow!("image {guid} was not packed into sheet {group}"))?;
            let (sx, sy) = (num(s, "scaleX", 1.0), num(s, "scaleY", 1.0));
            // the trim moved the picture's corner in its own axes; the keyframe places the
            // picture already scaled and turned, so the move is scaled and turned the same way
            let rot = num(s, "rotation", 0.0).to_radians();
            let (dx, dy) = (p.trim_x * sx, p.trim_y * sy);
            // libm's, not the platform's: the same bytes from every build, the browser's included
            let (cos, sin) = (libm::cos(rot), libm::sin(rot));
            let (ox, oy) = (cos * dx - sin * dy, sin * dx + cos * dy);
            json!({ "data": [
                num(s, "x", 0.0) + ox, num(s, "y", 0.0) + oy,
                if alpha.is_null() { json!(1) } else { alpha }, num(s, "pivotX", 0.0), num(s, "pivotY", 0.0),
                num(s, "rotation", 0.0), sx, sy, p.sheet, p.frame,
            ], "metadata": fm_meta(s) })
        }
        "COLLISION_BOX" => json!({ "color": s.get("color").cloned().unwrap_or(Value::Null), "data": [
            num(s, "x", 0.0), num(s, "y", 0.0), alpha, num(s, "pivotX", 0.0), num(s, "pivotY", 0.0),
            num(s, "rotation", 0.0), num(s, "scaleX", 1.0), num(s, "scaleY", 1.0),
        ], "metadata": fm_meta(s) }),
        "COLLISION_BODY" => json!({ "color": s.get("color").cloned().unwrap_or(Value::Null), "data": [
            num(s, "head", 0.0), num(s, "hipWidth", 0.0), num(s, "hipXOffset", 0.0), num(s, "hipYOffset", 0.0), num(s, "foot", 0.0),
        ], "metadata": fm_meta(s) }),
        "POINT" => json!({ "color": s.get("color").cloned().unwrap_or(Value::Null), "data": [
            num(s, "x", 0.0), num(s, "y", 0.0), if alpha.is_null() { json!(1) } else { alpha }, num(s, "rotation", 0.0),
        ], "metadata": fm_meta(s) }),
        "LINE_SEGMENT" => json!({ "color": s.get("color").cloned().unwrap_or(Value::Null),
            "data": [ if alpha.is_null() { json!(1) } else { alpha } ], "metadata": fm_meta(s),
            "points": s.get("points").cloned().unwrap_or_else(|| json!([])) }),
        other => bail!("pack: no compiled form for a {other} symbol"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a picture over several bands, with every kind of pixel a sheet has
    fn picture(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let v = x.wrapping_mul(2654435761).wrapping_add(y.wrapping_mul(40503));
            let a = match (x + y) % 5 { 0 => 0, 1 => 255, _ => (v >> 24) as u8 };
            image::Rgba([(v >> 8) as u8, (v >> 16) as u8, v as u8, a])
        })
    }

    #[test]
    fn a_tweened_keyframe_plays_one_eased_frame_per_frame() {
        let e = json!({
            "id": "t", "guid": "g", "animations": [{ "name": "a", "layers": ["L"] }],
            "layers": [{ "$id": "L", "name": "p", "type": "POINT", "keyframes": ["k1", "k2"] }],
            "keyframes": [
                { "$id": "k1", "length": 4, "symbol": "s1", "tweened": true, "tweenType": "LINEAR" },
                { "$id": "k2", "length": 1, "symbol": "s2" },
            ],
            "symbols": [
                { "$id": "s1", "x": 0, "y": 0, "alpha": 1, "rotation": 0 },
                { "$id": "s2", "x": 8, "y": -4, "alpha": 0, "rotation": 90 },
            ],
        });
        let out = compile_entity(&e, "x", &HashMap::new(), false).expect("compiles");
        let kfs = out["animations"][0]["layers"][0]["keyframes"].as_array().unwrap();
        assert_eq!(kfs.len(), 5, "four frames of the tween and the keyframe it reaches");
        assert!(kfs.iter().take(4).all(|k| k["length"] == 1));
        let x: Vec<f64> = kfs.iter().map(|k| k["symbol"]["data"][0].as_f64().unwrap()).collect();
        assert_eq!(x, vec![0.0, 2.0, 4.0, 6.0, 8.0]);
        assert_eq!(kfs[2]["symbol"]["data"][3].as_f64().unwrap(), 45.0);
    }

    #[test]
    fn a_tween_step_holds_each_step_that_many_frames() {
        let e = json!({
            "id": "t", "guid": "g", "animations": [{ "name": "a", "layers": ["L"] }],
            "layers": [{ "$id": "L", "name": "p", "type": "POINT", "keyframes": ["k1", "k2"] }],
            "keyframes": [
                { "$id": "k1", "length": 8, "symbol": "s1", "tweened": true, "tweenType": "LINEAR", "pluginMetadata": { PEPTIDE_META: { "tweenStep": 3 } } },
                { "$id": "k2", "length": 1, "symbol": "s2" },
            ],
            "symbols": [{ "$id": "s1", "x": 0, "y": 0, "alpha": 1, "rotation": 0 }, { "$id": "s2", "x": 8, "y": 0, "alpha": 1, "rotation": 0 }],
        });
        let out = compile_entity(&e, "x", &HashMap::new(), false).expect("compiles");
        let kfs = out["animations"][0]["layers"][0]["keyframes"].as_array().unwrap();
        let seen: Vec<(u64, f64)> = kfs.iter().map(|k| (k["length"].as_u64().unwrap(), k["symbol"]["data"][0].as_f64().unwrap())).collect();
        assert_eq!(seen, vec![(3, 0.0), (3, 3.0), (2, 6.0), (1, 8.0)], "the same eight frames, moved on every third");
        assert!(kfs.iter().all(|k| k["metadata"] == json!({})), "the step itself stays out of the package");
        assert_eq!(tween_frame(&e["symbols"][0], &e["symbols"][1], "POINT", "LINEAR", 5, 8, 3)["x"], json!(3.0));
        // a box turning about its pivot, and a picture doing the same: the editor's page works these out alike
        let (a, b) = (json!({ "x": 0.0, "y": 0.0, "scaleX": 10.0, "scaleY": 6.0, "rotation": 0.0, "pivotX": 5.0, "pivotY": 3.0 }), json!({ "x": 8.0, "y": 2.0, "scaleX": 20.0, "scaleY": 6.0, "rotation": 90.0, "pivotX": 5.0, "pivotY": 3.0 }));
        let near = |v: &Value, k: &str, want: f64| assert!((v[k].as_f64().unwrap() - want).abs() < 0.005, "{k} is {} and should be {want}", v[k]);
        let boxed = tween_frame(&a, &b, "COLLISION_BOX", "EASE_OUT_QUAD", 1, 2, 1);
        near(&boxed, "x", 5.858); near(&boxed, "y", 0.233);
        let pictured = tween_frame(&a, &b, "IMAGE", "EASE_OUT_QUAD", 1, 2, 1);
        near(&pictured, "x", 25.645); near(&pictured, "y", -6.728);
    }

    #[test]
    fn eases_reach_their_ends_and_bend_the_middle() {
        for name in ["LINEAR", "EASE_IN_QUAD", "EASE_OUT_CUBIC", "EASE_IN_OUT_QUART", "EASE_IN_OUT_QUINT"] {
            let e = Ease::of(name);
            assert_eq!(e.at(2.0, 6.0, 0.0), 2.0, "{name}");
            assert!((e.at(2.0, 6.0, 1.0) - 6.0).abs() < 1e-9, "{name}");
        }
        assert_eq!(Ease::of("EASE_IN_QUAD").at(0.0, 1.0, 0.5), 0.25);
        assert_eq!(Ease::of("EASE_OUT_QUAD").at(0.0, 1.0, 0.5), 0.75);
        assert_eq!(Ease::of("whatever").at(0.0, 1.0, 0.5), 0.5);
    }

    #[test]
    fn a_turning_image_keeps_its_pivot_where_it_is() {
        // a picture turning a quarter about a pivot 10 to its right: the pivot stays put, so the
        // origin swings round it
        let a = json!({ "x": 0, "y": 0, "pivotX": 10, "pivotY": 0, "rotation": 0, "scaleX": 1, "scaleY": 1 });
        let b = json!({ "x": 10, "y": -10, "pivotX": 10, "pivotY": 0, "rotation": 90, "scaleX": 1, "scaleY": 1 });
        for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let (x, y) = tweened_position(&a, &b, t, Ease::Linear, false);
            let r = ((x - 10.0).powi(2) + y.powi(2)).sqrt();
            assert!((r - 10.0).abs() < 1e-9, "at {t} the origin stays 10 from the pivot ({x}, {y})");
        }
        assert_eq!(tweened_position(&a, &b, 1.0, Ease::Linear, false), (10.0, -10.0));
    }

    #[test]
    fn a_banded_png_decodes_to_the_same_pixels() {
        for (w, h) in [(1, 1), (37, 63), (64, 64), (130, PNG_BAND_ROWS as u32 * 3 + 5)] {
            let img = picture(w, h);
            let back = image::load_from_memory(&encode_png(&img, PNG_LEVEL)).expect("decodes").to_rgba8();
            assert_eq!(back, img, "{w}x{h}");
        }
    }

    #[test]
    fn a_max_effort_png_decodes_to_the_same_pixels_in_less_room() {
        let img = picture(130, PNG_BAND_ROWS as u32 * 2);
        let (fast, max) = (encode_png(&img, PNG_LEVEL), encode_png(&img, PNG_LEVEL_MAX));
        assert_eq!(image::load_from_memory(&max).expect("decodes").to_rgba8(), img);
        assert!(max.len() <= fast.len());
    }

    #[test]
    fn a_manifest_naming_what_the_package_lacks_is_warned_of() {
        let lib = Library {
            manifest: json!({ "resourceId": "r", "content": [
                { "id": "c", "aiId": "cAi", "costumesId": "other::pal", "scriptId": "gone", "name": "Not An Id" },
                { "id": "cAi", "scriptId": "" },
            ] }),
            manifest_meta: json!({ "guid": "m", "id": "manifest" }),
            ..Default::default()
        };
        assert_eq!(manifest_gaps(&lib, &[]), vec![r#"manifest: c's scriptId names "gone", which is not in the library"#.to_string()]);
        // a track names a sound: one of that id is packed, an entry of that id is no sound, and one kept out is said to be
        let sound = |id: &str, export: bool| Audio { meta: json!({ "id": id, "guid": id, "export": export }), format: "ogg".into(), bytes: Vec::new() };
        let lib = Library {
            manifest: json!({ "resourceId": "r", "content": [
                { "id": "tune", "audioId": "tune_audio" }, { "id": "own", "audioId": "own" }, { "id": "shy", "audioId": "quiet" },
            ] }),
            audio: vec![sound("tune_audio", true), sound("quiet", false)],
            ..Default::default()
        };
        assert_eq!(manifest_gaps(&lib, &[]), vec![
            r#"manifest: own's audioId names "own", which is not in the library"#.to_string(),
            r#"manifest: shy's audioId names "quiet", which its .meta keeps out of the package ("export": false)"#.to_string(),
        ]);
    }

    #[test]
    fn the_header_is_written_the_way_it_is_asked_for() {
        let lib = Library { manifest: json!({ "resourceId": "r", "content": [] }), manifest_meta: json!({ "guid": "m", "id": "manifest" }), ..Default::default() };
        let header = |h| {
            let b = build_timed(&lib, Options { header: h, ..Options::default() }, &|| 0.0).expect("builds").0.bytes;
            let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
            String::from_utf8(b[4..4 + n].to_vec()).unwrap()
        };
        let raw = header(HeaderText::Raw);
        let pretty = header(HeaderText::Pretty);
        assert!(pretty.contains("\n  \""));
        assert_eq!(serde_json::from_str::<Value>(&pretty).unwrap(), serde_json::from_str::<Value>(&raw).unwrap());
        assert_eq!(header(HeaderText::Base64).into_bytes(), base64(raw.as_bytes()));
        assert_eq!(base64(b"Ma"), b"TWE=");
        assert_eq!(base64(b"Man"), b"TWFu");
    }

    #[test]
    fn colours_round_as_the_editor_stores_them() {
        let mut img = RgbaImage::from_pixel(4, 1, image::Rgba([200, 100, 50, 8]));
        img.put_pixel(1, 0, image::Rgba([9, 9, 9, 0]));
        img.put_pixel(2, 0, image::Rgba([12, 34, 56, 255]));
        img.put_pixel(3, 0, image::Rgba([255, 255, 255, 1]));
        as_the_editor_stores(&mut img);
        // alpha 8 keeps eight shades: 200 -> 6/255 held -> 191
        assert_eq!(img.get_pixel(0, 0).0, [191, 96, 64, 8]);
        assert_eq!(img.get_pixel(1, 0).0, [0, 0, 0, 0]);
        assert_eq!(img.get_pixel(2, 0).0, [12, 34, 56, 255]);
        assert_eq!(img.get_pixel(3, 0).0, [255, 255, 255, 1]);
    }

    #[test]
    fn adler32_of_runs_joined_is_the_adler32_of_the_whole() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        for cut in [0, 1, 5552, 65521, 123_456, data.len()] {
            let (a, b) = data.split_at(cut);
            assert_eq!(adler32_combine(adler32(a), adler32(b), b.len()), adler32(&data), "cut at {cut}");
        }
    }

    #[test]
    fn the_same_library_builds_the_same_bytes_with_and_without_parallel_json() {
        let png = { let mut c = std::io::Cursor::new(Vec::new()); picture(40, 30).write_to(&mut c, image::ImageFormat::Png).unwrap(); c.into_inner() };
        let entity = json!({
            "id": "e", "guid": "g", "animations": [{ "name": "idle", "layers": ["l"] }],
            "layers": [{ "$id": "l", "type": "IMAGE", "name": "art", "keyframes": ["k"] }],
            "keyframes": [{ "$id": "k", "length": 2, "symbol": "s" }],
            "symbols": [{ "$id": "s", "type": "IMAGE", "imageAsset": "img", "x": 3.0, "y": 4.0, "rotation": 30.0 }],
        });
        let lib = Library {
            images: [("img".to_string(), png)].into_iter().collect(),
            entities: vec![entity],
            manifest: json!({ "resourceId": "pkg" }),
            manifest_meta: json!({ "guid": "m" }),
            ..Default::default()
        };
        let a = build_timed(&lib, Options { parallel_json: true, ..Options::default() }, &|| 0.0).unwrap().0;
        let b = build_timed(&lib, Options { parallel_json: false, ..Options::default() }, &|| 0.0).unwrap().0;
        assert_eq!(a.name, "pkg");
        assert_eq!(a.bytes, b.bytes);
    }
    #[test]
    fn a_missing_picture_packs_as_the_editors_placeholder_with_a_warning() {
        let entity = json!({
            "id": "e", "guid": "g", "animations": [{ "name": "idle", "layers": ["l"] }],
            "layers": [{ "$id": "l", "type": "IMAGE", "name": "art", "keyframes": ["k"] }],
            "keyframes": [{ "$id": "k", "length": 2, "symbol": "s" }],
            "symbols": [{ "$id": "s", "type": "IMAGE", "imageAsset": "gone" }],
        });
        let lib = Library { entities: vec![entity], manifest: json!({ "resourceId": "pkg" }), manifest_meta: json!({ "guid": "m" }), ..Default::default() };
        let built = build(&lib).expect("packs anyway");
        assert_eq!(built.warnings.len(), 1);
        assert!(built.warnings[0].contains("gone"));
        // the one sheet holds the placeholder: solid pink, 100 square
        let n = u32::from_be_bytes(built.bytes[..4].try_into().unwrap()) as usize;
        let head: Value = serde_json::from_slice(&built.bytes[4..4 + n]).unwrap();
        let sheet = &head["spritesheets"][0];
        let at = 4 + n + sheet["bytesOffset"].as_u64().unwrap() as usize;
        let png = &built.bytes[at..at + sheet["bytesLength"].as_u64().unwrap() as usize];
        let img = image::load_from_memory(png).unwrap().to_rgba8();
        assert_eq!(&sheet["frames"].as_array().unwrap()[2..4], &[json!(100), json!(100)]);
        assert_eq!(img.get_pixel(50, 50).0, [255, 20, 147, 255]);
    }
}

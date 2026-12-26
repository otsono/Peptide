//! engine_probe — read parallax/camera parameters and class schema LIVE out of the SSF2
//! executable, so Peptide carries no copyrighted engine code: the engine specifics are pulled
//! from `SSF2.swf` at runtime. (The Fraymakers side is pulled from `hlboot` in the GUI via
//! hlbc.) What we pull: the logical view size (`Main.m_width`/`m_height`), the SWF frame rate,
//! the camera-background config field schema, and the `BOUNDS_MODE`/`PAN_MODE`
//! string constants. SSF2's camera auto-derives each layer's pan rate from the view size.

use crate::abc_codec::{self, Abc, TraitKindData};

/// Everything pulled live from `SSF2.swf` for the stage/parallax preview.
#[derive(Debug, Default, Clone)]
pub struct Ssf2Engine {
    /// Logical view (`Main.m_width` / `m_height`), e.g. 640x360.
    pub view_w: u32,
    pub view_h: u32,
    /// SWF frame rate (fps).
    pub fps: Option<f32>,
    /// the camera-background mode constants: `(field, value)` e.g. `("BOUNDS_MODE","boundsMode")`.
    pub modes: Vec<(String, String)>,
    /// the camera-background config's instance fields (its schema).
    pub config_fields: Vec<String>,
}

/// Decompress `SSF2.swf` and parse every code block it holds. a build keeps its classes in one
/// block or in one block each, so a class is looked for across all of them ([`class_in`]).
/// Returns the SWF frame rate and the blocks. `None` if the SWF can't be read or holds no code.
/// Shared by [`ssf2_engine`] and [`ssf2_doctor`].
fn load_swf_abc(swf_bytes: &[u8]) -> Option<(f32, Vec<Abc>)> {
    let inner = crate::ssf::decompress(swf_bytes).ok()?;
    let buf = swf::decompress_swf(&inner[..]).ok()?;
    let parsed = swf::parse_swf(&buf).ok()?;
    let fps = parsed.header.frame_rate().to_f32();
    let blocks: Vec<Abc> = parsed.tags.iter().filter_map(|t| match t {
        swf::Tag::DoAbc2(a) => abc_codec::parse(a.data).ok(),
        swf::Tag::DoAbc(a) => abc_codec::parse(a).ok(),
        _ => None,
    }).collect();
    (!blocks.is_empty()).then_some((fps, blocks))
}

/// The block that declares a class, and the class's index in it.
fn class_in<'a>(blocks: &'a [Abc], name: &str) -> Option<(&'a Abc, usize)> {
    blocks.iter().find_map(|abc| abc.find_class_by_name(name).map(|ci| (abc, ci)))
}

/// Read `Main`'s logical view size out of its class initializer (`m_width` / `m_height`).
fn main_view_dims(blocks: &[Abc]) -> (Option<i64>, Option<i64>) {
    let (mut w, mut h) = (None, None);
    if let Some((abc, ci)) = class_in(blocks, "Main") {
        for_each_static(abc, ci, |name, c| match (name, c) {
            ("m_width", Const::Int(v)) => w = Some(*v),
            ("m_height", Const::Int(v)) => h = Some(*v),
            _ => {}
        });
    }
    (w, h)
}

/// The camera-background / parallax config class and the block declaring it,
/// under either its fully-qualified or bare name.
fn vcam_settings(blocks: &[Abc]) -> Option<(&Abc, usize)> {
    class_in(blocks, "com.mcleodgaming.ssf2.util.VcamBGSettings")
        .or_else(|| class_in(blocks, "VcamBGSettings"))
}

/// Pull [`Ssf2Engine`] out of `SSF2.swf` bytes. `None` if the SWF/ABC can't be read or `Main`'s
/// view dimensions aren't found.
pub fn ssf2_engine(swf_bytes: &[u8]) -> Option<Ssf2Engine> {
    let (fps, blocks) = load_swf_abc(swf_bytes)?;
    let fps = Some(fps);

    // Main.m_width / m_height
    let (view_w, view_h) = main_view_dims(&blocks);
    let (view_w, view_h) = (view_w.map(|v| v as u32), view_h.map(|v| v as u32));

    // the camera-background config schema + the mode string constants.
    let (mut modes, mut config_fields) = (Vec::new(), Vec::new());
    if let Some((abc, ci)) = vcam_settings(&blocks) {
        config_fields = slot_field_names(abc, ci);
        for_each_static(abc, ci, |name, c| {
            if let Const::Str(s) = c {
                if name.ends_with("_MODE") { modes.push((name.to_string(), s.clone())); }
            }
        });
    }

    Some(Ssf2Engine { view_w: view_w?, view_h: view_h?, fps, modes, config_fields })
}

/// One resolved/missing SSF2 engine symbol, for `peptide ssf2 doctor`.
pub struct EngineCheck {
    /// Subsystem grouping (e.g. `view`, `parallax`).
    pub group: &'static str,
    /// Human label of the symbol.
    pub label: &'static str,
    /// Why Peptide depends on it (shown when missing).
    pub why: &'static str,
    /// `true` -> the converter can't work without it; a miss is fatal.
    pub critical: bool,
    /// Whether it resolved against this SSF2 build.
    pub ok: bool,
}

/// Resolve, BY NAME, every `SSF2.swf` symbol Peptide's stage/parallax path depends on, and
/// report per-symbol pass/fail — the SSF2 analogue of the Fraymakers `doctor`. A recompiled SSF2
/// renumbers every class/trait, so a name lookup that still resolves means the build is
/// compatible. `None` only if the SWF/ABC can't be read at all.
pub fn ssf2_doctor(swf_bytes: &[u8]) -> Option<Vec<EngineCheck>> {
    let (fps, blocks) = load_swf_abc(swf_bytes)?;
    let mk = |group, label, why, critical, ok| EngineCheck { group, label, why, critical, ok };
    let mut checks = Vec::new();

    // view: Main + its view dims drive the stage scale and the parallax pan formula.
    let main = class_in(&blocks, "Main");
    checks.push(mk("view", "Main", "owns the logical view size", true, main.is_some()));
    let (w, h) = main_view_dims(&blocks);
    checks.push(mk("view", "Main.m_width", "view width drives the pan-rate formula", true, w.is_some()));
    checks.push(mk("view", "Main.m_height", "view height drives the vertical pan formula", true, h.is_some()));
    checks.push(mk("view", "SWF frame rate", "engine tick rate (physics + scaling)", false, fps > 0.0));

    // parallax: the camera-background config backs the preview (rare: ~1/110 stages).
    let vcam = vcam_settings(&blocks);
    checks.push(mk("parallax", "VcamBGSettings", "camera-background (parallax) config class", false, vcam.is_some()));
    let fields = vcam.map(|(abc, ci)| slot_field_names(abc, ci)).unwrap_or_default();
    checks.push(mk("parallax", "VcamBGSettings.xPanMultiplier", "per-layer pan-rate field", false,
        fields.iter().any(|f| f == "xPanMultiplier")));
    let mut has_mode = false;
    if let Some((abc, ci)) = vcam {
        for_each_static(abc, ci, |name, c| {
            if matches!(c, Const::Str(_)) && name.ends_with("_MODE") { has_mode = true; }
        });
    }
    checks.push(mk("parallax", "VcamBGSettings *_MODE consts", "PAN/BOUNDS mode string constants", false, has_mode));

    Some(checks)
}

/// Back-compat: just the view dims.
pub fn ssf2_view_dims(swf_bytes: &[u8]) -> Option<(u32, u32)> {
    ssf2_engine(swf_bytes).map(|e| (e.view_w, e.view_h))
}

fn body_for(abc: &Abc, method: u32) -> Option<&abc_codec::MethodBody> { abc.bodies.iter().find(|b| b.method == method) }

/// Instance Slot/Const field names of a class (its data schema), in declaration order.
fn slot_field_names(abc: &Abc, class_idx: usize) -> Vec<String> {
    abc.instances.get(class_idx).map(|inst| inst.traits.iter().filter_map(|t| {
        matches!(t.data, TraitKindData::Slot { .. } | TraitKindData::Const { .. })
            .then(|| abc.multiname_local(t.name)).flatten()
    }).collect()).unwrap_or_default()
}

/// A constant pushed by a `push*` op, or declared as a field's value.
enum Const { Int(i64), Str(String) }

/// Every constant a class gives its static fields, as `f(fieldName, const)`. a build states one
/// either on the field itself (its declared value) or in the class initializer's code, so both
/// are read: the declared values first, then whatever the initializer assigns.
fn for_each_static(abc: &Abc, class_idx: usize, mut f: impl FnMut(&str, &Const)) {
    let Some(class) = abc.classes.get(class_idx) else { return };
    for t in &class.traits {
        let (TraitKindData::Slot { vindex, vkind, .. } | TraitKindData::Const { vindex, vkind, .. }) = &t.data else { continue };
        let at = (*vindex as usize).checked_sub(1);
        let value = match vkind {
            0x03 => at.and_then(|k| abc.ints.get(k)).map(|v| Const::Int(*v as i64)),
            0x04 => at.and_then(|k| abc.uints.get(k)).map(|v| Const::Int(*v as i64)),
            // a whole number declared as a Number
            0x06 => at.and_then(|k| abc.doubles.get(k)).filter(|v| v.fract() == 0.0).map(|v| Const::Int(*v as i64)),
            0x01 => at.and_then(|k| abc.strings.get(k)).cloned().map(Const::Str),
            _ => None,
        };
        if let (Some(name), Some(v)) = (abc.multiname_local(t.name), value) { f(&name, &v); }
    }
    if let Some(body) = body_for(abc, class.cinit) { for_each_set(abc, &body.code, f); }
}

/// Walk an AVM2 method body, calling `f(propertyName, const)` for each `push<const> N; …
/// setproperty <name>` (the constant most recently pushed when a `setproperty` fires). Enough
/// to read `Main`'s int assignments + the camera-background config's mode strings.
fn for_each_set(abc: &Abc, code: &[u8], mut f: impl FnMut(&str, &Const)) {
    let mut last: Option<Const> = None;
    for (at, _) in crate::declared_write::instructions(code) {
        let n = crate::disasm::u30(code, &mut (at + 1));
        let k = (n as usize).checked_sub(1);
        match code[at] {
            0x24 => last = code.get(at + 1).map(|v| Const::Int(*v as i8 as i64)),               // pushbyte
            0x25 => last = Some(Const::Int(n as i16 as i64)),                                    // pushshort
            0x2d => last = k.and_then(|k| abc.ints.get(k)).map(|v| Const::Int(*v as i64)),       // pushint
            0x2e => last = k.and_then(|k| abc.uints.get(k)).map(|v| Const::Int(*v as i64)),      // pushuint
            0x2f => last = k.and_then(|k| abc.doubles.get(k)).filter(|v| v.fract() == 0.0).map(|v| Const::Int(*v as i64)), // pushdouble
            0x2c => last = k.and_then(|k| abc.strings.get(k)).cloned().map(Const::Str),          // pushstring
            // setproperty / initproperty <multiname>
            0x61 | 0x68 => if let (Some(name), Some(v)) = (abc.multiname_local(n), &last) { f(&name, v); },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_content::blocks;

    const MAIN: &str = "public static var m_width:int = 700; public static var m_height:uint = 300;";
    const CAMERA: &str = "public static const BOUNDS_MODE:String = \"kitBounds\"; public static const PAN_MODE:String = \"kitPan\"; public static const OTHER:String = \"no\"; \
        public var xPanMultiplier:Number = 0.5; public var kitField:String; public function kitMethod():void { }";

    /// a made-up game: the two classes the probe reads, in a block each or in one, 24.5 frames a second
    fn game(main: &str, camera: &str, split: bool) -> Vec<u8> {
        let class = |name: &str, members: &str| (!members.is_empty()).then(|| test_content::source(name, format!("package kit {{ public class {name} {{ {members} }} }}")));
        let sources: Vec<_> = [class("Main", main), class("VcamBGSettings", camera)].into_iter().flatten().collect();
        // (the first block of a movie is in the older tag, so the code is read from both)
        blocks::every_tag(&if split { sources.chunks(1).map(|s| blocks::block(&[], s)).collect() } else { vec![blocks::block(&[], &sources)] })
    }

    /// the size, rate, modes and fields are the ones the game's classes state, where each states it:
    /// on the field itself or in the class's own code, in whichever kind of number
    #[test]
    fn a_game_says_its_size_rate_and_camera() {
        let set = "public static var m_width:Number; public static var m_height:int; { m_height = 300; m_width = 700; }";
        for (main, split) in [(MAIN, false), (MAIN, true), (set, false), (set, true), ("public static const m_width:Number = 700; public static const m_height:Number = 300;", true)] {
            let game = game(main, CAMERA, split);
            for file in [test_content::container(&game), game] {
                let e = ssf2_engine(&file).expect(main);
                assert_eq!((e.view_w, e.view_h, e.fps), (700, 300, Some(24.5)), "{main}");
                assert_eq!(e.modes, [("BOUNDS_MODE", "kitBounds"), ("PAN_MODE", "kitPan")].map(|(a, b)| (a.to_string(), b.to_string())));
                assert_eq!(e.config_fields, ["xPanMultiplier", "kitField"]);
                assert_eq!(ssf2_view_dims(&file), Some((700, 300)));
            }
        }
    }

    #[test]
    fn a_game_without_a_size_or_code_says_nothing() {
        for main in ["", "public static var m_width:int = 700;", "public static var m_height:int = 300;"] { assert!(ssf2_engine(&game(main, CAMERA, true)).is_none(), "{main}"); }
        assert!(ssf2_engine(&blocks::every_tag(&[])).is_none() && ssf2_doctor(&blocks::every_tag(&[])).is_none() && ssf2_engine(b"no movie").is_none());
        // (a game with no camera of that kind still has its size)
        let e = ssf2_engine(&game(MAIN, "", false)).unwrap();
        assert_eq!((e.view_w, e.modes.len(), e.config_fields.len()), (700, 0, 0));
    }

    /// each check misses what a game leaves out and nothing else, and only its size is fatal
    #[test]
    fn the_doctor_names_what_is_missing() {
        let missing = |main: &str, camera: &str| -> Vec<(&str, bool)> { ssf2_doctor(&game(main, camera, false)).unwrap().into_iter().filter(|c| !c.ok).map(|c| (c.label, c.critical)).collect() };
        assert_eq!(missing(MAIN, CAMERA), []);
        assert_eq!(missing("public static var m_height:int = 300;", CAMERA), [("Main.m_width", true)]);
        assert_eq!(missing("public static var m_width:int = 700;", CAMERA), [("Main.m_height", true)]);
        assert_eq!(missing("", CAMERA), [("Main", true), ("Main.m_width", true), ("Main.m_height", true)]);
        assert_eq!(missing(MAIN, &CAMERA.replace("xPanMultiplier", "zPan")), [("VcamBGSettings.xPanMultiplier", false)]);
        assert_eq!(missing(MAIN, &CAMERA.replace("_MODE", "_KIND")), [("VcamBGSettings *_MODE consts", false)]);
        assert_eq!(missing(MAIN, ""), [("VcamBGSettings", false), ("VcamBGSettings.xPanMultiplier", false), ("VcamBGSettings *_MODE consts", false)]);
        assert_eq!(ssf2_doctor(&game(MAIN, CAMERA, false)).unwrap().len(), 7);
    }

    /// what a class's code gives a field is read past every instruction there is, as the number it is
    #[test]
    fn values_are_read_past_every_instruction() {
        use swf::avm2::types::{Index, Op};
        let mut abc = abc_codec::parse(&blocks::nothing()).unwrap();
        let said = abc.intern_string("kitSaid");
        let ns = { let s = abc.intern_string(""); abc.intern_namespace(abc_codec::NS_PACKAGE, s) };
        let name = { let s = abc.intern_string("v"); abc.intern_qname(ns, s) };
        (abc.ints, abc.uints, abc.doubles) = (vec![i32::MIN], vec![u32::MAX], vec![12.0]);
        let set = Op::SetProperty { index: Index::new(name) };
        let mut code = blocks::code(&[Op::PushByte { value: 0x9C }, set.clone(), Op::PushShort { value: -700 }, set.clone(), Op::PushInt { value: Index::new(1) }, set.clone(),
            Op::PushUint { value: Index::new(1) }, set.clone(), Op::PushDouble { value: Index::new(1) }, set.clone()]);
        for op in blocks::every_op() { code.extend(blocks::code(&[op, Op::PushString { value: Index::new(said) }, Op::InitProperty { index: Index::new(name) }])); }
        let mut got = Vec::new();
        for_each_set(&abc, &code, |n, c| got.push((n.to_string(), match c { Const::Int(v) => v.to_string(), Const::Str(s) => s.clone() })));
        let want: Vec<(String, String)> = ["-100", "-700", "-2147483648", "4294967295", "12"].into_iter().chain(blocks::every_op().iter().map(|_| "kitSaid")).map(|v| ("v".to_string(), v.to_string())).collect();
        assert_eq!(got, want);
    }
}

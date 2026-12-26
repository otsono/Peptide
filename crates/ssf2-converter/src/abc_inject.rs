//! abc_inject — an AVM2 bytecode assembler + injection helpers on top of
//! `abc_codec`. This is the SSF2-side analogue of the Fraymakers HashLink
//! patcher (`src/asm.rs` + `insert_ops_front`): it adds the strings /
//! namespaces / multinames it needs, emits opcodes, and splices a payload into
//! an existing method so injected ActionScript runs live.
//!
//! Offset safety: we PREPEND the payload to the target method body. Relative
//! branches (the only kind AVM2 uses for jumps) are unaffected by a uniform
//! shift of the whole body; only the absolute exception-table offsets
//! (from/to/target) need `+= prepend_len`, which we fix up.

use crate::abc_codec::*;
use std::path::Path;

// ── AVM2 opcodes we emit ──
const OP_GETLOCAL0: u8 = 0xD0;
const OP_PUSHSCOPE: u8 = 0x30;
const OP_POPSCOPE: u8 = 0x1D;
const OP_FINDPROPSTRICT: u8 = 0x5D;
const OP_GETLEX: u8 = 0x60;
const OP_PUSHSTRING: u8 = 0x2C;
const OP_CONSTRUCTPROP: u8 = 0x4A;
const OP_CALLPROPVOID: u8 = 0x4F;
const OP_GETPROPERTY: u8 = 0x66;
const OP_SETLOCAL: u8 = 0x63;
const OP_GETLOCAL: u8 = 0x62;
const OP_CALLPROPERTY: u8 = 0x46;
const OP_CONVERT_S: u8 = 0x70;
const OP_CONVERT_I: u8 = 0x73;
const OP_RETURNVOID: u8 = 0x47;
// branches + stack/value ops for the reflection dispatcher
const OP_JUMP: u8 = 0x10;
const OP_IFTRUE: u8 = 0x11;
const OP_IFFALSE: u8 = 0x12;
const OP_PUSHFALSE: u8 = 0x27;
const OP_IFSTRICTEQ: u8 = 0x19;
#[allow(dead_code)] const OP_IFSTRICTNE: u8 = 0x1A;
const OP_DUP: u8 = 0x2A;
const OP_SWAP: u8 = 0x2B;
const OP_POP: u8 = 0x29;
const OP_SETPROPERTY: u8 = 0x61;
#[allow(dead_code)] // kept for completeness of the opcode set
const OP_RETURNVALUE: u8 = 0x48;
const OP_PUSHBYTE: u8 = 0x24;
const OP_PUSHNULL: u8 = 0x20;
#[allow(dead_code)] const OP_GETGLOBALSCOPE: u8 = 0x64;
const OP_ADD: u8 = 0xA0;
const OP_CONVERT_D: u8 = 0x75;
const OP_PUSHTRUE: u8 = 0x26;
const OP_NEWARRAY: u8 = 0x56;
const OP_NEWOBJECT: u8 = 0x55;
const OP_PUSHSHORT: u8 = 0x25;
/// `istypelate`: pops (value, type) and pushes whether value is an instance of type. Used
/// to guard MovieClip-only / container-only properties in the NODE verb — reading
/// `currentFrame` off a Bitmap throws (display classes are sealed), which would abort the
/// whole command through the dispatcher's try and answer "ERR:" for an otherwise fine node.
const NS_PRIVATE: u8 = 0x05;
const OP_IFNE: u8 = 0x14;
const OP_THROW: u8 = 0x03;
const OP_ISTYPELATE: u8 = 0xB3;
const OP_IFGE: u8 = 0x18;
const OP_IFLE: u8 = 0x16;
const OP_IFEQ: u8 = 0x13;
const OP_LABEL: u8 = 0x09;

// AVM2 namespace kinds
const NS_PACKAGE: u8 = 0x16; // CONSTANT_PackageNamespace

// ── SSF2 engine namespaces (single source of truth) ──
// Every injected call into the live engine resolves its symbols BY NAME against one
// of these package namespaces, so a recompile of SSF2 survives as long as the symbol
// still exists. If SSF2 is ever repackaged, this is the one place the package paths
// change; `ssf2_manifest()` + `verify_symbols()` then flag any class/member that moved
// (run via `peptide ssf2 doctor` and the patch preflight) instead of silently breaking.
pub const SSF2_PKG: &str = "com.mcleodgaming.ssf2";              // Main (document class)
pub const SSF2_NS_CONTROLLERS: &str = "com.mcleodgaming.ssf2.controllers"; // GameController, Game, MenuController, PlayerSetting
pub const SSF2_NS_ENGINE: &str = "com.mcleodgaming.ssf2.engine"; // Character, StageData, AttackData/Object, Stats
pub const SSF2_NS_UTIL: &str = "com.mcleodgaming.ssf2.util";     // Controller, ControlsObject, ResourceManager
pub const SSF2_NS_ENUMS: &str = "com.mcleodgaming.ssf2.enums";   // Mode
pub const SSF2_NS_API: &str = "com.mcleodgaming.ssf2.api";       // SSF2API (the content-facing api)

/// The loader that opens one data package, and the two handlers it routes a failed open through.
/// Both are hooked so a package that fails names itself instead of vanishing.
pub const PEPTIDE_LOAD_LOG: &str = "peptideLoadLog";
/// The error most recently reported, so the same one passing outward is not reported again.
pub const PEPTIDE_LAST_ERR: &str = "peptideLastErr";
pub const SSF2_RESOURCE_CLASS: &str = "Resource";
pub const SSF2_RESOURCE_FILE_FIELD: &str = "CurrentFileName";
pub const SSF2_RESOURCE_ERROR_METHODS: [&str; 2] = ["initialLoadError", "loadError"];
pub const SSF2_RESOURCE_LOADER_FIELD: &str = "getLoader";
pub const SSF2_RESOURCE_LOAD_METHOD: &str = "load";

/// Where an extra package is registered from, and the table that doubles as its one-shot guard.
pub const SSF2_MENU_ENTRY_METHOD: &str = "showInitialMenu";
pub const SSF2_RESOURCE_POOL: &str = "poolHash";

/// The engine's resource-type values, as declared on its own resource class.
pub const SSF2_RESOURCE_TYPE_STAGE: u8 = 2;

/// The clip tree every stage package must have. The game walks these by name and does not check
/// as it goes, so a missing one surfaces as an undefined-value error with nothing naming it.
pub const SSF2_STAGE_CLIP: &str = "stageMC";
pub const SSF2_STAGE_PARTS: [&str; 3] = ["background", "terrain", "foreground"];

/// A tiny opcode emitter with the AVM2 u30 var-encoding + label/branch fixups.
#[derive(Default)]
struct Code {
    b: Vec<u8>,
    /// label id -> byte position (None until placed).
    labels: Vec<Option<usize>>,
    /// (position of the 3 s24 offset bytes, target label id).
    fixups: Vec<(usize, usize)>,
}
impl Code {
    fn op(&mut self, o: u8) { self.b.push(o); }
    /// Bytes emitted so far, for callers that need an offset into their own payload (an
    /// exception handler has to be pointed at, which means knowing where it lands).
    fn len(&self) -> usize { self.b.len() }
    fn u30(&mut self, mut v: u32) {
        loop {
            let mut byte = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 { byte |= 0x80; }
            self.b.push(byte);
            if v == 0 { break; }
        }
    }
    fn op_u30(&mut self, o: u8, a: u32) { self.op(o); self.u30(a); }
    fn op_u30_u30(&mut self, o: u8, a: u32, c: u32) { self.op(o); self.u30(a); self.u30(c); }

    /// Allocate a fresh label id.
    fn new_label(&mut self) -> usize { self.labels.push(None); self.labels.len() - 1 }
    /// Mark the current position as label `l`'s target.
    fn place(&mut self, l: usize) { self.labels[l] = Some(self.b.len()); }
    /// Byte position of a placed label (for exception-table from/to/target offsets).
    fn pos(&self, l: usize) -> u32 { self.labels[l].expect("unplaced label") as u32 }
    /// Emit a branch opcode `op` targeting label `l`. AVM2 s24 offset is relative
    /// to the byte AFTER the 3 offset bytes. Records a fixup resolved by `finish`.
    fn branch(&mut self, op: u8, l: usize) {
        self.b.push(op);
        let off_pos = self.b.len();
        self.fixups.push((off_pos, l));
        self.b.extend_from_slice(&[0, 0, 0]); // placeholder s24
    }
    /// Resolve all branch fixups; returns the finished bytecode.
    fn finish(mut self) -> Vec<u8> {
        for (off_pos, l) in &self.fixups {
            let target = self.labels[*l].expect("unplaced label");
            let next = off_pos + 3; // s24 is relative to the instruction AFTER the offset
            let delta = target as i64 - next as i64;
            let bytes = (delta as i32).to_le_bytes();
            self.b[*off_pos] = bytes[0];
            self.b[*off_pos + 1] = bytes[1];
            self.b[*off_pos + 2] = bytes[2];
        }
        self.b
    }
}

/// Prepend `payload` to a method body: splice it before the existing code and shift the
/// absolute exception-table offsets by the payload length. AVM2 branches are relative
/// (shift-invariant), so only the exception from/to/target need fixing. This is the one
/// home for the "inject at method entry" mechanics every `inject_*` helper relies on;
/// callers still set their own frame requirements (max_stack / max_scope_depth /
/// local_count) since those are payload-specific.
fn prepend_code(body: &mut MethodBody, payload: &[u8]) {
    let n = payload.len() as u32;
    let mut spliced = payload.to_vec();
    spliced.extend_from_slice(&body.code);
    body.code = spliced;
    // shift the absolute exception-table offsets by the prepend length (relative
    // branches are shift-invariant, so only from/to/target need fixing).
    for e in &mut body.exceptions { e.from += n; e.to += n; e.target += n; }
}

// ───────────────────────────── symbol manifest ─────────────────────────────
// The SSF2 analogue of src/manifest.rs (the Fraymakers side): the single table of
// every engine symbol the injected link + verbs depend on. Each is resolved BY NAME
// against the loaded SSF2 ABC, so a recompile of SSF2 survives as long as the symbol
// still exists. `verify_symbols` runs at the top of every patch (and `peptide ssf2
// doctor`): if a class or member has moved, the patch ABORTS with the missing symbol
// named, instead of producing a SWF whose injected calls fail silently at runtime.
//
// Any NEW SSF2 symbol an injection comes to depend on MUST be listed here.

/// Every code block of the game's main file. a build keeps all its classes in one block or
/// gives each class a block of its own, so nothing here assumes which: a class is looked for
/// across all of them, an injection works on the block that holds the class it hooks, and only
/// the blocks an injection touched are written back. names resolve at runtime across blocks, so
/// injected code may name any class from any block; what does not cross is a private name, which
/// belongs to the block that declares it ([`Blocks::doc_root`]).
pub struct Blocks {
    abcs: Vec<Abc>,
    touched: Vec<bool>,
    /// the document's public handle to itself, once an injection in another block needed one
    root_alias: bool,
}

/// How a block reaches the singleton the document keeps of itself: the namespace and name to
/// read off the document class. made by [`Blocks::doc_root`].
pub struct RootRef { kind: u8, ns: String, local: &'static str }

impl RootRef {
    pub fn qname(&self, abc: &mut Abc) -> u32 {
        let (s, n) = (abc.intern_string(&self.ns), abc.intern_string(self.local));
        let ns = abc.intern_namespace(self.kind, s);
        abc.intern_qname(ns, n)
    }
}

const ROOT_ALIAS: &str = "peptideRoot";

impl Blocks {
    pub fn new(abcs: Vec<Abc>) -> Self {
        Blocks { touched: vec![false; abcs.len()], abcs, root_alias: false }
    }
    pub fn len(&self) -> usize { self.abcs.len() }
    /// block `i`, to read.
    pub fn block(&self, i: usize) -> &Abc { &self.abcs[i] }
    /// block `i`, to change: it is written back.
    pub fn block_mut(&mut self, i: usize) -> &mut Abc { self.touched[i] = true; &mut self.abcs[i] }
    pub fn is_empty(&self) -> bool { self.abcs.is_empty() }

    /// Which block declares a class (by local or fully qualified name).
    pub fn index_of(&self, class: &str) -> Option<usize> {
        self.abcs.iter().position(|abc| abc.find_class_by_name(class).is_some())
    }

    /// The block that declares `class`, to be changed.
    pub fn holding(&mut self, class: &str) -> anyhow::Result<&mut Abc> {
        let i = self.index_of(class).ok_or_else(|| anyhow::anyhow!("class {class} not found"))?;
        self.touched[i] = true;
        Ok(&mut self.abcs[i])
    }

    /// The namespace (kind, name) a class declares `member` in: a method, getter, setter or
    /// slot, on the class or its instances, its own or inherited. walks the super chain across
    /// blocks and stops at the first super no block declares (a builtin).
    pub fn member_ns(&self, class: &str, member: &str) -> Option<(u8, String)> {
        let mut cur = class.to_string();
        for _ in 0..32 { // depth guard
            let bi = self.index_of(&cur)?;
            let abc = &self.abcs[bi];
            let ci = abc.find_class_by_name(&cur)?;
            let hit = abc.instances[ci].traits.iter().chain(&abc.classes[ci].traits)
                .find(|t| abc.multiname_local(t.name).as_deref() == Some(member));
            if let Some(t) = hit {
                let (Multiname::QName { ns, .. } | Multiname::QNameA { ns, .. }) = abc.multinames.get(t.name.checked_sub(1)? as usize)? else { return None };
                let ns = abc.namespaces.get(ns.checked_sub(1)? as usize)?;
                let name = if ns.name == 0 { String::new() } else { abc.strings.get(ns.name as usize - 1)?.clone() };
                return Some((ns.kind, name));
            }
            cur = abc.multiname_local(abc.instances[ci].super_name)?;
        }
        None
    }

    /// How code in `hook_class`'s block reaches the document's singleton of itself.
    ///
    /// the document keeps it under a PRIVATE name (the namespace is the class's own
    /// `package:Class`), and a public lookup of it throws. inside the document's own block that
    /// private name is the one to use. from another block it can't be: a private name belongs to
    /// the block that declares it. so the document is given a public static of its own, set as
    /// its constructor starts, and other blocks read that.
    pub fn doc_root(&mut self, doc_class: &str, hook_class: &str) -> anyhow::Result<RootRef> {
        let doc_bi = self.index_of(doc_class).ok_or_else(|| anyhow::anyhow!("class {doc_class} not found"))?;
        let hook_bi = self.index_of(hook_class).ok_or_else(|| anyhow::anyhow!("class {hook_class} not found"))?;
        let (pkg, local) = doc_class.rsplit_once('.').unwrap_or(("", doc_class));
        if doc_bi == hook_bi {
            return Ok(RootRef { kind: NS_PRIVATE, ns: format!("{pkg}:{local}"), local: "ROOT" });
        }
        // a build that declares it under a name other blocks can use needs no handle
        if let Some((kind, ns)) = self.member_ns(doc_class, "ROOT") {
            if kind != NS_PRIVATE { return Ok(RootRef { kind, ns, local: "ROOT" }); }
        }
        if !self.root_alias {
            let abc = self.holding(doc_class)?;
            let ci = abc.find_class_by_name(doc_class).ok_or_else(|| anyhow::anyhow!("class {doc_class} not found"))?;
            let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
            let mn_alias = { let s = abc.intern_string(ROOT_ALIAS); abc.intern_qname(pub_ns, s) };
            let mn_doc = doc_class_qname(abc, doc_class);
            abc.classes[ci].traits.push(Trait {
                name: mn_alias,
                kind_byte: 0x00, // Slot, no attrs
                data: TraitKindData::Slot { slot_id: 0, type_name: 0, vindex: 0, vkind: 0 },
                metadata: Vec::new(),
            });
            // Doc.peptideRoot = this, before anything else the constructor does
            let mut c = Code::default();
            c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
            c.op_u30(OP_GETLEX, mn_doc); c.op(OP_GETLOCAL0); c.op_u30(OP_SETPROPERTY, mn_alias);
            c.op(OP_POPSCOPE);
            let payload = c.finish();
            let iinit = abc.instances[ci].iinit;
            let body = abc.bodies.iter_mut().find(|b| b.method == iinit)
                .ok_or_else(|| anyhow::anyhow!("no method body for {doc_class}'s constructor"))?;
            prepend_code(body, &payload);
            body.max_stack = body.max_stack.max(2);
            body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
            self.root_alias = true;
        }
        Ok(RootRef { kind: NS_PACKAGE, ns: String::new(), local: ROOT_ALIAS })
    }
}

/// One SSF2 engine dependency: a class by local name, optionally a member on it.
pub struct Ssf2Symbol {
    /// Instance class local name (matched by `find_class_by_name`).
    pub class: &'static str,
    /// A method/getter/setter/slot the class must declare, or `None` for "class exists".
    pub member: Option<&'static str>,
    /// Subsystem, for grouping the doctor checklist.
    pub group: &'static str,
    /// Why we depend on it (shown when missing).
    pub why: &'static str,
    /// `true` → the patch can't function without it (a miss aborts); `false` → a loud
    /// warning but the patch proceeds (graceful-degradation site).
    pub critical: bool,
}

macro_rules! ssf2_sym {
    ($class:literal $(. $member:literal)?, $group:literal, $why:literal, $crit:literal) => {
        Ssf2Symbol { class: $class, member: ssf2_sym!(@m $($member)?), group: $group, why: $why, critical: $crit }
    };
    (@m $member:literal) => { Some($member) };
    (@m) => { None };
}

/// Every SSF2 class/member the injected link + command verbs resolve at runtime.
/// Grouped by the feature that needs them; keep in step with the `inject_*` helpers
/// and the host-side `Ssf2Target` verbs.
pub const SSF2_MANIFEST: &[Ssf2Symbol] = &[
    // ── document + boot hooks (resolved by name at patch time too) ──
    ssf2_sym!("Main",                              "boot", "document class: socket link + listeners attach to its ctor", true),
    ssf2_sym!("DisclaimerMenu"."checkDisclaimer",  "boot", "event-driven READY hook (boot-complete signal)", true),
    ssf2_sym!("MenuController"."showInitialMenu",  "boot", "quick-boot: rewritten to queue the match + skip menus", true),
    // ── socket link / match launch ──
    ssf2_sym!("GameController"."stageData",         "link", "the live match graph root (characters live under it)", true),
    ssf2_sym!("GameController"."currentGame",       "link", "the Game the spawn verbs build + startMatch reads", true),
    ssf2_sym!("GameController"."startMatch",        "link", "start the programmatically-built match", true),
    ssf2_sym!("MenuController"."disposeAllMenus",   "link", "tear menus down after a programmatic startMatch", true),
    ssf2_sym!("Game",                               "link", "constructed (N player slots) by the SPAWN verb", true),
    ssf2_sym!("Mode",                               "link", "Mode.VERSUS for the built Game", true),
    ssf2_sym!("ResourceManager"."queueResources",   "link", "queue stage + character resources to load", true),
    ssf2_sym!("ResourceManager"."load",             "link", "drive the in-context async resource load", true),
    ssf2_sym!("PlayerSetting"."character",          "link", "per-slot character id the match builds from", true),
    ssf2_sym!("Stats"."getStats",                   "link", "CharacterData lookup (makePlayer/ctor read it)", true),
    // ── live match graph (reflection link navigation) ──
    ssf2_sym!("StageData"."Characters",             "reflect", "per-player character nodes (p0..p3 resolve through it)", true),
    ssf2_sym!("StageData"."Players",                "reflect", "the fighters by player number: p0 is player 1, as on fraymakers", true),
    ssf2_sym!("Character"."getDamage",              "reflect", "matchStatus + dmg/info read the damage percent", false),
    // ── input injection (hold/seq/scenario) ──
    ssf2_sym!("Controller"."getControlStatus",      "input", "per-frame input read we prepend the applicator to", true),
    ssf2_sym!("Character"."ControlSettings",        "input", "public getter to the player's Controller (targeting)", true),
    ssf2_sym!("ControlsObject"."controls",          "input", "the control bitmask the applicator writes per frame", true),
    ssf2_sym!("Character"."setState",               "input", "scenario's toState(STAND) lowering", false),
    // ── addCharacter (live add into a reserved slot) ──
    ssf2_sym!("StageData"."activateCharacters",     "addchar", "re-activate after constructing the added Character", true),
    ssf2_sym!("StageData"."deactivateCharacters",   "addchar", "bracket the construct like makePlayer does", true),
    ssf2_sym!("Character",                           "addchar", "constructed directly (its ctor self-registers)", true),
    ssf2_sym!("PlayerSetting"."exist",              "addchar", "reserved-slot flag flipped true when filled", true),
    // ── tune (mutate a move's stored hitbox stats) ──
    ssf2_sym!("Character"."AttackDataObj",          "tune", "protected getter to the AttackData (move table)", true),
    ssf2_sym!("AttackData"."getAttack",             "tune", "look up a move's AttackObject by name", true),
    ssf2_sym!("AttackObject"."AttackBoxes",         "tune", "the move's stored attack boxes (string-keyed)", true),
    ssf2_sym!("AttackDamage"."Damage",              "tune", "a stored box's mutable stat setter (Damage/KBConstant/…)", true),
];

/// Does class index `ci` (or any of its superclasses) declare a trait named `member`
/// (method/getter/setter/slot)? Walks the super chain so inherited members resolve
/// (e.g. `AttackDataObj`/`getDamage` live on `InteractiveSprite`, the parent of
/// `Character`). Stops at the first super that isn't a user class (a builtin like
/// Object/Sprite), and guards against cycles.
fn class_has_member(blocks: &Blocks, class: &str, member: &str) -> bool {
    blocks.member_ns(class, member).is_some()
}

/// Resolve each manifest symbol against `abc`, returning `(symbol, resolved?)` for the
/// doctor checklist and the patch preflight.
pub fn verify_symbols(blocks: &Blocks) -> Vec<(&'static Ssf2Symbol, bool)> {
    SSF2_MANIFEST.iter().map(|s| {
        let ok = blocks.index_of(s.class).is_some()
            && s.member.map(|m| class_has_member(blocks, s.class, m)).unwrap_or(true);
        (s, ok)
    }).collect()
}

/// Patch preflight: abort if any CRITICAL manifest symbol is missing, naming what moved
/// (and why) so a SSF2 layout change fails loudly instead of corrupting the patch.
pub fn preflight(blocks: &Blocks) -> anyhow::Result<()> {
    let missing: Vec<String> = verify_symbols(blocks).into_iter()
        .filter(|(s, ok)| s.critical && !ok)
        .map(|(s, _)| match s.member {
            Some(m) => format!("  {}.{} — {}", s.class, m, s.why),
            None => format!("  {} — {}", s.class, s.why),
        })
        .collect();
    if missing.is_empty() { return Ok(()); }
    anyhow::bail!(
        "SSF2 symbol preflight failed — {} critical engine symbol(s) moved or were renamed \
         (SSF2 likely updated). Peptide resolves these by name; update SSF2_MANIFEST + the \
         inject_* helpers to the new names:\n{}",
        missing.len(), missing.join("\n")
    )
}

/// Resolved multiname indices for the AIR filesystem API we call.
struct FsApi {
    file: u32,        // QName(flash.filesystem, "File")
    file_stream: u32, // QName(flash.filesystem, "FileStream")
    file_mode: u32,   // QName(flash.filesystem, "FileMode")
    write_prop: u32,  // QName(public, "WRITE")
    open: u32,        // QName(public, "open")
    write_utf: u32,   // QName(public, "writeUTFBytes")
    close: u32,       // QName(public, "close")
    write_bytes: u32, // QName(public, "writeBytes") — binary payloads (a captured frame)
    bitmap_data: u32, // QName(flash.display, "BitmapData")
    png_opts: u32,    // QName(flash.display, "PNGEncoderOptions")
    rectangle: u32,   // QName(flash.geom, "Rectangle")
    draw: u32,        // QName(public, "draw")
    encode: u32,      // QName(public, "encode")
    transform: u32,   // QName(public, "transform")
    matrix: u32,      // QName(public, "matrix")
}

fn intern_fs_api(abc: &mut Abc) -> FsApi {
    let fs_ns_name = abc.intern_string("flash.filesystem");
    let fs_ns = abc.intern_namespace(NS_PACKAGE, fs_ns_name);
    let pub_ns_name = abc.intern_string("");
    let pub_ns = abc.intern_namespace(NS_PACKAGE, pub_ns_name);
    let n_file = abc.intern_string("File");
    let disp_ns_name = abc.intern_string("flash.display");
    let disp_ns = abc.intern_namespace(NS_PACKAGE, disp_ns_name);
    let geom_ns_name = abc.intern_string("flash.geom");
    let geom_ns = abc.intern_namespace(NS_PACKAGE, geom_ns_name);
    let n_fs = abc.intern_string("FileStream");
    let n_fm = abc.intern_string("FileMode");
    let n_write = abc.intern_string("WRITE");
    let n_open = abc.intern_string("open");
    let n_wub = abc.intern_string("writeUTFBytes");
    let n_close = abc.intern_string("close");
    let n_wb = abc.intern_string("writeBytes");
    let n_bd = abc.intern_string("BitmapData");
    let n_po = abc.intern_string("PNGEncoderOptions");
    let n_rect = abc.intern_string("Rectangle");
    let n_draw = abc.intern_string("draw");
    let n_enc = abc.intern_string("encode");
    let n_tr = abc.intern_string("transform");
    let n_mx = abc.intern_string("matrix");
    FsApi {
        file: abc.intern_qname(fs_ns, n_file),
        file_stream: abc.intern_qname(fs_ns, n_fs),
        file_mode: abc.intern_qname(fs_ns, n_fm),
        write_prop: abc.intern_qname(pub_ns, n_write),
        open: abc.intern_qname(pub_ns, n_open),
        write_utf: abc.intern_qname(pub_ns, n_wub),
        close: abc.intern_qname(pub_ns, n_close),
        write_bytes: abc.intern_qname(pub_ns, n_wb),
        bitmap_data: abc.intern_qname(disp_ns, n_bd),
        png_opts: abc.intern_qname(disp_ns, n_po),
        rectangle: abc.intern_qname(geom_ns, n_rect),
        draw: abc.intern_qname(pub_ns, n_draw),
        encode: abc.intern_qname(pub_ns, n_enc),
        transform: abc.intern_qname(pub_ns, n_tr),
        matrix: abc.intern_qname(pub_ns, n_mx),
    }
}

/// Emit the payload:
///   var f = new File(<native_path>);
///   var fs = new FileStream();
///   fs.open(f, FileMode.WRITE);
///   fs.writeUTFBytes(<content>);
///   fs.close();
/// using two scratch locals (l_file, l_fs). Wrapped in getlocal0/pushscope ..
/// popscope so global names resolve when prepended to the method entry (before
/// the method's own pushscope).
fn emit_marker_payload(abc: &mut Abc, native_path: &str, content: &str, l_file: u32, l_fs: u32) -> Vec<u8> {
    let api = intern_fs_api(abc);
    let s_path = abc.intern_string(native_path);
    let s_content = abc.intern_string(content);

    let mut c = Code::default();
    // establish a scope so findpropstrict/getlex resolve top-level definitions
    c.op(OP_GETLOCAL0);
    c.op(OP_PUSHSCOPE);
    // f = new File(path)
    c.op_u30(OP_FINDPROPSTRICT, api.file);
    c.op_u30(OP_PUSHSTRING, s_path);
    c.op_u30_u30(OP_CONSTRUCTPROP, api.file, 1);
    c.op_u30(OP_SETLOCAL, l_file);
    // fs = new FileStream()
    c.op_u30(OP_FINDPROPSTRICT, api.file_stream);
    c.op_u30_u30(OP_CONSTRUCTPROP, api.file_stream, 0);
    c.op_u30(OP_SETLOCAL, l_fs);
    // fs.open(f, FileMode.WRITE)
    c.op_u30(OP_GETLOCAL, l_fs);
    c.op_u30(OP_GETLOCAL, l_file);
    c.op_u30(OP_GETLEX, api.file_mode);
    c.op_u30(OP_GETPROPERTY, api.write_prop);
    c.op_u30_u30(OP_CALLPROPVOID, api.open, 2);
    // fs.writeUTFBytes(content)
    c.op_u30(OP_GETLOCAL, l_fs);
    c.op_u30(OP_PUSHSTRING, s_content);
    c.op_u30_u30(OP_CALLPROPVOID, api.write_utf, 1);
    // fs.close()
    c.op_u30(OP_GETLOCAL, l_fs);
    c.op_u30_u30(OP_CALLPROPVOID, api.close, 0);
    // restore scope
    c.op(OP_POPSCOPE);
    c.b
}

/// Inject a "write marker file on startup" payload into the document class
/// constructor (`Main`). Returns Ok(()) on success. This is the smoke test that
/// proves injected AVM2 code runs in the live engine.
pub fn inject_startup_marker(blocks: &mut Blocks, doc_class_local: &str, native_path: &str, content: &str) -> anyhow::Result<()> {
    let abc = blocks.holding(doc_class_local)?;
    // Locate the document class and its constructor (iinit) method body.
    let ci = abc.find_class_by_name(doc_class_local)
        .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;
    let iinit = abc.instances[ci].iinit;

    // scratch locals at the end of the current frame
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit)
        .ok_or_else(|| anyhow::anyhow!("no method body for {doc_class_local} iinit (method {iinit})"))?;
    let l_file = abc.bodies[body_idx].local_count;
    let l_fs = l_file + 1;

    let payload = emit_marker_payload(abc, native_path, content, l_file, l_fs);

    let body = &mut abc.bodies[body_idx];
    // prepend payload
    prepend_code(body, &payload);
    // bump frame requirements
    body.local_count = l_fs + 1;
    body.max_stack = body.max_stack.max(4);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    // fix absolute exception offsets (relative branches are shift-invariant)
    Ok(())
}

/// Inject a per-frame heartbeat: add a handler method that writes the current
/// `getTimer()` value to `native_path` every frame, and install it as an
/// ENTER_FRAME listener on the document object from its constructor. Proves
/// repeated (per-frame) injected execution — the transport linchpin for the
/// full command loop. Returns Ok(()) on success.
pub fn inject_enterframe_heartbeat(blocks: &mut Blocks, doc_class_local: &str, native_path: &str) -> anyhow::Result<()> {
    let abc = blocks.holding(doc_class_local)?;
    let ci = abc.find_class_by_name(doc_class_local)
        .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;

    // ── multinames we need ──
    let fs_ns_name = abc.intern_string("flash.filesystem");
    let fs_ns = abc.intern_namespace(NS_PACKAGE, fs_ns_name);
    let utils_ns_name = abc.intern_string("flash.utils");
    let utils_ns = abc.intern_namespace(NS_PACKAGE, utils_ns_name);
    let events_ns_name = abc.intern_string("flash.events");
    let events_ns = abc.intern_namespace(NS_PACKAGE, events_ns_name);
    let pub_ns_name = abc.intern_string("");
    let pub_ns = abc.intern_namespace(NS_PACKAGE, pub_ns_name);

    let n_file = abc.intern_string("File"); let mn_file = abc.intern_qname(fs_ns, n_file);
    let n_fstream = abc.intern_string("FileStream"); let mn_fstream = abc.intern_qname(fs_ns, n_fstream);
    let n_fmode = abc.intern_string("FileMode"); let mn_fmode = abc.intern_qname(fs_ns, n_fmode);
    let n_write = abc.intern_string("WRITE"); let mn_write = abc.intern_qname(pub_ns, n_write);
    let n_open = abc.intern_string("open"); let mn_open = abc.intern_qname(pub_ns, n_open);
    let n_wub = abc.intern_string("writeUTFBytes"); let mn_wub = abc.intern_qname(pub_ns, n_wub);
    let n_close = abc.intern_string("close"); let mn_close = abc.intern_qname(pub_ns, n_close);
    let n_gettimer = abc.intern_string("getTimer"); let mn_gettimer = abc.intern_qname(utils_ns, n_gettimer);
    let n_event = abc.intern_string("Event"); let mn_event = abc.intern_qname(events_ns, n_event);
    let n_enterframe = abc.intern_string("ENTER_FRAME"); let mn_enterframe = abc.intern_qname(pub_ns, n_enterframe);
    let n_addel = abc.intern_string("addEventListener"); let mn_addel = abc.intern_qname(pub_ns, n_addel);
    let n_tick = abc.intern_string("peptideLinkTick"); let mn_tick = abc.intern_qname(pub_ns, n_tick);
    let s_path = abc.intern_string(native_path);

    // ── the handler method body (this=local0, event=local1, file=local2, fs=local3) ──
    let (l_file, l_fs) = (2u32, 3u32);
    let mut h = Code::default();
    h.op(OP_GETLOCAL0); h.op(OP_PUSHSCOPE);
    h.op_u30(OP_FINDPROPSTRICT, mn_file); h.op_u30(OP_PUSHSTRING, s_path); h.op_u30_u30(OP_CONSTRUCTPROP, mn_file, 1); h.op_u30(OP_SETLOCAL, l_file);
    h.op_u30(OP_FINDPROPSTRICT, mn_fstream); h.op_u30_u30(OP_CONSTRUCTPROP, mn_fstream, 0); h.op_u30(OP_SETLOCAL, l_fs);
    h.op_u30(OP_GETLOCAL, l_fs); h.op_u30(OP_GETLOCAL, l_file); h.op_u30(OP_GETLEX, mn_fmode); h.op_u30(OP_GETPROPERTY, mn_write); h.op_u30_u30(OP_CALLPROPVOID, mn_open, 2);
    h.op_u30(OP_GETLOCAL, l_fs);
    // String(getTimer())
    h.op_u30(OP_FINDPROPSTRICT, mn_gettimer); h.op_u30_u30(OP_CALLPROPERTY, mn_gettimer, 0); h.op(OP_CONVERT_S);
    h.op_u30_u30(OP_CALLPROPVOID, mn_wub, 1);
    h.op_u30(OP_GETLOCAL, l_fs); h.op_u30_u30(OP_CALLPROPVOID, mn_close, 0);
    h.op(OP_RETURNVOID);

    let handler_method = abc.add_method(MethodInfo {
        param_types: vec![0],   // (event:*)
        return_type: 0,         // :void/*
        name: n_tick,
        flags: 0,
        options: Vec::new(),
        param_names: Vec::new(),
    });
    abc.add_body(MethodBody {
        method: handler_method,
        max_stack: 4,
        local_count: 4,
        init_scope_depth: 0,
        max_scope_depth: 2,
        code: h.b,
        exceptions: Vec::new(),
        traits: Vec::new(),
    });
    abc.add_instance_method_trait(ci, mn_tick, handler_method);

    // ── install listener: prepend to the constructor ──
    //   this.addEventListener(Event.ENTER_FRAME, this.peptideLinkTick)
    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op(OP_GETLOCAL0);                       // receiver = this
    c.op_u30(OP_GETLEX, mn_event); c.op_u30(OP_GETPROPERTY, mn_enterframe); // Event.ENTER_FRAME
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_tick);                  // this.peptideLinkTick (bound)
    c.op_u30_u30(OP_CALLPROPVOID, mn_addel, 2);
    c.op(OP_POPSCOPE);
    let payload = c.b;

    let iinit = abc.instances[ci].iinit;
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit)
        .ok_or_else(|| anyhow::anyhow!("no ctor body for {doc_class_local}"))?;
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(3);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Inject a per-frame command channel: each frame the handler reads `cmd_path`
/// (host writes commands there; the host guarantees the file exists so no branch
/// is needed) and writes the bytes back to `resp_path`. This proves the
/// bidirectional host→engine→host transport — the foundation of the command
/// loop. (Expanding past echo to reflection dispatch is added vocabulary on the
/// same mechanism.)
pub fn inject_command_channel(blocks: &mut Blocks, doc_class_local: &str, cmd_path: &str, resp_path: &str) -> anyhow::Result<()> {
    let abc = blocks.holding(doc_class_local)?;
    let ci = abc.find_class_by_name(doc_class_local)
        .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;

    let fs_ns = { let s = abc.intern_string("flash.filesystem"); abc.intern_namespace(NS_PACKAGE, s) };
    let events_ns = { let s = abc.intern_string("flash.events"); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_file = q(abc, fs_ns, "File");
    let mn_fstream = q(abc, fs_ns, "FileStream");
    let mn_fmode = q(abc, fs_ns, "FileMode");
    let mn_read = q(abc, pub_ns, "READ");
    let mn_write = q(abc, pub_ns, "WRITE");
    let mn_open = q(abc, pub_ns, "open");
    let mn_close = q(abc, pub_ns, "close");
    let mn_bytesavail = q(abc, pub_ns, "bytesAvailable");
    let mn_readutf = q(abc, pub_ns, "readUTFBytes");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_event = q(abc, events_ns, "Event");
    let mn_enterframe = q(abc, pub_ns, "ENTER_FRAME");
    let mn_addel = q(abc, pub_ns, "addEventListener");
    let mn_tick = q(abc, pub_ns, "peptideLinkTick");
    let n_tick = abc.intern_string("peptideLinkTick");
    let s_cmd = abc.intern_string(cmd_path);
    let s_resp = abc.intern_string(resp_path);

    // handler frame: this=0, event=1, file=2, fs=3, str=4
    let (l_file, l_fs, l_str) = (2u32, 3u32, 4u32);
    let mut h = Code::default();
    h.op(OP_GETLOCAL0); h.op(OP_PUSHSCOPE);
    // read: f=new File(cmd); fs=new FileStream(); fs.open(f, READ);
    h.op_u30(OP_FINDPROPSTRICT, mn_file); h.op_u30(OP_PUSHSTRING, s_cmd); h.op_u30_u30(OP_CONSTRUCTPROP, mn_file, 1); h.op_u30(OP_SETLOCAL, l_file);
    h.op_u30(OP_FINDPROPSTRICT, mn_fstream); h.op_u30_u30(OP_CONSTRUCTPROP, mn_fstream, 0); h.op_u30(OP_SETLOCAL, l_fs);
    h.op_u30(OP_GETLOCAL, l_fs); h.op_u30(OP_GETLOCAL, l_file); h.op_u30(OP_GETLEX, mn_fmode); h.op_u30(OP_GETPROPERTY, mn_read); h.op_u30_u30(OP_CALLPROPVOID, mn_open, 2);
    // str = fs.readUTFBytes(fs.bytesAvailable)
    h.op_u30(OP_GETLOCAL, l_fs);
    h.op_u30(OP_GETLOCAL, l_fs); h.op_u30(OP_GETPROPERTY, mn_bytesavail);
    h.op_u30_u30(OP_CALLPROPERTY, mn_readutf, 1); h.op_u30(OP_SETLOCAL, l_str);
    h.op_u30(OP_GETLOCAL, l_fs); h.op_u30_u30(OP_CALLPROPVOID, mn_close, 0);
    // write: f=new File(resp); fs=new FileStream(); fs.open(f, WRITE); fs.writeUTFBytes(str); fs.close()
    h.op_u30(OP_FINDPROPSTRICT, mn_file); h.op_u30(OP_PUSHSTRING, s_resp); h.op_u30_u30(OP_CONSTRUCTPROP, mn_file, 1); h.op_u30(OP_SETLOCAL, l_file);
    h.op_u30(OP_FINDPROPSTRICT, mn_fstream); h.op_u30_u30(OP_CONSTRUCTPROP, mn_fstream, 0); h.op_u30(OP_SETLOCAL, l_fs);
    h.op_u30(OP_GETLOCAL, l_fs); h.op_u30(OP_GETLOCAL, l_file); h.op_u30(OP_GETLEX, mn_fmode); h.op_u30(OP_GETPROPERTY, mn_write); h.op_u30_u30(OP_CALLPROPVOID, mn_open, 2);
    h.op_u30(OP_GETLOCAL, l_fs); h.op_u30(OP_GETLOCAL, l_str); h.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    h.op_u30(OP_GETLOCAL, l_fs); h.op_u30_u30(OP_CALLPROPVOID, mn_close, 0);
    h.op(OP_RETURNVOID);

    let handler = abc.add_method(MethodInfo { param_types: vec![0], return_type: 0, name: n_tick, flags: 0, options: vec![], param_names: vec![] });
    abc.add_body(MethodBody { method: handler, max_stack: 4, local_count: 5, init_scope_depth: 0, max_scope_depth: 2, code: h.b, exceptions: vec![], traits: vec![] });
    abc.add_instance_method_trait(ci, mn_tick, handler);

    // install listener in ctor
    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op(OP_GETLOCAL0);
    c.op_u30(OP_GETLEX, mn_event); c.op_u30(OP_GETPROPERTY, mn_enterframe);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_tick);
    c.op_u30_u30(OP_CALLPROPVOID, mn_addel, 2);
    c.op(OP_POPSCOPE);
    let payload = c.b;
    let iinit = abc.instances[ci].iinit;
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit).ok_or_else(|| anyhow::anyhow!("no ctor body"))?;
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(3);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Inject the full reflection dispatcher over an ASYNC TCP SOCKET (flash.net.Socket)
/// — the AVM2 transport that mirrors the Fraymakers loopback socket. The added
/// `peptideOnData` handler fires on `socketData` events (NOT every frame), reads one
/// "<seq>\t<verb>\t<a1>\t<a2>" command, acts via reflection on a persistent
/// `peptideCur` register, and writes "<seq> <result>\n" back over the socket:
///   PING            -> "pong"
///   ROOT            -> cur = this (the document); "ok"
///   GET   <name>    -> cur = cur[name]            (property by runtime name); "ok"
///   IDX   <n>       -> cur = cur[Number(n)]       (array/index access); "ok"
///   CALL  <name>    -> cur = cur.name()           (0-arg method, e.g. getX); "ok"
///   CALL1 <name> <n>-> cur = cur.name(Number(n))  (1-arg, e.g. setYSpeed); "ok"
///   CALLSN <name> <s>|<n> -> cur = cur.name(s, Number(n)) (a string key and a number); "ok"
///   READ            -> String(cur)
/// Event-driven IO is the whole point: the handler runs ONLY when the host sends a
/// command, so it never does per-frame blocking IO and therefore never starves
/// SSF2's async resource loader (the flaw of the old per-frame FileStream link).
/// That also removes the need for the execute-once guard. The engine dials into the
/// host's loopback server at `host:port` from the document ctor.
/// Find an existing `QName` multiname in the pool by local name, preferring one whose
/// qualified name mentions `prefer_owner` — so a protected-namespace member is reused by
/// exact (ns, name) match (runtime callproperty resolves by exact match) rather than
/// forged public.
fn find_qname_by_local_owned(abc: &Abc, local: &str, prefer_owner: &str) -> Option<u32> {
    let mut fallback = None;
    for (i, mn) in abc.multinames.iter().enumerate() {
        let idx = i as u32 + 1;
        if matches!(mn, Multiname::QName { .. }) && abc.multiname_local(idx).as_deref() == Some(local) {
            if abc.multiname_qualified(idx).map(|q| q.contains(prefer_owner)).unwrap_or(false) {
                return Some(idx);
            }
            fallback.get_or_insert(idx);
        }
    }
    fallback
}

pub fn inject_socket_link(blocks: &mut Blocks, doc_class_local: &str, host: &str, port: u16) -> anyhow::Result<()> {
    let attack_data_ns = blocks.member_ns("Character", "AttackDataObj");
    let abc = blocks.holding(doc_class_local)?;
    let ci = abc.find_class_by_name(doc_class_local)
        .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;

    // namespaces
    let net_ns = { let s = abc.intern_string("flash.net"); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    // flash.net.Socket — async TCP. read/writeUTFBytes/flush/bytesAvailable/connect/addEventListener.
    let mn_socket = q(abc, net_ns, "Socket");
    let mn_bytesavail = q(abc, pub_ns, "bytesAvailable");
    let mn_readutf = q(abc, pub_ns, "readUTFBytes");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_flush = q(abc, pub_ns, "flush");
    let mn_connect = q(abc, pub_ns, "connect");
    let mn_addel = q(abc, pub_ns, "addEventListener");
    let mn_split = q(abc, pub_ns, "split");
    let mn_cur = q(abc, pub_ns, "peptideCur");
    let mn_sock = q(abc, pub_ns, "peptideSock");
    let mn_ondata = q(abc, pub_ns, "peptideOnData");
    let n_ondata = abc.intern_string("peptideOnData");
    // GameController static singleton (reaches the live match / characters)
    let ctrl_ns = { let s = abc.intern_string(SSF2_NS_CONTROLLERS); abc.intern_namespace(NS_PACKAGE, s) };
    let mn_gc = q(abc, ctrl_ns, "GameController");
    let s_v_gc = abc.intern_string("GC");
    let s_v_setp = abc.intern_string("SETP");
    // SPAWN: build Game(1, Mode.TRAINING) + set stage/char + GameController.startMatch
    let enums_ns = { let s = abc.intern_string(SSF2_NS_ENUMS); abc.intern_namespace(NS_PACKAGE, s) };
    let mn_game = q(abc, ctrl_ns, "Game");
    let mn_mode = q(abc, enums_ns, "Mode");
    let mn_versus = q(abc, pub_ns, "VERSUS");
    let mn_startmatch = q(abc, pub_ns, "startMatch");
    let mn_leveldata = q(abc, pub_ns, "LevelData");
    let mn_stage = q(abc, pub_ns, "stage");
    let mn_playersettings = q(abc, pub_ns, "PlayerSettings");
    let mn_character = q(abc, pub_ns, "character");
    let mn_human = q(abc, pub_ns, "human");
    let mn_costume = q(abc, pub_ns, "costume");
    let s_v_spawn = abc.intern_string("SPAWN");
    let s_spawned = abc.intern_string("spawned");
    // resource preload verbs (QUEUE ids, LOADNEXT kicks the async loader, LOADED reports done)
    let util_ns = { let s = abc.intern_string(SSF2_NS_UTIL); abc.intern_namespace(NS_PACKAGE, s) };
    let mn_rm = q(abc, util_ns, "ResourceManager");
    let mn_queueresources = q(abc, pub_ns, "queueResources");
    let mn_loadnext = q(abc, pub_ns, "loadNext");
    let mn_isfullyloaded = q(abc, pub_ns, "isFullyLoaded");
    let s_v_queue = abc.intern_string("QUEUE");
    // multiplayer host-orchestration primitives (no in-bytecode loop): set a STRING
    // property (SETP coerces to Number), queue ONE resource id, and (re)load the queue.
    let s_v_sets = abc.intern_string("SETS");
    let s_v_queue1 = abc.intern_string("QUEUE1");
    let s_v_mload = abc.intern_string("MLOAD");
    let s_v_loadnext = abc.intern_string("LOADNEXT");
    let s_v_loaded = abc.intern_string("LOADED");
    let mn_load = q(abc, pub_ns, "load");
    let mn_flushqueue = q(abc, pub_ns, "flushLoadQueue");
    let mn_currentgame = q(abc, pub_ns, "currentGame");
    let s_v_go = abc.intern_string("GO");
    let s_queued = abc.intern_string("queued");
    let s_v_calls = abc.intern_string("CALLS");
    let s_v_callsn = abc.intern_string("CALLSN");
    let s_multimode = abc.intern_string("multimode");
    // RM/STATS root verbs (cur = the static class) for probing the resource pool / stats
    let engine_ns = { let s = abc.intern_string(SSF2_NS_ENGINE); abc.intern_namespace(NS_PACKAGE, s) };
    let mn_stats_real = q(abc, engine_ns, "Stats");
    let s_v_rm = abc.intern_string("RM");
    let s_v_stats = abc.intern_string("STATS");
    // MenuController (static) — owns the menu/intro screens; disposeAllMenus() tears
    // them down so a programmatic startMatch isn't left behind the menus. `MC` root
    // verb = getlex MenuController (parity with GC/RM/STATS).
    let mn_menuctrl = q(abc, ctrl_ns, "MenuController");
    let mn_disposemenus = q(abc, pub_ns, "disposeAllMenus");
    let s_v_mc = abc.intern_string("MC");
    let s_v_api = abc.intern_string("API");
    // CAM root verb (cur = the live camera): the camera is behind a static accessor, not on the
    // display list, so no amount of GET/IDX navigation from the root reaches it. With the cursor
    // on it, the camera's own methods (mode, targets, focus) are callable like any other object's,
    // which is what lets one `cam` command drive both engines.
    let api_ns = { let s = abc.intern_string(SSF2_NS_API); abc.intern_namespace(NS_PACKAGE, s) };
    let mn_ssf2api = q(abc, api_ns, "SSF2API");
    let mn_getcamera = q(abc, pub_ns, "getCamera");
    let s_v_cam = abc.intern_string("CAM");
    // runtime-named multiname (MultinameL) bound to the public ns-set
    let pub_nsset = abc.intern_ns_set(vec![pub_ns]);
    let mnl = abc.intern_multinamel(pub_nsset);
    // string constants
    let s_socketdata = abc.intern_string("socketData"); // ProgressEvent.SOCKET_DATA type
    let s_host = abc.intern_string(host);
    let s_port = abc.intern_string(&port.to_string()); // connect() coerces the String to int
    let s_nl = abc.intern_string("\n");                 // reply framing (host reads to '\n')
    let s_tab = abc.intern_string("\t");
    let s_sp = abc.intern_string(" ");
    let s_q = abc.intern_string("?");
    let s_pong = abc.intern_string("pong");
    let s_ok = abc.intern_string("ok");
    let s_v_ping = abc.intern_string("PING");
    let s_v_root = abc.intern_string("ROOT");
    let s_v_get = abc.intern_string("GET");
    let s_v_idx = abc.intern_string("IDX");
    let s_v_call = abc.intern_string("CALL");
    let s_v_call1 = abc.intern_string("CALL1");
    let s_v_read = abc.intern_string("READ");
    // NODE: every property of the CURRENT node in ONE reply, pipe-joined:
    //   <class>|<name>|<x>|<y>|<w>|<h>|<visible>|<numChildren>|<frame>|<total>|<label>
    // The host's tree walk read ten properties per node, and because a GET moves the
    // cursor it had to re-navigate from ROOT for each one — about sixty round trips per
    // node, which made a stage tree effectively un-runnable. This makes it one.
    let s_v_node = abc.intern_string("NODE");
    let s_bar = abc.intern_string("|");
    let s_dash = abc.intern_string("-1");
    let s_empty2 = abc.intern_string("");
    let disp_ns = { let ss = abc.intern_string("flash.display"); abc.intern_namespace(NS_PACKAGE, ss) };
    let mn_movieclip = q(abc, disp_ns, "MovieClip");
    let mn_container = q(abc, disp_ns, "DisplayObjectContainer");
    // TREE: the WHOLE subtree in one reply, walked recursively inside the engine.
    //
    // Even with CHILDREN batching the reads, the host still had to move the cursor to each
    // container, so a walk cost a few hundred round trips. Recursion does it in ONE. It also
    // makes the walk ATOMIC: the previous walks took long enough that the live display list
    // shifted underneath them, so the same object could be reported twice (podoboos appeared
    // at 50/82, 6/82 and 64/82 in a single walk) and others missed entirely.
    //
    // Recursion is a METHOD CALL, which is exactly why it works where a loop did not: a
    // backward branch fails AVM2 verification and takes the whole dispatcher down with it
    // (bisected — see the CHILDREN comment). Each record is prefixed with its depth so the
    // host can rebuild the shape without tracking position.
    // getBounds(root) -> the node's WORLD bounding box. A node's own x/y is its registration
    // point, which is not where its art starts, and the two engines pick different origins:
    // Fraymakers rasterises each element into its own image and records that image's top-left.
    // Comparing a registration point against an image corner produces a mapping that fits no
    // element (measured: SSF2 x ascending 381/408/446 against Fraymakers 703/118/241 — not
    // even monotonic). The bounding box is the shared reference both sides can be read in.
    let mn_getbounds = q(abc, pub_ns, "getBounds");
    let s_v_tree = abc.intern_string("TREE");
    let s_v_shot = abc.intern_string("SHOT");
    let s_shot_ok = abc.intern_string("SHOT:ok ");
    let fsapi = intern_fs_api(abc);
    let mn_pwalk = {
        let empty = abc.intern_string("");
        let ns = abc.intern_namespace(NS_PACKAGE, empty);
        q(abc, ns, "peptideWalk")
    };
    // Records are separated by ";;", NOT by a newline: the wire is line-based, so a
    // newline-joined reply is truncated to its first record and the walk silently sees one
    // child per container.
    let s_nl2 = abc.intern_string(";;");
    let mn_getchildat = {
        let empty = abc.intern_string("");
        let ns = abc.intern_namespace(NS_PACKAGE, empty);
        q(abc, ns, "getChildAt")
    };

    let mn_n_name = q(abc, pub_ns, "name");
    let mn_n_x = q(abc, pub_ns, "x");
    let mn_n_y = q(abc, pub_ns, "y");
    let mn_n_w = q(abc, pub_ns, "width");
    let mn_n_h = q(abc, pub_ns, "height");
    let mn_n_vis = q(abc, pub_ns, "visible");
    let mn_n_alpha = q(abc, pub_ns, "alpha");
    let mn_n_nch = q(abc, pub_ns, "numChildren");
    let mn_n_cf = q(abc, pub_ns, "currentFrame");
    let mn_n_tf = q(abc, pub_ns, "totalFrames");
    let mn_n_cl = q(abc, pub_ns, "currentLabel");
    // LOG <msg>: command-level parity with commands.hsx `log()` — replies
    // "logged: <msg>" (SSF2 has no on-screen console sink to mirror __td.log, so
    // the reply IS the observable, same as the E:logged:… line Fraymakers returns).
    let s_v_log = abc.intern_string("LOG");
    // EV <script>: the script interpreter added to the game file runs the text and answers
    // with what it came to (`add_interpreter` puts it there; without it the verb errors)
    let s_v_ev = abc.intern_string("EV");
    let mn_interp = q(abc, pub_ns, "PeptideInterp");
    let mn_interp_eval = q(abc, pub_ns, "eval");
    let s_logged = abc.intern_string("logged: ");
    // error reporting: a thrown command (e.g. a bad reflection path) is caught and the
    // reply becomes "ERR:<exception>" instead of timing out the host silently.
    let s_errpfx = abc.intern_string("ERR:");
    // HOLD <idx> <mask> / SEQ <idx> <csv-masks>: host input injection. These write
    // per-frame state directly onto the TARGET player's Controller (reached via the
    // public Characters[idx].ControlSettings chain); the per-frame applicator
    // (inject_input_applicator) reads it off that same controller. SSF2's controls are
    // frame-paced engine-side (a queued mask list drained one per frame), mirroring how
    // Fraymakers drains one `i` line per frame. State lives on the controller (not the
    // document) because the applicator runs inside Controller and the document singleton
    // Main.ROOT is a non-public static the reflection seam can't reach.
    let s_v_hold = abc.intern_string("HOLD");
    let s_v_seq = abc.intern_string("SEQ");
    let s_comma = abc.intern_string(",");
    // controller-state slots (added to the Controller class by inject_input_applicator;
    // here we just need the public multinames to set them on the target controller)
    let mn_holdmask = q(abc, pub_ns, "peptideHoldMask");   // persistent held mask (release = 0)
    let mn_seqlist = q(abc, pub_ns, "peptideSeq");         // Array of per-frame masks, or null
    let mn_seqidx = q(abc, pub_ns, "peptideSeqIdx");       // next index into peptideSeq
    let mn_active = q(abc, pub_ns, "peptideActive");       // injection on for this controller
    // nav to the target controller: GameController.stageData.Players[idx].ControlSettings
    let mn_stagedata2 = q(abc, pub_ns, "stageData");
    let mn_characters2 = q(abc, pub_ns, "Players");
    let mn_controlsettings = q(abc, pub_ns, "ControlSettings");
    // ADDCHAR <char>: live add-player into the running match (build PlayerSetting, push,
    // StageData.makePlayer). makePlayer lives in StageData's protected namespace, so reuse
    // the engine's own multiname from the pool; Vector.push is the AS3 builtin ns.
    let s_v_addchar = abc.intern_string("ADDCHAR");
    let mn_expansion = q(abc, pub_ns, "expansion");
    let mn_team = q(abc, pub_ns, "team");
    let mn_exist = q(abc, pub_ns, "exist");
    // direct Character construction (skips makePlayer's HUD attach, which assumes the
    // start-game per-slot setup). The Character ctor self-registers into the live match
    // via StageData.addPlayer/addCharacter. importData/de/activateCharacters are public
    // (only makePlayer itself is protected).
    let mn_character_class = q(abc, engine_ns, "Character");
    let mn_getstats = q(abc, pub_ns, "getStats");
    let mn_importdata = q(abc, pub_ns, "importData");
    let mn_deactivate = q(abc, pub_ns, "deactivateCharacters");
    let mn_activate = q(abc, pub_ns, "activateCharacters");
    let mn_x_start = q(abc, pub_ns, "x_start");
    let mn_y_start = q(abc, pub_ns, "y_start");
    let s_player_id = abc.intern_string("player_id");
    let s_shieldtype = abc.intern_string("shieldType");
    let s_shield = abc.intern_string("shield");
    let s_stamina = abc.intern_string("stamina");
    // TUNE <move> <accessor> <value>: mutate a stored attack box's stat on the current
    // peptideCur (a Character). cur.AttackDataObj().getAttack(move).AttackBoxes[0] is an
    // AttackDamage with public setters (Damage/KBConstant/Direction/Power); we set the
    // accessor by runtime name. AttackDataObj is protected → reuse the engine's QName.
    let s_v_tune = abc.intern_string("TUNE");
    let mn_attackdataobj = match find_qname_by_local_owned(abc, "AttackDataObj", "InteractiveSprite") {
        Some(mn) => mn,
        // this block never names it: take the name from the block that declares it
        None => {
            let (kind, ns_name) = attack_data_ns
                .ok_or_else(|| anyhow::anyhow!("AttackDataObj is declared nowhere in this build"))?;
            anyhow::ensure!(kind != NS_PRIVATE, "AttackDataObj is private to another code block");
            let (s, n) = (abc.intern_string(&ns_name), abc.intern_string("AttackDataObj"));
            let ns = abc.intern_namespace(kind, s);
            abc.intern_qname(ns, n)
        }
    };
    let mn_getattack = q(abc, pub_ns, "getAttack");
    let mn_attackboxes = q(abc, pub_ns, "AttackBoxes");
    let s_attackbox = abc.intern_string("attackBox"); // the default box key (AttackBoxes is string-keyed)

    // add the persistent register + the socket slot to the class
    abc.add_instance_slot(ci, mn_cur);
    abc.add_instance_slot(ci, mn_sock);

    // locals: this=0 event=1 (2,3 unused) cmd=4 arr=5 seq=6 verb=7 a1=8 a2=9 result=10
    //         g=11 ps=12 a3=13 (optional 3rd command arg, e.g. SPAWN's player count)
    let (l_cmd, l_arr, l_seq, l_verb, l_a1, l_a2, l_res, l_a3) = (4u32,5,6,7,8,9,10,13);
    // scratch for SHOT (bitmap, encoded bytes, file, stream)
    let (l_shot_bd, l_shot_ba, l_shot_f, l_shot_fs) = (14u32, 15, 16, 17);
    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);

    // ── read one command from the socket: cmd = this.peptideSock.readUTFBytes(bytesAvailable) ──
    // The host writes exactly one command per send and waits for the reply (strict
    // request/response), so one socketData event = one command; no buffering needed.
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock);                                   // socket (receiver)
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30(OP_GETPROPERTY, mn_bytesavail); // arg = bytesAvailable
    c.op_u30_u30(OP_CALLPROPERTY, mn_readutf, 1); c.op_u30(OP_SETLOCAL, l_cmd);

    // arr = cmd.split("\t")
    c.op_u30(OP_GETLOCAL, l_cmd); c.op_u30(OP_PUSHSTRING, s_tab); c.op_u30_u30(OP_CALLPROPERTY, mn_split, 1); c.op_u30(OP_SETLOCAL, l_arr);
    // seq/verb/a1/a2 = arr[0..3]
    let field = |c: &mut Code, idx: u8, dst: u32| { c.op_u30(OP_GETLOCAL, l_arr); c.op(OP_PUSHBYTE); c.op(idx); c.op_u30(OP_GETPROPERTY, mnl); c.op_u30(OP_SETLOCAL, dst); };
    field(&mut c, 0, l_seq); field(&mut c, 1, l_verb); field(&mut c, 2, l_a1); field(&mut c, 3, l_a2);
    field(&mut c, 4, l_a3); // optional 3rd arg (e.g. SPAWN player count); undefined when absent
    // result = "?"
    c.op_u30(OP_PUSHSTRING, s_q); c.op_u30(OP_SETLOCAL, l_res);

    // try-region start: the whole dispatch is wrapped so a thrown command (bad path,
    // unresolved member, engine-side null-deref) reports "ERR:<exception>" instead of
    // killing the handler silently (which would time the host out).
    let l_try_start = c.new_label(); c.place(l_try_start);

    let l_done = c.new_label();
    // No execute-once guard: this is event-driven (one socketData = one command), so
    // a side-effecting command runs exactly once, not 30×/sec like the file link.
    // dispatch chain
    let mut next = c.new_label();
    // PING
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_ping); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_PUSHSTRING, s_pong); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // ROOT
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_root); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op(OP_GETLOCAL0); c.op_u30(OP_SETPROPERTY, mn_cur); // this.peptideCur = this  (push this, this; setproperty)
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // GET <name>: cur = cur[a1]
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_get); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0);                                   // receiver for setproperty
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30(OP_GETPROPERTY, mnl); // cur[a1]
    c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // IDX <n>: cur = cur[Number(a1)]
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_idx); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_CONVERT_D); c.op_u30(OP_GETPROPERTY, mnl);
    c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // CALL <name>: cur = cur.name()
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_call); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30_u30(OP_CALLPROPERTY, mnl, 0);
    c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // CALL1 <name> <n>: cur = cur.name(Number(n))
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_call1); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_D); c.op_u30_u30(OP_CALLPROPERTY, mnl, 1);
    c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // CALLS <name> <str>: cur = cur.name(<str>)  (string arg, e.g. getLibraryMC)
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_calls); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30(OP_GETLOCAL, l_a2); c.op_u30_u30(OP_CALLPROPERTY, mnl, 1);
    c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // CALLSN <name> <str>|<n>: cur = cur.name(<str>, Number(<n>))  (a string key and a number,
    // e.g. the content api's setter for a value it keeps by name)
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_callsn); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); c.op_u30(OP_GETLOCAL, l_a1);
    c.op_u30(OP_GETLOCAL, l_a2); c.op_u30(OP_PUSHSTRING, s_bar); c.op_u30_u30(OP_CALLPROPERTY, mn_split, 1); // parts
    c.op(OP_DUP); c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_GETPROPERTY, mnl);                            // parts parts[0]
    c.op(OP_SWAP); c.op(OP_PUSHBYTE); c.op(1); c.op_u30(OP_GETPROPERTY, mnl); c.op(OP_CONVERT_D);       // parts[0] Number(parts[1])
    c.op_u30_u30(OP_CALLPROPERTY, mnl, 2);
    c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // GC: cur = getlex GameController (the static match singleton)
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_gc); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // RM: cur = getlex ResourceManager
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_rm); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // STATS: cur = getlex Stats
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_stats); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETLEX, mn_stats_real); c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // MC: cur = getlex MenuController (so the host can call menu methods directly)
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_mc); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETLEX, mn_menuctrl); c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // API: cur = getlex SSF2API (the content-facing api statics, e.g. its deinit between matches)
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_api); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETLEX, mn_ssf2api); c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // CAM: cur = SSF2API.getCamera()
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_cam); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0);
    c.op_u30(OP_GETLEX, mn_ssf2api); c.op_u30_u30(OP_CALLPROPERTY, mn_getcamera, 0);
    c.op_u30(OP_SETPROPERTY, mn_cur);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // SETP <name> <n>: cur[name] = Number(n)  (e.g. set YSpeed to launch a jump)
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_setp); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur);   // cur (object)
    c.op_u30(OP_GETLOCAL, l_a1);                            // name (runtime key)
    c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_D);        // value
    c.op_u30(OP_SETPROPERTY, mnl);                          // cur[name] = value
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // SETS <name> <str>: cur[name] = <str>  (STRING set; SETP coerces to Number, so
    // string fields like PlayerSetting.character need this).
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_sets); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur);
    c.op_u30(OP_GETLOCAL, l_a1);
    c.op_u30(OP_GETLOCAL, l_a2);
    c.op_u30(OP_SETPROPERTY, mnl);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // QUEUE1 <id>: ResourceManager.queueResources([id]) — queue ONE resource.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_queue1); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30(OP_NEWARRAY, 1); c.op_u30_u30(OP_CALLPROPVOID, mn_queueresources, 1);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // MLOAD: ResourceManager.load({multimode:true}) — (re)drive the load of the queue.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_mload); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_GETLEX, mn_rm);
    c.op_u30(OP_PUSHSTRING, s_multimode); c.op(OP_PUSHTRUE); c.op_u30(OP_NEWOBJECT, 1);
    c.op_u30_u30(OP_CALLPROPVOID, mn_load, 1);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // SPAWN <char> <stage>: g=new Game(1,TRAINING); g.LevelData.stage=a2;
    //   ps=g.PlayerSettings[0]; ps.character=a1; ps.human=true; ps.costume=0;
    //   GameController.startMatch(g)   (the character spawns next frame)
    let (l_g, l_ps) = (11u32, 12u32);
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_spawn); c.branch(OP_IFSTRICTNE, next);
    // g = new Game(Number(a3), Mode.VERSUS). The first Game arg is the PLAYER-SLOT
    // COUNT (creates that many PlayerSettings); a3 is the host-supplied player count.
    // VERSUS so the match honors the rules the host applies before startMatch.
    c.op_u30(OP_FINDPROPSTRICT, mn_game); c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_D);
    c.op_u30(OP_GETLEX, mn_mode); c.op_u30(OP_GETPROPERTY, mn_versus);
    c.op_u30_u30(OP_CONSTRUCTPROP, mn_game, 2); c.op_u30(OP_SETLOCAL, l_g);
    // g.LevelData.stage = a2
    c.op_u30(OP_GETLOCAL, l_g); c.op_u30(OP_GETPROPERTY, mn_leveldata); c.op_u30(OP_GETLOCAL, l_a2); c.op_u30(OP_SETPROPERTY, mn_stage);
    // ps = g.PlayerSettings[0]
    c.op_u30(OP_GETLOCAL, l_g); c.op_u30(OP_GETPROPERTY, mn_playersettings); c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_GETPROPERTY, mnl); c.op_u30(OP_SETLOCAL, l_ps);
    // ps.character = a1
    c.op_u30(OP_GETLOCAL, l_ps); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30(OP_SETPROPERTY, mn_character);
    // ps.human = true
    c.op_u30(OP_GETLOCAL, l_ps); c.op(OP_PUSHTRUE); c.op_u30(OP_SETPROPERTY, mn_human);
    // ps.costume = -1 (its default; 0 is its first other costume)
    c.op_u30(OP_GETLOCAL, l_ps); c.op(OP_PUSHBYTE); c.op(0xFF); c.op_u30(OP_SETPROPERTY, mn_costume);
    // GameController.currentGame = g  (so GO can startMatch(currentGame))
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETLOCAL, l_g); c.op_u30(OP_SETPROPERTY, mn_currentgame);
    // flush the title-screen's polluted load queue first (it holds stuck items
    // like menu_news that never load offline → isFullyLoaded would never go true).
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30_u30(OP_CALLPROPVOID, mn_flushqueue, 0);
    // queue the STAGE + CHARACTER resources (both are in the resource pool at a fresh
    // boot, keyed by id; load() then loads both and unloadOldResources keeps them since
    // they're queued). Character must be loaded too or makePlayer null-derefs on
    // Stats.getStats. queueResources([stage]); queueResources([char]).
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_GETLOCAL, l_a2); c.op_u30(OP_NEWARRAY, 1); c.op_u30_u30(OP_CALLPROPVOID, mn_queueresources, 1);
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30(OP_NEWARRAY, 1); c.op_u30_u30(OP_CALLPROPVOID, mn_queueresources, 1);
    // ResourceManager.load({multimode:true}) — multimode=false SKIPS loading the
    // queue (jumps past the queue[0].load(handleLoaded) block); multimode=true
    // actually drives the in-context async load chain that decrypts content.
    c.op_u30(OP_GETLEX, mn_rm);
    c.op_u30(OP_PUSHSTRING, s_multimode); c.op(OP_PUSHTRUE); c.op_u30(OP_NEWOBJECT, 1);
    c.op_u30_u30(OP_CALLPROPVOID, mn_load, 1);
    c.op_u30(OP_PUSHSTRING, s_queued); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // GO: GameController.startMatch(currentGame); MenuController.disposeAllMenus()
    //     — start the match AND tear down the menu/intro screens so the live match
    //     isn't left sitting behind them (the menu flow normally does this teardown;
    //     a programmatic startMatch skips it).
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_go); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_currentgame); c.op_u30_u30(OP_CALLPROPVOID, mn_startmatch, 1);
    c.op_u30(OP_GETLEX, mn_menuctrl); c.op_u30_u30(OP_CALLPROPVOID, mn_disposemenus, 0);
    c.op_u30(OP_PUSHSTRING, s_spawned); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // QUEUE <a1> <a2>: ResourceManager.queueResources([a1, a2]) — queue ids to load
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_queue); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_GETLEX, mn_rm);
    c.op_u30(OP_GETLOCAL, l_a1); c.op_u30(OP_GETLOCAL, l_a2); c.op_u30(OP_NEWARRAY, 2);
    c.op_u30_u30(OP_CALLPROPVOID, mn_queueresources, 1);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // LOADNEXT: ResourceManager.loadNext() — kick the async loader
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_loadnext); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30_u30(OP_CALLPROPVOID, mn_loadnext, 0);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // LOADED: result = String(ResourceManager.isFullyLoaded())
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_loaded); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30_u30(OP_CALLPROPERTY, mn_isfullyloaded, 0); c.op(OP_CONVERT_S); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // HOLD <idx> <mask>: set the persistent held mask on Characters[idx]'s controller.
    // release = mask 0. (peptideSeq cleared so a stale timeline can't override the hold.)
    // No-op when no match is live (stageData null). ctrl is stashed in l_a3 (free here).
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_hold); c.branch(OP_IFSTRICTNE, next);
    let l_hold_skip = c.new_label();
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_stagedata2); c.op_u30(OP_SETLOCAL, l_a3);
    c.op_u30(OP_GETLOCAL, l_a3); c.branch(OP_IFFALSE, l_hold_skip);
    c.op_u30(OP_GETLOCAL, l_a3); c.op_u30(OP_GETPROPERTY, mn_characters2);
    c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_CONVERT_D); c.op_u30(OP_GETPROPERTY, mnl);
    c.op_u30(OP_GETPROPERTY, mn_controlsettings); c.op_u30(OP_SETLOCAL, l_a3); // l_a3 = ctrl
    c.op_u30(OP_GETLOCAL, l_a3); c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_D); c.op_u30(OP_SETPROPERTY, mn_holdmask);
    c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_PUSHNULL); c.op_u30(OP_SETPROPERTY, mn_seqlist);
    c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_PUSHTRUE); c.op_u30(OP_SETPROPERTY, mn_active);
    c.place(l_hold_skip);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // SEQ <idx> <m,m,…>: queue a per-frame mask timeline on Characters[idx]'s controller;
    // the applicator drains one per frame and auto-releases (mask 0) once exhausted.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_seq); c.branch(OP_IFSTRICTNE, next);
    let l_seq_skip = c.new_label();
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_stagedata2); c.op_u30(OP_SETLOCAL, l_a3);
    c.op_u30(OP_GETLOCAL, l_a3); c.branch(OP_IFFALSE, l_seq_skip);
    c.op_u30(OP_GETLOCAL, l_a3); c.op_u30(OP_GETPROPERTY, mn_characters2);
    c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_CONVERT_D); c.op_u30(OP_GETPROPERTY, mnl);
    c.op_u30(OP_GETPROPERTY, mn_controlsettings); c.op_u30(OP_SETLOCAL, l_a3); // l_a3 = ctrl
    // ctrl.peptideSeq = a2.split(",")
    c.op_u30(OP_GETLOCAL, l_a3); c.op_u30(OP_GETLOCAL, l_a2); c.op_u30(OP_PUSHSTRING, s_comma); c.op_u30_u30(OP_CALLPROPERTY, mn_split, 1); c.op_u30(OP_SETPROPERTY, mn_seqlist);
    c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_SETPROPERTY, mn_seqidx);
    c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_SETPROPERTY, mn_holdmask);
    c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_PUSHTRUE); c.op_u30(OP_SETPROPERTY, mn_active);
    c.place(l_seq_skip);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // ADDCHAR <char> <slot>: live add-player into a RESERVED (pre-allocated, empty) slot.
    // The match's player containers are fixed-size at startGame, so spawn reserves spare
    // slots (exist=false, null character) and addCharacter fills one here: set the slot's
    // PlayerSetting, importData the stats, then construct the Character directly (the ctor
    // self-registers via StageData.addPlayer/addCharacter), bracketed by de/activate like
    // makePlayer. We skip makePlayer's attachHealthBox (its HUD attach assumes start-game
    // per-slot setup). No-op if no match is live. l_g=currentGame, l_ps=the slot's
    // PlayerSetting, l_a3=stats CharacterData.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_addchar); c.branch(OP_IFSTRICTNE, next);
    let l_ac_skip = c.new_label();
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_currentgame); c.op_u30(OP_SETLOCAL, l_g);
    c.op_u30(OP_GETLOCAL, l_g); c.branch(OP_IFFALSE, l_ac_skip);
    // ps = g.PlayerSettings[Number(slot)]  (the reserved slot)
    c.op_u30(OP_GETLOCAL, l_g); c.op_u30(OP_GETPROPERTY, mn_playersettings); c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_D); c.op_u30(OP_GETPROPERTY, mnl); c.op_u30(OP_SETLOCAL, l_ps);
    c.op_u30(OP_GETLOCAL, l_ps); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30(OP_SETPROPERTY, mn_character);
    c.op_u30(OP_GETLOCAL, l_ps); c.op(OP_PUSHTRUE); c.op_u30(OP_SETPROPERTY, mn_human);
    c.op_u30(OP_GETLOCAL, l_ps); c.op(OP_PUSHTRUE); c.op_u30(OP_SETPROPERTY, mn_exist);
    c.op_u30(OP_GETLOCAL, l_ps); c.op(OP_PUSHBYTE); c.op(0xFF); c.op_u30(OP_SETPROPERTY, mn_costume);
    c.op_u30(OP_GETLOCAL, l_ps); c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_SETPROPERTY, mn_expansion);
    c.op_u30(OP_GETLOCAL, l_ps); c.op(OP_PUSHBYTE); c.op(0xFF); c.op_u30(OP_SETPROPERTY, mn_team); // team = -1 (FFA)
    c.op_u30(OP_GETLOCAL, l_ps); c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_SETPROPERTY, mn_x_start);
    c.op_u30(OP_GETLOCAL, l_ps); c.op_u30(OP_PUSHSHORT, 100); c.op_u30(OP_SETPROPERTY, mn_y_start);
    // stats = Stats.getStats(char)
    c.op_u30(OP_GETLEX, mn_stats_real); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30_u30(OP_CALLPROPERTY, mn_getstats, 1); c.op_u30(OP_SETLOCAL, l_a3);
    // stats.importData({player_id: Number(slot)+1 (1-based, matching makePlayer's blue), shieldType:"shield", stamina:0})
    c.op_u30(OP_GETLOCAL, l_a3);
    c.op_u30(OP_PUSHSTRING, s_player_id); c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_D); c.op(OP_PUSHBYTE); c.op(1); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_shieldtype); c.op_u30(OP_PUSHSTRING, s_shield);
    c.op_u30(OP_PUSHSTRING, s_stamina); c.op(OP_PUSHBYTE); c.op(0);
    c.op_u30(OP_NEWOBJECT, 3);
    c.op_u30_u30(OP_CALLPROPVOID, mn_importdata, 1);
    // stageData.deactivateCharacters()  (makePlayer brackets the construct with de/activate)
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_stagedata2); c.op_u30_u30(OP_CALLPROPVOID, mn_deactivate, 0);
    // new Character(stats, ps, stageData) — ctor self-registers via addPlayer/addCharacter
    c.op_u30(OP_FINDPROPSTRICT, mn_character_class);
    c.op_u30(OP_GETLOCAL, l_a3); c.op_u30(OP_GETLOCAL, l_ps);
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_stagedata2);
    c.op_u30_u30(OP_CONSTRUCTPROP, mn_character_class, 3); c.op(OP_POP);
    // stageData.activateCharacters()
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_stagedata2); c.op_u30_u30(OP_CALLPROPVOID, mn_activate, 0);
    c.place(l_ac_skip);
    c.op_u30(OP_PUSHSTRING, s_ok); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // TUNE <move> <accessor> <value>: mutate stored attack box 0's stat on peptideCur.
    // cur.AttackDataObj().getAttack(a1).AttackBoxes[0][a2] = Number(a3). AttackDataObj is
    // protected (reused QName); getAttack/AttackBoxes/the AttackDamage setter are public.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_tune); c.branch(OP_IFSTRICTNE, next);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur);
    c.op_u30(OP_GETPROPERTY, mn_attackdataobj);                    // AttackDataObj is a GETTER
    c.op_u30(OP_GETLOCAL, l_a1); c.op_u30_u30(OP_CALLPROPERTY, mn_getattack, 1); // getAttack(move) is a method
    c.op_u30(OP_GETPROPERTY, mn_attackboxes);                      // AttackBoxes is a GETTER (string-keyed)
    c.op_u30(OP_PUSHSTRING, s_attackbox); c.op_u30(OP_GETPROPERTY, mnl); // box = AttackBoxes["attackBox"]
    c.op(OP_DUP);                                                  // [box, box]
    c.op_u30(OP_GETLOCAL, l_a2);                                   // accessor (runtime name)
    c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_D);               // Number(value)
    c.op_u30(OP_SETPROPERTY, mnl);                                 // box[accessor] = value ; leaves [box]
    c.op_u30(OP_GETLOCAL, l_a2); c.op_u30(OP_GETPROPERTY, mnl);    // read box[accessor] back
    c.op(OP_CONVERT_S); c.op_u30(OP_SETLOCAL, l_res);             // result = the new value (confirmation)
    c.branch(OP_JUMP, l_done);
    // LOG <msg>: result = "logged: " + a1  (commands.hsx log() parity)
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_log); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_PUSHSTRING, s_logged); c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_ADD); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_ev); c.branch(OP_IFSTRICTNE, next);
    c.op_u30(OP_GETLEX, mn_interp); c.op_u30(OP_GETLOCAL, l_a1); c.op_u30_u30(OP_CALLPROPERTY, mn_interp_eval, 1);
    c.op(OP_CONVERT_S); c.op_u30(OP_SETLOCAL, l_res); c.branch(OP_JUMP, l_done);
    // SHOT <path>: the engine photographs ITSELF and writes the PNG straight to disk.
    //
    // The counterpart of Fraymakers' `shot`, and the reason the vocabulary can ask both
    // engines the same question: an object walk proves an object EXISTS, is visible, sized
    // and positioned, and none of that is evidence a pixel of it was drawn. Comparing the two
    // engines' art needs their actual frames.
    //
    // The transports differ because the engines do. Fraymakers hex-encodes over its socket;
    // here the frame is written directly, because hex-encoding a ByteArray needs a LOOP and a
    // backward branch fails AVM2 verification, taking the whole dispatcher with it (the same
    // constraint that made the tree walk recursive). AIR can write the file itself, so it does.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_shot); c.branch(OP_IFSTRICTNE, next);
    {
        // bd = new BitmapData(<w>, <h>, false, 0) — the size comes over the WIRE rather than
        // from `this.stage`: reading it off the dispatcher's receiver raises #1069 (the property
        // is not on that object), and the host already knows the view dimensions.
        c.op_u30(OP_FINDPROPSTRICT, fsapi.bitmap_data);
        c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_I);
        c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_I);
        c.op(OP_PUSHFALSE);
        c.op_u30(OP_PUSHBYTE, 0);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.bitmap_data, 4);
        c.op_u30(OP_SETLOCAL, l_shot_bd);
        // bd.draw(this, this.transform.matrix) — the root WITH its own transform, so the capture
        // carries the camera's pan/zoom. Drawing without the matrix ignores it and photographs the
        // stage at its authored scale, which silently makes a cross-engine frame comparison
        // measure FRAMING rather than art.
        c.op_u30(OP_GETLOCAL, l_shot_bd);
        c.op(OP_GETLOCAL0);
        c.op(OP_GETLOCAL0);
        c.op_u30(OP_GETPROPERTY, fsapi.transform);
        c.op_u30(OP_GETPROPERTY, fsapi.matrix);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.draw, 2);
        // ba = bd.encode(new Rectangle(0, 0, w, h), new PNGEncoderOptions())
        c.op_u30(OP_GETLOCAL, l_shot_bd);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.rectangle);
        c.op_u30(OP_PUSHBYTE, 0); c.op_u30(OP_PUSHBYTE, 0);
        c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_I);
        c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_I);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.rectangle, 4);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.png_opts);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.png_opts, 0);
        c.op_u30_u30(OP_CALLPROPERTY, fsapi.encode, 2);
        c.op_u30(OP_SETLOCAL, l_shot_ba);
        // write it: new File(<path arg>), FileStream.open(WRITE), writeBytes, close
        c.op_u30(OP_FINDPROPSTRICT, fsapi.file);
        c.op_u30(OP_GETLOCAL, l_a1);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.file, 1);
        c.op_u30(OP_SETLOCAL, l_shot_f);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.file_stream);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.file_stream, 0);
        c.op_u30(OP_SETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_f);
        c.op_u30(OP_GETLEX, fsapi.file_mode);
        c.op_u30(OP_GETPROPERTY, fsapi.write_prop);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.open, 2);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_ba);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.write_bytes, 1);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.close, 0);
        c.op_u30(OP_PUSHSTRING, s_shot_ok);
        c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_ADD);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // NODE: the whole node in one reply (see s_v_node). Properties every DisplayObject
    // has are read unguarded; MovieClip-only and container-only ones are behind an
    // `istypelate` check, because these classes are SEALED and reading a missing property
    // throws — which the dispatcher's try would turn into "ERR:" for the entire node.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_node); c.branch(OP_IFSTRICTNE, next);
    {
        let cur = |c: &mut Code| { c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); };
        let bar = |c: &mut Code| { c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD); };
        // class + the DisplayObject-safe fields
        cur(&mut c); c.op(OP_CONVERT_S);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_name); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_x); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_y); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_w); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_h); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_vis); c.op(OP_CONVERT_S); c.op(OP_ADD);
        // numChildren, only if it is a container
        bar(&mut c);
        let l_nc_no = c.new_label(); let l_nc_end = c.new_label();
        cur(&mut c); c.op_u30(OP_GETLEX, mn_container); c.op(OP_ISTYPELATE); c.branch(OP_IFFALSE, l_nc_no);
        cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_nch); c.op(OP_CONVERT_S); c.branch(OP_JUMP, l_nc_end);
        c.place(l_nc_no); c.op_u30(OP_PUSHSTRING, s_dash);
        c.place(l_nc_end); c.op(OP_ADD);
        // frame / total / label, only if it is a MovieClip
        let l_mc_no = c.new_label(); let l_mc_end = c.new_label();
        cur(&mut c); c.op_u30(OP_GETLEX, mn_movieclip); c.op(OP_ISTYPELATE); c.branch(OP_IFFALSE, l_mc_no);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_cf); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_tf); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_cl); c.op(OP_CONVERT_S); c.op(OP_ADD);
        c.branch(OP_JUMP, l_mc_end);
        c.place(l_mc_no);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_empty2); c.op(OP_ADD);
        c.place(l_mc_end);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // TREE <maxDepth>: the whole subtree from the root, in one reply (see s_v_tree).
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_tree); c.branch(OP_IFSTRICTNE, next);
    {
        c.op(OP_GETLOCAL0);                                   // receiver
        c.op(OP_GETLOCAL0);                                   // node = this (the display root)
        c.op_u30(OP_PUSHBYTE, 0);                             // depth
        c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_CONVERT_I);      // maxDepth (wire arg)
        c.op_u30_u30(OP_CALLPROPERTY, mn_pwalk, 3);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // SHOT <path>: the engine photographs ITSELF and writes the PNG straight to disk.
    //
    // The counterpart of Fraymakers' `shot`, and the reason the vocabulary can ask both
    // engines the same question: an object walk proves an object EXISTS, is visible, sized
    // and positioned, and none of that is evidence a pixel of it was drawn. Comparing the two
    // engines' art needs their actual frames.
    //
    // The transports differ because the engines do. Fraymakers hex-encodes over its socket;
    // here the frame is written directly, because hex-encoding a ByteArray needs a LOOP and a
    // backward branch fails AVM2 verification, taking the whole dispatcher with it (the same
    // constraint that made the tree walk recursive). AIR can write the file itself, so it does.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_shot); c.branch(OP_IFSTRICTNE, next);
    {
        // bd = new BitmapData(<w>, <h>, false, 0) — the size comes over the WIRE rather than
        // from `this.stage`: reading it off the dispatcher's receiver raises #1069 (the property
        // is not on that object), and the host already knows the view dimensions.
        c.op_u30(OP_FINDPROPSTRICT, fsapi.bitmap_data);
        c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_I);
        c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_I);
        c.op(OP_PUSHFALSE);
        c.op_u30(OP_PUSHBYTE, 0);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.bitmap_data, 4);
        c.op_u30(OP_SETLOCAL, l_shot_bd);
        // bd.draw(this, this.transform.matrix) — the root WITH its own transform, so the capture
        // carries the camera's pan/zoom. Drawing without the matrix ignores it and photographs the
        // stage at its authored scale, which silently makes a cross-engine frame comparison
        // measure FRAMING rather than art.
        c.op_u30(OP_GETLOCAL, l_shot_bd);
        c.op(OP_GETLOCAL0);
        c.op(OP_GETLOCAL0);
        c.op_u30(OP_GETPROPERTY, fsapi.transform);
        c.op_u30(OP_GETPROPERTY, fsapi.matrix);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.draw, 2);
        // ba = bd.encode(new Rectangle(0, 0, w, h), new PNGEncoderOptions())
        c.op_u30(OP_GETLOCAL, l_shot_bd);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.rectangle);
        c.op_u30(OP_PUSHBYTE, 0); c.op_u30(OP_PUSHBYTE, 0);
        c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_I);
        c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_I);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.rectangle, 4);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.png_opts);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.png_opts, 0);
        c.op_u30_u30(OP_CALLPROPERTY, fsapi.encode, 2);
        c.op_u30(OP_SETLOCAL, l_shot_ba);
        // write it: new File(<path arg>), FileStream.open(WRITE), writeBytes, close
        c.op_u30(OP_FINDPROPSTRICT, fsapi.file);
        c.op_u30(OP_GETLOCAL, l_a1);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.file, 1);
        c.op_u30(OP_SETLOCAL, l_shot_f);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.file_stream);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.file_stream, 0);
        c.op_u30(OP_SETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_f);
        c.op_u30(OP_GETLEX, fsapi.file_mode);
        c.op_u30(OP_GETPROPERTY, fsapi.write_prop);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.open, 2);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_ba);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.write_bytes, 1);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.close, 0);
        c.op_u30(OP_PUSHSTRING, s_shot_ok);
        c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_ADD);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // NODE: the whole node in one reply (see s_v_node). Properties every DisplayObject
    // has are read unguarded; MovieClip-only and container-only ones are behind an
    // `istypelate` check, because these classes are SEALED and reading a missing property
    // throws — which the dispatcher's try would turn into "ERR:" for the entire node.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_node); c.branch(OP_IFSTRICTNE, next);
    {
        let cur = |c: &mut Code| { c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); };
        let bar = |c: &mut Code| { c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD); };
        // class + the DisplayObject-safe fields
        cur(&mut c); c.op(OP_CONVERT_S);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_name); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_x); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_y); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_w); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_h); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_vis); c.op(OP_CONVERT_S); c.op(OP_ADD);
        // numChildren, only if it is a container
        bar(&mut c);
        let l_nc_no = c.new_label(); let l_nc_end = c.new_label();
        cur(&mut c); c.op_u30(OP_GETLEX, mn_container); c.op(OP_ISTYPELATE); c.branch(OP_IFFALSE, l_nc_no);
        cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_nch); c.op(OP_CONVERT_S); c.branch(OP_JUMP, l_nc_end);
        c.place(l_nc_no); c.op_u30(OP_PUSHSTRING, s_dash);
        c.place(l_nc_end); c.op(OP_ADD);
        // frame / total / label, only if it is a MovieClip
        let l_mc_no = c.new_label(); let l_mc_end = c.new_label();
        cur(&mut c); c.op_u30(OP_GETLEX, mn_movieclip); c.op(OP_ISTYPELATE); c.branch(OP_IFFALSE, l_mc_no);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_cf); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_tf); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_cl); c.op(OP_CONVERT_S); c.op(OP_ADD);
        c.branch(OP_JUMP, l_mc_end);
        c.place(l_mc_no);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_empty2); c.op(OP_ADD);
        c.place(l_mc_end);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // TREE <maxDepth>: the whole subtree from the root, in one reply (see s_v_tree).
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_tree); c.branch(OP_IFSTRICTNE, next);
    {
        c.op(OP_GETLOCAL0);                                   // receiver
        c.op(OP_GETLOCAL0);                                   // node = this (the display root)
        c.op_u30(OP_PUSHBYTE, 0);                             // depth
        c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_CONVERT_I);      // maxDepth (wire arg)
        c.op_u30_u30(OP_CALLPROPERTY, mn_pwalk, 3);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // SHOT <path>: the engine photographs ITSELF and writes the PNG straight to disk.
    //
    // The counterpart of Fraymakers' `shot`, and the reason the vocabulary can ask both
    // engines the same question: an object walk proves an object EXISTS, is visible, sized
    // and positioned, and none of that is evidence a pixel of it was drawn. Comparing the two
    // engines' art needs their actual frames.
    //
    // The transports differ because the engines do. Fraymakers hex-encodes over its socket;
    // here the frame is written directly, because hex-encoding a ByteArray needs a LOOP and a
    // backward branch fails AVM2 verification, taking the whole dispatcher with it (the same
    // constraint that made the tree walk recursive). AIR can write the file itself, so it does.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_shot); c.branch(OP_IFSTRICTNE, next);
    {
        // bd = new BitmapData(<w>, <h>, false, 0) — the size comes over the WIRE rather than
        // from `this.stage`: reading it off the dispatcher's receiver raises #1069 (the property
        // is not on that object), and the host already knows the view dimensions.
        c.op_u30(OP_FINDPROPSTRICT, fsapi.bitmap_data);
        c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_I);
        c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_I);
        c.op(OP_PUSHFALSE);
        c.op_u30(OP_PUSHBYTE, 0);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.bitmap_data, 4);
        c.op_u30(OP_SETLOCAL, l_shot_bd);
        // bd.draw(this, this.transform.matrix) — the root WITH its own transform, so the capture
        // carries the camera's pan/zoom. Drawing without the matrix ignores it and photographs the
        // stage at its authored scale, which silently makes a cross-engine frame comparison
        // measure FRAMING rather than art.
        c.op_u30(OP_GETLOCAL, l_shot_bd);
        c.op(OP_GETLOCAL0);
        c.op(OP_GETLOCAL0);
        c.op_u30(OP_GETPROPERTY, fsapi.transform);
        c.op_u30(OP_GETPROPERTY, fsapi.matrix);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.draw, 2);
        // ba = bd.encode(new Rectangle(0, 0, w, h), new PNGEncoderOptions())
        c.op_u30(OP_GETLOCAL, l_shot_bd);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.rectangle);
        c.op_u30(OP_PUSHBYTE, 0); c.op_u30(OP_PUSHBYTE, 0);
        c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_I);
        c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_I);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.rectangle, 4);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.png_opts);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.png_opts, 0);
        c.op_u30_u30(OP_CALLPROPERTY, fsapi.encode, 2);
        c.op_u30(OP_SETLOCAL, l_shot_ba);
        // write it: new File(<path arg>), FileStream.open(WRITE), writeBytes, close
        c.op_u30(OP_FINDPROPSTRICT, fsapi.file);
        c.op_u30(OP_GETLOCAL, l_a1);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.file, 1);
        c.op_u30(OP_SETLOCAL, l_shot_f);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.file_stream);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.file_stream, 0);
        c.op_u30(OP_SETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_f);
        c.op_u30(OP_GETLEX, fsapi.file_mode);
        c.op_u30(OP_GETPROPERTY, fsapi.write_prop);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.open, 2);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_ba);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.write_bytes, 1);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.close, 0);
        c.op_u30(OP_PUSHSTRING, s_shot_ok);
        c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_ADD);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // NODE: the whole node in one reply (see s_v_node). Properties every DisplayObject
    // has are read unguarded; MovieClip-only and container-only ones are behind an
    // `istypelate` check, because these classes are SEALED and reading a missing property
    // throws — which the dispatcher's try would turn into "ERR:" for the entire node.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_node); c.branch(OP_IFSTRICTNE, next);
    {
        let cur = |c: &mut Code| { c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); };
        let bar = |c: &mut Code| { c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD); };
        // class + the DisplayObject-safe fields
        cur(&mut c); c.op(OP_CONVERT_S);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_name); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_x); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_y); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_w); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_h); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_vis); c.op(OP_CONVERT_S); c.op(OP_ADD);
        // numChildren, only if it is a container
        bar(&mut c);
        let l_nc_no = c.new_label(); let l_nc_end = c.new_label();
        cur(&mut c); c.op_u30(OP_GETLEX, mn_container); c.op(OP_ISTYPELATE); c.branch(OP_IFFALSE, l_nc_no);
        cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_nch); c.op(OP_CONVERT_S); c.branch(OP_JUMP, l_nc_end);
        c.place(l_nc_no); c.op_u30(OP_PUSHSTRING, s_dash);
        c.place(l_nc_end); c.op(OP_ADD);
        // frame / total / label, only if it is a MovieClip
        let l_mc_no = c.new_label(); let l_mc_end = c.new_label();
        cur(&mut c); c.op_u30(OP_GETLEX, mn_movieclip); c.op(OP_ISTYPELATE); c.branch(OP_IFFALSE, l_mc_no);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_cf); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_tf); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_cl); c.op(OP_CONVERT_S); c.op(OP_ADD);
        c.branch(OP_JUMP, l_mc_end);
        c.place(l_mc_no);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_empty2); c.op(OP_ADD);
        c.place(l_mc_end);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // TREE <maxDepth>: the whole subtree from the root, in one reply (see s_v_tree).
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_tree); c.branch(OP_IFSTRICTNE, next);
    {
        c.op(OP_GETLOCAL0);                                   // receiver
        c.op(OP_GETLOCAL0);                                   // node = this (the display root)
        c.op_u30(OP_PUSHBYTE, 0);                             // depth
        c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_CONVERT_I);      // maxDepth (wire arg)
        c.op_u30_u30(OP_CALLPROPERTY, mn_pwalk, 3);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // SHOT <path>: the engine photographs ITSELF and writes the PNG straight to disk.
    //
    // The counterpart of Fraymakers' `shot`, and the reason the vocabulary can ask both
    // engines the same question: an object walk proves an object EXISTS, is visible, sized
    // and positioned, and none of that is evidence a pixel of it was drawn. Comparing the two
    // engines' art needs their actual frames.
    //
    // The transports differ because the engines do. Fraymakers hex-encodes over its socket;
    // here the frame is written directly, because hex-encoding a ByteArray needs a LOOP and a
    // backward branch fails AVM2 verification, taking the whole dispatcher with it (the same
    // constraint that made the tree walk recursive). AIR can write the file itself, so it does.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_shot); c.branch(OP_IFSTRICTNE, next);
    {
        // bd = new BitmapData(<w>, <h>, false, 0) — the size comes over the WIRE rather than
        // from `this.stage`: reading it off the dispatcher's receiver raises #1069 (the property
        // is not on that object), and the host already knows the view dimensions.
        c.op_u30(OP_FINDPROPSTRICT, fsapi.bitmap_data);
        c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_I);
        c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_I);
        c.op(OP_PUSHFALSE);
        c.op_u30(OP_PUSHBYTE, 0);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.bitmap_data, 4);
        c.op_u30(OP_SETLOCAL, l_shot_bd);
        // bd.draw(this, this.transform.matrix) — the root WITH its own transform, so the capture
        // carries the camera's pan/zoom. Drawing without the matrix ignores it and photographs the
        // stage at its authored scale, which silently makes a cross-engine frame comparison
        // measure FRAMING rather than art.
        c.op_u30(OP_GETLOCAL, l_shot_bd);
        c.op(OP_GETLOCAL0);
        c.op(OP_GETLOCAL0);
        c.op_u30(OP_GETPROPERTY, fsapi.transform);
        c.op_u30(OP_GETPROPERTY, fsapi.matrix);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.draw, 2);
        // ba = bd.encode(new Rectangle(0, 0, w, h), new PNGEncoderOptions())
        c.op_u30(OP_GETLOCAL, l_shot_bd);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.rectangle);
        c.op_u30(OP_PUSHBYTE, 0); c.op_u30(OP_PUSHBYTE, 0);
        c.op_u30(OP_GETLOCAL, l_a2); c.op(OP_CONVERT_I);
        c.op_u30(OP_GETLOCAL, l_a3); c.op(OP_CONVERT_I);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.rectangle, 4);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.png_opts);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.png_opts, 0);
        c.op_u30_u30(OP_CALLPROPERTY, fsapi.encode, 2);
        c.op_u30(OP_SETLOCAL, l_shot_ba);
        // write it: new File(<path arg>), FileStream.open(WRITE), writeBytes, close
        c.op_u30(OP_FINDPROPSTRICT, fsapi.file);
        c.op_u30(OP_GETLOCAL, l_a1);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.file, 1);
        c.op_u30(OP_SETLOCAL, l_shot_f);
        c.op_u30(OP_FINDPROPSTRICT, fsapi.file_stream);
        c.op_u30_u30(OP_CONSTRUCTPROP, fsapi.file_stream, 0);
        c.op_u30(OP_SETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_f);
        c.op_u30(OP_GETLEX, fsapi.file_mode);
        c.op_u30(OP_GETPROPERTY, fsapi.write_prop);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.open, 2);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30(OP_GETLOCAL, l_shot_ba);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.write_bytes, 1);
        c.op_u30(OP_GETLOCAL, l_shot_fs);
        c.op_u30_u30(OP_CALLPROPVOID, fsapi.close, 0);
        c.op_u30(OP_PUSHSTRING, s_shot_ok);
        c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_ADD);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // NODE: the whole node in one reply (see s_v_node). Properties every DisplayObject
    // has are read unguarded; MovieClip-only and container-only ones are behind an
    // `istypelate` check, because these classes are SEALED and reading a missing property
    // throws — which the dispatcher's try would turn into "ERR:" for the entire node.
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_node); c.branch(OP_IFSTRICTNE, next);
    {
        let cur = |c: &mut Code| { c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); };
        let bar = |c: &mut Code| { c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD); };
        // class + the DisplayObject-safe fields
        cur(&mut c); c.op(OP_CONVERT_S);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_name); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_x); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_y); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_w); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_h); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_vis); c.op(OP_CONVERT_S); c.op(OP_ADD);
        // numChildren, only if it is a container
        bar(&mut c);
        let l_nc_no = c.new_label(); let l_nc_end = c.new_label();
        cur(&mut c); c.op_u30(OP_GETLEX, mn_container); c.op(OP_ISTYPELATE); c.branch(OP_IFFALSE, l_nc_no);
        cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_nch); c.op(OP_CONVERT_S); c.branch(OP_JUMP, l_nc_end);
        c.place(l_nc_no); c.op_u30(OP_PUSHSTRING, s_dash);
        c.place(l_nc_end); c.op(OP_ADD);
        // frame / total / label, only if it is a MovieClip
        let l_mc_no = c.new_label(); let l_mc_end = c.new_label();
        cur(&mut c); c.op_u30(OP_GETLEX, mn_movieclip); c.op(OP_ISTYPELATE); c.branch(OP_IFFALSE, l_mc_no);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_cf); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_tf); c.op(OP_CONVERT_S); c.op(OP_ADD);
        bar(&mut c); cur(&mut c); c.op_u30(OP_GETPROPERTY, mn_n_cl); c.op(OP_CONVERT_S); c.op(OP_ADD);
        c.branch(OP_JUMP, l_mc_end);
        c.place(l_mc_no);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_empty2); c.op(OP_ADD);
        c.place(l_mc_end);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // TREE <maxDepth>: the whole subtree from the root, in one reply (see s_v_tree).
    c.place(next); next = c.new_label();
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_tree); c.branch(OP_IFSTRICTNE, next);
    {
        c.op(OP_GETLOCAL0);                                   // receiver
        c.op(OP_GETLOCAL0);                                   // node = this (the display root)
        c.op_u30(OP_PUSHBYTE, 0);                             // depth
        c.op_u30(OP_GETLOCAL, l_a1); c.op(OP_CONVERT_I);      // maxDepth (wire arg)
        c.op_u30_u30(OP_CALLPROPERTY, mn_pwalk, 3);
        c.op_u30(OP_SETLOCAL, l_res);
    }

    // CHILDREN: every child of the current node, one NODE-shaped record each, newline-joined.
    //
    // The host walk re-navigates from ROOT for every node (ROOT + one getChildAt per level +
    // NODE), so a stage tree costs on the order of (depth + 2) round trips PER NODE — about
    // 1,800 for bowserscastle. That is not only slow: the walk is not atomic, so the live
    // display list shifts underneath it and objects get reported twice or missed entirely.
    // Reading a whole sibling set at once removes the per-child navigation and makes each
    // container's children one consistent snapshot.
    //
    // UNROLLED over fixed child indices with FORWARD jumps only. A real loop here — counter
    // local, `inclocal_i`, backward `jump` — fails AVM2 verification and takes the whole verb
    // dispatcher down with it (the engine comes up with SCRIPTERR and every verb, NODE
    // included, answers "?"). Bisected to the backward branch specifically: identical code
    // with the jump removed verifies fine. The Fraymakers walk hit the same wall and uses the
    // same shape; see `tree` in src/patch/connect.rs.

    // NOTE: a CHILDREN verb (a whole sibling set in one reply) was tried here to collapse the
    // walk's per-node round trips. The AVM2 body failed verification and took the entire verb
    // dispatcher down with it -- the engine came up with SCRIPTERR and every verb, including
    // NODE, returned "?". Reverted rather than left half-working; the walk is pruned host-side
    // instead (see Ssf2Target::walk_node), which is the smaller win but keeps the engine sound.
    c.branch(OP_JUMP, l_done);
    // READ: result = String(cur)
    c.place(next);
    c.op_u30(OP_GETLOCAL, l_verb); c.op_u30(OP_PUSHSTRING, s_v_read); c.branch(OP_IFSTRICTNE, l_done);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_cur); c.op(OP_CONVERT_S); c.op_u30(OP_SETLOCAL, l_res);

    c.place(l_done);
    // try-region end. Normal path skips the catch handler; a thrown command lands here
    // with the exception on the operand stack.
    let l_try_end = c.new_label(); c.place(l_try_end);
    let l_reply = c.new_label();
    c.branch(OP_JUMP, l_reply);
    // catch handler: result = "ERR:" + String(exception). Re-push the scope the unwind
    // dropped (so the scope depth matches the normal path at l_reply).
    let l_catch = c.new_label(); c.place(l_catch);
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);          // operand: [exc] ; scope restored to depth 1
    c.op(OP_CONVERT_S);                              // [String(exc)]
    c.op_u30(OP_PUSHSTRING, s_errpfx); c.op(OP_SWAP); c.op(OP_ADD); // ["ERR:" + String(exc)]
    c.op_u30(OP_SETLOCAL, l_res);
    c.place(l_reply);
    // ── write reply over the socket: peptideSock.writeUTFBytes(seq + " " + result + "\n"); flush() ──
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock);                                   // socket (receiver)
    c.op_u30(OP_GETLOCAL, l_seq); c.op_u30(OP_PUSHSTRING, s_sp); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_res); c.op(OP_ADD); c.op_u30(OP_PUSHSTRING, s_nl); c.op(OP_ADD); // seq + " " + result + "\n"
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
    c.op(OP_RETURNVOID);

    let handler = abc.add_method(MethodInfo { param_types: vec![0], return_type: 0, name: n_ondata, flags: 0, options: vec![], param_names: vec![] });
    // exception-table entry covering the whole dispatch (catch-all: exc_type 0). Capture
    // the byte offsets before finish() consumes the Code.
    let exc = Exception { from: c.pos(l_try_start), to: c.pos(l_try_end), target: c.pos(l_catch), exc_type: 0, var_name: 0 };
    // locals 14-17 and the deeper stack belong to SHOT (bitmap/bytes/file/stream, and the
    // BitmapData + Rectangle constructions): a body that uses a local or stack slot it did
    // not declare fails AVM2 verification at LOAD, which reads as "the engine never settled"
    // rather than as a bytecode error.
    abc.add_body(MethodBody { method: handler, max_stack: 12, local_count: 18, init_scope_depth: 0, max_scope_depth: 2, code: c.finish(), exceptions: vec![exc], traits: vec![] });
    abc.add_instance_method_trait(ci, mn_ondata, handler);

    // ── peptideWalk(node, depth, maxDepth) : String ────────────────────────────────────
    // The recursive half of the TREE verb. Emits `<depth>|<class>|<name>|<x>|<y>|<w>|<h>|
    // <visible>|<numChildren>|<frame>|<total>|<label>` for `node`, then appends the same for
    // each child, records separated by ";;" (NOT newline -- the wire is line-based, and a
    // newline-joined reply is truncated to its first record).
    //
    // Children are UNROLLED with forward jumps only, for the same reason the CHILDREN verb is:
    // a backward branch fails verification. Recursion supplies the repetition a loop would
    // have, and costs one call per node instead of one round trip.
    {
        let mut w = Code::default();
        let (l_node, l_depth, l_max, l_res, l_kid) = (1u32, 2u32, 3u32, 4u32, 5u32);
        let node = |w: &mut Code| { w.op_u30(OP_GETLOCAL, l_node); };
        let kid = |w: &mut Code| { w.op_u30(OP_GETLOCAL, l_kid); };
        let bar = |w: &mut Code| { w.op_u30(OP_PUSHSTRING, s_bar); w.op(OP_ADD); };

        w.op(OP_GETLOCAL0); w.op(OP_PUSHSCOPE);
        // res = depth + "|" + <this node's record> + ";;"
        w.op_u30(OP_GETLOCAL, l_depth); w.op(OP_CONVERT_S);
        bar(&mut w); node(&mut w); w.op(OP_CONVERT_S); w.op(OP_ADD);
        for mn in [mn_n_name, mn_n_x, mn_n_y, mn_n_w, mn_n_h, mn_n_vis] {
            bar(&mut w); node(&mut w); w.op_u30(OP_GETPROPERTY, mn); w.op(OP_CONVERT_S); w.op(OP_ADD);
        }
        bar(&mut w);
        let (n_no, n_done) = (w.new_label(), w.new_label());
        node(&mut w); w.op_u30(OP_GETLEX, mn_container); w.op(OP_ISTYPELATE); w.branch(OP_IFFALSE, n_no);
        node(&mut w); w.op_u30(OP_GETPROPERTY, mn_n_nch); w.op(OP_CONVERT_S); w.branch(OP_JUMP, n_done);
        w.place(n_no); w.op_u30(OP_PUSHSTRING, s_dash);
        w.place(n_done); w.op(OP_ADD);
        let (c_no, c_done) = (w.new_label(), w.new_label());
        node(&mut w); w.op_u30(OP_GETLEX, mn_movieclip); w.op(OP_ISTYPELATE); w.branch(OP_IFFALSE, c_no);
        for mn in [mn_n_cf, mn_n_tf, mn_n_cl] {
            bar(&mut w); node(&mut w); w.op_u30(OP_GETPROPERTY, mn); w.op(OP_CONVERT_S); w.op(OP_ADD);
        }
        w.branch(OP_JUMP, c_done);
        w.place(c_no);
        for _ in 0..2 { bar(&mut w); w.op_u30(OP_PUSHSTRING, s_dash); w.op(OP_ADD); }
        bar(&mut w); w.op_u30(OP_PUSHSTRING, s_empty2); w.op(OP_ADD);
        w.place(c_done);
        // world bounding-box top-left: node.getBounds(root).x / .y
        for mn in [mn_n_x, mn_n_y] {
            bar(&mut w);
            node(&mut w);
            w.op(OP_GETLOCAL0);
            w.op_u30_u30(OP_CALLPROPERTY, mn_getbounds, 1);
            w.op_u30(OP_GETPROPERTY, mn);
            w.op(OP_CONVERT_S); w.op(OP_ADD);
        }
        // and its opacity: a clip placed at none is a placeholder, not a thing to look for
        bar(&mut w); node(&mut w); w.op_u30(OP_GETPROPERTY, mn_n_alpha); w.op(OP_CONVERT_S); w.op(OP_ADD);
        w.op_u30(OP_PUSHSTRING, s_nl2); w.op(OP_ADD);
        w.op_u30(OP_SETLOCAL, l_res);

        let l_ret = w.new_label();
        // stop at maxDepth, and never descend into a non-container
        w.op_u30(OP_GETLOCAL, l_depth); w.op_u30(OP_GETLOCAL, l_max); w.branch(OP_IFGE, l_ret);
        node(&mut w); w.op_u30(OP_GETLEX, mn_container); w.op(OP_ISTYPELATE); w.branch(OP_IFFALSE, l_ret);

        for i in 0..48u32 {
            w.op_u30(OP_PUSHBYTE, i);
            node(&mut w); w.op_u30(OP_GETPROPERTY, mn_n_nch);
            w.branch(OP_IFGE, l_ret);
            node(&mut w); w.op_u30(OP_PUSHBYTE, i);
            w.op_u30_u30(OP_CALLPROPERTY, mn_getchildat, 1); w.op_u30(OP_SETLOCAL, l_kid);
            // res += this.peptideWalk(kid, depth + 1, max)
            w.op_u30(OP_GETLOCAL, l_res);
            w.op(OP_GETLOCAL0);
            kid(&mut w);
            w.op_u30(OP_GETLOCAL, l_depth); w.op_u30(OP_PUSHBYTE, 1); w.op(OP_ADD);
            w.op_u30(OP_GETLOCAL, l_max);
            w.op_u30_u30(OP_CALLPROPERTY, mn_pwalk, 3);
            w.op(OP_ADD);
            w.op_u30(OP_SETLOCAL, l_res);
        }
        w.place(l_ret);
        w.op_u30(OP_GETLOCAL, l_res); w.op(OP_RETURNVALUE);

        let n_pw = abc.intern_string("peptideWalk");
        let pw = abc.add_method(MethodInfo { param_types: vec![0, 0, 0], return_type: 0, name: n_pw, flags: 0, options: vec![], param_names: vec![] });
        abc.add_body(MethodBody { method: pw, max_stack: 10, local_count: 6, init_scope_depth: 0, max_scope_depth: 2, code: w.finish(), exceptions: vec![], traits: vec![] });
        abc.add_instance_method_trait(ci, mn_pwalk, pw);
    }

    // The buffer every error reporter writes into is declared HERE, alongside the socket, because
    // this runs on every boot. Declaring it on the menu path instead left it missing on a fast
    // boot, so each reporter threw on a property that did not exist -- and reported its own
    // failure in place of the one it was watching, which is the worst way for a diagnostic to break.
    {
        let s = abc.intern_string(PEPTIDE_LOAD_LOG);
        let mn = abc.intern_qname(pub_ns, s);
        abc.add_instance_slot(ci, mn);
        let s2 = abc.intern_string(PEPTIDE_LAST_ERR);
        let mn2 = abc.intern_qname(pub_ns, s2);
        abc.add_instance_slot(ci, mn2);
    }

    // ctor: this.peptideSock = new Socket(); addEventListener("socketData", this.peptideOnData);
    //       connect(host, port)  — dial into the host's loopback server. connect() coerces
    //       the port String to int; the handler fires only when the host sends data.
    let mut ic = Code::default();
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHSCOPE);
    // this.peptideSock = new Socket()
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_FINDPROPSTRICT, mn_socket); ic.op_u30_u30(OP_CONSTRUCTPROP, mn_socket, 0); ic.op_u30(OP_SETPROPERTY, mn_sock);
    // this.peptideSock.addEventListener("socketData", this.peptideOnData)
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_sock);
    ic.op_u30(OP_PUSHSTRING, s_socketdata);
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_ondata);
    ic.op_u30_u30(OP_CALLPROPVOID, mn_addel, 2);
    // this.peptideSock.connect(host, port)
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_sock);
    ic.op_u30(OP_PUSHSTRING, s_host); ic.op_u30(OP_PUSHSTRING, s_port);
    ic.op_u30_u30(OP_CALLPROPVOID, mn_connect, 2);
    ic.op(OP_POPSCOPE);
    let payload = ic.finish();
    let iinit = abc.instances[ci].iinit;
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit).ok_or_else(|| anyhow::anyhow!("no ctor body"))?;
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(3);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Inject the per-frame INPUT APPLICATOR — the SSF2 half of host input injection
/// (`hold`/`release`/`seq`/`scenario`). This is the SSF2 analogue of Fraymakers'
/// per-frame control-mask epilogue: each frame the engine reads a player's controls
/// once, and we make that read return a host-supplied mask.
///
/// SSF2's per-frame input read flows through `Controller.getControlStatus()` (a
/// human player's `Character.m_getKey` calls it once per frame, then derives
/// held/pressed from it via the controls buffer). We PREPEND a guarded early-return:
/// when `this.peptideActive` is set, it returns a `ControlsObject` whose `controls`
/// is the mask for this frame, so held/pressed semantics are computed natively
/// downstream (a first-frame mask reads as "pressed", subsequent identical frames as
/// "held" — exactly like a real button). Otherwise it falls through to the stock
/// keyboard read untouched.
///
/// State lives on the CONTROLLER itself (added here as instance slots; set by the
/// socket link's HOLD/SEQ verbs via the public `Characters[idx].ControlSettings`
/// chain), not the document — the applicator runs inside `Controller`, so reading off
/// `this` needs no global anchor (the document singleton `Main.ROOT` is a non-public
/// static the reflection seam can't reach), and only the targeted controller carries
/// `peptideActive`, so no per-frame identity comparison is needed:
///   * `peptideActive`   — injection on for this controller
///   * `peptideHoldMask` — the persistent held mask (`release` = 0)
///   * `peptideSeq`      — a per-frame mask Array (or null); drained one/frame
///   * `peptideSeqIdx`   — next index into `peptideSeq`; auto-releases at the end
///
/// Reads off `this` can't throw; an idle/un-targeted controller has `peptideActive`
/// undefined → falls through to the unmodified body.
pub fn inject_input_applicator(blocks: &mut Blocks, _doc_class_local: &str) -> anyhow::Result<()> {
    let abc = blocks.holding("Controller")?;
    // hook Controller.getControlStatus (resolved by NAME — version-resilient)
    let ctrl_ci = abc.find_class_by_name("Controller")
        .ok_or_else(|| anyhow::anyhow!("Controller not found"))?;
    let method = abc.instances[ctrl_ci].traits.iter().find_map(|t| match t.data {
        TraitKindData::Method { method, .. }
            if abc.multiname_local(t.name).as_deref() == Some("getControlStatus") => Some(method),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("Controller.getControlStatus not found"))?;
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for getControlStatus"))?;

    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    // per-controller injection-state slots (must match the public QNames the socket
    // link sets on the target controller)
    let mn_active = q(abc, pub_ns, "peptideActive");
    let mn_holdmask = q(abc, pub_ns, "peptideHoldMask");
    let mn_seqlist = q(abc, pub_ns, "peptideSeq");
    let mn_seqidx = q(abc, pub_ns, "peptideSeqIdx");
    let mn_controls = q(abc, pub_ns, "controls");
    let mn_length = q(abc, pub_ns, "length");
    let util_ns = { let s = abc.intern_string(SSF2_NS_UTIL); abc.intern_namespace(NS_PACKAGE, s) };
    let mn_controlsobject = q(abc, util_ns, "ControlsObject");
    let pub_nsset = abc.intern_ns_set(vec![pub_ns]);
    let mnl = abc.intern_multinamel(pub_nsset); // runtime [idx] access

    // add the state slots to the Controller class (public, untyped)
    abc.add_instance_slot(ctrl_ci, mn_active);
    abc.add_instance_slot(ctrl_ci, mn_holdmask);
    abc.add_instance_slot(ctrl_ci, mn_seqlist);
    abc.add_instance_slot(ctrl_ci, mn_seqidx);

    // scratch local (getControlStatus uses only local_0/local_1)
    let l_mask = 2u32;
    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    let l_fall = c.new_label();
    let l_use_hold = c.new_label();
    let l_seq_live = c.new_label();
    let l_apply = c.new_label();
    // if (!this.peptideActive) fall
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_active); c.branch(OP_IFFALSE, l_fall);
    // if (this.peptideSeq == null) use hold
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_seqlist); c.branch(OP_IFFALSE, l_use_hold);
    // if (this.peptideSeqIdx < this.peptideSeq.length) seq-live, else exhausted
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_seqidx);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_seqlist); c.op_u30(OP_GETPROPERTY, mn_length);
    c.branch(OP_IFLT, l_seq_live);
    // exhausted: mask = 0 ; this.peptideSeq = null (auto-release)
    c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_SETLOCAL, l_mask);
    c.op(OP_GETLOCAL0); c.op(OP_PUSHNULL); c.op_u30(OP_SETPROPERTY, mn_seqlist);
    c.branch(OP_JUMP, l_apply);
    // seq-live: mask = int(this.peptideSeq[this.peptideSeqIdx]) ; this.peptideSeqIdx += 1
    c.place(l_seq_live);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_seqlist);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_seqidx); c.op_u30(OP_GETPROPERTY, mnl);
    c.op(OP_CONVERT_I); c.op_u30(OP_SETLOCAL, l_mask);
    c.op(OP_GETLOCAL0);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_seqidx); c.op(OP_PUSHBYTE); c.op(1); c.op(OP_ADD);
    c.op_u30(OP_SETPROPERTY, mn_seqidx);
    c.branch(OP_JUMP, l_apply);
    // use-hold: mask = int(this.peptideHoldMask)
    c.place(l_use_hold);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_holdmask); c.op(OP_CONVERT_I); c.op_u30(OP_SETLOCAL, l_mask);
    // apply: return a ControlsObject whose controls = mask
    c.place(l_apply);
    c.op_u30(OP_FINDPROPSTRICT, mn_controlsobject); c.op_u30_u30(OP_CONSTRUCTPROP, mn_controlsobject, 0);
    c.op(OP_DUP); c.op_u30(OP_GETLOCAL, l_mask); c.op_u30(OP_SETPROPERTY, mn_controls);
    c.op(OP_POPSCOPE); c.op(OP_RETURNVALUE);
    // fall-through: restore scope, then the original keyboard-read body runs
    c.place(l_fall);
    c.op(OP_POPSCOPE);
    let payload = c.finish();

    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.local_count = body.local_count.max(l_mask + 1);
    body.max_stack = body.max_stack.max(4);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Inject an EVENT-DRIVEN READY signal — the SSF2 analogue of Fraymakers firing READY
/// at boot complete. SSF2's boot plays a disclaimer video first, once all content is
/// loaded and the game is interactive; that IS the "ready" signal. We prepend a one-shot
/// `READY\n` emit to `DisclaimerMenu.checkDisclaimer` — the game's own recurring check
/// that watches the disclaimer movie play frame-by-frame (`m_subMenu.currentFrame` vs
/// `totalFrames`) until it ends. So the host waits for a real boot-complete event instead
/// of the old `wait_ready` PING-streak heuristic (a flat 6s floor + responsiveness
/// polling that fired a ways after loading visibly finished).
///
/// Because `checkDisclaimer` runs repeatedly while the disclaimer plays, the one-shot
/// `peptideReadySent` flag + the `peptideSock.connected` guard make this robust against
/// the loopback socket's async connect: READY fires on the FIRST frame the socket is
/// connected (essentially the start of the disclaimer) and never again. `checkDisclaimer`
/// is a `DisclaimerMenu` instance method, so it reaches the link socket (an instance
/// slot on the document, set up by `inject_socket_link`) through the document singleton
/// `Main.ROOT`. The connected guard also prevents an unconnected write from throwing and
/// aborting the boot.
pub fn inject_ready_signal(blocks: &mut Blocks, doc_class_local: &str) -> anyhow::Result<()> {
    // the flag lives on the document, the hook in the disclaimer: one block or two
    let root = blocks.doc_root(doc_class_local, "DisclaimerMenu")?;
    let same_block = blocks.index_of(doc_class_local) == blocks.index_of("DisclaimerMenu");
    if !same_block {
        let doc = blocks.holding(doc_class_local)?;
        let doc_ci = doc.find_class_by_name(doc_class_local)
            .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;
        let pub_ns = { let s = doc.intern_string(""); doc.intern_namespace(NS_PACKAGE, s) };
        let flag = { let s = doc.intern_string("peptideReadySent"); doc.intern_qname(pub_ns, s) };
        doc.add_instance_slot(doc_ci, flag);
    }
    let abc = blocks.holding("DisclaimerMenu")?;

    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    // getlex needs the class as QName(package, localName) — split the FQN (e.g.
    // "com.mcleodgaming.ssf2.Main" → ns "com.mcleodgaming.ssf2", name "Main"). A dotted
    // name in the empty namespace would throw a ReferenceError and crash the boot.
    let (pkg, local) = doc_class_local.rsplit_once('.').unwrap_or(("", doc_class_local));
    let doc_ns = { let s = abc.intern_string(pkg); abc.intern_namespace(NS_PACKAGE, s) };
    let mn_main = { let s = abc.intern_string(local); abc.intern_qname(doc_ns, s) };
    let mn_root = root.qname(abc); // the document's singleton of itself
    let mn_sock = q(abc, pub_ns, "peptideSock");     // the link socket (instance slot)
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_flush = q(abc, pub_ns, "flush");
    let mn_readysent = q(abc, pub_ns, "peptideReadySent"); // one-shot guard flag
    let mn_connected = q(abc, pub_ns, "connected");        // Socket.connected (Boolean)
    let mn_loadlog = q(abc, pub_ns, PEPTIDE_LOAD_LOG);     // load reports buffered pre-connect
    let s_ready = abc.intern_string("READY\n");

    // one-shot flag slot on the document instance (defaults to undefined → falsy)
    if same_block {
        let doc_ci = abc.find_class_by_name(doc_class_local)
            .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;
        abc.add_instance_slot(doc_ci, mn_readysent);
    }

    // hook DisclaimerMenu.checkDisclaimer — the recurring check that runs while the boot
    // disclaimer video plays (resolved by NAME, version-resilient; it's an instance method).
    let disc_ci = abc.find_class_by_name("DisclaimerMenu")
        .ok_or_else(|| anyhow::anyhow!("DisclaimerMenu not found"))?;
    let method = abc.instances[disc_ci].traits.iter().find_map(|t| match t.data {
        TraitKindData::Method { method, .. }
            if abc.multiname_local(t.name).as_deref() == Some("checkDisclaimer") => Some(method),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("DisclaimerMenu.checkDisclaimer not found"))?;
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for checkDisclaimer"))?;

    // payload (prepended — uniform shift keeps relative branches valid). CRITICAL: every
    // dereference is null-guarded so this code can NEVER throw. A prepend that throws would
    // skip checkDisclaimer's own body (its `nextMenu()` advance), leaving the disclaimer
    // looping forever. With the guards it always falls through to the original body, so the
    // disclaimer behaves exactly as stock until READY fires and the autostart spawn replaces
    // it. We touch only the document singleton (Main.ROOT.*), never checkDisclaimer's `this`:
    //   if (Main.ROOT != null && !Main.ROOT.peptideReadySent
    //       && Main.ROOT.peptideSock != null && Main.ROOT.peptideSock.connected) {
    //       Main.ROOT.peptideReadySent = true;
    //       Main.ROOT.peptideSock.writeUTFBytes("READY\n"); Main.ROOT.peptideSock.flush();
    //   }
    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    let l_skip = c.new_label();
    // if (Main.ROOT == null) skip — ROOT is assigned in Main's ctor, but guard anyway.
    c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root);
    c.branch(OP_IFFALSE, l_skip);
    // if (Main.ROOT.peptideReadySent) skip — already sent once.
    c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); c.op_u30(OP_GETPROPERTY, mn_readysent);
    c.branch(OP_IFTRUE, l_skip);
    // if (Main.ROOT.peptideSock == null) skip — socket slot not set yet.
    c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); c.op_u30(OP_GETPROPERTY, mn_sock);
    c.branch(OP_IFFALSE, l_skip);
    // if (!Main.ROOT.peptideSock.connected) skip — writing to an unconnected socket throws.
    c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); c.op_u30(OP_GETPROPERTY, mn_sock);
    c.op_u30(OP_GETPROPERTY, mn_connected);
    c.branch(OP_IFFALSE, l_skip);
    // peptideReadySent = true (set BEFORE the write, so a write-throw can't cause a re-emit)
    c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); c.op(OP_PUSHTRUE); c.op_u30(OP_SETPROPERTY, mn_readysent);
    // peptideSock.writeUTFBytes("READY\n"); peptideSock.flush();
    c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); c.op_u30(OP_GETPROPERTY, mn_sock);
    c.op_u30(OP_PUSHSTRING, s_ready); c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); c.op_u30(OP_GETPROPERTY, mn_sock);
    c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
    c.place(l_skip);

    // Then, on every tick and independent of READY, drain anything the load-error reporter
    // buffered. Packages are opened during the boot, which is BEFORE the socket finishes
    // connecting -- connect() returns immediately and the link only becomes writable a few
    // event-loop turns later. A report written at the moment of failure would therefore be
    // thrown away exactly when it matters most, so the reporter parks it on the document and
    // this drains it the first tick the socket can actually carry it.
    //   if (Main.ROOT != null && Main.ROOT.peptideSock != null
    //       && Main.ROOT.peptideSock.connected && Main.ROOT.peptideLoadLog != null) {
    //       Main.ROOT.peptideSock.writeUTFBytes(Main.ROOT.peptideLoadLog); flush();
    //       Main.ROOT.peptideLoadLog = null;
    //   }
    let l_drained = c.new_label();
    let root = |c: &mut Code| { c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); };
    root(&mut c); c.branch(OP_IFFALSE, l_drained);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.branch(OP_IFFALSE, l_drained);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30(OP_GETPROPERTY, mn_connected);
    c.branch(OP_IFFALSE, l_drained);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog); c.branch(OP_IFFALSE, l_drained);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
    root(&mut c); c.op(OP_PUSHNULL); c.op_u30(OP_SETPROPERTY, mn_loadlog);
    c.place(l_drained);

    c.op(OP_POPSCOPE);
    let payload = c.finish();

    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(3);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// QUICK BOOT: replace `MenuController.showInitialMenu`'s body so that, instead of showing
/// the disclaimer (and the whole menu chain after it), it QUEUES the match's character +
/// stage for loading and returns. This is the engine half of SSF2's headless fast-boot — the
/// SSF2 analogue of skipping Fraymakers' Title. We branch at the CALL SITE (showInitialMenu =
/// `MenuController.disclaimerMenu.show()`), NOT inside DisclaimerMenu: a fast-boot patch
/// rewrites this one method so the disclaimer is never reached. The boot's loading screen
/// then decrypts the queued char/stage alongside the required resources, and the host spawns
/// straight into the match once loading settles.
///
/// `char_id`/`stage_id` are the resource ids (the same ids the SPAWN verb queues). Queuing an
/// unknown id is a safe no-op in `queueResources`. This replaces the body wholesale (the
/// original is ~6 ops: `disclaimerMenu.show()`), so the disclaimer call simply isn't emitted.
pub fn inject_quickboot(blocks: &mut Blocks, char_id: &str, stage_id: &str, prime_stage: Option<&str>)
    -> anyhow::Result<()>
{
    let abc = blocks.holding("MenuController")?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let util_ns = { let s = abc.intern_string(SSF2_NS_UTIL); abc.intern_namespace(NS_PACKAGE, s) };
    let ctrl_ns = { let s = abc.intern_string(SSF2_NS_CONTROLLERS); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_rm = q(abc, util_ns, "ResourceManager");
    let mn_queueres = q(abc, pub_ns, "queueResources");
    let mn_menuctrl = q(abc, ctrl_ns, "MenuController");
    let mn_loadingmenu = q(abc, pub_ns, "loadingMenu");
    let mn_show = q(abc, pub_ns, "show");
    let s_char = abc.intern_string(char_id);
    let s_stage = abc.intern_string(stage_id);

    // resolve MenuController.showInitialMenu (static method) by NAME (version-resilient).
    let menu_ci = abc.find_class_by_name("MenuController")
        .ok_or_else(|| anyhow::anyhow!("MenuController not found"))?;
    let method = abc.classes[menu_ci].traits.iter().find_map(|t| match t.data {
        TraitKindData::Method { method, .. }
            if abc.multiname_local(t.name).as_deref() == Some("showInitialMenu") => Some(method),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("MenuController.showInitialMenu not found"))?;
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for showInitialMenu"))?;

    // NEW body:
    //   ResourceManager.queueResources([char]); ResourceManager.queueResources([stage]);
    //   MenuController.loadingMenu.show();   // keep a loading screen up (no black screen)
    //   return;
    // The host kills the loading screen (disposeAllMenus) once the match is live.
    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_PUSHSTRING, s_char); c.op_u30(OP_NEWARRAY, 1); c.op_u30_u30(OP_CALLPROPVOID, mn_queueres, 1);
    // Optionally queue another package FIRST. Packages share one namespace for the layer they
    // build on, and the first definition of a name wins for everything loaded after it. A package
    // that carries only the shape of that layer therefore depends on a complete one having been
    // loaded already: with one, its own stubs are discarded and it inherits the real behaviour;
    // without one, its stubs are what everything gets.
    if let Some(prime) = prime_stage {
        let s_prime = abc.intern_string(prime);
        c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_PUSHSTRING, s_prime); c.op_u30(OP_NEWARRAY, 1); c.op_u30_u30(OP_CALLPROPVOID, mn_queueres, 1);
    }
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_PUSHSTRING, s_stage); c.op_u30(OP_NEWARRAY, 1); c.op_u30_u30(OP_CALLPROPVOID, mn_queueres, 1);
    c.op_u30(OP_GETLEX, mn_menuctrl); c.op_u30(OP_GETPROPERTY, mn_loadingmenu); c.op_u30_u30(OP_CALLPROPVOID, mn_show, 0);
    c.op(OP_RETURNVOID);
    let code = c.finish();

    let body = &mut abc.bodies[body_idx];
    body.code = code;
    body.max_stack = body.max_stack.max(2);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(1);
    body.exceptions.clear(); // wholesale replace — drop the old body's handlers/offsets
    Ok(())
}

/// Inject a per-frame JUMP CAPTURE PROBE: once a match is live
/// (GameController.stageData != null), append "<t>,<X>,<Y>,<YSpeed>\n" for the
/// character at `char_index` to `traj_path` every frame. Null-guarded so it's
/// silent at the menu. The host clears the traj file, triggers a jump (via the
/// reflection link's SETP YSpeed), waits, and reads the trajectory.
pub fn inject_jump_probe(blocks: &mut Blocks, doc_class_local: &str, traj_path: &str, char_index: u8) -> anyhow::Result<()> {
    let abc = blocks.holding(doc_class_local)?;
    let ci = abc.find_class_by_name(doc_class_local)
        .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;
    let fs_ns = { let s = abc.intern_string("flash.filesystem"); abc.intern_namespace(NS_PACKAGE, s) };
    let utils_ns = { let s = abc.intern_string("flash.utils"); abc.intern_namespace(NS_PACKAGE, s) };
    let events_ns = { let s = abc.intern_string("flash.events"); abc.intern_namespace(NS_PACKAGE, s) };
    let ctrl_ns = { let s = abc.intern_string(SSF2_NS_CONTROLLERS); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_file = q(abc, fs_ns, "File");
    let mn_fstream = q(abc, fs_ns, "FileStream");
    let mn_fmode = q(abc, fs_ns, "FileMode");
    let mn_append = q(abc, pub_ns, "APPEND");
    let mn_open = q(abc, pub_ns, "open");
    let mn_close = q(abc, pub_ns, "close");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_gc = q(abc, ctrl_ns, "GameController");
    let mn_stagedata = q(abc, pub_ns, "stageData");
    let mn_characters = q(abc, pub_ns, "Characters");
    let mn_x = q(abc, pub_ns, "X");
    let mn_y = q(abc, pub_ns, "Y");
    let mn_yspeed = q(abc, pub_ns, "YSpeed");
    let mn_gettimer = q(abc, utils_ns, "getTimer");
    let mn_event = q(abc, events_ns, "Event");
    let mn_enterframe = q(abc, pub_ns, "ENTER_FRAME");
    let mn_addel = q(abc, pub_ns, "addEventListener");
    let mn_probe = q(abc, pub_ns, "peptideJumpProbe");
    let n_probe = abc.intern_string("peptideJumpProbe");
    let pub_nsset = abc.intern_ns_set(vec![pub_ns]);
    let mnl = abc.intern_multinamel(pub_nsset);
    let s_traj = abc.intern_string(traj_path);
    let s_comma = abc.intern_string(",");
    let s_nl = abc.intern_string("\n");

    // locals: this=0 event=1 sd=2 c0=3 fileObj=4 fs=5
    let (l_sd, l_c0, l_fo, l_fs) = (2u32, 3, 4, 5);
    let mut c = Code::default();
    let l_skip = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    // sd = GameController.stageData ; if null -> skip
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_stagedata); c.op_u30(OP_SETLOCAL, l_sd);
    c.op_u30(OP_GETLOCAL, l_sd); c.op(OP_PUSHNULL); c.branch(OP_IFSTRICTEQ, l_skip);
    // c0 = sd.Characters[char_index]
    c.op_u30(OP_GETLOCAL, l_sd); c.op_u30(OP_GETPROPERTY, mn_characters);
    c.op(OP_PUSHBYTE); c.op(char_index); c.op_u30(OP_GETPROPERTY, mnl); c.op_u30(OP_SETLOCAL, l_c0);
    // open traj (APPEND)
    c.op_u30(OP_FINDPROPSTRICT, mn_file); c.op_u30(OP_PUSHSTRING, s_traj); c.op_u30_u30(OP_CONSTRUCTPROP, mn_file, 1); c.op_u30(OP_SETLOCAL, l_fo);
    c.op_u30(OP_FINDPROPSTRICT, mn_fstream); c.op_u30_u30(OP_CONSTRUCTPROP, mn_fstream, 0); c.op_u30(OP_SETLOCAL, l_fs);
    c.op_u30(OP_GETLOCAL, l_fs); c.op_u30(OP_GETLOCAL, l_fo); c.op_u30(OP_GETLEX, mn_fmode); c.op_u30(OP_GETPROPERTY, mn_append); c.op_u30_u30(OP_CALLPROPVOID, mn_open, 2);
    // fs.writeUTFBytes( getTimer + "," + c0.X + "," + c0.Y + "," + c0.YSpeed + "\n" )
    c.op_u30(OP_GETLOCAL, l_fs);
    c.op_u30(OP_FINDPROPSTRICT, mn_gettimer); c.op_u30_u30(OP_CALLPROPERTY, mn_gettimer, 0); c.op(OP_CONVERT_S);
    c.op_u30(OP_PUSHSTRING, s_comma); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_x); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_comma); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_y); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_comma); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_yspeed); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_nl); c.op(OP_ADD);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    c.op_u30(OP_GETLOCAL, l_fs); c.op_u30_u30(OP_CALLPROPVOID, mn_close, 0);
    c.place(l_skip);
    c.op(OP_RETURNVOID);

    let probe = abc.add_method(MethodInfo { param_types: vec![0], return_type: 0, name: n_probe, flags: 0, options: vec![], param_names: vec![] });
    abc.add_body(MethodBody { method: probe, max_stack: 6, local_count: 6, init_scope_depth: 0, max_scope_depth: 2, code: c.finish(), exceptions: vec![], traits: vec![] });
    abc.add_instance_method_trait(ci, mn_probe, probe);

    // install listener in ctor
    let mut ic = Code::default();
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHSCOPE);
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETLEX, mn_event); ic.op_u30(OP_GETPROPERTY, mn_enterframe);
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_probe);
    ic.op_u30_u30(OP_CALLPROPVOID, mn_addel, 2);
    ic.op(OP_POPSCOPE);
    let payload = ic.finish();
    let iinit = abc.instances[ci].iinit;
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit).ok_or_else(|| anyhow::anyhow!("no ctor body"))?;
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(3);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Per-frame ANIMATION RECORDER — the engine PUSHES its own frame-by-frame state over the
/// link socket, exactly the way Fraymakers does.
///
/// This mirrors `patch/inject.rs::inject_anim_telemetry` on the Fraymakers side: there, a hook on
/// `Character.toState` writes `ANIM:<state>` to the harness socket, the host's reader routes
/// it by prefix, and nothing polls. SSF2's link was pure request/response with nothing
/// engine-initiated, so the host had to poll for the same information — and polling loses,
/// for two reasons that are easy to mistake for each other:
///   * it races the move. A 7-frame attack is ~233ms and the round trip between "send input"
///     and "start watching" is the same order, so the watcher arrives after it's over.
///     Measured: the recorder captured `a x7` in a window where a concurrent poll saw only
///     `stand`.
///   * it can't see a frame it didn't sample, and no sample rate fixes the race above.
/// The engine is present at every frame by definition, so it does the observing.
///
/// Emits `FRAME:<label>|<frame>|<x>|<y>` for character `char_index` each ENTER_FRAME on the
/// SAME socket the command protocol uses (`peptideSock`). That's safe because the host's
/// response reader is seq-matched and already skips non-matching lines; it now routes them
/// by prefix instead of dropping them, which is precisely what the Fraymakers stream pump
/// does. Writing to the socket rather than a file also drops the per-frame FileStream IO
/// this first used, and with it the temp file the host had to truncate to open a window.
pub fn inject_frame_recorder(blocks: &mut Blocks, doc_class_local: &str, char_index: u8) -> anyhow::Result<()> {
    let abc = blocks.holding(doc_class_local)?;
    let ci = abc.find_class_by_name(doc_class_local)
        .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;
    let events_ns = { let s = abc.intern_string("flash.events"); abc.intern_namespace(NS_PACKAGE, s) };
    let ctrl_ns = { let s = abc.intern_string(SSF2_NS_CONTROLLERS); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };

    let mn_gc = q(abc, ctrl_ns, "GameController");
    let mn_stagedata = q(abc, pub_ns, "stageData");
    let mn_characters = q(abc, pub_ns, "Players");
    let mn_len = q(abc, pub_ns, "length");
    let mn_mc = q(abc, pub_ns, "MC");
    let mn_curlabel = q(abc, pub_ns, "currentLabel");
    let mn_curframe = q(abc, pub_ns, "currentFrame");
    let mn_x = q(abc, pub_ns, "X");
    let mn_y = q(abc, pub_ns, "Y");
    let mn_event = q(abc, events_ns, "Event");
    let mn_enterframe = q(abc, pub_ns, "ENTER_FRAME");
    let mn_addel = q(abc, pub_ns, "addEventListener");
    let mn_sock = q(abc, pub_ns, "peptideSock");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_flush = q(abc, pub_ns, "flush");
    let mn_connected = q(abc, pub_ns, "connected");
    let mn_loadlog = q(abc, pub_ns, PEPTIDE_LOAD_LOG);
    // speed and damage per frame, so a launch reads as the number the engine calculated rather
    // than as the distance the victim had covered by the next sample
    let mn_xspeed = q(abc, pub_ns, "XSpeed");
    let mn_yspeed = q(abc, pub_ns, "YSpeed");
    // a launch is NOT in the plain speed fields: this engine carries knockback separately and
    // adds the two, so the net pair is the velocity the character actually travels at
    let mn_netx = q(abc, pub_ns, "netXSpeed");
    let mn_nety = q(abc, pub_ns, "netYSpeed");
    let mn_getdamage = q(abc, pub_ns, "getDamage");
    // one recorder per character, so each needs its own name on the class
    let rec_name = format!("peptideFrameRec{char_index}");
    let mn_rec = q(abc, pub_ns, &rec_name);
    let n_rec = abc.intern_string(&rec_name);
    let pub_nsset = abc.intern_ns_set(vec![pub_ns]);
    let mnl = abc.intern_multinamel(pub_nsset);
    let s_tag = abc.intern_string("FRAME:");
    let s_bar = abc.intern_string("|");
    let s_nl = abc.intern_string("\n");

    // locals: this=0 event=1 sd=2 c0=3 mc=4 stance=5 projectiles=6 first projectile=7
    let (l_sd, l_c0, l_mc, l_st, l_pj, l_p0) = (2u32, 3, 4, 5, 6, 7);
    let mn_projectiles = q(abc, pub_ns, "Projectiles");
    let mn_stance = q(abc, pub_ns, "stance");
    let s_dash = abc.intern_string("-");
    let mn_probe = q(abc, pub_ns, "peptideProbe");
    let mn_split = q(abc, pub_ns, "split");
    let s_semi = abc.intern_string(";");
    let s_dot = abc.intern_string(".");
    let mut c = Code::default();
    let l_skip = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    // if (this.peptideSock == null) return;  — no socket yet, nobody to push to
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock); c.op(OP_PUSHNULL); c.branch(OP_IFSTRICTEQ, l_skip);
    // if (!this.peptideSock.connected) return;  -- the socket exists from the moment the link is
    // asked for, a frame or more before it is up, and a write in between throws
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30(OP_GETPROPERTY, mn_connected);
    c.branch(OP_IFFALSE, l_skip);

    // Before anything else: flush whatever the error reporters buffered. They cannot write when
    // they fire, because the failures worth reading happen during the boot while the link is
    // still coming up, and on a fast boot the menu path that would otherwise drain them never
    // runs. This has to sit ahead of the recorder's own guards -- those wait for a live match,
    // and a boot that died never gets one, which is exactly when the report is needed.
    let l_nolog = c.new_label();
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_loadlog); c.branch(OP_IFFALSE, l_nolog);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_loadlog);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
    c.op(OP_GETLOCAL0); c.op(OP_PUSHNULL); c.op_u30(OP_SETPROPERTY, mn_loadlog);
    c.place(l_nolog);
    // the first recorder says each frame has passed, match or no match: Peptide's frame clock
    // counts these, so a wait on frames is answered in menus and while loading too
    if char_index == 0 {
        let s_tick = abc.intern_string("FRAMETICK\n");
        c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30(OP_PUSHSTRING, s_tick);
        c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
        c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
    }
    // sd = GameController.stageData; if (sd == null) return;
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_stagedata); c.op_u30(OP_SETLOCAL, l_sd);
    c.op_u30(OP_GETLOCAL, l_sd); c.op(OP_PUSHNULL); c.branch(OP_IFSTRICTEQ, l_skip);
    // if (char_index >= sd.Players.length) return; -- a vector refuses an index past its end
    // (RangeError #1125) rather than answering null, and the second recorder asks for a second
    // fighter on every frame of a one-fighter match
    c.op(OP_PUSHBYTE); c.op(char_index);
    c.op_u30(OP_GETLOCAL, l_sd); c.op_u30(OP_GETPROPERTY, mn_characters); c.op_u30(OP_GETPROPERTY, mn_len);
    c.branch(OP_IFGE, l_skip);
    // c0 = sd.Players[char_index]; if (c0 == null) return;
    c.op_u30(OP_GETLOCAL, l_sd); c.op_u30(OP_GETPROPERTY, mn_characters);
    c.op(OP_PUSHBYTE); c.op(char_index); c.op_u30(OP_GETPROPERTY, mnl); c.op_u30(OP_SETLOCAL, l_c0);
    c.op_u30(OP_GETLOCAL, l_c0); c.op(OP_PUSHNULL); c.branch(OP_IFSTRICTEQ, l_skip);
    // mc = c0.MC; if (mc == null) return;
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_mc); c.op_u30(OP_SETLOCAL, l_mc);
    c.op_u30(OP_GETLOCAL, l_mc); c.op(OP_PUSHNULL); c.branch(OP_IFSTRICTEQ, l_skip);
    // peptideSock.writeUTFBytes("FRAME:" + label +"|"+ frame +"|"+ X +"|"+ Y + "\n"); flush()
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock);
    c.op_u30(OP_PUSHSTRING, s_tag);
    c.op_u30(OP_GETLOCAL, l_mc); c.op_u30(OP_GETPROPERTY, mn_curlabel); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_mc); c.op_u30(OP_GETPROPERTY, mn_curframe); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_x); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_y); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_xspeed); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_yspeed); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30_u30(OP_CALLPROPERTY, mn_netx, 0); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30_u30(OP_CALLPROPERTY, mn_nety, 0); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30_u30(OP_CALLPROPERTY, mn_getdamage, 0); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op(OP_PUSHBYTE); c.op(char_index); c.op(OP_CONVERT_S); c.op(OP_ADD);
    // and the frame the pose clip itself is on, so a move's length is read off the clip that
    // plays it and not only off the label the fighter shows; "-" when there is no such clip
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    let l_nost = c.new_label();
    let l_stdone = c.new_label();
    c.op_u30(OP_GETLOCAL, l_mc); c.op_u30(OP_GETPROPERTY, mn_stance); c.op_u30(OP_SETLOCAL, l_st);
    c.op_u30(OP_GETLOCAL, l_st); c.op(OP_PUSHNULL); c.branch(OP_IFSTRICTEQ, l_nost);
    c.op_u30(OP_GETLOCAL, l_st); c.op_u30(OP_GETPROPERTY, mn_curframe); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.branch(OP_JUMP, l_stdone);
    c.place(l_nost);
    c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
    c.place(l_stdone);
    // ...and the projectiles in the match: how many, and where the first one is ("-" for none), so
    // what a move fires is on the same per-frame record as the fighter that fired it
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_sd); c.op_u30(OP_GETPROPERTY, mn_projectiles); c.op_u30(OP_SETLOCAL, l_pj);
    let l_nopj = c.new_label();
    let l_pjdone = c.new_label();
    c.op_u30(OP_GETLOCAL, l_pj); c.op(OP_PUSHNULL); c.branch(OP_IFSTRICTEQ, l_nopj);
    c.op_u30(OP_GETLOCAL, l_pj); c.op_u30(OP_GETPROPERTY, mn_len); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    let l_empty = c.new_label();
    c.op_u30(OP_GETLOCAL, l_pj); c.op_u30(OP_GETPROPERTY, mn_len); c.op(OP_PUSHBYTE); c.op(0); c.branch(OP_IFLE, l_empty);
    c.op_u30(OP_GETLOCAL, l_pj); c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_GETPROPERTY, mnl); c.op_u30(OP_SETLOCAL, l_p0);
    c.op_u30(OP_GETLOCAL, l_p0); c.op_u30(OP_GETPROPERTY, mn_x); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_p0); c.op_u30(OP_GETPROPERTY, mn_y); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.branch(OP_JUMP, l_pjdone);
    c.place(l_empty);
    c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
    c.branch(OP_JUMP, l_pjdone);
    c.place(l_nopj);
    c.op_u30(OP_PUSHSTRING, s_dash); c.op(OP_ADD);
    c.place(l_pjdone);
    // ...and whatever the host asked to watch: `peptideProbe` on the fighter's clip (a dynamic
    // object, so a plain string the host writes there), dotted paths from the fighter with ';'
    // between them. each path's value is read every frame, so a value the fixed fields leave out
    // is on the same frame-exact record ("" when nothing is asked)
    c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD);
    let (l_pr, l_paths, l_i, l_obj, l_segs, l_j) = (8u32, 9, 10, 11, 12, 13);
    let l_noprobe = c.new_label();
    let l_outer = c.new_label();
    let l_outer_end = c.new_label();
    let l_inner = c.new_label();
    let l_inner_end = c.new_label();
    c.op_u30(OP_GETLOCAL, l_mc); c.op_u30(OP_GETPROPERTY, mn_probe); c.op_u30(OP_SETLOCAL, l_pr);
    c.op_u30(OP_GETLOCAL, l_pr); c.branch(OP_IFFALSE, l_noprobe);
    c.op_u30(OP_GETLOCAL, l_pr); c.op(OP_CONVERT_S); c.op_u30(OP_PUSHSTRING, s_semi); c.op_u30_u30(OP_CALLPROPERTY, mn_split, 1);
    c.op_u30(OP_SETLOCAL, l_paths);
    c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_SETLOCAL, l_i);
    c.place(l_outer); c.op(OP_LABEL);
    c.op_u30(OP_GETLOCAL, l_i); c.op_u30(OP_GETLOCAL, l_paths); c.op_u30(OP_GETPROPERTY, mn_len); c.branch(OP_IFGE, l_outer_end);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_SETLOCAL, l_obj);
    c.op_u30(OP_GETLOCAL, l_paths); c.op_u30(OP_GETLOCAL, l_i); c.op_u30(OP_GETPROPERTY, mnl);
    c.op(OP_CONVERT_S); c.op_u30(OP_PUSHSTRING, s_dot); c.op_u30_u30(OP_CALLPROPERTY, mn_split, 1); c.op_u30(OP_SETLOCAL, l_segs);
    c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_SETLOCAL, l_j);
    c.place(l_inner); c.op(OP_LABEL);
    c.op_u30(OP_GETLOCAL, l_j); c.op_u30(OP_GETLOCAL, l_segs); c.op_u30(OP_GETPROPERTY, mn_len); c.branch(OP_IFGE, l_inner_end);
    // a step into nothing stops the walk there (null or undefined), rather than throwing every frame
    c.op_u30(OP_GETLOCAL, l_obj); c.op(OP_PUSHNULL); c.branch(OP_IFEQ, l_inner_end);
    c.op_u30(OP_GETLOCAL, l_obj); c.op_u30(OP_GETLOCAL, l_segs); c.op_u30(OP_GETLOCAL, l_j); c.op_u30(OP_GETPROPERTY, mnl);
    c.op(OP_CONVERT_S); c.op_u30(OP_GETPROPERTY, mnl); c.op_u30(OP_SETLOCAL, l_obj);
    c.op_u30(OP_GETLOCAL, l_j); c.op(OP_PUSHBYTE); c.op(1); c.op(OP_ADD); c.op(OP_CONVERT_I); c.op_u30(OP_SETLOCAL, l_j);
    c.branch(OP_JUMP, l_inner);
    c.place(l_inner_end);
    c.op_u30(OP_GETLOCAL, l_obj); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_semi); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, l_i); c.op(OP_PUSHBYTE); c.op(1); c.op(OP_ADD); c.op(OP_CONVERT_I); c.op_u30(OP_SETLOCAL, l_i);
    c.branch(OP_JUMP, l_outer);
    c.place(l_outer_end);
    c.place(l_noprobe);
    c.op_u30(OP_PUSHSTRING, s_nl); c.op(OP_ADD);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);

    c.place(l_skip);
    c.op(OP_RETURNVOID);

    let rec = abc.add_method(MethodInfo {
        param_types: vec![0], return_type: 0, name: n_rec, flags: 0, options: vec![], param_names: vec![],
    });
    abc.add_body(MethodBody {
        method: rec, max_stack: 10, local_count: 14, init_scope_depth: 0, max_scope_depth: 2,
        code: c.finish(), exceptions: vec![], traits: vec![],
    });
    abc.add_instance_method_trait(ci, mn_rec, rec);

    let mut ic = Code::default();
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHSCOPE);
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETLEX, mn_event); ic.op_u30(OP_GETPROPERTY, mn_enterframe);
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_rec);
    ic.op_u30_u30(OP_CALLPROPVOID, mn_addel, 2);
    ic.op(OP_POPSCOPE);
    let payload = ic.finish();
    let iinit = abc.instances[ci].iinit;
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit)
        .ok_or_else(|| anyhow::anyhow!("no ctor body"))?;
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(3);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Global UNCAUGHT-ERROR reporting: mirror every engine-side error onto the link socket
/// as a `SCRIPTERR:` line, the same channel Fraymakers has.
///
/// The asymmetry this closes is not cosmetic. Fraymakers mirrors every engine error to the
/// harness socket, which is what `tools/tests/script_error_scan.sh` reads; SSF2 had no
/// engine-error channel at all, so the same scan had nothing to see and a converted SSF2
/// character could throw all day in silence. `ERR:` is NOT the equivalent — that is a
/// command REPLY ("your request failed"), not unsolicited telemetry about the engine's own
/// code.
///
/// AIR exposes `loaderInfo.uncaughtErrorEvents`, and the runtime provides it whether or not
/// the SWF ever references it (SSF2's constant pool has none of these names — we intern
/// them). Registering there catches errors thrown anywhere the engine didn't handle them,
/// including inside loaded character content.
pub fn inject_error_reporter(blocks: &mut Blocks, doc_class_local: &str) -> anyhow::Result<()> {
    let abc = blocks.holding(doc_class_local)?;
    let ci = abc.find_class_by_name(doc_class_local)
        .ok_or_else(|| anyhow::anyhow!("class {doc_class_local} not found"))?;
    let events_ns = { let s = abc.intern_string("flash.events"); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };

    let mn_uee = q(abc, events_ns, "UncaughtErrorEvent");
    let mn_uncaught = q(abc, pub_ns, "UNCAUGHT_ERROR");
    let mn_loaderinfo = q(abc, pub_ns, "loaderInfo");
    let mn_ueevents = q(abc, pub_ns, "uncaughtErrorEvents");
    let mn_addel = q(abc, pub_ns, "addEventListener");
    // `text` is only populated when what was thrown is an error EVENT; a thrown Error object
    // leaves it empty, which is the common case and reports as a bare tag with nothing after it.
    // The thrown object itself stringifies to the message and code, so report that and keep `text`
    // as the suffix for the cases where it is the one carrying detail.
    let mn_errobj = q(abc, pub_ns, "error");
    let mn_loadlog = q(abc, pub_ns, PEPTIDE_LOAD_LOG);
    let s_blank3 = abc.intern_string("");
    let mn_h = q(abc, pub_ns, "peptideOnError");
    let n_h = abc.intern_string("peptideOnError");
    let s_tag = abc.intern_string("SCRIPTERR: ");
    let s_nl = abc.intern_string("\n");

    // handler(e): if (peptideSock != null) peptideSock.writeUTFBytes("SCRIPTERR: " + e.text + "\n")
    let mut c = Code::default();
    let l_skip = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    // Buffered, not written. An error raised before the link is up would otherwise be lost, and
    // those are the ones worth having: a boot that dies takes its own explanation with it. The
    // per-frame recorder sends whatever has accumulated as soon as the socket can carry it.
    c.op(OP_GETLOCAL0);
    let l_have = c.new_label();
    let l_joined = c.new_label();
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_loadlog); c.op(OP_DUP);
    c.branch(OP_IFTRUE, l_have);
    c.op(OP_POP); c.op_u30(OP_PUSHSTRING, s_blank3);
    c.branch(OP_JUMP, l_joined);
    c.place(l_have);
    c.op(OP_CONVERT_S);
    c.place(l_joined);
    c.op_u30(OP_PUSHSTRING, s_tag); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, 1); c.op_u30(OP_GETPROPERTY, mn_errobj); c.op(OP_CONVERT_S); c.op(OP_ADD);
    // Said ONCE. The thrown object already stringifies to the message; `text` is empty for
    // anything that is not an error event, and the runtime shipped to players answers
    // getStackTrace with the message again -- so printing all three produced the same code three
    // times over and buried the one thing that varies.
    c.op_u30(OP_PUSHSTRING, s_nl); c.op(OP_ADD);
    c.op_u30(OP_SETPROPERTY, mn_loadlog);
    c.place(l_skip);
    c.op(OP_RETURNVOID);

    let h = abc.add_method(MethodInfo {
        param_types: vec![0], return_type: 0, name: n_h, flags: 0, options: vec![], param_names: vec![],
    });
    abc.add_body(MethodBody {
        method: h, max_stack: 6, local_count: 3, init_scope_depth: 0, max_scope_depth: 2,
        code: c.finish(), exceptions: vec![], traits: vec![],
    });
    abc.add_instance_method_trait(ci, mn_h, h);

    // ctor: this.loaderInfo.uncaughtErrorEvents.addEventListener(UNCAUGHT_ERROR, this.peptideOnError)
    let mut ic = Code::default();
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHSCOPE);
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_loaderinfo); ic.op_u30(OP_GETPROPERTY, mn_ueevents);
    ic.op_u30(OP_GETLEX, mn_uee); ic.op_u30(OP_GETPROPERTY, mn_uncaught);
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_h);
    ic.op_u30_u30(OP_CALLPROPVOID, mn_addel, 2);
    ic.op(OP_POPSCOPE);
    let payload = ic.finish();
    let iinit = abc.instances[ci].iinit;
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit)
        .ok_or_else(|| anyhow::anyhow!("no ctor body"))?;
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(4);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Resolve the document class as a package-qualified name.
///
/// It is NOT in the public namespace, and a lookup that assumes it is throws. That is a
/// particularly nasty mistake inside a reporter: the handler fails while handling, so what
/// reaches the log is the reporter's own error and the real one is never seen.
fn doc_class_qname(abc: &mut Abc, doc_class: &str) -> u32 {
    let (pkg, local) = doc_class.rsplit_once('.').unwrap_or(("", doc_class));
    let p = abc.intern_string(pkg);
    let ns = abc.intern_namespace(NS_PACKAGE, p);
    let n = abc.intern_string(local);
    abc.intern_qname(ns, n)
}

/// Report every package that fails to load, over the same `SCRIPTERR` channel engine errors use.
///
/// A malformed package does not announce itself. The game asks for a data file, the player refuses
/// it, the failure is handled quietly, and what the author sees is a game that boots to a broken
/// state with nothing naming the file responsible -- or, when the failure lands mid-enumeration, a
/// game that does not come up at all. That is the single worst thing about authoring custom
/// content: the feedback is "it didn't work", with no line to read.
///
/// So both of the loader's error paths get a prologue that pushes the file name and the underlying
/// error text before the game's own handling runs. Nothing is suppressed -- the original body still
/// executes exactly as before, and the report is skipped whenever the link socket is not up, so
/// an unpatched or pre-connection load behaves as it always did.
pub fn inject_load_error_reporter(blocks: &mut Blocks, doc_class: &str) -> anyhow::Result<()> {
    let root = blocks.doc_root(doc_class, SSF2_RESOURCE_CLASS)?;
    let abc = blocks.holding(SSF2_RESOURCE_CLASS)?;
    let ci = abc.find_class_by_name(SSF2_RESOURCE_CLASS)
        .ok_or_else(|| anyhow::anyhow!("{SSF2_RESOURCE_CLASS} not found"))?;

    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_main = doc_class_qname(abc, doc_class);
    let mn_root = root.qname(abc);
    let mn_loadlog = q(abc, pub_ns, PEPTIDE_LOAD_LOG);
    let mn_sock = q(abc, pub_ns, "peptideSock");
    let mn_connected = q(abc, pub_ns, "connected");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_flush = q(abc, pub_ns, "flush");
    let mn_file = q(abc, pub_ns, SSF2_RESOURCE_FILE_FIELD);
    let s_tag = abc.intern_string("SCRIPTERR: package load failed: ");
    let s_sep = abc.intern_string(": ");
    let s_nl = abc.intern_string("\n");
    let s_blank = abc.intern_string("");

    for method_name in SSF2_RESOURCE_ERROR_METHODS {
        let method = abc.instances[ci].traits.iter().find_map(|t| match t.data {
            TraitKindData::Method { method, .. }
                if abc.multiname_local(t.name).as_deref() == Some(method_name) => Some(method),
            _ => None,
        });
        // Both handlers are expected, but a missing one is not worth failing a patch over: this
        // is a diagnostic, and losing one report is better than refusing to boot.
        let Some(method) = method else { continue };
        let Some(body_idx) = abc.bodies.iter().position(|b| b.method == method) else { continue };

        // if (Main.ROOT == null) skip;   — nothing to buffer onto yet
        // Main.ROOT.peptideLoadLog = (Main.ROOT.peptideLoadLog || "")
        //     + "SCRIPTERR: package load failed: " + this.<file> + ": " + arg1 + "\n";
        //
        // Appending rather than writing is what makes this work at all: these handlers run
        // during the boot, before the socket is writable. The READY tick drains the buffer the
        // moment the link is up. Every dereference is guarded so the diagnostic can never be the
        // reason a load fails -- the original handler still runs untouched right after.
        let mut c = Code::default();
        let l_skip = c.new_label();
        let root = |c: &mut Code| { c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); };
        root(&mut c); c.branch(OP_IFFALSE, l_skip);

        root(&mut c);                                   // target for the setproperty below
        let l_have = c.new_label();
        let l_joined = c.new_label();
        root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog); c.op(OP_DUP);
        c.branch(OP_IFTRUE, l_have);                    // already a string: keep it
        c.op(OP_POP); c.op_u30(OP_PUSHSTRING, s_blank); // first report: start from ""
        c.branch(OP_JUMP, l_joined);
        c.place(l_have);
        c.op(OP_CONVERT_S);
        c.place(l_joined);

        c.op_u30(OP_PUSHSTRING, s_tag); c.op(OP_ADD);
        c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_file); c.op(OP_CONVERT_S); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_sep); c.op(OP_ADD);
        c.op_u30(OP_GETLOCAL, 1); c.op(OP_CONVERT_S); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_nl); c.op(OP_ADD);
        c.op_u30(OP_SETPROPERTY, mn_loadlog);

        // Then send it NOW if the link is already up, rather than leaving it for the next frame.
        // A package failing its FIRST load ends the boot: the game stops, and a report waiting on
        // a frame that never arrives is a report nobody reads. Buffering still covers the earlier
        // failures, when there is no link yet; this covers the ones that are about to be fatal.
        let l_sent = c.new_label();
        root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.branch(OP_IFFALSE, l_sent);
        root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30(OP_GETPROPERTY, mn_connected);
        c.branch(OP_IFFALSE, l_sent);
        root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock);
        root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog);
        c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
        root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
        root(&mut c); c.op(OP_PUSHNULL); c.op_u30(OP_SETPROPERTY, mn_loadlog);
        c.place(l_sent);
        c.place(l_skip);

        let payload = c.finish();
        let body = &mut abc.bodies[body_idx];
        prepend_code(body, &payload);
        body.max_stack = body.max_stack.max(6);
        body.local_count = body.local_count.max(2);
    }
    Ok(())
}

/// Register one extra package with the engine at boot, so it can be asked for by id.
///
/// The id-to-file map is not built from the data directory. It comes from an obfuscated manifest
/// carried inside the engine, which means a package the manifest does not list is never opened --
/// no error, because nothing tried. That is a wall for anyone adding content: the file can be
/// perfectly well formed and still be invisible.
///
/// The engine already registers one package by hand, ahead of the manifest-driven ones, so a
/// hand-registered entry is a shape it fully supports rather than something forced on it. This
/// prepends another in exactly that shape. Nothing existing is touched: no manifest is rewritten
/// and no shipped data file is modified, so the only difference from stock is one additional entry
/// in the pool.
///
/// `kind` names the resource-type constant (`"STAGE"`, `"CHARACTER"`, ...). `file` is the name as
/// it appears in the data directory.
pub fn inject_extra_resource(blocks: &mut Blocks, id: &str, file: &str, guid: &str, kind: u8)
    -> anyhow::Result<()>
{
    let abc = blocks.holding("MenuController")?;
    let util_ns = { let s = abc.intern_string(SSF2_NS_UTIL); abc.intern_namespace(NS_PACKAGE, s) };
    let ctrl_ns = { let s = abc.intern_string(SSF2_NS_CONTROLLERS); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_rm = q(abc, util_ns, "ResourceManager");
    let mn_res = q(abc, util_ns, SSF2_RESOURCE_CLASS);
    let mn_add = q(abc, pub_ns, "addResource");
    let mn_pool = q(abc, pub_ns, SSF2_RESOURCE_POOL);
    let key_nsset = abc.intern_ns_set(vec![pub_ns]);
    let mn_key = abc.intern_multinamel(key_nsset);   // pool[<runtime key>]
    let s_id = abc.intern_string(id);
    let s_file = abc.intern_string(file);
    let s_guid = abc.intern_string(guid);

    // Hooked on the menu entry point, which is where the boot decides what to load. That timing is
    // the whole point: the table already exists by then, and this runs immediately before anything
    // is queued, so the entry is in place the first time the id is asked for.
    //
    // Two earlier homes both failed, in opposite ways, and the difference is worth keeping: the
    // table's own initialiser runs while the table is still null, and the queue call is verified
    // before the definitions it names have run, which the player rejects outright. This method is
    // verified with the same lookups the fast-boot rewrite already uses, so it is known good.
    let ci = abc.find_class_by_name("MenuController")
        .ok_or_else(|| anyhow::anyhow!("MenuController not found"))?;
    let method = abc.classes[ci].traits.iter().find_map(|t| match t.data {
        TraitKindData::Method { method, .. }
            if abc.multiname_local(t.name).as_deref() == Some(SSF2_MENU_ENTRY_METHOD) => Some(method),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("MenuController.{SSF2_MENU_ENTRY_METHOD} not found"))?;
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for {SSF2_MENU_ENTRY_METHOD}"))?;
    let _ = ctrl_ns;

    // if (pool[<id>] != null) skip;   -- the table doubles as the one-shot guard, so this needs no
    //                                    state of its own however often the entry point runs
    // ResourceManager.addResource(new Resource(id, file, file, guid, <kind>));
    //
    // The two filename arguments are the plain and obfuscated names. Passing the same value for
    // both means the entry resolves to the same file whichever naming a build reads.
    let mut c = Code::default();
    let l_skip = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    // if (pool == null) skip -- indexing a table that has not been built yet throws, and a throw
    // here escapes into the boot and stops it, which looks exactly like the package being at fault
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_GETPROPERTY, mn_pool);
    c.branch(OP_IFFALSE, l_skip);
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_GETPROPERTY, mn_pool);
    c.op_u30(OP_PUSHSTRING, s_id); c.op_u30(OP_GETPROPERTY, mn_key);
    c.branch(OP_IFTRUE, l_skip);

    c.op_u30(OP_GETLEX, mn_rm);
    c.op_u30(OP_FINDPROPSTRICT, mn_res);
    c.op_u30(OP_PUSHSTRING, s_id);
    c.op_u30(OP_PUSHSTRING, s_file);
    c.op_u30(OP_PUSHSTRING, s_file);
    c.op_u30(OP_PUSHSTRING, s_guid);
    c.op(OP_PUSHBYTE); c.op(kind);
    c.op_u30_u30(OP_CONSTRUCTPROP, mn_res, 5);
    c.op_u30_u30(OP_CALLPROPVOID, mn_add, 1);
    c.place(l_skip);
    c.op(OP_POPSCOPE);

    let payload = c.finish();
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(9);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Catch errors thrown INSIDE a package while it loads, and survive them.
///
/// This is the surface that matters most and the one nothing was watching. An error raised by a
/// package's own code as it initialises is not dispatched to the application: it goes to the
/// loader that opened it. With no listener there the runtime treats it as unhandled and ENDS THE
/// PROCESS, which is why a malformed package reads as the game reaching its ready state and then
/// simply disappearing, with no script error and no crash report to look at.
///
/// Listening turns that into a line naming the file and the error, and marking it handled keeps
/// the game running so the next package still gets its turn. One bad package should cost its own
/// content, not the session.
pub fn inject_package_error_reporter(blocks: &mut Blocks, doc_class: &str) -> anyhow::Result<()> {
    let root = blocks.doc_root(doc_class, SSF2_RESOURCE_CLASS)?;
    let abc = blocks.holding(SSF2_RESOURCE_CLASS)?;
    let ci = abc.find_class_by_name(SSF2_RESOURCE_CLASS)
        .ok_or_else(|| anyhow::anyhow!("{SSF2_RESOURCE_CLASS} not found"))?;
    let events_ns = { let s = abc.intern_string("flash.events"); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };

    let mn_uee = q(abc, events_ns, "UncaughtErrorEvent");
    let mn_uncaught = q(abc, pub_ns, "UNCAUGHT_ERROR");
    let mn_cli = q(abc, pub_ns, "contentLoaderInfo");
    let mn_ueevents = q(abc, pub_ns, "uncaughtErrorEvents");
    let mn_addel = q(abc, pub_ns, "addEventListener");
    let mn_prevent = q(abc, pub_ns, "preventDefault");
    let mn_errobj = q(abc, pub_ns, "error");
    let mn_loader = q(abc, pub_ns, SSF2_RESOURCE_LOADER_FIELD);
    let mn_file = q(abc, pub_ns, SSF2_RESOURCE_FILE_FIELD);
    let mn_main = doc_class_qname(abc, doc_class);
    let mn_root = root.qname(abc);
    let mn_loadlog = q(abc, pub_ns, PEPTIDE_LOAD_LOG);
    let mn_sock = q(abc, pub_ns, "peptideSock");
    let mn_connected = q(abc, pub_ns, "connected");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_flush = q(abc, pub_ns, "flush");
    let mn_h = q(abc, pub_ns, "peptideOnPackageError");
    let n_h = abc.intern_string("peptideOnPackageError");
    let s_tag = abc.intern_string("SCRIPTERR: package threw while loading: ");
    let s_sep = abc.intern_string(": ");
    let s_nl = abc.intern_string("\n");
    let s_blank = abc.intern_string("");

    // handler(e): mark handled so the runtime does not end the process, then record which package
    // it was and what it threw. Recording second is deliberate -- if anything below were to fail,
    // the game has already been kept alive.
    let mut c = Code::default();
    let l_skip = c.new_label();
    let root = |c: &mut Code| { c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); };
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op_u30(OP_GETLOCAL, 1); c.op_u30_u30(OP_CALLPROPVOID, mn_prevent, 0);

    root(&mut c); c.branch(OP_IFFALSE, l_skip);
    root(&mut c);
    let l_have = c.new_label();
    let l_joined = c.new_label();
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog); c.op(OP_DUP);
    c.branch(OP_IFTRUE, l_have);
    c.op(OP_POP); c.op_u30(OP_PUSHSTRING, s_blank);
    c.branch(OP_JUMP, l_joined);
    c.place(l_have);
    c.op(OP_CONVERT_S);
    c.place(l_joined);
    c.op_u30(OP_PUSHSTRING, s_tag); c.op(OP_ADD);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_file); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_sep); c.op(OP_ADD);
    c.op_u30(OP_GETLOCAL, 1); c.op_u30(OP_GETPROPERTY, mn_errobj); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30(OP_PUSHSTRING, s_nl); c.op(OP_ADD);
    c.op_u30(OP_SETPROPERTY, mn_loadlog);

    // send it now if the link allows; a package that kills the boot leaves no later chance
    let l_sent = c.new_label();
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.branch(OP_IFFALSE, l_sent);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30(OP_GETPROPERTY, mn_connected);
    c.branch(OP_IFFALSE, l_sent);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
    root(&mut c); c.op(OP_PUSHNULL); c.op_u30(OP_SETPROPERTY, mn_loadlog);
    c.place(l_sent);
    c.place(l_skip);
    c.op(OP_RETURNVOID);

    let h = abc.add_method(MethodInfo {
        param_types: vec![0], return_type: 0, name: n_h, flags: 0, options: vec![], param_names: vec![],
    });
    abc.add_body(MethodBody {
        method: h, max_stack: 7, local_count: 3, init_scope_depth: 0, max_scope_depth: 2,
        code: c.finish(), exceptions: vec![], traits: vec![],
    });
    abc.add_instance_method_trait(ci, mn_h, h);

    // Attached where the load STARTS rather than in the constructor, because the loader has to
    // exist before it can be listened to.
    let method = abc.instances[ci].traits.iter().find_map(|t| match t.data {
        TraitKindData::Method { method, .. }
            if abc.multiname_local(t.name).as_deref() == Some(SSF2_RESOURCE_LOAD_METHOD) => Some(method),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("{SSF2_RESOURCE_CLASS}.{SSF2_RESOURCE_LOAD_METHOD} not found"))?;
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for {SSF2_RESOURCE_LOAD_METHOD}"))?;

    let mut ic = Code::default();
    let l_noloader = ic.new_label();
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHSCOPE);
    // Through the public accessor, NOT the field behind it. The field is private, and a public
    // lookup of a private name throws rather than returning nothing -- which, prepended to the
    // method that starts every load, meant the first load threw and the queue never advanced. The
    // symptom was a loading screen that spun forever and then reported failure at the end.
    ic.op(OP_GETLOCAL0); ic.op_u30_u30(OP_CALLPROPERTY, mn_loader, 0); ic.branch(OP_IFFALSE, l_noloader);
    ic.op(OP_GETLOCAL0); ic.op_u30_u30(OP_CALLPROPERTY, mn_loader, 0);
    ic.op_u30(OP_GETPROPERTY, mn_cli); ic.op_u30(OP_GETPROPERTY, mn_ueevents);
    ic.op_u30(OP_GETLEX, mn_uee); ic.op_u30(OP_GETPROPERTY, mn_uncaught);
    ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_h);
    ic.op_u30_u30(OP_CALLPROPVOID, mn_addel, 2);
    ic.place(l_noloader);
    ic.op(OP_POPSCOPE);

    let payload = ic.finish();
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(5);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Name the stage part a package is missing, before the game trips over it.
///
/// A stage clip has a required shape, and the game walks it by name without checking as it goes.
/// Miss one and what surfaces is a type error with no property, no file and no line -- the author
/// is told something was undefined, not that their stage has no `foreground`. That is close to
/// useless when the whole problem is that the clip tree has to be built a particular way and
/// nothing says so.
///
/// So check the tree at the point the package is validated, and report each missing part BY NAME
/// while there is still context to report it with. The game's own behaviour is untouched: this
/// only reads, and it reads before the walk that would fail.
pub fn inject_stage_shape_check(blocks: &mut Blocks, doc_class: &str) -> anyhow::Result<()> {
    let root = blocks.doc_root(doc_class, "ResourceManager")?;
    let abc = blocks.holding("ResourceManager")?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_main = doc_class_qname(abc, doc_class);
    let mn_root = root.qname(abc);
    let mn_loadlog = q(abc, pub_ns, PEPTIDE_LOAD_LOG);
    let mn_sock = q(abc, pub_ns, "peptideSock");
    let mn_connected = q(abc, pub_ns, "connected");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_flush = q(abc, pub_ns, "flush");
    let mn_mc = q(abc, pub_ns, "MC");
    let mn_id = q(abc, pub_ns, "ID");
    let mn_type = q(abc, pub_ns, "Type");
    let mn_stagemc = q(abc, pub_ns, SSF2_STAGE_CLIP);
    let s_pre = abc.intern_string("SCRIPTERR: stage '");
    let s_mid = abc.intern_string("' is missing a required part: ");
    let s_nl = abc.intern_string("\n");
    let s_blank = abc.intern_string("");
    let parts: Vec<(u32, u32)> = SSF2_STAGE_PARTS.iter()
        .map(|n| (q(abc, pub_ns, n), abc.intern_string(n)))
        .collect();
    let mn_clip = q(abc, pub_ns, SSF2_STAGE_CLIP);
    let s_clip = abc.intern_string(SSF2_STAGE_CLIP);

    let ci = abc.find_class_by_name("ResourceManager")
        .ok_or_else(|| anyhow::anyhow!("ResourceManager not found"))?;
    let method = abc.classes[ci].traits.iter().find_map(|t| match t.data {
        TraitKindData::Method { method, .. }
            if abc.multiname_local(t.name).as_deref() == Some("validateResource") => Some(method),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("ResourceManager.validateResource not found"))?;
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for validateResource"))?;
    let base_local = abc.bodies[body_idx].local_count.max(2);
    let (l_res, l_clip) = (base_local, base_local + 1);

    let mut c = Code::default();
    let l_done = c.new_label();
    let root = |c: &mut Code| { c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); };
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    root(&mut c); c.branch(OP_IFFALSE, l_done);           // nowhere to report to yet
    c.op_u30(OP_GETLOCAL, 1); c.op(OP_DUP); c.op_u30(OP_SETLOCAL, l_res);
    c.branch(OP_IFFALSE, l_done);
    // stages only; a character or a sound has no clip tree to check
    c.op_u30(OP_GETLOCAL, l_res); c.op_u30(OP_GETPROPERTY, mn_type);
    c.op(OP_PUSHBYTE); c.op(SSF2_RESOURCE_TYPE_STAGE); c.branch(OP_IFNE, l_done);
    c.op_u30(OP_GETLOCAL, l_res); c.op_u30(OP_GETPROPERTY, mn_mc); c.op(OP_DUP);
    c.branch(OP_IFFALSE, l_done);
    c.op_u30(OP_GETPROPERTY, mn_stagemc); c.op(OP_DUP); c.op_u30(OP_SETLOCAL, l_clip);

    // One report per missing name. `report` leaves the log longer by one line; the flush at the
    // end sends whatever accumulated, so a stage missing three parts says so three times rather
    // than making the author fix one and run again.
    let report = |c: &mut Code, name_str: u32| {
        let l_have = c.new_label();
        let l_joined = c.new_label();
        root(c);
        root(c); c.op_u30(OP_GETPROPERTY, mn_loadlog); c.op(OP_DUP);
        c.branch(OP_IFTRUE, l_have);
        c.op(OP_POP); c.op_u30(OP_PUSHSTRING, s_blank);
        c.branch(OP_JUMP, l_joined);
        c.place(l_have);
        c.op(OP_CONVERT_S);
        c.place(l_joined);
        c.op_u30(OP_PUSHSTRING, s_pre); c.op(OP_ADD);
        c.op_u30(OP_GETLOCAL, l_res); c.op_u30(OP_GETPROPERTY, mn_id); c.op(OP_CONVERT_S); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_mid); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, name_str); c.op(OP_ADD);
        c.op_u30(OP_PUSHSTRING, s_nl); c.op(OP_ADD);
        c.op_u30(OP_SETPROPERTY, mn_loadlog);
    };

    // no stage clip at all: say that and stop, since there is nothing left to look inside
    let l_haveclip = c.new_label();
    c.branch(OP_IFTRUE, l_haveclip);
    report(&mut c, s_clip);
    c.branch(OP_JUMP, l_done);
    c.place(l_haveclip);
    let _ = mn_clip;

    for (mn_part, s_part) in &parts {
        let l_ok = c.new_label();
        c.op_u30(OP_GETLOCAL, l_clip); c.op_u30(OP_GETPROPERTY, *mn_part);
        c.branch(OP_IFTRUE, l_ok);
        report(&mut c, *s_part);
        c.place(l_ok);
    }
    c.place(l_done);

    // send whatever was found straight away: the walk that fails comes next
    let l_sent = c.new_label();
    root(&mut c); c.branch(OP_IFFALSE, l_sent);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog); c.branch(OP_IFFALSE, l_sent);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.branch(OP_IFFALSE, l_sent);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30(OP_GETPROPERTY, mn_connected);
    c.branch(OP_IFFALSE, l_sent);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
    root(&mut c); c.op(OP_PUSHNULL); c.op_u30(OP_SETPROPERTY, mn_loadlog);
    c.place(l_sent);
    c.op(OP_POPSCOPE);

    // Everything above is wrapped in a catch-all, and that is what makes it safe to run at all.
    // This code reads a resource WHILE the game is validating it, which is the one moment it must
    // not misbehave: an error escaping here does not just lose the report, it takes the load
    // itself down, and the queue stops with a loading screen spinning behind it. Every read is
    // guarded already; the handler is for the ones that turn out not to be. Whatever happens, the
    // game's own validation runs next exactly as it would have.
    let l_end = c.new_label();
    c.branch(OP_JUMP, l_end);
    let handler_at = c.len();
    c.op(OP_POP);                 // discard whatever was thrown and fall into the original body
    c.place(l_end);

    let payload = c.finish();
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.exceptions.push(Exception {
        from: 0, to: handler_at as u32, target: handler_at as u32,
        exc_type: 0, var_name: 0,   // catch anything, bind it to nothing
    });
    body.max_stack = body.max_stack.max(8);
    body.local_count = body.local_count.max(l_clip + 1);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}


/// The source file and first line a method was compiled from, read out of the debug instructions
/// the compiler left in its bytecode (`debugfile` carries the path, `debugline` the line).
/// Absent from a stripped build, in which case there is simply nothing to say.
fn source_location(abc: &Abc, code: &[u8]) -> Option<(String, u32)> {
    let (mut file, mut line) = (None, None);
    for (at, _) in crate::declared_write::instructions(code) {
        if file.is_some() && line.is_some() { break }
        let first = crate::disasm::u30(code, &mut (at + 1));
        match code[at] {
            0xf1 => file = abc.strings.get(first as usize - 1).cloned(),
            0xf0 => line = Some(first),
            _ => {}
        }
    }
    let f = file?;
    // the compiler writes a full authoring path; only the file itself means anything to a reader
    let short = f.rsplit([';', '\\', '/']).next().unwrap_or(&f).to_string();
    Some((short, line?))
}

/// Attribute a thrown error to the place it came from, and let it carry on.
///
/// The runtime shipped to players strips line information out of errors, so what surfaces is a
/// bare code with no property, file or line -- which is the single most useless form an error can
/// take. The bytecode, though, still carries the file and line it was compiled from. So instead of
/// asking the error where it came from, wrap the method and let the METHOD say: anything thrown
/// inside it is reported against its own source location and then rethrown untouched, so the game
/// behaves exactly as it would have and the log gains the one fact it was missing.
/// Stands in for the error message inside a report, so the place it happened and the reason it
/// happened can sit either side of it without assembling the line in pieces at runtime.
const MARKER: &str = "\u{1}";

/// What a failure at a given place in the engine actually MEANS for the package that caused it.
///
/// Each of these was paid for once. The engine reports a type error or a null read from deep
/// inside its own code, with nothing naming the package or the mistake; the mapping from "it threw
/// here" to "your stage is built wrong in this specific way" is the expensive part, and there is no
/// reason for the next person to buy it again. Anything not listed still reports its file and line,
/// which is the raw material for adding a line here.
const PACKAGE_FAULT_HINTS: &[(&str, u32, &str)] = &[
    ("StageData.as", 409,
     "a boundary is a CLIP, not a shape. wrap deathBoundary/camBoundary in their own sprites"),
    ("StageData.as", 410,
     "the smash ball boundary is a CLIP, not a shape"),
    ("StageData.as", 411,
     "the blast boundary is a CLIP, not a shape"),
    ("ResourceManager.as", 659,
     "initAPI must RETURN the class carrying BASE_CLASSES; returning nothing reads the map off null"),
    ("ResourceManager.as", 662,
     "initAPI must RETURN the class carrying BASE_CLASSES; returning nothing reads the map off null"),
    ("GameController.as", 258,
     "getProp(\"stage\") must return a CLASS. check the package registered its stage class"),
    ("GameController.as", 150,
     "the stage clip is missing: the game looks for a clip linked as stage_<id>"),
];

/// The explanation for a failure at this file and line, if one is known.
fn fault_hint(file: &str, line: u32) -> Option<&'static str> {
    PACKAGE_FAULT_HINTS.iter()
        .find(|(f, l, _)| *l == line && file == *f)
        .map(|(_, _, why)| *why)
}

pub fn inject_error_locator(blocks: &mut Blocks, doc_class: &str, class_local: &str, method_name: &str,
    is_static: bool) -> anyhow::Result<()>
{
    let root = blocks.doc_root(doc_class, class_local)?;
    let abc = blocks.holding(class_local)?;
    let ci = abc.find_class_by_name(class_local)
        .ok_or_else(|| anyhow::anyhow!("class {class_local} not found"))?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_main = doc_class_qname(abc, doc_class);
    let mn_root = root.qname(abc);
    let mn_loadlog = q(abc, pub_ns, PEPTIDE_LOAD_LOG);
    let mn_sock = q(abc, pub_ns, "peptideSock");
    let mn_connected = q(abc, pub_ns, "connected");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_flush = q(abc, pub_ns, "flush");
    let mn_lasterr = q(abc, pub_ns, PEPTIDE_LAST_ERR);

    let method = if method_name == "<ctor>" {
        abc.instances[ci].iinit
    } else {
        let traits = if is_static { &abc.classes[ci].traits } else { &abc.instances[ci].traits };
        traits.iter().find_map(|t| match t.data {
            TraitKindData::Method { method, .. }
                if abc.multiname_local(t.name).as_deref() == Some(method_name) => Some(method),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("{class_local}.{method_name} not found"))?
    };
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for {class_local}.{method_name}"))?;

    // One handler per LINE, not one per method. The compiler left a `debugline` marker at the
    // start of every statement, so the body is already carved into regions of known line; a
    // handler scoped to each reports the line it covers. That is how a runtime with its line
    // information stripped can still be made to say line 219, rather than "somewhere in here".
    let (file, regions) = {
        let b = &abc.bodies[body_idx];
        (source_location(abc, &b.code).map(|(f, _)| f), line_regions(&b.code))
    };
    let (Some(file), false) = (file, regions.is_empty()) else { return Ok(()) };

    let s_nl = abc.intern_string("\n");
    let s_blank = abc.intern_string("");
    let s_marker = abc.intern_string(MARKER);
    let mn_replace = q(abc, pub_ns, "replace");
    let err_local = abc.bodies[body_idx].local_count.max(1);
    // The file already names the class, so naming it again earns nothing. `file:line method` says
    // where and what, once each.
    let tags: Vec<(u32, u32, u32)> = regions.iter().map(|(from, to, line)| {
        let why = fault_hint(&file, *line).map(|w| format!("\n      {w}")).unwrap_or_default();
        // the message goes between the two, so the hint is emitted as a suffix the handler appends
        let t = abc.intern_string(&format!("SCRIPTERR: {file}:{line} {method_name}: {MARKER}{why}"));
        (*from, *to, t)
    }).collect();

    let mut handlers: Vec<(u32, u32, u32)> = Vec::new();
    let mut appended: Vec<u8> = Vec::new();
    let base = abc.bodies[body_idx].code.len() as u32;
    for (from, to, s_tag) in &tags {
        let at = base + appended.len() as u32;
        let mut h = Code::default();
        let l_skip = h.new_label();
        let root = |c: &mut Code| { c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); };
        // Park the thrown object in a local. Juggling it on the stack while building a string
        // around it is how you end up appending the message to itself.
        h.op_u30(OP_SETLOCAL, err_local);
        root(&mut h); h.branch(OP_IFFALSE, l_skip);
        // Report each error ONCE, at the innermost place that saw it. An error passes through
        // every frame on its way out, and a line per frame is the same failure restated from
        // further and further away -- the first one is the only one that says where it happened,
        // and in a small console the rest just push it off the top.
        root(&mut h); h.op_u30(OP_GETPROPERTY, mn_lasterr);
        h.op_u30(OP_GETLOCAL, err_local); h.branch(OP_IFSTRICTEQ, l_skip);
        root(&mut h); h.op_u30(OP_GETLOCAL, err_local); h.op_u30(OP_SETPROPERTY, mn_lasterr);
        root(&mut h);
        let l_have = h.new_label();
        let l_joined = h.new_label();
        root(&mut h); h.op_u30(OP_GETPROPERTY, mn_loadlog); h.op(OP_DUP);
        h.branch(OP_IFTRUE, l_have);
        h.op(OP_POP); h.op_u30(OP_PUSHSTRING, s_blank);
        h.branch(OP_JUMP, l_joined);
        h.place(l_have);
        h.op(OP_CONVERT_S);
        h.place(l_joined);
        // The tag carries a marker where the message belongs, so "where" and "why" can sit on
        // either side of "what" without building the string in three separate pieces here.
        h.op_u30(OP_PUSHSTRING, *s_tag);
        h.op_u30(OP_PUSHSTRING, s_marker);
        h.op_u30(OP_GETLOCAL, err_local); h.op(OP_CONVERT_S);
        h.op_u30_u30(OP_CALLPROPERTY, mn_replace, 2);
        h.op(OP_ADD);
        h.op_u30(OP_PUSHSTRING, s_nl); h.op(OP_ADD);
        h.op_u30(OP_SETPROPERTY, mn_loadlog);
        // send at once: whatever threw here may well stop the frame that would otherwise drain it
        let l_sent = h.new_label();
        root(&mut h); h.op_u30(OP_GETPROPERTY, mn_sock); h.branch(OP_IFFALSE, l_sent);
        root(&mut h); h.op_u30(OP_GETPROPERTY, mn_sock); h.op_u30(OP_GETPROPERTY, mn_connected);
        h.branch(OP_IFFALSE, l_sent);
        root(&mut h); h.op_u30(OP_GETPROPERTY, mn_sock);
        root(&mut h); h.op_u30(OP_GETPROPERTY, mn_loadlog);
        h.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
        root(&mut h); h.op_u30(OP_GETPROPERTY, mn_sock); h.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
        root(&mut h); h.op(OP_PUSHNULL); h.op_u30(OP_SETPROPERTY, mn_loadlog);
        h.place(l_sent);
        h.place(l_skip);
        // rethrow untouched, so nothing downstream can tell this was here
        h.op_u30(OP_GETLOCAL, err_local); h.op(OP_THROW);
        appended.extend_from_slice(&h.finish());
        handlers.push((*from, *to, at));
    }

    let body = &mut abc.bodies[body_idx];
    body.code.extend_from_slice(&appended);
    for (from, to, at) in handlers {
        body.exceptions.push(Exception { from, to, target: at, exc_type: 0, var_name: 0 });
    }
    body.max_stack = body.max_stack.max(8);
    body.local_count = body.local_count.max(err_local + 1);
    Ok(())
}

/// Carve a method into (from, to, line) regions using the `debugline` markers the compiler left at
/// the start of each statement. Capped: a handler per line on a very large method costs bytes for
/// diminishing return.
fn line_regions(code: &[u8]) -> Vec<(u32, u32, u32)> {
    let mut marks: Vec<(u32, u32)> = Vec::new();
    let mut whole = true;
    for (at, len) in crate::declared_write::instructions(code) {
        if code[at] == 0xf0 { marks.push((at as u32, crate::disasm::u30(code, &mut (at + 1)))); }
        if marks.len() > 1000 { whole = at + len == code.len(); break }
    }
    // (past the cap the rest of the method is no one line's, so it gets no region)
    let end = whole.then_some(code.len() as u32);
    marks.iter().enumerate()
        .filter_map(|(n, (at, line))| Some((*at, marks.get(n + 1).map(|(a, _)| *a).or(end)?, *line)))
        .filter(|(f, t, _)| t > f)
        .collect()
}

/// Report every time a named method is entered, over the same channel the errors use.
///
/// When a package is refused, the message alone rarely says WHERE: the runtime shipped to players
/// omits the detail, so an error reads as a bare code with no property, file or line. Knowing how
/// far the engine got before it threw is the next best thing and is usually enough -- the last
/// method to report is the one to read.
///
/// Deliberately blunt. It is a probe for triaging one bad package, not something to leave on.
pub fn inject_method_probe(blocks: &mut Blocks, doc_class: &str, class_local: &str, method_name: &str, is_static: bool, subject: Option<&str>)
    -> anyhow::Result<()>
{
    let root = blocks.doc_root(doc_class, class_local)?;
    let abc = blocks.holding(class_local)?;
    let ci = abc.find_class_by_name(class_local)
        .ok_or_else(|| anyhow::anyhow!("class {class_local} not found"))?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_main = doc_class_qname(abc, doc_class);
    let mn_root = root.qname(abc);
    let mn_loadlog = q(abc, pub_ns, PEPTIDE_LOAD_LOG);
    let mn_sock = q(abc, pub_ns, "peptideSock");
    let mn_connected = q(abc, pub_ns, "connected");
    let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_flush = q(abc, pub_ns, "flush");
    // The bytecode carries the file and line it was compiled from. The runtime will not tell us
    // where an error came from, but a probe can say where it IS -- and "the last place reached
    // was this file at this line" is the same answer arrived at from the other side.
    let s_nl2 = abc.intern_string("\n");
    let s_blank = abc.intern_string("");

    // A constructor is not a trait, so it cannot be found by name like everything else -- and it
    // is often exactly where a failure lands, since that is where an object is wired up.
    let method = if method_name == "<ctor>" {
        abc.instances[ci].iinit
    } else {
        let traits = if is_static { &abc.classes[ci].traits } else { &abc.instances[ci].traits };
        traits.iter().find_map(|t| match t.data {
            TraitKindData::Method { method, .. }
                if abc.multiname_local(t.name).as_deref() == Some(method_name) => Some(method),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("{class_local}.{method_name} not found"))?
    };
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for {class_local}.{method_name}"))?;

    let s_tag = {
        let body = abc.bodies.iter().find(|b| b.method == method);
        let at = body.and_then(|b| source_location(abc, &b.code))
            .map(|(f, l)| format!(" ({f}:{l})")).unwrap_or_default();
        abc.intern_string(&format!("SCRIPTERR: reached {class_local}.{method_name}{at} "))
    };

    let mut c = Code::default();
    let l_skip = c.new_label();
    let root = |c: &mut Code| { c.op_u30(OP_GETLEX, mn_main); c.op_u30(OP_GETPROPERTY, mn_root); };
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    root(&mut c); c.branch(OP_IFFALSE, l_skip);
    root(&mut c);
    let l_have = c.new_label();
    let l_joined = c.new_label();
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog); c.op(OP_DUP);
    c.branch(OP_IFTRUE, l_have);
    c.op(OP_POP); c.op_u30(OP_PUSHSTRING, s_blank);
    c.branch(OP_JUMP, l_joined);
    c.place(l_have);
    c.op(OP_CONVERT_S);
    c.place(l_joined);
    c.op_u30(OP_PUSHSTRING, s_tag); c.op(OP_ADD);
    // Optionally say WHICH subject, read through a public accessor. "a load started" is not
    // actionable when thirty are in flight; "this one started and never finished" is.
    if let Some(g) = subject {
        // Several subjects, `|` separated, each a dotted path. Correlating two facts in one line
        // is usually the whole job: "which resource" next to "what it exposes" answers a question
        // that either alone only narrows.
        let s_bar = abc.intern_string(" | ");
        for (n, part) in g.split('|').enumerate() {
            if n > 0 { c.op_u30(OP_PUSHSTRING, s_bar); c.op(OP_ADD); }
            // an instance method describes itself; a static one describes what it was handed
            if is_static { c.op_u30(OP_GETLOCAL, 1); } else { c.op(OP_GETLOCAL0); }
            // "*" means the subject IS the argument rather than a property of it
            if part != "*" {
                for hop in part.split('.') {
                    let mn_g = q(abc, pub_ns, hop);
                    c.op_u30(OP_GETPROPERTY, mn_g);
                }
            }
            c.op(OP_CONVERT_S); c.op(OP_ADD);
        }
    }
    c.op_u30(OP_PUSHSTRING, s_nl2); c.op(OP_ADD);
    c.op_u30(OP_SETPROPERTY, mn_loadlog);

    let l_sent = c.new_label();
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.branch(OP_IFFALSE, l_sent);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30(OP_GETPROPERTY, mn_connected);
    c.branch(OP_IFFALSE, l_sent);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_loadlog);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    root(&mut c); c.op_u30(OP_GETPROPERTY, mn_sock); c.op_u30_u30(OP_CALLPROPVOID, mn_flush, 0);
    root(&mut c); c.op(OP_PUSHNULL); c.op_u30(OP_SETPROPERTY, mn_loadlog);
    c.place(l_sent);
    c.place(l_skip);
    c.op(OP_POPSCOPE);

    // A probe must never be the reason something breaks. Reading a subject can throw -- following
    // a path into an object that does not have it is exactly the situation being investigated --
    // so anything thrown here is dropped and the method carries on as though the probe were not
    // there.
    let l_end = c.new_label();
    c.branch(OP_JUMP, l_end);
    let handler_at = c.len();
    c.op(OP_POP);
    c.place(l_end);

    let payload = c.finish();
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.exceptions.push(Exception {
        from: 0, to: handler_at as u32, target: handler_at as u32, exc_type: 0, var_name: 0,
    });
    body.max_stack = body.max_stack.max(6);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// A hook point: as the named method starts, the script interpreter is told the hook's name,
/// the object and the method's first `nargs` arguments (`PeptideInterp.hook`, which does nothing
/// until a script is listening). Anything thrown while telling is dropped, so a listener cannot
/// break the method it listens to.
pub fn inject_script_hook(blocks: &mut Blocks, class_local: &str, method_name: &str, hook: &str, nargs: usize) -> anyhow::Result<()> {
    let abc = blocks.holding(class_local)?;
    let ci = abc.find_class_by_name(class_local).ok_or_else(|| anyhow::anyhow!("class {class_local} not found"))?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let (method, is_static) = {
        let find = |traits: &[Trait]| traits.iter().find_map(|t| match t.data {
            TraitKindData::Method { method, .. } if abc.multiname_local(t.name).as_deref() == Some(method_name) => Some(method),
            _ => None,
        });
        match (find(&abc.instances[ci].traits), find(&abc.classes[ci].traits)) {
            (Some(m), _) => (m, false),
            (None, Some(m)) => (m, true),
            _ => anyhow::bail!("{class_local}.{method_name} not found"),
        }
    };
    let _ = is_static;
    let params = abc.methods[method as usize].param_types.len();
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for {class_local}.{method_name}"))?;
    let mn_interp = q(abc, pub_ns, "PeptideInterp");
    let mn_hook = q(abc, pub_ns, "hook");
    let s_name = abc.intern_string(hook);
    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op_u30(OP_GETLEX, mn_interp);
    c.op_u30(OP_PUSHSTRING, s_name);
    c.op(OP_GETLOCAL0);
    for i in 1..=2usize {
        if i <= nargs && i <= params { c.op_u30(OP_GETLOCAL, i as u32); } else { c.op(OP_PUSHNULL); }
    }
    c.op_u30_u30(OP_CALLPROPVOID, mn_hook, 4);
    c.op(OP_POPSCOPE);
    let l_end = c.new_label();
    c.branch(OP_JUMP, l_end);
    let handler_at = c.len();
    c.op(OP_POP);
    c.place(l_end);
    let payload = c.finish();
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.exceptions.push(Exception { from: 0, to: handler_at as u32, target: handler_at as u32, exc_type: 0, var_name: 0 });
    body.max_stack = body.max_stack.max(5);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1);
    Ok(())
}

/// A hook point at a method's END: the script interpreter is told once the method has run,
/// whatever way it returned. The method keeps its code under a name of its own, and a new
/// method takes its place under the old name: it runs the kept one, tells the interpreter, and
/// gives back what the kept one gave. Anything thrown while telling is dropped.
pub fn inject_script_hook_end(blocks: &mut Blocks, class_local: &str, method_name: &str, hook: &str, nargs: usize) -> anyhow::Result<()> {
    const METHOD_NEEDS_ARGUMENTS: u8 = 0x01;
    const METHOD_NEEDS_REST: u8 = 0x04;
    const METHOD_HAS_OPTIONAL: u8 = 0x08;
    const METHOD_HAS_PARAM_NAMES: u8 = 0x80;
    const TRAIT_ATTR_OVERRIDE: u8 = 0x20;

    let abc = blocks.holding(class_local)?;
    let ci = abc.find_class_by_name(class_local).ok_or_else(|| anyhow::anyhow!("class {class_local} not found"))?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let at = abc.instances[ci].traits.iter().position(|t| matches!(t.data, TraitKindData::Method { .. })
        && abc.multiname_local(t.name).as_deref() == Some(method_name))
        .ok_or_else(|| anyhow::anyhow!("{class_local} has no method {method_name} of its own"))?;
    let shown = abc.instances[ci].traits[at].clone();
    let TraitKindData::Method { method: own_method, .. } = shown.data else { unreachable!() };
    let own_info = abc.methods[own_method as usize].clone();
    if own_info.flags & (METHOD_NEEDS_ARGUMENTS | METHOD_NEEDS_REST) != 0 {
        anyhow::bail!("{class_local}.{method_name} takes a list of arguments of any length: no hook at its end");
    }
    let params = own_info.param_types.len();
    let gives_nothing = abc.multiname_local(own_info.return_type).as_deref() == Some("void");
    let own_body = abc.bodies.iter().find(|b| b.method == own_method)
        .ok_or_else(|| anyhow::anyhow!("no body for {class_local}.{method_name}"))?;
    let scope_depth = own_body.init_scope_depth;

    // the kept method's own name: the old one, in the same namespace, with a mark
    let own_ns = match abc.multinames.get(shown.name as usize - 1) {
        Some(Multiname::QName { ns, .. }) => *ns,
        _ => anyhow::bail!("{class_local}.{method_name} is not named in a way it can be kept under"),
    };
    // (a method hooked twice is kept twice, each under a name nothing else in the class has)
    let taken: Vec<String> = abc.instances[ci].traits.iter().filter_map(|t| abc.multiname_local(t.name)).collect();
    let free = (1..).map(|n| format!("{method_name}$peptideOwn{n}")).find(|name| !taken.contains(name)).unwrap_or_default();
    let own_name = q(abc, own_ns, &free);
    let mn_interp = q(abc, pub_ns, "PeptideInterp");
    let mn_hook = q(abc, pub_ns, "hook");
    let s_name = abc.intern_string(hook);
    let kept = params as u32 + 1;   // the local that holds what the kept method gave

    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op(OP_GETLOCAL0);
    for i in 1..=params { c.op_u30(OP_GETLOCAL, i as u32); }
    if gives_nothing {
        c.op_u30_u30(OP_CALLPROPVOID, own_name, params as u32);
    } else {
        c.op_u30_u30(OP_CALLPROPERTY, own_name, params as u32);
        c.op_u30(OP_SETLOCAL, kept);
    }
    let told_from = c.len();
    c.op_u30(OP_GETLEX, mn_interp);
    c.op_u30(OP_PUSHSTRING, s_name);
    c.op(OP_GETLOCAL0);
    for i in 1..=2usize {
        if i <= nargs && i <= params { c.op_u30(OP_GETLOCAL, i as u32); } else { c.op(OP_PUSHNULL); }
    }
    c.op_u30_u30(OP_CALLPROPVOID, mn_hook, 4);
    // both ways out of the telling leave the scope stack empty: the player checks that they agree
    c.op(OP_POPSCOPE);
    let l_end = c.new_label();
    c.branch(OP_JUMP, l_end);
    let handler_at = c.len();
    c.op(OP_POP);
    c.place(l_end);
    if gives_nothing {
        c.op(OP_RETURNVOID);
    } else {
        c.op_u30(OP_GETLOCAL, kept);
        c.op(OP_RETURNVALUE);
    }
    let code = c.finish();

    // the new method is declared as the old one was, so every caller finds what it expects
    let shown_method = abc.add_method(MethodInfo {
        flags: own_info.flags & (METHOD_HAS_OPTIONAL | METHOD_HAS_PARAM_NAMES),
        ..own_info
    });
    abc.add_body(MethodBody {
        method: shown_method,
        max_stack: params as u32 + 6,
        local_count: params as u32 + 2,
        init_scope_depth: scope_depth,
        max_scope_depth: scope_depth + 1,
        code,
        exceptions: vec![Exception { from: told_from as u32, to: handler_at as u32, target: handler_at as u32, exc_type: 0, var_name: 0 }],
        traits: Vec::new(),
    });
    // the kept method: its own name, and no longer the one that overrides anything
    let kept_trait = &mut abc.instances[ci].traits[at];
    kept_trait.name = own_name;
    kept_trait.kind_byte &= !TRAIT_ATTR_OVERRIDE;
    if let TraitKindData::Method { disp_id, .. } = &mut kept_trait.data { *disp_id = 0; }
    abc.instances[ci].traits.push(Trait { data: TraitKindData::Method { disp_id: 0, method: shown_method }, ..shown });
    Ok(())
}

/// A developer's timer on one of the game's methods (`PEPTIDE_PROFILE`): the method keeps its code
/// under a name of its own, and a new method in its place notes the clock, runs the kept one,
/// and adds the time it took and one call to `PeptideInterp.prof(id, ms)`. The clock is whole
/// milliseconds, so one call reads 0 or 1, but summed over many calls the total comes out right.
/// A throw passes straight through (that call is not counted). Nothing here is for players.
pub fn inject_method_timer(blocks: &mut Blocks, class_local: &str, method_name: &str, is_static: bool) -> anyhow::Result<()> {
    inject_method_meter(blocks, class_local, method_name, is_static, false)
}

/// The same, measuring memory instead of time (`by_memory`): what `System.totalMemoryNumber` grew by
/// across each call, in bytes. A collection inside a call reads as a large drop.
pub fn inject_method_meter(blocks: &mut Blocks, class_local: &str, method_name: &str, is_static: bool, by_memory: bool) -> anyhow::Result<()> {
    const METHOD_NEEDS_ARGUMENTS: u8 = 0x01;
    const METHOD_NEEDS_REST: u8 = 0x04;
    const METHOD_HAS_OPTIONAL: u8 = 0x08;
    const METHOD_HAS_PARAM_NAMES: u8 = 0x80;
    const TRAIT_ATTR_OVERRIDE: u8 = 0x20;
    const OP_SUBTRACT: u8 = 0xA1;

    let abc = blocks.holding(class_local)?;
    let ci = abc.find_class_by_name(class_local).ok_or_else(|| anyhow::anyhow!("class {class_local} not found"))?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let utils_ns = { let s = abc.intern_string("flash.utils"); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let traits = if is_static { &abc.classes[ci].traits } else { &abc.instances[ci].traits };
    let at = traits.iter().position(|t| matches!(t.data, TraitKindData::Method { .. })
        && abc.multiname_local(t.name).as_deref() == Some(method_name))
        .ok_or_else(|| anyhow::anyhow!("{class_local} has no method {method_name} of its own"))?;
    let shown = traits[at].clone();
    let TraitKindData::Method { method: own_method, .. } = shown.data else { unreachable!() };
    let own_info = abc.methods[own_method as usize].clone();
    if own_info.flags & (METHOD_NEEDS_ARGUMENTS | METHOD_NEEDS_REST) != 0 {
        anyhow::bail!("{class_local}.{method_name} takes a list of arguments of any length");
    }
    let params = own_info.param_types.len();
    let gives_nothing = abc.multiname_local(own_info.return_type).as_deref() == Some("void");
    let scope_depth = abc.bodies.iter().find(|b| b.method == own_method)
        .ok_or_else(|| anyhow::anyhow!("no body for {class_local}.{method_name}"))?.init_scope_depth;
    let own_ns = match abc.multinames.get(shown.name as usize - 1) {
        Some(Multiname::QName { ns, .. }) => *ns,
        _ => anyhow::bail!("{class_local}.{method_name} is not named in a way it can be kept under"),
    };
    let taken: Vec<String> = abc.instances[ci].traits.iter().chain(&abc.classes[ci].traits).filter_map(|t| abc.multiname_local(t.name)).collect();
    // (the class's name in it too: a parent and a child timed on the same method must not keep
    // their code under one name, or the child's would read as an undeclared override)
    let free = (1..).map(|n| format!("{method_name}$peptideTimed{class_local}{n}")).find(|name| !taken.contains(name)).unwrap_or_default();
    let own_name = q(abc, own_ns, &free);
    let mn_interp = q(abc, pub_ns, "PeptideInterp");
    let mn_prof = q(abc, pub_ns, "prof");
    let mn_timer = q(abc, utils_ns, "getTimer");
    let system_ns = { let s = abc.intern_string("flash.system"); abc.intern_namespace(NS_PACKAGE, s) };
    let (mn_system, mn_mem) = (q(abc, system_ns, "System"), q(abc, pub_ns, "totalMemoryNumber"));
    // the reading taken before and after the call: the clock, or the memory in use
    let read = |c: &mut Code| if by_memory { c.op_u30(OP_GETLEX, mn_system); c.op_u30(OP_GETPROPERTY, mn_mem); }
        else { c.op_u30(OP_FINDPROPSTRICT, mn_timer); c.op_u30_u30(OP_CALLPROPERTY, mn_timer, 0); };
    let s_id = abc.intern_string(&format!("{class_local}{}{method_name}", if is_static { "::" } else { "." }));
    let (t0, kept) = (params as u32 + 1, params as u32 + 2);

    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    read(&mut c); c.op_u30(OP_SETLOCAL, t0);
    c.op(OP_GETLOCAL0);
    for i in 1..=params { c.op_u30(OP_GETLOCAL, i as u32); }
    if gives_nothing { c.op_u30_u30(OP_CALLPROPVOID, own_name, params as u32); }
    else { c.op_u30_u30(OP_CALLPROPERTY, own_name, params as u32); c.op_u30(OP_SETLOCAL, kept); }
    c.op_u30(OP_GETLEX, mn_interp);
    c.op_u30(OP_PUSHSTRING, s_id);
    read(&mut c);
    c.op_u30(OP_GETLOCAL, t0); c.op(OP_SUBTRACT);
    c.op_u30_u30(OP_CALLPROPVOID, mn_prof, 2);
    c.op(OP_POPSCOPE);
    if gives_nothing { c.op(OP_RETURNVOID); } else { c.op_u30(OP_GETLOCAL, kept); c.op(OP_RETURNVALUE); }
    let code = c.finish();
    let shown_method = abc.add_method(MethodInfo { flags: own_info.flags & (METHOD_HAS_OPTIONAL | METHOD_HAS_PARAM_NAMES), ..own_info });
    abc.add_body(MethodBody {
        method: shown_method, max_stack: params as u32 + 6, local_count: params as u32 + 3,
        init_scope_depth: scope_depth, max_scope_depth: scope_depth + 1, code, exceptions: Vec::new(), traits: Vec::new(),
    });
    let traits = if is_static { &mut abc.classes[ci].traits } else { &mut abc.instances[ci].traits };
    let kept_trait = &mut traits[at];
    kept_trait.name = own_name;
    kept_trait.kind_byte &= !TRAIT_ATTR_OVERRIDE;
    if let TraitKindData::Method { disp_id, .. } = &mut kept_trait.data { *disp_id = 0; }
    traits.push(Trait { data: TraitKindData::Method { disp_id: 0, method: shown_method }, ..shown });
    Ok(())
}

/// A developer's knockout (`PEPTIDE_PROFILE_SKIP`): a method that gives nothing back returns at once,
/// to measure what it costs by its absence. Never for players: whatever it did is not done.
pub fn inject_method_skip(blocks: &mut Blocks, class_local: &str, method_name: &str) -> anyhow::Result<()> {
    let abc = blocks.holding(class_local)?;
    let body = own_method_body(abc, class_local, method_name)?;
    let method = abc.bodies[body].method;
    if abc.multiname_local(abc.methods[method as usize].return_type).as_deref() != Some("void") {
        anyhow::bail!("{class_local}.{method_name} gives something back: it cannot just return");
    }
    prepend_to(abc, body, &[OP_RETURNVOID], 1);
    Ok(())
}

/// The plain methods a class declares, `(name, is_static)`: what `Class.*` times.
pub fn own_methods(blocks: &mut Blocks, class_local: &str) -> anyhow::Result<Vec<(String, bool)>> {
    let abc = blocks.holding(class_local)?;
    let ci = abc.find_class_by_name(class_local).ok_or_else(|| anyhow::anyhow!("class {class_local} not found"))?;
    let mut out = Vec::new();
    for (list, is_static) in [(&abc.instances[ci].traits, false), (&abc.classes[ci].traits, true)] {
        for t in list { if matches!(t.data, TraitKindData::Method { .. }) { if let Some(n) = abc.multiname_local(t.name) { out.push((n, is_static)); } } }
    }
    Ok(out)
}

/// one method a package's code was given an override point in: its class (qualified), its name,
/// how many arguments it takes, and the name a script keeps its version under.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Hooked { pub class: String, pub method: String, pub args: usize, pub key: String }

/// every class a game file defines, by the name `hook_every_method` and `add_member_access` know a
/// class by.
pub fn class_names(swf: &Path) -> anyhow::Result<std::collections::HashSet<String>> {
    let blocks = read_blocks(swf)?;
    Ok(blocks.abcs.iter().flat_map(|abc| abc.instances.iter().filter_map(|i| abc.multiname_qualified(i.name))).collect())
}

/// the name a script keeps its version of `class.method` under: one identifier the interpreter
/// can hold as a variable.
pub fn hook_key(class: &str, method: &str) -> String {
    let plain: String = format!("{class}_{method}").chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("__ov_{plain}")
}

/// an override point in every method of every class the code holds (`inject_script_override`):
/// each runs as it is until a script is kept under its key, and that script's version from then
/// on. a method that takes a list of any length, or more arguments than an override hands on,
/// is left as it is and not listed, and so is every class the game itself defines (`games`): the
/// game's copy of it is the one that runs.
pub fn hook_every_method(blocks: &mut Blocks, games: &std::collections::HashSet<String>) -> Vec<Hooked> {
    const METHOD_NEEDS_ARGUMENTS: u8 = 0x01;
    const METHOD_NEEDS_REST: u8 = 0x04;
    let mut todo = Vec::new();
    for abc in &blocks.abcs {
        for inst in &abc.instances {
            let Some(class) = abc.multiname_qualified(inst.name) else { continue };
            if games.contains(&class) { continue; }
            for t in &inst.traits {
                let TraitKindData::Method { method, .. } = t.data else { continue };
                let Some(name) = abc.multiname_local(t.name) else { continue };
                let info = &abc.methods[method as usize];
                if info.flags & (METHOD_NEEDS_ARGUMENTS | METHOD_NEEDS_REST) != 0 || info.param_types.len() > OVERRIDE_ARGS { continue; }
                todo.push((class.clone(), name.to_string(), info.param_types.len()));
            }
        }
    }
    let mut done = Vec::new();
    for (class, method, args) in todo {
        let key = hook_key(&class, &method);
        if inject_script_override(blocks, &class, &method, &key, args).is_ok() { done.push(Hooked { class, method, args, key }); }
    }
    done
}

/// every class the code declares gets two public methods, `__pg(name)` and `__ps(name, value)`,
/// that read and write a member by name from inside the class: through the namespaces its own code
/// names members in (its private and protected ones, and those of the classes above it here), so
/// a script, which names a member only by its plain name, reaches what the class's own code reaches.
/// a class the game itself defines (`games`) is left as it is: the game's own copy is the one that
/// runs, and one of the package's classes below it overriding what the game's lacks is refused.
/// gives back how many classes were given them.
pub fn add_member_access(blocks: &mut Blocks, games: &std::collections::HashSet<String>) -> usize {
    const INTERFACE: u8 = 0x04;
    const PROTECTED_NS: u8 = 0x08;
    let mut given = 0;
    for bi in 0..blocks.abcs.len() {
        let abc = &mut blocks.abcs[bi];
        let ns_of = |abc: &Abc, mn: u32| -> Option<u32> { match abc.multinames.get((mn as usize).checked_sub(1)?)? { Multiname::QName { ns, .. } | Multiname::QNameA { ns, .. } => Some(*ns), _ => None } };
        let by_name: std::collections::HashMap<String, usize> = abc.instances.iter().enumerate()
            .filter_map(|(i, inst)| abc.multiname_qualified(inst.name).map(|n| (n, i))).collect();
        let empty = abc.intern_string("");
        let public = abc.intern_namespace(NS_PACKAGE, empty);
        let pg_name = { let n = abc.intern_string("__pg"); abc.intern_qname(public, n) };
        let ps_name = { let n = abc.intern_string("__ps"); abc.intern_qname(public, n) };
        // a class above one here that gets them too has them already: the one below overrides them
        let gets = |abc: &Abc, ci: usize| abc.instances[ci].flags & INTERFACE == 0
            && abc.multiname_qualified(abc.instances[ci].name).is_some_and(|n| !games.contains(&n));
        for ci in 0..abc.instances.len() {
            if !gets(abc, ci) { continue; }
            if abc.instances[ci].traits.iter().any(|t| t.name == pg_name) { continue; }
            let overrides = abc.multiname_qualified(abc.instances[ci].super_name).and_then(|s| by_name.get(&s).copied()).is_some_and(|sup| gets(abc, sup));
            // the namespaces this class's code can name members through: its own and those of the classes above it here
            let mut nss = vec![public];
            let (mut cur, mut guard) = (Some(ci), 0);
            while let Some(c) = cur {
                guard += 1; if guard > 64 { break; }
                if abc.instances[c].flags & PROTECTED_NS != 0 && !nss.contains(&abc.instances[c].protected_ns) { nss.push(abc.instances[c].protected_ns); }
                for t in abc.instances[c].traits.iter().chain(abc.classes[c].traits.iter()) {
                    if let Some(ns) = ns_of(abc, t.name) { if !nss.contains(&ns) { nss.push(ns); } }
                }
                cur = abc.multiname_qualified(abc.instances[c].super_name).and_then(|s| by_name.get(&s).copied());
            }
            let set = abc.intern_ns_set(nss);
            let by_runtime_name = abc.intern_multinamel(set);
            let depth = abc.bodies.iter().find(|b| b.method == abc.instances[ci].iinit).map(|b| b.init_scope_depth).unwrap_or(0);
            // __pg(name): this[name], as the class's own code would read it
            let mut c = Code::default();
            c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
            c.op(OP_GETLOCAL0); c.op_u30(OP_GETLOCAL, 1);
            c.op_u30(OP_GETPROPERTY, by_runtime_name);
            c.op(OP_RETURNVALUE);
            let m = abc.add_method(MethodInfo { param_types: vec![0], return_type: 0, name: 0, flags: 0, options: Vec::new(), param_names: Vec::new() });
            abc.add_body(MethodBody { method: m, max_stack: 2, local_count: 2, init_scope_depth: depth, max_scope_depth: depth + 1, code: c.finish(), exceptions: Vec::new(), traits: Vec::new() });
            abc.add_instance_method_trait(ci, pg_name, m);
            if overrides { if let Some(t) = abc.instances[ci].traits.last_mut() { t.kind_byte |= 0x20; } }
            // __ps(name, value): this[name] = value
            let mut c = Code::default();
            c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
            c.op(OP_GETLOCAL0); c.op_u30(OP_GETLOCAL, 1); c.op_u30(OP_GETLOCAL, 2);
            c.op_u30(OP_SETPROPERTY, by_runtime_name);
            c.op(OP_RETURNVOID);
            let m = abc.add_method(MethodInfo { param_types: vec![0, 0], return_type: 0, name: 0, flags: 0, options: Vec::new(), param_names: Vec::new() });
            abc.add_body(MethodBody { method: m, max_stack: 3, local_count: 3, init_scope_depth: depth, max_scope_depth: depth + 1, code: c.finish(), exceptions: Vec::new(), traits: Vec::new() });
            abc.add_instance_method_trait(ci, ps_name, m);
            if overrides { if let Some(t) = abc.instances[ci].traits.last_mut() { t.kind_byte |= 0x20; } }
            given += 1;
        }
        blocks.touched[bi] = true;
    }
    given
}

/// the most arguments an overridden method hands the script (the interpreter's `run` takes this many)
pub const OVERRIDE_ARGS: usize = 6;

/// An override point: as the named method starts, the script interpreter is asked whether a
/// script takes this call (`PeptideInterp.wants`). If one does, the script's body runs in the
/// method's place (`PeptideInterp.run`) and what it gives back is what the method gives back.
/// The body is handed the method itself, bound to its object, so it can run the game's own code.
pub fn inject_script_override(blocks: &mut Blocks, class_local: &str, method_name: &str, key: &str, named_args: usize) -> anyhow::Result<()> {
    let abc = blocks.holding(class_local)?;
    let ci = abc.find_class_by_name(class_local).ok_or_else(|| anyhow::anyhow!("class {class_local} not found"))?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let (method, own_name) = abc.instances[ci].traits.iter().find_map(|t| match t.data {
        TraitKindData::Method { method, .. } if abc.multiname_local(t.name).as_deref() == Some(method_name) => Some((method, t.name)),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("{class_local} has no method {method_name} of its own"))?;
    let params = abc.methods[method as usize].param_types.len();
    if params > OVERRIDE_ARGS {
        anyhow::bail!("{class_local}.{method_name} takes {params} arguments: an override can take {OVERRIDE_ARGS}");
    }
    // `super` hands the game's method what the script names, so the counts have to agree
    if named_args != params {
        anyhow::bail!("{class_local}.{method_name} takes {params} argument(s), the override names {named_args}");
    }
    let gives_nothing = abc.multiname_local(abc.methods[method as usize].return_type).as_deref() == Some("void");
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("no body for {class_local}.{method_name}"))?;
    let mn_interp = q(abc, pub_ns, "PeptideInterp");
    let mn_wants = q(abc, pub_ns, "wants");
    let mn_run = q(abc, pub_ns, "run");
    let s_key = abc.intern_string(key);

    let mut c = Code::default();
    let l_own = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    // does a script take this call?
    c.op_u30(OP_GETLEX, mn_interp);
    c.op_u30(OP_PUSHSTRING, s_key);
    c.op_u30_u30(OP_CALLPROPERTY, mn_wants, 1);
    c.branch(OP_IFFALSE, l_own);
    // run(key, this, this.<the method>, the arguments...)
    c.op_u30(OP_GETLEX, mn_interp);
    c.op_u30(OP_PUSHSTRING, s_key);
    c.op(OP_GETLOCAL0);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, own_name);
    for i in 1..=OVERRIDE_ARGS {
        if i <= params { c.op_u30(OP_GETLOCAL, i as u32); } else { c.op(OP_PUSHNULL); }
    }
    c.op_u30_u30(OP_CALLPROPERTY, mn_run, (3 + OVERRIDE_ARGS) as u32);
    c.op(OP_POPSCOPE);
    if gives_nothing {
        c.op(OP_POP);
        c.op(OP_RETURNVOID);
    } else {
        c.op(OP_RETURNVALUE);
    }
    c.place(l_own);
    c.op(OP_POPSCOPE);
    let payload = c.finish();
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max((4 + OVERRIDE_ARGS) as u32);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1);
    Ok(())
}

/// The body of a method a class declares, on the class itself or on its instances.
fn own_method_body(abc: &Abc, class: &str, name: &str) -> anyhow::Result<usize> {
    let ci = abc.find_class_by_name(class).ok_or_else(|| anyhow::anyhow!("class {class} not found"))?;
    let method = abc.instances[ci].traits.iter().chain(&abc.classes[ci].traits).find_map(|t| match t.data {
        TraitKindData::Method { method, .. } if abc.multiname_local(t.name).as_deref() == Some(name) => Some(method),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("{class} has no method {name} of its own"))?;
    abc.bodies.iter().position(|b| b.method == method).ok_or_else(|| anyhow::anyhow!("no body for {class}.{name}"))
}

/// Put `payload` at the start of a method, with room for what it pushes.
fn prepend_to(abc: &mut Abc, body_idx: usize, payload: &[u8], stack: u32) {
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, payload);
    body.max_stack = body.max_stack.max(stack);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1);
}

/// A fighter's pictures are recoloured for its costume once, not again on every frame they
/// stay on screen. The recolouring asks first whether this picture already carries this palette
/// (`PeptideInterp.recolourDone`) and leaves when it does; putting pictures back to their first
/// colours forgets what is known (`PeptideInterp.recolourReset`). Nothing a match computes reads
/// these pictures.
pub fn inject_recolour_once(blocks: &mut Blocks) -> anyhow::Result<()> {
    let abc = blocks.holding("Utils")?;
    let one_picture = own_method_body(abc, "Utils", "replacePaletteHelper")?;
    let every_picture = own_method_body(abc, "Utils", "replacePalette")?;
    let method = abc.bodies[every_picture].method;
    let params = abc.methods[method as usize].param_types.len();
    if params < 4 {
        anyhow::bail!("Utils.replacePalette takes {params} arguments: the one that puts pictures back is the fourth");
    }
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(pub_ns, s) };
    let (mn_interp, mn_done, mn_reset) = (q(abc, "PeptideInterp"), q(abc, "recolourDone"), q(abc, "recolourReset"));

    // if (PeptideInterp.recolourDone(picture, palette)) return;
    let mut c = Code::default();
    let l_run = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op_u30(OP_GETLEX, mn_interp);
    c.op_u30(OP_GETLOCAL, 1); c.op_u30(OP_GETLOCAL, 2);
    c.op_u30_u30(OP_CALLPROPERTY, mn_done, 2);
    c.branch(OP_IFFALSE, l_run);
    c.op(OP_POPSCOPE);
    c.op(OP_RETURNVOID);
    c.place(l_run);
    c.op(OP_POPSCOPE);
    prepend_to(abc, one_picture, &c.finish(), 3);

    // if (putBack) PeptideInterp.recolourReset();
    let mut c = Code::default();
    let l_kept = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op_u30(OP_GETLOCAL, 4);
    c.branch(OP_IFFALSE, l_kept);
    c.op_u30(OP_GETLEX, mn_interp);
    c.op_u30_u30(OP_CALLPROPVOID, mn_reset, 0);
    c.place(l_kept);
    c.op(OP_POPSCOPE);
    prepend_to(abc, every_picture, &c.finish(), 1);
    Ok(())
}

/// A ground query asked with no options of its own reads one shared set
/// (`PeptideInterp.groundOptions`) where it made a new set, and a new empty list, on every
/// call. The query fills the set with the same values each time and only reads it, so what it
/// answers is the same.
pub fn inject_shared_ground_options(blocks: &mut Blocks) -> anyhow::Result<()> {
    let abc = blocks.holding("StageData")?;
    let query = own_method_body(abc, "StageData", "testGroundWithCoord")?;
    let method = abc.bodies[query].method;
    let params = abc.methods[method as usize].param_types.len();
    if params != 3 {
        anyhow::bail!("StageData.testGroundWithCoord takes {params} arguments: its options were the third of three");
    }
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(pub_ns, s) };
    let (mn_interp, mn_options) = (q(abc, "PeptideInterp"), q(abc, "groundOptions"));

    // if (!options) options = PeptideInterp.groundOptions();
    let mut c = Code::default();
    let l_given = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op_u30(OP_GETLOCAL, 3);
    c.branch(OP_IFTRUE, l_given);
    c.op_u30(OP_GETLEX, mn_interp);
    c.op_u30_u30(OP_CALLPROPERTY, mn_options, 0);
    c.op_u30(OP_SETLOCAL, 3);
    c.place(l_given);
    c.op(OP_POPSCOPE);
    prepend_to(abc, query, &c.finish(), 1);
    Ok(())
}

/// The name of the box that landed each hit, kept on the fighter that landed it: the content's
/// own named value `__peptideHits` gains `<box>,` per hit, read back with `gvar pN __peptideHits`
/// (cleared by setting it). Two boxes of one move that state the same numbers can only be told
/// apart by name, and nothing a hit reports afterwards carries it.
pub const HIT_LOG_VAR: &str = "__peptideHits";

pub fn inject_hit_recorder(blocks: &mut Blocks) -> anyhow::Result<()> {
    let abc = blocks.holding("Character")?;
    let ci = abc.find_class_by_name("Character")
        .ok_or_else(|| anyhow::anyhow!("hit recorder: the fighter class was not found"))?;
    let method = abc.instances[ci].traits.iter().find_map(|t| match t.data {
        TraitKindData::Method { method, .. } if abc.multiname_local(t.name).as_deref() == Some("handleHit") => Some(method),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("hit recorder: the hit handler was not found"))?;
    let body_idx = abc.bodies.iter().position(|b| b.method == method)
        .ok_or_else(|| anyhow::anyhow!("hit recorder: the hit handler has no body"))?;
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_get = q(abc, pub_ns, "getGlobalVariable");
    let mn_set = q(abc, pub_ns, "setGlobalVariable");
    let mn_first = q(abc, pub_ns, "FirstHitBox");
    let mn_name = q(abc, pub_ns, "Name");
    let s_key = abc.intern_string(HIT_LOG_VAR);
    let s_comma = abc.intern_string(",");
    let s_blank = abc.intern_string("");

    let mut c = Code::default();
    let l_have = c.new_label();
    let l_joined = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    c.op(OP_GETLOCAL0); c.op_u30(OP_PUSHSTRING, s_key);                       // this, key
    c.op(OP_GETLOCAL0); c.op_u30(OP_PUSHSTRING, s_key); c.op_u30_u30(OP_CALLPROPERTY, mn_get, 1); // ..., log
    c.op(OP_DUP); c.branch(OP_IFTRUE, l_have);
    c.op(OP_POP); c.op_u30(OP_PUSHSTRING, s_blank); c.branch(OP_JUMP, l_joined);
    c.place(l_have); c.op(OP_CONVERT_S);
    c.place(l_joined);
    c.op_u30(OP_GETLOCAL, 3); c.op_u30(OP_GETPROPERTY, mn_first); c.op_u30(OP_GETPROPERTY, mn_name); c.op(OP_CONVERT_S);
    c.op(OP_ADD); c.op_u30(OP_PUSHSTRING, s_comma); c.op(OP_ADD);
    c.op_u30_u30(OP_CALLPROPVOID, mn_set, 2);
    c.op(OP_POPSCOPE);
    // never the reason a hit fails: anything thrown here is dropped
    let l_end = c.new_label();
    c.branch(OP_JUMP, l_end);
    let handler_at = c.len();
    c.op(OP_POP);
    c.place(l_end);

    let payload = c.finish();
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.exceptions.push(Exception { from: 0, to: handler_at as u32, target: handler_at as u32, exc_type: 0, var_name: 0 });
    body.max_stack = body.max_stack.max(6);
    body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// Timer-driven load TEST (no per-frame handler): the constructor schedules
/// `peptideLoadKick` (build Game + queue sandbag+stage + multimode load) once via
/// setTimeout, and `peptideLoadCheck` every 1.5s via setInterval, which writes
/// "LIB:<getLibraryMC> STATS:<m_statObjects[char]>" to `marker`. Isolates whether
/// the resource parse completes WITHOUT a per-frame FileStream-IO command loop
/// competing for the event loop (the game itself loads via timers, not per-frame).
pub fn inject_load_test(blocks: &mut Blocks, doc_class_local: &str, marker: &str, char_id: &str, stage_id: &str) -> anyhow::Result<()> {
    let abc = blocks.holding(doc_class_local)?;
    let ci = abc.find_class_by_name(doc_class_local).ok_or_else(|| anyhow::anyhow!("class not found"))?;
    let fs_ns = { let s = abc.intern_string("flash.filesystem"); abc.intern_namespace(NS_PACKAGE, s) };
    let utils_ns = { let s = abc.intern_string("flash.utils"); abc.intern_namespace(NS_PACKAGE, s) };
    let ctrl_ns = { let s = abc.intern_string(SSF2_NS_CONTROLLERS); abc.intern_namespace(NS_PACKAGE, s) };
    let enums_ns = { let s = abc.intern_string(SSF2_NS_ENUMS); abc.intern_namespace(NS_PACKAGE, s) };
    let engine_ns = { let s = abc.intern_string(SSF2_NS_ENGINE); abc.intern_namespace(NS_PACKAGE, s) };
    let util_ns = { let s = abc.intern_string(SSF2_NS_UTIL); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_file = q(abc, fs_ns, "File"); let mn_fstream = q(abc, fs_ns, "FileStream"); let mn_fmode = q(abc, fs_ns, "FileMode");
    let mn_write = q(abc, pub_ns, "WRITE"); let mn_open = q(abc, pub_ns, "open"); let mn_close = q(abc, pub_ns, "close"); let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let mn_game = q(abc, ctrl_ns, "Game"); let mn_mode = q(abc, enums_ns, "Mode"); let mn_training = q(abc, pub_ns, "TRAINING");
    let mn_gc = q(abc, ctrl_ns, "GameController"); let mn_rm = q(abc, util_ns, "ResourceManager"); let mn_stats = q(abc, engine_ns, "Stats");
    let mn_currentgame = q(abc, pub_ns, "currentGame"); let mn_leveldata = q(abc, pub_ns, "LevelData"); let mn_stage = q(abc, pub_ns, "stage");
    let mn_playersettings = q(abc, pub_ns, "PlayerSettings"); let mn_character = q(abc, pub_ns, "character"); let mn_human = q(abc, pub_ns, "human"); let mn_costume = q(abc, pub_ns, "costume");
    let mn_flushqueue = q(abc, pub_ns, "flushLoadQueue"); let mn_queueres = q(abc, pub_ns, "queueResources"); let mn_load = q(abc, pub_ns, "load");
    let mn_getlibmc = q(abc, pub_ns, "getLibraryMC"); let mn_statobjs = q(abc, pub_ns, "m_statObjects");
    let mn_settimeout = q(abc, utils_ns, "setTimeout"); let mn_setinterval = q(abc, utils_ns, "setInterval");
    let mn_kick = q(abc, pub_ns, "peptideLoadKick"); let n_kick = abc.intern_string("peptideLoadKick");
    let mn_check = q(abc, pub_ns, "peptideLoadCheck"); let n_check = abc.intern_string("peptideLoadCheck");
    let pub_nsset = abc.intern_ns_set(vec![pub_ns]); let mnl = abc.intern_multinamel(pub_nsset);
    let s_char = abc.intern_string(char_id); let s_stage = abc.intern_string(stage_id);
    let s_multimode = abc.intern_string("multimode"); let s_marker = abc.intern_string(marker);
    let s_libpfx = abc.intern_string("LIB:"); let s_statpfx = abc.intern_string(" STATS:"); let s_stagelib = abc.intern_string(&format!("stage_{stage_id}"));

    // ── peptideLoadKick(): build Game(1,TRAINING) + set stage/char + flush + queue + multimode load ──
    let (l_g, l_ps) = (1u32, 2u32);
    let mut k = Code::default();
    k.op(OP_GETLOCAL0); k.op(OP_PUSHSCOPE);
    k.op_u30(OP_FINDPROPSTRICT, mn_game); k.op(OP_PUSHBYTE); k.op(1); k.op_u30(OP_GETLEX, mn_mode); k.op_u30(OP_GETPROPERTY, mn_training); k.op_u30_u30(OP_CONSTRUCTPROP, mn_game, 2); k.op_u30(OP_SETLOCAL, l_g);
    k.op_u30(OP_GETLOCAL, l_g); k.op_u30(OP_GETPROPERTY, mn_leveldata); k.op_u30(OP_PUSHSTRING, s_stage); k.op_u30(OP_SETPROPERTY, mn_stage);
    k.op_u30(OP_GETLOCAL, l_g); k.op_u30(OP_GETPROPERTY, mn_playersettings); k.op(OP_PUSHBYTE); k.op(0); k.op_u30(OP_GETPROPERTY, mnl); k.op_u30(OP_SETLOCAL, l_ps);
    k.op_u30(OP_GETLOCAL, l_ps); k.op_u30(OP_PUSHSTRING, s_char); k.op_u30(OP_SETPROPERTY, mn_character);
    k.op_u30(OP_GETLOCAL, l_ps); k.op(OP_PUSHTRUE); k.op_u30(OP_SETPROPERTY, mn_human);
    k.op_u30(OP_GETLOCAL, l_ps); k.op(OP_PUSHBYTE); k.op(0xFF); k.op_u30(OP_SETPROPERTY, mn_costume);
    k.op_u30(OP_GETLEX, mn_gc); k.op_u30(OP_GETLOCAL, l_g); k.op_u30(OP_SETPROPERTY, mn_currentgame);
    k.op_u30(OP_GETLEX, mn_rm); k.op_u30_u30(OP_CALLPROPVOID, mn_flushqueue, 0);
    k.op_u30(OP_GETLEX, mn_rm); k.op_u30(OP_PUSHSTRING, s_stage); k.op_u30(OP_NEWARRAY, 1); k.op_u30_u30(OP_CALLPROPVOID, mn_queueres, 1);
    k.op_u30(OP_GETLEX, mn_rm); k.op_u30(OP_PUSHSTRING, s_char); k.op_u30(OP_NEWARRAY, 1); k.op_u30_u30(OP_CALLPROPVOID, mn_queueres, 1);
    k.op_u30(OP_GETLEX, mn_rm); k.op_u30(OP_PUSHSTRING, s_multimode); k.op(OP_PUSHTRUE); k.op_u30(OP_NEWOBJECT, 1); k.op_u30_u30(OP_CALLPROPVOID, mn_load, 1);
    k.op(OP_RETURNVOID);
    let m_kick = abc.add_method(MethodInfo { param_types: vec![], return_type: 0, name: n_kick, flags: 0, options: vec![], param_names: vec![] });
    abc.add_body(MethodBody { method: m_kick, max_stack: 5, local_count: 3, init_scope_depth: 0, max_scope_depth: 2, code: k.finish(), exceptions: vec![], traits: vec![] });
    abc.add_instance_method_trait(ci, mn_kick, m_kick);

    // ── peptideLoadCheck(): write "LIB:<getLibraryMC> STATS:<m_statObjects[char]>" ──
    let (l_fo, l_fs, l_lib) = (1u32, 2u32, 3u32);
    let mut c = Code::default();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    // lib = String(ResourceManager.getLibraryMC("stage_<id>"))
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_PUSHSTRING, s_stagelib); c.op_u30_u30(OP_CALLPROPERTY, mn_getlibmc, 1); c.op(OP_CONVERT_S); c.op_u30(OP_SETLOCAL, l_lib);
    // open marker (WRITE)
    c.op_u30(OP_FINDPROPSTRICT, mn_file); c.op_u30(OP_PUSHSTRING, s_marker); c.op_u30_u30(OP_CONSTRUCTPROP, mn_file, 1); c.op_u30(OP_SETLOCAL, l_fo);
    c.op_u30(OP_FINDPROPSTRICT, mn_fstream); c.op_u30_u30(OP_CONSTRUCTPROP, mn_fstream, 0); c.op_u30(OP_SETLOCAL, l_fs);
    c.op_u30(OP_GETLOCAL, l_fs); c.op_u30(OP_GETLOCAL, l_fo); c.op_u30(OP_GETLEX, mn_fmode); c.op_u30(OP_GETPROPERTY, mn_write); c.op_u30_u30(OP_CALLPROPVOID, mn_open, 2);
    // writeUTFBytes("LIB:" + lib)  — stats omitted (m_statObjects may be null → throw)
    let _ = (mn_stats, mn_statobjs, s_statpfx);
    c.op_u30(OP_GETLOCAL, l_fs);
    c.op_u30(OP_PUSHSTRING, s_libpfx); c.op_u30(OP_GETLOCAL, l_lib); c.op(OP_ADD);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    c.op_u30(OP_GETLOCAL, l_fs); c.op_u30_u30(OP_CALLPROPVOID, mn_close, 0);
    c.op(OP_RETURNVOID);
    let m_check = abc.add_method(MethodInfo { param_types: vec![], return_type: 0, name: n_check, flags: 0, options: vec![], param_names: vec![] });
    abc.add_body(MethodBody { method: m_check, max_stack: 6, local_count: 4, init_scope_depth: 0, max_scope_depth: 2, code: c.finish(), exceptions: vec![], traits: vec![] });
    abc.add_instance_method_trait(ci, mn_check, m_check);

    // ── constructor: setTimeout(this.peptideLoadKick, 3000); setInterval(this.peptideLoadCheck, 1500) ──
    let mut ic = Code::default();
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHSCOPE);
    ic.op_u30(OP_FINDPROPSTRICT, mn_settimeout); ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_kick); ic.op_u30(OP_PUSHSHORT, 3000); ic.op_u30_u30(OP_CALLPROPVOID, mn_settimeout, 2);
    ic.op_u30(OP_FINDPROPSTRICT, mn_setinterval); ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_check); ic.op_u30(OP_PUSHSHORT, 1500); ic.op_u30_u30(OP_CALLPROPVOID, mn_setinterval, 2);
    ic.op(OP_POPSCOPE);
    let payload = ic.finish();
    let iinit = abc.instances[ci].iinit;
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit).ok_or_else(|| anyhow::anyhow!("no ctor body"))?;
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(4); body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

const OP_NEGATE: u8 = 0x90;
const OP_CONVERT_B: u8 = 0x76;
const OP_IFLT: u8 = 0x15;

/// Full TIMER-DRIVEN autospawn (no per-frame command handler — that starves the
/// async resource Loader). Constructor schedules:
///   setTimeout(peptideKick, delay): build Game(1,TRAINING)+sandbag/stage, flush,
///     queue stage+char, ResourceManager.load({multimode:true}).
///   setInterval(peptideTick, 250ms): a state machine —
///     state 0: wait until getLibraryMC(stage) && Stats.m_statObjects[char] ready,
///              then GameController.startMatch(currentGame); state=1.
///     state 1: wait until GameController.stageData != null, then jump the
///              character: Characters[0].YSpeed = -CharacterStats.JumpSpeed; state=2.
///     state 2: done. (Pair with inject_jump_probe to log the trajectory.)
pub fn inject_autospawn(blocks: &mut Blocks, doc_class_local: &str, char_id: &str, stage_id: &str, delay_ms: u32) -> anyhow::Result<()> {
    let abc = blocks.holding(doc_class_local)?;
    let ci = abc.find_class_by_name(doc_class_local).ok_or_else(|| anyhow::anyhow!("class not found"))?;
    let utils_ns = { let s = abc.intern_string("flash.utils"); abc.intern_namespace(NS_PACKAGE, s) };
    let ctrl_ns = { let s = abc.intern_string(SSF2_NS_CONTROLLERS); abc.intern_namespace(NS_PACKAGE, s) };
    let enums_ns = { let s = abc.intern_string(SSF2_NS_ENUMS); abc.intern_namespace(NS_PACKAGE, s) };
    let engine_ns = { let s = abc.intern_string(SSF2_NS_ENGINE); abc.intern_namespace(NS_PACKAGE, s) };
    let util_ns = { let s = abc.intern_string(SSF2_NS_UTIL); abc.intern_namespace(NS_PACKAGE, s) };
    let pub_ns = { let s = abc.intern_string(""); abc.intern_namespace(NS_PACKAGE, s) };
    let q = |abc: &mut Abc, ns: u32, nm: &str| { let s = abc.intern_string(nm); abc.intern_qname(ns, s) };
    let mn_game = q(abc, ctrl_ns, "Game"); let mn_mode = q(abc, enums_ns, "Mode"); let mn_training = q(abc, pub_ns, "TRAINING");
    let mn_gc = q(abc, ctrl_ns, "GameController"); let mn_rm = q(abc, util_ns, "ResourceManager"); let mn_stats = q(abc, engine_ns, "Stats");
    let mn_currentgame = q(abc, pub_ns, "currentGame"); let mn_leveldata = q(abc, pub_ns, "LevelData"); let mn_stage = q(abc, pub_ns, "stage");
    let mn_playersettings = q(abc, pub_ns, "PlayerSettings"); let mn_character = q(abc, pub_ns, "character"); let mn_human = q(abc, pub_ns, "human"); let mn_costume = q(abc, pub_ns, "costume");
    let mn_flushqueue = q(abc, pub_ns, "flushLoadQueue"); let mn_queueres = q(abc, pub_ns, "queueResources"); let mn_load = q(abc, pub_ns, "load");
    let mn_getlibmc = q(abc, pub_ns, "getLibraryMC"); let mn_statobjs = q(abc, pub_ns, "m_statObjects");
    let mn_startmatch = q(abc, pub_ns, "startMatch"); let mn_stagedata = q(abc, pub_ns, "stageData"); let mn_characters = q(abc, pub_ns, "Characters");
    let mn_charstats = q(abc, pub_ns, "CharacterStats"); let mn_jumpspeed = q(abc, pub_ns, "JumpSpeed"); let mn_yspeed = q(abc, pub_ns, "YSpeed");
    let mn_settimeout = q(abc, utils_ns, "setTimeout"); let mn_setinterval = q(abc, utils_ns, "setInterval");
    let mn_state = q(abc, pub_ns, "peptideState");
    let mn_wait = q(abc, pub_ns, "peptideWait");
    let mn_kick = q(abc, pub_ns, "peptideKick"); let n_kick = abc.intern_string("peptideKick");
    let mn_tick = q(abc, pub_ns, "peptideTick"); let n_tick = abc.intern_string("peptideTick");
    let pub_nsset = abc.intern_ns_set(vec![pub_ns]); let mnl = abc.intern_multinamel(pub_nsset);
    let s_char = abc.intern_string(char_id); let s_stage = abc.intern_string(stage_id);
    let s_multimode = abc.intern_string("multimode"); let s_stagelib = abc.intern_string(&format!("stage_{stage_id}"));
    // debug marker
    let fs_ns = { let s = abc.intern_string("flash.filesystem"); abc.intern_namespace(NS_PACKAGE, s) };
    let mn_file = q(abc, fs_ns, "File"); let mn_fstream = q(abc, fs_ns, "FileStream"); let mn_fmode = q(abc, fs_ns, "FileMode");
    let mn_write = q(abc, pub_ns, "WRITE"); let mn_open = q(abc, pub_ns, "open"); let mn_close = q(abc, pub_ns, "close"); let mn_writeutf = q(abc, pub_ns, "writeUTFBytes");
    let s_dbg = abc.intern_string("/tmp/peptide_ssf2_autodbg.txt");
    let s_sp = abc.intern_string(" lib=");
    let s_mpfx = abc.intern_string(" m=");

    abc.add_instance_slot(ci, mn_state);
    abc.add_instance_slot(ci, mn_wait);

    // peptideKick(): build + queue + load
    let (l_g, l_ps) = (1u32, 2u32);
    let mut k = Code::default();
    k.op(OP_GETLOCAL0); k.op(OP_PUSHSCOPE);
    k.op_u30(OP_FINDPROPSTRICT, mn_game); k.op(OP_PUSHBYTE); k.op(1); k.op_u30(OP_GETLEX, mn_mode); k.op_u30(OP_GETPROPERTY, mn_training); k.op_u30_u30(OP_CONSTRUCTPROP, mn_game, 2); k.op_u30(OP_SETLOCAL, l_g);
    k.op_u30(OP_GETLOCAL, l_g); k.op_u30(OP_GETPROPERTY, mn_leveldata); k.op_u30(OP_PUSHSTRING, s_stage); k.op_u30(OP_SETPROPERTY, mn_stage);
    k.op_u30(OP_GETLOCAL, l_g); k.op_u30(OP_GETPROPERTY, mn_playersettings); k.op(OP_PUSHBYTE); k.op(0); k.op_u30(OP_GETPROPERTY, mnl); k.op_u30(OP_SETLOCAL, l_ps);
    k.op_u30(OP_GETLOCAL, l_ps); k.op_u30(OP_PUSHSTRING, s_char); k.op_u30(OP_SETPROPERTY, mn_character);
    k.op_u30(OP_GETLOCAL, l_ps); k.op(OP_PUSHTRUE); k.op_u30(OP_SETPROPERTY, mn_human);
    k.op_u30(OP_GETLOCAL, l_ps); k.op(OP_PUSHBYTE); k.op(0xFF); k.op_u30(OP_SETPROPERTY, mn_costume);
    k.op_u30(OP_GETLEX, mn_gc); k.op_u30(OP_GETLOCAL, l_g); k.op_u30(OP_SETPROPERTY, mn_currentgame);
    k.op_u30(OP_GETLEX, mn_rm); k.op_u30_u30(OP_CALLPROPVOID, mn_flushqueue, 0);
    k.op_u30(OP_GETLEX, mn_rm); k.op_u30(OP_PUSHSTRING, s_stage); k.op_u30(OP_NEWARRAY, 1); k.op_u30_u30(OP_CALLPROPVOID, mn_queueres, 1);
    k.op_u30(OP_GETLEX, mn_rm); k.op_u30(OP_PUSHSTRING, s_char); k.op_u30(OP_NEWARRAY, 1); k.op_u30_u30(OP_CALLPROPVOID, mn_queueres, 1);
    k.op_u30(OP_GETLEX, mn_rm); k.op_u30(OP_PUSHSTRING, s_multimode); k.op(OP_PUSHTRUE); k.op_u30(OP_NEWOBJECT, 1); k.op_u30_u30(OP_CALLPROPVOID, mn_load, 1);
    k.op(OP_RETURNVOID);
    let m_kick = abc.add_method(MethodInfo { param_types: vec![], return_type: 0, name: n_kick, flags: 0, options: vec![], param_names: vec![] });
    abc.add_body(MethodBody { method: m_kick, max_stack: 5, local_count: 3, init_scope_depth: 0, max_scope_depth: 2, code: k.finish(), exceptions: vec![], traits: vec![] });
    abc.add_instance_method_trait(ci, mn_kick, m_kick);

    // peptideTick(): state machine. locals: this=0, tmp=1, c0=2
    let (l_tmp, l_c0) = (1u32, 2u32);
    let mut c = Code::default();
    let l_ret = c.new_label();
    let l_pop_ret = c.new_label();
    c.op(OP_GETLOCAL0); c.op(OP_PUSHSCOPE);
    // ---- DEBUG: write "S<state> lib=<getLibraryMC>" to autodbg each tick ----
    c.op_u30(OP_FINDPROPSTRICT, mn_file); c.op_u30(OP_PUSHSTRING, s_dbg); c.op_u30_u30(OP_CONSTRUCTPROP, mn_file, 1); c.op_u30(OP_SETLOCAL, l_c0);
    c.op_u30(OP_FINDPROPSTRICT, mn_fstream); c.op_u30_u30(OP_CONSTRUCTPROP, mn_fstream, 0); c.op_u30(OP_SETLOCAL, l_tmp);
    c.op_u30(OP_GETLOCAL, l_tmp); c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETLEX, mn_fmode); c.op_u30(OP_GETPROPERTY, mn_write); c.op_u30_u30(OP_CALLPROPVOID, mn_open, 2);
    c.op_u30(OP_GETLOCAL, l_tmp);
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_state); c.op(OP_CONVERT_S);
    c.op_u30(OP_PUSHSTRING, s_sp); c.op(OP_ADD);
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_PUSHSTRING, s_stagelib); c.op_u30_u30(OP_CALLPROPERTY, mn_getlibmc, 1); c.op(OP_CONVERT_S); c.op(OP_ADD);
    // + " m=" + String(Stats.m_statObjects)
    c.op_u30(OP_PUSHSTRING, s_mpfx); c.op(OP_ADD);
    c.op_u30(OP_GETLEX, mn_stats); c.op_u30(OP_GETPROPERTY, mn_statobjs); c.op(OP_CONVERT_S); c.op(OP_ADD);
    c.op_u30_u30(OP_CALLPROPVOID, mn_writeutf, 1);
    c.op_u30(OP_GETLOCAL, l_tmp); c.op_u30_u30(OP_CALLPROPVOID, mn_close, 0);
    // ---- state 1 check first (so a freshly-set state 1 also runs jump path) ----
    let l_s1 = c.new_label(); let l_after0 = c.new_label();
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_state); c.op(OP_PUSHBYTE); c.op(1); c.branch(OP_IFSTRICTEQ, l_s1);
    // ---- state 0: wait for load, then startMatch ----
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_state); c.op(OP_PUSHBYTE); c.op(0); c.branch(OP_IFSTRICTNE, l_after0);
    // if !getLibraryMC(stage) → ret  (stage library is the load-ready signal; the
    // char loads in the same queue. m_statObjects is private-ns, can't gate on it.)
    c.op_u30(OP_GETLEX, mn_rm); c.op_u30(OP_PUSHSTRING, s_stagelib); c.op_u30_u30(OP_CALLPROPERTY, mn_getlibmc, 1); c.op(OP_CONVERT_B); c.branch(OP_IFFALSE, l_ret);
    // stage is ready; the char loads after it in the queue. Wait ~20 ticks (5s)
    // so the char finishes before startMatch→makePlayer→getStats(char).
    let _ = (mn_statobjs, mnl);
    c.op(OP_GETLOCAL0); c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_wait); c.op(OP_PUSHBYTE); c.op(1); c.op(OP_ADD); c.op_u30(OP_SETPROPERTY, mn_wait); // wait++
    c.op(OP_GETLOCAL0); c.op_u30(OP_GETPROPERTY, mn_wait); c.op(OP_PUSHBYTE); c.op(20); c.branch(OP_IFLT, l_ret); // if wait < 20 → ret
    // stage+char ready → startMatch(currentGame); state=1
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_currentgame); c.op_u30_u30(OP_CALLPROPVOID, mn_startmatch, 1);
    c.op(OP_GETLOCAL0); c.op(OP_PUSHBYTE); c.op(1); c.op_u30(OP_SETPROPERTY, mn_state);
    c.branch(OP_JUMP, l_ret);
    c.place(l_after0); c.branch(OP_JUMP, l_ret); // states >=2: nothing
    // ---- state 1: wait for stageData, then jump ----
    c.place(l_s1);
    c.op_u30(OP_GETLEX, mn_gc); c.op_u30(OP_GETPROPERTY, mn_stagedata); c.op(OP_DUP); c.op(OP_PUSHNULL); c.branch(OP_IFSTRICTEQ, l_pop_ret);
    // c0 = stageData.Characters[0]
    c.op_u30(OP_GETPROPERTY, mn_characters); c.op(OP_PUSHBYTE); c.op(0); c.op_u30(OP_GETPROPERTY, mnl); c.op_u30(OP_SETLOCAL, l_c0);
    let _ = l_tmp;
    // c0.YSpeed = -(c0.CharacterStats.JumpSpeed)
    c.op_u30(OP_GETLOCAL, l_c0);
    c.op_u30(OP_GETLOCAL, l_c0); c.op_u30(OP_GETPROPERTY, mn_charstats); c.op_u30(OP_GETPROPERTY, mn_jumpspeed); c.op(OP_NEGATE);
    c.op_u30(OP_SETPROPERTY, mn_yspeed);
    c.op(OP_GETLOCAL0); c.op(OP_PUSHBYTE); c.op(2); c.op_u30(OP_SETPROPERTY, mn_state);
    c.branch(OP_JUMP, l_ret);
    // pop+ret label (when stageData dup is on stack and null)
    c.place(l_pop_ret); c.op(OP_POP);
    c.place(l_ret);
    c.op(OP_RETURNVOID);
    let m_tick = abc.add_method(MethodInfo { param_types: vec![], return_type: 0, name: n_tick, flags: 0, options: vec![], param_names: vec![] });
    abc.add_body(MethodBody { method: m_tick, max_stack: 6, local_count: 3, init_scope_depth: 0, max_scope_depth: 2, code: c.finish(), exceptions: vec![], traits: vec![] });
    abc.add_instance_method_trait(ci, mn_tick, m_tick);

    // constructor: state=0; setTimeout(peptideKick, delay); setInterval(peptideTick, 250)
    let mut ic = Code::default();
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHSCOPE);
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHBYTE); ic.op(0); ic.op_u30(OP_SETPROPERTY, mn_state);
    ic.op(OP_GETLOCAL0); ic.op(OP_PUSHBYTE); ic.op(0); ic.op_u30(OP_SETPROPERTY, mn_wait);
    ic.op_u30(OP_FINDPROPSTRICT, mn_settimeout); ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_kick); ic.op_u30(OP_PUSHSHORT, delay_ms); ic.op_u30_u30(OP_CALLPROPVOID, mn_settimeout, 2);
    ic.op_u30(OP_FINDPROPSTRICT, mn_setinterval); ic.op(OP_GETLOCAL0); ic.op_u30(OP_GETPROPERTY, mn_tick); ic.op_u30(OP_PUSHSHORT, 250); ic.op_u30_u30(OP_CALLPROPVOID, mn_setinterval, 2);
    ic.op(OP_POPSCOPE);
    let payload = ic.finish();
    let iinit = abc.instances[ci].iinit;
    let body_idx = abc.bodies.iter().position(|b| b.method == iinit).ok_or_else(|| anyhow::anyhow!("no ctor body"))?;
    let body = &mut abc.bodies[body_idx];
    prepend_code(body, &payload);
    body.max_stack = body.max_stack.max(4); body.max_scope_depth = body.max_scope_depth.max(body.init_scope_depth + 1).max(2);
    Ok(())
}

/// SWF tag code for DoABC2.
const TAG_DO_ABC2: u16 = 82;

/// Locate the single DoAbc2 tag inside a raw SWF tag stream and return
/// (tag_start, tag_total_len, abc_offset_within_stream, abc_len). The tag body
/// is: flags(u32 LE) + name(NUL-terminated) + abc bytes.
/// Every DoAbc2 tag in a tag stream, in order, as (tag start, whole tag length, abc offset, abc
/// length).
fn find_doabc2s(tags: &[u8]) -> anyhow::Result<Vec<(usize, usize, usize, usize)>> {
    let mut found = Vec::new();
    let mut i = 0usize;
    while i + 2 <= tags.len() {
        let code_len = u16::from_le_bytes([tags[i], tags[i + 1]]);
        let code = code_len >> 6;
        let mut len = (code_len & 0x3f) as usize;
        let mut hdr = 2usize;
        if len == 0x3f {
            if i + 6 > tags.len() { anyhow::bail!("truncated long tag header"); }
            len = u32::from_le_bytes([tags[i + 2], tags[i + 3], tags[i + 4], tags[i + 5]]) as usize;
            hdr = 6;
        }
        let body_start = i + hdr;
        if body_start + len > tags.len() { anyhow::bail!("tag body exceeds stream"); }
        if code == TAG_DO_ABC2 {
            // body: flags(4) + name(NUL-terminated) + abc
            let body = &tags[body_start..body_start + len];
            let name_end = body.get(4..).and_then(|b| b.iter().position(|&b| b == 0))
                .ok_or_else(|| anyhow::anyhow!("DoAbc2 name not NUL-terminated"))? + 4;
            let abc_off = body_start + name_end + 1;
            found.push((i, hdr + len, abc_off, (body_start + len) - abc_off));
        }
        i = body_start + len;
    }
    if found.is_empty() { anyhow::bail!("no DoAbc2 tag found"); }
    Ok(found)
}

/// Read an SWF, inject the startup marker into `doc_class` ("…ssf2.Main"), and
/// write a patched SWF to `out`. Byte-splices the DoAbc2 tag so all other tags
/// are preserved verbatim; recompresses via the swf crate's raw-tag writer.
pub fn patch_file(
    in_swf: &Path, out_swf: &Path,
    doc_class: &str, marker_path: &str, content: &str,
) -> anyhow::Result<()> {
    let (doc_class, marker_path, content) = (doc_class.to_string(), marker_path.to_string(), content.to_string());
    patch_file_with(in_swf, out_swf, move |abc| inject_startup_marker(abc, &doc_class, &marker_path, &content))
}

/// Patch SSF2's ABC with an arbitrary injection step `f`, byte-splicing the
/// DoAbc2 tag and recompressing. The general form of `patch_file`.
/// Decompress an SSF2 SWF and parse its DoAbc2 block into an [`Abc`]. The read-only
/// front half of `patch_file_with`, shared so `peptide ssf2 doctor` checks the exact
/// same bytecode the patch would.
pub fn read_blocks(in_swf: &Path) -> anyhow::Result<Blocks> {
    let data = std::fs::read(in_swf)?;
    let buf = swf::decompress_swf(&data[..]).map_err(|e| anyhow::anyhow!("decompress: {e}"))?;
    let abcs = find_doabc2s(&buf.data)?.into_iter()
        .map(|(_, _, off, len)| parse(&buf.data[off..off + len])).collect::<anyhow::Result<Vec<_>>>()?;
    Ok(Blocks::new(abcs))
}

pub fn patch_file_with(
    in_swf: &Path, out_swf: &Path,
    f: impl FnOnce(&mut Blocks) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let out = patch_bytes_with(&std::fs::read(in_swf)?, f)?;
    std::fs::write(out_swf, out)?;
    Ok(())
}

/// `patch_file_with` on a SWF held in memory: the patched SWF's bytes.
pub fn patch_bytes_with(
    data: &[u8],
    f: impl FnOnce(&mut Blocks) -> anyhow::Result<()>,
) -> anyhow::Result<Vec<u8>> {
    let buf = swf::decompress_swf(data).map_err(|e| anyhow::anyhow!("decompress: {e}"))?;
    let tags = &buf.data;

    // Parse every block, inject, and write back the ones an injection touched. an untouched
    // block's tag is copied through byte for byte.
    let found = find_doabc2s(tags)?;
    let mut blocks = Blocks::new(found.iter()
        .map(|&(_, _, off, len)| parse(&tags[off..off + len])).collect::<anyhow::Result<Vec<_>>>()?);
    f(&mut blocks)?;

    let mut out_tags = Vec::with_capacity(tags.len() + 64 * 1024);
    let mut copied = 0usize;
    for (bi, &(tag_start, tag_total, abc_off, _)) in found.iter().enumerate() {
        if !blocks.touched[bi] { continue; }
        let new_abc = write(&blocks.abcs[bi]);
        // Rebuild the DoAbc2 tag with the new abc bytes (keep flags+name prefix).
        // Re-emit a long-form header so we never hit the 0x3f short/long boundary.
        let orig_code_len = u16::from_le_bytes([tags[tag_start], tags[tag_start + 1]]);
        let orig_hdr = if (orig_code_len & 0x3f) == 0x3f { 6 } else { 2 };
        let body_prefix = &tags[tag_start + orig_hdr..abc_off]; // flags(4) + name + NUL
        out_tags.extend_from_slice(&tags[copied..tag_start]);
        // long-form tag header: ((code<<6)|0x3f) as u16, then u32 length
        let code_len = (TAG_DO_ABC2 << 6) | 0x3f;
        out_tags.extend_from_slice(&code_len.to_le_bytes());
        out_tags.extend_from_slice(&((body_prefix.len() + new_abc.len()) as u32).to_le_bytes());
        out_tags.extend_from_slice(body_prefix);
        out_tags.extend_from_slice(&new_abc);
        copied = tag_start + tag_total;
    }
    out_tags.extend_from_slice(&tags[copied..]);

    // Reconstruct a Header from the parsed HeaderExt and write a patched SWF.
    let h = &buf.header;
    let header = swf::Header {
        compression: h.compression(),
        version: h.version(),
        stage_size: *h.stage_size(),
        frame_rate: h.frame_rate(),
        num_frames: h.num_frames(),
    };
    let mut out = Vec::new();
    swf::write::write_swf_raw_tags(&header, &out_tags, &mut out)
        .map_err(|e| anyhow::anyhow!("write_swf_raw_tags: {e}"))?;
    Ok(out)
}

/// Mark a patched game file as one the runtime may send full telemetry about (a developer's
/// switch): an EnableTelemetry tag, with no password, right after the file's first tag. With it,
/// and a `~/.telemetry.cfg` asking for them, the runtime samples function calls and allocations.
pub fn enable_telemetry(swf_path: &Path) -> anyhow::Result<()> {
    const TAG_ENABLE_TELEMETRY: u16 = 93;
    let data = std::fs::read(swf_path)?;
    let buf = swf::decompress_swf(&data[..]).map_err(|e| anyhow::anyhow!("decompress: {e}"))?;
    let tags = &buf.data;
    let code_len = u16::from_le_bytes([tags[0], tags[1]]);
    let first_len = if (code_len & 0x3f) == 0x3f { 6 + u32::from_le_bytes([tags[2], tags[3], tags[4], tags[5]]) as usize } else { 2 + (code_len & 0x3f) as usize };
    let mut out = Vec::with_capacity(tags.len() + 4);
    out.extend_from_slice(&tags[..first_len]);
    out.extend_from_slice(&((TAG_ENABLE_TELEMETRY << 6) | 2).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&tags[first_len..]);
    let h = &buf.header;
    let header = swf::Header { compression: h.compression(), version: h.version(), stage_size: *h.stage_size(), frame_rate: h.frame_rate(), num_frames: h.num_frames() };
    let f = std::fs::File::create(swf_path)?;
    swf::write::write_swf_raw_tags(&header, &out, std::io::BufWriter::new(f)).map_err(|e| anyhow::anyhow!("write: {e}"))?;
    Ok(())
}

/// Add the code block of `interp_swf` (the script interpreter, built from
/// `src/ssf2_interp`) to a patched game file, after the game's own blocks, so the game's
/// classes and the interpreter's share one domain and the `EV` verb finds it by name.
pub fn add_interpreter(swf_path: &Path, interp_swf: &[u8]) -> anyhow::Result<()> {
    let ours = swf::decompress_swf(interp_swf).map_err(|e| anyhow::anyhow!("interpreter: {e}"))?;
    let (start, total, _, _) = *find_doabc2s(&ours.data)?.first().ok_or_else(|| anyhow::anyhow!("interpreter has no code"))?;
    let block = &ours.data[start..start + total];
    let data = std::fs::read(swf_path)?;
    let buf = swf::decompress_swf(&data[..]).map_err(|e| anyhow::anyhow!("decompress: {e}"))?;
    let tags = &buf.data;
    let at = find_doabc2s(tags)?.iter().map(|&(s, n, _, _)| s + n).max().unwrap_or(0);
    let mut out_tags = Vec::with_capacity(tags.len() + block.len());
    out_tags.extend_from_slice(&tags[..at]);
    out_tags.extend_from_slice(block);
    out_tags.extend_from_slice(&tags[at..]);
    let h = &buf.header;
    let header = swf::Header {
        compression: h.compression(),
        version: h.version(),
        stage_size: *h.stage_size(),
        frame_rate: h.frame_rate(),
        num_frames: h.num_frames(),
    };
    let f = std::fs::File::create(swf_path)?;
    swf::write::write_swf_raw_tags(&header, &out_tags, std::io::BufWriter::new(f))
        .map_err(|e| anyhow::anyhow!("write_swf_raw_tags: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The checked-in interpreter is a file with one code block that defines the class the
    /// link's `EV` verb calls, so a rebuild that changed its shape is caught here.
    #[test]
    fn the_interpreter_file_has_the_class_the_link_calls() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/ssf2_interp/peptide_interp.swf");
        let data = std::fs::read(&path).expect("src/ssf2_interp/peptide_interp.swf");
        let buf = swf::decompress_swf(&data[..]).expect("a flash file");
        let blocks = find_doabc2s(&buf.data).expect("a code block");
        assert_eq!(blocks.len(), 1);
        let (_, _, off, len) = blocks[0];
        let abc = parse(&buf.data[off..off + len]).expect("readable by the patcher's own reader");
        assert!(abc.strings.iter().any(|s| s == "PeptideInterp"));
        assert!(abc.strings.iter().any(|s| s == "eval"));
        // what the engine slowdown fixes call from the game's own code
        for name in ["recolourDone", "recolourReset", "groundOptions"] {
            assert!(abc.strings.iter().any(|s| s == name), "the interpreter file has no {name}: rebuild it (src/ssf2_interp/build.sh)");
        }
    }

    const DOC: &str = "com.mcleodgaming.ssf2.Main";
    /// where the hooks go besides the manifest's own: the class and its members, as source
    const HOOKED: [(&str, &str); 2] = [
        ("Utils", "public static function replacePaletteHelper(a:*, b:*):void { try { a.b = b; } catch (e:*) { b = e; } } \
                   public static function replacePalette(a:*, b:*, c:*, d:Boolean = false, f:* = null):void { try { a.b = b; } catch (e:*) { b = e; } }"),
        (SSF2_RESOURCE_CLASS, ""),
    ];

    /// a made-up class with the name and members the table asks for, each doing nothing of its own:
    /// `left_out` (class, member) is the one it does without
    fn made(class: &str, left_out: Option<(&str, &str)>) -> test_content::Source {
        let mut body = String::new();
        for m in SSF2_MANIFEST.iter().filter(|s| s.class == class).filter_map(|s| s.member).filter(|m| left_out != Some((class, m))) {
            body += &match m {
                // (what a hook goes into is a method; the rest are fields or getters by turns)
                "getControlStatus" | "checkDisclaimer" => format!("public function {m}():int {{ var n:int = 3; return n; }}\n"),
                "AttackDataObj" => continue,
                m if m.starts_with(char::is_uppercase) => format!("public function get {m}():* {{ return null; }}\n"),
                m if m.len() % 2 == 0 => format!("public var {m}:*;\n"),
                m => format!("public static function {m}(a:* = null):* {{ return a; }}\n"),
            };
        }
        if class == "StageData" { body += "public function testGroundWithCoord(x:Number, y:Number, o:* = null):* { try { return o.at(x, y); } catch (e:*) { o = e; } return o; }\n"; }
        if class == "Main" { body += "private static var ROOT:Main;\npublic function Main() { super(); var n:int = 1; try { ROOT = this; n = this.numChildren; } catch (e:*) { n = 2; } }\n"; }
        if class == SSF2_RESOURCE_CLASS {
            body += &format!("public var {SSF2_RESOURCE_FILE_FIELD}:String;\npublic var {SSF2_RESOURCE_LOADER_FIELD}:*;\npublic function {SSF2_RESOURCE_LOAD_METHOD}():void {{ }}\n");
            for m in SSF2_RESOURCE_ERROR_METHODS { body += &format!("public function {m}(e:*):void {{ }}\n"); }
        }
        body += HOOKED.iter().find(|(c, _)| *c == class).map_or("", |(_, b)| b);
        // (what the table finds through a class's parent is the parent's here too)
        if class == "Base" && left_out != Some(("Character", "AttackDataObj")) { body += "protected function get AttackDataObj():* { return null; }\n"; }
        let parent = match class { "Main" => " extends flash.display.MovieClip", "Character" => " extends Base", _ => "" };
        test_content::source(class, format!("package {SSF2_PKG} {{ public dynamic class {class}{parent} {{\n{body}}} }}"))
    }

    /// every class of the made-up game, a parent before what extends it
    fn classes() -> Vec<&'static str> {
        let mut all = vec!["Base"];
        for c in SSF2_MANIFEST.iter().map(|s| s.class).chain(HOOKED.iter().map(|h| h.0)) { if !all.contains(&c) { all.push(c); } }
        all
    }

    /// one class compiled on its own, as a build that gives each a block has it
    fn alone(class: &str, left_out: Option<(&str, &str)>) -> Vec<u8> {
        let others: Vec<String> = classes().into_iter().filter(|c| *c != class).map(|c| format!("{SSF2_PKG}.{c}")).collect();
        test_content::blocks::block(&others.iter().map(String::as_str).collect::<Vec<_>>(), &[made(class, left_out)])
    }

    /// the made-up game's blocks: all its classes in one, or one a class
    fn game(split: bool) -> &'static [Vec<u8>] {
        static GAME: std::sync::OnceLock<[Vec<Vec<u8>>; 2]> = std::sync::OnceLock::new();
        &GAME.get_or_init(|| [
            vec![test_content::blocks::block(&[], &classes().into_iter().map(|c| made(c, None)).collect::<Vec<_>>())],
            classes().into_iter().map(|c| alone(c, None)).collect(),
        ])[split as usize]
    }

    fn blocks_of(blocks: &[Vec<u8>]) -> Blocks { Blocks::new(blocks.iter().map(|b| parse(b).expect("a block reads")).collect()) }

    /// a movie of those blocks among every kind of tag. ahead of them are two empty ones, in the older
    /// tag and in one short enough for a two-byte header: neither is the patcher's to change
    fn movie(split: bool) -> Vec<u8> {
        let mut blocks = vec![test_content::blocks::nothing(); 2];
        blocks.extend_from_slice(game(split));
        test_content::blocks::every_tag(&blocks)
    }

    /// a movie's tags, each by its number and its body, and what its header says
    fn tags(movie: &[u8]) -> (String, Vec<(u16, Vec<u8>)>) {
        let buf = swf::decompress_swf(movie).expect("a movie");
        let (t, mut at, mut out) = (&buf.data, 0, Vec::new());
        while at < t.len() {
            let head = u16::from_le_bytes([t[at], t[at + 1]]);
            let (from, len) = if head & 0x3f == 0x3f { (at + 6, u32::from_le_bytes(t[at + 2..at + 6].try_into().unwrap()) as usize) } else { (at + 2, (head & 0x3f) as usize) };
            out.push((head >> 6, t[from..from + len].to_vec()));
            at = from + len;
        }
        (format!("{:?}", buf.header.swf_header()), out)
    }

    /// the movie patched with `f`: its blocks before and after. every tag that is not a changed block
    /// comes through byte for byte in its place, and `touched` blocks are the changed ones
    fn patched(split: bool, touched: usize, f: impl FnOnce(&mut Blocks) -> anyhow::Result<()>) -> (Blocks, Blocks) {
        let was = movie(split);
        let is = patch_bytes_with(&was, f).expect("patch");
        let ((head, a), (head_after, b)) = (tags(&was), tags(&is));
        assert_eq!((head, a.len()), (head_after, b.len()));
        let changed: Vec<u16> = a.iter().zip(&b).filter(|(a, b)| a != b).map(|(a, b)| { assert_eq!(a.0, b.0); a.0 }).collect();
        assert_eq!(changed, vec![TAG_DO_ABC2; touched]);
        let read = |t: &[(u16, Vec<u8>)]| {
            // (each block's tag says how it loads and is named, as before)
            let of: Vec<&[u8]> = t.iter().filter(|t| t.0 == TAG_DO_ABC2).map(|t| &t.1[..]).collect();
            for (i, b) in of.iter().enumerate() { assert_eq!((b[0], &b[1..8]), ((i + 1) as u8 % 2, &b"\0\0\0kit\0"[..])); }
            Blocks::new(of.iter().map(|b| parse(&b[8..]).expect("a block reads back whole")).collect())
        };
        (read(&a), read(&b))
    }

    fn method<'a>(blocks: &'a Blocks, class: &str, name: &str) -> &'a MethodBody {
        let abc = &blocks.abcs[blocks.index_of(class).expect("the class")];
        if name == "<ctor>" {
            let init = abc.instances[abc.find_class_by_name(class).unwrap()].iinit;
            return abc.bodies.iter().find(|b| b.method == init).expect("the constructor");
        }
        &abc.bodies[own_method_body(abc, class, name).expect("the method")]
    }

    /// what was put ahead of a method's own code, which is all still there with its handlers around
    /// what they were around
    fn put_ahead(before: &Blocks, after: &Blocks, class: &str, name: &str) -> Vec<u8> {
        let (was, is) = (method(before, class, name), method(after, class, name));
        assert!(is.code.len() > was.code.len() && is.code.ends_with(&was.code), "{class}.{name} keeps all of its own code");
        let n = (is.code.len() - was.code.len()) as u32;
        let spans = |b: &MethodBody, by: u32| b.exceptions.iter().map(|e| (e.from + by, e.to + by, e.target + by)).collect::<Vec<_>>();
        assert!(!was.exceptions.is_empty());
        assert_eq!(spans(is, 0)[..was.exceptions.len()], spans(was, n), "{class}.{name}");
        is.code[..n as usize].to_vec()
    }

    /// the names `code` refers to, in the order it first does
    fn named(blocks: &Blocks, class: &str, code: &[u8]) -> Vec<String> {
        let abc = &blocks.abcs[blocks.index_of(class).unwrap()];
        crate::disasm::names_used(code).into_iter().map(|n| abc.multiname_local(n).unwrap_or_default()).collect()
    }

    /// Each slow method starts with its check, whichever way the build lays its code out.
    #[test]
    fn slowdown_fixes_go_ahead_of_each_method() {
        for split in [false, true] {
            let (before, after) = patched(split, if split { 2 } else { 1 }, |b| { inject_recolour_once(b)?; inject_shared_ground_options(b) });
            let mut leaves = Vec::new();
            for (class, name, asks) in [("Utils", "replacePaletteHelper", "recolourDone"), ("Utils", "replacePalette", "recolourReset"), ("StageData", "testGroundWithCoord", "groundOptions")] {
                let ahead = put_ahead(&before, &after, class, name);
                assert_eq!(ahead[..2], [OP_GETLOCAL0, OP_PUSHSCOPE], "{class}.{name}");
                assert_eq!(ahead[ahead.len() - 1], OP_POPSCOPE, "{class}.{name}");
                assert_eq!(named(&after, class, &ahead), ["PeptideInterp", asks]);
                leaves.push(ahead.contains(&OP_RETURNVOID));
            }
            assert_eq!(leaves, [true, false, false], "only a picture already recoloured is left alone");
        }
    }

    #[test]
    fn slowdown_fixes_refuse_a_method_of_another_shape() {
        let refused = |class: &str, from: &str, to: &str, f: fn(&mut Blocks) -> anyhow::Result<()>| {
            let mut s = made(class, None);
            assert!(s.text.contains(from));
            s.text = s.text.replace(from, to);
            f(&mut blocks_of(&[test_content::blocks::block(&[], &[s])])).unwrap_err().to_string()
        };
        assert_eq!(refused("Utils", "c:*, d:Boolean = false, f:* = null", "c:*", inject_recolour_once), "Utils.replacePalette takes 3 arguments: the one that puts pictures back is the fourth");
        assert_eq!(refused("StageData", "o:* = null", "o:* = null, p:* = null", inject_shared_ground_options), "StageData.testGroundWithCoord takes 4 arguments: its options were the third of three");
        assert_eq!(refused("Utils", "replacePaletteHelper", "another", inject_recolour_once), "Utils has no method replacePaletteHelper of its own");
    }

    fn link(b: &mut Blocks) -> anyhow::Result<()> {
        preflight(b)?;
        inject_socket_link(b, DOC, "127.0.0.1", 19999)?;
        inject_input_applicator(b, DOC)?;
        inject_ready_signal(b, DOC)?;
        inject_error_reporter(b, DOC)?;
        inject_load_error_reporter(b, DOC)?;
        inject_package_error_reporter(b, DOC)
    }

    /// The link goes in however a build lays its code out: every hook finds its class, and what the
    /// hooks in other classes reach the document through is declared on the document, once.
    #[test]
    fn the_link_goes_into_either_layout() {
        for split in [false, true] {
            // (one block a class: the document's, the two hooks' and the loader's)
            let (before, after) = patched(split, if split { 4 } else { 1 }, link);
            assert_eq!(after.member_ns(DOC, "peptideSock"), Some((NS_PACKAGE, String::new())), "the link socket is on the document");
            // the document keeps itself under a name only its own block can use, so another block needs a public one
            assert_eq!(after.member_ns(DOC, "ROOT"), Some((NS_PRIVATE, DOC.replace(".Main", ":Main"))));
            assert_eq!(after.member_ns(DOC, ROOT_ALIAS), split.then(|| (NS_PACKAGE, String::new())));
            let doc = &after.abcs[after.index_of(DOC).unwrap()];
            let ci = doc.find_class_by_name(DOC).unwrap();
            assert_eq!(doc.classes[ci].traits.iter().filter(|t| doc.multiname_local(t.name).as_deref() == Some(ROOT_ALIAS)).count(), split as usize);
            put_ahead(&before, &after, DOC, "<ctor>");
            for (class, name) in [("DisclaimerMenu", "checkDisclaimer"), (SSF2_RESOURCE_CLASS, SSF2_RESOURCE_ERROR_METHODS[0]), (SSF2_RESOURCE_CLASS, SSF2_RESOURCE_ERROR_METHODS[1])] {
                let used = named(&after, class, &method(&after, class, name).code);
                assert!(used.iter().any(|n| n == if split { ROOT_ALIAS } else { "ROOT" }) && !used.iter().any(|n| n == if split { "ROOT" } else { ROOT_ALIAS }), "{class}.{name}: {used:?}");
            }
            let (was, is) = (method(&before, "Controller", "getControlStatus"), method(&after, "Controller", "getControlStatus"));
            assert!(is.code.len() > was.code.len() && is.local_count >= was.local_count);
        }
    }

    /// A build whose document says where it is under a public name needs no other.
    #[test]
    fn a_public_document_needs_no_other_name() {
        let mut main = made("Main", None);
        main.text = main.text.replace("private static", "public static");
        let mut all = game(true).to_vec();
        let at = classes().iter().position(|c| *c == "Main").unwrap();
        all[at] = test_content::blocks::block(&[], &[main]);
        let mut b = blocks_of(&all);
        link(&mut b).expect("patch");
        assert_eq!((b.member_ns(DOC, "ROOT"), b.member_ns(DOC, ROOT_ALIAS)), (Some((NS_PACKAGE, String::new())), None));
    }

    /// The marker's writing goes ahead of the document's constructor, and the game's own code after it.
    #[test]
    fn the_marker_goes_ahead_of_the_constructor() {
        let (before, after) = patched(false, 1, |b| inject_startup_marker(b, DOC, "/kit/marker.txt", "alive"));
        let ahead = put_ahead(&before, &after, DOC, "<ctor>");
        let abc = &after.abcs[after.index_of(DOC).unwrap()];
        let said: Vec<&str> = crate::declared_write::instructions(&ahead).into_iter().filter(|(at, _)| ahead[*at] == OP_PUSHSTRING)
            .map(|(at, _)| abc.strings[crate::disasm::u30(&ahead, &mut (at + 1)) as usize - 1].as_str()).collect();
        assert_eq!(said, ["/kit/marker.txt", "alive"]);
        assert_eq!(named(&after, DOC, &ahead)[..2], ["File", "FileStream"]);
        assert_eq!(method(&after, DOC, "<ctor>").local_count, method(&before, DOC, "<ctor>").local_count + 2, "its two values have room of their own");
        assert!(patch_bytes_with(&movie(false), |b| inject_startup_marker(b, "kit.Nobody", "a", "b")).unwrap_err().to_string().contains("class kit.Nobody not found"));
    }

    /// Everything the table asks for is found in a build that has it, and anything one lacks is named:
    /// patching stops for what it can't do without, and goes on without the rest.
    #[test]
    fn what_a_build_lacks_is_named() {
        for split in [false, true] {
            let whole = blocks_of(game(split));
            assert!(verify_symbols(&whole).iter().all(|(_, ok)| *ok));
            preflight(&whole).expect("nothing is missing");
        }
        for s in SSF2_MANIFEST {
            let mut all = game(true).to_vec();
            let at = |c: &str| classes().iter().position(|k| *k == c).unwrap();
            match s.member {
                Some("AttackDataObj") => all[at("Base")] = alone("Base", Some((s.class, "AttackDataObj"))),
                Some(m) => all[at(s.class)] = alone(s.class, Some((s.class, m))),
                None => { all.remove(at(s.class)); }
            }
            let b = blocks_of(&all);
            let lacks = |k: &Ssf2Symbol| k.class == s.class && (s.member.is_none() || k.member == s.member);
            for (k, ok) in verify_symbols(&b) { assert_eq!(ok, !lacks(k), "{}.{:?} without {}.{:?}", k.class, k.member, s.class, s.member); }
            let missing: Vec<String> = SSF2_MANIFEST.iter().filter(|k| k.critical && lacks(k))
                .map(|k| format!("  {}{} \u{2014} {}", k.class, k.member.map(|m| format!(".{m}")).unwrap_or_default(), k.why)).collect();
            match preflight(&b) {
                Ok(()) => assert!(missing.is_empty(), "{missing:?}"),
                Err(e) => assert_eq!(e.to_string().split_once('\n').unwrap().1, missing.join("\n")),
            }
        }
    }

    /// A member is found on the class, on its instances, or on a parent in another block, under the
    /// name it was declared by; what nobody declares is not.
    #[test]
    fn members_are_found_through_parents() {
        let part = |class: &str, text: &str| test_content::source(class, format!("package kit {{ public class {class} {text} }}"));
        let parts = [
            part("Root", "{ protected var kept:int; internal function near():void { } public static var COUNT:int; }"),
            part("Mid", "extends Root { private var own:int; public function get size():int { return 1; } }"),
            part("Leaf", "extends Mid { public var kept2:int; }"),
        ];
        let split: Vec<Vec<u8>> = parts.iter().map(|p| test_content::blocks::block(&["kit.Root", "kit.Mid", "kit.Leaf"].into_iter().filter(|n| !p.path.starts_with(&n[4..])).collect::<Vec<_>>(), std::slice::from_ref(p))).collect();
        for blocks in [vec![test_content::blocks::block(&[], &parts)], split] {
            let b = blocks_of(&blocks);
            assert_eq!(["Root", "Mid", "kit.Leaf"].map(|c| b.index_of(c)), if blocks.len() == 1 { [Some(0); 3] } else { [Some(0), Some(1), Some(2)] });
            assert_eq!((b.index_of("Trunk"), b.index_of("other.Leaf")), (None, None));
            let kind = |m| b.member_ns("Leaf", m).map(|(k, _)| k);
            assert_eq!(["kept2", "size", "COUNT", "kept", "near", "own"].map(kind), [NS_PACKAGE, NS_PACKAGE, NS_PACKAGE, 0x18, 0x17, NS_PRIVATE].map(Some));
            assert_eq!((kind("nothing"), b.member_ns("Trunk", "kept"), b.member_ns("Root", "size")), (None, None, None));
            assert!(class_has_member(&b, "Leaf", "kept") && !class_has_member(&b, "Leaf", "nothing"));
        }
    }

    /// The lines a method was written on are read past every instruction there is: one stepped over
    /// wrongly would be taken for a line, or hide one.
    #[test]
    fn lines_are_read_past_every_instruction() {
        use swf::avm2::types::{Index, Op};
        let mut abc = parse(&test_content::blocks::nothing()).unwrap();
        let file = abc.intern_string("/work;kit/parts;Widget.as");
        let (mut code, mut want) = (test_content::blocks::code(&[Op::DebugFile { file_name: Index::new(file) }]), Vec::new());
        for (n, op) in test_content::blocks::every_op().into_iter().filter(|o| !matches!(o, Op::DebugFile { .. } | Op::DebugLine { .. })).enumerate() {
            want.push((code.len() as u32, n as u32 + 200));
            code.extend(test_content::blocks::code(&[Op::DebugLine { line_num: n as u32 + 200 }, op]));
        }
        assert_eq!(source_location(&abc, &code), Some(("Widget.as".into(), 200)));
        let regions = line_regions(&code);
        assert_eq!(regions.iter().map(|r| (r.0, r.2)).collect::<Vec<_>>(), want);
        // (each line runs to the next one's start, the last to the end)
        assert!(regions.windows(2).all(|w| w[0].1 == w[1].0) && regions.last().unwrap().1 == code.len() as u32);
        assert_eq!(source_location(&abc, &code[..2]), None, "a file and no line says nothing");
    }
}

#[cfg(test)]
mod asm_tests {
    use super::*;

    /// prepend_code MUST shift the exception-table offsets by the payload length, not
    /// just splice the code — a body with a try/catch (e.g. Main.iinit) is silently
    /// corrupted otherwise (the catch points mid-instruction → AVM2 verify failure).
    /// This guards the exact regression where a refactor dropped the shift.
    #[test]
    fn prepend_code_shifts_exceptions() {
        let mut body = MethodBody {
            method: 0, max_stack: 0, local_count: 0, init_scope_depth: 0, max_scope_depth: 0,
            code: vec![0xAA, 0xBB],
            exceptions: vec![Exception { from: 1, to: 2, target: 1, exc_type: 0, var_name: 0 }],
            traits: vec![],
        };
        prepend_code(&mut body, &[0x10, 0x20, 0x30]); // 3-byte payload
        assert_eq!(body.code, vec![0x10, 0x20, 0x30, 0xAA, 0xBB], "payload prepended before old code");
        let e = &body.exceptions[0];
        assert_eq!((e.from, e.to, e.target), (4, 5, 4), "exception offsets shifted by payload len (3)");
    }

    #[test]
    fn branch_fixup_offsets() {
        // jump FWD; <pop>; place FWD: forward jump should skip the pop.
        let mut c = Code::default();
        let l = c.new_label();
        c.branch(OP_JUMP, l);  // bytes: [0x10][o0 o1 o2]  off_pos=1, next=4
        c.op(OP_POP);          // at pos 4
        c.place(l);            // target = 5
        let code = c.finish();
        // s24 at [1..4] should encode 5 - 4 = 1
        assert_eq!(code[0], OP_JUMP);
        let off = i32::from_le_bytes([code[1], code[2], code[3], 0]);
        assert_eq!(off, 1, "forward jump offset");
        assert_eq!(code[4], OP_POP);
        // backward jump: target before the branch -> negative offset
        let mut c = Code::default();
        let top = c.new_label();
        c.place(top);          // target = 0
        c.op(OP_POP);          // pos 0
        c.branch(OP_JUMP, top);// op at 1, off_pos=2, next=5 -> off = 0-5 = -5
        let code = c.finish();
        let off = i32::from_le_bytes([code[2], code[3], code[4], 0]);
        // sign-extend 24-bit
        let off = (off << 8) >> 8;
        assert_eq!(off, -5, "backward jump offset");
    }
}

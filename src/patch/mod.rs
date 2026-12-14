//! The bytecode patcher: `peptide <boot.dat> <out.dat> [mode]` reads a Fraymakers build, inspects
//! it or patches it, and writes the result.

use crate::*;

mod connect;
mod inject;
mod lookup;
mod rollback;

pub(crate) use connect::*;
pub(crate) use inject::*;
pub(crate) use lookup::*;
pub(crate) use rollback::*;

pub(crate) fn run(args: &[String]) -> anyhow::Result<()> {
    // ── Bytecode patcher ───────────────────────────────────────────────────────
    if args.len() < 3 {
        eprintln!("usage: peptide <input.dat> <output.dat> [mode]   (the patcher)");
        eprintln!("       peptide                                   (the console UI)");
        eprintln!("       peptide headless | send \"<cmd>\" | help");
        std::process::exit(2);
    }
    let input = &args[1];
    let output = &args[2];
    let mode = args.get(3).map(|s| s.as_str()).unwrap_or("roundtrip");

    let mut r = BufReader::new(File::open(input)?);
    let mut code = Bytecode::deserialize(&mut r).map_err(|e| anyhow::anyhow!("deserialize: {e:?}"))?;
    eprintln!(
        "loaded: version={} functions={} strings={} types={} globals={}",
        code.version,
        code.functions.len(),
        code.strings.len(),
        code.types.len(),
        code.globals.len()
    );

    match mode {
        "roundtrip" => {}
        "doctor" => {
            // Preflight only: resolve the engine-symbol manifest, print the
            // checklist, and exit. Writes nothing. Run this first against a new
            // Fraymakers build to see exactly what (if anything) the patcher must
            // be re-pointed at. Output arg is ignored (pass `_` or any path).
            run_preflight(&code)?;
            check_installed_content();
            eprintln!("doctor: all critical engine symbols resolved — patcher is compatible with this build");
            report_injection_fit(&code, input)?;
            return Ok(());
        }
        // Every method name the converter EMITS, resolved against the engine that will run it.
        // Twice now a mapping has produced a call nothing answers to, and the failure is silent
        // until the exact frame that runs it: the call dies mid-script and takes the rest of the
        // handler with it, so a combo stops at its first hit and nothing says why. The names come
        // from the converter's own mapping tables; the engine is read at runtime, so nothing about
        // it is written down here.
        // Every field of a type, by name. The stats a piece of content declares have to land on
        // fields this engine actually has, and the honest way to check that is to ask it.
        // Every op of a function, with fields and calls named: how the engine builds a thing is
        // read off the engine, not guessed at from a field table.
        "disasm" => {
            let name = args.get(4).cloned().unwrap_or_default();
            let parent = args.get(5).cloned();
            for (fi, f) in code.functions.iter().enumerate() {
                let fname = s(&code, f.name).to_string();
                let pname = f.parent.and_then(|p| type_name_of(&code, p).map(str::to_string)).unwrap_or_default();
                if (name != "*" && fname != name) || parent.as_deref().is_some_and(|p| !pname.contains(p)) { continue }
                eprintln!("== {pname}.{fname} findex={} regs={}", f.findex.0, f.regs.len());
                if name == "*" { continue }   // a listing only
                for (ri, r) in f.regs.iter().enumerate() {
                    eprintln!("   r{ri}: {} {}", r.0, type_name_of(&code, *r).unwrap_or("-"));
                }
                for (oi, op) in f.ops.iter().enumerate() {
                    let mut line = format!("{op:?}");
                    if let hlbc::opcodes::Opcode::Field { obj, field, .. } | hlbc::opcodes::Opcode::SetField { obj, field, .. } = op {
                        let ty = f.regs[obj.0 as usize];
                        let fname = code.types[ty.0].get_type_obj().and_then(|o| o.fields.get(field.0)).map(|x| s(&code, x.name)).unwrap_or("?");
                        line.push_str(&format!("   ; .{fname}"));
                    }
                    if let hlbc::opcodes::Opcode::Call0 { fun, .. } | hlbc::opcodes::Opcode::Call1 { fun, .. } | hlbc::opcodes::Opcode::Call2 { fun, .. }
                        | hlbc::opcodes::Opcode::Call3 { fun, .. } | hlbc::opcodes::Opcode::Call4 { fun, .. } = op {
                        let callee = code.functions.iter().find(|g| g.findex.0 == fun.0)
                            .map(|g| format!("{}.{}", g.parent.and_then(|p| type_name_of(&code, p)).unwrap_or(""), s(&code, g.name)))
                            .or_else(|| code.natives.iter().find(|n| n.findex.0 == fun.0).map(|n| format!("native {}", s(&code, n.name))))
                            .unwrap_or_default();
                        line.push_str(&format!("   ; {callee}"));
                    }
                    eprintln!("  {oi:4}: {line}");
                }
                let _ = fi;
            }
            return Ok(());
        }
        "fields" => {
            let needle = args.get(4).cloned().unwrap_or_default();
            for (i, t) in code.types.iter().enumerate() {
                let Some(name) = type_name_of(&code, hlbc::types::RefType(i)) else { continue };
                if !name.contains(&needle) { continue }
                let Some(obj) = t.get_type_obj() else { continue };
                if obj.fields.is_empty() { continue }
                let names: Vec<&str> = obj.fields.iter().map(|f| s(&code, f.name)).collect();
                eprintln!("{name} ({}):\n  {}", names.len(), names.join(" "));
            }
            return Ok(());
        }
        "apicheck" => {
            let mut names: std::collections::BTreeSet<String> = Default::default();
            let cmds = ssf2_converter::mappings::api_commands();
            // `.name(` without pulling in a regex crate: a dot, an identifier, an open paren
            let mut note = |t: &str| {
                let b = t.as_bytes();
                for (i, _) in t.match_indices('.') {
                    let mut j = i + 1;
                    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') { j += 1; }
                    if j > i + 1 && j < b.len() && b[j] == b'(' && !b[i + 1].is_ascii_digit() {
                        names.insert(t[i + 1..j].to_string());
                    }
                }
            };
            for r in &cmds.replacements { note(&r.to); }
            for r in &cmds.regex_replacements { note(&r.replacement); }
            // the script TEMPLATES are the other place a method name is authored, and the same
            // mistake there reads as working code until the frame that runs it
            for f in ["character_helpers", "global_helpers", "projectile_helpers"] {
                if let Some(t) = ssf2_converter::mappings::mapping_file_text(
                    &format!("mappings/{f}.toml")) { note(&t); }
            }
            let mut missing: Vec<&String> = names.iter()
                .filter(|n| find_fn(&code, n, None).is_none())
                .collect();
            missing.sort();
            eprintln!("apicheck: {} method names emitted by the mappings, {} not in this engine",
                names.len(), missing.len());
            for m in &missing { eprintln!("  MISSING  {m}"); }
            if !missing.is_empty() {
                eprintln!("a call the engine has no method for dies where it runs and takes the \
                    rest of its handler with it");
            }

            // The engine holding a function of that name somewhere is a weaker
            // question than the one that matters: is it on the api a script is
            // handed? ask the published api (the community reference, or the copy
            // kept from last time); skipped when neither can be had.
            match fray_api::table_json() {
                Ok(defs) => {
                    let mut absent: Vec<&String> = names.iter()
                        .filter(|n| !defs.contains(&format!("\"{}\"", n)))
                        .collect();
                    absent.sort();
                    eprintln!("apicheck: {} of them are not in the public api", absent.len());
                    for m in &absent { eprintln!("  NOT-IN-API  {m}"); }
                    if !absent.is_empty() {
                        eprintln!("a script may only call the api it is handed; a name the \
                            engine has elsewhere still reads as null where the script runs");
                    }
                }
                Err(e) => eprintln!("apicheck: skipping the public-api check: {e}"),
            }
            return Ok(());
        }
        "probe" => {
            let onloaded = find_fn(&code, "onLoaded", Some("fraymakers.Main"))
                .ok_or_else(|| anyhow::anyhow!("fraymakers.Main.onLoaded not found"))?;
            probe_edit(&mut code, onloaded)?
        }
        "inspect" => {
            inspect(&code);
            return Ok(()); // nothing to write
        }
        // print one string constant by index, for reading an embedded script the engine carries
        "str" => {
            let i: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
            eprintln!("{}", code.strings.get(i).map(|s| s.as_str()).unwrap_or(""));
            return Ok(());
        }
        "whoref" => {
            let needle = args.get(4).cloned().unwrap();
            // string indices whose text contains the needle
            let sidxs: Vec<usize> = (0..code.strings.len())
                .filter(|&i| code.strings[i].as_str().contains(&needle))
                .collect();
            eprintln!("strings matching {needle:?}: {sidxs:?}");
            // const-globals initialized to those strings
            let mut gidxs: Vec<usize> = vec![];
            if let Some(consts) = &code.constants {
                for c in consts {
                    if c.fields.first().map(|f| sidxs.contains(f)).unwrap_or(false) {
                        gidxs.push(c.global.0);
                    }
                }
            }
            eprintln!("const-globals for those strings: {gidxs:?}");
            // functions that load those strings (String opcode) or GetGlobal those globals
            for f in &code.functions {
                let hit = f.ops.iter().any(|op| match op {
                    Opcode::String { ptr, .. } => sidxs.contains(&ptr.0),
                    Opcode::GetGlobal { global, .. } => gidxs.contains(&global.0),
                    _ => false,
                });
                if hit {
                    let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                    eprintln!("  findex {:6} {}::{}", f.findex.0, pn, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "fnnamed" => {
            // every function with this name, and the class it belongs to: `fnnamed <name>`
            let wanted = args.get(4).cloned().unwrap_or_default();
            for f in code.functions.iter().filter(|f| s(&code, f.name) == wanted) {
                let class = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                let argc = fn_sig(&code, f.findex.0).map(|sig| sig.args.len()).unwrap_or(0);
                eprintln!("  findex {:6} {class}::{wanted} argc={argc}", f.findex.0);
            }
            return Ok(());
        }
        "fnsof" => {
            let tname = args.get(4).cloned().unwrap();
            eprintln!("functions with parent == {tname}:");
            for f in &code.functions {
                if f.parent.and_then(|rt| type_name_of(&code, rt)) == Some(tname.as_str()) {
                    let argc = code.types[f.t.0].get_type_fun().map(|tf| tf.args.len()).unwrap_or(0);
                    eprintln!("  findex {:6} name={:?} argc={argc}", f.findex.0, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "fninfo" => {
            let fx: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap();
            let fi = function_index_by_findex(&code, fx).unwrap();
            let f = &code.functions[fi];
            eprintln!("findex {fx}: name={:?} (#{}) parent={:?}",
                s(&code, f.name), f.name.0,
                f.parent.map(|rt| (rt.0, type_name_of(&code, rt).map(|x| x.to_string()))));
            if let Some(tf) = code.types[f.t.0].get_type_fun() {
                let args: Vec<(usize, String)> = tf.args.iter()
                    .map(|a| (a.0, code.types[a.0].get_type_obj().map(|o| s(&code, o.name).to_string()).unwrap_or_else(|| format!("t{}", a.0)))).collect();
                let ret = tf.ret.0;
                let retn = code.types[ret].get_type_obj().map(|o| s(&code, o.name).to_string()).unwrap_or_else(|| format!("t{ret}"));
                eprintln!("  args: {args:?}  ret: ({ret}, {retn:?})");
            }
            return Ok(());
        }
        "dis" => {
            let fx: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap();
            disasm(&code, fx);
            return Ok(());
        }
        "floats" => {
            // print one or more entries of the float constant pool by index
            for a in &args[4..] {
                if let Ok(i) = a.parse::<usize>() {
                    match code.floats.get(i) {
                        Some(f) => eprintln!("  [{i}] = {f}"),
                        None => eprintln!("  [{i}] = <out of range>"),
                    }
                }
            }
            return Ok(());
        }
        "strs" => {
            // print one or more strings by index: `peptide <in> _ strs 24593 24755 …`
            for a in &args[4..] {
                if let Ok(i) = a.parse::<usize>() {
                    if i < code.strings.len() { eprintln!("  [{i}] = {:?}", code.strings[i].as_str()); }
                    else { eprintln!("  [{i}] = <out of range>"); }
                }
            }
            return Ok(());
        }
        "typefields" => {
            let tname = args.get(4).cloned().unwrap();
            // allow "t123" or a bare index to address a type directly
            let direct: Option<usize> = tname.strip_prefix('t').and_then(|n| n.parse().ok())
                .or_else(|| tname.parse().ok());
            match direct.filter(|&i| i < code.types.len()).or_else(|| find_type(&code, &tname)) {
                Some(ti) => {
                    eprintln!("type {ti} = {tname}");
                    let vfields = match &code.types[ti] {
                        hlbc::types::Type::Virtual { fields } => Some(fields),
                        _ => None,
                    };
                    if let Some(o) = code.types[ti].get_type_obj() {
                        for (i, fl) in o.fields.iter().enumerate() {
                            let tn = type_name_of(&code, fl.t)
                                .map(|x| x.to_string())
                                .unwrap_or_else(|| format!("t{}", fl.t.0));
                            eprintln!("  field {i:3}: {:?} : {tn}", s(&code, fl.name));
                        }
                    } else if let Some(fields) = vfields {
                        eprintln!("  (virtual)");
                        for (i, fl) in fields.iter().enumerate() {
                            let tn = type_name_of(&code, fl.t)
                                .map(|x| x.to_string())
                                .unwrap_or_else(|| format!("t{}", fl.t.0));
                            eprintln!("  field {i:3}: {:?} : {tn}", s(&code, fl.name));
                        }
                    } else if let hlbc::types::Type::Enum { constructs, .. } = &code.types[ti] {
                        eprintln!("  (enum, {} constructs)", constructs.len());
                        for (i, c) in constructs.iter().enumerate() {
                            eprintln!("  construct {i:3}: {:?} ({} params)", s(&code, c.name), c.params.len());
                        }
                    } else {
                        eprintln!("  (kind: {:?})", std::mem::discriminant(&code.types[ti]));
                    }
                }
                None => eprintln!("type not found: {tname}"),
            }
            return Ok(());
        }
        "callers" => {
            let target: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap();
            eprintln!("functions that Call*/Closure findex {target}:");
            for f in &code.functions {
                let hit = f.ops.iter().any(|op| match op {
                    Opcode::Call0 { fun, .. } | Opcode::Call1 { fun, .. }
                    | Opcode::Call2 { fun, .. } | Opcode::Call3 { fun, .. }
                    | Opcode::Call4 { fun, .. } | Opcode::CallN { fun, .. }
                    | Opcode::StaticClosure { fun, .. } | Opcode::InstanceClosure { fun, .. } => fun.0 == target,
                    _ => false,
                });
                if hit {
                    let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                    eprintln!("  {:6} {}::{}", f.findex.0, pn, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "strgrep" => {
            let needle = args.get(4).cloned().unwrap();
            for (i, st) in code.strings.iter().enumerate() {
                if st.as_str().contains(&needle) {
                    eprintln!("  str {i:6}: {:?}", st.as_str());
                }
            }
            return Ok(());
        }
        "opcheck" => {
            // every op whose registers can't hold what it reads or writes (see check_ops)
            let found = check_ops(&code);
            for line in found.iter().take(60) { eprintln!("  {line}"); }
            eprintln!("opcheck: {} op(s) out of step with their registers", found.len());
            return Ok(());
        }
        "digest" => {
            // one line per section that changes only when the section's meaning does: two files
            // that say the same thing digest the same, whatever order their tables were written in
            use std::hash::{Hash, Hasher};
            let digest = |text: &str| { let mut h = std::collections::hash_map::DefaultHasher::new(); text.hash(&mut h); h.finish() };
            let mut types = String::new();
            for t in &code.types {
                match t.get_type_obj() {
                    Some(o) => {
                        let mut binds: Vec<(usize, usize)> = o.bindings.iter().map(|(f, g)| (f.0, g.0)).collect();
                        binds.sort_unstable();
                        types.push_str(&format!("{:?} {:?} {:?} {:?} {:?} {binds:?}\n", o.name, o.super_, o.global, o.own_fields, o.protos));
                    }
                    None => types.push_str(&format!("{t:?}\n")),
                }
            }
            eprintln!("  types      {:016x}", digest(&types));
            eprintln!("  functions  {:016x}", digest(&format!("{:?}", code.functions)));
            eprintln!("  globals    {:016x}", digest(&format!("{:?}", code.globals)));
            eprintln!("  natives    {:016x}", digest(&format!("{:?}", code.natives)));
            eprintln!("  strings    {:016x}", digest(&format!("{:?}", code.strings)));
            eprintln!("  numbers    {:016x}", digest(&format!("{:?} {:?} {:?}", code.ints, code.floats, code.entrypoint)));
            eprintln!("  constants  {:016x}", digest(&format!("{:?}", code.constants)));
            return Ok(());
        }
        "strref" => {
            // which functions load a string holding the given text: `strref <text>`
            let needle = args.get(4).cloned().unwrap_or_default();
            let hits: std::collections::HashSet<usize> = code.strings.iter().enumerate()
                .filter(|(_, x)| x.contains(&needle)).map(|(i, _)| i).collect();
            // a string constant sits in a global whose initializer names the string
            let const_globals: std::collections::HashSet<usize> = code.constants.as_ref().map(|cs| cs.iter()
                .filter(|c| c.fields.iter().any(|f| hits.contains(f))).map(|c| c.global.0).collect()).unwrap_or_default();
            for f in &code.functions {
                for (oi, op) in f.ops.iter().enumerate() {
                    let hit = match op {
                        Opcode::String { ptr, .. } => hits.contains(&ptr.0),
                        Opcode::GetGlobal { global, .. } => const_globals.contains(&global.0),
                        _ => false,
                    };
                    if hit {
                        let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("");
                        eprintln!("  {pn}.{} findex={} op {oi}", s(&code, f.name), f.findex.0);
                    }
                }
            }
            return Ok(());
        }
        "intat" => {
            // the integers at the given places in the constant pool: `intat <n>...`
            for a in args.iter().skip(4) {
                if let Ok(i) = a.parse::<usize>() { eprintln!("  int {i}: {:?}", code.ints.get(i)); }
            }
            return Ok(());
        }
        "fielduse" => {
            // which functions read or write a field of the given name: `fielduse <field>`
            let needle = args.get(4).cloned().unwrap_or_default();
            let named = |t: usize, field: usize| -> bool {
                match &code.types[t] {
                    hlbc::types::Type::Virtual { fields } => fields.get(field).is_some_and(|x| s(&code, x.name) == needle),
                    other => other.get_type_obj().and_then(|o| o.fields.get(field)).is_some_and(|x| s(&code, x.name) == needle),
                }
            };
            for f in &code.functions {
                for (oi, op) in f.ops.iter().enumerate() {
                    let (hit, w) = match op {
                        Opcode::Field { obj, field, .. } => (named(f.regs[obj.0 as usize].0, field.0), "reads"),
                        Opcode::SetField { obj, field, .. } => (named(f.regs[obj.0 as usize].0, field.0), "writes"),
                        Opcode::GetThis { field, .. } => (named(f.regs[0].0, field.0), "reads"),
                        Opcode::SetThis { field, .. } => (named(f.regs[0].0, field.0), "writes"),
                        _ => (false, ""),
                    };
                    if hit {
                        let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("");
                        eprintln!("  {pn}.{} findex={} op {oi} {w}", s(&code, f.name), f.findex.0);
                    }
                }
            }
            return Ok(());
        }
        "fnat" => {
            // what answers to each given function index in THIS build, with its signature
            for a in args.iter().skip(4) {
                let Ok(i) = a.parse::<usize>() else { continue };
                if let Some(f) = code.functions.iter().find(|f| f.findex.0 == i) {
                    let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("");
                    eprintln!("  f{i}: {pn}::{}  {}", s(&code, f.name), describe_type(&code, &code.types[f.t.0]));
                } else if let Some(n) = code.natives.iter().find(|n| n.findex.0 == i) {
                    eprintln!("  f{i}: native {}@{}  {}", s(&code, n.lib), s(&code, n.name), describe_type(&code, &code.types[n.t.0]));
                } else {
                    eprintln!("  f{i}: nothing");
                }
            }
            return Ok(());
        }
        "typeat" => {
            // what sits at each given type index in THIS build
            for a in args.iter().skip(4) {
                let Ok(i) = a.trim_start_matches('t').parse::<usize>() else { continue };
                match code.types.get(i) {
                    Some(t) => eprintln!("  t{i}: {}", describe_type(&code, t)),
                    None => eprintln!("  t{i}: (past the end, {} types)", code.types.len()),
                }
            }
            return Ok(());
        }
        "newof" => {
            // find functions that `New` a register of the given type index, and print the
            // op right after (usually the constructor Call) — to locate a class constructor.
            let ti: usize = args.get(4).and_then(|s| s.strip_prefix('t').unwrap_or(s).parse().ok()).unwrap();
            eprintln!("functions with New of type t{ti}:");
            for f in &code.functions {
                for (i, op) in f.ops.iter().enumerate() {
                    if let Opcode::New { dst } = op {
                        if f.regs.get(dst.0 as usize).map(|t| t.0) == Some(ti) {
                            let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                            eprintln!("  fn {:6} {}::{}  @op{i}", f.findex.0, pn, s(&code, f.name));
                            for (k, nop) in f.ops.iter().enumerate().skip(i + 1).take(4) {
                                eprintln!("      op{k}: {nop:?}");
                            }
                        }
                    }
                }
            }
            return Ok(());
        }
        "protos" => {
            // dump a type's vtable protos IN ORDER (proto index = position), with findexes.
            let tname = args.get(4).cloned().unwrap();
            if let Some(ti) = find_type(&code, &tname) {
                if let Some(o) = code.types[ti].get_type_obj() {
                    for (i, p) in o.protos.iter().enumerate() {
                        eprintln!("  proto {i:3} -> findex {:6} {}", p.findex.0, s(&code, p.name));
                    }
                } else { eprintln!("  not an obj type: {tname}"); }
            } else { eprintln!("  type not found: {tname}"); }
            return Ok(());
        }
        "freaders" => {
            // list functions that have a Field read of <type>.<fieldidx> (obj reg typed as <type>).
            let tname = args.get(4).cloned().unwrap();
            let fidx_target: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap();
            let ti = match find_type(&code, &tname) { Some(t) => t, None => { eprintln!("type not found: {tname}"); return Ok(()); } };
            for f in &code.functions {
                // obj-based Field/SetField where the obj reg is the target type
                let obj_match = |op: &Opcode| matches!(op,
                    Opcode::Field { obj, field, .. } | Opcode::SetField { obj, field, .. }
                        if field.0 == fidx_target && f.regs.get(obj.0 as usize).map(|t| t.0) == Some(ti));
                // GetThis/SetThis operate on `this` (reg0) — count them when the fn's parent IS the type
                let parent_is_ti = f.parent.map(|rt| rt.0) == Some(ti);
                let this_match = |op: &Opcode| parent_is_ti && matches!(op,
                    Opcode::GetThis { field, .. } | Opcode::SetThis { field, .. } if field.0 == fidx_target);
                let writes = f.ops.iter().any(|op| matches!(op, Opcode::SetField { obj, field, .. } if field.0==fidx_target && f.regs.get(obj.0 as usize).map(|t| t.0)==Some(ti))
                    || (parent_is_ti && matches!(op, Opcode::SetThis { field, .. } if field.0==fidx_target)));
                if f.ops.iter().any(|op| obj_match(op) || this_match(op)) {
                    let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("?");
                    let kind = if writes { "W" } else { "R" };
                    eprintln!("  [{kind}] {:6} {}::{}", f.findex.0, pn, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "methods" => {
            // list every function whose parent type name contains <needle>
            let needle = args.get(4).cloned().unwrap();
            for f in &code.functions {
                let pn = f.parent.and_then(|rt| type_name_of(&code, rt)).unwrap_or("");
                if pn.contains(&needle) {
                    eprintln!("  {:6} {}::{}", f.findex.0, pn, s(&code, f.name));
                }
            }
            return Ok(());
        }
        "connect" => {
            // peptide <in> <out> connect <port> <token> [<char> [<stage> [<assist>]]]
            // The socket link + command dispatch (s/t/q/x/c/p) are ALWAYS installed.
            // Providing a CHARACTER triggers HEADLESS fast-boot: skip the Title/menus
            // (the launch screen does nothing) + filter the boot required-load to skip public:: base
            // content, and bake that char (+ optional stage/assist) as the launch default.
            // With NO character the game boots normally (title + full content load) and is
            // just a TCP link — headless does not trigger unless a character is given.
            let port: u16 = args.get(4).and_then(|s| s.parse().ok())
                .ok_or_else(|| anyhow::anyhow!("connect mode needs <port>"))?;
            let token = args.get(5).cloned().unwrap_or_default();
            let char_name = args.get(6).cloned();
            let stage_name = args.get(7).cloned();
            let assist_name = args.get(8).cloned();
            let headless = char_name.is_some();
            // install dir = parent of the boot file, used to build custom/<char>/<char>.fra
            let install_dir = std::path::Path::new(input).parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            // what the engine's own code already gets flagged for is not the patch's doing
            let before = check_ops(&code).len();
            connect_edit(&mut code, port, &token, headless, char_name, stage_name, assist_name, &install_dir)?;
            let after = check_ops(&code);
            if after.len() > before {
                for line in after.iter().take(20) { eprintln!("  {line}"); }
                anyhow::bail!("Error: the patch does not fit this Fraymakers build: {} op(s) would read or write a 
                    register of the wrong type, and the engine would stop as it starts. nothing was written",
                    after.len() - before);
            }
        }
        other => anyhow::bail!("unknown mode: {other}"),
    }

    // every loop the patch wrote gets the marker the engine expects at its head
    let marked = label_loop_heads(&mut code);
    if marked > 0 {
        eprintln!("loop heads: {marked} marked");
    }
    let mut w = BufWriter::new(File::create(output)?);
    code.serialize(&mut w)
        .map_err(|e| anyhow::anyhow!("serialize: {e:?}"))?;
    eprintln!("wrote {output} (mode={mode})");
    Ok(())
}

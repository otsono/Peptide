//! The patch's separate parts: telemetry, the console, events, overrides, script errors and the like,
//! each added to the build on its own.

use super::*;

/// MINIMAL engine-side crash diagnostic (the one fact `error.log` can't give us). The
/// match-stage crash is a null check on the stage resource the match's stage setup looked
/// up. The stack trace names the setup but NOT the id, so we insert before that check: if the
/// resource is null, emit `RESDIAG: … <stageId>` to the socket, then fall through to the (intentional)
/// crash. Everything downstream — capturing + formatting the enhanced log — is host-side
/// (`interpreter::interpret_crash`, the page's RESDIAG buffer). Op indices are asserted so
/// a Fraymakers layout change fails loudly instead of corrupting control flow.
pub(crate) fn inject_stage_diag(
    code: &mut Bytecode,
    g_sock: usize, out_field: usize, write_str: usize, flush: usize, str_add: usize, nl_g: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let diag_g = add_string_const(code,
        "RESDIAG: stage failed to load — Match.setupStage got null from getPXFResource for resource id: ");
    let setupstage_fx = require_fn(code, "setupStage", Some("pxf.core.Match"))?;
    let fi = function_index_by_findex(code, setupstage_fx)
        .ok_or_else(|| anyhow::anyhow!("Match.setupStage not found"))?;
    // the lookup's function index drifts between builds: resolve it by name and assert the
    // insertion point calls that.
    let getpxf_findex = require_fn(code, "getPXFResource", Some("pxf.io.$ResourceManager"))?;
    // Verify the op layout at the insertion point before touching it.
    match code.functions[fi].ops.get(73) {
        Some(Opcode::Call1 { dst, fun, .. }) if dst.0 == 15 && fun.0 == getpxf_findex => {}
        o => anyhow::bail!("setupStage op73 not getPXFResource->r15: {o:?}"),
    }
    match code.functions[fi].ops.get(74) {
        Some(Opcode::NullCheck { reg }) if reg.0 == 15 => {}
        o => anyhow::bail!("setupStage op74 not NullCheck r15: {o:?}"),
    }
    let base = add_regs(&mut code.functions[fi], &[sock_t, out_t, str_t, str_t, enc_t, 0]);
    let (r_sock, r_out, r_msg, r_nl, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let at = 74usize;
    let mut ins = vec![
        Opcode::JNotNull { reg: Reg(15), offset: 0 },                          // 0 -> op74 (stage ok)
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },           // 1
        Opcode::JNull { reg: r_sock, offset: 0 },                             // 2 -> op74 (not connected)
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },  // 3
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(diag_g) },           // 4
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: Reg(8) }, // 5  (+ stage id)
        Opcode::GetGlobal { dst: r_nl, global: RefGlobal(nl_g) },              // 6
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_nl }, // 7
        Opcode::Null { dst: r_null },                                          // 8
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 9
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },          // 10
    ];
    let n = ins.len() as i32; // 11 — original op74 lands at index at+n
    if let Opcode::JNotNull { offset, .. } = &mut ins[0] { *offset = n - 1; }       // -> op74
    if let Opcode::JNull   { offset, .. } = &mut ins[2] { *offset = n - 3; }        // -> op74
    let f = &mut code.functions[fi];
    // op66 JAlways spans the insertion (targets op131) -> +n.
    match &mut f.ops[66] { Opcode::JAlways { offset, .. } => *offset += n,
        o => anyhow::bail!("setupStage op66 not JAlways: {o:?}") }
    for (i, op) in ins.into_iter().enumerate() { f.ops.insert(at + i, op); }
    if let Some(dbg) = f.debug_info.as_mut() {
        let fill = dbg.get(at).copied().unwrap_or((0, 0));
        for _ in 0..(n as usize) { dbg.insert(at, fill); }
    }
    if let Some(assigns) = f.assigns.as_mut() {
        for (_nm, pos) in assigns.iter_mut() { if *pos >= at { *pos += n as usize; } }
    }
    eprintln!("connect_edit: Match.setupStage stage-id crash diagnostic installed");
    Ok(())
}

/// DIAG: prepend a one-line socket marker to the ENTRY of `findex` (emits `<marker>` once per
/// call). Used to pinpoint where the multi-char launch chain blocks: whichever marker is the LAST
/// to fire (with no successor) is the hang site. Front insertion is jump-safe (insert_ops_front).
#[allow(clippy::too_many_arguments)]
pub(crate) fn inject_entry_marker(
    code: &mut Bytecode, findex: usize, marker: &str,
    g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal, Reg};
    let marker_g = add_string_const(code, marker);
    let fi = function_index_by_findex(code, findex)
        .ok_or_else(|| anyhow::anyhow!("findex {findex} not found for entry marker {marker:?}"))?;
    let base = add_regs(&mut code.functions[fi], &[sock_t, out_t, str_t, enc_t, 0]);
    let (r_sock, r_out, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4));
    let m = vec![
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },          // 0
        Opcode::JNull { reg: r_sock, offset: 5 },                             // 1 -> op7 (skip marker)
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) }, // 2
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(marker_g) },         // 3
        Opcode::Null { dst: r_null },                                          // 4
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 5
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },          // 6
    ];
    insert_ops_front(&mut code.functions[fi], m);
    eprintln!("connect_edit: entry marker {marker:?} installed on findex {findex}");
    Ok(())
}

/// Hook the exit of a character's `toState` so every COMPLETED state transition
/// emits "ANIM:<stateName>\n" to the harness socket. Inserted before the function's final
/// Ret, so it runs on the success path (state set) — guard early-returns (rejected
/// transitions) don't reach it, which is correct (no change to report). reg0 = the Character.
pub(crate) fn inject_anim_telemetry(
    code: &mut Bytecode, to_state: usize, g_sock: usize, out_field: usize, write_str: usize,
    flush: usize, get_state_name: usize, str_add: usize, anim_prefix_g: usize, nl_g: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let fidx = function_index_by_findex(code, to_state)
        .ok_or_else(|| anyhow::anyhow!("Character.toState@{to_state} not found"))?;
    let f = &mut code.functions[fidx];
    let base = add_regs(f, &[sock_t, out_t, str_t, str_t, enc_t, ty::void()]);
    let (r_sock, r_out, r_name, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let mut ops = vec![
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },          // 0
        Opcode::JNull { reg: r_sock, offset: 0 },                              // 1 -> skip (not connected)
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) }, // 2
        Opcode::Call1 { dst: r_name, fun: RefFun(get_state_name), arg0: Reg(0) }, // 3 (reg0 = char)
        Opcode::JNull { reg: r_name, offset: 0 },                              // 4 -> skip
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(anim_prefix_g) },     // 5
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 6
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) },             // 7 (reuse r_name for "\n")
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 8
        Opcode::Null { dst: r_null },                                          // 9
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 10
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },         // 11
    ];
    let skip = ops.len() as i32; // 12 — falls through to the function's Ret
    if let Opcode::JNull { offset, .. } = &mut ops[1] { *offset = skip - 1 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[4] { *offset = skip - 4 - 1; }
    insert_ops_end(f, ops);
    eprintln!("connect_edit: anim telemetry hooked into Character.toState@{to_state}");
    Ok(())
}

/// Append PER-FRAME `FRAME:<stateName>` telemetry to the character's per-frame input update.
///
/// The Fraymakers half of the timing-parity pair. SSF2 gets the same treatment from
/// `abc_inject::inject_frame_recorder` (an ENTER_FRAME handler pushing FRAME: over its
/// link socket); this is the HashLink equivalent, so both engines report frames the same
/// way and the host can run-length-encode either stream into "<anim> xN".
///
/// Why per-frame rather than reusing the `ANIM:` hook on `toState`: that one is
/// event-driven and fires on a state CHANGE, which tells you the order of moves but not how
/// long each one lasted. Frame COUNT is the whole question — the converter's timing model is
/// a 30→60fps doubling, and confirming it needs the number of frames a move actually
/// occupied in each engine.
///
/// Why not poll from the host instead: polling races the move. A short attack lasts a few
/// hundred milliseconds, the same order as the round trip between sending the input and
/// starting to watch, so the watcher can arrive after it's over — measured on SSF2, where a
/// concurrent poll saw only `stand` in a window where the engine recorded a 7-frame attack.
///
/// the input update runs on EVERY character each frame, so this is gated to one player by
/// team (the same gate `inject_input_override` uses, and the same default) — otherwise a
/// 4-player match would emit four interleaved streams.
#[allow(clippy::too_many_arguments)]
pub(crate) fn inject_frame_telemetry(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize,
    flush: usize, get_state_name: usize, str_add: usize, frame_prefix_g: usize, nl_g: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
    char_anim_f: usize, anim_name_f: usize, anim_t: usize, bar_g: usize,
    entity_getx: usize, entity_gety: usize, anim_cur_f: usize, std_string: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt};
    let upd = require_fn(code, "updateGameInput", Some("pxf.entity.Character"))?;
    let getteam = require_fn(code, "getTeam", Some("pxf.entity.Character"))?;
    let team = std::env::var("PEPTIDE_INPUT_TEAM").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let team_c = add_int(code, team);
    let fidx = function_index_by_findex(code, upd)
        .ok_or_else(|| anyhow::anyhow!("Character.updateGameInput@{upd} not found"))?;
    let f = &mut code.functions[fidx];
    // 6 = Float, 9 = Dynamic: POSITION rides the same line as the animation, so a frame's
    // telemetry carries where the entity was as well as what it was playing. SSF2's recorder
    // already reports `<label>|<frame>|<x>|<y>`; without the same here, per-frame displacement
    // can only be measured on one engine, and the speed/scale multipliers can't be derived from
    // observation at all -- which is what pushed measurement back onto wall-clock polling.
    let base = add_regs(f, &[ty::int(), ty::int(), sock_t, out_t, str_t, str_t, enc_t, ty::void(), anim_t, str_t, ty::float(), ty::dynamic(), str_t, ty::int()]);
    let (r_team, r_zero, r_sock, r_out, r_name, r_msg, r_null, r_ret, r_anim, r_aname) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4),
         Reg(base + 5), Reg(base + 6), Reg(base + 7), Reg(base + 8), Reg(base + 9));
    let (r_f, r_dyn, r_num, r_i) = (Reg(base + 10), Reg(base + 11), Reg(base + 12), Reg(base + 13));
    let mut ops = vec![
        Opcode::Call1 { dst: r_team, fun: RefFun(getteam), arg0: Reg(0) },      // 0
        Opcode::Int { dst: r_zero, ptr: RefInt(team_c) },                       // 1
        Opcode::JEq { a: r_team, b: r_zero, offset: 1 },                        // 2 -> run
        Opcode::JAlways { offset: 0 },                                          // 3 -> end
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },           // 4
        Opcode::JNull { reg: r_sock, offset: 0 },                               // 5 -> end
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },  // 6
        // ANIMATION name first — that's the unit SSF2's frame LABEL corresponds to.
        // A Fraymakers STATE spans several animations (one SSF2 "Jab" timeline splits
        // into jab1/jab2/jab3 by internal FrameLabel; see AGENT_CONTEXT "animations" and
        // src/anim_splitter.rs), so keying frames on the state would count a whole chain
        // as one run and could never line up with SSF2's per-label counts.
        Opcode::Field { dst: r_anim, obj: Reg(0), field: RefField(char_anim_f) },// 7
        Opcode::JNull { reg: r_anim, offset: 0 },                               // 8 -> end
        Opcode::Field { dst: r_aname, obj: r_anim, field: RefField(anim_name_f) },// 9
        Opcode::JNull { reg: r_aname, offset: 0 },                              // 10 -> end
        Opcode::Call1 { dst: r_name, fun: RefFun(get_state_name), arg0: Reg(0) },// 11
        Opcode::JNull { reg: r_name, offset: 0 },                               // 12 -> end
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(frame_prefix_g) },    // 13
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_aname }, // 14
        Opcode::GetGlobal { dst: r_aname, global: RefGlobal(bar_g) },           // 15
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_aname }, // 16
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 17
        // |<x>|<y> — the same fields SSF2's recorder emits, so both streams are diffable
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(bar_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name },
        Opcode::Call1 { dst: r_f, fun: RefFun(entity_getx), arg0: Reg(0) },
        Opcode::ToDyn { dst: r_dyn, src: r_f },
        Opcode::Call1 { dst: r_num, fun: RefFun(std_string), arg0: r_dyn },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_num },
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(bar_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name },
        Opcode::Call1 { dst: r_f, fun: RefFun(entity_gety), arg0: Reg(0) },
        Opcode::ToDyn { dst: r_dyn, src: r_f },
        Opcode::Call1 { dst: r_num, fun: RefFun(std_string), arg0: r_dyn },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_num },
        // |<frame>: the animation frame the fighter is on, the SSF2 record's second column,
        // so a move's label jumps line up across engines and not only its run lengths
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(bar_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name },
        Opcode::Field { dst: r_i, obj: r_anim, field: RefField(anim_cur_f) },
        Opcode::ToDyn { dst: r_dyn, src: r_i },
        Opcode::Call1 { dst: r_num, fun: RefFun(std_string), arg0: r_dyn },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_num },
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) },             // 18
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 19
        Opcode::Null { dst: r_null },                                           // 20
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 21
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },          // 22
    ];
    let end = ops.len() as i32;
    if let Opcode::JAlways { offset } = &mut ops[3] { *offset = end - 3 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[5] { *offset = end - 5 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[8] { *offset = end - 8 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[10] { *offset = end - 10 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[12] { *offset = end - 12 - 1; }
    insert_ops_end(f, ops);
    eprintln!("connect_edit: per-frame FRAME: telemetry hooked into Character.updateGameInput@{upd} (team {team})");
    Ok(())
}

/// Filter the boot's required-resource queue so it skips `public::` resources (base-character
/// renders, the bulk of the slow second load): a resource whose id starts with "public::" is
/// not queued. All build-specific op indices are asserted before patching so a layout change
/// fails loudly instead of silently corrupting control flow (the layout is in
/// docs/ENGINE_INTERNALS.local.md).
pub(crate) fn inject_required_filter(code: &mut Bytecode, keep: &[String]) -> anyhow::Result<()> {
    use hlbc::types::{RefFun, RefGlobal, RefInt};
    let getfqid = require_fn(code, "getFullyQualifiedResourceId", Some("pxf.io.AbstractResource"))?;
    let indexof = require_fn(code, "indexOf", Some("String"))?;
    // 3rd arg (startIndex: Null<Int>) type of String.indexOf
    let startidx_t = {
        let ci = function_index_by_findex(code, indexof)
            .ok_or_else(|| anyhow::anyhow!("indexOf fn missing"))?;
        code.types[code.functions[ci].t.0].get_type_fun()
            .and_then(|tf| tf.args.get(2)).map(|a| a.0)
            .ok_or_else(|| anyhow::anyhow!("indexOf startIndex arg type missing"))?
    };
    let pub_g = add_string_const(code, "public::");
    let zero_c = add_int(code, 0);
    let qrr_findex = require_fn(code, "queueRequiredResources", Some("pxf.io.$ResourceManager"))?;
    let qfi = function_index_by_findex(code, qrr_findex)
        .ok_or_else(|| anyhow::anyhow!("queueRequiredResources not found"))?;
    // scratch regs: r_str(String), r_null(startidx_t), r_idx(Int), r_zero(Int)
    let base = add_regs(&mut code.functions[qfi], &[13, startidx_t, 3, 3]);
    let (r_str, r_null, r_idx, r_zero) = (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3));
    // SKIP if the fqid starts with "public::" (jump to loop-tail). The match's stage/assist
    // are ALSO public:: but the `s` handler loads them on demand, so we can skip the
    // entire public:: namespace generically here — no
    // hardcoded resource names. The char is private:: (loaded by the self-bootstrap).
    // ONE public:: resource may be spared: the base-roster fighter the launch actually names.
    // Without this a base fighter has to give up the whole filter -- the boot then loads every
    // built-in character's renders to get the one it wants, which is the slow boot back again.
    let keep_g: Vec<usize> = keep.iter().map(|k| add_string_const(code, k)).collect();
    let mut filt = vec![
        Opcode::Call1 { dst: Reg(13), fun: RefFun(getfqid), arg0: Reg(9) },                          // 22: fqid (reg9 = loop resource)
    ];
    for (i, &kg) in keep_g.iter().enumerate() {
        // starts with a kept id -> jump PAST the rest of the kept checks and the public:: skip,
        // so it is queued as normal
        let past = (keep_g.len() - 1 - i) as i32 * 5 + 5;
        filt.extend([
            Opcode::GetGlobal { dst: r_str, global: RefGlobal(kg) },
            Opcode::Null { dst: r_null },
            Opcode::Call3 { dst: r_idx, fun: RefFun(indexof), arg0: Reg(13), arg1: r_str, arg2: r_null },
            Opcode::Int { dst: r_zero, ptr: RefInt(zero_c) },
            Opcode::JEq { a: r_idx, b: r_zero, offset: past },
        ]);
    }
    filt.extend([
        Opcode::GetGlobal { dst: r_str, global: RefGlobal(pub_g) },                                   // 23
        Opcode::Null { dst: r_null },                                                                 // 24
        Opcode::Call3 { dst: r_idx, fun: RefFun(indexof), arg0: Reg(13), arg1: r_str, arg2: r_null }, // 25
        Opcode::Int { dst: r_zero, ptr: RefInt(zero_c) },                                             // 26
        Opcode::JEq { a: r_idx, b: r_zero, offset: 99 },                                              // 27: indexOf==0 (starts public::) -> loop-tail(127)
    ]);
    let n = filt.len() as i32;
    let f = &mut code.functions[qfi];
    // Assert + adjust the three jumps that span the insertion point (op22).
    match &mut f.ops[6]   { Opcode::JSGte  { offset, .. } => *offset += n, o => anyhow::bail!("qrr op6 not JSGte: {o:?}") }
    match &mut f.ops[21]  { Opcode::JFalse { offset, .. } => *offset += n, o => anyhow::bail!("qrr op21 not JFalse: {o:?}") }
    match &mut f.ops[121] { Opcode::JAlways{ offset, .. } => *offset -= n, o => anyhow::bail!("qrr op121 not JAlways: {o:?}") }
    let at = 22usize;
    for (i, op) in filt.into_iter().enumerate() { f.ops.insert(at + i, op); }
    if let Some(dbg) = f.debug_info.as_mut() {
        let fill = dbg.get(at).copied().unwrap_or((0, 0));
        for _ in 0..(n as usize) { dbg.insert(at, fill); }
    }
    if let Some(assigns) = f.assigns.as_mut() {
        for (_nm, pos) in assigns.iter_mut() { if *pos >= at { *pos += n as usize; } }
    }
    eprintln!("inject_required_filter: queueRequiredResources@18234 — skip public:: in boot load");
    Ok(())
}

/// Put each block in front of the op at its index (indices of the function as it is now), and
/// move every jump so it still lands where it did: a jump to an op that gained a block lands on
/// the block, so a jump to a return runs what was put in front of that return.
pub(crate) fn insert_blocks(f: &mut hlbc::types::Function, mut blocks: Vec<(usize, Vec<Opcode>)>) {
    blocks.sort_by_key(|(at, _)| *at);
    let n = f.ops.len();
    // where each old index starts in the new stream (its block first), one past the end included
    let mut starts = vec![0usize; n + 1];
    let mut added = 0usize;
    let mut bi = 0;
    for (i, start) in starts.iter_mut().enumerate() {
        *start = i + added;
        while bi < blocks.len() && blocks[bi].0 == i {
            added += blocks[bi].1.len();
            bi += 1;
        }
    }
    // an old op itself sits after its block
    let own = |i: usize| -> usize {
        let before: usize = blocks.iter().filter(|(at, _)| *at <= i).map(|(_, b)| b.len()).sum();
        i + before
    };
    for (j, op) in f.ops.iter_mut().enumerate() {
        let fix = |offset: &mut i32| {
            let target = (j as i32 + 1 + *offset) as usize;
            *offset = starts[target.min(n)] as i32 - own(j) as i32 - 1;
        };
        match op {
            Opcode::JTrue { offset, .. } | Opcode::JFalse { offset, .. } | Opcode::JNull { offset, .. }
            | Opcode::JNotNull { offset, .. } | Opcode::JSLt { offset, .. } | Opcode::JSGte { offset, .. }
            | Opcode::JSGt { offset, .. } | Opcode::JSLte { offset, .. } | Opcode::JULt { offset, .. }
            | Opcode::JUGte { offset, .. } | Opcode::JNotLt { offset, .. } | Opcode::JNotGte { offset, .. }
            | Opcode::JEq { offset, .. } | Opcode::JNotEq { offset, .. } | Opcode::JAlways { offset }
            | Opcode::Trap { offset, .. } => fix(offset),
            Opcode::Switch { offsets, end, .. } => {
                for o in offsets.iter_mut() { fix(o); }
                fix(end);
            }
            _ => {}
        }
    }
    let old = std::mem::take(&mut f.ops);
    let dbg_old = f.debug_info.take();
    let mut dbg_new = dbg_old.as_ref().map(|_| Vec::new());
    let mut it = blocks.into_iter().peekable();
    for (i, op) in old.into_iter().enumerate() {
        let d = dbg_old.as_ref().and_then(|d| d.get(i).copied()).unwrap_or((0, 0));
        while it.peek().is_some_and(|(at, _)| *at == i) {
            let (_, block) = it.next().unwrap();
            if let Some(dn) = dbg_new.as_mut() { dn.extend(std::iter::repeat_n(d, block.len())); }
            f.ops.extend(block);
        }
        if let Some(dn) = dbg_new.as_mut() { dn.push(d); }
        f.ops.push(op);
    }
    f.debug_info = dbg_new;
    if let Some(assigns) = f.assigns.as_mut() {
        for (_n, pos) in assigns.iter_mut() {
            *pos = starts[(*pos).min(n)];
        }
    }
}

/// The hook points `hooks.jsonc` lists for this engine: at each, one call hands the hook's name,
/// the object and the function's first arguments to the script function `__emit`. A hook point
/// only calls it while some script listens to that hook: commands.hsx keeps the names listened
/// to in `__listening`, as `|NAME|NAME|`. With no interpreter yet, or nobody listening to this
/// hook, a hook point is a lookup, a search of that short text and a jump. A script that throws is caught
/// here, so a listener cannot take the game down with it.
pub(crate) fn inject_hooks(code: &mut Bytecode, g_interp: usize) -> anyhow::Result<(usize, Vec<String>)> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt};
    let rows = injections::hook_rows("fraymakers").map_err(|e| anyhow::anyhow!("{e}"))?;
    let (t_dyn, t_interp) = (ty::dynamic(), ty::interp());
    let (vars_f, vars_t) = field_and_type(code, "hscript.Interp", "variables")?;
    let vars_get = require_fn(code, "get", Some("haxe.ds.StringMap"))?;
    let emit_name = RefGlobal(add_string_const(code, "__emit"));
    let listening_name = RefGlobal(add_string_const(code, "__listening"));
    let index_of = require_fn(code, "indexOf", Some("String"))?;
    // indexOf's last argument, where to start, is an Int that may be null
    let maybe_int = function_index_by_findex(code, index_of)
        .and_then(|fi| code.types[code.functions[fi].t.0].get_type_fun().and_then(|tf| tf.args.get(2)).map(|a| a.0))
        .ok_or_else(|| anyhow::anyhow!("String.indexOf has no start argument"))?;
    let zero_i = add_int(code, 0);
    let mut placed = 0;
    let mut missing = Vec::new();
    for row in &rows {
        let s = |k: &str| row.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let (name, class, func, at) = (s("name"), s("in"), s("fn"), s("at"));
        let nargs = row.get("args").and_then(|v| v.as_u64()).unwrap_or(0).min(2) as usize;
        // a row that fits no function of this build is left out and said so: the others stand
        let Some((fx, fi)) = find_fn(code, func, Some(class)).and_then(|fx| function_index_by_findex(code, fx).map(|fi| (fx, fi))) else {
            eprintln!("inject_hooks: no {class}.{func} for \"{name}\"");
            missing.push(format!("the event {name} is not on this build of the game: nothing will hear it"));
            continue;
        };
        let have = fn_sig(code, fx).map(|s| s.args.len()).unwrap_or(1);
        let hook_name = RefGlobal(add_string_const(code, name));
        let hook_needle = RefGlobal(add_string_const(code, &format!("|{name}|")));
        let plain: Vec<bool> = code.functions[fi].regs.iter().take(3).map(|r| {
            use hlbc::types::Type;
            matches!(code.types[r.0], Type::UI8 | Type::UI16 | Type::I32 | Type::I64 | Type::F32 | Type::F64 | Type::Bool)
        }).chain(std::iter::repeat(false)).take(3).collect();
        // one block per place the hook fires: the start, or every point the function returns from
        let rets: Vec<Option<(usize, Reg)>> = if at == "end" {
            code.functions[fi].ops.iter().enumerate().filter_map(|(i, op)| match op {
                Opcode::Ret { ret } => Some(Some((i, *ret))),
                _ => None,
            }).collect()
        } else {
            vec![None]
        };
        let mut blocks: Vec<(usize, Vec<Opcode>)> = Vec::new();
        for place in &rets {
            let void_ret = place.is_some_and(|(_, r)| code.functions[fi].regs[r.0 as usize].0 == ty::void());
            let ret_plain = place.is_some_and(|(_, r)| {
                use hlbc::types::Type;
                matches!(code.types[code.functions[fi].regs[r.0 as usize].0], Type::UI8 | Type::UI16 | Type::I32 | Type::I64 | Type::F32 | Type::F64 | Type::Bool)
            });
            let ret_string = place.is_some_and(|(_, r)| code.functions[fi].regs[r.0 as usize].0 == ty::string());
            let f = &mut code.functions[fi];
            let mut a = Asm::new(f.regs.len() as u32);
            let (interp, vars, key, emit, exc, out) = (a.reg(t_interp), a.reg(vars_t), a.reg(ty::string()), a.reg(t_dyn),
                a.reg(t_dyn), a.reg(t_dyn));
            let args: Vec<Reg> = (0..3).map(|_| a.reg(t_dyn)).collect();
            let (listening, from, at, zero) = (a.reg(ty::string()), a.reg(maybe_int), a.reg(ty::int()), a.reg(ty::int()));
            let (skip, caught) = (a.label(), a.label());
            a.op(Opcode::GetGlobal { dst: interp, global: RefGlobal(g_interp) });
            a.jnull(interp, skip);
            a.op(Opcode::Field { dst: vars, obj: interp, field: RefField(vars_f) });
            a.jnull(vars, skip);
            // is anyone listening to this hook: "|NAME|" in __listening
            a.op(Opcode::GetGlobal { dst: key, global: listening_name });
            a.op(Opcode::Call2 { dst: emit, fun: RefFun(vars_get), arg0: vars, arg1: key });
            a.jnull(emit, skip);
            a.op(Opcode::SafeCast { dst: listening, src: emit });
            a.op(Opcode::GetGlobal { dst: key, global: hook_needle });
            a.op(Opcode::Null { dst: from });
            a.op(Opcode::Call3 { dst: at, fun: RefFun(index_of), arg0: listening, arg1: key, arg2: from });
            a.op(Opcode::Int { dst: zero, ptr: RefInt(zero_i) });
            a.jslt(at, zero, skip);
            a.op(Opcode::GetGlobal { dst: key, global: emit_name });
            a.op(Opcode::Call2 { dst: emit, fun: RefFun(vars_get), arg0: vars, arg1: key });
            a.jnull(emit, skip);
            a.op(Opcode::GetGlobal { dst: key, global: hook_name });
            // a string goes as it is: boxed again it would no longer equal the name a script gave
            let mut passed = vec![key];
            for (i, r) in args.iter().enumerate() {
                if i <= nargs && i < have {
                    if f.regs[i].0 == ty::string() {
                        passed.push(Reg(i as u32));
                        continue;
                    }
                    // a number or a flag is boxed; an object goes as the object it is (boxed, a
                    // script would see it as the declared class, with none of what its own adds)
                    if plain[i] {
                        a.op(Opcode::ToDyn { dst: *r, src: Reg(i as u32) });
                    } else {
                        a.op(Opcode::UnsafeCast { dst: *r, src: Reg(i as u32) });
                    }
                } else if let (true, Some((_, ret)), false) = (i == 2 || i == nargs + 1, place, void_ret) {
                    // an end hook's next place carries what the function is giving back
                    if i != nargs + 1 {
                        a.op(Opcode::Null { dst: *r });
                    } else if ret_string {
                        passed.push(*ret);
                        continue;
                    } else if ret_plain {
                        a.op(Opcode::ToDyn { dst: *r, src: *ret });
                    } else {
                        a.op(Opcode::UnsafeCast { dst: *r, src: *ret });
                    }
                } else {
                    a.op(Opcode::Null { dst: *r });
                }
                passed.push(*r);
            }
            a.trap(exc, caught);
            a.op(Opcode::CallClosure { dst: out, fun: emit, args: passed });
            a.op(Opcode::EndTrap { exc });
            a.place(caught);
            a.place(skip);
            let (ops, regs) = a.finish();
            add_regs(f, &regs);
            blocks.push((place.map(|(i, _)| i).unwrap_or(0), ops));
        }
        insert_blocks(&mut code.functions[fi], blocks);
        placed += 1;
    }
    Ok((placed, missing))
}

/// The override points this launch's injections ask for (`injections/overrides.rs`). Each
/// overridden function gets:
///
/// - a copy of itself as the game wrote it, which is what `super` runs. It is a function of its
///   own, so running it needs no flag and passes no override point.
/// - an override point at its top: the script's function is called in the game function's place,
///   handed the object, that copy bound to the object, and the arguments, and what it gives back
///   is what the game function gives back.
///
/// A class's static side is a type of its own, named with a `$` before the short name.
pub(crate) fn statics_name(class: &str) -> String {
    match class.rsplit_once('.') {
        Some((package, short)) => format!("{package}.${short}"),
        None => format!("${class}"),
    }
}

/// The type a member of type `t` gives, following one step of a wrapper's path: a member read
/// (a field, or what its getter gives back) or a function called. `None` is "something, but
/// not a class whose members can be checked from here".
pub(crate) fn step_type(code: &Bytecode, t: usize, step: &injections::wrappers::PathStep) -> Result<Option<usize>, String> {
    let class_of = |t: usize| code.types[t].get_type_obj().is_some().then_some(t);
    // a function of this class or one it extends
    let function = |name: &str| {
        let mut at = Some(t);
        while let Some(ti) = at {
            let class = code.types[ti].get_type_obj()?;
            if let Some(fx) = find_fn(code, name, Some(s(code, class.name))) {
                return Some(fx);
            }
            at = class.super_.map(|parent| parent.0);
        }
        None
    };
    if step.is_call {
        let fx = function(step.member).ok_or_else(|| format!("nothing called {}()", step.member))?;
        return Ok(fn_ret_type(code, fx).ok().and_then(class_of));
    }
    if let Some(field) = find_field(code, t, step.member) {
        let held = code.types[t].get_type_obj().and_then(|class| class.fields.get(field)).map(|f| f.t.0);
        return Ok(held.and_then(class_of));
    }
    let getter = function(&format!("get_{}", step.member)).ok_or_else(|| format!("no member {}", step.member))?;
    Ok(fn_ret_type(code, getter).ok().and_then(class_of))
}

/// Whether each wrapper's path is in this build of the game: its name, and why not if not.
pub(crate) fn wrappers_fit(code: &Bytecode) -> Vec<(&'static str, Result<(), String>)> {
    injections::wrappers::paths("fraymakers").into_iter().map(|(name, class, steps)| {
        let walked = (|| {
            let mut at = Some(find_type(code, &statics_name(class)).ok_or_else(|| format!("no class {class}"))?);
            for step in &steps {
                // past something that is not a class there is nothing more to check
                let Some(t) = at else { break };
                at = step_type(code, t, step).map_err(|why| format!("{why} on the way from {class}"))?;
            }
            Ok(())
        })();
        (name, walked)
    }).collect()
}

/// The part of `doctor` that is about injections: whether this build of the game still has a
/// place for every event, every wrapper and every native part. Nothing here stops Peptide
/// working; each line that fails is something an injection would find missing, and is what to
/// look at after a game update.
pub(crate) fn report_injection_fit(code: &Bytecode, game_file: &str) -> anyhow::Result<()> {
    ty::resolve(code)?;
    let line = |fits: bool, what: &str, why: &str| {
        let mark = if fits { "ok     " } else { "MISSING" };
        let reason = if why.is_empty() { String::new() } else { format!(" ({why})") };
        eprintln!("  {mark}  {what}{reason}");
    };
    eprintln!("\ninjections on this build of the game:");
    let mut missing = 0;
    // (whether each event of `hooks.jsonc` has its place in this build of the game)
    for row in injections::hook_rows("fraymakers").unwrap_or_default() {
        let text = |key: &str| row.get(key).and_then(|v| v.as_str()).unwrap_or("");
        let fits = find_fn(code, text("fn"), Some(text("in"))).is_some();
        line(fits, &format!("event {}", text("name")), "");
        missing += usize::from(!fits);
    }
    for (name, fit) in wrappers_fit(code) {
        line(fit.is_ok(), &format!("Peptide.{name}()"), fit.as_ref().err().map(String::as_str).unwrap_or(""));
        missing += usize::from(fit.is_err());
    }
    // a native part is tried on a copy of the game read afresh, and thrown away
    type Part = fn(&mut Bytecode) -> anyhow::Result<()>;
    let objects: Part = |scratch| {
        // the patch reads a counter the rest of Peptide's patch would have made
        scratch.globals.push(hlbc::types::RefType(ty::int()));
        inject_smooth_motion(scratch, scratch.globals.len() - 1, 0)
    };
    let parts: [(&str, Part); 9] = [
        (injections::native_parts::NO_MATCHMAKING, inject_no_matchmaking),
        (injections::native_parts::ROLLBACK_AUDIO, inject_rollback_audio),
        (injections::native_parts::ROLLBACK_IMPROVEMENTS, inject_rollback_improvements),
        (injections::native_parts::ROLLBACK_RESEND, |scratch| inject_rollback_resend_part(scratch).map(|_| ())),
        (injections::native_parts::ROLLBACK_ACKS, |scratch| inject_rollback_acks(scratch, None)),
        (injections::native_parts::ROLLBACK_TIME_SYNC, inject_rollback_time_sync),
        (injections::native_parts::DRAW_OBJECTS_BETWEEN_TICKS, objects),
        (injections::native_parts::FPS_LIMITER_FIX, inject_fps_limiter_fix),
        (injections::native_parts::MORE_HSCRIPT_ERRORS, inject_more_hscript_errors),
    ];
    for (name, apply) in parts {
        let mut reader = std::io::BufReader::new(std::fs::File::open(game_file)?);
        let mut scratch = Bytecode::deserialize(&mut reader).map_err(|e| anyhow::anyhow!("deserialize: {e:?}"))?;
        let fit = apply(&mut scratch);
        line(fit.is_ok(), &format!("native part {name}"), &fit.as_ref().err().map(|e| e.to_string()).unwrap_or_default());
        missing += usize::from(fit.is_err());
    }
    if missing == 0 {
        eprintln!("doctor: everything an injection can use is on this build");
    } else {
        eprintln!("doctor: {missing} thing(s) an injection can use are not on this build (see MISSING above)");
    }
    Ok(())
}

/// Where an override of this launch fits the game: its function, or why it has none.
pub(crate) fn override_place(code: &Bytecode, wanted: &injections::Override) -> Result<(usize, usize), String> {
    let (class, func) = (wanted.class.as_str(), wanted.function.as_str());
    // a copy made for an earlier override has the same name and class: the game's own is first
    let found = find_fn(code, func, Some(class)).and_then(|fx| function_index_by_findex(code, fx).map(|fi| (fx, fi)));
    let (fx, fi) = found.ok_or_else(|| format!("override: this game has no {class}.{func}"))?;
    let taken = fn_sig(code, fx).map(|sig| sig.args.len()).unwrap_or(0);
    if taken == 0 || taken > injections::MOST_ARGS + 1 {
        return Err(format!("override: {class}.{func} is not a method of at most {} arguments", injections::MOST_ARGS));
    }
    // `super` hands the game's function what the script names, so the counts have to agree
    if wanted.args.len() != taken - 1 {
        return Err(format!("override: {class}.{func} takes {} argument(s), the script names {}", taken - 1, wanted.args.len()));
    }
    Ok((fx, fi))
}

/// Why each override this launch asks for was left out, if any was.
pub(crate) fn override_problems(code: &Bytecode) -> Vec<String> {
    injections::overrides("fraymakers").iter().filter_map(|wanted| override_place(code, wanted).err()).collect()
}

pub(crate) fn inject_overrides(code: &mut Bytecode, g_interp: usize) -> anyhow::Result<usize> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefType, Type};
    let (t_dyn, t_interp) = (ty::dynamic(), ty::interp());
    let (vars_f, vars_t) = field_and_type(code, "hscript.Interp", "variables")?;
    let vars_get = require_fn(code, "get", Some("haxe.ds.StringMap"))?;
    let is_plain = |code: &Bytecode, t: usize| {
        matches!(code.types[t], Type::UI8 | Type::UI16 | Type::I32 | Type::I64 | Type::F32 | Type::F64 | Type::Bool)
    };
    let mut placed = 0;
    for wanted in injections::overrides("fraymakers") {
        // one that fits no function of this build is left out and said so (override_problems)
        let Ok((fx, fi)) = override_place(code, &wanted) else { continue };
        let sig = fn_sig(code, fx)?;
        let (taken, ret_t) = (sig.args.len(), sig.ret.0);
        let arg_plain: Vec<bool> = code.functions[fi].regs.iter().take(taken).map(|r| is_plain(code, r.0)).collect();
        let ret_plain = is_plain(code, ret_t);

        // the game's own function, kept whole under a number of its own
        let own = RefFun(code.functions.len() + code.natives.len());
        let mut copy = code.functions[fi].clone();
        copy.findex = own;
        code.functions.push(copy);

        let key_name = RefGlobal(add_string_const(code, &wanted.key()));
        let new_global = |code: &mut Bytecode, t: usize| {
            code.globals.push(RefType(t));
            RefGlobal(code.globals.len() - 1)
        };
        let (g_script, g_from) = (new_global(code, t_dyn), new_global(code, t_interp));

        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (interp, from, vars, key, script) = (a.reg(t_interp), a.reg(t_interp), a.reg(vars_t), a.reg(ty::string()), a.reg(t_dyn));
        let (original, exc, out, given) = (a.reg(t_dyn), a.reg(t_dyn), a.reg(t_dyn), a.reg(ret_t));
        let handed: Vec<Reg> = (0..taken).map(|_| a.reg(t_dyn)).collect();
        let (skip, caught, look_up, have) = (a.label(), a.label(), a.label(), a.label());

        // the script's function: the one kept from last time, if the interpreter is the same one
        a.op(Opcode::GetGlobal { dst: interp, global: RefGlobal(g_interp) });
        a.jnull(interp, skip);
        a.op(Opcode::GetGlobal { dst: from, global: g_from });
        a.jnoteq(interp, from, look_up);
        a.op(Opcode::GetGlobal { dst: script, global: g_script });
        a.jnotnull(script, have);
        a.place(look_up);
        a.op(Opcode::Field { dst: vars, obj: interp, field: RefField(vars_f) });
        a.jnull(vars, skip);
        a.op(Opcode::GetGlobal { dst: key, global: key_name });
        a.op(Opcode::Call2 { dst: script, fun: RefFun(vars_get), arg0: vars, arg1: key });
        a.jnull(script, skip);
        a.op(Opcode::SetGlobal { global: g_script, src: script });
        a.op(Opcode::SetGlobal { global: g_from, src: interp });
        a.place(have);

        // the object and the arguments, as a script holds them (see inject_hooks)
        for (i, r) in handed.iter().enumerate() {
            if arg_plain[i] {
                a.op(Opcode::ToDyn { dst: *r, src: Reg(i as u32) });
            } else {
                a.op(Opcode::UnsafeCast { dst: *r, src: Reg(i as u32) });
            }
        }
        a.op(Opcode::InstanceClosure { dst: original, fun: own, obj: Reg(0) });
        let mut passed = vec![handed[0], original];
        passed.extend(handed[1..].iter().copied());
        a.trap(exc, caught);
        a.op(Opcode::CallClosure { dst: out, fun: script, args: passed });
        a.op(Opcode::EndTrap { exc });
        if ret_t != ty::void() {
            if ret_plain {
                a.op(Opcode::SafeCast { dst: given, src: out });
            } else {
                a.op(Opcode::UnsafeCast { dst: given, src: out });
            }
        }
        a.op(Opcode::Ret { ret: given });
        a.place(caught);
        a.place(skip);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_blocks(f, vec![(0, ops)]);
        placed += 1;
    }
    Ok(placed)
}

/// Append ops just before the final Ret of a function (so they run after the
/// original body). Existing forward jumps are unaffected (they target indices
/// before the inserted block); debug_info gets matching entries.
pub(crate) fn insert_ops_end(f: &mut hlbc::types::Function, ops: Vec<Opcode>) {
    let at = f.ops.len().saturating_sub(1); // before the trailing Ret
    let n = ops.len();
    for (i, op) in ops.into_iter().enumerate() {
        f.ops.insert(at + i, op);
    }
    if let Some(dbg) = f.debug_info.as_mut() {
        let fill = dbg.get(at).copied().or_else(|| dbg.last().copied()).unwrap_or((0, 0));
        for _ in 0..n {
            dbg.insert(at, fill);
        }
    }
    if let Some(assigns) = f.assigns.as_mut() {
        for (_n, pos) in assigns.iter_mut() {
            if *pos >= at {
                *pos += n;
            }
        }
    }
}

/// Switch the game's online matchmaking off: its entry in the online menu does nothing when
/// chosen, and is drawn faded so it reads as unavailable. Playing online in a lobby with people
/// you chose is as it was.
pub(crate) fn inject_no_matchmaking(code: &mut Bytecode) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFloat, RefFun, RefGlobal, RefInt};
    const FADED: f64 = 0.35;
    const ENTRY: &str = "quick_play";
    let button = "fraymakers.menu.IntermediaryMenuButton";
    let chosen = require_fn(code, "clickedQuickPlay", Some("fraymakers.menu.OnlineModeMenu"))?;
    // the button draws itself in these: after each, the entry is faded again
    let draws: Vec<usize> = ["drawBtnText", "makeEvents", "map_focus", "map_blur", "hoverOver", "hoverOut"].iter()
        .map(|name| require_fn(code, name, Some(button))).collect::<anyhow::Result<_>>()?;
    let (id_f, _) = field_and_type(code, button, "id")?;
    // what the button is drawn with. these are faded, not the button as a whole: the menu fades
    // the whole button in as it opens, which would undo it
    let drawn_with: Vec<(usize, usize)> = ["sprite", "borderSprite", "hoverSprite", "text"].iter()
        .map(|part| field_and_type(code, button, part)).collect::<anyhow::Result<_>>()?;
    let set_alpha = require_fn(code, "set_alpha", Some("pxf.display.DisplayObject"))?;
    let compare = find_native(code, "string_compare").ok_or_else(|| anyhow::anyhow!("native not found: string_compare"))?;
    // a string is its bytes and its length
    let string_t = ty::string();
    let string = code.types[string_t].get_type_obj().ok_or_else(|| anyhow::anyhow!("string is not a class"))?;
    let (bytes_f, length_f) = (
        string.fields.iter().position(|f| s(code, f.name) == "bytes").ok_or_else(|| anyhow::anyhow!("string has no bytes"))?,
        string.fields.iter().position(|f| s(code, f.name) == "length").ok_or_else(|| anyhow::anyhow!("string has no length"))?,
    );
    let bytes_t = string.fields[bytes_f].t.0;
    let entry = RefGlobal(add_string_const(code, ENTRY));
    let zero = RefInt(add_int(code, 0));
    let faded = {
        let at = code.floats.iter().position(|v| *v == FADED).unwrap_or_else(|| { code.floats.push(FADED); code.floats.len() - 1 });
        RefFloat(at)
    };

    // chosen: nothing happens
    {
        let ret_t = fn_ret_type(code, chosen)?;
        let fi = function_index_by_findex(code, chosen).ok_or_else(|| anyhow::anyhow!("the menu's choice has no body"))?;
        let f = &mut code.functions[fi];
        let nothing = Reg(add_regs(f, &[ret_t]));
        insert_blocks(f, vec![(0, vec![Opcode::Ret { ret: nothing }])]);
    }
    // drawn: faded, wherever the button redraws itself
    for drawn in draws {
        let fi = function_index_by_findex(code, drawn).ok_or_else(|| anyhow::anyhow!("the button has no body"))?;
        let returns: Vec<usize> = code.functions[fi].ops.iter().enumerate()
            .filter_map(|(at, op)| matches!(op, Opcode::Ret { .. }).then_some(at)).collect();
        let mut blocks = Vec::new();
        for at in returns {
            let f = &mut code.functions[fi];
            let mut a = Asm::new(f.regs.len() as u32);
            let (id, want, n, m) = (a.reg(string_t), a.reg(string_t), a.reg(ty::int()), a.reg(ty::int()));
            let (mine, theirs, same, none) = (a.reg(bytes_t), a.reg(bytes_t), a.reg(ty::int()), a.reg(ty::int()));
            let (amount, done) = (a.reg(ty::float()), a.reg(ty::float()));
            let other = a.label();
            // is this the matchmaking entry? (its id, compared length first and then byte for byte)
            a.op(Opcode::Field { dst: id, obj: Reg(0), field: RefField(id_f) });
            a.jnull(id, other);
            a.op(Opcode::GetGlobal { dst: want, global: entry });
            a.op(Opcode::Field { dst: n, obj: id, field: RefField(length_f) });
            a.op(Opcode::Field { dst: m, obj: want, field: RefField(length_f) });
            a.jnoteq(n, m, other);
            a.op(Opcode::Field { dst: mine, obj: id, field: RefField(bytes_f) });
            a.op(Opcode::Field { dst: theirs, obj: want, field: RefField(bytes_f) });
            a.op(Opcode::Call3 { dst: same, fun: RefFun(compare), arg0: mine, arg1: theirs, arg2: n });
            a.op(Opcode::Int { dst: none, ptr: zero });
            a.jnoteq(same, none, other);
            a.op(Opcode::Float { dst: amount, ptr: faded });
            for (part_f, part_t) in &drawn_with {
                let part = a.reg(*part_t);
                let absent = a.label();
                a.op(Opcode::Field { dst: part, obj: Reg(0), field: RefField(*part_f) });
                a.jnull(part, absent);
                a.op(Opcode::Call2 { dst: done, fun: RefFun(set_alpha), arg0: part, arg1: amount });
                a.place(absent);
            }
            a.place(other);
            let (ops, regs) = a.finish();
            add_regs(f, &regs);
            blocks.push((at, ops));
        }
        insert_blocks(&mut code.functions[fi], blocks);
    }
    Ok(())
}

/// The game's loop gives each frame its share of a second, sleeping off what the frame did not
/// use, and then shows it. As shipped it reads the clock for the next frame after this one is
/// shown, so the time showing takes is left out of the count and added to every frame: asked
/// for 240 a second it draws about 180. Here the clock is read before the frame is shown, so a
/// frame takes the time asked for, start to start.
///
/// Only the pace of drawing changes, and only with vsync off (with it on the loop leaves the
/// pace to the display). Ticks are counted from the clock as before.
///
/// The game ships two builds whose loops are shaped differently, and both are corrected. The
/// one Peptide runs has been measured, on macOS and on Windows; the other is corrected the same
/// way and checked by reading the patched loop, not by running it. A loop shaped like neither is left as it is,
/// and said so.
pub(crate) fn inject_fps_limiter_fix(code: &mut Bytecode) -> anyhow::Result<()> {
    let main_loop = require_fn(code, "mainLoop", Some("hxd.$System"))?;
    let fi = function_index_by_findex(code, main_loop).ok_or_else(|| anyhow::anyhow!("the loop has no body"))?;
    let last_frame = require_field(code, "hxd.$System", "lastFrame")?;
    // for the sleep: the time the loop owes frames for, the rate asked for, and the sleep itself
    let system_t = require_type(code, "hxd.$System")?;
    let system_g = hlbc::types::RefGlobal(find_statics_global(code, "hxd.$System").ok_or_else(|| anyhow::anyhow!("system statics not found"))?);
    let owed_f = hlbc::types::RefField(require_field(code, "hxd.$System", "timeAccumulator")?);
    let rate_f = hlbc::types::RefField(require_field(code, "hxd.$System", "desiredFrameRate")?);
    let sleep = find_fn(code, "preciseSleep", Some("pxf.util.$Util"));
    let t_f64 = ty::float();
    let float = |code: &mut Bytecode, v: f64| {
        let i = code.floats.iter().position(|x| x.to_bits() == v.to_bits()).unwrap_or_else(|| { code.floats.push(v); code.floats.len() - 1 });
        hlbc::types::RefFloat(i)
    };
    let (one, none) = (float(code, 1.0), float(code, 0.0));
    let code_floats = code.floats.clone();
    let f = &mut code.functions[fi];

    // where the loop notes the time a frame was shown: read the clock, then keep it
    let noted = f.ops.iter().rposition(|op| matches!(op, Opcode::SetField { field, .. } if field.0 == last_frame))
        .ok_or_else(|| anyhow::anyhow!("the loop never notes when a frame was shown"))?;
    let reads_clock = noted.checked_sub(2).ok_or_else(|| anyhow::anyhow!("the loop is not shaped as expected"))?;
    let Opcode::Call0 { dst: kept, fun: clock } = f.ops[reads_clock].clone() else {
        anyhow::bail!("the loop is not shaped as expected");
    };
    // where the clock is read instead, before the frame is shown. the loop comes in two shapes:
    // - one gets to the note without showing a frame, by a jump: the clock is read before that
    //   jump is decided, so both ways have a reading from before the frame is shown
    // - the other waits in a loop of its own and then always shows the frame: the clock is read
    //   as that wait ends
    let skips_showing = (0..reads_clock).find(|&j| jump_target(j, &f.ops[j]) == Some(reads_clock));
    let wait_ends = f.ops[..reads_clock].iter().rposition(|op| matches!(op, Opcode::JAlways { offset } if *offset < 0));
    let read_at = match (skips_showing, wait_ends) {
        (Some(decides), _) => decides,
        (None, Some(wait_end)) => {
            // this wait lets a frame go a little early, to make up for the time showing took.
            // with that time now counted, "a little early" becomes "not early"
            let wait_start = jump_target(wait_end, &f.ops[wait_end]).unwrap_or(0);
            if let Some(Opcode::Float { ptr, .. }) = wait_start.checked_sub(1).and_then(|before| f.ops.get_mut(before)) {
                if code_floats.get(ptr.0).is_some_and(|early| *early > 0.0 && *early < 0.01) {
                    *ptr = none;
                }
            }
            wait_end + 1
        }
        (None, None) => anyhow::bail!("this build's loop paces itself another way: left as it is"),
    };

    let before_shown = Reg(add_regs(f, &[f.regs[kept.0 as usize].0]));
    f.ops[reads_clock] = Opcode::Mov { dst: kept, src: before_shown };
    let mut blocks = vec![(read_at, vec![Opcode::Call0 { dst: before_shown, fun: clock }])];

    // The sleep between frames runs a little long every time, and as shipped nothing makes it
    // up, so each frame is late by that much. The loop already keeps count of the time it owes
    // frames for: sleep only as long as that count is short of a frame, and a sleep that ran
    // long makes the next one shorter.
    //
    // A sleep can also come back early: on Windows it is cut to whole milliseconds, and a
    // frame at 240 a second is a little over four. The loop then went round again with
    // nothing shown, a whole pass of the game for each sliver of time left, so it made 350 to
    // 450 passes a second for 240 frames. The rest of the wait is spent here instead, watching
    // the clock, and the loop makes one pass a frame. Where the sleep is exact this adds one
    // reading of the clock.
    if let Some((at, sleep_for, slept)) = sleep.and_then(|sleep_fn| {
        f.ops.iter().enumerate().find_map(|(at, op)| match op {
            Opcode::Call1 { fun, arg0, dst } if fun.0 == sleep_fn => Some((at, *arg0, *dst)),
            _ => None,
        })
    }) {
        let mut a = crate::asm::Asm::new(f.regs.len() as u32);
        let (statics, owed, rate, frame, zero) = (a.reg(system_t), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64));
        let (began, waited) = (a.reg(t_f64), a.reg(t_f64));
        let (long_enough, waiting, waited_out) = (a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: statics, global: system_g });
        a.op(Opcode::Field { dst: owed, obj: statics, field: owed_f });
        a.op(Opcode::Field { dst: rate, obj: statics, field: rate_f });
        a.op(Opcode::Float { dst: frame, ptr: one });
        a.op(Opcode::SDiv { dst: frame, a: frame, b: rate });
        a.op(Opcode::Sub { dst: sleep_for, a: frame, b: owed });
        a.op(Opcode::Float { dst: zero, ptr: none });
        a.jsgte(sleep_for, zero, long_enough);
        a.op(Opcode::Mov { dst: sleep_for, src: zero });
        a.place(long_enough);
        // the sleep itself, then the clock until the time asked for has gone by. a clock that
        // was set back while waiting ends the wait
        a.op(Opcode::Call0 { dst: began, fun: clock });
        a.op(Opcode::Call1 { dst: slept, fun: hlbc::types::RefFun(sleep.unwrap_or_default()), arg0: sleep_for });
        a.place_loop(waiting);
        a.op(Opcode::Call0 { dst: waited, fun: clock });
        a.op(Opcode::Sub { dst: waited, a: waited, b: began });
        a.jslt(waited, zero, waited_out);
        a.jslt(waited, sleep_for, waiting);
        a.place(waited_out);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        // the loop's own call is this block's now
        f.ops[at] = Opcode::Nop;
        blocks.push((at, ops));
    }
    insert_blocks(f, blocks);
    Ok(())
}

/// Where the op at `j` jumps to, if it is a jump with one place to go.
pub(crate) fn jump_target(j: usize, op: &Opcode) -> Option<usize> {
    let offset = match op {
        Opcode::JTrue { offset, .. } | Opcode::JFalse { offset, .. } | Opcode::JNull { offset, .. }
        | Opcode::JNotNull { offset, .. } | Opcode::JSLt { offset, .. } | Opcode::JSGte { offset, .. }
        | Opcode::JSGt { offset, .. } | Opcode::JSLte { offset, .. } | Opcode::JULt { offset, .. }
        | Opcode::JUGte { offset, .. } | Opcode::JNotLt { offset, .. } | Opcode::JNotGte { offset, .. }
        | Opcode::JEq { offset, .. } | Opcode::JNotEq { offset, .. } | Opcode::JAlways { offset } => *offset,
        _ => return None,
    };
    Some((j as i32 + 1 + offset) as usize)
}

/// Draw every object between its last two ticks, so a frame drawn between ticks shows movement.
/// This is the half of unlocked fps a script is too slow for (the game places hundreds of
/// objects a tick); the camera and the pace of drawing are script (`injections/built-in/
/// unlocked-fps`). An injection asks for it by name (`injections/native_parts.rs`).
///
/// The match is untouched: a tick writes each object's place onto the screen as it always did,
/// and the frames drawn in between move the on-screen copy only, which is put back before the
/// next tick reads anything.
///
/// What is not drawn in between: a move further than `SMOOTH_SNAP` in one tick (a respawn), an
/// object that was not placed on the tick before, and anything while `speed` is above 1.
/// Every placed object carries where it stood on its last two ticks and where it was last
/// drawn, readable from `e`, which is how a test sees it working. Peptide's own work in the
/// loop keeps its one-per-tick cadence. The engine-side detail is in
/// docs/ENGINE_INTERNALS.local.md.
pub(crate) fn inject_smooth_motion(code: &mut Bytecode, g_turbo: usize, dispatch_len: usize) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{ObjField, RefField, RefFloat, RefFun, RefGlobal, RefInt, RefString, RefType};
    const SMOOTH_SNAP: f64 = 200.0;      // px in one tick, past which a move is a jump
    let (t_void, t_i32, t_f64, t_bool) = (ty::void(), ty::int(), ty::float(), ty::boolean());

    let view_t = require_type(code, "pxf.components.View")?;
    if code.types.iter().any(|t| t.get_type_obj().and_then(|o| o.super_).map(|s| s.0) == Some(view_t)) {
        anyhow::bail!("the view class has subclasses; its fields cannot be extended safely");
    }
    let (view_body_f, body_t) = field_and_type(code, "pxf.components.View", "body")?;
    let (view_root_f, root_t) = field_and_type(code, "pxf.components.View", "rootContainer")?;
    let body_x_f = require_field(code, "pxf.components.Body", "x")?;
    let body_y_f = require_field(code, "pxf.components.Body", "y")?;
    let (dobj_inner_f, inner_t) = field_and_type(code, "pxf.display.DisplayObject", "_displayObject")?;
    let dobj = Some("pxf.display.DisplayObject");
    let (set_x, set_y) = (require_fn(code, "set_x", dobj)?, require_fn(code, "set_y", dobj)?);
    let core_g = find_statics_global(code, "pxf.core.$CoreEngine")
        .ok_or_else(|| anyhow::anyhow!("core engine statics not found"))?;
    let core_t = require_type(code, "pxf.core.$CoreEngine")?;
    let (proc_f, proc_t) = field_and_type(code, "pxf.core.$CoreEngine", "process")?;
    let accu_ratio = require_fn(code, "getFixedUpdateAccuRatio", Some("dn.Process"))?;
    let view_update = require_fn(code, "update", Some("pxf.components.View"))?;
    let tick_fn = require_fn(code, "fixedUpdate", Some("pxf.core.CoreProcess"))?;
    let main_update = require_fn(code, "update", Some("fraymakers.Main"))?;

    // what each view remembers: the tick it was last placed on, the next view placed on that
    // tick, and where it stood on that tick and the one before
    let names = ["__smTick", "__smNext", "__smPx", "__smPy", "__smCx", "__smCy", "__smShownX", "__smRatio"];
    let types = [t_i32, view_t, t_f64, t_f64, t_f64, t_f64, t_f64, t_f64];
    let name_ix: Vec<usize> = names.iter().map(|n| add_string(code, n)).collect();
    let obj = code.types[view_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("view is not a class"))?;
    let base = obj.fields.len();
    for (n, t) in name_ix.iter().zip(types) {
        let f = ObjField { name: RefString(*n), t: RefType(t) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
    }
    let (f_tick, f_next, f_px, f_py, f_cx, f_cy) =
        (RefField(base), RefField(base + 1), RefField(base + 2), RefField(base + 3), RefField(base + 4), RefField(base + 5));
    // where the view was last drawn and how far between the ticks that was, kept so a probe
    // can see a place between two ticks
    let (f_shown, f_ratio) = (RefField(base + 6), RefField(base + 7));

    let global = |code: &mut Bytecode, t: usize| { code.globals.push(RefType(t)); RefGlobal(code.globals.len() - 1) };
    let g_pass = global(code, t_i32);       // main-loop passes so far
    let g_tick = global(code, t_i32);       // the pass the latest tick ran in
    let g_prev_tick = global(code, t_i32);  // the pass the tick before it ran in
    let g_head = global(code, view_t);      // views placed on the latest tick
    let g_dirty = global(code, t_i32);      // the screen holds blended places
    let g_turbo = RefGlobal(g_turbo);

    let float = |code: &mut Bytecode, v: f64| {
        let i = code.floats.iter().position(|x| x.to_bits() == v.to_bits()).unwrap_or_else(|| { code.floats.push(v); code.floats.len() - 1 });
        RefFloat(i)
    };
    let (k_zero, k_one, k_snap, k_nsnap) = (float(code, 0.0), float(code, 1.0), float(code, SMOOTH_SNAP), float(code, -SMOOTH_SNAP));
    let (i_zero, i_one) = (RefInt(add_int(code, 0)), RefInt(add_int(code, 1)));
    let i_stall = RefInt(add_int(code, 30));
    let fun = |code: &Bytecode, fx: usize| function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("function @{fx} not found"));

    // ---- a tick starts: the views placed from here on are this tick's ----
    {
        let fi = fun(code, tick_fn)?;
        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (p, t, v) = (a.reg(t_i32), a.reg(t_i32), a.reg(view_t));
        let same = a.label();
        a.op(Opcode::GetGlobal { dst: p, global: g_pass });
        a.op(Opcode::GetGlobal { dst: t, global: g_tick });
        a.jeq(p, t, same);
        a.op(Opcode::SetGlobal { global: g_prev_tick, src: t });
        a.op(Opcode::SetGlobal { global: g_tick, src: p });
        a.op(Opcode::Null { dst: v });
        a.op(Opcode::SetGlobal { global: g_head, src: v });
        a.place(same);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }

    // ---- a view is placed: remember where, and where it stood on the tick before ----
    {
        let fi = fun(code, view_update)?;
        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (p, t, st) = (a.reg(t_i32), a.reg(t_i32), a.reg(t_i32));
        let (b, bx, by, tmp, nx) = (a.reg(body_t), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(view_t));
        let (end, seen, fresh, rolled) = (a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: p, global: g_pass });
        a.op(Opcode::GetGlobal { dst: t, global: g_tick });
        a.jnoteq(p, t, end);                                   // placed outside a tick: not ours
        a.op(Opcode::Field { dst: b, obj: Reg(0), field: RefField(view_body_f) });
        a.jnull(b, end);
        a.op(Opcode::Field { dst: bx, obj: b, field: RefField(body_x_f) });
        a.op(Opcode::Field { dst: by, obj: b, field: RefField(body_y_f) });
        a.op(Opcode::Field { dst: st, obj: Reg(0), field: f_tick });
        a.jeq(st, p, seen);                                    // placed again on the same tick
        a.op(Opcode::GetGlobal { dst: t, global: g_prev_tick });
        a.jnoteq(st, t, fresh);                                // not placed on the tick before
        a.op(Opcode::Field { dst: tmp, obj: Reg(0), field: f_cx });
        a.op(Opcode::SetField { obj: Reg(0), field: f_px, src: tmp });
        a.op(Opcode::Field { dst: tmp, obj: Reg(0), field: f_cy });
        a.op(Opcode::SetField { obj: Reg(0), field: f_py, src: tmp });
        a.jalways(rolled);
        a.place(fresh);
        a.op(Opcode::SetField { obj: Reg(0), field: f_px, src: bx });
        a.op(Opcode::SetField { obj: Reg(0), field: f_py, src: by });
        a.place(rolled);
        a.op(Opcode::SetField { obj: Reg(0), field: f_tick, src: p });
        a.op(Opcode::GetGlobal { dst: nx, global: g_head });
        a.op(Opcode::SetField { obj: Reg(0), field: f_next, src: nx });
        a.op(Opcode::SetGlobal { global: g_head, src: Reg(0) });
        a.place(seen);
        a.op(Opcode::SetField { obj: Reg(0), field: f_cx, src: bx });
        a.op(Opcode::SetField { obj: Reg(0), field: f_cy, src: by });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }

    // The walk over the latest tick's views, shared by the blend and by putting them back: each
    // view that moved a blendable distance has its container set to `at(previous, delta)`.
    let walk = |a: &mut Asm, blend: Option<Reg>| {
        let (v, st, t) = (a.reg(view_t), a.reg(t_i32), a.reg(t_i32));
        let (rc, inner) = (a.reg(root_t), a.reg(inner_t));
        let (px, py, dx, dy, k, ret) = (a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64), a.reg(t_f64));
        let (top, next, done, moved) = (a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: t, global: g_tick });
        a.op(Opcode::GetGlobal { dst: v, global: g_head });
        a.place_loop(top);
        a.jnull(v, done);
        a.op(Opcode::Field { dst: st, obj: v, field: f_tick });
        a.jnoteq(st, t, next);
        a.op(Opcode::Field { dst: rc, obj: v, field: RefField(view_root_f) });
        a.jnull(rc, next);
        a.op(Opcode::Field { dst: inner, obj: rc, field: RefField(dobj_inner_f) });
        a.jnull(inner, next);
        a.op(Opcode::Field { dst: px, obj: v, field: f_px });
        a.op(Opcode::Field { dst: py, obj: v, field: f_py });
        a.op(Opcode::Field { dst: dx, obj: v, field: f_cx });
        a.op(Opcode::Field { dst: dy, obj: v, field: f_cy });
        a.op(Opcode::Sub { dst: dx, a: dx, b: px });
        a.op(Opcode::Sub { dst: dy, a: dy, b: py });
        a.op(Opcode::Float { dst: k, ptr: k_zero });
        a.jnoteq(dx, k, moved);
        a.jeq(dy, k, next);                                    // stood still
        a.place(moved);
        a.op(Opcode::Float { dst: k, ptr: k_snap });
        a.jslt(k, dx, next);
        a.jslt(k, dy, next);
        a.op(Opcode::Float { dst: k, ptr: k_nsnap });
        a.jslt(dx, k, next);
        a.jslt(dy, k, next);
        if let Some(r) = blend {                               // else: back to the tick's own place
            a.op(Opcode::Mul { dst: dx, a: dx, b: r });
            a.op(Opcode::Mul { dst: dy, a: dy, b: r });
        }
        a.op(Opcode::Add { dst: px, a: px, b: dx });
        a.op(Opcode::Add { dst: py, a: py, b: dy });
        if let Some(r) = blend {
            a.op(Opcode::SetField { obj: v, field: f_shown, src: px });
            a.op(Opcode::SetField { obj: v, field: f_ratio, src: r });
        }
        a.op(Opcode::Call2 { dst: ret, fun: RefFun(set_x), arg0: rc, arg1: px });
        a.op(Opcode::Call2 { dst: ret, fun: RefFun(set_y), arg0: rc, arg1: py });
        a.place(next);
        a.op(Opcode::Field { dst: v, obj: v, field: f_next });
        a.jalways(top);
        a.place(done);
    };
    let test_novsync = if std::env::var("PEPTIDE_SMOOTH_TEST_NOVSYNC").map(|v| v == "1").unwrap_or(false) {
        Some((require_fn(code, "set_vsync", Some("pxf.display.$Window"))?, RefInt(add_int(code, 63))))
    } else {
        None
    };
    let fi = fun(code, main_update)?;
    // ---- after the pass's ticks: draw every object between its last two ticks ----
    {
        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (n, one) = (a.reg(t_i32), a.reg(t_i32));
        let (r, k) = (a.reg(t_f64), a.reg(t_f64));
        let (core, proc) = (a.reg(core_t), a.reg(proc_t));
        let (end, r_low, r_ok) = (a.label(), a.label(), a.label());
        // several ticks to a pass (`speed`) is a test running fast: nothing to smooth
        a.op(Opcode::GetGlobal { dst: n, global: g_turbo });
        a.op(Opcode::Int { dst: one, ptr: i_one });
        a.jslt(one, n, end);
        a.op(Opcode::GetGlobal { dst: core, global: RefGlobal(core_g) });
        a.op(Opcode::Field { dst: proc, obj: core, field: RefField(proc_f) });
        a.jnull(proc, end);
        // how far the clock is from the latest tick toward the next, 0 to 1
        a.op(Opcode::Call1 { dst: r, fun: RefFun(accu_ratio), arg0: proc });
        a.op(Opcode::Float { dst: k, ptr: k_zero });
        a.jslt(r, k, r_low);
        a.op(Opcode::Float { dst: k, ptr: k_one });
        a.jslt(r, k, r_ok);
        a.place(r_low);
        a.op(Opcode::Mov { dst: r, src: k });
        a.place(r_ok);
        walk(&mut a, Some(r));
        a.op(Opcode::SetGlobal { global: g_dirty, src: one });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_end(f, ops);
    }
    // ---- before anything else in a pass: count it, and put every blended place back ----
    {
        let f = &mut code.functions[fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (p, d, zero) = (a.reg(t_i32), a.reg(t_i32), a.reg(t_i32));
        let clean = a.label();
        a.op(Opcode::GetGlobal { dst: p, global: g_pass });
        a.op(Opcode::Incr { dst: p });
        a.op(Opcode::SetGlobal { global: g_pass, src: p });
        // PEPTIDE_SMOOTH_TEST_NOVSYNC=1 keeps vsync off, which is how a display no faster than
        // the tick rate still gets frames between ticks to check the blend on
        if let Some((set_vsync, mask)) = test_novsync {
            let (m, z, off, ret) = (a.reg(t_i32), a.reg(t_i32), a.reg(t_bool), a.reg(t_bool));
            let skip = a.label();
            a.op(Opcode::Int { dst: m, ptr: mask });
            a.op(Opcode::And { dst: m, a: p, b: m });
            a.op(Opcode::Int { dst: z, ptr: i_zero });
            a.jnoteq(m, z, skip);
            a.op(Opcode::Bool { dst: off, value: hlbc::types::ValBool(false) });
            a.op(Opcode::Call1 { dst: ret, fun: RefFun(set_vsync), arg0: off });
            a.place(skip);
        }
        a.op(Opcode::Int { dst: zero, ptr: i_zero });
        a.op(Opcode::GetGlobal { dst: d, global: g_dirty });
        a.jeq(d, zero, clean);
        a.op(Opcode::SetGlobal { global: g_dirty, src: zero });
        walk(&mut a, None);
        a.place(clean);
        // Peptide's own work in this function was written for one pass to a tick, and it keeps
        // that cadence: it runs on the pass after a tick, and on every pass while none are
        // running (boot, or a stall), and is stepped over on the passes drawn in between.
        let (tk, gap, k) = (a.reg(t_i32), a.reg(t_i32), a.reg(t_i32));
        let run = a.label();
        a.op(Opcode::GetGlobal { dst: tk, global: g_tick });
        a.jeq(tk, zero, run);
        a.op(Opcode::Sub { dst: gap, a: p, b: tk });
        a.op(Opcode::Int { dst: k, ptr: i_one });
        a.jeq(gap, k, run);
        a.op(Opcode::Int { dst: k, ptr: i_stall });
        a.jslt(k, gap, run);
        a.op(Opcode::JAlways { offset: dispatch_len as i32 });
        a.place(run);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }
    let _ = (t_void, t_bool);
    eprintln!("connect_edit: objects are drawn between ticks");
    Ok(())
}

/// A script the game loads is parsed by a parser made for that one parse, set up as the game's
/// shared one is. Content loads several scripts at once, and with one parser between them a
/// script's text came out cut and spliced with another's: hundreds of parse errors on a boot,
/// different ones each time, on scripts that are well formed. Nothing about a match changes: a
/// script parses to what it always parsed to when it parsed at all.
pub(crate) fn inject_own_parser(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun};
    let (statics, parser) = ("pxf.api.$ApiScript", "hscript.Parser");
    if find_type(code, statics).is_some_and(|t| find_field(code, t, "_parser").is_none()) {
        eprintln!("connect_edit: the game gives each script a parser of its own");
        return Ok(());
    }
    let (shared_f, parser_t) = require_field_typed(code, statics, "_parser")?;
    let statics_t = require_type(code, statics)?;
    let ctor = require_fn(code, "__constructor__", Some("hscript.$Parser"))?;
    // what the shared parser was set up with, carried over to each parse's own
    let kept: Vec<(usize, usize)> = ["allowJSON", "allowMetadata", "resumeErrors", "preprocesorValues"].iter()
        .filter_map(|n| require_field_typed(code, parser, n).ok()).collect();
    let fx = require_fn(code, "parseScript", Some(statics))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no script parse"))?;
    let f = &mut code.functions[fi];
    // each read of the shared parser: the statics, then the field
    let reads: Vec<usize> = f.ops.iter().enumerate().filter_map(|(i, op)| match op {
        Opcode::Field { obj, field, .. } if field.0 == shared_f && f.regs[obj.0 as usize].0 == statics_t => Some(i),
        _ => None,
    }).collect();
    let (Some(&first), true) = (reads.first(), reads.iter().all(|&i| i > 0 && matches!(f.ops[i - 1], Opcode::GetGlobal { .. })))
        else { anyhow::bail!("the script parse reads no shared parser") };
    let (Opcode::Field { dst: own, .. }, Opcode::GetGlobal { dst: st, global }) = (f.ops[first].clone(), f.ops[first - 1].clone())
        else { anyhow::bail!("the script parse reads no shared parser") };
    if reads.iter().any(|&i| !matches!(f.ops[i], Opcode::Field { dst, .. } if dst == own)) || reads.iter().any(|&i| i < first) {
        anyhow::bail!("the shared parser is held more than one way");
    }
    let mut types = vec![ty::void(), parser_t];
    types.extend(kept.iter().map(|(_, t)| *t));
    let base = add_regs(f, &types);
    let (void, shared) = (Reg(base), Reg(base + 1));
    for &i in reads.iter().skip(1) {
        f.ops[i - 1] = Opcode::Nop;
        f.ops[i] = Opcode::Nop;
    }
    f.ops[first - 1] = Opcode::New { dst: own };
    f.ops[first] = Opcode::Call1 { dst: void, fun: RefFun(ctor), arg0: own };
    let mut ops = vec![
        Opcode::GetGlobal { dst: st, global },
        Opcode::Field { dst: shared, obj: st, field: RefField(shared_f) },
    ];
    for (k, (field, _)) in kept.iter().enumerate() {
        let r = Reg(base + 2 + k as u32);
        ops.push(Opcode::Field { dst: r, obj: shared, field: RefField(*field) });
        ops.push(Opcode::SetField { obj: own, field: RefField(*field), src: r });
    }
    // (the shared parser is there by the time anything is parsed; were it not, the game's own
    // read of it would have stopped the parse the same way)
    insert_ops_at(f, first + 1, ops)?;
    eprintln!("connect_edit: each script is parsed by a parser of its own");
    Ok(())
}

/// The ops a jump goes BACK to that are not a `Label`, in every function: (function, op).
///
/// The engine compiles a function assuming a value it has just worked out is still at hand on
/// the next op, and forgets that only where a `Label` says another path joins. The game's own
/// compiler puts one at the head of every loop. A loop written by hand without one runs its
/// head, on every pass after the first, with whatever the end of the body left behind: a wrong
/// index, a wrong pointer. What that does depends on the ops around it, so it comes and goes
/// with changes that have nothing to do with the loop.
pub(crate) fn unmarked_loop_heads(code: &Bytecode) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (fi, f) in code.functions.iter().enumerate() {
        let mut heads: Vec<usize> = f.ops.iter().enumerate().filter_map(|(j, op)| {
            // (where a jump of this op lands, if it is a jump with one target)
            let offset = match op {
                Opcode::JTrue { offset, .. } | Opcode::JFalse { offset, .. } | Opcode::JNull { offset, .. }
                | Opcode::JNotNull { offset, .. } | Opcode::JSLt { offset, .. } | Opcode::JSGte { offset, .. }
                | Opcode::JSGt { offset, .. } | Opcode::JSLte { offset, .. } | Opcode::JULt { offset, .. }
                | Opcode::JUGte { offset, .. } | Opcode::JNotLt { offset, .. } | Opcode::JNotGte { offset, .. }
                | Opcode::JEq { offset, .. } | Opcode::JNotEq { offset, .. } | Opcode::JAlways { offset } => *offset,
                _ => return None,
            };
            let target = j as i32 + 1 + offset;
            (target >= 0 && target as usize <= j && !matches!(f.ops.get(target as usize), Some(Opcode::Label))).then_some(target as usize)
        }).collect();
        heads.sort_unstable();
        heads.dedup();
        found.extend(heads.into_iter().map(|at| (fi, at)));
    }
    found
}

/// Put a `Label` at the head of every loop that has none (see `unmarked_loop_heads`). Returns
/// how many were put in. A function with a switch is left as it is and said so.
pub(crate) fn label_loop_heads(code: &mut Bytecode) -> usize {
    let mut marked = 0;
    let heads = unmarked_loop_heads(code);
    // from the last op back, so an insertion does not move a head still to be marked
    for (fi, at) in heads.into_iter().rev() {
        match insert_ops_at(&mut code.functions[fi], at, vec![Opcode::Label]) {
            Ok(()) => marked += 1,
            Err(e) => eprintln!("loop heads: function #{fi} op {at} left unmarked ({e})"),
        }
    }
    marked
}

/// Insert ops in the middle of a function, moving every jump that crosses the insertion point.
/// A jump that lands exactly on `at` lands on the inserted ops.
pub(crate) fn insert_ops_at(f: &mut hlbc::types::Function, at: usize, ops: Vec<Opcode>) -> anyhow::Result<()> {
    let n = ops.len() as i32;
    for (j, op) in f.ops.iter_mut().enumerate() {
        let offset = match op {
            Opcode::JTrue { offset, .. } | Opcode::JFalse { offset, .. } | Opcode::JNull { offset, .. }
            | Opcode::JNotNull { offset, .. } | Opcode::JSLt { offset, .. } | Opcode::JSGte { offset, .. }
            | Opcode::JSGt { offset, .. } | Opcode::JSLte { offset, .. } | Opcode::JULt { offset, .. }
            | Opcode::JUGte { offset, .. } | Opcode::JNotLt { offset, .. } | Opcode::JNotGte { offset, .. }
            | Opcode::JEq { offset, .. } | Opcode::JNotEq { offset, .. } | Opcode::JAlways { offset }
            | Opcode::Trap { offset, .. } => offset,
            Opcode::Switch { .. } => anyhow::bail!("insert_ops_at: op {j} is a switch"),
            _ => continue,
        };
        let target = j as i32 + 1 + *offset;
        if j < at && target > at as i32 {
            *offset += n;
        } else if j >= at && target <= at as i32 {
            *offset -= n;
        }
    }
    let n = n as usize;
    for (i, op) in ops.into_iter().enumerate() {
        f.ops.insert(at + i, op);
    }
    if let Some(dbg) = f.debug_info.as_mut() {
        let fill = dbg.get(at).copied().or_else(|| dbg.last().copied()).unwrap_or((0, 0));
        for _ in 0..n {
            dbg.insert(at, fill);
        }
    }
    if let Some(assigns) = f.assigns.as_mut() {
        for (_n, pos) in assigns.iter_mut() {
            if *pos >= at {
                *pos += n;
            }
        }
    }
    Ok(())
}

/// Prepend a per-frame input override to the TOP of the character's input update.
///
/// The user-facing goal: drive a character's controls WITHOUT synthesizing keyboard /
/// gamepad input, by writing the control state the engine itself maps to actions.
///
/// The mask goes into the input source before the engine copies it into the character's
/// live controls, so every reader that frame (moves, scripts' `getHeldControls()`, timers)
/// sees the same mask. Pressed is held minus last frame's held: a one-frame rising edge, so a
/// held mask taps `pressed` once then stays held. A character with no input source is left
/// alone; a 0 mask is a no-op. Resolves by NAME. (where each read and write lands:
/// docs/ENGINE_INTERNALS.local.md)
pub(crate) fn inject_input_override(code: &mut Bytecode, g_inject_held: usize) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefGlobal, RefInt};
    let upd = require_fn(code, "updateGameInput", Some("pxf.entity.Character"))?;
    let co_t = require_type(code, "pxf.input.ControlsObject")?;
    let if_t = require_type(code, "pxf.components.InputFeed")?;
    let f_inputfeed = require_field(code, "pxf.entity.Character", "inputFeed")?;
    let f_held = require_field(code, "pxf.entity.Character", "m_heldControls")?; // last-frame held at fn top
    let f_if_held = require_field(code, "pxf.components.InputFeed", "_heldControls")?;
    let f_if_pressed = require_field(code, "pxf.components.InputFeed", "_pressedControls")?;
    let f_buttons = require_field(code, "pxf.input.ControlsObject", "buttons")?;
    let neg1 = add_int(code, -1); // ~x via Xor(x, -1)
    // Which player the injected input (`i`/hold/seq) drives, by team. the input update
    // runs on EVERY character, so without this gate every player would receive the
    // injected held mask at once (both would jab and their hitboxes would clank).
    // Player 1 gets team 0, extras get team >= 1 (see the player-config team
    // assignment), so the team number uniquely selects one player. Default 0 drives
    // player 1; set $PEPTIDE_INPUT_TEAM=N at patch time to drive a different player
    // (e.g. =1 to drive the spawned dummy). getTeam is a public, hscript-callable accessor.
    let input_team = std::env::var("PEPTIDE_INPUT_TEAM").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let zero = add_int(code, input_team);
    use hlbc::types::RefFun;
    let getteam = require_fn(code, "getTeam", Some("pxf.entity.Character"))?;

    let fidx = function_index_by_findex(code, upd)
        .ok_or_else(|| anyhow::anyhow!("updateGameInput@{upd} not found"))?;
    let f = &mut code.functions[fidx];
    // Scratch regs: team, zero, mask, input source, hc, hb, prev, pb, neg1, notprev, edge, pc, pcb.
    // typed as the engine's own controls and input-source types so field offsets come out right.
    let b = add_regs(f, &[ty::int(), ty::int(), ty::int(), if_t, co_t, ty::int(), co_t, ty::int(), ty::int(), ty::int(), ty::int(), co_t, ty::int()]);
    let (r_team, r_zero, r_mask, r_if, r_hc, r_hb, r_prev, r_pb, r_neg1, r_notprev, r_edge, r_pc, r_pcb) =
        (Reg(b), Reg(b + 1), Reg(b + 2), Reg(b + 3), Reg(b + 4), Reg(b + 5), Reg(b + 6), Reg(b + 7), Reg(b + 8), Reg(b + 9), Reg(b + 10), Reg(b + 11), Reg(b + 12));
    let this = Reg(0); // the character
    let mut ops = vec![
        // gate: if getTeam(this) != 0, skip the whole injection (only player 0 is driven).
        Opcode::Call1 { dst: r_team, fun: RefFun(getteam), arg0: this }, // [idx 0]
        Opcode::Int { dst: r_zero, ptr: RefInt(zero) },                  // [idx 1]
        Opcode::JEq { a: r_team, b: r_zero, offset: 1 },                 // [idx 2] team==0 -> run body
        Opcode::JAlways { offset: 0 },                                   // [idx 3] team!=0 -> skip to end
        Opcode::GetGlobal { dst: r_mask, global: RefGlobal(g_inject_held) },
        Opcode::Field { dst: r_if, obj: this, field: RefField(f_inputfeed) },
        Opcode::JNull { reg: r_if, offset: 0 }, // [idx 2] no input source -> skip (patched to end)
        // held buttons |= mask
        Opcode::Field { dst: r_hc, obj: r_if, field: RefField(f_if_held) },
        Opcode::Field { dst: r_hb, obj: r_hc, field: RefField(f_buttons) },
        Opcode::Or { dst: r_hb, a: r_hb, b: r_mask },
        Opcode::SetField { obj: r_hc, field: RefField(f_buttons), src: r_hb },
        // edge = mask & ~(last frame's held buttons)
        Opcode::Field { dst: r_prev, obj: this, field: RefField(f_held) },
        Opcode::Field { dst: r_pb, obj: r_prev, field: RefField(f_buttons) },
        Opcode::Int { dst: r_neg1, ptr: RefInt(neg1) },
        Opcode::Xor { dst: r_notprev, a: r_pb, b: r_neg1 },
        Opcode::And { dst: r_edge, a: r_mask, b: r_notprev },
        // pressed buttons |= edge
        Opcode::Field { dst: r_pc, obj: r_if, field: RefField(f_if_pressed) },
        Opcode::Field { dst: r_pcb, obj: r_pc, field: RefField(f_buttons) },
        Opcode::Or { dst: r_pcb, a: r_pcb, b: r_edge },
        Opcode::SetField { obj: r_pc, field: RefField(f_buttons), src: r_pcb },
    ];
    // The team gate (JAlways idx 3) and the null-input-source guard (JNull idx 6) both skip
    // to the first original op, which insert_ops_front places right after this block.
    let n = ops.len() as i32;
    if let Opcode::JAlways { offset, .. } = &mut ops[3] { *offset = n - 3 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[6] { *offset = n - 6 - 1; }
    insert_ops_front(f, ops);
    eprintln!("inject_input_override: updateGameInput@{upd} PREPEND (inputFeed held|=mask, pressed|=edge — upstream of the copy)");
    Ok(())
}

/// Make the engine report the script errors it catches instead of swallowing them. The engine
/// already builds a detailed error (message, line, the script's origin) for a script that
/// throws, but in normal play it drops it, so a character loads and e.g. its hitboxes never
/// arm with nothing said. One read of a flag becomes a constant, so the error goes to the
/// engine's own console. No new ops, no offset shifts; matched by what it reads, not by op
/// index, so it survives engine-build drift. See `inject_error_socket_mirror` for the
/// socket leg. (the flag and where it is read: docs/ENGINE_INTERNALS.local.md)
/// Let the engine come up without its storefront. The client init asks the storefront to
/// restart the game if it was not launched through it, and exits if so; then asks it to
/// connect, and throws if it cannot. A test harness has no use for either: the exit becomes
/// nothing and the throw becomes a plain return, so a boot with the storefront closed (or
/// asking its user to sign in again, which is the same thing to the engine) reaches the match
/// with the online features simply inactive. `PEPTIDE_NEED_STEAM=1` leaves the engine as it was.
pub(crate) fn inject_offline_client(code: &mut Bytecode) -> anyhow::Result<()> {
    if std::env::var("PEPTIDE_NEED_STEAM").is_ok() { return Ok(()); }
    let init = require_fn(code, "init", Some("pxf.client.$ClientApi"))?;
    let sys_exit = find_native(code, "sys_exit")
        .ok_or_else(|| anyhow::anyhow!("the exit native was not found"))?;
    let fidx = function_index_by_findex(code, init)
        .ok_or_else(|| anyhow::anyhow!("client init@{init} not found"))?;
    let f = &mut code.functions[fidx];
    let mut exits = 0;
    let mut throws = 0;
    let last_throw = f.ops.iter().rposition(|op| matches!(op, Opcode::Throw { .. }));
    for (i, op) in f.ops.iter_mut().enumerate() {
        match op {
            Opcode::Call1 { fun, .. } if fun.0 == sys_exit => { *op = Opcode::Nop; exits += 1; }
            Opcode::Throw { .. } if Some(i) == last_throw => { *op = Opcode::Ret { ret: Reg(0) }; throws += 1; }
            _ => {}
        }
    }
    if exits == 0 || throws == 0 {
        anyhow::bail!("client init@{init}: expected an exit and a throw to disarm, found {exits}/{throws}");
    }
    eprintln!("inject_offline_client: the engine boots without its storefront (exit and throw disarmed in init@{init})");
    Ok(())
}

pub(crate) fn inject_logging_override(code: &mut Bytecode) -> anyhow::Result<()> {
    let interp_script = require_fn(code, "interpretScript", Some("pxf.api.$ApiScript"))?;
    let apiutil_t = find_type(code, "pxf.api.$ApiUtilities")
        .ok_or_else(|| anyhow::anyhow!("pxf.api.$ApiUtilities type not found"))?;
    let logging_field = find_field(code, apiutil_t, "loggingEnabled")
        .ok_or_else(|| anyhow::anyhow!("ApiUtilities.loggingEnabled field not found"))?;
    let fidx = function_index_by_findex(code, interp_script)
        .ok_or_else(|| anyhow::anyhow!("interpretScript@{interp_script} not found"))?;
    let targets: Vec<(usize, Reg)> = {
        let f = &code.functions[fidx];
        f.ops.iter().enumerate().filter_map(|(i, op)| match op {
            Opcode::Field { dst, obj, field }
                if field.0 == logging_field
                    && f.regs.get(obj.0 as usize).map(|t| t.0) == Some(apiutil_t) =>
            {
                Some((i, *dst))
            }
            _ => None,
        }).collect()
    };
    if targets.is_empty() {
        anyhow::bail!("loggingEnabled gate read not found in interpretScript@{interp_script}");
    }
    let f = &mut code.functions[fidx];
    for (i, dst) in &targets {
        f.ops[*i] = Opcode::Bool { dst: *dst, value: hlbc::types::ValBool(false) };
    }
    eprintln!(
        "inject_logging_override: loggingEnabled gate -> false (one-shot eval log branch) in interpretScript@{interp_script} ({} site)",
        targets.len()
    );
    Ok(())
}

/// Force the in-game console to actually DISPLAY errors. A shipped build drops messages that
/// are not marked important, and the script errors of a mod in the custom folder are not (a
/// Workshop mod's are), so the console never shows them (the
/// socket mirror still sees them; only the on-screen render is suppressed). One flag read
/// becomes a constant so the display branch always runs. (which read:
/// docs/ENGINE_INTERNALS.local.md)
pub(crate) fn inject_console_display_override(code: &mut Bytecode) -> anyhow::Result<()> {
    let tilde = "pxf.core.$Tildebugger";
    let tilde_t = require_type(code, tilde)?;
    let prod_field = require_field(code, tilde, "production")?;
    let mut sites = 0;
    // the read is in the call that takes a message, or (newer builds, which keep messages until the
    // console can draw them) in the one that hands them over
    for name in ["log", "flushLogQueue"] {
        let Some(fidx) = find_fn(code, name, Some(tilde)).and_then(|fx| function_index_by_findex(code, fx)) else { continue };
        let f = &mut code.functions[fidx];
        for i in 0..f.ops.len() {
            let Opcode::Field { dst, obj, field } = f.ops[i] else { continue };
            if field.0 != prod_field || f.regs[obj.0 as usize].0 != tilde_t { continue }
            f.ops[i] = Opcode::Bool { dst, value: hlbc::types::ValBool(false) };
            sites += 1;
        }
    }
    if sites == 0 { anyhow::bail!("nothing drops a message from the console where expected"); }
    eprintln!("inject_console_display_override: errors now render in the in-game console ({sites} site)");
    Ok(())
}

/// A long log in the in-game console costs one layout every few frames, however many lines
/// arrive. Unpatched, every line hands the whole log to the text again and the text lays all of
/// it out, so a script that warns every frame halves the frame rate with one line a frame and
/// takes it to a tenth with four. Patched, a line only changes what the log holds; the console
/// hands it to the text when it is drawn, at most once every `CONSOLE_LOG_EVERY` frames (a line
/// after a quiet spell shows at once), and holds a view scrolled up in place by the height the
/// lines added. (which reads: docs/ENGINE_INTERNALS.local.md)
pub(crate) const CONSOLE_LOG_EVERY: i32 = 6;
pub(crate) fn inject_console_batched_layout(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{ObjField, RefField, RefFun, RefInt, RefString, RefType};
    let console = "pxf.core.ImprovedConsole";
    let log_fn = require_fn(code, "log", Some(console))?;
    let sync_fn = require_fn(code, "sync", Some(console))?;
    let set_text = require_fn(code, "set_text", Some("h2d.HtmlText"))?;
    let height = require_fn(code, "get_textHeight", Some("h2d.Text"))?;
    let console_t = require_type(code, console)?;
    let html_t = require_type(code, "h2d.HtmlText")?;
    let field = |code: &Bytecode, t: usize, name: &str| find_field(code, t, name).ok_or_else(|| anyhow::anyhow!("no field {name}"));
    let (log_txt, dy) = (field(code, console_t, "logTxt")?, field(code, console_t, "logDY")?);
    let (text, shown, visible) = (field(code, html_t, "text")?, field(code, html_t, "currentText")?, field(code, html_t, "visible")?);

    // a line: what the log holds changes, and nothing is told
    let li = function_index_by_findex(code, log_fn).ok_or_else(|| anyhow::anyhow!("console log@{log_fn} has no body"))?;
    let lf = &mut code.functions[li];
    let sets: Vec<usize> = lf.ops.iter().enumerate().filter_map(|(i, op)| matches!(op, Opcode::Call2 { fun, .. } if fun.0 == set_text).then_some(i)).collect();
    if sets.len() != 2 { anyhow::bail!("console log@{log_fn}: {} text sets, not the 2 expected", sets.len()); }
    // (the zero the scroll is compared with, borrowed for the draw)
    let zero = lf.ops.iter().find_map(|op| match op { Opcode::Float { ptr, .. } if code.floats[ptr.0] == 0.0 => Some(*ptr), _ => None })
        .ok_or_else(|| anyhow::anyhow!("console log@{log_fn}: no zero to compare the scroll with"))?;
    for &i in &sets {
        let Opcode::Call2 { arg0, arg1, .. } = lf.ops[i] else { unreachable!() };
        lf.ops[i] = Opcode::SetField { obj: arg0, field: RefField(text), src: arg1 };
    }
    // the frames since the log was last handed to the text
    let since_name = add_string(code, "__peptideLogSince");
    let since = {
        let obj = code.types[console_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("the console is not a class"))?;
        let f = ObjField { name: RefString(since_name), t: RefType(ty::int()) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        obj.fields.len() - 1
    };
    let (every, none) = (RefInt(add_int(code, CONSOLE_LOG_EVERY)), RefInt(add_int(code, 0)));
    // the draw: what the log holds, handed to the text
    let si = function_index_by_findex(code, sync_fn).ok_or_else(|| anyhow::anyhow!("console sync@{sync_fn} has no body"))?;
    let sf = &mut code.functions[si];
    let reg = |sf: &mut hlbc::types::Function, t: usize| { sf.regs.push(RefType(t)); Reg(sf.regs.len() as u32 - 1) };
    let (t_html, t_str, t_bool, t_f64) = (html_t, ty::string(), ty::boolean(), ty::float());
    let txt = reg(sf, t_html);
    let (now, was, said) = (reg(sf, t_str), reg(sf, t_str), reg(sf, t_str));
    let vis = reg(sf, t_bool);
    let (h0, h1, d, z) = (reg(sf, t_f64), reg(sf, t_f64), reg(sf, t_f64), reg(sf, t_f64));
    let (n, lim) = (reg(sf, ty::int()), reg(sf, ty::int()));
    let ops = vec![
        Opcode::GetThis { dst: n, field: RefField(since) },
        Opcode::Incr { dst: n },
        Opcode::SetThis { field: RefField(since), src: n },
        Opcode::GetThis { dst: txt, field: RefField(log_txt) },
        Opcode::JNull { reg: txt, offset: 19 },
        Opcode::Field { dst: vis, obj: txt, field: RefField(visible) },
        Opcode::JFalse { cond: vis, offset: 17 },
        Opcode::Field { dst: now, obj: txt, field: RefField(text) },
        Opcode::Field { dst: was, obj: txt, field: RefField(shown) },
        Opcode::JEq { a: now, b: was, offset: 14 },
        Opcode::Int { dst: lim, ptr: every },
        Opcode::JSLt { a: n, b: lim, offset: 12 },
        Opcode::Int { dst: n, ptr: none },
        Opcode::SetThis { field: RefField(since), src: n },
        Opcode::Call1 { dst: h0, fun: RefFun(height), arg0: txt },
        // (the setter does nothing for the text it already holds)
        Opcode::SetField { obj: txt, field: RefField(text), src: was },
        Opcode::Call2 { dst: said, fun: RefFun(set_text), arg0: txt, arg1: now },
        Opcode::GetThis { dst: d, field: RefField(dy) },
        Opcode::Float { dst: z, ptr: zero },
        Opcode::JEq { a: d, b: z, offset: 4 },
        Opcode::Call1 { dst: h1, fun: RefFun(height), arg0: txt },
        Opcode::Sub { dst: h1, a: h1, b: h0 },
        Opcode::Add { dst: d, a: d, b: h1 },
        Opcode::SetThis { field: RefField(dy), src: d },
        Opcode::Label,
    ];
    insert_ops_front(sf, ops);
    eprintln!("inject_console_batched_layout: the console log is laid out at most every {CONSOLE_LOG_EVERY} frames (log@{log_fn}, sync@{sync_fn})");
    Ok(())
}

/// A script that calls a method by a name the object does not have stops with that name in the
/// message: `Function "getFoo" could not be found (...).` Unpatched, the lookup's empty answer is
/// called anyway and the message says only that the function was null, which names nothing to
/// look for. The method call is a lookup by name and then a call on what it found; the check goes
/// between them and leaves every call that finds its method as it was.
pub(crate) fn inject_named_call_error(code: &mut Bytecode, str_add: usize) -> anyhow::Result<()> {
    use hlbc::types::{RefEnumConstruct, RefFun, RefGlobal};
    let fx = require_fn(code, "fcall", Some("hscript.Interp"))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no method call"))?;
    let (Some(Opcode::Call3 { dst: found, arg2: name, .. }), Some(Opcode::Call4 { arg2: called, .. })) =
        (code.functions[fi].ops.first().cloned(), code.functions[fi].ops.get(1).cloned())
        else { anyhow::bail!("the method call is not a lookup and then a call") };
    if called != found { anyhow::bail!("the method call does not call what it looked up"); }
    // the error is made the way the interpreter makes its own, so it carries the script, line and
    // place every other error does: copied from where it reports a name it cannot find
    let rx = require_fn(code, "resolve", Some("hscript.Interp"))?;
    let ri = function_index_by_findex(code, rx).ok_or_else(|| anyhow::anyhow!("no name lookup"))?;
    let made = {
        let r = &code.functions[ri];
        let at = r.ops.iter().position(|op| matches!(op, Opcode::MakeEnum { .. }))
            .ok_or_else(|| anyhow::anyhow!("the name lookup makes no error"))?;
        let ops = &r.ops[at.saturating_sub(1)..];
        let end = ops.iter().position(|op| matches!(op, Opcode::Throw { .. })).ok_or_else(|| anyhow::anyhow!("the name lookup throws nothing"))?;
        let ops = ops[..=end].to_vec();
        let reg_t = |reg: &Reg| r.regs[reg.0 as usize].0;
        let (Opcode::New { dst: err }, Opcode::MakeEnum { dst: kind, .. }) = (&ops[0], &ops[1])
            else { anyhow::bail!("the name lookup's error is not made where expected") };
        let fields: Vec<(usize, usize, usize)> = ops.iter().filter_map(|op| match op {
            Opcode::Field { dst, obj, field } => Some((field.0, reg_t(dst), reg_t(obj))),
            _ => None,
        }).collect();
        let cur = ops.iter().find_map(|op| match op { Opcode::GetThis { field, .. } => Some(field.0), _ => None })
            .ok_or_else(|| anyhow::anyhow!("the name lookup's error reads no position"))?;
        let ctor = ops.iter().find_map(|op| match op { Opcode::CallN { fun, .. } => Some(fun.0), _ => None })
            .ok_or_else(|| anyhow::anyhow!("the name lookup's error is not constructed"))?;
        if fields.len() != 4 { anyhow::bail!("the error's position is not four fields"); }
        (reg_t(err), reg_t(kind), fields, cur, ctor)
    };
    let (err_t, kind_t, fields, cur_f, ctor) = made;
    let custom = match &code.types[kind_t] {
        hlbc::types::Type::Enum { constructs, .. } => constructs.iter().position(|c| s(code, c.name) == "ECustom"),
        _ => None,
    }.ok_or_else(|| anyhow::anyhow!("the errors have no custom kind"))?;
    let (head, tail) = (add_string_const(code, "Function \""), add_string_const(code, "\" could not be found (a misspelt name, or not on this object)."));
    let f = &mut code.functions[fi];
    let mut types = vec![ty::string(), ty::string(), err_t, kind_t, fields[0].2, ty::void()];
    types.extend(fields.iter().map(|x| x.1));
    let base = add_regs(f, &types);
    let (said, part, err, kind, cur, void) = (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let pos: Vec<Reg> = (0..fields.len()).map(|k| Reg(base + 6 + k as u32)).collect();
    let mut ops = vec![
        Opcode::JNotNull { reg: found, offset: 0 },
        Opcode::GetGlobal { dst: said, global: RefGlobal(head) },
        Opcode::Call2 { dst: said, fun: RefFun(str_add), arg0: said, arg1: name },
        Opcode::GetGlobal { dst: part, global: RefGlobal(tail) },
        Opcode::Call2 { dst: said, fun: RefFun(str_add), arg0: said, arg1: part },
        Opcode::New { dst: err },
        Opcode::MakeEnum { dst: kind, construct: RefEnumConstruct(custom), args: vec![said] },
    ];
    for (k, (field, _, _)) in fields.iter().enumerate() {
        ops.push(Opcode::GetThis { dst: cur, field: hlbc::types::RefField(cur_f) });
        ops.push(Opcode::NullCheck { reg: cur });
        ops.push(Opcode::Field { dst: pos[k], obj: cur, field: hlbc::types::RefField(*field) });
    }
    let mut args = vec![err, kind];
    args.extend(pos.iter().copied());
    ops.push(Opcode::CallN { dst: void, fun: RefFun(ctor), args });
    ops.push(Opcode::Throw { exc: err });
    let skip = ops.len() as i32 - 1;
    if let Opcode::JNotNull { offset, .. } = &mut ops[0] { *offset = skip; }
    insert_ops_at(f, 1, ops)?;
    eprintln!("inject_named_call_error: a call to a missing method names the method");
    Ok(())
}

/// a content field as the game's messages have it: "hitboxStatsId" is "Hitbox Stats", and an
/// object's own stats are plain "Stats"
fn field_words(field: &str) -> String {
    let field = field.strip_suffix("Id").unwrap_or(field);
    let mut words = String::new();
    for c in field.strip_prefix("object").unwrap_or(field).chars() {
        if words.is_empty() { words.push(c.to_ascii_uppercase()); continue }
        if c.is_ascii_uppercase() { words.push(' '); }
        words.push(c);
    }
    words
}

/// a content script goes by its mod's id and its own, `marth/marthScript`, wherever an error names it
pub(crate) fn inject_script_origins(code: &mut Bytecode, str_add: usize) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let class = "pxf.structs.PXFResource";
    let parse = require_fn(code, "parseScript", Some("pxf.api.$ApiScript"))?;
    let (id, resource_t) = (require_field(code, class, "id")?, require_type(code, class)?);
    let slash = RefGlobal(add_string_const(code, "/"));
    let at = function_index_by_findex(code, parse).ok_or_else(|| anyhow::anyhow!("no script parser"))?;
    let f = &mut code.functions[at];
    // the script's text, the name it goes by, and the mod it is from
    let (name, from) = (Reg(1), Reg(2));
    if f.regs.get(1).map(|t| t.0) != Some(ty::string()) || f.regs.get(2).map(|t| t.0) != Some(resource_t) {
        anyhow::bail!("the script parser takes other arguments");
    }
    let mut a = Asm::new(f.regs.len() as u32);
    let (whole, part) = (a.reg(ty::string()), a.reg(ty::string()));
    let plain = a.label();
    a.jnull(name, plain);
    a.jnull(from, plain);
    a.op(Opcode::Field { dst: whole, obj: from, field: RefField(id) });
    a.jnull(whole, plain);
    a.op(Opcode::GetGlobal { dst: part, global: slash });
    a.op(Opcode::Call2 { dst: whole, fun: RefFun(str_add), arg0: whole, arg1: part });
    a.op(Opcode::Call2 { dst: name, fun: RefFun(str_add), arg0: whole, arg1: name });
    a.place(plain);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_front(f, ops);
    eprintln!("inject_script_origins: an error names the mod its script is from");
    Ok(())
}

/// A piece of content the game cannot load is said the way newer builds of the game say it. A
/// script it names that is not there: `[author::hero.hero] Character Hitbox Stats file "x" could
/// not be found.` One that fails as it is read is named, and the rest of its file still loads:
/// "Content Import Error: hero (...) in hero". A build that says them itself is left as it is.
pub(crate) fn inject_content_errors(code: &mut Bytecode, str_add: usize) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt};
    let (class, statics) = ("pxf.structs.PXFResource", "pxf.structs.$PXFResource");
    if find_type(code, statics).is_some_and(|t| find_field(code, t, "formatContentImportErrorMessage").is_some()) {
        eprintln!("inject_content_errors: the game says these itself");
        return Ok(());
    }
    let missing = require_fn(code, "scriptMissingError", Some(class))?;
    let import = require_fn(code, "importContent", Some(class))?;
    let log_error = require_fn(code, "logError", Some(class))?;
    let namespace = require_fn(code, "get_Namespace", Some("pxf.io.AbstractResource"))?;
    let to_text = require_fn(code, "string", Some("$Std"))?;
    let (char_at, upper) = (require_fn(code, "charAt", Some("String"))?, require_fn(code, "toUpperCase", Some("String"))?);
    let length = require_field(code, "String", "length")?;
    let (id_f, parent) = (require_field(code, class, "id")?, require_field_typed(code, class, "parent")?);
    let ii = function_index_by_findex(code, import).ok_or_else(|| anyhow::anyhow!("no content import"))?;
    // the content is the import's argument: a record with an `id` and a `type`
    let record = |code: &Bytecode, t: usize| match &code.types[t] {
        hlbc::types::Type::Virtual { fields } => fields.iter().map(|f| s(code, f.name).to_string()).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let content_fields = record(code, code.functions[ii].regs[1].0);
    let content_f = |n: &str| content_fields.iter().position(|f| f == n).ok_or_else(|| anyhow::anyhow!("the content import takes no content with a {n}"));
    let (content_id, content_type) = (content_f("id")?, content_f("type")?);
    // each report of a missing script, with the words for the field that named it, read just before
    let mut sites: Vec<(usize, String)> = Vec::new();
    for (i, op) in code.functions[ii].ops.iter().enumerate() {
        let Opcode::Call2 { fun, arg1: name, .. } = op else { continue };
        if fun.0 != missing { continue }
        let Some(Opcode::Field { dst, obj, field }) = i.checked_sub(1).map(|b| &code.functions[ii].ops[b]) else { anyhow::bail!("a missing script is not read from a field") };
        let of = record(code, code.functions[ii].regs[obj.0 as usize].0);
        let Some(field) = of.get(field.0).filter(|_| dst == name) else { anyhow::bail!("a missing script's field has no name") };
        sites.push((i, field_words(field)));
    }
    if sites.is_empty() { anyhow::bail!("the content import reports no missing script"); }
    // where a content is imported: the call, then what is done with it once it is in
    let (ci, call) = code.functions.iter().enumerate()
        .find_map(|(fi, f)| f.ops.iter().position(|op| matches!(op, Opcode::Call2 { fun, .. } if fun.0 == import)).map(|i| (fi, i)))
        .ok_or_else(|| anyhow::anyhow!("nothing imports content"))?;
    let after = code.functions[ci].ops[call..].iter().take(12).position(|op| matches!(op, Opcode::CallClosure { .. })).map(|n| call + n)
        .filter(|&n| matches!(code.functions[ci].ops.get(n + 1), Some(Opcode::JAlways { .. })))
        .ok_or_else(|| anyhow::anyhow!("the content import is not followed by what comes after it"))?;
    let Opcode::Call2 { arg0: owner, arg1: content, .. } = code.functions[ci].ops[call] else { unreachable!() };
    let sites: Vec<(usize, RefGlobal)> = sites.into_iter().map(|(at, words)| (at, RefGlobal(add_string_const(code, &format!(" {words} file \""))))).collect();
    let mut text = |t: &str| RefGlobal(add_string_const(code, t));
    let (open, colons, dot, close, space, end) = (text("["), text("::"), text("."), text("]"), text(" "), text("\" could not be found."));
    let (failed, with, inside) = (text("Content Import Error: "), text(" ("), text(") in "));
    let zero = RefInt(add_int(code, 0));

    let f = &mut code.functions[ii];
    let base = add_regs(f, &[ty::string(), ty::string(), parent.1, ty::string(), ty::string(), ty::int(), ty::int()]);
    let [said, part, by, kind, letter, at_letter, letters] = std::array::from_fn(|k| Reg(base + k as u32));
    for &(at, words) in sites.iter().rev() {
        let Opcode::Call2 { dst, arg0, arg1: name, .. } = f.ops[at] else { unreachable!() };
        f.ops[at] = Opcode::Call2 { dst, fun: RefFun(log_error), arg0, arg1: said };
        let mut a = Asm::new(f.regs.len() as u32);
        let join = |a: &mut Asm, arg1: Reg| a.op(Opcode::Call2 { dst: said, fun: RefFun(str_add), arg0: said, arg1 });
        let say = |a: &mut Asm, global: RefGlobal| { a.op(Opcode::GetGlobal { dst: part, global }); join(a, part); };
        let (alone, each, same, done) = (a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: said, global: open });
        a.op(Opcode::GetThis { dst: by, field: RefField(parent.0) });
        a.jnull(by, alone);
        a.op(Opcode::Call1 { dst: part, fun: RefFun(namespace), arg0: by });
        join(&mut a, part);
        a.place(alone);
        say(&mut a, colons);
        a.op(Opcode::GetThis { dst: part, field: RefField(id_f) });
        join(&mut a, part);
        say(&mut a, dot);
        a.op(Opcode::Field { dst: part, obj: Reg(1), field: RefField(content_id) });
        join(&mut a, part);
        say(&mut a, close);
        // the content's type in words: "customGameObject" is " Custom Game Object"
        a.op(Opcode::Field { dst: kind, obj: Reg(1), field: RefField(content_type) });
        a.op(Opcode::NullCheck { reg: kind });
        a.op(Opcode::Field { dst: letters, obj: kind, field: RefField(length) });
        a.op(Opcode::Int { dst: at_letter, ptr: zero });
        say(&mut a, space);
        a.op(Opcode::Call2 { dst: letter, fun: RefFun(char_at), arg0: kind, arg1: at_letter });
        a.op(Opcode::Call1 { dst: letter, fun: RefFun(upper), arg0: letter });
        join(&mut a, letter);
        a.op(Opcode::Incr { dst: at_letter });
        a.place_loop(each);
        a.jsgte(at_letter, letters, done);
        a.op(Opcode::Call2 { dst: letter, fun: RefFun(char_at), arg0: kind, arg1: at_letter });
        a.op(Opcode::Call1 { dst: part, fun: RefFun(upper), arg0: letter });
        a.op(Opcode::Incr { dst: at_letter });
        a.jnoteq(part, letter, same);
        say(&mut a, space);
        a.place(same);
        join(&mut a, letter);
        a.jalways(each);
        a.place(done);
        say(&mut a, words);
        join(&mut a, name);
        say(&mut a, end);
        insert_ops_at(f, at, a.finish().0)?;
    }

    let f = &mut code.functions[ci];
    let base = add_regs(f, &[ty::dynamic(), ty::string(), ty::string(), ty::void()]);
    let (exc, said, part, void) = (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3));
    let join = |arg1: Reg| Opcode::Call2 { dst: said, fun: RefFun(str_add), arg0: said, arg1 };
    let caught = vec![
        Opcode::GetGlobal { dst: said, global: failed },
        Opcode::Field { dst: part, obj: content, field: RefField(content_id) },
        join(part),
        Opcode::GetGlobal { dst: part, global: with },
        join(part),
        Opcode::Call1 { dst: part, fun: RefFun(to_text), arg0: exc },
        join(part),
        Opcode::GetGlobal { dst: part, global: inside },
        join(part),
        Opcode::Field { dst: part, obj: owner, field: RefField(id_f) },
        join(part),
        Opcode::Call2 { dst: void, fun: RefFun(log_error), arg0: owner, arg1: said },
    ];
    let mut tail = vec![Opcode::EndTrap { exc }, Opcode::JAlways { offset: caught.len() as i32 }];
    tail.extend(caught);
    insert_ops_at(f, after + 1, tail)?;
    // (over the import, what comes after it, the end of the trap and the jump)
    insert_ops_at(f, call, vec![Opcode::Trap { exc, offset: (after + 1 - call) as i32 + 2 }])?;
    eprintln!("inject_content_errors: content that cannot be loaded is named ({} script site(s))", sites.len());
    Ok(())
}

/// Everything the `more-hscript-errors` injection does, for `doctor` to try on a build.
pub(crate) fn inject_more_hscript_errors(code: &mut Bytecode) -> anyhow::Result<()> {
    let str_add = require_fn(code, "__add__", Some("$String"))?;
    inject_logging_override(code)?;
    inject_console_display_override(code)?;
    inject_console_batched_layout(code)?;
    inject_named_call_error(code, str_add)?;
    inject_script_origins(code, str_add)?;
    inject_content_errors(code, str_add)
}

/// Mirror EVERY engine error onto the harness socket as a `SCRIPTERR:` line by prepending
/// a socket write to the engine's one error-reporting function. All script-error catches
/// (one-shot eval, per-frame functions, keyframe scripts, the lifecycle runners) funnel
/// through it, so one front-insertion covers them all, and the same errors keep going to
/// the in-game console as before. `reg0` is the
/// message String. Guarded by a g_sock null-check (no-op before the harness connects).
#[allow(clippy::too_many_arguments)]
/// Refuse to play an animation the entity does not have, and SAY SO, instead of crashing.
///
/// Asked for an animation it does not carry, the engine leaves the object with NO animation and
/// dies on the next frame the camera bounds it -- a null access deep in the camera, with nothing
/// said about which script asked for what. The match just ends.
///
/// That is a content mistake, and content mistakes are what a mod developer spends the day
/// making: a renamed animation, a label that became its own animation, a typo. Peptide exists to
/// make them findable, so the patched engine checks the name first, reports it down the same
/// channel every other script error uses, and leaves the object on the animation it was already
/// playing. The move looks wrong, which is a bug you can see and fix, rather than a crash.
///
/// Prepended to the scripting api's `playAnimation`, which is the one door every script goes
/// through. The check asks the engine's own animation lookup, so it agrees with the play by
/// construction. Reg 5 is the function's own Bool scratch, written before the body first uses it.
pub(crate) fn inject_animation_guard(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    str_add: usize, nl_g: usize, sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let play = require_fn(code, "playAnimation", Some("pxf.api.EntityApi"))?;
    let has = require_fn(code, "hasAnimation", Some("pxf.api.EntityApi"))?;
    let fidx = function_index_by_findex(code, play)
        .ok_or_else(|| anyhow::anyhow!("EntityApi.playAnimation@{play} not found"))?;
    let prefix_g = add_string_const(code,
        "SCRIPTERR: playAnimation: this entity has no animation named ");
    let f = &mut code.functions[fidx];
    let (this, name, r_ok) = (Reg(0), Reg(1), Reg(5)); // reg5: the function's own Bool scratch
    let base = add_regs(f, &[sock_t, out_t, str_t, str_t, enc_t, ty::void()]);
    let (r_sock, r_out, r_nl, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let mut ops = vec![
        Opcode::Call2 { dst: r_ok, fun: RefFun(has), arg0: this, arg1: name },  // 0
        Opcode::JTrue { cond: r_ok, offset: 0 },                                // 1 -> play it
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },           // 2
        Opcode::JNull { reg: r_sock, offset: 0 },                               // 3 -> nobody listening
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },  // 4
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(prefix_g) },          // 5
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: name }, // 6
        Opcode::GetGlobal { dst: r_nl, global: RefGlobal(nl_g) },               // 7
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_nl }, // 8
        Opcode::Null { dst: r_null },                                           // 9
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 10
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },          // 11
        // leave the entity on whatever it was already playing
        Opcode::Ret { ret: Reg(2) },                                            // 12
    ];
    let ret_at = 12i32;
    let after = ops.len() as i32; // first original op
    if let Opcode::JTrue { offset, .. } = &mut ops[1] { *offset = after - 1 - 1; }
    if let Opcode::JNull { offset, .. } = &mut ops[3] { *offset = ret_at - 3 - 1; }
    insert_ops_front(f, ops);
    eprintln!(
        "inject_animation_guard: playAnimation@{play} now checks hasAnimation@{has} first — an \
         animation the entity does not have is reported and skipped instead of crashing the match"
    );
    Ok(())
}

/// Mirror what a script SAYS onto the harness socket as a `SCRIPTLOG:` line.
///
/// A converted script logs to say what it is doing -- "Telly Vision initialized" -- and that
/// went to the in-game console and nowhere else. From outside the game there was no way to
/// see it, which is the difference between debugging a projectile and guessing at one: a
/// probe put inside one to find out whether its update runs came back silent, and silence
/// there means nothing at all, because the log was never going to arrive either way.
///
/// Same shape as the error mirror above and the same chokepoint discipline: one front
/// insertion on the single function every log goes through, guarded on the socket being
/// connected, and the in-game console still gets its copy.
pub(crate) fn inject_log_socket_mirror(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    str_add: usize, nl_g: usize, sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let tilde_log = require_fn(code, "log", Some("pxf.core.$Tildebugger"))?;
    let fidx = function_index_by_findex(code, tilde_log)
        .ok_or_else(|| anyhow::anyhow!("log@{tilde_log} not found"))?;
    let scriptlog_g = add_string_const(code, "SCRIPTLOG: ");
    let f = &mut code.functions[fidx];
    let msg_reg = Reg(0);
    let base = add_regs(f, &[sock_t, out_t, str_t, str_t, enc_t, ty::void()]);
    let (r_sock, r_out, r_name, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let mut ops = vec![
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },
        Opcode::JNull { reg: r_sock, offset: 0 },
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(scriptlog_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: msg_reg },
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) },
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name },
        Opcode::Null { dst: r_null },
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null },
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },
    ];
    let skip = ops.len() as i32;
    if let Opcode::JNull { offset, .. } = &mut ops[1] { *offset = skip - 1 - 1; }
    insert_ops_front(f, ops);
    eprintln!(
        "inject_log_socket_mirror: SCRIPTLOG socket mirror prepended; what a script says now \
         reaches the harness as well as the in-game console"
    );
    Ok(())
}

/// The last thing said over the link: the game is about to end its process, by its own quit or its window's close. What
/// launched it then knows that it is over, and sees that the process does end. (a link that is down is no reason to stay)
pub(crate) fn inject_goodbye(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize, dyn_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let ends = find_native(code, "sys_exit").ok_or_else(|| anyhow::anyhow!("the game's exit is not where it was"))?;
    let bye_g = add_string_const(code, "BYE\n");
    for (name, of) in [("quitGame", "fraymakers.menu.Title"), ("runMainLoop", "hxd.$System")] {
        let findex = require_fn(code, name, Some(of))?;
        let fidx = function_index_by_findex(code, findex).ok_or_else(|| anyhow::anyhow!("{name} not found"))?;
        let f = &mut code.functions[fidx];
        let at: Vec<usize> = f.ops.iter().enumerate().filter(|(_, op)| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == ends)).map(|(i, _)| i).collect();
        anyhow::ensure!(!at.is_empty(), "{name} does not end the game");
        let base = add_regs(f, &[sock_t, out_t, str_t, enc_t, ty::void(), dyn_t]);
        let (r_sock, r_out, r_msg, r_null, r_ret, r_exc) = (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
        let said = [
            Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },
            Opcode::JNull { reg: r_sock, offset: 7 },                              // no link: straight on
            Opcode::Trap { exc: r_exc, offset: 6 },                                // the link is down: straight on
            Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) },
            Opcode::GetGlobal { dst: r_msg, global: RefGlobal(bye_g) },
            Opcode::Null { dst: r_null },
            Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null },
            Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },
            Opcode::EndTrap { exc: r_exc },
        ];
        insert_blocks(f, at.into_iter().map(|i| (i, said.to_vec())).collect());
    }
    Ok(())
}

pub(crate) fn inject_error_socket_mirror(
    code: &mut Bytecode, g_sock: usize, out_field: usize, write_str: usize, flush: usize,
    str_add: usize, nl_g: usize, sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let tilde_error = require_fn(code, "error", Some("pxf.core.$Tildebugger"))?;
    let fidx = function_index_by_findex(code, tilde_error)
        .ok_or_else(|| anyhow::anyhow!("Tildebugger.error@{tilde_error} not found"))?;
    let scripterr_g = add_string_const(code, "SCRIPTERR: ");
    // test aid: where each one was thrown, and who was told of it, on the lines after it
    let mut traces = Vec::new();
    if std::env::var("PEPTIDE_ERROR_STACK").is_ok_and(|v| v == "1") {
        let of = Some("haxe._CallStack.$CallStack_Impl_");
        let text = require_fn(code, "toString", of)?;
        for name in ["exceptionStack", "callStack"] {
            let findex = require_fn(code, name, of)?;
            let at = function_index_by_findex(code, findex).ok_or_else(|| anyhow::anyhow!("{name}@{findex} not found"))?;
            traces.push((findex, code.functions[at].regs[0].0, name == "exceptionStack", text));
        }
    }
    let list_t = find_type(code, "hl.types.ArrayObj").ok_or_else(|| anyhow::anyhow!("ArrayObj not found"))?;
    let f = &mut code.functions[fidx];
    // reg0 is the error message (String) — prepend runs before the original body touches it.
    let msg_reg = Reg(0);
    let base = add_regs(f, &[sock_t, out_t, str_t, str_t, enc_t, ty::void()]);
    let (r_sock, r_out, r_name, r_msg, r_null, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    let mut ops = vec![
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },          // 0
        Opcode::JNull { reg: r_sock, offset: 0 },                              // 1 -> skip (not connected yet)
        Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) }, // 2
        Opcode::GetGlobal { dst: r_msg, global: RefGlobal(scripterr_g) },       // 3  "SCRIPTERR: "
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: msg_reg }, // 4  + message
        Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) },             // 5  "\n"
        Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name }, // 6  + "\n"
        Opcode::Null { dst: r_null },                                          // 7
        Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_msg, arg2: r_null }, // 8
        Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out },         // 9
    ];
    for (findex, arg_t, takes, text) in traces {
        let t = add_regs(f, &[list_t, if takes { arg_t } else { list_t }]);
        let (r_list, r_arg) = (Reg(t), Reg(t + 1));
        let mut say = Vec::new();
        if takes {
            say.push(Opcode::Null { dst: r_arg });
            say.push(Opcode::Call1 { dst: r_list, fun: RefFun(findex), arg0: r_arg });
        } else {
            say.push(Opcode::Call0 { dst: r_list, fun: RefFun(findex) });
        }
        say.push(Opcode::Call1 { dst: r_name, fun: RefFun(text), arg0: r_list });
        say.push(Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name });
        say.push(Opcode::GetGlobal { dst: r_name, global: RefGlobal(nl_g) });
        say.push(Opcode::Call2 { dst: r_msg, fun: RefFun(str_add), arg0: r_msg, arg1: r_name });
        let at = ops.len() - 3;
        ops.splice(at..at, say);
    }
    let skip = ops.len() as i32;
    if let Opcode::JNull { offset, .. } = &mut ops[1] { *offset = skip - 1 - 1; }
    insert_ops_front(f, ops);
    eprintln!(
        "inject_error_socket_mirror: SCRIPTERR socket mirror prepended to Tildebugger.error@{tilde_error}; every engine/script error now also hits the Peptide TCP stream"
    );
    Ok(())
}

/// Set g_ready=true at the start of the main menu's constructor AND send a marker over
/// the harness socket so we can see when the menu is built (= content loaded).
#[allow(clippy::too_many_arguments)]
pub(crate) fn inject_ready_flag(
    code: &mut Bytecode, ctor_findex: usize, g_ready: usize, g_sock: usize,
    out_field: usize, write_str: usize, flush: usize, marker_g: usize,
    sock_t: usize, out_t: usize, str_t: usize, enc_t: usize,
) -> anyhow::Result<()> {
    // the loader's start: spawns the worker thread that drains the custom-content
    // load queue. Its function index drifts every recompile (a pinned one once pointed
    // at an unrelated function and crashed), so resolve by name.
    let ttm_init = find_fn(code, "init", Some("pxf.io.$ThreadTaskManager"))
        .ok_or_else(|| anyhow::anyhow!("ThreadTaskManager.init not found"))?;
    // the loader is started only if nothing has started it: a second start is a second worker
    // on the one queue, and two loads decoding at once is something the game never does
    let ttm_t = require_type(code, "pxf.io.$ThreadTaskManager")?;
    let workers_f = require_field(code, "pxf.io.$ThreadTaskManager", "workers")?;
    let array_t = require_type(code, "hl.types.ArrayObj")?;
    let ttm_g = function_index_by_findex(code, ttm_init)
        .and_then(|i| {
            let f = &code.functions[i];
            f.ops.iter().find_map(|op| match op {
                Opcode::GetGlobal { dst, global } if f.regs[dst.0 as usize].0 == ttm_t => Some(*global),
                _ => None,
            })
        })
        .ok_or_else(|| anyhow::anyhow!("the loader's own state is not reached where it starts"))?;
    let zero = hlbc::types::RefInt(add_int(code, 0));
    let fidx = function_index_by_findex(code, ctor_findex)
        .ok_or_else(|| anyhow::anyhow!("ctor @{ctor_findex} not found"))?;
    let f = &mut code.functions[fidx];
    let started = add_regs(f, &[ttm_t, array_t, ty::int(), ty::int()]);
    let (r_ttm, r_workers, r_count, r_zero) = (Reg(started), Reg(started + 1), Reg(started + 2), Reg(started + 3));
    let base = add_regs(f, &[ty::boolean(), sock_t, out_t, str_t, enc_t, ty::void()]);
    let (r_b, r_sock, r_out, r_str, r_enc, r_ret) =
        (Reg(base), Reg(base + 1), Reg(base + 2), Reg(base + 3), Reg(base + 4), Reg(base + 5));
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let mut ops = vec![
        // Our injected boot path skips the screen that normally starts custom-content
        // loading. Loading custom content only queues tasks; the loader's worker thread
        // drains them, and it is normally started during engine init. We start it here
        // (when nothing has), so the worker exists to drain our queued .fra loads even
        // if the headless boot path skipped the normal init. (Verified: without it the
        // `k` pool-key dump showed only private::common, never custom. the call chain is
        // in docs/ENGINE_INTERNALS.local.md.)
        Opcode::GetGlobal { dst: r_ttm, global: ttm_g },
        Opcode::Field { dst: r_workers, obj: r_ttm, field: RefField(workers_f) },
        Opcode::NullCheck { reg: r_workers },
        Opcode::Field { dst: r_count, obj: r_workers, field: RefField(0) },
        Opcode::Int { dst: r_zero, ptr: zero },
        Opcode::JSLt { a: r_zero, b: r_count, offset: 1 }, // one is running: leave it be
        Opcode::Call0 { dst: r_ret, fun: RefFun(ttm_init) },
        // FAST BOOT: do NOT start the local custom-content load here: that scanned custom/ and loaded
        // EVERY custom character (the slow "loading all custom content" screen). We only
        // need the ONE char `s` requests, which the `s`/`l` self-bootstrap loads
        // synchronously on demand. Base/global content (vfx, stages, assists) is loaded
        // by the normal config boot, not UGC, so it's unaffected. (Was: Call0 load_ugc.)
        Opcode::Bool { dst: r_b, value: hlbc::types::ValBool(true) },
        Opcode::SetGlobal { global: RefGlobal(g_ready), src: r_b },
        Opcode::GetGlobal { dst: r_sock, global: RefGlobal(g_sock) },
    ];
    let idx_jnull = ops.len();
    ops.push(Opcode::JNull { reg: r_sock, offset: 0 }); // no socket -> skip send
    ops.push(Opcode::Field { dst: r_out, obj: r_sock, field: RefField(out_field) });
    ops.push(Opcode::GetGlobal { dst: r_str, global: RefGlobal(marker_g) });
    ops.push(Opcode::Null { dst: r_enc });
    ops.push(Opcode::Call3 { dst: r_ret, fun: RefFun(write_str), arg0: r_out, arg1: r_str, arg2: r_enc });
    ops.push(Opcode::Call1 { dst: r_ret, fun: RefFun(flush), arg0: r_out });
    let n = ops.len() as i32;
    if let Opcode::JNull { offset, .. } = &mut ops[idx_jnull] { *offset = n - idx_jnull as i32 - 1; }
    let _ = (out_t, str_t, enc_t);
    insert_ops_front(f, ops);
    eprintln!("inject_ready_flag: patched ctor @{ctor_findex}");
    Ok(())
}

/// M1: inject `throw "HARNESS_PROBE_OK"` at the very start of a function, to
/// prove (a) opcode injection round-trips, (b) the function executes at boot.
pub(crate) fn probe_edit(code: &mut Bytecode, target_findex: usize) -> anyhow::Result<()> {
    ty::resolve(code)?;
    // Add our marker string to the constant pool (appended -> no index shifts).
    let marker = "HARNESS_PROBE_OK";
    let str_idx = code.strings.len();
    code.strings.push(hlbc::Str::from(marker));
    eprintln!("added string #{str_idx} = {marker:?}");

    let fidx = function_index_by_findex(code, target_findex)
        .ok_or_else(|| anyhow::anyhow!("function findex {target_findex} not found"))?;
    let f = &mut code.functions[fidx];
    eprintln!(
        "patching fn idx {fidx} (findex {}), name#{}, {} regs, {} ops",
        f.findex.0,
        f.name.0,
        f.regs.len(),
        f.ops.len()
    );

    // Reuse an existing String-typed register if present (type 13 == String),
    // else add a new one.
    let str_reg = match f.regs.iter().position(|t| t.0 == 13) {
        Some(i) => i as u32,
        None => {
            let i = f.regs.len() as u32;
            f.regs.push(hlbc::types::RefType(ty::string()));
            i
        }
    };
    eprintln!("using String reg {str_reg}");

    // Prepend: String rN = "HARNESS_PROBE_OK"; Throw rN
    let inject = vec![
        Opcode::String {
            dst: Reg(str_reg),
            ptr: RefString(str_idx),
        },
        Opcode::Throw {
            exc: Reg(str_reg),
        },
    ];
    insert_ops_front(f, inject);
    eprintln!("injected ops at front; now {} ops", f.ops.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_content_field_is_said_in_words() {
        for (field, words) in [("scriptId", "Script"), ("objectStatsId", "Stats"), ("hitboxStatsId", "Hitbox Stats"), ("animationStatsId", "Animation Stats"), ("costumesId", "Costumes")] {
            assert_eq!(super::field_words(field), words);
        }
    }
}

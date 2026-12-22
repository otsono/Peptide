//! The patch's netplay parts: rollback, its resends and acknowledgements, and the replay it skips.

use super::*;

/// Sounds carry on through a rollback. A sound that began on a frame the match has to replay is
/// stopped and begun again by the replay. Unpatched, it begins again from its start, so one
/// sound can be heard starting over several times. Patched, the replayed sound is put where it
/// would be had it never stopped. Sound only: nothing the match computes reads it, so it is
/// safe against a player without it. Applies to the online match and the local one that rolls
/// back the same way.
pub(crate) fn inject_rollback_audio(code: &mut Bytecode) -> anyhow::Result<()> {
    // two maps for every match class: when each sound started, and the sounds a rollback stopped
    let map_t = require_type(code, "haxe.ds.StringMap")?;
    code.globals.push(hlbc::types::RefType(map_t));
    code.globals.push(hlbc::types::RefType(map_t));
    let (g_start, g_stopped) = (code.globals.len() - 2, code.globals.len() - 1);
    let mut done = 0;
    for class in ["pxf.core.RollbackNetworkMatch", "pxf.core.SimulatedRollbackNetworkMatch"] {
        match inject_rollback_audio_resume(code, class, g_start, g_stopped) {
            Ok(()) => done += 1,
            Err(e) => eprintln!("inject_rollback_audio: skipped for {class} ({e})"),
        }
    }
    if done == 0 {
        anyhow::bail!("nothing could be patched");
    }
    Ok(())
}

/// Rollback improvements: changes to how a match that rolls back behaves on THIS machine.
/// Opt-in (`PEPTIDE_ROLLBACK_IMPROVEMENTS=1` at patch time, which `peptide session --rollback`
/// and the launch screen's checkbox set). Off, the patch is byte for byte what it was.
///
/// Everything in here has to leave the simulation alone: the same inputs must give the same
/// state as an unpatched game, or a match against one desyncs. What is in it today:
///
/// - **a right guess is not replayed** (`inject_rollback_skip_replay`). This one changes WHEN
///   the simulation runs; the online match's rollback is a separate copy of the local one's.
/// - **injected controls are remembered per frame** (`inject_rollback_input_memory`), so a
///   session's own inputs replay as real ones do.
///
/// It applies to an online match and to the local one that rolls back the same way
/// (`netcode = 3`). The engine-side detail is in docs/ENGINE_INTERNALS.local.md.
pub(crate) fn inject_rollback_improvements(code: &mut Bytecode) -> anyhow::Result<()> {
    // a table of what each frame was simulated with, shared by the changes below
    let tab_t = require_type(code, "haxe.ds.IntMap")?;
    code.globals.push(hlbc::types::RefType(tab_t));
    let g_tab = code.globals.len() - 1;
    {
        let functions = code.functions.clone();
        if let Err(e) = inject_rollback_input_memory(code, g_tab) {
            code.functions = functions;
            eprintln!("inject_rollback_improvements: injected inputs are not remembered per frame ({e})");
        }
    }
    if std::env::var("PEPTIDE_ROLLBACK_SIM_STALL").map(|v| v == "1").unwrap_or(false) {
        match inject_rollback_sim_stall(code) {
            Ok(()) => eprintln!("connect_edit: the local match can be made to wait for inputs (test aid)"),
            Err(e) => eprintln!("inject_rollback_improvements: the local match cannot be stalled ({e})"),
        }
    }
    if std::env::var("PEPTIDE_ROLLBACK_SIM_RANDOM").map(|v| v == "1").unwrap_or(false) {
        match inject_rollback_sim_random(code) {
            Ok(()) => eprintln!("connect_edit: the local match confirms its frames late (test aid)"),
            Err(e) => eprintln!("inject_rollback_improvements: the local match still confirms in step ({e})"),
        }
    }
    // the replay skip: on unless PEPTIDE_ROLLBACK_SKIP=0 (for telling the two changes apart)
    if std::env::var("PEPTIDE_ROLLBACK_SKIP").map(|v| v != "0").unwrap_or(true) {
        let opts = SkipOpts {
            cap: std::env::var("PEPTIDE_ROLLBACK_SKIP_CAP").ok().and_then(|v| v.parse().ok()).unwrap_or(SKIP_CAP),
            verify: std::env::var("PEPTIDE_ROLLBACK_SKIP_VERIFY").map(|v| v == "1").unwrap_or(false),
            audit: std::env::var("PEPTIDE_ROLLBACK_SKIP_VERIFY").map(|v| v == "2" || v == "3").unwrap_or(false),
            dump: std::env::var("PEPTIDE_ROLLBACK_SKIP_VERIFY").map(|v| v == "3").unwrap_or(false),
            states: std::env::var("PEPTIDE_ROLLBACK_SKIP_STATES").ok().and_then(|v| v.parse().ok()).unwrap_or(SKIP_STATES).max(1),
        };
        let mut skipping = 0;
        for class in ["pxf.core.RollbackNetworkMatch", "pxf.core.SimulatedRollbackNetworkMatch"] {
            // a class is patched whole or not at all: a half-applied skip would be a wrong one
            let (functions, ints) = (code.functions.clone(), code.ints.len());
            match inject_rollback_skip_replay(code, class, g_tab, &opts) {
                Ok(()) => skipping += 1,
                Err(e) => {
                    code.functions = functions;
                    code.ints.truncate(ints);
                    eprintln!("inject_rollback_improvements: replay skip left out for {class} ({e})");
                }
            }
        }
        // states saved ahead can fall further behind than a removed object is kept around for,
        // and a rollback to one would bring back something already torn down: with more than
        // one, removed objects are kept for as long as the oldest state can lag
        if skipping > 0 && opts.states > 1 {
            let ticks = std::env::var("PEPTIDE_DISPOSE_WINDOW").ok().and_then(|v| v.parse().ok()).unwrap_or((opts.cap * opts.states + 16).max(48));
            match inject_dispose_window(code, ticks) {
                Ok(()) => eprintln!("connect_edit: rollback improvements: a removed object is kept {ticks} ticks"),
                Err(e) => anyhow::bail!("states saved ahead need removed objects kept longer ({e})"),
            }
        }
        if skipping > 0 {
            eprintln!("connect_edit: rollback improvements: a replay of rightly guessed frames is skipped ({skipping} class(es), a state every {} frames, {} kept{})",
                opts.cap, opts.states, if opts.verify { ", verify only" } else if opts.audit { ", audited" } else { "" });
        }
    }
    Ok(())
}

/// How far the newest saved state may fall behind the confirmed frame before another is saved
/// (or, with no room for one, a rollback is taken anyway). A wrong guess replays from a saved
/// state, so this bounds the extra frames it has to replay (see `inject_rollback_skip_replay`).
pub(crate) const SKIP_CAP: i32 = 8;
/// How many saved states are kept at most: the one the engine keeps, and the ones saved ahead
/// of it, so a wrong guess replays from a recent state and the catch-up rollback a single state
/// needs is not taken. a rollback can then start from further back than the engine's own ever
/// does, so with more than one state removed objects are kept around longer before they are
/// torn down (`inject_dispose_window`; checked to leave every frame's checksum as it was).
pub(crate) const SKIP_STATES: i32 = 4;

pub(crate) struct SkipOpts {
    cap: i32,
    /// take every rollback as before, and count the frames where a skip would have left a
    /// different state than the replay did (`PEPTIDE_ROLLBACK_SKIP_VERIFY=1`). for proving the
    /// skip, never for play.
    verify: bool,
    /// skip for real, and when a rollback is next taken, count the frames a skip confirmed whose
    /// replay now leaves a different state (`PEPTIDE_ROLLBACK_SKIP_VERIFY=2`). the other half of
    /// the proof: verify shows a skip would be right, this shows the skips taken were.
    audit: bool,
    /// auditing, and a frame that differs is written out twice in the engine's own words (its
    /// frame dump): as the skip left it and as the replay did (`PEPTIDE_ROLLBACK_SKIP_VERIFY=3`).
    /// for finding WHAT differs. slow: every tick takes a dump.
    dump: bool,
    states: i32,
}

/// A removed object is kept `ticks` ticks before it is torn down, so a saved state up to that
/// old still finds everything it holds. The match sets the figure as each tick starts. It is one
/// of the game's own settings (the game raises it itself where it keeps states for longer), and
/// `rollback_parity.py --same-inputs --window=N` checks it changes no frame's checksum.
pub(crate) fn inject_dispose_window(code: &mut Bytecode, ticks: i32) -> anyhow::Result<()> {
    let fx = require_fn(code, "processTick", Some("pxf.core.Match"))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("a match has no tick"))?;
    let named = |code: &Bytecode, t: usize, field: usize| -> bool {
        match &code.types[t] {
            hlbc::types::Type::Virtual { fields } => fields.get(field).is_some_and(|x| s(code, x.name) == "disposalTimeout"),
            other => other.get_type_obj().and_then(|o| o.fields.get(field)).is_some_and(|x| s(code, x.name) == "disposalTimeout"),
        }
    };
    // the tick reads the figure off the settings: write it the way it is read
    let (global, via, field, set_t, mid_t) = {
        let f = &code.functions[fi];
        let (at, mid, field) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
            Opcode::Field { obj, field, .. } if named(code, f.regs[obj.0 as usize].0, field.0) => Some((i, *obj, *field)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick reads no such figure"))?;
        let (from, via) = f.ops[..at].iter().rev().find_map(|op| match op {
            Opcode::Field { dst, obj, field } if *dst == mid => Some((*obj, *field)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the settings are not reached"))?;
        let global = f.ops[..at].iter().rev().find_map(|op| match op {
            Opcode::GetGlobal { dst, global } if *dst == from => Some(*global),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the settings are not a global"))?;
        (global, via, field, f.regs[from.0 as usize].0, f.regs[mid.0 as usize].0)
    };
    let n = hlbc::types::RefInt(add_int(code, ticks));
    let f = &mut code.functions[fi];
    let base = add_regs(f, &[set_t, mid_t, ty::int()]);
    let (st, mid, r) = (Reg(base), Reg(base + 1), Reg(base + 2));
    insert_ops_front(f, vec![
        Opcode::GetGlobal { dst: st, global },
        Opcode::Field { dst: mid, obj: st, field: via },
        Opcode::Int { dst: r, ptr: n },
        Opcode::SetField { obj: mid, field, src: r },
    ]);
    Ok(())
}

/// Test aid: every pass through `frame` starts the match's random numbers over from one seed.
pub(crate) fn inject_fixed_seed(code: &mut Bytecode, frame: i32) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefGlobal};
    let (class, rng, statics) = ("pxf.core.Match", "pxf.util.Random", "pxf.util.$Random");
    let (rng_t, statics_t) = (require_type(code, rng)?, require_type(code, statics)?);
    let inst_f = require_field(code, statics, "instance")?;
    let frame_f = require_field(code, class, "elapsedFrames")?;
    let seed = require_fn(code, "setSeed", Some(rng))?;
    let g = code.functions.iter().find_map(|f| f.ops.iter().find_map(|op| match op {
        Opcode::GetGlobal { dst, global } if f.regs[dst.0 as usize].0 == statics_t => Some(*global),
        _ => None,
    })).ok_or_else(|| anyhow::anyhow!("the random numbers are not reached"))?;
    let word = RefGlobal(add_string_const(code, "peptide"));
    // which frame: a figure of the match that a rollback leaves alone, set from the console
    let at_f = require_field(code, class, "pushStateTime")?;
    let _ = frame;
    let fx = require_fn(code, "processTick", Some(class))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("a match has no tick"))?;
    let f = &mut code.functions[fi];
    let base = add_regs(f, &[ty::int(), ty::int(), statics_t, rng_t, ty::string(), ty::void(), ty::float()]);
    let r = |i: u32| Reg(base + i);
    insert_ops_front(f, vec![
        Opcode::GetThis { dst: r(0), field: RefField(frame_f) },
        Opcode::GetThis { dst: r(6), field: RefField(at_f) },
        Opcode::ToInt { dst: r(1), src: r(6) },
        Opcode::JNotEq { a: r(0), b: r(1), offset: 4 },
        Opcode::GetGlobal { dst: r(2), global: g },
        Opcode::Field { dst: r(3), obj: r(2), field: RefField(inst_f) },
        Opcode::GetGlobal { dst: r(4), global: word },
        Opcode::Call2 { dst: r(5), fun: RefFun(seed), arg0: r(3), arg1: r(4) },
    ]);
    // and from that frame on the controls a session injects are worked out from the frame
    // number alone: ten-frame turns, a mix of buttons held for the first six of each
    use crate::asm::Asm;
    use hlbc::types::RefInt;
    let fighter = "pxf.entity.Character";
    let (match_f, match_t) = field_and_type(code, fighter, "match")?;
    let now_f = find_field(code, match_t, "elapsedFrames").ok_or_else(|| anyhow::anyhow!("a match counts no frames"))?;
    let from_f = find_field(code, match_t, "pushStateTime").ok_or_else(|| anyhow::anyhow!("no figure to start from"))?;
    let fx = require_fn(code, "updateGameInput", Some(fighter))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no input update"))?;
    let c = |code: &mut Bytecode, v: i32| RefInt(add_int(code, v));
    let (i0, i1, i6, i10, mul, sh, bits) = (c(code, 0), c(code, 1), c(code, 6), c(code, 10), c(code, 40503), c(code, 5), c(code, 0x1BF));
    let (i8, i12, i_walk) = (c(code, 8), c(code, 12), c(code, std::env::var("PEPTIDE_FIXED_WALK").ok().and_then(|v| v.parse().ok()).unwrap_or(12)));
    let (body_f, body_t) = field_and_type(code, fighter, "body")?;
    let x_f = find_field(code, body_t, "x").ok_or_else(|| anyhow::anyhow!("a body has no place"))?;
    let f = &mut code.functions[fi];
    let (at, mask) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
        Opcode::GetGlobal { dst, .. } if f.regs[dst.0 as usize].0 == ty::int() => Some((i + 1, *dst)),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the input update injects nothing"))?;
    let mut a = Asm::new(f.regs.len() as u32);
    let (mt, fl, from, now, k, ph, n) = (a.reg(match_t), a.reg(ty::float()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()));
    let (end, rest, side) = (a.label(), a.label(), a.label());
    let (body, x, zero) = (a.reg(body_t), a.reg(ty::float()), a.reg(ty::float()));
    a.op(Opcode::Field { dst: mt, obj: Reg(0), field: RefField(match_f) });
    a.jnull(mt, end);
    a.op(Opcode::Field { dst: fl, obj: mt, field: RefField(from_f) });
    a.op(Opcode::ToInt { dst: from, src: fl });
    a.op(Opcode::Int { dst: n, ptr: i1 });
    a.jslt(from, n, end);
    a.op(Opcode::Field { dst: now, obj: mt, field: RefField(now_f) });
    a.jslt(now, from, end);
    a.op(Opcode::Sub { dst: now, a: now, b: from });
    a.op(Opcode::Int { dst: n, ptr: i10 });
    a.op(Opcode::SDiv { dst: k, a: now, b: n });
    a.op(Opcode::Mul { dst: ph, a: k, b: n });
    a.op(Opcode::Sub { dst: ph, a: now, b: ph });
    a.op(Opcode::Int { dst: n, ptr: i6 });
    a.jsgte(ph, n, rest);
    // the first turns walk the fighters together, so what follows lands
    a.op(Opcode::Int { dst: mask, ptr: i8 });
    a.op(Opcode::Int { dst: n, ptr: i_walk });
    a.jslt(k, n, side);
    a.op(Opcode::Int { dst: n, ptr: mul });
    a.op(Opcode::Mul { dst: k, a: k, b: n });
    a.op(Opcode::Int { dst: n, ptr: sh });
    a.op(Opcode::UShr { dst: k, a: k, b: n });
    a.op(Opcode::Int { dst: n, ptr: bits });
    a.op(Opcode::And { dst: mask, a: k, b: n });
    // "right" is toward the middle: a fighter on the right half has left and right swapped
    a.place(side);
    a.op(Opcode::Field { dst: body, obj: Reg(0), field: RefField(body_f) });
    a.jnull(body, end);
    a.op(Opcode::Field { dst: x, obj: body, field: RefField(x_f) });
    a.op(Opcode::Int { dst: n, ptr: i0 });
    a.op(Opcode::ToSFloat { dst: zero, src: n });
    a.jsgte(zero, x, end);
    a.op(Opcode::Int { dst: n, ptr: i12 });
    a.op(Opcode::And { dst: k, a: mask, b: n });
    a.op(Opcode::Int { dst: ph, ptr: i0 });
    a.jeq(k, ph, end);
    a.jeq(k, n, end);
    a.op(Opcode::Xor { dst: mask, a: mask, b: n });
    a.jalways(end);
    a.place(rest);
    a.op(Opcode::Int { dst: mask, ptr: i0 });
    a.place(end);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_at(f, at, ops)?;
    Ok(())
}

/// How many ticks an online match goes without a newly confirmed frame before it asks the other
/// players for the inputs it is missing (see `inject_rollback_resend`).
pub(crate) const RESEND_TICKS: i32 = 10;
/// How many ticks pass between one ask and the next while still nothing is confirmed. The first
/// ask is the one that gets a lost packet back; a repeat only matters when the ask itself was
/// lost, so it comes less often and a long wait sends less.
pub(crate) const RESEND_AGAIN_TICKS: i32 = 30;

/// The `rollback-resend` part: `inject_rollback_resend` at the usual wait and repeat, either
/// overridable for a test (`PEPTIDE_ROLLBACK_RESEND_TICKS`, `PEPTIDE_ROLLBACK_RESEND_AGAIN`).
pub(crate) fn inject_rollback_resend_part(code: &mut Bytecode) -> anyhow::Result<(i32, i32)> {
    let ticks = std::env::var("PEPTIDE_ROLLBACK_RESEND_TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(RESEND_TICKS).max(1);
    let again = std::env::var("PEPTIDE_ROLLBACK_RESEND_AGAIN").ok().and_then(|v| v.parse().ok()).unwrap_or(RESEND_AGAIN_TICKS).max(ticks);
    inject_rollback_resend(code, ticks, again)?;
    inject_rollback_resent_checksums(code)?;
    Ok((ticks, again))
}

/// An online match that has lost inputs gets them back quickly, where unpatched it stands still
/// for about three seconds.
///
/// Every packet of inputs repeats a few earlier frames, so one lost packet is covered by the
/// next. Lose more in a row than a packet repeats and a frame is missing that no later packet
/// carries: nothing past it can be confirmed, so both sides run to their prediction limit and
/// stop, and the game only asks for the missing frame on a slow timer. This changes when it
/// asks, not what the match computes (the same inputs reach the same frames, sooner).
///
/// The ask comes after `ticks` ticks with nothing newly confirmed, and again every `again`
/// ticks while that lasts. It is the game's own request, and an unpatched game answers it, so
/// this ends a wait on this side.
pub(crate) fn inject_rollback_resend(code: &mut Bytecode, ticks: i32, again: i32) -> anyhow::Result<()> {
    use hlbc::types::RefInt;
    let class = "pxf.client.ALobbyClient";
    // the ask: the period the client is made with
    let period_f = require_field(code, class, "RESEND_TIME")?;
    let ticks_i = RefInt(add_int(code, ticks));
    let fx = require_fn(code, "__constructor__", Some("pxf.client.$ALobbyClient"))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("the client's constructor has no body"))?;
    let f = &mut code.functions[fidx];
    let set = f.ops.iter().position(|op| match op {
        Opcode::SetThis { field, .. } => field.0 == period_f,
        Opcode::SetField { obj, field, .. } => obj.0 == 0 && field.0 == period_f,
        _ => false,
    }).ok_or_else(|| anyhow::anyhow!("the period is not set where the client is made"))?;
    let src = match &f.ops[set] {
        Opcode::SetThis { src, .. } | Opcode::SetField { src, .. } => *src,
        _ => unreachable!(),
    };
    match set.checked_sub(1).and_then(|i| f.ops.get_mut(i)) {
        Some(Opcode::Int { dst, ptr }) if *dst == src => *ptr = ticks_i,
        _ => anyhow::bail!("the period is not a plain number"),
    }
    // the next ask: where the check starts its count over after asking
    let timer_f = require_field(code, class, "m_resendTimer")?;
    let again_i = RefInt(add_int(code, again));
    let fx = require_fn(code, "checkResend", Some(class))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.checkResend has no body"))?;
    let f = &mut code.functions[fidx];
    let restart = f.ops.windows(2).position(|w| match w {
        [Opcode::GetThis { dst, field }, Opcode::SetThis { field: to, src }] => field.0 == period_f && to.0 == timer_f && dst == src,
        _ => false,
    }).ok_or_else(|| anyhow::anyhow!("the check does not start its count over the way it did"))?;
    if let Opcode::GetThis { dst, .. } = f.ops[restart] {
        f.ops[restart] = Opcode::Int { dst, ptr: again_i };
    }
    Ok(())
}

/// A frame sent again goes out with the checksum it went out with the first time. Each frame of a
/// packet carries the checksum of a frame settled long before it, and where that is kept is
/// written over with the frame's own once it settles. The game's answer to a player asking for a
/// frame allows for that and its packets of inputs do not, so a frame that reached the other
/// player only the second time was compared with another frame's checksum and called a desync.
/// Another player's game may not have this, so what arrives is only compared on the newest frame
/// of a packet, the one it was made for. A match that really is out of step stays out of step, so
/// the next packet says so.
pub(crate) fn inject_rollback_resent_checksums(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefFun, RefInt};
    let (client, stream, group, frame) = ("pxf.client.ALobbyClient", "pxf.net.PlayerDataSyncStream", "pxf.net.DataFrameGroup", "pxf.net.DataFrame");
    let (stream_t, group_t, frame_t) = (require_type(code, stream)?, require_type(code, group)?, require_type(code, frame)?);
    let (get_group, get_frame, number) = (require_fn(code, "getDataFrameGroup", Some(stream))?, require_fn(code, "getDataFrameFor", Some(group))?, require_fn(code, "get_Frame", Some(group))?);
    let (sync_f, stream_f, slot_f) = (require_field(code, frame, "sync")?, require_field(code, client, "m_playerSyncStream")?, require_field(code, client, "m_playerSlotIndex")?);
    let value = require_fn(code, "getDesyncValueForFrame", Some("pxf.core.NetworkMatch"))?;
    // how long before a frame the one its checksum is of settled
    let before = {
        let fx = require_fn(code, "sendClientInputs", Some("pxf.core.RollbackNetworkMatch"))?;
        let f = &code.functions[function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("a match sends nothing"))?];
        let at = f.ops.iter().position(|op| matches!(op, Opcode::Call2 { fun, .. } if fun.0 == value)).ok_or_else(|| anyhow::anyhow!("a frame is sent with no checksum"))?;
        f.ops[at.saturating_sub(8)..at].windows(2).find_map(|w| match w {
            [Opcode::Int { dst, ptr }, Opcode::Sub { b, .. }] if b == dst => Some(*ptr),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the checksum sent is not an earlier frame's"))?
    };
    let zero_i = RefInt(add_int(code, 0));
    let fx = require_fn(code, "sendMyDataFrame", Some(client))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.sendMyDataFrame has no body"))?;
    let f = &code.functions[fidx];
    let (read, out, held) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
        Opcode::Field { dst, obj, field } if field.0 == sync_f && f.regs[obj.0 as usize].0 == frame_t => Some((i, *dst, *obj)),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("a packet's checksums are not read here"))?;
    // (another part has done it already)
    if !matches!(f.ops.get(read + 1), Some(Opcode::SetField { src, .. }) if *src == out) { return Ok(()) }
    let grp = f.ops[..read].iter().rev().find_map(|op| match op {
        Opcode::Call2 { dst, fun, arg0, .. } if fun.0 == get_frame && *dst == held => Some(*arg0),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("a packet's frames are not found here"))?;
    let f = &mut code.functions[fidx];
    let mut a = Asm::new(f.regs.len() as u32);
    let (at, k, slot, st, g, d) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(stream_t), a.reg(group_t), a.reg(frame_t));
    let (none, done) = (a.label(), a.label());
    a.op(Opcode::Call1 { dst: at, fun: RefFun(number), arg0: grp });
    a.op(Opcode::Int { dst: k, ptr: before });
    a.op(Opcode::Sub { dst: at, a: at, b: k });
    a.op(Opcode::Int { dst: k, ptr: zero_i });
    a.jsgte(k, at, none);
    a.op(Opcode::GetThis { dst: st, field: RefField(stream_f) });
    a.jnull(st, done);
    a.op(Opcode::Call2 { dst: g, fun: RefFun(get_group), arg0: st, arg1: at });
    a.jnull(g, done);
    a.op(Opcode::GetThis { dst: slot, field: RefField(slot_f) });
    a.op(Opcode::Call2 { dst: d, fun: RefFun(get_frame), arg0: g, arg1: slot });
    a.jnull(d, done);
    a.op(Opcode::Field { dst: out, obj: d, field: RefField(sync_f) });
    a.jalways(done);
    a.place(none);
    a.op(Opcode::Int { dst: out, ptr: zero_i });
    a.place(done);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_at(f, read + 1, ops)?;

    let (synced, dropped) = (require_fn(code, "get_Synced", Some(group))?, require_fn(code, "shouldDropReceivePacket", Some(client))?);
    let one_i = RefInt(add_int(code, 1));
    let fx = require_fn(code, "receiveMessage", Some(client))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.receiveMessage has no body"))?;
    let f = &mut code.functions[fidx];
    let (index, count) = f.ops.windows(4).find_map(|w| match w {
        [Opcode::JSGte { a, b, .. }, Opcode::Mov { dst, src }, Opcode::Incr { dst: i }, Opcode::Call1 { fun, .. }] if a == src && i == src && fun.0 == dropped => Some((*dst, *b)),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("a packet's frames are not gone through here"))?;
    let (at, same) = f.ops.iter().enumerate().find_map(|(i, op)| match op { Opcode::Call1 { dst, fun, .. } if fun.0 == synced => Some((i + 1, *dst)), _ => None })
        .ok_or_else(|| anyhow::anyhow!("checksums are not compared here"))?;
    let mut a = Asm::new(f.regs.len() as u32);
    let (last, k) = (a.reg(ty::int()), a.reg(ty::int()));
    let newest = a.label();
    a.op(Opcode::Int { dst: k, ptr: one_i });
    a.op(Opcode::Sub { dst: last, a: count, b: k });
    a.jeq(index, last, newest);
    a.op(Opcode::Bool { dst: same, value: hlbc::types::ValBool(true) });
    a.place(newest);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_at(f, at, ops)?;
    Ok(())
}

/// How far ahead of a player without acknowledgements this side lets itself get before it waits.
pub(crate) const ROLLBACK_AHEAD_MOST: i32 = 3;
/// Ticks between two such waits: the other side's next frames have to arrive to be measured.
pub(crate) const ROLLBACK_AHEAD_REST: i32 = 60;
/// The most frames one acknowledged packet carries: about 1 KB, inside one datagram.
pub(crate) const ROLLBACK_ACK_MOST_FRAMES: i32 = 32;
/// The event scripts hear when another player's packets carry no acknowledgement.
pub(crate) const ROLLBACK_ACK_EVENT: &str = "PLAYERS_WITHOUT_ACKS";

/// Packets sized by what the other players say they have, the way GGPO and Slippi do it.
///
/// Every packet of inputs this side sends ends with four more bytes: the first frame it does
/// not yet hold everyone's inputs for. An unpatched game reads only the frames a packet's header
/// counts, so it never looks at them. A patched game keeps the latest of those numbers for each
/// player, and once every other player has sent one, a packet carries every frame since the
/// oldest of them, up to `ROLLBACK_ACK_MOST_FRAMES`. The game's own packets stop at the
/// prediction limit's worth, so a burst lost for longer than that leaves a frame no later packet
/// carries until it is asked for again; here the next packet that gets through carries it. While
/// nothing is lost a packet carries only what is still unconfirmed, which is less than the
/// game's own. With anyone in the match who sends no number, packets are what they would be
/// without this. What a frame is simulated with does not change.
/// The game's answer to a player asking for a lost frame is a message of another kind, which
/// carries no number whoever sent it, so it says nothing about its sender.
/// A player who sends no number does not catch up for several seconds when their game started the
/// match later, so the side ahead waits for them: until then every frame of theirs is a late one.
/// `interp`: the global Peptide keeps its script interpreter in, to tell scripts
/// (`PLAYERS_WITHOUT_ACKS`) when another player sends none; `None` tells nobody.
pub(crate) fn inject_rollback_acks(code: &mut Bytecode, interp: Option<usize>) -> anyhow::Result<()> {
    use hlbc::types::{ObjField, RefField, RefFun, RefInt, RefString, RefType};
    let client = "pxf.client.ALobbyClient";
    let peer = "pxf.net.PlayerConnectionInfo";
    let peer_t = require_type(code, peer)?;
    // a field of the peer's record holds what it said last; a class something else builds on
    // would have its own fields moved by it
    if code.types.iter().any(|t| t.get_type_obj().and_then(|o| o.super_).map(|s| s.0) == Some(peer_t)) {
        anyhow::bail!("{peer} has subclasses in this build");
    }
    let (held_f, held_t) = require_field_typed(code, client, "m_firstUnconfirmedFrame")?;
    if held_t != ty::int() { anyhow::bail!("{client}.m_firstUnconfirmedFrame is not an Int"); }
    let peer_master_f = require_field(code, peer, "masterFrame")?;
    let peer_uid_f = require_field(code, peer, "clientUid")?;
    let (len_f, arr_f) = (require_field(code, "hl.types.ArrayObj", "length")?, require_field(code, "hl.types.ArrayObj", "array")?);
    let bytes_len_f = require_field(code, "haxe.io.Bytes", "length")?;
    let get_i32 = require_fn(code, "getInt32", Some("haxe.io.Bytes"))?;
    let set_i32 = require_fn(code, "setInt32", Some("haxe.io.Bytes"))?;
    let alloc = require_fn(code, "alloc", Some("haxe.io.$Bytes"))?;
    let players = require_fn(code, "get_Players", Some(client))?;
    let my_uid = require_fn(code, "get_ClientUid", Some(client))?;
    let dropped = require_fn(code, "shouldDropReceivePacket", Some(client))?;
    let surrounding = require_fn(code, "getSurroundingDataFrames", Some("pxf.net.PlayerDataSyncStream"))?;
    let stream_t = require_type(code, "pxf.net.PlayerDataSyncStream")?;
    let group_t = require_type(code, "pxf.net.DataFrameGroup")?;
    let get_group = require_fn(code, "getDataFrameGroup", Some("pxf.net.PlayerDataSyncStream"))?;
    let confirmed = require_fn(code, "get_Confirmed", Some("pxf.net.DataFrameGroup"))?;
    let (stream_f, stream_ft) = require_field_typed(code, client, "m_playerSyncStream")?;
    if stream_ft != stream_t { anyhow::bail!("{client}.m_playerSyncStream is not a stream of inputs"); }
    let (four_i, one_i, zero_i) = (RefInt(add_int(code, 4)), RefInt(add_int(code, 1)), RefInt(add_int(code, 0)));
    // (a packet carries the frame it is sent for and this many before it)
    let most_i = RefInt(add_int(code, ROLLBACK_ACK_MOST_FRAMES - 1));
    let name_i = add_string(code, "__peptideHeld");
    let held_by = {
        let obj = code.types[peer_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("{peer} is not a class"))?;
        let f = ObjField { name: RefString(name_i), t: RefType(ty::int()) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        RefField(obj.fields.len() - 1)
    };
    // whether this player sends none
    let warned_i = add_string(code, "__peptideWarned");
    let warned_by = {
        let obj = code.types[peer_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("{peer} is not a class"))?;
        let f = ObjField { name: RefString(warned_i), t: RefType(ty::int()) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        RefField(obj.fields.len() - 1)
    };
    let statics_t = require_type(code, &statics_name(client))?;
    let statics_g = code.globals.iter().position(|g| g.0 == statics_t).ok_or_else(|| anyhow::anyhow!("{client} keeps nothing of its own"))?;
    // what tells the scripts: their dispatcher, looked up by name in the interpreter's variables
    let tell = match interp {
        Some(g) => {
            let (vars_f, vars_t) = field_and_type(code, "hscript.Interp", "variables")?;
            let vars_get = require_fn(code, "get", Some("haxe.ds.StringMap"))?;
            Some((g, vars_f, vars_t, vars_get, add_string_const(code, "__dispatch"), add_string_const(code, ROLLBACK_ACK_EVENT)))
        }
        None => None,
    };
    // kept once for the client: whether the last player to send has no acknowledgements,
    // ticks still to wait for them, and ticks until this side may wait again
    let mut kept = |name: &str, of: usize| -> anyhow::Result<RefField> {
        let name = RefString(add_string(code, name));
        let obj = code.types[statics_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("{client} is not a class"))?;
        let f = ObjField { name, t: RefType(of) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        Ok(RefField(obj.fields.len() - 1))
    };
    let (stock_by, wait_by, rest_by) = (kept("__peptideNoAcks", ty::int())?, kept("__peptideWait", ty::int())?, kept("__peptideWaitRest", ty::int())?);
    // the scripts that have been told: a match brings its own, sometimes after its first frames
    let told_by = kept("__peptideTold", ty::interp())?;
    let (ahead_i, rest_i) = (RefInt(add_int(code, ROLLBACK_AHEAD_MOST)), RefInt(add_int(code, ROLLBACK_AHEAD_REST)));
    inject_rollback_resent_checksums(code)?;
    // how far back a packet's frames reach from the frame it is sent for, besides the amount asked
    let back = {
        let fidx = function_index_by_findex(code, surrounding).ok_or_else(|| anyhow::anyhow!("getSurroundingDataFrames has no body"))?;
        code.functions[fidx].ops.windows(2).find_map(|w| match w {
            [Opcode::Int { dst, ptr }, Opcode::Sub { a, b, .. }] if a.0 == 1 && b == dst => Some(*ptr),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("getSurroundingDataFrames does not start where it did"))?
    };

    // writing: four more bytes on a packet of inputs, the frame this side holds everyone's to
    {
        let fx = require_fn(code, "writeBinaryPacket", Some(client))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.writeBinaryPacket has no body"))?;
        let f = &mut code.functions[fidx];
        let (at, size, bytes) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
            Opcode::Call1 { fun, arg0, dst } if fun.0 == alloc => Some((i, *arg0, *dst)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the packet of inputs is not made here"))?;
        let ret = f.ops.iter().enumerate().skip(at).find_map(|(i, op)| matches!(op, Opcode::Ret { ret } if *ret == bytes).then_some(i))
            .ok_or_else(|| anyhow::anyhow!("the packet of inputs is not handed back here"))?;
        let mut a = Asm::new(f.regs.len() as u32);
        let (n, len, pos, held, void) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::void()));
        let (st, grp, ok) = (a.reg(stream_t), a.reg(group_t), a.reg(ty::boolean()));
        let (more, said) = (a.label(), a.label());
        a.op(Opcode::NullCheck { reg: bytes });
        a.op(Opcode::Field { dst: len, obj: bytes, field: RefField(bytes_len_f) });
        a.op(Opcode::Int { dst: n, ptr: four_i });
        a.op(Opcode::Sub { dst: pos, a: len, b: n });
        // counted on past every frame this side holds whole (see docs/ENGINE_INTERNALS.local.md)
        a.op(Opcode::GetThis { dst: held, field: RefField(held_f) });
        a.op(Opcode::GetThis { dst: st, field: RefField(stream_f) });
        a.jnull(st, said);
        a.place_loop(more);
        a.op(Opcode::Call2 { dst: grp, fun: RefFun(get_group), arg0: st, arg1: held });
        a.jnull(grp, said);
        a.op(Opcode::Call1 { dst: ok, fun: RefFun(confirmed), arg0: grp });
        a.jfalse(ok, said);
        a.op(Opcode::Incr { dst: held });
        a.jalways(more);
        a.place(said);
        a.op(Opcode::Call3 { dst: void, fun: RefFun(set_i32), arg0: bytes, arg1: pos, arg2: held });
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        // the end first, so the size change does not move it
        insert_ops_at(f, ret, ops)?;
        insert_ops_at(f, at, vec![
            Opcode::Int { dst: n, ptr: four_i },
            Opcode::Add { dst: size, a: size, b: n },
        ])?;
    }

    // reading: those four bytes, when a packet has them, go on the message (one more, so a
    // packet without them reads as 0, and a message of another kind has nothing there)
    let msg_t;
    {
        let fx = require_fn(code, "readBinaryPacket", Some(client))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.readBinaryPacket has no body"))?;
        let f = &code.functions[fidx];
        let (at, cur, msg) = f.ops.windows(4).enumerate().find_map(|(i, w)| match w {
            [Opcode::Add { dst: t, a: cur, .. }, Opcode::Mov { dst: c2, src: t2 }, Opcode::JAlways { offset }, Opcode::Ret { ret }]
                if t == t2 && cur == c2 && *offset < 0 => Some((i + 3, *cur, *ret)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the frames of a packet are not read here"))?;
        msg_t = f.regs[msg.0 as usize].0;
        let ack_vf = match code.types.get(msg_t) {
            Some(hlbc::types::Type::Virtual { fields }) => fields.iter().position(|x| s(code, x.name) == "ack"),
            _ => None,
        }.ok_or_else(|| anyhow::anyhow!("a message has no ack field in this build"))?;
        let dyn_t = virtual_field_type(code, msg_t, "ack")?;
        let f = &mut code.functions[fidx];
        let bytes = Reg(1);
        let mut a = Asm::new(f.regs.len() as u32);
        let (n, len, end, got, d) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(dyn_t));
        let none = a.label();
        a.op(Opcode::NullCheck { reg: bytes });
        a.op(Opcode::Field { dst: len, obj: bytes, field: RefField(bytes_len_f) });
        a.op(Opcode::Int { dst: n, ptr: four_i });
        a.op(Opcode::Add { dst: end, a: cur, b: n });
        a.op(Opcode::Int { dst: got, ptr: zero_i });
        a.jslt(len, end, none);
        a.op(Opcode::Call2 { dst: got, fun: RefFun(get_i32), arg0: bytes, arg1: cur });
        a.op(Opcode::Int { dst: n, ptr: one_i });
        a.op(Opcode::Add { dst: got, a: got, b: n });
        a.place(none);
        a.op(Opcode::ToDyn { dst: d, src: got });
        a.op(Opcode::SetField { obj: msg, field: RefField(ack_vf), src: d });
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // receiving: kept on the sender's record, beside the frame it is on
    {
        let fx = require_fn(code, "receiveMessage", Some(client))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.receiveMessage has no body"))?;
        let f = &code.functions[fidx];
        let ack_vf = match code.types.get(msg_t) {
            Some(hlbc::types::Type::Virtual { fields }) => fields.iter().position(|x| s(code, x.name) == "ack"),
            _ => None,
        }.ok_or_else(|| anyhow::anyhow!("a message has no ack field in this build"))?;
        let dyn_t = virtual_field_type(code, msg_t, "ack")?;
        let found: Vec<(usize, Reg, Reg)> = f.ops.windows(3).enumerate().filter_map(|(i, w)| match w {
            [Opcode::Field { dst: x, obj: m, .. }, Opcode::SafeCast { dst: y, src: x2 }, Opcode::SetField { obj: p, field, src: y2 }]
                if x == x2 && y == y2 && field.0 == peer_master_f
                    && f.ops[i.saturating_sub(10)..i].iter().any(|op| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == dropped))
                    && f.regs[m.0 as usize].0 == msg_t => Some((i + 3, *m, *p)),
            _ => None,
        }).collect();
        let [(at, msg, p)] = found[..] else { anyhow::bail!("a packet of inputs is not kept where it was ({} places)", found.len()) };
        let f = &mut code.functions[fidx];
        let mut a = Asm::new(f.regs.len() as u32);
        let (d, held) = (a.reg(dyn_t), a.reg(ty::int()));
        let (zero, one, seen, count, statics, told) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(statics_t), a.reg(ty::interp()));
        let (first, without, skip) = (a.label(), a.label(), a.label());
        a.op(Opcode::Field { dst: d, obj: msg, field: RefField(ack_vf) });
        a.jnull(d, skip);
        a.op(Opcode::Int { dst: zero, ptr: zero_i });
        a.op(Opcode::Int { dst: one, ptr: one_i });
        a.op(Opcode::GetGlobal { dst: statics, global: hlbc::types::RefGlobal(statics_g) });
        // a player's first packet of inputs says which they are, for as long as they are connected
        a.op(Opcode::Field { dst: seen, obj: p, field: warned_by });
        a.jnoteq(seen, zero, without);
        a.op(Opcode::SafeCast { dst: held, src: d });
        a.jeq(held, zero, first);
        a.op(Opcode::SetField { obj: p, field: held_by, src: held });
        a.op(Opcode::SetField { obj: statics, field: stock_by, src: zero });
        a.jalways(skip);
        a.place(first);
        a.op(Opcode::Field { dst: seen, obj: p, field: held_by });
        a.jnoteq(seen, zero, skip);
        a.op(Opcode::SetField { obj: p, field: warned_by, src: one });
        a.op(Opcode::Null { dst: told });
        a.op(Opcode::SetField { obj: statics, field: told_by, src: told });
        a.place(without);
        a.op(Opcode::SetField { obj: statics, field: stock_by, src: one });
        // and the scripts are told, once for each such player: nothing runs for them otherwise
        if let Some((g, vars_f, vars_t, vars_get, dispatch_g, event_g)) = tell {
            let (interp, vars, key, dispatch, data, exc, out) = (a.reg(ty::interp()), a.reg(vars_t), a.reg(ty::string()),
                a.reg(ty::dynamic()), a.reg(ty::dynamic()), a.reg(ty::dynamic()), a.reg(ty::dynamic()));
            let caught = a.label();
            a.op(Opcode::GetGlobal { dst: interp, global: hlbc::types::RefGlobal(g) });
            a.jnull(interp, skip);
            a.op(Opcode::Field { dst: told, obj: statics, field: told_by });
            a.jeq(interp, told, skip);
            a.op(Opcode::Field { dst: vars, obj: interp, field: RefField(vars_f) });
            a.jnull(vars, skip);
            a.op(Opcode::GetGlobal { dst: key, global: hlbc::types::RefGlobal(dispatch_g) });
            a.op(Opcode::Call2 { dst: dispatch, fun: RefFun(vars_get), arg0: vars, arg1: key });
            a.jnull(dispatch, skip);
            a.op(Opcode::SetField { obj: statics, field: told_by, src: interp });
            // how many of the players connected send none
            let (list, raw, el, other, at, len) = (a.reg(ty::array_obj()), a.reg(ty::array()), a.reg(ty::dynamic()), a.reg(peer_t), a.reg(ty::int()), a.reg(ty::int()));
            let (next, counted) = (a.label(), a.label());
            a.op(Opcode::Mov { dst: count, src: zero });
            a.op(Opcode::Mov { dst: at, src: zero });
            a.op(Opcode::Call1 { dst: list, fun: RefFun(players), arg0: Reg(0) });
            a.jnull(list, counted);
            a.place_loop(next);
            a.op(Opcode::Field { dst: len, obj: list, field: RefField(len_f) });
            a.jsgte(at, len, counted);
            a.op(Opcode::Field { dst: raw, obj: list, field: RefField(arr_f) });
            a.op(Opcode::GetArray { dst: el, array: raw, index: at });
            a.op(Opcode::Incr { dst: at });
            a.op(Opcode::UnsafeCast { dst: other, src: el });
            a.jnull(other, next);
            a.op(Opcode::Field { dst: seen, obj: other, field: warned_by });
            a.op(Opcode::Add { dst: count, a: count, b: seen });
            a.jalways(next);
            a.place(counted);
            a.op(Opcode::GetGlobal { dst: key, global: hlbc::types::RefGlobal(event_g) });
            a.op(Opcode::ToDyn { dst: data, src: count });
            a.trap(exc, caught);
            a.op(Opcode::CallClosure { dst: out, fun: dispatch, args: vec![key, data] });
            a.op(Opcode::EndTrap { exc });
            a.place(caught);
        }
        a.place(skip);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // sending: from the oldest frame another player is still missing
    {
        let fx = require_fn(code, "sendMyDataFrame", Some(client))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{client}.sendMyDataFrame has no body"))?;
        let f = &code.functions[fidx];
        let (at, frame, limit) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
            Opcode::Call4 { fun, arg1, arg2, .. } if fun.0 == surrounding => Some((i, *arg1, *arg2)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the packet's earlier frames are not gathered here"))?;
        let need = f.ops.windows(7).find_map(|w| match w {
            [Opcode::GetGlobal { dst: c, global: config }, Opcode::Field { dst: n, obj: c2, field: net }, Opcode::NullCheck { reg: n2 },
             Opcode::Field { dst: m, obj: n3, field: most }, Opcode::GetGlobal { dst: l, global: lobby }, Opcode::Field { dst: d, obj: l2, field: delay },
             Opcode::Add { a, b, .. }]
                if c == c2 && n == n2 && n == n3 && l == l2 && a == m && b == d =>
                Some((f.regs[c.0 as usize].0, *config, f.regs[n.0 as usize].0, *net, *most, f.regs[l.0 as usize].0, *lobby, *delay)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the prediction limit's worth is not worked out here"))?;
        let (c_t, config, n_t, net, most, l_t, lobby, delay) = need;
        if f.regs[0].0 != require_type(code, client)? { anyhow::bail!("sendMyDataFrame is not the client's own"); }
        let f = &mut code.functions[fidx];
        let i32 = ty::int();
        let mut a = Asm::new(f.regs.len() as u32);
        let (list, me, i, len) = (a.reg(ty::array_obj()), a.reg(ty::string()), a.reg(i32), a.reg(i32));
        let (raw, el, p, uid) = (a.reg(ty::array()), a.reg(ty::dynamic()), a.reg(peer_t), a.reg(ty::string()));
        let (held, oldest, any, zero, one) = (a.reg(i32), a.reg(i32), a.reg(i32), a.reg(i32), a.reg(i32));
        let (want, low, high, k) = (a.reg(i32), a.reg(i32), a.reg(i32), a.reg(i32));
        let (c, n, l) = (a.reg(c_t), a.reg(n_t), a.reg(l_t));
        let (next, take, seen, above, below, done) = (a.label(), a.label(), a.label(), a.label(), a.label(), a.label());
        let capped = a.label();
        let this = Reg(0);
        a.op(Opcode::Call1 { dst: list, fun: RefFun(players), arg0: this });
        a.op(Opcode::Call1 { dst: me, fun: RefFun(my_uid), arg0: this });
        a.op(Opcode::Int { dst: zero, ptr: zero_i });
        a.op(Opcode::Int { dst: one, ptr: one_i });
        a.op(Opcode::Mov { dst: i, src: zero });
        a.op(Opcode::Mov { dst: any, src: zero });
        a.op(Opcode::Mov { dst: oldest, src: zero });
        a.place_loop(next);
        a.op(Opcode::NullCheck { reg: list });
        a.op(Opcode::Field { dst: len, obj: list, field: RefField(len_f) });
        a.jsgte(i, len, seen);
        a.op(Opcode::Field { dst: raw, obj: list, field: RefField(arr_f) });
        a.op(Opcode::GetArray { dst: el, array: raw, index: i });
        a.op(Opcode::Incr { dst: i });
        a.op(Opcode::UnsafeCast { dst: p, src: el });
        a.jnull(p, next);
        a.op(Opcode::Field { dst: uid, obj: p, field: RefField(peer_uid_f) });
        a.jeq(uid, me, next);
        a.op(Opcode::Field { dst: held, obj: p, field: held_by });
        // someone who says nothing, or whose number is from the match before this one: the packet
        // stays what it would be
        a.jeq(held, zero, done);
        a.op(Opcode::Sub { dst: k, a: held, b: one });
        a.jslt(frame, k, done);
        a.jeq(any, zero, take);
        a.jsgte(held, oldest, next);
        a.place(take);
        a.op(Opcode::Mov { dst: oldest, src: held });
        a.op(Opcode::Mov { dst: any, src: one });
        a.jalways(next);
        a.place(seen);
        a.jeq(any, zero, done);
        // (kept one more than said) the frames from it to this one, it included
        a.op(Opcode::Sub { dst: oldest, a: oldest, b: one });
        a.op(Opcode::Int { dst: k, ptr: back });
        a.op(Opcode::Sub { dst: want, a: frame, b: k });
        a.op(Opcode::Sub { dst: want, a: want, b: oldest });
        a.op(Opcode::Add { dst: want, a: want, b: one });
        // at least the frames the input delay leaves unconfirmed, at most ROLLBACK_ACK_MOST_FRAMES
        // (or the prediction limit's worth, if that is more)
        a.op(Opcode::GetGlobal { dst: c, global: config });
        a.op(Opcode::Field { dst: n, obj: c, field: net });
        a.op(Opcode::NullCheck { reg: n });
        a.op(Opcode::Field { dst: high, obj: n, field: most });
        a.op(Opcode::GetGlobal { dst: l, global: lobby });
        a.op(Opcode::Field { dst: low, obj: l, field: delay });
        a.op(Opcode::Add { dst: high, a: high, b: low });
        a.op(Opcode::Int { dst: k, ptr: most_i });
        a.jsgte(high, k, capped);
        a.op(Opcode::Mov { dst: high, src: k });
        a.place(capped);
        a.op(Opcode::Add { dst: low, a: low, b: one });
        a.jsgte(want, low, above);
        a.op(Opcode::Mov { dst: want, src: low });
        a.place(above);
        a.jsgte(high, want, below);
        a.op(Opcode::Mov { dst: want, src: high });
        a.place(below);
        a.op(Opcode::Mov { dst: limit, src: want });
        a.place(done);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // keeping in step: ahead of a player without numbers, this side has its next ticks wait
    {
        let class = "pxf.core.NetworkMatch";
        let behind_f = require_field(code, class, "frameTimingDeficit")?;
        let fx = require_fn(code, "peerTimeSync", Some(class))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.peerTimeSync has no body"))?;
        let f = &mut code.functions[fidx];
        let (at, behind) = f.ops.windows(3).enumerate().find_map(|(i, w)| match w {
            [Opcode::SDiv { dst, .. }, Opcode::Float { dst: z, .. }, Opcode::JNotLt { a, b, .. }]
                if a == z && b == dst && f.ops[i..].iter().take(12).any(|op| matches!(op, Opcode::SetThis { field, .. } if field.0 == behind_f)) => Some((i + 1, *dst)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("how far behind this side is is not worked out here"))?;
        let mut a = Asm::new(f.regs.len() as u32);
        let (st, n, k) = (a.reg(statics_t), a.reg(ty::int()), a.reg(ty::int()));
        let skip = a.label();
        a.op(Opcode::GetGlobal { dst: st, global: hlbc::types::RefGlobal(statics_g) });
        a.op(Opcode::Int { dst: k, ptr: zero_i });
        a.op(Opcode::Field { dst: n, obj: st, field: stock_by });
        a.jeq(n, k, skip);
        a.op(Opcode::Field { dst: n, obj: st, field: rest_by });
        a.jnoteq(n, k, skip);
        a.op(Opcode::ToInt { dst: n, src: behind });
        a.op(Opcode::Sub { dst: n, a: k, b: n });
        a.op(Opcode::Int { dst: k, ptr: ahead_i });
        a.jslt(n, k, skip);
        a.op(Opcode::SetField { obj: st, field: wait_by, src: n });
        a.op(Opcode::Int { dst: k, ptr: rest_i });
        a.op(Opcode::SetField { obj: st, field: rest_by, src: k });
        a.place(skip);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
        let class = "pxf.core.RollbackNetworkMatch";
        let fx = require_fn(code, "update", Some(class))?;
        let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.update has no body"))?;
        let f = &mut code.functions[fidx];
        let mut a = Asm::new(f.regs.len() as u32);
        let (st, n, k, void) = (a.reg(statics_t), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::void()));
        let (rested, go) = (a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: st, global: hlbc::types::RefGlobal(statics_g) });
        a.op(Opcode::Int { dst: k, ptr: zero_i });
        a.op(Opcode::Field { dst: n, obj: st, field: rest_by });
        a.jsgte(k, n, rested);
        a.op(Opcode::Decr { dst: n });
        a.op(Opcode::SetField { obj: st, field: rest_by, src: n });
        a.place(rested);
        a.op(Opcode::Field { dst: n, obj: st, field: wait_by });
        a.jsgte(k, n, go);
        a.op(Opcode::Decr { dst: n });
        a.op(Opcode::SetField { obj: st, field: wait_by, src: n });
        a.op(Opcode::Ret { ret: void });
        a.place(go);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }
    Ok(())
}

/// The frames of a match its countdown takes, more or less: three seconds.
pub(crate) const ROLLBACK_START: i32 = 180;

/// The match keeps in step with the other players all the time. The game works out how far
/// behind them this side is, and catches up, only once it has stopped to wait for them; this
/// works it out on every tick, so a drift is caught up while it is small (the game's own nudge
/// to the frame rate) instead of at the prediction limit. The game paces how often it acts on
/// it. Only when this side runs, not what a frame computes, changes.
/// It also starts at once: the game waits for five pings taken during the match, one a second, so
/// a side whose match started later stayed behind for the first seconds and every frame rolled
/// back. The pings of the lobby stand in until the match has its own, and one is enough.
/// And a match does not run ahead before anyone else's has begun: each game starts its own as soon
/// as it has loaded, and the first to finish played on to the prediction limit. It waits after its
/// first frame until the others' inputs arrive, so the countdowns start together.
/// Through the first `ROLLBACK_START` frames the two are also held closer than in play, where a
/// skipped or a held frame would be seen: the side ahead waits a frame or two past what the ping
/// makes late anyway (a game stutters on its first frames), and the side behind catches up at once.
pub(crate) fn inject_rollback_time_sync(code: &mut Bytecode) -> anyhow::Result<()> {
    let class = "pxf.core.RollbackNetworkMatch";
    let sync = require_fn(code, "peerTimeSync", Some("pxf.core.NetworkMatch"))?;
    let fx = require_fn(code, "rollbackInputChecks", Some(class))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.rollbackInputChecks has no body"))?;
    let f = &mut code.functions[fidx];
    // called as the game calls it when it waits
    let dst = f.ops.iter().find_map(|op| match op {
        Opcode::Call1 { dst, fun, arg0 } if fun.0 == sync && arg0.0 == 0 => Some(*dst),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the match does not keep in step here"))?;
    insert_ops_at(f, 0, vec![Opcode::Call1 { dst, fun: hlbc::types::RefFun(sync), arg0: Reg(0) }])?;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt};
    let (base, client, lobby, peer) = ("pxf.core.NetworkMatch", "pxf.client.ALobbyClient", "pxf.controllers.$LobbyController", "pxf.net.PlayerConnectionInfo");
    let (samples_f, samples_t) = field_and_type(code, base, "pingSamples")?;
    let (client_f, client_t) = field_and_type(code, lobby, "client")?;
    let (lobby_t, peer_t, ping_f) = (require_type(code, lobby)?, require_type(code, peer)?, require_field(code, peer, "ping")?);
    let lobby_g = code.globals.iter().position(|g| g.0 == lobby_t).ok_or_else(|| anyhow::anyhow!("the lobby is not reached"))?;
    let (samples_len_f, (samples_bytes_f, bytes_t)) = (require_field(code, "hl.types.ArrayBytes_Float", "length")?, field_and_type(code, "hl.types.ArrayBytes_Float", "bytes")?);
    let (settled_f, frame_f, delay_f) = (require_field(code, class, "confirmFrame")?, require_field(code, base, "elapsedFrames")?, require_field(code, lobby, "INPUT_DELAY")?);
    let [zero_i, one_i, two_i, three_i, up_i, hundred_i, start_i] = [0, 1, 2, 3, 99, 100, ROLLBACK_START].map(|n| RefInt(add_int(code, n)));
    let f = &mut code.functions[fidx];
    let (at, limit) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
        // how many frames are not settled yet, against the most the game lets there be
        Opcode::JSLt { a, b, .. } => {
            let back = &f.ops[i.saturating_sub(8)..i];
            let unsettled = back.iter().any(|o| matches!(o, Opcode::Sub { dst, .. } if dst == a)) && back.iter().any(|o| matches!(o, Opcode::GetThis { field, .. } if field.0 == settled_f));
            let most = matches!(back.last(), Some(Opcode::Field { dst, .. }) if dst == b);
            (unsettled && most).then_some((i, *b))
        }
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the match does not wait at its prediction limit here"))?;
    let mut a = Asm::new(f.regs.len() as u32);
    let (n, k, allow) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()));
    let (own, bytes, ms, st) = (a.reg(samples_t), a.reg(bytes_t), a.reg(ty::float()), a.reg(lobby_t));
    let (heard, wide, begun) = (a.label(), a.label(), a.label());
    // (the first frame is settled as it is played: it takes nobody's inputs)
    a.op(Opcode::GetThis { dst: n, field: RefField(settled_f) });
    a.op(Opcode::Int { dst: k, ptr: two_i });
    a.jsgte(n, k, heard);
    a.op(Opcode::Int { dst: limit, ptr: one_i });
    a.jalways(begun);
    a.place(heard);
    a.op(Opcode::GetThis { dst: n, field: RefField(frame_f) });
    a.op(Opcode::Int { dst: k, ptr: start_i });
    a.jsgte(n, k, begun);
    a.op(Opcode::GetThis { dst: own, field: RefField(samples_f) });
    a.jnull(own, begun);
    a.op(Opcode::Field { dst: n, obj: own, field: RefField(samples_len_f) });
    a.op(Opcode::Int { dst: k, ptr: one_i });
    a.jslt(n, k, begun);
    // half the ping in frames of a sixtieth, less the input delay, and two to spare
    a.op(Opcode::Field { dst: bytes, obj: own, field: RefField(samples_bytes_f) });
    // (the slowest player's: one a player to begin with)
    let (i, len, byte, one_ms) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()));
    let (more, sized) = (a.label(), a.label());
    a.op(Opcode::Mov { dst: len, src: n });
    a.op(Opcode::Int { dst: i, ptr: zero_i });
    a.op(Opcode::Mov { dst: allow, src: i });
    a.place_loop(more);
    a.jsgte(i, len, sized);
    a.op(Opcode::Int { dst: k, ptr: three_i });
    a.op(Opcode::Shl { dst: byte, a: i, b: k });
    a.op(Opcode::Incr { dst: i });
    a.op(Opcode::GetMem { dst: ms, bytes, index: byte });
    a.op(Opcode::ToInt { dst: one_ms, src: ms });
    a.jsgte(allow, one_ms, more);
    a.op(Opcode::Mov { dst: allow, src: one_ms });
    a.jalways(more);
    a.place(sized);
    a.op(Opcode::Int { dst: k, ptr: three_i });
    a.op(Opcode::Mul { dst: allow, a: allow, b: k });
    a.op(Opcode::Int { dst: k, ptr: up_i });
    a.op(Opcode::Add { dst: allow, a: allow, b: k });
    a.op(Opcode::Int { dst: k, ptr: hundred_i });
    a.op(Opcode::SDiv { dst: allow, a: allow, b: k });
    a.op(Opcode::GetGlobal { dst: st, global: RefGlobal(lobby_g) });
    a.op(Opcode::Field { dst: n, obj: st, field: RefField(delay_f) });
    a.op(Opcode::Sub { dst: allow, a: allow, b: n });
    a.op(Opcode::Int { dst: k, ptr: three_i });
    a.op(Opcode::Add { dst: allow, a: allow, b: k });
    a.op(Opcode::Int { dst: k, ptr: two_i });
    a.jsgte(allow, k, wide);
    a.op(Opcode::Mov { dst: allow, src: k });
    a.place(wide);
    a.jsgte(allow, limit, begun);
    a.op(Opcode::Mov { dst: limit, src: allow });
    a.place(begun);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_at(f, at, ops)?;

    let (players, push) = (require_fn(code, "get_Players", Some(client))?, require_fn(code, "push", Some("hl.types.ArrayBytes_Float"))?);
    let (len_f, arr_f) = (require_field(code, "hl.types.ArrayObj", "length")?, require_field(code, "hl.types.ArrayObj", "array")?);
    let fidx = function_index_by_findex(code, sync).ok_or_else(|| anyhow::anyhow!("{base}.peerTimeSync has no body"))?;
    let f = &mut code.functions[fidx];
    let (at, need) = f.ops.windows(2).enumerate().find_map(|(i, w)| match w {
        [Opcode::Field { dst, .. }, Opcode::JSGte { b, .. }] if b == dst => Some((i + 1, *dst)),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the pings are not counted here"))?;
    insert_ops_at(f, at, vec![Opcode::Int { dst: need, ptr: one_i }])?;
    let mut a = Asm::new(f.regs.len() as u32);
    let (own, len, zero, i, ms) = (a.reg(samples_t), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::int()));
    let (st, c, list, raw, el, p, ping) = (a.reg(lobby_t), a.reg(client_t), a.reg(ty::array_obj()), a.reg(ty::array()), a.reg(ty::dynamic()), a.reg(peer_t), a.reg(ty::float()));
    let (next, done) = (a.label(), a.label());
    a.op(Opcode::GetThis { dst: own, field: RefField(samples_f) });
    a.jnull(own, done);
    a.op(Opcode::Field { dst: len, obj: own, field: RefField(samples_len_f) });
    a.op(Opcode::Int { dst: zero, ptr: zero_i });
    a.jnoteq(len, zero, done);
    a.op(Opcode::GetGlobal { dst: st, global: RefGlobal(lobby_g) });
    a.op(Opcode::Field { dst: c, obj: st, field: RefField(client_f) });
    a.jnull(c, done);
    a.op(Opcode::Call1 { dst: list, fun: RefFun(players), arg0: c });
    a.jnull(list, done);
    a.op(Opcode::Mov { dst: i, src: zero });
    a.place_loop(next);
    a.op(Opcode::Field { dst: len, obj: list, field: RefField(len_f) });
    a.jsgte(i, len, done);
    a.op(Opcode::Field { dst: raw, obj: list, field: RefField(arr_f) });
    a.op(Opcode::GetArray { dst: el, array: raw, index: i });
    a.op(Opcode::Incr { dst: i });
    a.op(Opcode::UnsafeCast { dst: p, src: el });
    a.jnull(p, next);
    a.op(Opcode::Field { dst: ping, obj: p, field: RefField(ping_f) });
    a.op(Opcode::ToInt { dst: ms, src: ping });
    a.jsgte(zero, ms, next);
    a.op(Opcode::Call2 { dst: ms, fun: RefFun(push), arg0: own, arg1: ping });
    a.jalways(next);
    a.place(done);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_front(f, ops);

    let (behind_f, engine) = (require_field(code, base, "frameTimingDeficit")?, "pxf.core.$CoreEngine");
    let (engine_t, skip_f) = (require_type(code, engine)?, require_field(code, engine, "skipFrames")?);
    let engine_g = code.globals.iter().position(|g| g.0 == engine_t).ok_or_else(|| anyhow::anyhow!("the engine is not reached"))?;
    let rate = require_fn(code, "get_frameRate", Some("pxf.core.Match"))?;
    let [thousand_i, most_i, apart_i] = [1000, ROLLBACK_START / 20, ROLLBACK_START / 10].map(|n| RefInt(add_int(code, n)));
    // the frame it last caught up at: asked for again before those frames have played, a match that
    // is waiting would be asked for ever, inside one pass of the game's loop
    let statics = statics_name(client);
    let statics_t = require_type(code, &statics)?;
    let statics_g = code.globals.iter().position(|g| g.0 == statics_t).ok_or_else(|| anyhow::anyhow!("{client} keeps nothing of its own"))?;
    let caught_i = hlbc::types::RefString(add_string(code, "__peptideCaughtUp"));
    let caught_by = {
        let obj = code.types[statics_t].get_type_obj_mut().ok_or_else(|| anyhow::anyhow!("{client} is not a class"))?;
        let f = hlbc::types::ObjField { name: caught_i, t: hlbc::types::RefType(ty::int()) };
        obj.own_fields.push(f.clone());
        obj.fields.push(f);
        RefField(obj.fields.len() - 1)
    };
    let fx = require_fn(code, "processFrameTimingDeficit", Some(base))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{base}.processFrameTimingDeficit has no body"))?;
    let f = &mut code.functions[fidx];
    let mut a = Asm::new(f.regs.len() as u32);
    let (n, k, x, fps, eng, void) = (a.reg(ty::int()), a.reg(ty::int()), a.reg(ty::float()), a.reg(ty::float()), a.reg(engine_t), a.reg(ty::void()));
    let (last, kept) = (a.reg(ty::int()), a.reg(statics_t));
    let (play, few, again, wait) = (a.label(), a.label(), a.label(), a.label());
    a.op(Opcode::GetThis { dst: n, field: RefField(frame_f) });
    a.op(Opcode::Int { dst: k, ptr: start_i });
    a.jsgte(n, k, play);
    a.op(Opcode::GetGlobal { dst: eng, global: RefGlobal(engine_g) });
    a.op(Opcode::Field { dst: n, obj: eng, field: RefField(skip_f) });
    a.op(Opcode::Int { dst: k, ptr: zero_i });
    a.jslt(k, n, wait);
    a.op(Opcode::GetGlobal { dst: kept, global: RefGlobal(statics_g) });
    a.op(Opcode::Field { dst: last, obj: kept, field: caught_by });
    a.op(Opcode::GetThis { dst: n, field: RefField(frame_f) });
    a.op(Opcode::Int { dst: k, ptr: one_i });
    a.jslt(n, last, again);
    a.jslt(last, k, again);
    a.op(Opcode::Int { dst: k, ptr: apart_i });
    a.op(Opcode::Add { dst: last, a: last, b: k });
    a.jslt(n, last, wait);
    a.place(again);
    // (milliseconds behind, as frames: one is within what the ping can be off by)
    a.op(Opcode::GetThis { dst: x, field: RefField(behind_f) });
    a.op(Opcode::Call1 { dst: fps, fun: RefFun(rate), arg0: Reg(0) });
    a.op(Opcode::Mul { dst: x, a: x, b: fps });
    a.op(Opcode::ToInt { dst: n, src: x });
    a.op(Opcode::Int { dst: k, ptr: thousand_i });
    a.op(Opcode::SDiv { dst: n, a: n, b: k });
    a.op(Opcode::Int { dst: k, ptr: two_i });
    a.jslt(n, k, wait);
    a.op(Opcode::Decr { dst: n });
    a.op(Opcode::Int { dst: k, ptr: most_i });
    a.jslt(n, k, few);
    a.op(Opcode::Mov { dst: n, src: k });
    a.place(few);
    a.op(Opcode::SetField { obj: eng, field: RefField(skip_f), src: n });
    a.op(Opcode::GetThis { dst: n, field: RefField(frame_f) });
    a.op(Opcode::SetField { obj: kept, field: caught_by, src: n });
    a.place(wait);
    a.op(Opcode::Ret { ret: void });
    a.place(play);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_front(f, ops);
    Ok(())
}

/// Test aid (`PEPTIDE_ROLLBACK_RESEND_LOG=1`): the game's console gets an `RBRESEND` line each time
/// an online match asks the other side for inputs it is missing, so a real match shows how often
/// it stalls and for how long (one line a stall that the first ask ends, one more for each ask
/// after it).
pub(crate) fn inject_rollback_resend_log(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{RefFun, RefGlobal};
    let class = "pxf.client.ALobbyClient";
    let timer_f = require_field(code, class, "m_resendTimer")?;
    let say = require_fn(code, "error", Some("pxf.core.$Tildebugger"))?;
    let (flag_t, ret_t) = (fn_arg_type(code, say, 1)?, fn_ret_type(code, say)?);
    let line = add_string_const(code, "RBRESEND asked for missing inputs");
    let fx = require_fn(code, "checkResend", Some(class))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.checkResend has no body"))?;
    let f = &mut code.functions[fidx];
    // where the check starts its count over after asking: a number put in a register, then stored
    let restart = f.ops.windows(2).position(|w| match w {
        [Opcode::GetThis { dst, .. } | Opcode::Int { dst, .. }, Opcode::SetThis { field, src }] => field.0 == timer_f && dst == src,
        _ => false,
    }).ok_or_else(|| anyhow::anyhow!("the check does not start its count over the way it did"))?;
    let base = add_regs(f, &[ty::string(), flag_t, ret_t]);
    let (text, flag, out) = (Reg(base), Reg(base + 1), Reg(base + 2));
    insert_ops_at(f, restart, vec![
        Opcode::GetGlobal { dst: text, global: RefGlobal(line) },
        Opcode::Null { dst: flag },
        Opcode::Call2 { dst: out, fun: RefFun(say), arg0: text, arg1: flag },
    ])?;
    Ok(())
}

/// Test aid (`PEPTIDE_ROLLBACK_SIM_RANDOM=1`): the local match that rolls back confirms its
/// frames a random distance behind, as the game's own stress test has it do, so inputs arrive
/// late the way they do online. Out of the box it confirms in step, a set number of frames at a
/// time, and nothing ever arrives after the frame it is for.
pub(crate) fn inject_rollback_sim_random(code: &mut Bytecode) -> anyhow::Result<()> {
    use hlbc::types::{RefField, RefInt};
    let class = "pxf.core.SimulatedRollbackNetworkMatch";
    let statics = "pxf.core.$SimulatedRollbackNetworkMatch";
    let statics_t = require_type(code, statics)?;
    let rate_f = require_field(code, statics, "CONFIRM_FRAME_RATE")?;
    let fi = |code: &Bytecode, name: &str| -> anyhow::Result<usize> {
        let fx = require_fn(code, name, Some(class))?;
        function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.{name} has no body"))
    };
    let g = {
        let f = &code.functions[fi(code, "rollbackInputChecks")?];
        f.ops.iter().find_map(|op| match op {
            Opcode::GetGlobal { dst, global } if f.regs[dst.0 as usize].0 == statics_t => Some(*global),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the local match's settings are not reached"))?
    };
    let minus_one = RefInt(add_int(code, -1));
    let tick = fi(code, "processTick")?;
    let f = &mut code.functions[tick];
    let base = add_regs(f, &[statics_t, ty::int()]);
    let (st, r) = (Reg(base), Reg(base + 1));
    insert_ops_front(f, vec![
        Opcode::GetGlobal { dst: st, global: g },
        Opcode::Int { dst: r, ptr: minus_one },
        Opcode::SetField { obj: st, field: RefField(rate_f), src: r },
    ]);
    Ok(())
}

/// Test aid (`PEPTIDE_ROLLBACK_SIM_STALL=1`, with the random confirm above): the local match that
/// rolls back can be made to wait for inputs that do not come, the way an online one does when
/// the other side falls silent. Writing a count to the match field this patch reads (named in
/// docs/ENGINE_INTERNALS.local.md) from `e` holds
/// every confirmation back for that many passes of the match; the match runs on to its
/// prediction limit and stands still there until the count runs out.
pub(crate) fn inject_rollback_sim_stall(code: &mut Bytecode) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefInt};
    let class = "pxf.core.SimulatedRollbackNetworkMatch";
    let statics = "pxf.core.$SimulatedRollbackNetworkMatch";
    let statics_t = require_type(code, statics)?;
    let rate_f = require_field(code, statics, "CONFIRM_FRAME_RATE")?;
    let count_f = require_field(code, class, "popStateTime")?;
    let never = RefInt(add_int(code, 1 << 20));
    let random = RefInt(add_int(code, -1));
    let zero = RefInt(add_int(code, 0));
    let fx = require_fn(code, "rollbackInputChecks", Some(class))?;
    let fidx = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.rollbackInputChecks has no body"))?;
    let f = &mut code.functions[fidx];
    let g = f.ops.iter().find_map(|op| match op {
        Opcode::GetGlobal { dst, global } if f.regs[dst.0 as usize].0 == statics_t => Some(*global),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the local match's settings are not reached"))?;
    let mut a = Asm::new(f.regs.len() as u32);
    let (st, left, left_f, none, rate) = (a.reg(statics_t), a.reg(ty::int()), a.reg(ty::float()), a.reg(ty::int()), a.reg(ty::int()));
    let (running, held) = (a.label(), a.label());
    a.op(Opcode::Field { dst: left_f, obj: Reg(0), field: RefField(count_f) });
    a.op(Opcode::ToInt { dst: left, src: left_f });
    a.op(Opcode::Int { dst: none, ptr: zero });
    a.jsgte(none, left, running);
    a.op(Opcode::Decr { dst: left });
    a.op(Opcode::ToSFloat { dst: left_f, src: left });
    a.op(Opcode::SetField { obj: Reg(0), field: RefField(count_f), src: left_f });
    a.op(Opcode::GetGlobal { dst: st, global: g });
    a.op(Opcode::Int { dst: rate, ptr: never });
    a.op(Opcode::SetField { obj: st, field: RefField(rate_f), src: rate });
    a.jalways(held);
    a.place(running);
    // no count: confirmations come at random again (no tick runs while the match waits, so
    // the random confirm's own write would never undo the hold)
    a.op(Opcode::GetGlobal { dst: st, global: g });
    a.op(Opcode::Int { dst: rate, ptr: random });
    a.op(Opcode::SetField { obj: st, field: RefField(rate_f), src: rate });
    a.place(held);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_front(f, ops);
    Ok(())
}

/// The controls a session injects (`hold`, `press`, `seq`) are remembered per frame, so a frame
/// that is replayed gets the controls it was first simulated with.
///
/// The injection applies one live value inside the simulation. A real input reaches the match
/// through its frame record, and a replayed frame reads that record again; an injected one had no
/// record, so a replayed frame took whatever was being injected at the time of the replay. In a
/// match that rolls back, that made a replay differ from the first run for a reason no real
/// input has. With the rollback option on, the first run of a frame notes the injected controls
/// and a replay of it uses the note.
pub(crate) fn inject_rollback_input_memory(code: &mut Bytecode, g_tab: usize) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt};
    let (t_int, t_bool, t_void, t_dyn) = (ty::int(), ty::boolean(), ty::void(), ty::dynamic());
    let fighter = "pxf.entity.Character";
    let (match_f, match_t) = field_and_type(code, fighter, "match")?;
    let frame_f = find_field(code, match_t, "elapsedFrames").ok_or_else(|| anyhow::anyhow!("a match counts no frames"))?;
    let replaying_f = find_field(code, match_t, "subFrameTick").ok_or_else(|| anyhow::anyhow!("a match has no replay flag"))?;
    let tab = "haxe.ds.IntMap";
    let tab_t = require_type(code, tab)?;
    let tab_new = require_fn(code, "__constructor__", Some("haxe.ds.$IntMap"))?;
    let (tab_set, tab_get) = (require_fn(code, "set", Some(tab))?, require_fn(code, "get", Some(tab))?);
    let fx = require_fn(code, "updateGameInput", Some(fighter))?;
    let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no input update"))?;
    let (i255, i6, i_slot) = (RefInt(add_int(code, 255)), RefInt(add_int(code, 6)), RefInt(add_int(code, SKIP_INJECTED)));
    let f = &mut code.functions[fi];
    // the injected controls are the first integer the update reads off a global
    let (at, mask) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
        Opcode::GetGlobal { dst, .. } if f.regs[dst.0 as usize].0 == t_int => Some((i + 1, *dst)),
        _ => None,
    }).ok_or_else(|| anyhow::anyhow!("the input update injects nothing"))?;
    let g_tab = RefGlobal(g_tab);
    let mut a = Asm::new(f.regs.len() as u32);
    let (m, v, mt, fr, key, t, rep, got, boxed) = (a.reg(tab_t), a.reg(t_void), a.reg(match_t), a.reg(t_int), a.reg(t_int),
        a.reg(t_int), a.reg(t_bool), a.reg(t_dyn), a.reg(t_dyn));
    let (end, have, store) = (a.label(), a.label(), a.label());
    a.op(Opcode::Field { dst: mt, obj: Reg(0), field: RefField(match_f) });
    a.jnull(mt, end);
    a.op(Opcode::GetGlobal { dst: m, global: g_tab });
    a.jnotnull(m, have);
    a.op(Opcode::New { dst: m });
    a.op(Opcode::Call1 { dst: v, fun: RefFun(tab_new), arg0: m });
    a.op(Opcode::SetGlobal { global: g_tab, src: m });
    a.place(have);
    a.op(Opcode::Field { dst: fr, obj: mt, field: RefField(frame_f) });
    a.op(Opcode::Int { dst: t, ptr: i255 });
    a.op(Opcode::And { dst: key, a: fr, b: t });
    a.op(Opcode::Int { dst: t, ptr: i6 });
    a.op(Opcode::Shl { dst: key, a: key, b: t });
    a.op(Opcode::Int { dst: t, ptr: i_slot });
    a.op(Opcode::Add { dst: key, a: key, b: t });
    a.op(Opcode::Field { dst: rep, obj: mt, field: RefField(replaying_f) });
    a.jfalse(rep, store);
    a.op(Opcode::Call2 { dst: got, fun: RefFun(tab_get), arg0: m, arg1: key });
    a.jnull(got, end);
    a.op(Opcode::SafeCast { dst: mask, src: got });
    a.jalways(end);
    a.place(store);
    a.op(Opcode::ToDyn { dst: boxed, src: mask });
    a.op(Opcode::Call3 { dst: v, fun: RefFun(tab_set), arg0: m, arg1: key, arg2: boxed });
    a.place(end);
    let (ops, regs) = a.finish();
    add_regs(f, &regs);
    insert_ops_at(f, at, ops)?;
    Ok(())
}

// keys of the skip's table. per frame (the frame's low 8 bits, shifted by 6): the four input
// words each player was simulated with at `player * 8 + word`, the state checksum after the
// frame at SUM, and a copy of it at KEEP while a verify run replays. below zero: counters.
pub(crate) const SKIP_SUM: i32 = 56;
pub(crate) const SKIP_KEEP: i32 = 57;
pub(crate) const SKIP_INJECTED: i32 = 58;  // the controls a session injected on the frame
pub(crate) const SKIP_DUMP: i32 = 59;      // dump builds: the engine's frame dump after the frame
pub(crate) const SKIP_DUMP_KEEP: i32 = 60; // dump builds: a copy of it while an audit replays
pub(crate) const SKIP_COUNT: i32 = -2;     // rollbacks skipped
pub(crate) const SKIP_BAD: i32 = -3;       // verify: frames whose replay differed
pub(crate) const SKIP_FROM: i32 = -4;      // verify: first frame being checked, while a check is open
pub(crate) const SKIP_TO: i32 = -5;        // verify: last frame being checked
pub(crate) const SKIP_CHECKED: i32 = -6;   // verify: rollbacks checked
pub(crate) const SKIP_LATE: i32 = -9;      // audit: rollbacks that started from too new a state
pub(crate) const SKIP_TOP: i32 = -7;       // the frame of the newest saved state
pub(crate) const SKIP_DEPTH: i32 = -8;     // how many states are saved

/// One rollback match class: when frames are confirmed and every input the match already
/// simulated with is the input a replay would use, the rollback is not taken.
///
/// **what a rollback is for.** The match simulates ahead of the inputs it has, guessing the
/// remote player's. When real inputs arrive it restores the state it saved at the last confirmed
/// frame, simulates forward again with what it now knows, and saves the state at the new
/// confirmed frame. It does this whenever a frame is newly confirmed, right or wrong.
///
/// **when it is skipped.** Every tick notes the inputs each player was simulated with. On a
/// confirmation, the inputs a replay WOULD feed are worked out for every frame from the first
/// newly confirmed one to the current one, by the same rule the engine's tick uses, and compared
/// with the noted ones. All equal means the replay would reproduce the state the match is
/// already in, so nothing is restored, replayed or saved. Anything else (a difference, a frame
/// or input that can't be read) takes the engine's own rollback untouched.
///
/// **what the rollback also did, and still has to happen.** Two things:
/// - it recorded each confirmed frame's state checksum, which the other side compares. Every
///   tick notes its checksum too, and a skip records the noted ones for the frames it confirms:
///   the same values, at the same moment.
/// - it moved the saved state up to the confirmed frame. A skip leaves it where it was, so a
///   later rollback would replay from further back. That is correct (those frames are confirmed,
///   and replay with their real inputs) but longer. So once the newest saved state is `cap`
///   confirmed frames behind, the skip saves ANOTHER state, of the match as it stands. That one
///   is ahead of the confirmed frame, so it is a guess too: it can be rolled back to only once
///   every frame up to it has been confirmed, and that holds exactly when every confirmation
///   since was skipped, because one that is not skipped takes the rollback below and throws the
///   state away.
///
/// **a rollback, with states saved ahead.** The engine restores the newest saved state. If that
/// one is past the frame the rollback has to start from (the last frame confirmed before this
/// confirmation; or, when every guess was right and the rollback is only being taken to make
/// room, the newly confirmed frame), the next one down is restored instead, and so on. The rest
/// are dropped with the engine's own call for that, and the replay saves the confirmed frame's
/// state as it always did, leaving one. The engine's replay records checksums for as many frames
/// as were newly confirmed; it may now start further back, so the count is set from where the
/// restored state actually is. At most `states` are kept; with no room for another, the rollback
/// is taken.
///
/// Only the mode that keeps a single saved state is touched (the one in use); the mode that
/// saves every frame runs as it did. The engine-side detail is in docs/ENGINE_INTERNALS.local.md.
pub(crate) fn inject_rollback_skip_replay(code: &mut Bytecode, class: &str, g_tab: usize, opts: &SkipOpts) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, RefInt, Type};
    let online = class == "pxf.core.RollbackNetworkMatch";
    let (t_int, t_bool, t_void, t_dyn) = (ty::int(), ty::boolean(), ty::void(), ty::dynamic());
    let class_t = require_type(code, class)?;
    let this_field = |code: &Bytecode, name: &str| find_field(code, class_t, name)
        .ok_or_else(|| anyhow::anyhow!("{class} has no {name}"));
    let (f_confirm, f_replaying, f_players, f_count) = (this_field(code, "confirmFrame")?,
        this_field(code, "subFrameTick")?, this_field(code, "players")?, this_field(code, "rollbackCount")?);
    let f_bench = this_field(code, "benchmarkEnabled")?;
    // two of the match's own statistics, which the single-state mode never writes, carry the
    // skip's counts so a session can read them: skips taken (or, verifying, rollbacks checked)
    // and, verifying, the frames that differed
    let (f_stat_count, f_stat_bad) = (this_field(code, "flushStatesCount")?, this_field(code, "flushStatesTime")?);
    // (auditing: rollbacks that started from a state past the frame they had to start from)
    let f_stat_late = this_field(code, "popStateTime")?;
    let (f_stat_age, f_now) = (this_field(code, "pushStateTime")?, this_field(code, "elapsedFrames")?);
    {
        let o = code.types[class_t].get_type_obj().ok_or_else(|| anyhow::anyhow!("{class} is not a class"))?;
        if o.fields[f_stat_count].t.0 != t_int || o.fields[f_stat_bad].t.0 != ty::float() {
            anyhow::bail!("the statistics are not a count and a time");
        }
    }
    let players_t = code.types[class_t].get_type_obj().map(|o| o.fields[f_players].t.0)
        .ok_or_else(|| anyhow::anyhow!("{class} is not a class"))?;
    let (arr_len_f, arr_arr_f) = (0usize, 1usize);
    let arr_bytes_t = code.types[players_t].get_type_obj().and_then(|o| o.fields.get(arr_arr_f)).map(|f| f.t.0)
        .ok_or_else(|| anyhow::anyhow!("the player list is not an array"))?;

    let tab = "haxe.ds.IntMap";
    let tab_t = require_type(code, tab)?;
    let tab_new = require_fn(code, "__constructor__", Some("haxe.ds.$IntMap"))?;
    let (tab_set, tab_get) = (require_fn(code, "set", Some(tab))?, require_fn(code, "get", Some(tab))?);

    let stream = "pxf.net.PlayerDataSyncStream";
    let stream_t = require_type(code, stream)?;
    let group = "pxf.net.DataFrameGroup";
    let group_t = require_type(code, group)?;
    let frame = "pxf.net.DataFrame";
    let frame_t = require_type(code, frame)?;
    let get_group = require_fn(code, "getDataFrameGroup", Some(stream))?;
    let get_frame = require_fn(code, "getDataFrameFor", Some(group))?;
    let words = ["buttons", "flags", "leftStickAxes", "rightStickAxes"];
    let mut frame_word = [0usize; 4];
    for (k, w) in words.iter().enumerate() {
        let (f, t) = field_and_type(code, frame, w)?;
        if t != t_int { anyhow::bail!("an input word is not an integer") }
        frame_word[k] = f;
    }
    let controls = "pxf.input.ControlsObject";
    let controls_t = require_type(code, controls)?;
    let feed = "pxf.components.InputFeed";
    let feed_process = require_fn(code, "process", Some(feed))?;
    let feed_controls = require_fn(code, "get_rawHeldControls", Some(feed))?;
    let (ctl_buttons, ctl_flags) = (field_and_type(code, controls, "buttons")?, field_and_type(code, controls, "flags")?);
    let (ctl_left, ctl_right) = (require_fn(code, "get_leftStickAxes", Some(controls))?,
        require_fn(code, "get_rightStickAxes", Some(controls))?);
    if ctl_buttons.1 != t_int || ctl_flags.1 != t_int || fn_ret_type(code, ctl_left)? != t_int || fn_ret_type(code, ctl_right)? != t_int {
        anyhow::bail!("a held control is not an integer");
    }
    let checksum = require_fn(code, "getDesyncInteger", Some("pxf.core.NetworkMatch"))?;
    let log_checksum = find_fn(code, "logDesyncValue", Some(class))
        .or_else(|| find_fn(code, "logDesyncValue", Some("pxf.core.NetworkMatch")))
        .ok_or_else(|| anyhow::anyhow!("no checksum log"))?;
    let base_tick = require_fn(code, "processTick", Some("pxf.core.Match"))?;
    let pop_state = require_fn(code, "popState", Some(class))?;
    let (push_state, flush_states) = (require_fn(code, "pushState", Some(class))?, require_fn(code, "flushStates", Some(class))?);
    let measure_push = require_fn(code, "push", Some("pxf.util.FnMeasure"))?;
    let fun = |code: &Bytecode, name: &str| -> anyhow::Result<usize> {
        let fx = require_fn(code, name, Some(class))?;
        function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.{name} has no body"))
    };
    let (tick_fi, checks_fi) = (fun(code, "processTick")?, fun(code, "rollbackInputChecks")?);
    // the frame counter the rollback goes by: the one the tick reads to pick the frame's inputs
    let f_cur = {
        let f = &code.functions[tick_fi];
        let first_group = f.ops.iter().position(|op| matches!(op, Opcode::Call2 { fun, .. } if fun.0 == get_group))
            .ok_or_else(|| anyhow::anyhow!("the tick reads no frame"))?;
        f.ops[..first_group].iter().rev().find_map(|op| match op {
            Opcode::GetThis { dst, field } if f.regs[dst.0 as usize].0 == t_int => Some(field.0),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick counts no frames"))?
    };

    // the value an input word holds when no input was stored: the first thing the engine's own
    // "was the guess right" test compares
    let no_input = {
        let fx = require_fn(code, "predicted", Some(frame))?;
        let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("no guess test"))?;
        code.functions[fi].ops.iter().find_map(|op| match op { Opcode::Int { ptr, .. } => Some(*ptr), _ => None })
            .ok_or_else(|| anyhow::anyhow!("the guess test compares nothing"))?
    };
    // read off the engine's tick: the flags an absent input is given, the register holding the
    // player's number, and how the frame stream and the local player's number are reached
    let (default_flags, tick_player, tick_feed, process_at) = {
        let f = &code.functions[tick_fi];
        let is_type = |r: Reg, name: &str| type_name_of(code, f.regs[r.0 as usize]) == Some(name);
        let default_flags = f.ops.windows(2).find_map(|w| match (&w[0], &w[1]) {
            (Opcode::GetGlobal { dst, global }, Opcode::Field { obj, field, .. })
                if dst == obj && is_type(*dst, "pxf.input.devices.$Device") => Some((*global, *field, f.regs[dst.0 as usize].0)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick gives an absent input no flags"))?;
        let (process_at, tick_feed) = f.ops.iter().enumerate().find_map(|(i, op)| match op {
            Opcode::Call1 { fun, arg0, .. } if fun.0 == feed_process => Some((i, *arg0)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick feeds no input"))?;
        if f.ops.iter().filter(|op| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == feed_process)).count() != 1 {
            anyhow::bail!("the tick feeds input in more than one place");
        }
        let tick_player = f.ops[..process_at].iter().find_map(|op| match op {
            Opcode::Call2 { fun, arg1, .. } if fun.0 == get_frame => Some(*arg1),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick reads no player's frame"))?;
        // (the feed register holds a subclass of the feed; its own type is not checked by name)
        if f.regs[tick_player.0 as usize].0 != t_int || code.types[f.regs[tick_feed.0 as usize].0].get_type_obj().is_none() {
            anyhow::bail!("the tick's player and feed are not what they should be");
        }
        (default_flags, tick_player, tick_feed, process_at)
    };
    // online, the stream and the local player's number hang off the lobby's client
    let lobby = if online {
        let f = &code.functions[tick_fi];
        let client_t = require_type(code, "pxf.client.ALobbyClient")?;
        let (g, lobby_t) = f.ops.iter().find_map(|op| match op {
            Opcode::GetGlobal { dst, global } if type_name_of(code, f.regs[dst.0 as usize]) == Some("pxf.controllers.$LobbyController") =>
                Some((*global, f.regs[dst.0 as usize].0)),
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the tick reaches no lobby"))?;
        let client_f = find_field(code, lobby_t, "client").ok_or_else(|| anyhow::anyhow!("the lobby has no client"))?;
        Some((g, lobby_t, client_f, client_t, require_fn(code, "get_PlayerSyncStream", Some("pxf.client.ALobbyClient"))?,
            require_fn(code, "get_PlayerSlotIndex", Some("pxf.client.ALobbyClient"))?))
    } else { None };
    let sim_stream_f = if online { 0 } else { this_field(code, "_simulatedRollbackDataSyncStream")? };

    let int = |code: &mut Bytecode, v: i32| RefInt(add_int(code, v));
    let (i0, i1, i3, i6, i8, i255) = (int(code, 0), int(code, 1), int(code, 3), int(code, 6), int(code, 8), int(code, 255));
    let (i_sum, i_keep, i_cap, i_far) = (int(code, SKIP_SUM), int(code, SKIP_KEEP), int(code, opts.cap), int(code, 200));
    let (i_count, i_bad, i_from, i_to, i_checked) = (int(code, SKIP_COUNT), int(code, SKIP_BAD),
        int(code, SKIP_FROM), int(code, SKIP_TO), int(code, SKIP_CHECKED));
    let i_late = int(code, SKIP_LATE);
    // audit: how many states the open rollback restored, and the differing frames of the
    // rollbacks that restored more than one (read back as thousands in the too-new count)
    let (i_pops, i_bad_multi, i1000) = (int(code, -10), int(code, -11), int(code, 1000));
    let (i_dump, i_dump_keep) = (int(code, SKIP_DUMP), int(code, SKIP_DUMP_KEEP));
    let frame_dump = require_fn(code, "getFrameDump", Some("pxf.core.Match"))?;
    let say = require_fn(code, "error", Some("pxf.core.$Tildebugger"))?;
    let say_flag_t = fn_arg_type(code, say, 1)?;
    let str_add = require_fn(code, "__add__", Some("$String"))?;
    let (was_g, now_g) = if opts.dump {
        (add_string_const(code, "RBDIFF skip left: "), add_string_const(code, "RBDIFF replay left: "))
    } else { (0, 0) };
    let (i_top, i_depth, i_states) = (int(code, SKIP_TOP), int(code, SKIP_DEPTH), int(code, opts.states));
    if code.ints[i1.0] != 1 { anyhow::bail!("no one") }
    let g_tab = RefGlobal(g_tab);

    // small pieces every block below is built from
    struct K { m: Reg, key: Reg, boxed: Reg, v: Reg, t1: Reg, t2: Reg, got: Reg }
    let consts = move |a: &mut Asm| K { m: a.reg(tab_t), key: a.reg(t_int), boxed: a.reg(t_dyn), v: a.reg(t_void),
        t1: a.reg(t_int), t2: a.reg(t_int), got: a.reg(t_dyn) };
    // key = ((frame & 255) << 6) + slot, slot a register
    let key_of = move |a: &mut Asm, k: &K, frame: Reg, slot: Reg| {
        a.op(Opcode::Int { dst: k.t1, ptr: i255 });
        a.op(Opcode::And { dst: k.key, a: frame, b: k.t1 });
        a.op(Opcode::Int { dst: k.t1, ptr: i6 });
        a.op(Opcode::Shl { dst: k.key, a: k.key, b: k.t1 });
        a.op(Opcode::Add { dst: k.key, a: k.key, b: slot });
    };
    let put = move |a: &mut Asm, k: &K, value: Reg| {
        a.op(Opcode::ToDyn { dst: k.boxed, src: value });
        a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.boxed });
    };
    let get = move |a: &mut Asm, k: &K| a.op(Opcode::Call2 { dst: k.got, fun: RefFun(tab_get), arg0: k.m, arg1: k.key });
    // counter at a constant key += 1
    let bump = move |a: &mut Asm, k: &K, at: RefInt| {
        let have = a.label();
        a.op(Opcode::Int { dst: k.key, ptr: at });
        get(a, k);
        a.op(Opcode::Int { dst: k.t2, ptr: i0 });
        a.jnull(k.got, have);
        a.op(Opcode::SafeCast { dst: k.t2, src: k.got });
        a.place(have);
        a.op(Opcode::Incr { dst: k.t2 });
        put(a, k, k.t2);
    };

    // the saved objects the match holds outside its tree (timers and the like). the engine
    // restores one of these only if it was marked when a state was saved, and it marks them
    // only at a confirmed frame; a state saved ahead has to do that marking itself (see the
    // local notes)
    let (f_reg, list_t) = field_and_type(code, class, "m_additionalSerializables")?;
    let node = "pxf.util.DLinkedListNode";
    let node_t = require_type(code, node)?;
    let f_first = find_field(code, list_t, "first").ok_or_else(|| anyhow::anyhow!("the list has no first"))?;
    let (f_value, value_t) = field_and_type(code, node, "value")?;
    let (f_next, _) = field_and_type(code, node, "next")?;
    // (the objects the match ticks, fighters and what they spawn among them, carry the same
    // mark and are dropped at a restore the same way: they are walked too)
    let held_t = fn_arg_type(code, require_fn(code, "registerSerializable", Some("pxf.core.Match"))?, 1)?;
    let ticked_t = fn_arg_type(code, require_fn(code, "snapshotTickables", Some("pxf.core.Match"))?, 1)?;
    let marks = |vt: usize| -> anyhow::Result<[usize; 4]> {
        let held = |name: &str| -> anyhow::Result<usize> {
            match code.types.get(vt) {
                Some(Type::Virtual { fields }) => fields.iter().position(|f| s(code, f.name) == name)
                    .ok_or_else(|| anyhow::anyhow!("a saved object has no {name}")),
                _ => anyhow::bail!("a saved object is not a field list in this build"),
            }
        };
        Ok([held("get_disposed")?, held("get_staled")?, held("stable")?, held("initFrame")?])
    };
    let (held_m, ticked_m) = (marks(held_t)?, marks(ticked_t)?);
    let (f_stack, stack_t) = field_and_type(code, class, "tickStack")?;
    // the lists the engine itself visits when it saves what it ticks
    let stack_lists: Vec<usize> = {
        let fx = require_fn(code, "invoke", Some("pxf.core.TickStack"))?;
        let fi = function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("the ticked objects are not visited"))?;
        let f = &code.functions[fi];
        f.ops.iter().filter_map(|op| match op {
            Opcode::GetThis { dst, field } if f.regs[dst.0 as usize].0 == list_t => Some(field.0),
            _ => None,
        }).collect()
    };
    if stack_lists.is_empty() {
        anyhow::bail!("the ticked objects are in no list");
    }
    // every saved object still in play: marked (`after` none), or unmarked if made after `after`
    let mark_saved = move |a: &mut Asm, after: Option<Reg>| {
        let stack = a.reg(stack_t);
        let mut lists: Vec<(Option<usize>, usize, [usize; 4])> = vec![(None, f_reg, held_m)];
        lists.extend(stack_lists.iter().map(|l| (Some(*l), ticked_t, ticked_m)));
        for (in_stack, vt_or_field, [h_gone, h_staled, h_stable, h_made]) in lists {
            let vt = if in_stack.is_some() { vt_or_field } else { held_t };
            let (list, nd, nx, val, v, b, made) = (a.reg(list_t), a.reg(node_t), a.reg(node_t), a.reg(value_t),
                a.reg(vt), a.reg(t_bool), a.reg(t_int));
            let (lp, next, end) = (a.label(), a.label(), a.label());
            match in_stack {
                None => a.op(Opcode::GetThis { dst: list, field: RefField(vt_or_field) }),
                Some(l) => {
                    a.op(Opcode::GetThis { dst: stack, field: RefField(f_stack) });
                    a.jnull(stack, end);
                    a.op(Opcode::Field { dst: list, obj: stack, field: RefField(l) });
                }
            }
            a.jnull(list, end);
            a.op(Opcode::Field { dst: nd, obj: list, field: RefField(f_first) });
            a.place_loop(lp);
            a.jnull(nd, end);
            a.op(Opcode::Field { dst: val, obj: nd, field: RefField(f_value) });
            a.op(Opcode::ToVirtual { dst: v, src: val });
            a.jnull(v, next);
            a.op(Opcode::CallMethod { dst: b, field: RefField(h_gone), args: vec![v] });
            a.jtrue(b, next);
            a.op(Opcode::CallMethod { dst: b, field: RefField(h_staled), args: vec![v] });
            a.jtrue(b, next);
            match after {
                None => a.op(Opcode::Bool { dst: b, value: hlbc::types::ValBool(true) }),
                Some(frame) => {
                    a.op(Opcode::Field { dst: made, obj: v, field: RefField(h_made) });
                    a.jsgte(frame, made, next);
                    a.op(Opcode::Bool { dst: b, value: hlbc::types::ValBool(false) });
                }
            }
            a.op(Opcode::SetField { obj: v, field: RefField(h_stable), src: b });
            a.place(next);
            a.op(Opcode::Field { dst: nx, obj: nd, field: RefField(f_next) });
            a.op(Opcode::Mov { dst: nd, src: nx });
            a.jalways(lp);
            a.place(end);
        }
    };
    // key of the frame of the saved state at a level (1 = oldest)
    let i_level = int(code, -20);
    let level_key = move |a: &mut Asm, k: &K, level: Reg| {
        a.op(Opcode::Int { dst: k.key, ptr: i_level });
        a.op(Opcode::Sub { dst: k.key, a: k.key, b: level });
    };

    // ---- a tick starts: the table exists ----
    {
        let f = &mut code.functions[tick_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (m, v) = (a.reg(tab_t), a.reg(t_void));
        let have = a.label();
        a.op(Opcode::GetGlobal { dst: m, global: g_tab });
        a.jnotnull(m, have);
        a.op(Opcode::New { dst: m });
        a.op(Opcode::Call1 { dst: v, fun: RefFun(tab_new), arg0: m });
        a.op(Opcode::SetGlobal { global: g_tab, src: m });
        a.place(have);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }
    // (the front insert moved everything after it)
    let front = code.functions[tick_fi].ops.iter().position(|op| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == feed_process))
        .ok_or_else(|| anyhow::anyhow!("the tick feeds no input"))? - process_at;

    // ---- the tick has simulated a frame: note the state checksum it left ----
    {
        let f = &mut code.functions[tick_fi];
        let at = f.ops.iter().position(|op| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == base_tick))
            .ok_or_else(|| anyhow::anyhow!("the tick simulates nothing"))? + 1;
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let (fr, slot, sum) = (a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let end = a.label();
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        a.jnull(k.m, end);
        a.op(Opcode::GetThis { dst: fr, field: RefField(f_cur) });
        a.op(Opcode::Int { dst: slot, ptr: i_sum });
        key_of(&mut a, &k, fr, slot);
        a.op(Opcode::Call1 { dst: sum, fun: RefFun(checksum), arg0: Reg(0) });
        put(&mut a, &k, sum);
        if opts.dump {
            let (text, boxed) = (a.reg(ty::string()), a.reg(t_dyn));
            a.op(Opcode::Int { dst: slot, ptr: i_dump });
            key_of(&mut a, &k, fr, slot);
            a.op(Opcode::Call1 { dst: text, fun: RefFun(frame_dump), arg0: Reg(0) });
            // (a string is an object already: boxing it would wrap it a second time)
            a.op(Opcode::UnsafeCast { dst: boxed, src: text });
            a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: boxed });
        }
        // a match's first frame is where the engine saves its first state: one state, at frame one
        let (replaying, one) = (a.reg(t_bool), a.reg(t_int));
        a.op(Opcode::GetThis { dst: replaying, field: RefField(f_replaying) });
        a.jtrue(replaying, end);
        a.op(Opcode::Int { dst: one, ptr: i1 });
        a.jnoteq(fr, one, end);
        a.op(Opcode::Int { dst: k.key, ptr: i_top });
        put(&mut a, &k, one);
        a.op(Opcode::Int { dst: k.key, ptr: i_depth });
        put(&mut a, &k, one);
        level_key(&mut a, &k, one);
        put(&mut a, &k, one);
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // ---- the tick is about to feed a player's input: note the four words it holds ----
    {
        let f = &mut code.functions[tick_fi];
        let at = process_at + front;
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let (fr, slot, word, ctl) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(controls_t));
        let end = a.label();
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        a.jnull(k.m, end);
        a.jnull(tick_feed, end);
        a.op(Opcode::Call1 { dst: ctl, fun: RefFun(feed_controls), arg0: tick_feed });
        a.jnull(ctl, end);
        // the frame being simulated is the one after the current
        a.op(Opcode::GetThis { dst: fr, field: RefField(f_cur) });
        a.op(Opcode::Incr { dst: fr });
        a.op(Opcode::Int { dst: k.t2, ptr: i3 });
        a.op(Opcode::Shl { dst: slot, a: tick_player, b: k.t2 });
        for w in 0..4 {
            match w {
                0 => a.op(Opcode::Field { dst: word, obj: ctl, field: RefField(ctl_buttons.0) }),
                1 => a.op(Opcode::Field { dst: word, obj: ctl, field: RefField(ctl_flags.0) }),
                2 => a.op(Opcode::Call1 { dst: word, fun: RefFun(ctl_left), arg0: ctl }),
                _ => a.op(Opcode::Call1 { dst: word, fun: RefFun(ctl_right), arg0: ctl }),
            }
            key_of(&mut a, &k, fr, slot);
            put(&mut a, &k, word);
            a.op(Opcode::Incr { dst: slot });
        }
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // ---- the rollback decision ----
    // the count of newly confirmed frames: the one register the replay counts down
    let newly = {
        let f = &code.functions[checks_fi];
        let mut decrs = f.ops.iter().filter_map(|op| match op { Opcode::Decr { dst } => Some(*dst), _ => None });
        let r = decrs.next().ok_or_else(|| anyhow::anyhow!("the replay counts nothing down"))?;
        if decrs.next().is_some() || f.regs[r.0 as usize].0 != t_int { anyhow::bail!("the replay's count is unclear") }
        r
    };
    // where the single-state mode's rollback begins: the branch taken when the every-frame flag is off
    let single_at = {
        let f = &code.functions[checks_fi];
        f.ops.windows(2).enumerate().find_map(|(i, w)| match (&w[0], &w[1]) {
            (Opcode::Field { dst, obj, field }, Opcode::JFalse { cond, offset }) if dst == cond => {
                let named = match &code.types[f.regs[obj.0 as usize].0] {
                    Type::Virtual { fields } => fields.get(field.0).map(|x| s(code, x.name)),
                    _ => None,
                };
                (named == Some("minimizeRollbackCatchup")).then_some((i as i32 + 2 + offset) as usize)
            }
            _ => None,
        }).ok_or_else(|| anyhow::anyhow!("the rollback has one mode only"))?
    };
    let replay_end = |f: &hlbc::types::Function| f.ops.iter().rposition(|op| matches!(op, Opcode::SetThis { field, .. } if field.0 == f_replaying))
        .ok_or_else(|| anyhow::anyhow!("the rollback replays nothing"));
    if replay_end(&code.functions[checks_fi])? < single_at {
        anyhow::bail!("the single-state rollback is not where it should be");
    }

    // where a skip carries on: the end of the path the engine takes when nothing was confirmed.
    // found before anything is inserted, and moved along by what is inserted before it
    let mut skip_to = {
        let f = &code.functions[checks_fi];
        let end = replay_end(f)?;
        let (jump, off) = f.ops.iter().enumerate().skip(end)
            .find_map(|(i, op)| match op { Opcode::JAlways { offset } => Some((i, *offset)), _ => None })
            .ok_or_else(|| anyhow::anyhow!("the rollback leads nowhere"))?;
        let t = (jump as i32 + 1 + off) as usize;
        let timed = t >= 5 && matches!(f.ops.get(t - 1), Some(Opcode::Call1 { fun, .. }) if fun.0 == measure_push)
            && matches!(f.ops.get(t - 5), Some(Opcode::GetThis { field, .. }) if field.0 == f_bench);
        if !timed || t <= end { anyhow::bail!("the path past a rollback is not what it was") }
        t - 5
    };

    // the frame a rollback has to start from, set where the decision is made and read where the
    // states are restored
    let target = Reg(add_regs(&mut code.functions[checks_fi], &[t_int]));

    // ---- the replay is over: one state is saved, at the confirmed frame. checking: compare what
    //      the replay left with what a skip kept ----
    {
        let f = &mut code.functions[checks_fi];
        let at = replay_end(f)? + 1;
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let tail = a.label();
        let (fr, last, slot, x, y, was) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_dyn));
        let bad_f = a.reg(ty::float());
        let (end, lp, fin, bad, same) = (a.label(), a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        a.jnull(k.m, end);
        if opts.verify || opts.audit {
        a.op(Opcode::Int { dst: k.key, ptr: i_from });
        get(&mut a, &k);
        a.jnull(k.got, tail);
        a.op(Opcode::SafeCast { dst: fr, src: k.got });
        a.op(Opcode::Int { dst: k.key, ptr: i_to });
        get(&mut a, &k);
        a.jnull(k.got, tail);
        a.op(Opcode::SafeCast { dst: last, src: k.got });
        a.place_loop(lp);
        a.jslt(last, fr, fin);
        a.op(Opcode::Int { dst: slot, ptr: i_sum });
        key_of(&mut a, &k, fr, slot);
        get(&mut a, &k);
        a.op(Opcode::Mov { dst: was, src: k.got });
        a.op(Opcode::Int { dst: slot, ptr: i_keep });
        key_of(&mut a, &k, fr, slot);
        get(&mut a, &k);
        a.jnull(was, bad);
        a.jnull(k.got, bad);
        a.op(Opcode::SafeCast { dst: x, src: was });
        a.op(Opcode::SafeCast { dst: y, src: k.got });
        a.jeq(x, y, same);
        a.place(bad);
        bump(&mut a, &k, i_bad);
        a.op(Opcode::ToSFloat { dst: bad_f, src: k.t2 });
        a.op(Opcode::SetThis { field: RefField(f_stat_bad), src: bad_f });
        if opts.audit {
            let single = a.label();
            a.op(Opcode::Int { dst: k.key, ptr: i_pops });
            get(&mut a, &k);
            a.jnull(k.got, single);
            a.op(Opcode::SafeCast { dst: x, src: k.got });
            a.op(Opcode::Int { dst: y, ptr: i1 });
            a.jsgte(y, x, single);
            bump(&mut a, &k, i_bad_multi);
            a.op(Opcode::Int { dst: y, ptr: i1000 });
            a.op(Opcode::Mul { dst: y, a: k.t2, b: y });
            a.op(Opcode::ToSFloat { dst: bad_f, src: y });
            a.op(Opcode::SetThis { field: RefField(f_stat_late), src: bad_f });
            a.place(single);
        }
        if opts.dump {
            let (text, head, flag, quiet) = (a.reg(ty::string()), a.reg(ty::string()), a.reg(say_flag_t), a.label());
            for (slot_at, head_g) in [(i_dump_keep, was_g), (i_dump, now_g)] {
                a.op(Opcode::Int { dst: slot, ptr: slot_at });
                key_of(&mut a, &k, fr, slot);
                get(&mut a, &k);
                a.jnull(k.got, quiet);
                a.op(Opcode::SafeCast { dst: text, src: k.got });
                a.op(Opcode::GetGlobal { dst: head, global: RefGlobal(head_g) });
                a.op(Opcode::Call2 { dst: text, fun: RefFun(str_add), arg0: head, arg1: text });
                a.op(Opcode::Null { dst: flag });
                a.op(Opcode::Call2 { dst: k.v, fun: RefFun(say), arg0: text, arg1: flag });
            }
            a.place(quiet);
        }
        a.place(same);
        a.op(Opcode::Incr { dst: fr });
        a.jalways(lp);
        a.place(fin);
        bump(&mut a, &k, i_checked);
        if opts.verify { a.op(Opcode::SetThis { field: RefField(f_stat_count), src: k.t2 }); }
        a.op(Opcode::Int { dst: k.key, ptr: i_from });
        a.op(Opcode::Null { dst: k.boxed });
        a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.boxed });
        }
        a.place(tail);
        a.op(Opcode::GetThis { dst: fr, field: RefField(f_confirm) });
        a.op(Opcode::Int { dst: k.key, ptr: i_top });
        put(&mut a, &k, fr);
        a.op(Opcode::Int { dst: last, ptr: i1 });
        a.op(Opcode::Int { dst: k.key, ptr: i_depth });
        put(&mut a, &k, last);
        level_key(&mut a, &k, last);
        put(&mut a, &k, fr);
        a.place(end);
        let (ops, regs) = a.finish();
        skip_to += ops.len();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // ---- the saved state has been restored: the replay records checksums from there to the
    //      confirmed frame, and the saved state is behind by nothing ----
    {
        let f = &mut code.functions[checks_fi];
        let at = f.ops.iter().enumerate().skip(single_at)
            .find_map(|(i, op)| matches!(op, Opcode::Call1 { fun, .. } if fun.0 == pop_state).then_some(i + 1))
            .ok_or_else(|| anyhow::anyhow!("the single-state rollback restores nothing"))?;
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let (now, depth, pops) = (a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let (no_depth, more, restored, none_left) = (a.label(), a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        // the engine has restored the newest state. one saved past the frame this rollback has
        // to start from is no use to it: the next one down is restored, as far as there are any.
        // with none saved ahead, this restores nothing more and drops nothing
        a.op(Opcode::Int { dst: depth, ptr: i1 });
        a.op(Opcode::Int { dst: pops, ptr: i1 });
        a.jnull(k.m, no_depth);
        a.op(Opcode::Int { dst: k.key, ptr: i_depth });
        get(&mut a, &k);
        a.jnull(k.got, no_depth);
        a.op(Opcode::SafeCast { dst: depth, src: k.got });
        a.place(no_depth);
        a.place_loop(more);
        a.op(Opcode::GetThis { dst: now, field: RefField(f_cur) });
        a.jsgte(target, now, restored);
        a.jsgte(pops, depth, restored);
        a.op(Opcode::Call1 { dst: k.v, fun: RefFun(pop_state), arg0: Reg(0) });
        a.op(Opcode::Incr { dst: pops });
        a.jalways(more);
        a.place(restored);
        // what is left under the restored one is older than it and never wanted again
        a.jsgte(pops, depth, none_left);
        // (PEPTIDE_ROLLBACK_SKIP_NOFLUSH leaves them: a test of what dropping them does)
        if std::env::var("PEPTIDE_ROLLBACK_SKIP_NOFLUSH").is_err() {
            a.op(Opcode::Call1 { dst: k.v, fun: RefFun(flush_states), arg0: Reg(0) });
        }
        a.place(none_left);
        if opts.audit {
            let skip = a.label();
            a.jnull(k.m, skip);
            a.op(Opcode::Int { dst: k.key, ptr: i_pops });
            put(&mut a, &k, pops);
            a.place(skip);
        }
        if opts.audit {
            // a rollback must never start from a state past the frame it has to start from
            let (fine, bad_f) = (a.label(), a.reg(ty::float()));
            a.jnull(k.m, fine);
            a.op(Opcode::GetThis { dst: now, field: RefField(f_cur) });
            a.jsgte(target, now, fine);
            bump(&mut a, &k, i_late);
            a.op(Opcode::ToSFloat { dst: bad_f, src: k.t2 });
            a.op(Opcode::SetThis { field: RefField(f_stat_late), src: bad_f });
            a.place(fine);
        }
        if opts.audit {
            // the frames between the restored state and the first newly confirmed one were
            // confirmed by skips: keep the checksums those recorded, to hold the replay to
            let (fr, last, slot, lp, done) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.label(), a.label());
            a.jnull(k.m, done);
            a.op(Opcode::GetThis { dst: last, field: RefField(f_confirm) });
            a.op(Opcode::Sub { dst: last, a: last, b: newly });
            a.op(Opcode::GetThis { dst: fr, field: RefField(f_cur) });
            a.op(Opcode::Incr { dst: fr });
            a.jslt(last, fr, done);
            a.op(Opcode::Int { dst: k.key, ptr: i_from });
            put(&mut a, &k, fr);
            a.op(Opcode::Int { dst: k.key, ptr: i_to });
            put(&mut a, &k, last);
            a.place_loop(lp);
            a.jslt(last, fr, done);
            a.op(Opcode::Int { dst: slot, ptr: i_sum });
            key_of(&mut a, &k, fr, slot);
            get(&mut a, &k);
            a.op(Opcode::Int { dst: slot, ptr: i_keep });
            key_of(&mut a, &k, fr, slot);
            a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.got });
            if opts.dump {
                a.op(Opcode::Int { dst: slot, ptr: i_dump });
                key_of(&mut a, &k, fr, slot);
                get(&mut a, &k);
                a.op(Opcode::Int { dst: slot, ptr: i_dump_keep });
                key_of(&mut a, &k, fr, slot);
                a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.got });
            }
            a.op(Opcode::Incr { dst: fr });
            a.jalways(lp);
            a.place(done);
        }
        a.op(Opcode::GetThis { dst: newly, field: RefField(f_confirm) });
        a.op(Opcode::GetThis { dst: now, field: RefField(f_cur) });
        a.op(Opcode::Sub { dst: newly, a: newly, b: now });
        let (ops, regs) = a.finish();
        skip_to += ops.len();
        add_regs(f, &regs);
        insert_ops_at(f, at, ops)?;
    }

    // ---- frames were confirmed: would a replay feed anything the match did not already use? ----
    {
        let f = &mut code.functions[checks_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let k = consts(&mut a);
        let (newc, oldc, cur, fr, i, len, local) = (a.reg(t_int), a.reg(t_int), a.reg(t_int),
            a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let (top, depth, behind, saving) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let (slot, absent, lim, got_word, sum) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int));
        let e = [a.reg(t_int), a.reg(t_int), a.reg(t_int), a.reg(t_int)];
        let (arr, bytes, pl) = (a.reg(players_t), a.reg(arr_bytes_t), a.reg(t_dyn));
        let (st, grp, cgrp, d, c) = (a.reg(stream_t), a.reg(group_t), a.reg(group_t), a.reg(frame_t), a.reg(frame_t));
        let flags_of = a.reg(default_flags.2);
        let (fall, ok, loop_f, next_f, loop_i, cont, stored, take, cmp, no_sum) = (a.label(), a.label(), a.label(),
            a.label(), a.label(), a.label(), a.label(), a.label(), a.label(), a.label());
        // a rollback starts from the last frame confirmed before this confirmation, unless
        // something below says otherwise
        a.op(Opcode::GetThis { dst: newc, field: RefField(f_confirm) });
        a.op(Opcode::Sub { dst: oldc, a: newc, b: newly });
        a.op(Opcode::Mov { dst: target, src: oldc });
        a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
        a.jnull(k.m, fall);
        a.op(Opcode::GetThis { dst: cur, field: RefField(f_cur) });
        // not if the window is wider than the table
        a.op(Opcode::Sub { dst: k.t2, a: cur, b: oldc });
        a.op(Opcode::Int { dst: lim, ptr: i_far });
        a.jsgte(k.t2, lim, fall);
        match lobby {
            Some((g, lobby_t, client_f, client_t, get_stream, get_slot)) => {
                let (lob, client) = (a.reg(lobby_t), a.reg(client_t));
                a.op(Opcode::GetGlobal { dst: lob, global: g });
                a.op(Opcode::Field { dst: client, obj: lob, field: RefField(client_f) });
                a.jnull(client, fall);
                a.op(Opcode::Call1 { dst: st, fun: RefFun(get_stream), arg0: client });
                a.op(Opcode::Call1 { dst: local, fun: RefFun(get_slot), arg0: client });
            }
            None => {
                a.op(Opcode::GetThis { dst: st, field: RefField(sim_stream_f) });
                a.op(Opcode::Int { dst: local, ptr: i0 });
            }
        }
        a.jnull(st, fall);
        a.op(Opcode::Call2 { dst: cgrp, fun: RefFun(get_group), arg0: st, arg1: newc });
        a.op(Opcode::Int { dst: absent, ptr: no_input });
        a.op(Opcode::Mov { dst: fr, src: oldc });
        a.op(Opcode::Incr { dst: fr });
        a.place_loop(loop_f);
        a.jslt(cur, fr, ok);
        a.op(Opcode::Call2 { dst: grp, fun: RefFun(get_group), arg0: st, arg1: fr });
        a.jnull(grp, fall);
        // a frame being confirmed needs its checksum on record
        a.jslt(newc, fr, no_sum);
        a.op(Opcode::Int { dst: slot, ptr: i_sum });
        key_of(&mut a, &k, fr, slot);
        get(&mut a, &k);
        a.jnull(k.got, fall);
        a.place(no_sum);
        a.op(Opcode::GetThis { dst: arr, field: RefField(f_players) });
        a.jnull(arr, fall);
        a.op(Opcode::Field { dst: len, obj: arr, field: RefField(arr_len_f) });
        a.op(Opcode::Field { dst: bytes, obj: arr, field: RefField(arr_arr_f) });
        a.op(Opcode::Int { dst: i, ptr: i0 });
        a.place_loop(loop_i);
        a.jsgte(i, len, next_f);
        a.op(Opcode::GetArray { dst: pl, array: bytes, index: i });
        a.jnull(pl, cont);
        a.op(Opcode::Call2 { dst: d, fun: RefFun(get_frame), arg0: grp, arg1: i });
        a.jnull(d, fall);
        // the engine's rule for which input a tick feeds: the local player's and a confirmed
        // frame's are the stored ones (an absent one is empty); a guess is the remote's input
        // at the confirmed frame, or online its own stored input when that has arrived
        a.jeq(i, local, stored);
        a.jsgte(newc, fr, stored);
        if online {
            a.op(Opcode::Field { dst: e[0], obj: d, field: RefField(frame_word[0]) });
            a.jnoteq(e[0], absent, take);
        }
        a.jnull(cgrp, fall);
        a.op(Opcode::Call2 { dst: c, fun: RefFun(get_frame), arg0: cgrp, arg1: i });
        a.jnull(c, fall);
        for w in 0..4 { a.op(Opcode::Field { dst: e[w], obj: c, field: RefField(frame_word[w]) }); }
        a.jalways(cmp);
        a.place(stored);
        a.op(Opcode::Field { dst: e[0], obj: d, field: RefField(frame_word[0]) });
        a.jnoteq(e[0], absent, take);
        a.op(Opcode::Int { dst: e[0], ptr: i0 });
        a.op(Opcode::GetGlobal { dst: flags_of, global: default_flags.0 });
        a.op(Opcode::Field { dst: e[1], obj: flags_of, field: default_flags.1 });
        a.op(Opcode::Int { dst: e[2], ptr: i0 });
        a.op(Opcode::Int { dst: e[3], ptr: i0 });
        a.jalways(cmp);
        a.place(take);
        for w in 0..4 { a.op(Opcode::Field { dst: e[w], obj: d, field: RefField(frame_word[w]) }); }
        a.place(cmp);
        a.op(Opcode::Int { dst: k.t2, ptr: i3 });
        a.op(Opcode::Shl { dst: slot, a: i, b: k.t2 });
        for w in e {
            key_of(&mut a, &k, fr, slot);
            get(&mut a, &k);
            a.jnull(k.got, fall);
            a.op(Opcode::SafeCast { dst: got_word, src: k.got });
            a.jnoteq(got_word, w, fall);
            a.op(Opcode::Incr { dst: slot });
        }
        a.place(cont);
        a.op(Opcode::Incr { dst: i });
        a.jalways(loop_i);
        a.place(next_f);
        a.op(Opcode::Incr { dst: fr });
        a.jalways(loop_f);
        a.place(ok);
        a.op(Opcode::Mov { dst: fr, src: oldc });
        a.op(Opcode::Incr { dst: fr });
        let jump_out = if opts.verify {
            // keep what a skip would have left, and let the rollback go ahead
            let (lp, done) = (a.label(), a.label());
            a.place_loop(lp);
            a.jslt(cur, fr, done);
            a.op(Opcode::Int { dst: slot, ptr: i_sum });
            key_of(&mut a, &k, fr, slot);
            get(&mut a, &k);
            a.op(Opcode::Int { dst: slot, ptr: i_keep });
            key_of(&mut a, &k, fr, slot);
            a.op(Opcode::Call3 { dst: k.v, fun: RefFun(tab_set), arg0: k.m, arg1: k.key, arg2: k.got });
            a.op(Opcode::Incr { dst: fr });
            a.jalways(lp);
            a.place(done);
            a.op(Opcode::Mov { dst: fr, src: oldc });
            a.op(Opcode::Incr { dst: fr });
            a.op(Opcode::Int { dst: k.key, ptr: i_from });
            put(&mut a, &k, fr);
            a.op(Opcode::Int { dst: k.key, ptr: i_to });
            put(&mut a, &k, cur);
            None
        } else {
            // every guess was right. is the newest saved state close enough behind?
            let (skip, save) = (a.label(), a.label());
            a.op(Opcode::Int { dst: saving, ptr: i0 });
            a.op(Opcode::Int { dst: k.key, ptr: i_top });
            get(&mut a, &k);
            a.jnull(k.got, fall);
            a.op(Opcode::SafeCast { dst: top, src: k.got });
            a.op(Opcode::Int { dst: k.key, ptr: i_depth });
            get(&mut a, &k);
            a.jnull(k.got, fall);
            a.op(Opcode::SafeCast { dst: depth, src: k.got });
            a.jslt(newc, top, skip);                 // one is saved ahead and still waiting
            a.op(Opcode::Sub { dst: behind, a: newc, b: top });
            a.op(Opcode::Int { dst: lim, ptr: i_cap });
            a.jslt(behind, lim, skip);
            a.op(Opcode::Int { dst: lim, ptr: i_states });
            a.jslt(depth, lim, save);
            // no room to save another: take the rollback, from the newest saved state. every
            // frame up to the confirmed one is as it was guessed, so that state is a true one
            a.op(Opcode::Mov { dst: target, src: newc });
            a.jalways(fall);
            a.place(save);
            a.op(Opcode::Int { dst: saving, ptr: i1 });
            a.place(skip);
            // the confirmed frames' checksums go on record, as the replay would have put them
            let (lp, done) = (a.label(), a.label());
            a.place_loop(lp);
            a.jslt(newc, fr, done);
            a.op(Opcode::Int { dst: slot, ptr: i_sum });
            key_of(&mut a, &k, fr, slot);
            get(&mut a, &k);
            a.jnull(k.got, done);
            a.op(Opcode::SafeCast { dst: sum, src: k.got });
            a.op(Opcode::Call3 { dst: k.v, fun: RefFun(log_checksum), arg0: Reg(0), arg1: fr, arg2: sum });
            a.op(Opcode::Incr { dst: fr });
            a.jalways(lp);
            a.place(done);
            bump(&mut a, &k, i_count);
            a.op(Opcode::SetThis { field: RefField(f_stat_count), src: k.t2 });
            // save the match as it stands, ahead of the confirmed frame
            let saved = a.label();
            a.op(Opcode::Int { dst: lim, ptr: i0 });
            a.jeq(saving, lim, saved);
            a.op(Opcode::Call1 { dst: k.v, fun: RefFun(push_state), arg0: Reg(0) });
            // everything in play is in that state, so all of it can be restored from it
            mark_saved(&mut a, None);
            a.op(Opcode::Int { dst: k.key, ptr: i_top });
            put(&mut a, &k, cur);
            a.op(Opcode::Incr { dst: depth });
            a.op(Opcode::Int { dst: k.key, ptr: i_depth });
            put(&mut a, &k, depth);
            level_key(&mut a, &k, depth);
            put(&mut a, &k, cur);
            a.place(saved);
            // the engine counted a rollback before it got here; none is being taken
            a.op(Opcode::GetThis { dst: k.t2, field: RefField(f_count) });
            a.op(Opcode::Decr { dst: k.t2 });
            a.op(Opcode::SetThis { field: RefField(f_count), src: k.t2 });
            let at = a.pos();
            a.op(Opcode::JAlways { offset: 0 });
            Some(at)
        };
        a.place(fall);
        {
            // a rollback is being taken. if it has to go under the newest saved state, what was
            // made after the state it ends on was never in that state: unmarked, the engine
            // drops it at the first restore, as it drops anything made after a state
            let (lv, one, at_f, lp, found, none) = (a.reg(t_int), a.reg(t_int), a.reg(t_int), a.label(), a.label(), a.label());
            a.op(Opcode::GetGlobal { dst: k.m, global: g_tab });
            a.jnull(k.m, none);
            a.op(Opcode::Int { dst: k.key, ptr: i_depth });
            get(&mut a, &k);
            a.jnull(k.got, none);
            a.op(Opcode::SafeCast { dst: lv, src: k.got });
            a.op(Opcode::Mov { dst: lim, src: lv });
            a.op(Opcode::Int { dst: one, ptr: i1 });
            a.place_loop(lp);
            level_key(&mut a, &k, lv);
            get(&mut a, &k);
            a.jnull(k.got, none);
            a.op(Opcode::SafeCast { dst: at_f, src: k.got });
            a.jsgte(target, at_f, found);
            a.jsgte(one, lv, found);
            a.op(Opcode::Decr { dst: lv });
            a.jalways(lp);
            a.place(found);
            if opts.audit {
                // for the record: the furthest back any rollback has had to start from
                let (now, age, most, keep) = (a.reg(t_int), a.reg(ty::float()), a.reg(ty::float()), a.label());
                a.op(Opcode::GetThis { dst: now, field: RefField(f_now) });
                a.op(Opcode::Sub { dst: now, a: now, b: at_f });
                a.op(Opcode::ToSFloat { dst: age, src: now });
                a.op(Opcode::GetThis { dst: most, field: RefField(f_stat_age) });
                a.jsgte(most, age, keep);
                a.op(Opcode::SetThis { field: RefField(f_stat_age), src: age });
                a.place(keep);
            }
            a.jsgte(lv, lim, none);          // it ends on the newest one: nothing to unmark
            mark_saved(&mut a, Some(at_f));
            a.place(none);
        }
        let (mut ops, regs) = a.finish();
        if let Some(at) = jump_out {
            let n = ops.len();
            ops[at] = Opcode::JAlways { offset: (skip_to + n) as i32 - (single_at + at) as i32 - 1 };
        }
        add_regs(f, &regs);
        insert_ops_at(f, single_at, ops)?;
    }
    let _ = (t_bool, i1, i8);
    Ok(())
}


/// One rollback match class: a sound the replay plays again starts where it would be had it
/// never been stopped.
///
/// Two maps the match classes share, both keyed by a sound's id. `g_start` holds the clock time
/// the sound last started for real (not as a replay of one a rollback stopped), and is kept.
/// `g_stopped` marks the sounds the rollback in this update stopped, and is emptied at the top
/// of every update. A replayed sound that is marked takes its start time from `g_start`, and the
/// engine's own catch-up then moves it to the time since. The position is never read back off a
/// sound: it reads ahead after a move, and a rollback every frame would compound that.
pub(crate) fn inject_rollback_audio_resume(code: &mut Bytecode, class: &str, g_start: usize, g_stopped: usize) -> anyhow::Result<()> {
    use crate::asm::Asm;
    use hlbc::types::{RefField, RefFun, RefGlobal, Type};
    let (t_f64, t_bool, t_void) = (6usize, 7usize, 0usize);
    let clip = "pxf.audio.AbstractAudioClip";
    let clip_t = require_type(code, clip)?;
    let (audio_id_f, str_t) = field_and_type(code, clip, "audioId")?;
    let stop = require_fn(code, "stop", Some(clip))?;
    let is_playing = require_fn(code, "get_IsPlaying", Some(clip))?;
    let map = "haxe.ds.StringMap";
    let map_t = require_type(code, map)?;
    let map_new = require_fn(code, "__constructor__", Some("haxe.ds.$StringMap"))?;
    let (map_set, map_get, map_exists) = (require_fn(code, "set", Some(map))?,
        require_fn(code, "get", Some(map))?, require_fn(code, "exists", Some(map))?);
    let (map_remove, map_clear) = (require_fn(code, "remove", Some(map))?, require_fn(code, "clear", Some(map))?);
    let objmap_set = require_fn(code, "set", Some("haxe.ds.ObjectMap"))?;
    let sys_time = find_native(code, "sys_time").ok_or_else(|| anyhow::anyhow!("no clock native"))?;
    let t_dyn = code.types.iter().position(|t| matches!(t, Type::Dyn))
        .ok_or_else(|| anyhow::anyhow!("no dynamic type"))?;
    let fun = |code: &Bytecode, name: &str| -> anyhow::Result<usize> {
        let fx = require_fn(code, name, Some(class))?;
        function_index_by_findex(code, fx).ok_or_else(|| anyhow::anyhow!("{class}.{name} has no body"))
    };
    let (update_fi, pop_fi, played_fi) = (fun(code, "update")?, fun(code, "afterPopState")?, fun(code, "onAudioPlayed")?);

    // where a rollback stops the sounds it is undoing, and which register holds the sound
    let (stop_at, stop_clip) = code.functions[pop_fi].ops.iter().enumerate()
        .find_map(|(i, op)| match op {
            Opcode::Call1 { fun, arg0, .. } if fun.0 == stop => Some((i, *arg0)),
            _ => None,
        })
        .ok_or_else(|| anyhow::anyhow!("the rollback stops no sounds"))?;
    if code.functions[pop_fi].regs[stop_clip.0 as usize].0 != clip_t {
        anyhow::bail!("what the rollback stops is not a sound");
    }
    // in the handler for a sound being played: how the sound is read off the event, where a
    // replayed sound's start time is noted, and the registers holding that time and the sound
    let (data_f, data_t, clip_f, note_at, note_time, note_clip) = {
        let f = &code.functions[played_fi];
        let (data_reg, clip_f) = f.ops.iter()
            .find_map(|op| match op {
                Opcode::Field { dst, obj, field } if f.regs[dst.0 as usize].0 == clip_t => Some((*obj, field.0)),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("the played sound is not read off the event"))?;
        let data_f = f.ops.iter()
            .find_map(|op| match op {
                Opcode::Field { dst, obj, field } if *dst == data_reg && obj.0 == 1 => Some(field.0),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("the event's payload is not read"))?;
        let (i, time) = f.ops.iter().enumerate()
            .find_map(|(i, op)| match op {
                Opcode::Call0 { dst, fun } if fun.0 == sys_time => Some((i, *dst)),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("a replayed sound's start is not noted"))?;
        let clip_reg = f.ops[i..].iter()
            .find_map(|op| match op {
                Opcode::Call3 { fun, arg1, .. } if fun.0 == objmap_set => Some(*arg1),
                _ => None,
            })
            .ok_or_else(|| anyhow::anyhow!("a replayed sound's start is not kept"))?;
        if f.regs[clip_reg.0 as usize].0 != clip_t || f.regs[time.0 as usize].0 != t_f64 {
            anyhow::bail!("the noted start is not a sound and a time");
        }
        (data_f, f.regs[data_reg.0 as usize].0, clip_f, i + 1, time, clip_reg)
    };
    let (g_start, g_stopped) = (RefGlobal(g_start), RefGlobal(g_stopped));

    // ---- an update starts: both maps exist, and no sound is marked ----
    {
        let f = &mut code.functions[update_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (m, v) = (a.reg(map_t), a.reg(t_void));
        let (have, done, have_start) = (a.label(), a.label(), a.label());
        a.op(Opcode::GetGlobal { dst: m, global: g_stopped });
        a.jnotnull(m, have);
        a.op(Opcode::New { dst: m });
        a.op(Opcode::Call1 { dst: v, fun: RefFun(map_new), arg0: m });
        a.op(Opcode::SetGlobal { global: g_stopped, src: m });
        a.jalways(done);
        a.place(have);
        a.op(Opcode::Call1 { dst: v, fun: RefFun(map_clear), arg0: m });
        a.place(done);
        a.op(Opcode::GetGlobal { dst: m, global: g_start });
        a.jnotnull(m, have_start);
        a.op(Opcode::New { dst: m });
        a.op(Opcode::Call1 { dst: v, fun: RefFun(map_new), arg0: m });
        a.op(Opcode::SetGlobal { global: g_start, src: m });
        a.place(have_start);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }

    // ---- a rollback is about to stop a sound that is still playing: mark it ----
    {
        let f = &mut code.functions[pop_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (m, id, on, v, boxed) = (a.reg(map_t), a.reg(str_t), a.reg(t_bool), a.reg(t_void), a.reg(t_dyn));
        let end = a.label();
        a.op(Opcode::Call1 { dst: on, fun: RefFun(is_playing), arg0: stop_clip });
        a.jfalse(on, end);
        a.op(Opcode::Field { dst: id, obj: stop_clip, field: RefField(audio_id_f) });
        a.jnull(id, end);
        a.op(Opcode::GetGlobal { dst: m, global: g_stopped });
        a.jnull(m, end);
        a.op(Opcode::ToDyn { dst: boxed, src: on });
        a.op(Opcode::Call3 { dst: v, fun: RefFun(map_set), arg0: m, arg1: id, arg2: boxed });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, stop_at, ops)?;
    }

    // ---- the replay notes a sound's start: a marked one started when it first did ----
    // (inserted before the block after it, which goes at the front and would move this point)
    {
        let f = &mut code.functions[played_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (m, id, was, yes) = (a.reg(map_t), a.reg(str_t), a.reg(t_dyn), a.reg(t_bool));
        let end = a.label();
        a.jnull(note_clip, end);
        a.op(Opcode::Field { dst: id, obj: note_clip, field: RefField(audio_id_f) });
        a.jnull(id, end);
        a.op(Opcode::GetGlobal { dst: m, global: g_stopped });
        a.jnull(m, end);
        a.op(Opcode::Call2 { dst: yes, fun: RefFun(map_exists), arg0: m, arg1: id });
        a.jfalse(yes, end);
        a.op(Opcode::Call2 { dst: yes, fun: RefFun(map_remove), arg0: m, arg1: id });
        a.op(Opcode::GetGlobal { dst: m, global: g_start });
        a.jnull(m, end);
        a.op(Opcode::Call2 { dst: was, fun: RefFun(map_get), arg0: m, arg1: id });
        a.jnull(was, end);
        a.op(Opcode::SafeCast { dst: note_time, src: was });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_at(f, note_at, ops)?;
    }

    // ---- any sound is played: unless it is a marked one coming back, this is when it started ----
    {
        let f = &mut code.functions[played_fi];
        let mut a = Asm::new(f.regs.len() as u32);
        let (data, c, m, id) = (a.reg(data_t), a.reg(clip_t), a.reg(map_t), a.reg(str_t));
        let (yes, now, boxed, v) = (a.reg(t_bool), a.reg(t_f64), a.reg(t_dyn), a.reg(t_void));
        let (end, record) = (a.label(), a.label());
        a.jnull(Reg(1), end);
        a.op(Opcode::Field { dst: data, obj: Reg(1), field: RefField(data_f) });
        a.jnull(data, end);
        a.op(Opcode::Field { dst: c, obj: data, field: RefField(clip_f) });
        a.jnull(c, end);
        a.op(Opcode::Field { dst: id, obj: c, field: RefField(audio_id_f) });
        a.jnull(id, end);
        a.op(Opcode::GetGlobal { dst: m, global: g_stopped });
        a.jnull(m, record);
        a.op(Opcode::Call2 { dst: yes, fun: RefFun(map_exists), arg0: m, arg1: id });
        a.jtrue(yes, end);
        a.place(record);
        a.op(Opcode::GetGlobal { dst: m, global: g_start });
        a.jnull(m, end);
        a.op(Opcode::Call0 { dst: now, fun: RefFun(sys_time) });
        a.op(Opcode::ToDyn { dst: boxed, src: now });
        a.op(Opcode::Call3 { dst: v, fun: RefFun(map_set), arg0: m, arg1: id, arg2: boxed });
        a.place(end);
        let (ops, regs) = a.finish();
        add_regs(f, &regs);
        insert_ops_front(f, ops);
    }
    Ok(())
}

#!/usr/bin/env python3
"""rollback_parity.py -- does a converted fighter play the same when the match rolls back?

an online match keeps saving its state and, when a remote input arrives late, puts the state back
some frames and plays them again. anything a fighter's scripts keep outside the engine's saved
state is then played twice: a counter counts double, a flag set in a frame that is replayed stays
set, and the fighter drifts from where the same inputs take it offline.

this plays one seeded run of inputs twice on Fraymakers: in an ordinary match, then in a local
match that rolls back the way an online one does (`netcode = 3` in the match settings, no network
involved), off a record the fighter's own script keeps of each frame of the match, and compares
what it played: the same animations in the same order, each move the same length (the time spent
standing or walking between inputs is the input's, not the fighter's, and is left out).

the exact check needs no offline run at all: the local match replays frames whose inputs it
already had, so each one must come out as it did the first time. the fighter's script compares
every replayed frame (the engine's animation, frame and place, and the runtime's own clip state)
against its first playing, and any that differs is state a rollback did not put back. the fighter has to be
converted and packed on the runtime's path first.

the rollback improvements option has its own check here (`--skip-check`), for the change that
skips a replay whose inputs were all guessed right. it needs no second run to compare with: the
patch is built to check itself, in two passes over the same seeded inputs (the local player's, and
the other player's recorded inputs changed under the match so that guesses go wrong):
  pass 1  every rollback is taken as before, and each one the patch WOULD have skipped is compared,
          frame by frame, with what the replay left. any frame that differs is a skip that would
          have changed the match.
  pass 2  the skips are taken, and each time a rollback later replays frames a skip had confirmed,
          those frames are compared with what the skip recorded for them.
both must report 0 frames differing. `--skip-bench` then measures what the skips buy: the engine's
CPU time per simulated frame with the option off and on.

usage: tools/tests/rollback_parity.py fighter [--frames=N] [--seed=S] [--baseline] [--engine-record]
       tools/tests/rollback_parity.py fighter --skip-check [--late] [--states=N] [--frames=N] [--seed=S]
       tools/tests/rollback_parity.py fighter --same-inputs [--states=N] [--window=N] [--walk=N] [--frames=N]
       tools/tests/rollback_parity.py fighter --skip-bench [--late] [--frames=N] [--cap=N] [--states=N]
  --late  the local match confirms its frames a random distance behind, as inputs arrive online
  --baseline  also plays the ordinary match a second time: what differs between two ordinary runs
              is the harness's own noise, not rollback
  --engine-record  read the engine's own per-frame record instead (for a stock fighter, as the
              control: what the engine and the harness do under rollback with no script of ours)
results: build/verify/rollback-<fighter>.json
"""
import json, os, random, subprocess, sys, tempfile
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import verify as V
import trajectory as T

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "build", "verify")
DIRS = ["", "right", "left", "up", "down"]
BUTTONS = [("attack", 5), ("special", 5), ("jump", 2), ("shield", 1), ("grab", 1), ("", 2)]
SPEED = 8
P0 = "match.getCharacters()[0]"


def opt(name, default):
    for a in sys.argv:
        if a.startswith(f"--{name}="):
            return a.split("=", 1)[1]
    return default


def plan(cid, seed, frames):
    """the inputs, as (control, ticks) steps: the same for every run"""
    rng = random.Random(f"{cid}:{seed}")
    # a moment of standing first, so the first input is not the frame the record starts on
    steps, n = [("none", 6)], 6 * SPEED
    while n < frames:
        b = rng.choices([b for b, _ in BUTTONS], weights=[w for _, w in BUTTONS])[0]
        d = rng.choice(DIRS)
        # held two ticks at least: a match that rolls back runs its frames unevenly against the
        # harness's (it waits on the other side's inputs), and a one-tick tap can fall between them
        hold = rng.choice([2, 3])
        rest = rng.choice([1, 2, 4, 6])
        steps.append(("+".join(x for x in (d, b) if x) or "none", hold))
        steps.append(("none", rest))
        n += (hold + rest) * SPEED
    return steps


def settings_with(netcode):
    """the shared match settings with the netcode set, as a file the session reads"""
    text = open(os.path.join(ROOT, "match_settings.conf"), encoding="utf8").read()
    lines = [l for l in text.splitlines() if not l.strip().startswith("netcode")]
    lines.append(f"netcode = {netcode}")
    fd, path = tempfile.mkstemp(suffix=".conf")
    with os.fdopen(fd, "w") as f:
        f.write("\n".join(lines) + "\n")
    return path


def run(cid, steps, netcode, tag):
    """one match: the whole run of inputs started in the same frame as the engine's own per-frame
    record, and read back from it (a console read lands on no particular frame)"""
    os.environ["PEPTIDE_MATCH_SETTINGS"] = settings_with(netcode)
    f = V.Engine(f"rollback-{cid}-{tag}")
    try:
        if f.boot(["--char", f"{cid},{cid}", "--stage", V.CHAR_STAGE_FM]) is None:
            return None
        T.entrance_over(f, ("ANIM:INTRO",))
        f.faster(SPEED)
        f.tell("reset")
        f.tick(SPEED * 4)
        # the fighter's own script files the fighter's state under the match's frame, which a
        # rollback takes back: a frame played again overwrites what it first recorded, so what is
        # read is the match as it stood once every frame was settled (the engine's per-frame
        # record would list the replayed frames too)
        if "--engine-record" in sys.argv:
            # a fighter with no script of ours (a stock one, the control): the engine's own record,
            # which also lists the frames a rollback plays again, so only what played, in order
            f.tell_batch(["record", "seq " + " ".join(f"{c}:{n}" for c, n in steps)])
            f.tick(sum(n for _, n in steps) * SPEED + SPEED)
            return {"rows": [[a, x, y, 0] for a, x, y in V.raw_trace_rows(f)], "errors": []}
        m = f.tell(f"e {P0}.exports.__traceStart()")
        if f.reply(m, "E:", 20, failfast=False) is None:
            return None
        f.tell_batch(["seq " + " ".join(f"{c}:{n}" for c, n in steps)])
        f.tick(sum(n for _, n in steps) * SPEED + SPEED)
        if f.crashed():
            return {"rows": [], "crashed": f.crash_reason()[:300], "errors": []}
        def ask(q):
            m = f.tell(f"e {q}")
            return str(f.reply(m, "E:", 180, failfast=False) or "").replace("<< ", "").replace("E:", "", 1).strip()
        n = int(ask(f"{P0}.exports.__traceLength()") or 0)
        rows = []
        for at in range(0, n, 60):
            for rec in ask(f"{P0}.exports.__traceRead({at}, 60)").split(";"):
                parts = rec.split("|")
                rows.append([parts[0], float(parts[2]), float(parts[3]), int(parts[1])] + parts[4:] if len(parts) >= 4 else ["?", 0.0, 0.0, 0])
        replays = ask(f"{P0}.exports.__traceReplays()")
        errors = [l.strip() for l in f.log().splitlines() if ("SCRIPTERR" in l or "Interpret Error" in l) and "(origin: hscript)" not in l]
        return {"rows": [list(r) for r in rows], "errors": errors[:40], "replays": replays}
    finally:
        f.close(final=True)
        os.environ.pop("PEPTIDE_MATCH_SETTINGS", None)


# ── the rollback improvements option: the replay skip ─────────────────────────────────────────
# how the match's counters are read and how a guess is made to go wrong are engine-side, so they
# are not written here: they come from a local file (docs/ is not tracked), described in the
# local engine notes. without it these two modes say so and stop.
PROBE = os.path.join(ROOT, "docs", "rollback_probe.local.json")
OPTION = ("PEPTIDE_ROLLBACK_IMPROVEMENTS", "PEPTIDE_ROLLBACK_SKIP", "PEPTIDE_ROLLBACK_SKIP_VERIFY", "PEPTIDE_ROLLBACK_SKIP_CAP",
          "PEPTIDE_ROLLBACK_SKIP_STATES", "PEPTIDE_ROLLBACK_SIM_RANDOM", "PEPTIDE_FIXED_SEED", "PEPTIDE_FIXED_WALK",
          "PEPTIDE_DISPOSE_WINDOW", "PEPTIDE_INJECTIONS", "PEPTIDE_HOOKS")


def late():
    """`--late`: the local match confirms its frames a random distance behind, the way inputs
    arrive online (and the way the game's own stress test runs it), instead of in step"""
    return {"PEPTIDE_ROLLBACK_SIM_RANDOM": "1"} if "--late" in sys.argv else {}


def probe():
    """`counts`: an expression answering rollbacks taken | skipped (or checked) | frames
    differing | the frame | frames replayed. `wrong_guess`: one taking (first, last, buttons)
    that changes the other player's recorded buttons on frames the match has not confirmed yet,
    from `first` past the confirmed frame to `last` past the current one: a frame already
    simulated then turns out to have been guessed wrong, and one not yet reached is guessed from
    a frame that no longer says what it will be."""
    try:
        return json.load(open(PROBE, encoding="utf8"))
    except (OSError, ValueError):
        return None


def wrong_guess(first, last, buttons):
    return probe()["wrong_guess"] % (first, last, buttons)


def option_run(cid, tag, env, drive):
    """one local match that rolls back, booted fresh with the option's settings (they are read
    when the engine is patched, so a session already open would not have them)"""
    for k in OPTION:
        os.environ.pop(k, None)
    os.environ.update(env)
    os.environ["PEPTIDE_MATCH_SETTINGS"] = settings_with(3)
    f = V.Engine(f"rollback-{cid}-{tag}")
    try:
        f.close(final=True)
        # one of the game's own stages: this checks the match, not a converted stage
        if f.boot(["--char", f"{cid},{cid}", "--stage", "thespire"]) is None:
            return None
        T.entrance_over(f, ("ANIM:INTRO",))
        f.faster(SPEED)
        f.tick(SPEED * 6)
        return drive(f)
    finally:
        f.close(final=True)
        for k in OPTION + ("PEPTIDE_MATCH_SETTINGS",):
            os.environ.pop(k, None)


def counts(f):
    got = str(f.eval(probe()["counts"], 20) or "")
    parts = got.replace("<< ", "").split(":", 2)[-1].strip().split("|")
    try:
        return [float(x) for x in parts]
    except ValueError:
        return None


def skip_check(cid, steps, seed):
    rng = random.Random(f"wrong:{cid}:{seed}")
    # the local player's inputs run on the engine's own frames; between them the other player's
    # record is changed, some of it behind the current frame and some ahead
    changes = [(rng.choice([1, 1, 2, 3, 4]), rng.choice([0, 0, 1, 2, 3]), rng.choice([0, 0, 1, 2, 4, 8, 16, 32, 64]),
                rng.choice([1, 2, 3, 5])) for _ in range(sum(n for _, n in steps) // 3)]

    def drive(f):
        f.tell_batch(["seq " + " ".join(f"{c}:{n}" for c, n in steps)])
        for first, last, buttons, wait in changes:
            f.eval(wrong_guess(first, last, buttons), 20)
            f.tick(SPEED * wait)
            if f.crashed():
                break
        if f.crashed():
            return {"crashed": f.crash_reason()[:300]}
        errors = [l.strip() for l in f.log().splitlines() if "SCRIPTERR" in l and "(origin: hscript)" not in l]
        return {"counts": counts(f), "errors": errors[:10]}

    ok = True
    report = {}
    for tag, mode, what in (("verify", "1", "rollbacks the patch would have skipped, replayed anyway"),
                            ("audit", "2", "skips taken, checked when their frames were next replayed")):
        env = dict({"PEPTIDE_ROLLBACK_IMPROVEMENTS": "1", "PEPTIDE_ROLLBACK_SKIP_VERIFY": mode}, **late())
        if opt("states", ""):
            env["PEPTIDE_ROLLBACK_SKIP_STATES"] = opt("states", "")
        if opt("window", ""):
            env["PEPTIDE_DISPOSE_WINDOW"] = opt("window", "")
        r = option_run(cid, tag, env, drive)
        report[tag] = r
        c = (r or {}).get("counts")
        if not c:
            print(f"{cid}: the {tag} pass gave no counts" + (f" (crashed: {r.get('crashed')})" if r and r.get("crashed") else ""))
            ok = False
            continue
        rollbacks, n, differing, frames = int(c[0]), int(c[1]), int(c[2]), int(c[3])
        if tag == "verify":
            print(f"{cid}: {tag}: {frames} frames, {rollbacks} rollbacks, {n} of them skippable and replayed anyway: {differing} frame(s) differ")
            ok = ok and n > 0 and n < rollbacks and differing == 0
            if n >= rollbacks:
                print("  (no rollback was a wrong guess: the run did not test the other path)")
        else:
            back = f", a rollback started from at most {int(c[-1])} frames back" if len(c) > 4 else ""
            print(f"{cid}: {tag}: {frames} frames, {rollbacks} rollbacks taken, {n} skipped: {differing} skipped frame(s) differ when replayed later{back}")
            ok = ok and n > 0 and differing == 0
        if r.get("errors"):
            print(f"  {len(r['errors'])} script error line(s), first: {r['errors'][0][:160]}")
            ok = False
    os.makedirs(OUT, exist_ok=True)
    json.dump(report, open(os.path.join(OUT, f"rollback-skip-{cid}.json"), "w"), indent=1)
    return 0 if ok else 1


def same_inputs(cid, frames):
    """`--same-inputs`: the same fight, launch after launch, with the option off and on, and the
    checksum the engine itself records for every confirmed frame (the figure two players compare
    online) held against the option-off run's. the fight is worked out from the frame number
    inside the engine (`PEPTIDE_FIXED_SEED`), so nothing about it depends on when a command
    lands. a second option-off run is the control: if that differs, the comparison says nothing"""
    def answer(f, expr):
        return str(f.eval(expr, 20) or "").replace("<< ", "").split(":", 2)[-1].strip()

    begun = {}

    def drive(f):
        # every launch starts the fight on the same frame of the match (the first launch picks
        # it), so whatever the fighters did standing about before it is the same too
        start = answer(f, probe()["same_start"] % begun.get("frame", 0)).split("|")[0]
        if not start.isdigit():
            return {"error": f"no start frame ({start[:80]})"}
        start = begun["frame"] = int(start)
        while True:
            if f.crashed():
                return {"crashed": f.crash_reason()[:300]}
            f.tick(SPEED * 8)
            at = answer(f, probe()["same_at"])
            if not at.isdigit():
                return {"error": f"no confirmed frame ({at[:80]})"}
            if int(at) > start + frames + 20:
                break
        sums = []
        for first in range(start, start + frames, 40):
            sums += [x for x in answer(f, probe()["same_sums"] % (first, first + 40)).split(",") if x]
        errors = [l.strip() for l in f.log().splitlines() if "SCRIPTERR" in l and "(origin: hscript)" not in l]
        said = answer(f, opt("ask", "")) if opt("ask", "") else None
        return {"sums": sums[:frames], "counts": counts(f), "errors": errors[:10], "said": said}

    fight = {"PEPTIDE_FIXED_SEED": "1"}
    if opt("walk", ""):
        fight["PEPTIDE_FIXED_WALK"] = opt("walk", "")
    on = dict(fight, PEPTIDE_ROLLBACK_IMPROVEMENTS="1")
    rows = [("off", fight), ("off again", fight), ("on", on), ("on, late", dict(on, PEPTIDE_ROLLBACK_SIM_RANDOM="1"))]
    if opt("states", ""):
        more = dict(on, PEPTIDE_ROLLBACK_SKIP_STATES=opt("states", ""))
        rows += [(f"on, {opt('states', '')} states", more), (f"on, {opt('states', '')} states, late", dict(more, PEPTIDE_ROLLBACK_SIM_RANDOM="1"))]
    if opt("window", ""):
        rows.append((f"off, removed objects kept {opt('window', '')}", dict(fight, PEPTIDE_DISPOSE_WINDOW=opt("window", ""))))
    # hooks: the hook points alone, then an injection listening at them, with the option off and on.
    # a listener that only reads must leave every frame's checksum as it was
    if "--hooks" in sys.argv or opt("inject", ""):
        rows.append(("off, hook points in", dict(fight, PEPTIDE_HOOKS="1")))
    if opt("inject", ""):
        rows.append((f"off, injection {opt('inject', '')}", dict(fight, PEPTIDE_INJECTIONS=opt("inject", ""))))
        rows.append((f"on, late, injection {opt('inject', '')}", dict(on, PEPTIDE_ROLLBACK_SIM_RANDOM="1", PEPTIDE_INJECTIONS=opt("inject", ""))))
    settle, base, ok, report = 0, None, True, {}
    for name, env in rows:
        r = option_run(cid, "same", env, drive)
        report[name] = r
        if not r or not r.get("sums"):
            print(f"{cid}: {name}: no checksums ({(r or {}).get('crashed') or (r or {}).get('error') or 'no session'})")
            ok = False
            continue
        if base is None:
            base = r["sums"]
            print(f"{cid}: {name}: {len(base)} frames, {len(set(base))} different checksums")
            continue
        differ = [i for i, (x, y) in enumerate(zip(base, r["sums"])) if x != y and i >= settle]
        c = r.get("counts") or []
        skipped = f", {int(c[1])} rollbacks skipped" if len(c) > 1 and "on" in name else ""
        print(f"{cid}: {name}: {len(differ)} of {len(base) - settle} frames differ from off{skipped}"
              + (f" (first at {differ[0]})" if differ else "") + (f" [{r['said'][:120]}]" if r.get("said") and "injection" in name else ""))
        ok = ok and not differ and not r.get("errors")
    os.makedirs(OUT, exist_ok=True)
    json.dump(report, open(os.path.join(OUT, f"rollback-same-{cid}.json"), "w"), indent=1)
    return 0 if ok else 1


def engine_cpu(f):
    """the engine's CPU seconds so far (user + system): what the simulation costs, where wall
    time is whatever the display's refresh rounds it to"""
    try:
        kv = dict(l.split("=", 1) for l in open(os.path.join(f.dir, "meta"), encoding="utf8").read().splitlines() if "=" in l)
        r = subprocess.run(["ps", "-p", kv["engine_pid"].strip(), "-o", "utime=,stime="], capture_output=True, text=True)
        total = 0.0
        for t in r.stdout.split():
            parts = [float(x) for x in t.split(":")]
            total += sum(v * 60 ** i for i, v in enumerate(reversed(parts)))
        return total
    except (OSError, KeyError, ValueError):
        return None


def skip_bench(cid, frames):
    def drive(f):
        c0, a = engine_cpu(f), counts(f)
        f.tick(frames)
        c1, b = engine_cpu(f), counts(f)
        if None in (c0, c1) or not a or not b or b[3] <= a[3]:
            return None
        n = b[3] - a[3]
        return {"frames": int(n), "ms_per_frame": 1000 * (c1 - c0) / n, "rollbacks": int(b[0] - a[0]),
                "skips": int(b[1] - a[1]), "replayed": int(b[4] - a[4])}

    cap = opt("cap", "")
    on = dict({"PEPTIDE_ROLLBACK_IMPROVEMENTS": "1"}, **({"PEPTIDE_ROLLBACK_SKIP_CAP": cap} if cap else {}))
    # the local match only confirms late with the option's patch in it, so `--late` has no "off"
    # row of its own: the row with the skip left out is the baseline there
    rows = ([] if late() else [("off", {})]) + [
            ("on, no skip", dict(on, PEPTIDE_ROLLBACK_SKIP="0", **late())),
            ("on", dict(on, **late()))]
    if opt("states", ""):
        # another count of saved states, to compare against the default
        rows.append((f"on, {opt('states', '')} states", dict(on, PEPTIDE_ROLLBACK_SKIP_STATES=opt("states", ""), **late())))
    out = {}
    for name, env in rows:
        r = option_run(cid, "bench", env, drive)
        out[name] = r
        if r is None:
            print(f"{cid}: {name}: no measurement")
            continue
        print(f"{cid}: {name:14s} {r['ms_per_frame']:.3f} ms of engine CPU per frame over {r['frames']} frames;"
              f" {r['rollbacks']} rollbacks, {r['skips']} skipped, {r['replayed']} frames replayed")
    os.makedirs(OUT, exist_ok=True)
    json.dump(out, open(os.path.join(OUT, f"rollback-bench-{cid}.json"), "w"), indent=1)
    return 0 if all(out.values()) else 1


# what the fighter does between inputs, whose length is the input's own timing rather than the
# fighter's: a rolled-back match takes inputs a frame or two apart from an offline one
NEUTRAL = ("stand", "walk", "idle", "crouch", "dash", "run", "skid", "jab", "shield")


def runs(rows):
    """the animations played, in order, with how many frames each ran"""
    out = []
    for r in rows:
        if out and out[-1][0] == r[0]:
            out[-1][1] += 1
        else:
            out.append([r[0], 1])
    return out


def differ(a, b):
    """where two runs part: the first animation played in a different order, and every move that
    ran a different length (more than a frame off), as (index, what, a, b)"""
    ra, rb = runs(a["rows"]), runs(b["rows"])
    out = []
    for i, (x, y) in enumerate(zip(ra, rb)):
        if x[0] != y[0]:
            out.append((i, "animation", x[0], y[0]))
            break
        last = i == len(ra) - 1 or i == len(rb) - 1
        if not last and not x[0].startswith(NEUTRAL) and abs(x[1] - y[1]) > 1:
            out.append((i, f"{x[0]} length", x[1], y[1]))
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("-")]
    if not args:
        print(__doc__)
        return 2
    cid = args[0]
    frames = int(opt("frames", "2400"))
    steps = plan(cid, opt("seed", "1"), frames)
    if ("--skip-check" in sys.argv or "--skip-bench" in sys.argv) and probe() is None:
        print(f"{cid}: skipped, no {os.path.relpath(PROBE, ROOT)} (the engine-side expressions these modes read with)")
        return 2
    if "--same-inputs" in sys.argv:
        if probe() is None:
            print(f"{cid}: skipped, no {os.path.relpath(PROBE, ROOT)}")
            return 2
        return same_inputs(cid, frames)
    if "--skip-check" in sys.argv:
        return skip_check(cid, steps, opt("seed", "1"))
    if "--skip-bench" in sys.argv:
        return skip_bench(cid, frames)
    offline = run(cid, steps, 0, "offline")
    rolled = run(cid, steps, 3, "rollback")
    if offline is None or rolled is None:
        print(f"{cid}: a session never came up")
        return 1
    for name, r in (("offline", offline), ("rollback", rolled)):
        if not r["rows"]:
            print(f"{cid}: the {name} run recorded nothing" + (f" (crashed: {r.get('crashed')})" if r.get("crashed") else ""))
            return 1
    report = {"fighter": cid, "frames": len(offline["rows"]), "rollback_errors": rolled["errors"],
              "offline_errors": offline["errors"]}
    if "--engine-record" in sys.argv:
        seq = lambda rows: [k for k, n in ((k, len(list(g))) for k, g in __import__("itertools").groupby(r[0] for r in rows)) if n > 2]
        so, sr = seq(offline["rows"]), seq(rolled["rows"])
        first = next((i for i, (x, y) in enumerate(zip(so, sr)) if x != y), None)
        print(f"{cid}: {len(so)} animations offline, {len(sr)} under rollback; first different at {first}")
        print("  offline:", " ".join(so[:30]))
        print("  rollback:", " ".join(sr[:30]))
        return 0 if first is None else 1
    d = differ(offline, rolled)
    report["rollback_differs"] = [list(x) for x in d]
    # the exact check: every frame the match played again, against how it first came out
    report["replays"] = rolled.get("replays")
    print(f"{cid}: frames played again under rollback: {rolled.get('replays')}")
    report["offline_rows"], report["rollback_rows"] = offline["rows"], rolled["rows"]
    if "--baseline" in sys.argv:
        again = run(cid, steps, 0, "offline2")
        report["baseline_differs"] = [list(x) for x in differ(offline, again)] if again else None
    os.makedirs(OUT, exist_ok=True)
    json.dump(report, open(os.path.join(OUT, f"rollback-{cid}.json"), "w"), indent=1)
    bad = sorted({i for i, *_ in d})
    print(f"{cid}: {len(runs(offline['rows']))} animations played offline, {len(bad)} differ under rollback"
          + (f" (first at the {bad[0]}th)" if bad else "")
          + (f"; baseline {len({i for i, *_ in report['baseline_differs']})} differ" if report.get("baseline_differs") is not None else ""))
    for i, k, a, b in d[:12]:
        print(f"  #{i} {k}: offline {a} / rollback {b}")
    if rolled["errors"]:
        print(f"  {len(rolled['errors'])} script error line(s) under rollback, first: {rolled['errors'][0][:160]}")
    exact = str(rolled.get("replays") or "")
    return 1 if (" 0 differ" not in exact) else 0


if __name__ == "__main__":
    sys.exit(main())

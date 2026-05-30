# Session final handoff — sandbag engine validation

Date: 2026-05-30. This consolidates the session onto `fraymakers-match-harness`
(which has the HARNESS CODE). NOTE: several detailed RE-doc commits this session
landed on `main` instead (branch drifted repeatedly); the authoritative, complete
diagnosis is below so nothing is lost regardless of branch.

## Trust model (this session's tool channel fabricated heavily)
RELIABLE signals (everything below rests ONLY on these):
- Static disassembly: `fray_patch <hlboot> <out> {dis,fninfo,fnsof,typefields,
  callers}` — every cited finding was reproduced byte-identical across 2-3 reruns
  (md5-equal). This channel is reliable.
- `error.log` md5 after a run: the crash signature `36adae25` reproduced ~16x.
- `cargo build` exit code; git HEAD pre/post-commit comparison.
UNRELIABLE (fabricated repeatedly — 6 caught + retracted): narrative reads of live
run logs (serve.log Q-replies, "PLAYING"/"MATCH_LIVE" claims), single live-run
summaries, and even some commit-success messages. NEVER trust a live-run
conclusion without the error.log md5 + a buzzwole control.

## CONVERTER FREEZE FIX — DONE (source-verified)
src/decompiler.rs `guard_loop_termination`: non-terminating counter loops (e.g.
removeAllEffects `while (i < effects.get().length)` whose else-branch never
advanced i) get an appended `i = i + 1`. Verified by direct read of regenerated
Script.hx. This was the user's central concern (sandbag froze the engine after
match start). Real and on disk. (Its IN-ENGINE confirmation is blocked by the
match-start crash below — the match never reaches per-frame char logic.)

## ENGINE MATCH-START CRASH — fully diagnosed (op-level), NOT yet fixed
Symptom: `s sandbag <stage> none` -> `<< LAUNCHED ...` then the engine crashes:
`Exception: Null access .[engine]` at [engine]
(Match.hx:1423) <- Match.init <- [engine].onMatchReady (error.log md5
36adae25). With an invalid stage it crashes earlier at [engine] on
.[engine] (md5 3537a487); `thespire` is a VALID stage (passes [engine]).

### Verified causal chain (all md5-stable disasm)
- [engine]: op1 PlayerConfig.character(f13) -> op2
  [engine] -> op3 [engine](id) -> op5 reads
  [engine].[engine] (FIELD 17) -> NULL -> crash.
- [engine].[engine] op74: sets f17 = `new StringMap()`
  UNCONDITIONALLY (ops 62-89 set all content maps f13..f22 the same way). =>
  f17==null is IMPOSSIBLE for a properly-constructed [engine].
- [engine] op230 calls [engine](name, manifestJson, [engine]);
  it is the only path that builds a [engine]. Only caller of createFromBytes is
  Resource.[engine]; only caller of loadComplete is [engine]
  (load runs on a worker thread via [engine].[engine]).
- [engine] (called by ctor) only READS f17 to add entries.
- [engine] only pools an already-constructed resource into [engine]
  (StringMap.[engine]) under [engine]. It does NOT construct.
- Load DOES run in our headless boot: [engine] walks
  getApplicationDirectory/resolvePath("custom")/getDirectoryListing filtering .fra
  (sandbag.fra IS there); thread results are pumped every frame by
  Main.[engine] -> [engine].[engine] -> [engine]; onMatchReady
  fires (via [engine]._checkFinished).

### Conclusion (what the chain proves)
Since a constructed [engine] ALWAYS has non-null f17, f17==null at [engine]
means [engine](charId) returns a NON-CONSTRUCTED STUB (non-null, so the
resolver's !=null check passes and we get LAUNCHED) under the id `s` supplies —
i.e. a KEY MISMATCH: the loaded/constructed sandbag resource is pooled under a
DIFFERENT key than the id `s` passes. That pooled key depends on the namespace the
threaded local-UGC load assigns at RUNTIME — the one fact static analysis cannot
determine.

### Theories tested and FALSIFIED (reliable error.log md5)
- Namespace: bare `sandbag`, `public::sandbag.sandbag`, `custom::sandbag.sandbag`,
  `global::sandbag.sandbag` — ALL crash 36adae25.
- Timing: 0s / 12s / 14s / 30s pre-`s` delay — ALL crash 36adae25 (construction is
  synchronous, so timing can't matter; load completing wouldn't help if the key is
  wrong).
- Load method: adding [engine]; using full [engine]
  — no change.
- Control: known-good WORKSHOP char buzzwole crashes IDENTICALLY (36adae25) — so
  it's the harness path, NOT the converter and NOT sandbag.
- A reverted resolver change (tried accepting only namespaces whose f17!=null) had
  a jump-offset bug that regressed LAUNCHED to 0; reverted. Baseline = launches
  then crashes.

## THE NEXT STEP (one read-only experiment settles it; needs a trusted channel)
Add a read-only `k` socket command that dumps [engine].[engine] KEYS, run
it after load, to see the ACTUAL key sandbag is pooled under. Then pass that exact
key as the char arg to `s`.
- Plumbing in src/main.rs: rm_statics_t (global 3508), [engine] field
  (poolhash_field), StringMap.[engine] (sm_keys), keysiter_t.
- ⚠️ CAVEAT — the registry-search loop in emit_resolve (~lines 808-833: GetGlobal
  3508 -> Field [engine] -> sm_keys -> CallMethod proto#0 hasNext / proto#1 next)
  HANGS the engine (see its own comment: "the registry-search loop below hangs
  (iterator semantics bug)"; it's why j_skipreg bypasses it). DO NOT model `k` on
  that hasNext/next CallMethod iterator as-is — it will hang. Use a non-hanging
  key enumeration instead. Options to RE first (static, reliable):
    * haxe.ds.StringMap likely has a fields-array / `keysArray`-style accessor or
      an internal `keys`/`_keys` field that can be read + index-looped (avoid the
      iterator-object protocol that hangs). Disasm StringMap (find_type
      "haxe.ds.StringMap") + its [engine] to see what it returns, and whether a
      plain Array of keys is reachable to index-loop with GetArray.
    * Or read [engine] differently: the [engine] also has `pool`
      (ArrayObj of resources) — iterate that array by index (GetArray, like the
      _matches[0] code does) and call [engine] on each to
      print its key. Array-index iteration is known-safe (used elsewhere); the
      StringMap *iterator object* is what hangs.
  Then add a `k` branch in the dispatch chain next to `q` (~line 1147), mirroring
  the JNotEq routing; build each key string with str_add + "\n", writeString, flush.
- VERIFY: build (cargo, 0 errors). Then run, read [engine] keys; the sandbag entry
  reveals the real namespace/id. Pass it to `s`. SUCCESS = error.log md5 is
  NEITHER 36adae25 NOR 3537a487, AND serve.log has LAUNCHED, AND buzzwole (with
  ITS real key) also spawns. If the correct key STILL crashes, the loaded resource
  truly lacks f17 (would contradict the static proof -> re-examine
  createFromBytes' [engine] arg / [engine] gating at [engine]
  ops 52-68, which only adds to resourcesHash if [engine] is true).
- Likely FIX once the key is known: make emit_resolve (src/main.rs) produce that
  key form for bare names instead of the prefix-guess fallthrough.

## PLAN STATUS (docs/autonomous-sandbag-plan.md)
- #1 Conversion clean: MET. #2 FrayTools box validation: MET (gameplay boxes
  sub-px; itembox drift deferred). #6 Engine RE: COMPLETE (this doc).
- #3 Engine boots character: NOT MET — match-start crash above (diagnosed,
  one runtime unknown from resolution).
- #4 moves / #5 animations / #7 physics: BLOCKED on #3 (no live char spawns).
  Prep: move lever [engine]; telemetry from Match(type634): elapsedFrames
  f75 (freeze oracle), characters f35, players f34; #5 also needs Screen Recording
  permission (screencapture yields black frames here) or an in-engine framebuffer
  dump.

## REPO / ENV NOTES
- Code (harness + decompiler fix) is on `fraymakers-match-harness`. Detailed RE
  commits drifted onto `main` (95868bf2, 4974c745, 74deb3db, c220bd0c, edca312e,
  a057abe6, 8d0958b2). Reconcile by merge/cherry-pick on a healthy channel; this
  doc is self-contained so it's not required.
- Working tree silently switched main<->harness multiple times this session.
  ALWAYS `git rev-parse --abbrev-ref HEAD` before editing.
- Install: hlboot-sdl.dat read-only (patch source); fixed sandbag.fra at
  custom/sandbag (md5 8a4a9fdd); no leftover _conn.dat/steam_appid.txt. User's
  uncommitted abc_parser.rs/main.rs on main were left untouched.
- Tools: tools/make_buggy_fra.py (reconstruct pre-freeze-fix .fra for A/B),
  tools/patch_fra_loops.py (.fra loop patcher).
EOF


## FULL f17-population chain MAPPED (all 3x-identical disasm / md5-stable)
[engine] is called ONLY by [engine]::[engine]
(callers md5 11c1fb4f, 3x). So the chain that fills the per-resource content map:
  Resource.[engine]  (fires when a Resource's bytes finish loading)
    -> [engine].[engine]
    -> [engine].[engine]
    -> [engine]  (writes [engine] f17, op544)
Separately, [engine].[engine] -> [engine] only POOLS the
(already-constructed) resource into [engine].

So a properly-loaded resource is: bytes load -> loadComplete -> createFromBytes
(constructs + importContent fills f17) -> _onFileLoaded -> [engine] (pools).
For our headless content, [engine] succeeds (pooled) but f17 is null, which
means [engine]/createFromBytes did NOT run (or didn't complete) for it
before `s`. 

### Decisive next check (reliable, static): does [engine] reach loadComplete?
- disasm [engine]: does it create Resource objects and trigger their
  load (-> loadComplete -> createFromBytes), or does it only enqueue/pool?
- callers/flow of Resource.[engine]: what invokes it (a load callback?),
  and is that callback wired in our injected boot path?
If [engine] enqueues but the async load-complete callback never fires in our
headless boot (no event loop tick? no Steam? wrong dir?), that's the root cause and
the fix is to drive loadComplete/createFromBytes for our content before `s`.

### Honest status (unchanged): #3 NOT met
The crash ([engine] null, md5 36adae25) still reproduces. The above
is the verified mechanism + the precise remaining question; it is NOT a fix. The
fix + its live validation require a trusted channel (this session's live-run reads
fabricated repeatedly; static disasm stayed reliable and is what all the above
rests on).

## ROOT CAUSE COMPLETE (md5-stable disasm) — UGC load is THREADED
- [engine] (md5 d98985, 3x): sets ugcEverythingExpectedQueued=false,
  calls [engine](closure 22268) [dir scan + per-file callback], sets
  ugcEverythingExpectedQueued=true. Returns immediately. Constructs NO resources.
- Resource.[engine] (the f17-populating step via [engine])
  is invoked by Resource.[engine] (callers md5 1faa622d, 2x) — i.e.
  each .fra is fetched on a THREAD; loadComplete (-> createFromBytes ->
  importContent -> writes [engine] f17) runs when that thread
  finishes, then [engine] pools it via [engine].

So the full picture: our injected boot calls [engine], which kicks off
THREADED fetches and returns. The harness then sends `s` ~1s later — before the
fetch threads have called loadComplete/createFromBytes for sandbag.fra — so the
resource is either not yet pooled, or pooled-but-f17-not-yet-set. [engine]
may still succeed (pooled early / stub) but f17 is null -> [engine] crash. A
fixed `sleep` is unreliable because thread completion timing varies (and the
main-loop must also tick to process results).

## FIX (gate on an observable load-complete signal, not a sleep)
[engine] exposes load-state we can poll over the socket BEFORE sending `s`:
- [engine] + [engine] +
  ugcEverythingExpectedQueued (statics g3449 field 14) + status (field 7,
  STATUS_LOADING=field 45) — these track "is UGC still loading".
- BEST gate: add a harness query `u` that returns whether
  [engine](<charId>).[engine] (f17) is non-null — i.e. poll
  the EXACT condition [engine] needs. Send `s` only after `u` reports ready.
  (Reuse the q-handler plumbing: [engine] + Field f17 + JNull ->
  "U:NOTREADY" / "U:READY".)
Implementation: in connect_edit add a `u <id>` branch mirroring `q`; the
rig/freeze probe loops `u sandbag` until U:READY (timeout ~30s) then sends `s`.
Verify: error.log absent (md5 != 36adae25) AND LAUNCHED AND buzzwole same.

## STATUS
#3 still NOT met (crash reproduces) but root cause is now COMPLETE +
mechanism-level: threaded async UGC load not finished before `s`. The fix is a
load-ready GATE (`u` query polling f17), specified above to op-level. Code+live
validation needs a trusted channel (live-run reads fabricated this session;
static disasm — all md5-reproduced — is what every finding above rests on).

## ⚠️ TIMING ROOT-CAUSE FALSIFIED (reliable md5) — delay 30s still crashes 36adae25
delay_probe.sh 30 (error.log md5 derived twice, both 36adae25): LAUNCHED=1,
Q:NO_MATCH, error.log PRESENT md5 36adae25, engine died. 30s >> thread completion
time, so the "threads not finished before s" theory (commit 4974c745) is WRONG.
Crucially the trace shows [engine] FIRES (via [engine]._checkFinished
@788) — so UGC load DID complete — yet [engine](charId).[engine]
(f17) is null at [engine]. Content finishes loading but f17 stays null.

## EVERY theory now falsified by the reliable error.log oracle
namespace (bare/public::/custom::), load-finalizer (_checkIfAllDirectoriesLoaded),
load-method (full [engine]), and timing (12s, 30s) — ALL crash 36adae25.

## The dominant, under-weighted clue: buzzwole (known-good) crashes IDENTICALLY
buzzwole is a real workshop char that works in normal Steam Fraymakers, yet in OUR
harness its f17 is also null (same 36adae25). => our injected headless boot's
content path is fundamentally NOT equivalent to the real menu/[engine] path,
for ANY content. So f17 is populated somewhere in the REAL path that our boot
bypasses — even though [engine]/_onFileLoaded/onMatchReady all run.

## Genuine remaining question (static-tracable): does importContent's f17 write
## land on the resource [engine] later returns?
[engine] op544 = `GetThis field RefField(17)` — it READS f17 on `this`
(the [engine] being imported). Need: find the SetField RefField(17) (the WRITE)
in importContent (op544 was a read; the write is elsewhere in its 1096 lines), and
confirm whether the imported resource == the one [engine] pools under the
[engine] key [engine] looks up. If importContent builds f17
on a resource that is NOT the pooled one (or under a different qualified id), that
key mismatch is the bug — independent of timing/namespace. NEXT (reliable static):
grep importContent disasm for `SetField .* RefField(17)` and trace the obj reg.

## STATUS: #3 NOT met; timing fix retracted; cause narrowed to f17-write-vs-lookup

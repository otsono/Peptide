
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

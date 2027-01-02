# validating a converted character

how to take a converted SSF2 character end-to-end and prove it's correct in the **Fraymakers
engine** (does it load, spawn, animate, and behave at runtime?).

the harness lives in `src/` + `tools/` and contains **no Fraymakers code, assets, or strings**
-- it just drives the user's *local* install over standard protocols. everything they touch (engine artifacts, patched copies,
`.fra` packages, `node_modules/`) stays on the user's machine and is git-ignored.

> **copyright / compliance boundary -- never publish.** to respect Team Fray's wishes, the
> tracked docs **don't explain how to decompile or patch the Fraymakers engine**, and **don't name specific non-hscript engine classes / functions /
> fields** or the engine's internal symbol map (move-dispatch / telemetry / load symbols). we haven't included that material; please keep it that way. it's
> fine to document what the harness *does* and how to contribute to it (the commands, the
> patcher workflow, resolve-by-name, the `doctor` preflight). never commit or publish the
> Fraymakers engine bytecode/Haxe/disassembly, SSF2 AS3, decompiled
> output, or any of their assets. see [`NOTICE.md`](NOTICE.md) "Reverse-engineering &
> copyright boundary" and [`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) "engine-side knowledge is not
> in this repo".

| Harness | Dir | Drives | Transport | Answers |
|---|---|---|---|---|
| **publish** (`peptide pack`) | `src/pack.rs` + `crates/fra-pack` | nothing, it builds in-process | none | "publish me a `.fra`" |
| **Fraymakers** (`peptide`) | `src/` + `tools/` | the user's Fraymakers engine | patched engine copy + loopback TCP | "does it behave at runtime? load / spawn / move / read state" |

both surfaces are subcommands of the one `peptide` binary; the detailed command surface lives in:
- [`docs/PEPTIDE_GUIDE.md`](docs/PEPTIDE_GUIDE.md) -- `peptide pack` (publish), the live-engine harness, the loopback link, and `tools/run.sh`.

this doc is the **cross-tool workflow + the current validation status**. the engine-side
integration map isn't in the tracked repo (removed for compliance, see the boundary note).

---

## the verify gates (run these before calling anything ported)

`tools/verify.py` is the one answer to "is this port right, and is it running": a fixed set of
gates per subject, each needing POSITIVE evidence, a failed gate blocking the ones after it.
it exists because every earlier check answered one question and each new way a port could be
wrong was invisible to the check before it: a script the engine drops whole reads as "no
errors", a stage pinning the engine reads as "no errors", an element in a container the walk
never opens reads as "not there", a publish that timed out leaves the previous package
installed and the next check measures that. finding those one at a time, after the port had
been called done, is the cycle the gates end.

```bash
tools/verify.py stage bowserscastle      # one stage, all gates
tools/verify.py char mario               # one fighter
tools/verify.py sample                   # the ten stages + ten fighters chosen for coverage
tools/verify.py corpus --stages          # everything (hours; the package goes after each)
tools/verify.py stage fourside --ssf2    # add the cross-engine gate
just verify-roster                       # every fighter's six gates, cross-engine; hours
just hits-roster                         # every fighter's hits on both engines, aerials included
```

reports land in `build/verify/<kind>/<id>.json` (every gate's evidence) and
`build/verify/summary.md` (one row per subject). exit 1 if anything failed.

a subject is converted from the installed game's own data file when the game is present
(`/Applications/SSF2.app/Contents/Resources/data`, or `SSF2_DATA_DIR`; the id-to-file table comes
from `peptide ssf2 identify` and is cached under `build/verify/`), and from the corpus copy
otherwise or with `PEPTIDE_VERIFY_SOURCE=corpus`. the corpus is a sample that can be another
build of the same content (mario's fireball clip is 18 frames in one and 23 in the other), and
a port compared against a build it was not read from reports every difference between the two
builds as a port bug.

for a stage, the cross-engine gate pairs every Fraymakers element to its source clip by name:
the converter's plan beside the package names the clip behind each vfx it made and where it put
it, and the live tree reports each vfx at that position. an element the plan marks as keeping the
stage's whole timeline under a schedule (a clip the stage puts down over and over) is read for
what it is, an element driven across frame labels is reproduced when its game object was seen
playing them, and a clip the source places at no opacity is a placeholder nobody sees and is not
looked for. the whole report lands beside the gate's own in `build/verify/stage/<id>.s6.txt`.

the cross-engine gate drives both engines with the same inputs, each on an engine that has
played nothing yet (what a move stores survives it: a charge kept between uses fires on the next
tap), and reads each engine's own per-frame record; a direction is held before a side special (pressed on the same frame it reads
as a flick on the source), the fighter is put back where it started between inputs on both
engines, and the walk is compared too, the source's read off its record and scaled by the
converter's own velocity scale. a move whose frame scripts jump back to an earlier label of
their own is held until an input ends it: the move gate reports those and this gate decides.

the engine-bound gates pace on the engine's own frame count, never the wall clock, so
`--speed=4` (four engine frames per tick, `peptide tell "speed 4"` by hand) makes them arrive
sooner and read the same. two stay at the engine's own rate whatever the flag: the held walk
(a few seconds; sped up, each round trip walks the fighter to the ledge) and the move gate
(parking, launching and reading a move are a dozen round trips each, and sped up those are
frames of falling no park height covers). the stage side is dominated by converting and
publishing, which no frame rate touches.

the evidence comes from two sources that cannot lie by leaving something out:

- **the plan**: the converter writes `verify.json` beside every package: what the script
  makes, where, on what clock; which scripts the package must carry; how much art it ships.
  one statement of what the port is meant to be, written from the values that were emitted.
  a vfx row names every clip over it (`names`), the object it rides (`rides`) and whether the
  stage's own code drives it (`driven`: a frame the code picks, or a ride); an object row and
  a `spawned` row list the source clips the object draws with (`clips`); the `stage` row lists
  the stills painted into the stage art by clip (`painted`); `symbols` lists every clip class
  the package declares, so a source row of a class outside it (an item the match dropped in)
  is the game's own and not paired.
- **the self-report**: the emitted script counts its own frames and keeps a registry of
  everything it made, and the live gates ask it (`e@stage __verifyDump()`; a
  fighter through what its script hands out). a script that was dropped, hung, or never
  reached its spawn block cannot give the right answer, which is the point.

| gate | proves | fails when |
|---|---|---|
| S1 convert | exit 0, plan written, scripts parse, art resolves, within the publish budget | any of those; over 250MB of art will not publish |
| S2 publish | export succeeded AND the installed package carries every planned script and entity, and is newer than the conversion | a stale package would otherwise be measured as this one |
| S3 boot | STAND reached, engine not pinned, the script's frame counter advances, the spawn block completed, no script errors | a hang, a dropped script, an error on the first frame |
| S4 built | every planned object exists, at its planned position (unless the code moves it or it rides an object), on its planned clock | a struck spawn, a wrong container, a wrong animation length |
| S5 motion | every loop advanced by exactly the frames the stage ran (read atomically with the frame count); a picture the plan marks `driven` keeps the frame the code picks and is counted, not timed | a stalled clock; no wall clock and no aliasing can fake it |
| S6 stand | each fighter is lifted 40 px over its entrance in both engines and let fall (`--ssf2`), twice a stretch of frames apart so a passing object cannot decide it, and the height it lands at (read the first frame it is on a floor, before a slope can slide it) is within 16 px of where the source rests it, through the port's own coordinate model (`verify.json` carries the scale, the fighter-space origin, which is the terrain's registration, and the entrances). a second drop from 240 px up clears an entrance that sits inside a plate, and each entrance is judged from the lift that cleared it. an entrance the source itself does not hold (its fighter falls and respawns, read over a stretch longer than the revival platform's hold) skips the gate: a stage whose ground waits for its game mode; so does a source fighter that never left where it was put (its engine is not running the match). both fighters are also read at one frame of the match on both engines, each walked there on its own clock, since a rest on something that moves is only the same rest at the same moment. the source's own landing is read too, beside the port's, and a landing that matches is a match; a source that lands at one height and is at another a moment later was moved by the stage on its own clock (rainbow route's mirrors, a scrolling ground), so that entrance is left out, and the gate skips when every entrance is | a floor the port has and the source has not, or the other way round: a fighter standing in the air or through the ground |
| S7 ssf2 | the same stage in SSF2, object for object (`--ssf2`), compared in-process on the run's live engines by `tools/tests/stage_cross_engine.py` (it boots its own only when run by hand); each element's frame advance is read against an exact tick gap between two walks; a plane or root clip whose own frames place only stills (the plan's `painted`, or a stage painted once with nothing cut from the root), or whose own timeline moves nothing drawn (the `stage` row's `plane_art_moves`), is compared by its children; a piece the plan marks `driven` is held, not timed | the two engines animate differently |
| S8 quiet | no script error in the whole match once every gate above has driven it: S3 counts only the boot's, and a stage's code can throw once a minigame or a phase starts | a stage that throws after boot |
| C1 convert | exit 0, plan, every animation 2.00x its source range, hitbox stats at parity, art resolves | any of those |
| C2 publish | as S2 (`peptide pack`) | |
| C3 boot | STAND, the fighter's script frame counter advances, no script errors | |
| C4 physics | held-direction ground speed equals a gait the fighter declares: a stat (walk cap, dash, run) or a speed its own walk frame scripts set | off by more than 8% of every declared figure |
| C5 moves | every move driven from the middle of the floor; its own run read off the engine's per-frame trace against the emitted length; back to STAND. aerials launched airborne at a height from the declared gravity. the engine's SCRIPTERR channel read over the whole run | a move that never plays, or never returns; any script error while the moves ran (one line per distinct complaint in the evidence); the engine dying, reported at once rather than after every later move's timeout. a move whose own code ends it early or keeps it past the animation's end is reported and left to C6 |
| C6 ssf2 | the same inputs on both engines (`--ssf2`): jab, the four specials, jump, each read off the engine's own per-frame trace and each started at the same source frame of its match on both (paced on `clock`, so whatever a fighter charges over time is charged the same); the move's identity through the fighter's own name map, its length as source frames x2 wherever the source ended the move itself and the port's run was neither a loop nor cut by the floor | a different move, or a different length. the smashes and tilts (a direction pressed with attack, or held first) are in the `--deep` set with the aerials |

the input gate runs on a fresh engine on each side with the same two-fighter roster, the
fighter put back in the middle of the floor before every input and the other fighter parked
the same distance away in each engine's own units (the port's world is scaled), out of a
jab's reach and within a homing attack's, so a move that seeks the nearest fighter meets one
at the same moment on both engines and a jab's hit stop lengthens neither. an input is judged only once the engine has acknowledged every step of it,
and the move is over the moment the engine announces a pose a move comes back to. a wait
that has to be "a few frames from now" is `tick N`: both engines push one line per frame for
the driven fighter, the session counts them, and `tick` answers the moment the Nth arrives,
so the driver never sleeps and never sizes a wait for the slowest case. `clock` answers how
many of those frames the session has seen (`CLOCK:N frames`), the same way on both engines:
the source engine has no match counter to ask, so its frame since the spawn is this clock less
its reading when the match came up, and two engines are brought to one moment of the match
by walking each to that frame on its own clock (the stand gate reads both fighters there,
which is the only way a rest on something that moves is the same rest). `--speed N` runs
both engines at N times their rate (on SSF2 that is its frame rate raised by N), and every
gate paces on frames, so the numbers are the same and arrive sooner: a fighter's six gates
take under a minute for two fighters at `--speed 4` once the games are open: the driver
keeps one engine of each kind up and starts each subject's match in it with `spawn` (a
fighter or stage published after the boot is loaded by that launch). the engines stay up after
the run, in `build/verify/sessions/<engine>/`, and the next run drives them instead of
booting (`--shutdown` ends them at the end of a run). the SSF2 engine boots in the background
from the start of a run, and the next subject converts and publishes while the current one
is being driven, from the same installed data the gates use. what a subject reads of the log
(errors, waits, traces) starts at its own match, and the floor the move and input gates put
the fighter back on is where it stood when its match began. an engine that cannot start the
match asked of it is replaced by a fresh one. two SSF2 gotchas the driver works around: `reset` puts the
fighter back at its spawn, in the air, and a reflection read of its height answers the
spawn's, so the floor height comes off the fighter's own per-frame record and the fighter is
set down on it before every input; and the source's announcements trail its frames, so a
window is opened only once the record itself shows the fighter standing.

what a gate cannot know it says so: C5 reports a move whose own code chose its length (ended
early into another state, or kept past the animation's end while a slide finishes) because
whether the source does the same at the same frame is a cross-engine question, and a launch
condition that is the gate's own fault (parked into the blast zone, cut by landing) is
reported as that rather than as a port failure.

the sample: stages `bowserscastle castlesiege sectorz mushroomkingdom3 finalvalley fourside
racetothefinish galaxytours battlefield clocktown` (hazards with their own classes, a phased
backdrop, a nested-clip backdrop, moving plane elements, a ported class with weather,
cross-script objects, two hundred elements, a thousand assets, the plainest stage, a day
cycle); fighters `sandbag mario zelda link samus kirby pikachu sonic donkeykong fox` (the two
references, a two-character package, projectiles, a charge special, a multi-jump, a fast
faller, a heavy, unusual specials).

## 0. the tests

```bash
cargo test --workspace            # or `just test`: the whole suite
tools/test-parallel.py            # or `just test-parallel`: the same tests over several processes, sooner (what github runs)
```

every test runs and passes from the repository alone: no SSF2 packages, no installed game, no
files of your own, no network, nothing set in the shell. one that cannot check what it is for
fails; it never prints "skipped" and passes. anything that needs a real game or package is a tool
(the harnesses and sweeps in this doc), not a test. the one tool they need besides rust is
[node](https://nodejs.org), which runs the page's JavaScript for the trail's and the editor's tests.

code that as3c compiles or the converter writes back is checked and run on our own test machine
(`test_content::avm`). `cargo run --release -p as3c --example air` runs the same cases on a Mac's installed
player, to see that what they want is what it gives, and compares how the converter draws shapes and
pictures and decodes sounds with how the player does.

### the checks on real files

```bash
just real                         # all of them, about four minutes once built
just real reader values           # those two alone
just real-quick mario crateria    # one fighter and one stage converted, from a build that takes seconds
```

while fixing something use `real-quick`: it rebuilds in about 15 seconds after a converter edit where the release
build takes over two minutes, and runs about half as fast. a fighter or stage of the sample is asked for by name. collect
every failure of a run before fixing, and end with one whole `just real`.

`crates/as3c/examples/real` asks the same of the game's own files: your SSF2 packages
(`$SSF2_SSFS_DIR`, else `ssf2-ssfs` beside the repository) and the installed game
(`$PEPTIDE_SSF2_APP`, else the usual places). without either it stops and fails. each check prints a
line, what failed is listed at the end, and any failure is exit code 1. it writes to temp folders and
the test app's own cache. `tools/release.sh` runs it, and the player's cases, before it changes
anything.

| checks | what |
| --- | --- |
| `reader` `blocks` `tags` `model` `fighters` `source` | every package and the game: code read by a second reader of its own, code and tags written back, every class read whole and written as source that parses |
| `values` `clips` `items` `stages` | one fighter's values written and read back, its clips drawn; item boxes; ten stages read |
| `converted` `stage-ports` | seven fighters and ten stages converted whole |
| `shared` `stage` `names` `scripts` `colours` `music` `patch` | the app itself: packages imported, published untouched byte for byte, then edited; the game's code patched |
| `changed` `written` | every fighter and stage of the game changed, and compiled from its written source, run on the player |

| where | what |
| --- | --- |
| `crates/*/src`, `src` (`#[cfg(test)]`) | units, beside what they check |
| `crates/ssf2-converter/tests/suite/`, `crates/as3c/tests/suite/`, `tests/suite/` | each crate's integration tests, one program per crate: a new file needs its `mod` line in that `main.rs` |
| `crates/test-content` | the packages they read, made up from nothing |

**made-up packages.** `test_content` writes SSF2 packages with our own compiler (as3c) and package
writer, so the converter reads them exactly as it reads a real one:

| call | gives |
| --- | --- |
| `Fighter::hero()`, `Fighter::rival()` | a fighter with moves, boxes, a projectile, costumes and sounds. `.edit(...)` changes the part a test is about |
| `fighters(&[..])` | several fighters in one package |
| `Stage::plain()`, `Stage::yard()` | a bare stage, and one with classes, hazards and planes |
| `misc()`, `costumes()`, `music()` | the shared costume table and data, a music package |
| `package(parts, sources)` | your own clips and ActionScript |
| `media::pictures_as`, `sounds_as`, `drawn_as`, `edited` | a package with its pictures, sounds or shapes kept another way the format has (jpeg, indexed, every kind of MP3, Nellymoser, gradients) |
| `media::morphs` | a shape on its way to another in each way the format has |
| `write(dir, name, bytes)` | the package as a file, for a call that wants one |

when you add a test:

- state the numbers in the package, work the answer out by hand, assert that. "something came out"
  is not a check.
- keep the content small, and convert a package once: share the result through a `OnceLock`.
- the names, art and code are ours. nothing is copied from SSF2 or Fraymakers.
- a unit in `crates/ssf2-converter/src` can't use `test_content`'s types (it would see a second
  copy of the crate): hand it bytes, or put the test in `tests/suite/`.
- a test reads no environment variable and sets none. in the peptide crate `Config::load()` answers
  the defaults, never your own config; `config::with(cfg, || ..)` states another.
- break what it guards once and see it fail.
- one a person runs by hand (it fetches, or opens a window) is `#[ignore = "manual: <why>"]`.

`crates/ssf2-converter/tests/suite/conventions.rs` holds tests to this: it fails on one that
reads a package folder, an installed game or the shell, returns early, prints that it was skipped,
or sits in a file its suite doesn't name.

**recording.** a few tests hold files to a record. the variable named in the test's comment writes
the record and fails that run on purpose; the next run, without it, is the check.

two roster-wide checks sit between the tests and the live harness. both convert every fighter in
`build/verify/ssf2-data.json` in parallel (about 40s) and need no engine:

| check | what it catches |
| --- | --- |
| `just converter-audit` (`tools/tests/strike_tally.py`) | a strike kind that is new or grew against `tools/tests/strike_tally.json`, an emitted script the engine would refuse to parse, a call nothing answers (`tools/tests/unanswerable-calls.py`: `self.`, `match.` and bare calls, frames read in their script's scope). `-- --update` keeps a lower floor |
| `tools/tests/output_snapshot.py --save NAME` then `--against NAME --show N` | every emitted file a refactor changed, with diffs. a change meant to be output-neutral should report `0 changed` |

a live run that outlasts an edit holds one build with `tools/freeze.sh DIR` and
`PEPTIDE_BIN=DIR/peptide`: the converter reads its mappings and the engine scripts from disk, so
a copied binary alone still picks up the working tree's.

two live checks re-measure what the converter rests on, one fighter at a time:

| check | what it catches |
| --- | --- |
| `tools/tests/calibrate.py [fighter ...]` | the size scale, full-jump and short-hop arcs drifting from `stats.jsonc` on either engine |
| `tools/tests/hit_parity.py fighter [move ...] [--spread=N] [--alone=0]` | a converted hit that lands for something other than the source's (a hit count that differs is played again N times on the source, 3 by default, and one the source itself lands that way too is listed apart as its own spread; a move still apart after that is played once more alone, on a fresh session of each engine where the source landed it, and one the two agree on there is listed apart (`~`, under `alone`) with what each showed, since what the sweep's moves before it left behind parted them; `--alone=0` skips it): the damage it deals as a share of the source's (the same share on every move), and the launch the engine gives, against the scale a speed converts by. the source is told the move by name, this engine is given the buttons (`HP_PRESS=1` presses a grounded move on the source too, for a move whose code reads the buttons as it plays, like pac-man's side special). an aerial starts from rest 80 source pixels above the floor on both engines (a back aerial turned away from the victim), the victim put at the distance in the same batch and the buttons pressed frame for frame on both, and falls back to a short hop, then a full one, when that lands nothing (the hop and its aerial go to both engines as one sequence, frame for frame; `HP_AIR_SEQ=0` names the move on the source after a round trip instead); the hop each move landed from is in the report. the four throws are pressed from a hold on both engines (shield and attack is the source's grab). the angle a hit sends at is compared too, and how many times the move hits; a difference in the hits, the angle, the launch or the damage carries the boxes that landed each hit on each engine, in order, by the source's names (`[boxes: source b b2; here b b b2 b]`, read off the attacker's `gvar p0 __peptideHits`). before each move the victim stands still on the floor and is set to 0% on both engines, so no hit lands on a victim still coming down or carrying another engine's damage. `--reps=N` plays a move that landed N times more where it landed, on each engine, and compares the outcome most plays show (the source lands some moves differently run to run). a fighter the source has only as another's final form (giga bowser, wario man) is played there as that fighter, given its final smash and made to use it before each move, against the base fighter on both engines (this engine's side needs two different fighters in one match). a move only one engine lands is listed under `unlanded` in `build/verify/hits-<fighter>.json`, not among the differences; one the source lands and this engine missed is played again in a fresh session first, since what the moves before it leave behind can stop it. a launch or angle apart on a move whose declared box points down at the standing fighter (the accepted downward-hit gap) or is an autolink is listed under `accepted` (`~` in the report), not among the differences. a move each engine landed first at another distance is played on the source where this engine landed it: when the source lands it there too, the reach is listed under `edges` (`?`), at the edge of this engine's reach rather than out of it. both engines run on between the harness's words and push two standing fighters apart while they do, so the distance a move was played at is read on the frame it begins, off each engine's own record (`gap`/`gap_here`, source pixels), and the port's victim is put at the source's distance on that frame; a move begun 3 or more apart is listed under `spacing` (`=`), and `HP_GAPS=1` lists every move's. before each move the watch also waits out what an earlier move left hurting the victim (a poison outlives the reset on both engines). what still moves a result run to run: a move whose own code rolls at random (luigi's misfire, game & watch's judge and the angle his chef throws at, waluigi's dice), one that keeps a charge between uses (black mage's down special, played again at each distance tried), and an aerial from a hop, which each engine reaches at its own point of the jump |
| `tools/tests/bounce_trace.py fighter move [--frames=N] [--at=X] [--dmg=0,40,80]` | one move's hit on a victim standing at 0% (or at each damage named, in one boot), per source frame from the frame its damage rises, side by side: the victim's place and how far it moved that frame on each engine, both ways. the place to look once hit_parity says a spike's launch differs: a bounce off the floor that turns a frame later, or leaves at another speed, shows as a column that drifts |
| `tools/tests/box_entity.py fighter ... [--all]` | a box the converter extracted that the entity it writes lacks, has more of, or places differently, frame by frame (offline: converts with `PEPTIDE_DUMP_BOXES` and reads the entity; an animation cut from later in its clip is read from where the conversion's own table starts it, and item, hold-point and camera boxes are left out). every installed fighter comes out clean |
| `tools/tests/box_runtime.py fighter [input ...]` | a hurt, hit or item box the converter extracted that the source places differently at run time: missing on a frame, a different size, or out of place after the best fit (`PEPTIDE_DUMP_BOXES=path` dumps the extraction) |
| `tools/tests/move_frames.py fighter [input ...]` | what a move LOOKS like on each engine, frame for frame, side by side (cropped to what the fighter touched). no gate reads colour or pose; this is where the invented default costumes showed up |
| `tools/tests/state_sweep.py fighter [scenario ...]` | everything that is not an attack on the port: walk, dash, shield, rolls, dodges, double jump, air dodge, taunt, grab and all four throws, pummel, getting hit, ledge, KO and respawn. reports what played, a missing animation, a stuck state, and every script error, each scenario in a match of its own |
| `tools/tests/state_parity.py fighter [scenario ...]` | how long rolls, dodges, grabs, throws and the taunt last on each engine, in source frames |
| `tools/tests/roster_report.py [--save=NAME] [--against=NAME] [--list]` | what a `hit_parity.py --all` sweep left, offline: the moves that differ and by what (reach, hits, damage, launch, angle), the accepted lines, the reaches at an edge, and the moves only the source lands; `--save` keeps the sweep's files under a name and `--against` lists each line new or gone since one saved |
| `tools/tests/rehit_trace.py fighter move [distance] [hop] [--victim] [--proj]` | why a move hits a different number of times: plays it as `hit_parity.py` does (same distance, same hop) and prints each engine's own per-frame record of the attacker (animation, frame, place, speed), so where it went after the first hit (fell on and landed, or hung in the air for a second) reads side by side. `--proj` prints the attacker's projectile's path through the hits on both engines (a multi-hit projectile that drifts off its target shows where); a tool's watcher goes on through `hit_parity`'s `before_record` hook, after its reset |
| `tools/tests/push_parity.py fighter ... [--at=10,20,30,40,50]` | how far apart two standing fighters settle when set down at each distance, on both engines, in source pixels: the distance a move is really played at |
| `tools/tests/hop_trace.py fighter ... [--frames=N] [--full] [--then=down+attack:3]` | a short (or full) hop's height and animation each source frame from the tap, on both engines; `--then` presses an input so many frames after the tap in the same sequence, to see on which frame of the hop each engine starts it |
| `tools/tests/move_trace.py fighter "input" [--frames=N] [--at=X] [--from=X] [--floor] [--all]` | any input frame by frame on both engines side by side: the animation, its frame and the fighter's position each source frame from the first one out of the stand, pressed from the stage middle like `input_parity.py` (`--at` puts the other fighter that far in front, facing back; `--from` starts the fighter that far right of the middle, where C6's second spot is a platform; `--floor` writes the source fighter's height too, as the gates do; `--all` prints every frame, where a still stretch is otherwise one line: a throw, a freeze). use it when a gate says a move ran a different length: it shows the frame each engine took a branch the move's own code makes on a landing, a hit or a wall |
| `tools/tests/input_parity.py fighter [fighter ...] [--inputs="seq|seq"] [--show]` | what a press turns into: the same input sequences (`a:N b`, source frames) pressed on both engines, frame for frame from standing at the stage's middle, and the moves each played, by this engine's names (the source's mapped through `conversion_stats.json`); a sequence the two play differently is marked `<<` (`--show` prints both records under it). each input starts with the source's fighter written back to the floor's height as well as the middle, so one the last input left on a platform starts on the floor. the default set covers the attacks and specials from standing, the grab, an attack on each frame of a jump's squat and after it, a walk and a crouch into an attack, and how long a direction held before attack still reads as a smash. it found the source's up smash out of a jump's squat, its smash window (a direction held 3 source frames or less, 2 for up and down, counted over any control held) and its turnaround smash (the way behind pressed fresh). a crouch and a dash off a double tap are left out: this engine takes them off the stick's travel, which the harness's pressed buttons do not move, so its fighter only stands or walks there |
| `tools/tests/hitstun_parity.py fighter [move ...] [--all] [--flight]` | a hit that holds the fighter it lands on for a different time than the source, or flies it a different way: plays each move where the last `hit_parity.py` sweep landed it (one that sweep did not land is found the same way: the source tries its distances in order, this engine plays where the source landed it and then the others, and a line says where each landed when they differ) and reads, off each engine's record, the source frames from the last hit until the fighter leaves its hurt or flying state (a fall or tumble after it is free again), its launch speed, and how far it has gone across and up 10 source frames into its flight (from its first real move, since this engine slides a frozen fighter a little). `--flight` adds the whole flight: across and up at 5, 10, 20 and 30 source frames, the peak, and how far the port's fighter got against the source's. `--all` plays every move. `HP_DMG=80` sets the damage the fighter takes the hit at: a launch's shape only shows at damage. a fighter knocked out and put back inside the watch (a jump of over 100 source pixels in a frame) has its flight cut there and is marked `KO` |
| `tools/tests/freeze_parity.py fighter [move ...]` | how long a landed hit freezes the attacker on each engine (a whiff against a hit); `--source-only a b c` sweeps the source's ground moves, `--victim` compares how long each move holds the fighter it hits (the source's off where the victim stands, this engine's off the freeze it hands the victim) |
| `tools/refresh.py fighter ... \| --all` | converts from the installed game's data and packs, in parallel (the roster in about three minutes); run it before any live check, since the engine plays the packed build |
| `tools/tests/proj_parity.py fighter ... [--moves=...] [--fresh] [--check] [--save] [--left]` | fires each special on both engines (thrown left with `--left`, the layout mirrored so it faces the other fighter, kept apart in the baseline) and compares what the thrower's own projectiles do, per frame on each engine's clock: when the first appears, how long they are out, how many at once, whether the first comes back, and how often the fighter plays the move (a catch plays it again). with several out at once it follows the newest, as the source's record does. the SSF2 side reads the count and first projectile's position off the injected per-frame record. `--fresh` converts and packs each fighter from the data the source engine runs first (the installed game's, which can be another build than the corpus copy); without it the installed package is measured. `--check` fails on a move `tools/tests/proj_parity_baseline.json` lists as matching that differs now; `--save` records the run's matching moves there |
| `tools/tests/proj_trace.py fighter move [--frames=N] [--every=K] [--fresh] [--thrower]` | one move's first projectile, per source frame from its first, side by side: where it is from its thrower and how far it moved that frame on each engine, and the animation it is in here. the place to look once proj_parity says a life or reach differs: a later start, another slowdown or another turn shows as a column that drifts. `--thrower` prints the thrower's own path from the move's start instead, with the projectile's height over it: a projectile that sits still while its thrower moves drifts on whichever of the two is off |
| `tools/tests/ssf2_probe.py fighter move "path;path..." [distance] [frames] [--victim="path;..."] [--hop=N] [--dmg=N]` | any public value of the source's fighter, read on every frame while a move plays: the paths (dotted, from the fighter) are handed to the injected per-frame record, which reads them each frame and appends them to its line. `--victim` puts the other fighter's record of the same frame on the row (its label, place, damage and its own paths), so the victim's freeze and launch read beside the attacker's refresh (`trace raw all`); `--hop=N` taps jump first and names the move N frames later, for an aerial; `--dmg=N` puts the victim at N% first; a throw is played by its grab inputs, as `hit_parity.py` plays it. for a rule that turns on a single frame and a value the record does not carry; a `e` read lands only every dozen frames or so |
| `tools/tests/ssf2_watch.py fighter move pattern [--samples=N] [--every=K] [--speed=S]` | what the source's display holds while a move plays: every display object whose class or name matches `pattern`, its frame, label and place, each walk stamped with the engine's own frame count (the source runs slowed, a quarter by default). for what the source's per-frame record does not carry: an enemy a fighter makes, an effect, a clip inside a projectile |
| `tools/tests/stage_watch.py stage pattern [--from=F] [--samples=N] [--every=K]` | a source stage's clips frame by frame from frame F of the match: the frame and label of every clip whose class or name matches, printed when it changes. for what its clips do between the gates' reads: a plane that plays on after its code sends it to a label, a frame script that sends it back |
| `tools/tests/gap_scan.py [stage\|character] [--jobs=N] [--only=a,b]` | every installed package converted, one at a time to scratch and deleted after: each statement left out (`not ported: ...`) and each other gap from `port_report.json`, how many packages have it and which, most first, plus every package that fails to convert. offline, so it runs beside a live sweep; the whole tally goes to `build/verify/gap_scan-<kind>.json` |
| `tools/tests/soak.py fighter ...` / `--changed` / `--all` | a few thousand frames of seeded random play beside the other fighter (hits both ways, grabs, KOs), every distinct script error with its origin, load errors included. several fighters share one engine session; `--changed` plays only those whose scripts changed since their last soak or that reported something then |
| `tools/tests/rollback_parity.py fighter [--baseline]` | a fighter that plays differently when the match rolls back: the same seeded inputs in an ordinary match and in a local one that rolls back as an online one does (`netcode = 3`), both fighters read every few frames; `--baseline` plays the ordinary one twice to show the harness's own noise |
| `tools/tests/rollback_parity.py fighter --skip-check` / `--skip-bench` | the rollback improvements option skipping a replay it should not have (two self-checking passes, 0 frames may differ), and what the skips save in engine CPU per frame |
| `tools/tests/rollback_parity.py fighter --same-inputs [--states=N] [--window=N] [--walk=N] [--frames=N]` | the rollback improvements option changing what a match computes: one fight, worked out inside the engine from the frame number and started on the same frame of the match every launch, so every launch plays it alike, run with the option off (twice, the control), on, on with late confirmations, and with N states; the checksum the engine records for each confirmed frame (what two players compare online) must match the option-off run on every frame. `--window=N` adds an option-off run with removed objects kept N ticks. `--walk=N` changes the fight. `--hooks` adds a run with the hook points in, and `--inject=<id> [--ask="<script>"]` runs with that injection listening (`injections/hook-probe` listens at every hook and only reads; `--ask` prints what it answers, to show it ran) |
| `tools/tests/frame_hold.py fighter [input ...]` / `--all` | an object the source holds on one frame (its own timeline stopped) that runs here instead, or the reverse, per object the fighter's own moves put on the stage plus the fighter's own clip |

## 1. the end-to-end iteration loop

```
# 1. Make a converter change
$EDITOR src/<...>.rs

# 2. Rebuild + regenerate the target character
cargo build --release
./build/release/peptide convert ../ssf2-ssfs/<id>.ssf
#    → ./characters/<id>/   (⚠ verify it is FRESH -- see §6 stale-output trap)

# 3. Publish to .fra → lands in Fraymakers' custom/<id>/ (built in-process)
./build/release/peptide pack \
  --project "$PWD/characters/<id>/<id>.fraytools"

# 4. Boot ONE persistent engine session, then drive + observe it iteratively
./build/release/peptide session --full &        # boots + holds a live engine
#   wait for "engine READY" in:  ./build/release/peptide log
./build/release/peptide tell "spawn <id>"                       # start a real match
./build/release/peptide tell "p0.getStateName()"                       # read state
./build/release/peptide tell "p0.toState(CState.JAB)"                  # drive a move
./build/release/peptide log -n 20                # read everything the engine streamed back
./build/release/peptide tell "exit"             # clean shutdown when done

# 5. Compare behaviour vs expected → fix in the converter (never hand-edit output) → repeat
```

**the session IS the loop.** `peptide session` is the canonical way to test and iterate on a
converted character: it boots the engine ONCE and HOLDS the TCP link open, so you send a
command (`peptide tell …`), read the reply (`peptide log`), decide the next one, and repeat,
all against the *same* live match. full command surface in §3. (the old one-shot
`tools/run.sh "<cmd>" <secs>` / `tools/runseq.sh` paths still work for scripted runs, but they
reboot per invocation, so use a session for interactive iteration.)

**one session, one game.** a session and the engine it drives are a pair, recorded in the
session dir. starting another session REPLACES that pair (it asks the old daemon to exit, which
shuts its game down the clean way, then takes its place), so you never end up with two engines
reading the same control file and stealing each other's commands. `peptide session --attach`
drives the pair already running and launches nothing, which is what you want when a session is
up and you only need to send it commands. `peptide ssf2 session` behaves the same way.

**unlocked fps (smooth motion).** `peptide session --unlocked-fps`, also `--smooth` (or the
launch screen's "Unlocked FPS" checkbox, which warns that it may cause motion sickness: the game
moves its camera a lot, and a higher frame rate shows it)
patches the engine to draw every object between its last two ticks, so a display faster than
60 Hz shows motion on every refresh. it is off by default. the match is unchanged and stays at
60 ticks a second; what you see is one tick late. the loop only draws faster once a match has
been running for two seconds, and nothing is blended while `speed` is above 1. to check it on a
60 Hz display, launch with `PEPTIDE_SMOOTH_TEST_NOVSYNC=1` (keeps vsync off so frames land
between ticks) and read a fighter's `view.__smPx`, `view.__smCx`, `view.__smShownX` and
`view.__smRatio` with `e`: the drawn x sits between the previous and latest x.

**rollback improvements.** `peptide session --rollback` (or the launch screen's "Rollback
improvements" checkbox) patches how a match that rolls back behaves on this machine. it is off
by default, and off the patch is what it was. to exercise it offline, set `netcode = 3` in the
match settings (a local match that rolls back as an online one does). what it holds:

| change | what it does | checked |
|---|---|---|
| sounds carry on | a sound that began on a frame the match replays carries on from where it was, where the unpatched game starts it over on every rollback. sound only | in a `netcode = 3` match |
| a right guess is not replayed | when inputs arrive and every input the match already simulated with is the one a replay would use, the match is not restored, replayed and saved again. a wrong guess, or anything that can't be read, takes the game's own rollback | `rollback_parity.py --skip-check`, in a `netcode = 3` match only |
| injected controls are remembered | `hold` / `press` / `seq` are noted per frame, so a replayed frame gets the controls it first ran with (unpatched, it takes whatever is being injected during the replay) | by the same check |

the second one changes WHEN the simulation runs and must never change what it computes. it is
not known to be safe against an opponent without it: the online match has its own copy of the
rollback, which no local match runs, and it stays unverified until a patched and an unpatched
game play a match clean under the game's own desync check. don't call it safe before that.

- `tools/tests/rollback_parity.py <fighter> --skip-check` is the proof for the local match. the
  patch checks itself in two passes over seeded inputs, with the other player's recorded inputs
  changed under the match so guesses go wrong: every rollback it would have skipped is taken and
  compared frame by frame with what the skip would have kept, then the skips are taken and their
  frames compared when a later rollback replays them. both must say 0 frames differ.
- run it with `--late` too. out of the box the local match confirms its frames in step, so no
  input ever arrives after the frame it is for; `--late` has it confirm a random distance behind,
  the way inputs arrive online and the way the game's own stress test runs.
- `--skip-bench` measures it: engine CPU per simulated frame, off and on. with `--late` the
  baseline is the row with the skip left out.
- state changed from outside the simulation (`scenario`, an `e` that sets something) is undone
  by the next rollback, patched or not. don't use those in a rollback test.
- both modes boot one of the game's own stages, and read the match's counters with expressions
  kept in `docs/rollback_probe.local.json` (engine-side, so not tracked; the local engine notes
  say what goes in it). without that file they skip.
- patch-time knobs, for telling the changes apart:

| env | does |
|---|---|
| `PEPTIDE_ROLLBACK_SKIP=0` | leaves the skip out |
| `PEPTIDE_ROLLBACK_SKIP_CAP=N` | how many confirmed frames the saved state may fall behind before a rollback is taken anyway (8; higher skips more and makes a wrong guess replay further) |
| `PEPTIDE_ROLLBACK_SKIP_VERIFY=1` / `2` | builds the two checking passes |
| `PEPTIDE_ROLLBACK_RESEND=1` | patches in the quicker recovery of lost inputs online (the `rollback-resend` part) with no injection enabled. `PEPTIDE_ROLLBACK_RESEND_TICKS=N` sets how many ticks with nothing newly confirmed pass before the missing inputs are asked for (10), and `PEPTIDE_ROLLBACK_RESEND_AGAIN=N` how many between one ask and the next (30) |
| `PEPTIDE_ENGINE_SLOWDOWN_FIXES=1` | patches ssf2 with the engine slowdown fixes (what the `fix-engine-slowdowns` injection switches on) with no injection enabled |
| `PEPTIDE_ROLLBACK_RESEND_LOG=1` | the game's console gets an `RBRESEND` line each time an online match asks for inputs it is missing: one line is a stall the first ask ended, each further line another wait of the repeat period. unrun in a real match so far |
| `PEPTIDE_ROLLBACK_SIM_RANDOM=1` | the local match confirms late (what `--late` sets) |
| `PEPTIDE_ROLLBACK_SIM_STALL=1` | with the one above: writing a count to the match field named in the local engine notes from `e` holds every confirmation back for that many passes, so the match runs to its prediction limit and waits there, as an online one does when the other side falls silent |
| `PEPTIDE_ROLLBACK_SKIP_STATES=N` | keeps up to N saved states (4 by default), saving one ahead instead of taking the catch-up rollback. 1 is the single state the game keeps. `--skip-check --states=N` runs the self-check with N |
| `PEPTIDE_ERROR_STACK=1` | each `SCRIPTERR` line is followed by where the error was thrown and by what caught it |
| `PEPTIDE_DISPOSE_WINDOW=N` | removed objects are kept N ticks before they are torn down (the game's 15; the option sets 48 with more than one state) |
| `PEPTIDE_SSF2_PLAYER=/path/to/player` | an ssf2 session runs the patched game's movie in that program instead of the game's own, handing it the movie's path (`PEPTIDE_SSF2_PLAYER_ARGS` goes before it, split on spaces). the same commands then drive the game inside another flash player, so a match can be played with the same inputs in both and compared frame by frame. the player's own output lands in the session dir as `player.out` / `player.err`. the player has to allow local sockets and deliver a whole line per read |
| `PEPTIDE_SSF2_SESSION_DIR=/path` | where an ssf2 session keeps its control file and log when `--dir` is not given (`~/.peptide/ssf2-session` otherwise; `PEPTIDE_SESSION_DIR` is the Fraymakers session's, so the two run side by side) |
| `PEPTIDE_SESSIONS=/path` | a folder of its own for one run of the gates under `tools/`: it drives its own Fraymakers, so several runs go side by side (every run ends only the games it started) (about 1 GB of memory a game). give each run different fighters: a package is installed once for all of them |
| `PEPTIDE_FIXED_SEED=1` | test aid behind `--same-inputs`: random numbers start over and both fighters' buttons come from the frame number, from a frame the harness names. `PEPTIDE_FIXED_WALK=N` is how many ten-frame turns they first walk together |
| `PEPTIDE_ROLLBACK_SKIP_VERIFY=3` | the audit pass, and each frame that differs prints both sides' frame dumps (`RBDIFF` lines) |

**is it actually animating?** ask per OBJECT, never per pixel. a whole-frame diff cannot answer
it: parallax, the fighters and the hud move whatever the backdrop does, so a frozen element hides
inside a frame that "changed". take a few `tree` dumps and run `tools/anim-advanced.py`, which
compares each object's own animation frame across samples. take at least THREE: two can land on
the same frame of a short loop by chance and report a moving object as frozen.

**comparing against ssf2.** `peptide ssf2 session --char <c> --stage <s>` boots the patched app
into a match and `peptide ssf2 tell "shot <path>"` captures it, which is how a converted stage is
judged against the source rather than against memory. two things to know: the stage must be baked
at boot (re-spawning over a live match reports the new stage and keeps the old one), and a stale
ssf2 already running makes the link come up mute, so close it first.

**validating a boot (notes for agents):**
- a quick boot is **fast** -- you'll see `READY` → `LAUNCHED` → `ANIM:STAND` in **under ~20s**.
  don't budget 40s; snapshot `peptide log -n 40` once the boot's had ~15-20s and you'll have
  the whole sequence.
- **`timeout` doesn't exist on macOS** (it's `gtimeout` from coreutils, if installed). to
  observe the stream without blocking, just take a couple of `peptide log -n N` snapshots
  rather than `timeout … peptide log --follow`.

**which harness when:**
- **`peptide pack`** -- the publishable `.fra`, built from the project's library in-process in
  well under a second. this is what the gates publish with.
- **Fraymakers-side** (`peptide session`) -- runtime behaviour (loads, spawns, animates,
  transitions state, responds to a move dispatch). where freeze / crash / physics bugs surface.

**branch note:** `main` holds the converter **and** the merged harness work. (older
`fraymakers-match-harness` / `steam-shim-experiments` branches are historical.)

---

## 2. publish -- `peptide pack`

code: `src/pack.rs`, with the builder in `crates/fra-pack`.

- **`peptide pack`** builds the `.fra` from a project's library and writes it to every publish
  folder the project names (`--out <dir>` to choose). the editor's Publish runs it, and so do the
  verify gates. its sheets' colours are rounded through premultiplied alpha the way the format
  stores them (a see-through stage's sheets shrink by a third or more); the sheets' compression
  is its own. pictures decode, sheets compress in bands of rows and a fighter's animations
  compile on every core, and the output is the same bytes on any machine and any number of
  threads.

---

## 3. Fraymakers engine harness (`peptide`)

code: `src/` (Rust), with shell orchestration in `tools/`. two bins:
- **`peptide`** parses the Fraymakers engine's bytecode (`hlbc` crate), injects a per-frame
  dispatch block, and writes a patched throwaway copy. also has read-only inspection subcommands.
- **`peptide`** is the loopback TCP server (the injected engine code is the client).

the command loop runs against the live match. the **engine's internal symbol map** (the named
move-dispatch / telemetry / content-load functions, type/field layout, `CState` integer values)
is intentionally **not documented in this repo**, see the compliance boundary note at the top.
any such notes belong only in the gitignored `docs/` scratch space.

### boot model -- `peptide session` (canonical) + `tell` / `log`

a game already open is driven, not replaced: `peptide session --char <x>` (and `peptide ssf2
session`) with a live session in the same directory hands it a `spawn` for the roster and
stage asked for and exits, so the match changes without the app relaunching. `--fresh` forces
a new game. on SSF2 a `spawn` during a match runs the engine's own end-of-game first, so the
old fighters stop polling and their scripts stop; on Fraymakers the launch tears the old match
down itself. with both games open, each session's overlay follows its own game's window
(the session that spawns the overlay names the window owners it follows).

`peptide session` is the primary surface for interactive, agent-driven testing: one command
boots a throwaway-patched engine, holds the loopback TCP link open, and runs a command loop you
feed over time.

```
peptide session [--full | --char <id>] [--dir D]   # boot + hold a live engine (long-lived)
peptide tell "<command>"                           # queue a command for the running session
peptide log  [-n N] [--follow]                     # print/tail the engine replies it mirrored
```

run in a terminal, `session` holds focus and is also an interactive REPL, the terminal
equivalent of the GUI chat. type a command, press Enter, and the engine's reply streams
straight back to the same window (the TCP link stays live the whole time). it's enabled
automatically when stdin is a TTY; `peptide tell` from another terminal still works alongside
it. force it on for a piped stdin with `-i` / `--interactive`, or off (pure `tell`-driven
daemon) with `--no-input`. EOF (Ctrl-D) just stops reading input; type `exit` (or Ctrl-C) to
shut the engine down.

- **`session`** boots a throwaway-patched copy of the engine (the pristine install is never
  touched), binds the loopback server, and waits for the engine to dial in + reach READY. on
  clean exit (or `tell exit`) it kills the engine and removes the transient files. needs
  `dangerouslyDisableSandbox` (the engine's window).
  - `--full` = Title/UGC link boot, then drive it with `tell "spawn <id>"` once READY (the
    reliable path; avoids the headless filtered-load crash).
  - `--char <id>` = headless fast-boot baking that character. `--char a,b` is a roster, and it may
    mix built-in and converted fighters (`--char commandervideo,sandbag`: a stock fighter trying a
    converted fighter's items).
  - `--no-boot --port N --token T` = attach to an engine launched elsewhere.
- **`tell`** appends one command to the session's control file; the daemon picks it up within
  ~50ms, translates it, and sends it. commands are the same friendly vocabulary as everywhere
  else (`spawn`, `exit`, or any hscript expression).
- **`log`** prints the mirrored engine output (the canonical record of replies); `--follow`
  tails it live. session state lives under `~/.peptide/session/` (override with `--dir` or
  `PEPTIDE_SESSION_DIR` for parallel sessions).

a session beats one-shots because it keeps the engine alive, so you send → observe → decide →
send again against the SAME match while the game streams TCP back. the one-shot `tools/run.sh`
and `tools/runseq.sh` reboot per run: fine for scripted batches, wrong for iteration.

**wedge discipline:** a crashed engine can leave an uninterruptible (UE) `hl .peptide-tmp/_conn-<pid>-<port>.dat` orphan
that `kill -9` can't reap (GPU/Metal wedge). batch your checks into ONE session; if orphans
pile up, the box needs a reboot before more boots behave.

### commands

the full command surface -- the tiny friendly vocabulary (`spawn`, `eval`, `hold`, `release`,
`seq`, `load`, `console`, `exit`, `help`) and the **hscript-first model** (anything
unrecognized runs as an hscript expression against the live match) -- is documented once in
[`docs/PEPTIDE_GUIDE.md`](docs/PEPTIDE_GUIDE.md) "Commands -- and the hscript model". type
`peptide help` for the live list. below are only the testing-workflow specifics.

on SSF2 a line is run by the script interpreter Peptide adds to the game, with the names
`commands.hsx` gives its objects; `PEPTIDE_SSF2_WALK=1` sends lines to the link's own walk
instead (the path before the interpreter, and still the fallback). `e EV <script>` reaches the
interpreter with no fallback. rebuild the interpreter with `src/ssf2_interp/build.sh` (needs
haxe; the built file is checked in).

events are heard the way Fraymakers' own are, on `Peptide`:
`Peptide.addEventListener(PeptideEvent.HIT_RECEIVED, function(event) { ... })`, with
`removeEventListener` and `hasEventListener` beside it. `PeptideEvent` (in `commands.hsx`) lists
the types and what each event's `data` holds: `TICK_START`, `STATE_CHANGE`, `HIT_RECEIVED`,
`MATCH_STARTED`, `MATCH_ENDED`, `KNOCK_OUT`, `TICK_END`, `INPUT_UPDATED`, `FRAME_START` and
`FRAME_END`, all on both engines. they are Peptide's own listeners and not the match's, so one that only reads changes
nothing the match computes. the hook points behind them (`hooks.jsonc`) are in the game only for
a launch that runs an injection or is started with `--hooks`; otherwise the game's functions are
untouched. with them in, try one from the debugger on either engine:
`e __n = 0; Peptide.addEventListener(PeptideEvent.TICK_START, function(event) { __n += 1; }); 1`,
`tick 30`, `e __n`, then `e Peptide.removeEventListener(PeptideEvent.TICK_START, null)`. a
listener that throws does not stop the game: Fraymakers reports it as a
script error, SSF2 keeps it for `e hookErrors()`.

an injection is a folder with an `injection.jsonc` and scripts (the manifest's fields are at the
top of `src/injections/mod.rs`; `injections/hit-counter` is a worked one). it runs inside the game on a
launch that names it, and can add to Peptide too:

| what | how |
|---|---|
| install from a folder | `peptide injection install <folder>` (into `peptide injection dir`; `PEPTIDE_INJECTIONS_DIR` moves it) |
| install from the registry | in the app, the Injections menu lists, installs, updates and removes them (search, Installed and Updates views, Update all). the same list is a web page, https://otsono.github.io/Peptide-Injections/. its Install button is a `peptide://install/<id>` link: the system hands it to Peptide (the Mac bundle declares the link type; on Windows and Linux Peptide registers itself each time the app starts), and the Injections menu opens and asks before installing. from a terminal: `peptide injection browse`, then `peptide injection get <id>`. every file is checked against the index's checksum. `PEPTIDE_INJECTIONS_INDEX` names another index (a `file://` one while working on the registry) |
| run on a launch | `peptide session --inject a,b` (the same on `peptide ssf2 session`). in the app, the Injections menu (the header's button, Change… in the launch dialog, or the button at the top right of Live's game) holds which are on and keeps it between runs. Live's game takes them as it starts, so closing the menu with others on starts it again |
| scripts and hooks | its scripts load after `commands.hsx`, its hook rows join `hooks.jsonc`'s. one that fails to load leaves the rest standing and is kept in `e __injectionError` |
| overriding a function of the game | a class in a script: `class Mine extends <the game's class> { override function name(args) { ... } }`. the body runs in the function's place, with `self` for the object, and `super.name(args)` runs the game's own. it names as many arguments as the game's function takes (Peptide says so at launch when it does not). `#if fraymakers` / `#if ssf2` / `#else` / `#end` keep lines for one engine, since a class of one game is not a class of the other. an override changes the match, so the injection says `"online_safe": false`. an override Peptide cannot place is said in `e __injectionError`. none of the injections here needs one (a wrapper or an event is the first thing to reach for); how a class is read: `src/injections/overrides.rs` |
| things inside the game, by a plain name | `Peptide.getFrameRate()`, `Peptide.sinceTick()`, `Peptide.getCameraView()` and the rest of "the game's loop" in `injections/API.md` are wrappers: the path to each inside the game is a row in `src/injections/wrappers.rs`, so a script names none of the game's classes. add a row there before reaching for an `import` |
| a class of the game | `import some.game.Thing;` at the top of a script gives it that class under its short name, for its static members and `new Thing(...)` |
| work a script is too slow for | `"native": ["draw-objects-between-ticks"]` in the manifest asks Peptide's own patcher for that part (the list, and what each does, is `src/injections/native_parts.rs`). `injections/built-in/unlocked-fps` is unlocked fps written this way: the camera and the loop's pace in script, the objects and the frame limiter native. asked for 240 a second it draws 238 to 240, against 61 unpatched (measured with `injections/fps-meter`'s `fps`, vsync off) |
| after a game update | `peptide <the game's boot file> _ doctor` ends with a list of every event, wrapper and native part and whether this build of the game still has a place for it. at launch, anything an injection asks for that is not there (an event, a wrapper, a native part, an override, a Peptide newer than this one) is left out and said in `e __injectionError`, all of it in one line |
| the Peptide it needs | `"needs_peptide": "0.10.0"` in the manifest. an older Peptide installs the newest version the index lists for it, or refuses and says to update |
| a sound | list sound files of the folder under `"sounds"` in the manifest (`.wav`, `.ogg`, `.mp3`) and play one with `Peptide.playSound("file.wav", volume)`. read once as the injection loads, like a picture. Fraymakers is handed a `.wav`; SSF2 plays an `.mp3` as it is and is handed anything else as bare samples. a file that has to be converted is converted once by Peptide itself and kept in `.sounds` in the injections folder. `injections/hit-sound` is a worked one |
| changing the match | an injection that sets anything a match computes says `"online_safe": false` (and `"changes_match": true` for Peptide 0.11.0 and older). one that only works when every player has it and plays like the plain game otherwise says `"fallback"`. with a `false` one on, Peptide switches Fraymakers' matchmaking off: its entry in the online menu is greyed out and does nothing when chosen. lobbies are left alone |
| a command in Peptide | `"peptide": { "commands": [...] }`: a word typed at the debugger runs the injection's script. Peptide's own words win. listed by `help` |
| drawing over the game | `draw.box(x, y, w, h, color, alpha)` and `draw.text(x, y, text, color)` at a place in the world, `draw.screenBox` / `draw.screenText` on the screen, `draw.remove(it)`, `draw.clear()`. a picture: list PNG files of the folder under `"images"` in the manifest and draw one with `draw.image(x, y, "file.png")` or `draw.screenImage`. the game reads each file itself, once, as the injection loads, which is when the game reports ready and before any match is launched; it is kept for the life of the game, so drawing one reads nothing and a script has no way to load a file during a match. everything drawn is cleared when a match starts. the same lines on both engines; nothing drawn is part of the match. `injections/name-tags` is a worked one |
| its own code in Peptide | `"peptide": { "script": "peptide.hsx" }`: the same script language, which the app runs in a sandboxed frame, given `Peptide.addEventListener(channel, func)` (what the game sent, as `event.data.text`), `Peptide.eval(script, func)` (run in the game over Peptide's connection, `func` gets the answer) `Peptide.log(msg)` and `Peptide.addTimer(interval, repeats, func)` (frames of 60 a second, 0 repeats for ever). `Peptide.connect(address)` is a connection to another program that looks after itself (it retries until the other end is there, and again when it goes away): `addEventListener(ConnectionEvent.OPEN | MESSAGE | CLOSE, func)`, `send(value)`, `isOpen()`, `close()`. what it sends and hears is JSON without being asked. a name the script has not made is the page's own (`WebSocket`, `fetch`, `JSON`, `setTimeout`), so it can open its own connections out. `injections/obs-scoreboard` is a worked one. the app only: a command-line session runs no Peptide-side code |
| a panel in the app | `"peptide": { "panels": [...] }`: shows the latest thing the script sent Peptide on that channel, `Peptide.send("channel", text)`, from a listener or anywhere. on a command-line session `e toldFeed()` prints what was sent as `TOLD:` lines |

the injections that come with Peptide are in `injections/built-in`: `better-rollback`,
`better-rollback-camera`, `ggpo-inspired-netcode`, `unlocked-fps`, `fps-limiter-fix`, `fix-engine-slowdowns` (all off
until ticked) and `more-hscript-errors` (on until unticked). a
manifest names native parts, which is the only way one of Peptide's own patches is switched on,
or scripts, or both (`better-rollback-camera` is all script). `fps-limiter-fix` corrects the game's frame limiter (vsync off only)
and the first two name it as well. on a session, `--rollback` switches `better-rollback` and `--smooth` `unlocked-fps`.

per-state-change animation telemetry streams as `ANIM:<state>` (the link dedups to changes
only), the animation-capture readback (criterion #4).

short-name resolution (`spawn` / `load`): a bare `sandbag` (no `::`) is tried against
`private::`, `custom::`, `public::`, `global::` in order; first existing resource wins.
`private::` is first so a bare name resolves to headless-loaded custom content. or pass a full
`namespace::package.id`.

**multi-command sessions:** hscript probes need the *same* live match (a reboot loses it). use
`tools/runseq.sh <gap_s> "cmd1" "cmd2" …` to feed a gapped sequence into one session: it boots
once (boot→READY budget via `FRAY_READY_BUDGET`), fires the first command at READY, and paces
the rest by `gap_s` (fractional OK). example:
`./tools/runseq.sh 6 "spawn sandbag" "p0.getStateName()" "p0.toState(CState.JAB)"`.

### timing parity (is the 30->60fps doubling right?)

`tools/tests/timing_parity.py <char>…` (or `--all`) checks the converter's core timing rule
for EVERY animation, statically, with no engine running:

```
tools/tests/timing_parity.py mario          # 164 animations checked, 0 off 2.00x
tools/tests/timing_parity.py --all          # the whole roster
```

SSF2 runs at 30fps and Fraymakers at 60, so a converted animation should be exactly twice
its source. Expected length comes from the splitter itself (`PEPTIDE_DUMP_ANIM_SPLITS`),
which reports for each emitted FM animation the SSF2 animation it came from and the
`[start..end)` range it was sliced from; actual length is the emitted `.entity`'s IMAGE
layer.

**Pair from the splitter, never from names.** One SSF2 timeline becomes several FM
animations (a Jab sprite -> jab1/jab2/jab3/jab4, see AGENT_CONTEXT "animations" and
`src/anim_splitter.rs`), so name-matching either misses a split or sums pieces that
shouldn't be summed. a first version that guessed from name suffixes reported 17 failures
on mario that were all its own grouping. A looping split is reported but not counted: its
emitted length is one cycle the engine repeats, not a duration.

This is the cheap, total-coverage half of frame parity. The live half (below) is what
confirms the emitted lengths actually PLAY that way.

### one move, frame by frame, on both engines

`tools/trajectory.py <character> "<input>" [source frames] [--park] [--at=X] [--recovery]`
plays one input from a stand on SSF2 and then on Fraymakers and prints the two engines' own
per-frame records side by side, aligned by source frame (the port's two engine frames a source
frame are paired, its speed shown over the velocity scale so the columns read in the source's
units; x and y are each engine's own pixels). the source's `fr` is its pose clip's frame, which
is what plays a move. `--park` puts the fighters where the verify harness puts them (the
fighter at x 0, the other one `OTHER_AT` away in the source's pixels, `OTHER_AT * SIZE_SCALE`
in the port's: a dash that meets it on one engine must meet it on the other); `--at=X` parks at
X instead (the harness parks every other input off centre); `--recovery` parks high and lets
the fighter fall a few frames first, as C6 does an up special. C6 itself writes every input's
per-frame record on both engines to `build/verify/c6-paths-<id>.json`, so a C6 difference can
be read off the run that produced it. the harness's home
spot is the middle of the floor (`floor_spot`: the spawn is a side platform on battlefield, and
the middle of the stage at that height is the gap), reached through a short fall so the engine
lands the fighter: one set down on the floor's height directly is not attached and takes no
input. the stand gate lifts each fighter above its entrance the same way, in a fall, since one
set down at a height in its stand state sinks through a drop-through platform on the port
(lunar core's entrance platform caught the source and not the port on that account). the C6 match is spawned on the baked stage by name, since an unnamed spawn comes up on
the engine's default stage. a source session whose app never dials in reads the parked
process's descriptor for the runtime's startup semaphore, unlinks it and starts the app once
more (an instance killed outright leaves that lock held in the kernel, and every launch after
it waits on it); after stopping a sweep by hand, kill the leftover engine processes by
executable name before the next run. both tools boot the
same stage on both engines (`CHAR_STAGE_SSF2` / `CHAR_STAGE_FM` in verify.py: the source's
battlefield and its port), since a move that comes down onto a platform on one stage and the
floor on the other reads as two different moves:

```
python3 tools/trajectory.py gameandwatch "up+special" 60
 sf  source          fr        y      ys   |  port                fr        y vy/scale
  4  b_up            24    20.05  -23.70   |  special_up           9    41.73   -31.85
 22  b_up            24  -153.30    3.50   |  special_up          45   -97.86     8.38
```

what it answers, and nothing else does: which frame a move's own y-speed writes land on,
what a declared stat does to a rise or a fall (game and watch's up special: the source rises
at 1.46x the written speed under its declared `air_ease` 3.5, falls under a gravity of 1.0
against its declared 1.3, and holds 3.5 as its fall cap; the port applies the write and the
gravity as declared), and where a landing happens. paced on the engines' frames, never on a
clock.

### finding a sound a character names but does not carry

```bash
PEPTIDE_SSF2_APP=/path/to/SSF2.app peptide ssf2 findsound jump_common mario_lift
```

Walks every package beside the game and says which one holds each id, so a sound that comes out
silent is a fact rather than a guess. The conversion does this itself (manifest packages first,
then every package, then the game's own movie); this is for when you want to know WHERE, or to
confirm that an id exists nowhere.

### api check (does the engine HAVE the method we emit?)

```bash
peptide "<Fraymakers>/hlboot.dat" _ apicheck
```

Every method name the mapping tables emit, resolved against the engine that will run it. A call
the engine has no method for dies where it runs and takes the rest of its handler with it, so the
symptom is a combo that stops at its first hit or a poll that never fires, with nothing said about
why. It reads both places a method name is authored: the mapping tables and the script templates.
Cheap, needs no match running, and catches the whole class before any live test. The names come
from the converter's own files and the engine is read at runtime, so this writes nothing down
about the engine.

### content-mistake guards (a mod bug should not end the match)

Some content mistakes don't raise a script error, they take the whole match down: asking for an
animation the entity doesn't have leaves the object with NO animation, and the engine dies on the
next frame the camera bounds it, deep in the camera, saying nothing about which script asked for
what.

That's the worst kind of bug to be handed, and it's the kind mod development produces all day: a
renamed animation, a label that became its own animation, a typo. So the engine Peptide patches
checks first and reports instead:

```
SCRIPTERR: playAnimation: this entity has no animation named uncrouch
```

The entity stays on the animation it was already playing. The move looks wrong, which is a bug you can
see and fix, rather than the game vanishing. The line arrives on the same channel as every other
script error, so `peptide log` and the in-game console both show it.

This is a growing set. When you find a content mistake that CRASHES rather than reports, add a
guard for it beside `inject_animation_guard` in `src/patch/inject.rs` and register its symbols in
`manifest.rs` under `guards` (non-critical: if a future build moves them, the guard is skipped and
the engine behaves as it always did). Guards belong on the one door every script goes through, and
should ask the engine's own question (its own animation lookup for `playAnimation`) so the check and the call
can't disagree.

Guards live in the patched engine, so they cover YOUR test sessions. A published `.fra` runs on an
unpatched engine, so the converter must still not emit the mistake: the guard is the safety net,
not the fix.

### script-error scan (does the translated code actually RUN?)

`tools/tests/script_error_scan.sh <id> …` converts, exports, then drives the character through
every `CState` and collects each trapped hscript error into a per-character signature:

```
SCAN_OUT=/tmp/before tools/tests/script_error_scan.sh sandbag falco   # baseline
…converter change…
SCAN_OUT=/tmp/after  tools/tests/script_error_scan.sh sandbag falco
diff -r /tmp/before /tmp/after
```

this is a different question from the spawn sweep. `batch_spawn_test.sh` asks "does it launch
and move"; Fraymakers TRAPS a script error, logs it, and carries on with that frame script dead
from the failing line onward, so a broken handler passes a spawn test and looks fine from the
outside. the signature is error text only (no counts, no positions), so two runs of the same
build match exactly and a diff is all real change.

two things the driving has to get right, both of which produce convincing garbage if you skip
them: **park between states** (driving FALL or an aerial leaves the fighter airborne, it drifts
out of the blast zone and dies, and every later action then errors on frame 1) and **spawn two
characters** (the `scenario` park addresses p0 AND p1, so a solo roster half-fails on a null p1
and floods the signature). `SCAN_EXPORT=0` reuses the published `.fra` when you only changed the
driving.

### frame recording (how long did that move actually take?)

Both engines PUSH per-frame telemetry over their harness socket and the host buffers it;
`record` opens a window and `trace` closes it, printing `<animation> xN` runs:

```
record                      # clear the buffer
seq attack:2                # drive an input
trace                       # TRACE:37 frames, 2 animations / stand x25 / jab1 x12
```

Fraymakers emits `FRAME:<animation>|<state>` from a hook on the character's per-frame input update; SSF2
emits `FRAME:<label>|<frame>|<x>|<y>` from an injected ENTER_FRAME handler. The
run-length encoding is shared (`debug_target::rle_frames`) so neither side can format it
differently and make a formatting difference look like a timing difference.

**Compare animations, not states.** SSF2's frame LABEL and Fraymakers' ANIMATION are the
same unit; a Fraymakers STATE is coarser and spans a whole split chain, so keying on it
collapses jab1/jab2/jab3 into one run that can never line up with SSF2's per-label counts.

**Don't poll for this.** Polling races the move: a 7-frame attack is ~233ms, the same order
as the round trip between sending the input and starting to watch, so the watcher can
arrive after it's over. measured: the SSF2 recorder captured `a x7` in a window where a
concurrent poll saw only `stand`. The engine is present at every frame; the host isn't.

the `peptide` binary also exposes **read-only engine-inspection subcommands** used when
re-deriving the engine integration on a new build. their existence is noted in
[`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) "engine-side knowledge is not in this repo"; the
specifics and any findings stay in local-only notes, not here.

### hit measurement (what did that move actually do?)

`speed N` runs the engine N frames a tick; on SSF2 it raises the frame rate to 30N, which
runs the same frames sooner (everything the gates measure is counted in frames).

`tick <frames>` waits that many engine frames on the engine's own clock (the pushed per-frame
line counted host-side, the same on both engines) and answers `TICK:N frames`. the pacing
primitive for anything driven from outside: no sleep sized for the slowest engine, no poll.

`hits [pN] [frames] [raw] [ctrl:frames ...]` watches one character and reports every hit it
takes: damage dealt, the launch it was sent with (distance per sample, angle with 0 = right,
counter-clockwise, the way SSF2 states a hit's direction), and the knockback the engine itself
calculated on the frame the damage lands. same command on both engines:

```
scenario 10,73 60,73                   # place the pair, both neutral
dmg p1 0
hits p1 40 down:8 down+attack:3        # p0's input timeline plays INSIDE the watch
```

- the `engine knockback` line is the number to compare. the launch line is position, which is
  the hit plus hitstop drift, friction and gravity.
- SSF2 reports its knockback in its own px per frame; x0.65 is Fraymakers units (the
  `velocity_scale` a speed converts by). side by side unconverted, every move looks a third light.
- `hits` holds the command queue while it watches, so a `move` sent after it lands after the
  window. drive the attack through its input timeline, or send the `move` first when the move's
  startup is longer than the round trip.
- `hits raw` dumps every sample (damage, position, velocity, state), which is how you read the
  hitstop and the launch apart.

### the debugger overlay (a HUD that floats over the game)

`peptide overlay` is a standalone, semi-transparent HUD that floats on top of
the running game and shows the live state (current animation) plus the `SCRIPTERR:` error
stream. it's a separate process/window, not the Peptide GUI, so it works the same whether the
session was started from the CLI (`peptide session`) or the GUI. both session paths spawn it
for you and it self-exits when the engine/session dies. opt out with `--no-overlay` or
`PEPTIDE_OVERLAY=0`. on macOS and Windows it pins to its session's game window (Fraymakers or
SSF2), follows it, and stays just above it in the window order, so it drops behind whatever you
bring in front of the game; on Windows it also hides while the game is minimized. on Linux it
shows as a fixed-position HUD (the window-find there is the open piece).

it takes the mouse but never the keyboard focus, so the game keeps your input:

| to | do |
|---|---|
| move it | drag the panel (it stops at the game window's edges) |
| resize it | drag the bottom-right corner (no larger than the game window) |
| collapse it | `–` in its header: it becomes a round icon showing the error count. click the icon to reopen, drag it to move |
| close it | `×` in its header |
| get it back | "Show overlay" in the GUI's connection menu, or the next session |

its place, size and collapsed state carry over to the next overlay.

it reads the session's `out.log`, so anything the engine surfaces into that log shows up: the
error half is per-engine (Fraymakers surfaces trapped script errors as `SCRIPTERR:` via the
bytecode patch; SSF2 surfaces its own through its link), the overlay just renders whatever
arrives. same ONE-vocabulary-TWO-engines seam as everything else (see AGENT_CONTEXT).

### driving + observing the GUI from code

the GUI can be driven headlessly for reproducible boot testing:

- `PEPTIDE_GUI_AUTOBOOT=<verb>` fires one boot IPC after the page loads -- `<verb>` is the part
  after `@@boot:`, e.g. `quick:mario`, `regular`, `ssf2:mario`. same as clicking that button.
- `PEPTIDE_GUI_TRACE=1` echoes every incoming IPC message and page-bound event to stderr, so a
  run can be captured + read back (pair it with `probeShot` below to see the result).
- `PEPTIDE_GUI_EVAL=<file.js>` runs that script in the main window's page once it has loaded, so
  a run from a terminal can drive the page itself (open the editor, pop a panel out, type). the
  script reports back with `window.ipc.postMessage("@@log:" + text)`, printed as `[page] text`
  (`[page:<panel>]` from a panel's own window). the page has hooks for it: `peerProbe(tag)` has
  a panel's window say what it holds, `peerDo(fn, args)` does something there as if by hand.
  `probeShot(path, then)` writes a png of the window (the page, with Live's game frame under it)
  and calls `then(ok)` once it is written. it needs no screen: a covered window or a locked screen
  shoots the same (macOS). pace a probe with `probeFrames(n, then)`, not `requestAnimationFrame`:
  a covered window keeps its frames in a run like this, but a locked screen stops them, and there
  it waits on the page's own work instead. what moves by frames (playback, springs) stands still
  while locked.
- `PEPTIDE_MENU_CHECK=1` (macOS) prints what the View menu holds and chooses one of its items.
- `PEPTIDE_NO_POLL=1` disables the per-200ms `matchStatus` poll (isolation knob when you suspect
  the host poll is perturbing a fragile match-start).

example: `PEPTIDE_GUI_TRACE=1 PEPTIDE_GUI_AUTOBOOT=quick:mario peptide gui` boots the GUI, quick-
boots mario, and traces the whole boot flow to stderr. note the freeze class some converted
chars hit on match frame 1 is NOT visible to `peptide tell`/eval (the frame loop is hung), so
confirm those visually (a screenshot), not over the socket.

### no storefront needed

the patched engine boots without Steam running: the client init's "restart through Steam" exit
and its "failed to connect" throw are disarmed, and the match comes up with the online
features inactive. that is what a test harness wants; a Steam that has logged itself out (it
shows a sign-in dialog and quits the moment a game attaches) took the whole live pipeline down
for an afternoon before this. `PEPTIDE_NEED_STEAM=1` leaves the engine as shipped.

### 3.0 surviving Fraymakers updates (the version-compatibility gate)

every Fraymakers update renumbers the engine's internal indices, so a patcher that pins
integers breaks silently. Peptide is built so a new build is a fast, self-diagnosing
turnaround. the rules (full write-up in [`docs/PEPTIDE_DESIGN.md`](docs/PEPTIDE_DESIGN.md)
"Version resilience"):

1. **resolve by name, not index** -- `find_fn`/`require_fn`, `find_type`, `find_field`. names survive a recompile; pinned integers silently point at the wrong thing.
2. **fail loudly, never fall back to a pinned index** -- a missing name aborts the patch instead of corrupting it.
3. **prefer hscript over hand-emitted bytecode** -- logic in [`commands.hsx`](commands.hsx) runs through the engine's own interpreter and is immune to index drift.
4. **avoid mid-function opcode injection** -- use the layout-robust insert helpers or hscript.

every engine symbol the patcher needs is declared once in [`src/manifest.rs`](src/manifest.rs);
**`doctor`** is the read-only preflight that resolves the whole manifest against a given engine
file and prints a pass/fail checklist. the same check runs at the top of every real patch and
**aborts before mutating anything** if a critical symbol is missing, so an incompatible build
fails loudly instead of producing broken output. in the GUI it shows in the boot modal
("Verifying engine N/N").

**version-bump loop:** run `doctor` against the new build → for each miss, find the symbol's
new name with the read-only inspection subcommands and update both `manifest.rs` and the
matching `require_*` call → repeat until clean → then the in-engine spawn-test below. (the
concrete engine symbol names and the technique for locating them are compliance-sensitive, so
keep them in local notes only; see the boundary note above.)

SSF2 has the same check for any build, from any machine: `peptide ssf2 patchcheck <SSF2.swf>`
reads the engine names, then writes the whole session patch (both boots, every hook, the built-in
injections or `--inject <ids>`) into a scratch copy and lists anything a build did not fit. it
launches nothing, so a Windows build's `SSF2.swf` is checked on a Mac. to see one run, put that
`SSF2.swf` (and its `data`, if it differs) in a copy of the Mac app and start a session with
`PEPTIDE_SSF2_APP` pointing at it: the game's code runs in the Mac's AIR the same. checked this
way: Mac 1.4.0.1, Windows 1.4.0.1 and Windows 1.3.1.2 all patch clean and play a four-fighter
match.

measuring SSF2's own cost, for finding what is worth fixing (developer switches, set when the
session starts):

| switch | what it gives |
|---|---|
| `PEPTIDE_SSF2_CPU_LEVEL=9` | the spawn's extra fighters are computer players that fight: a busy match to measure on |
| `PEPTIDE_PROFILE=Class.method,Class.*` | calls and milliseconds of those methods; `e profReport()` reads them, `e profReset()` starts over |
| `PEPTIDE_PROFILE_MEMORY=1` | the same in bytes allocated (noisy: the collector frees as it goes) |
| `PEPTIDE_PROFILE_SKIP=Class.method` | those methods do nothing: what one costs, measured by its absence |
| `PEPTIDE_SSF2_LEAN=1` | leaves out the file trace written every frame |
| `PEPTIDE_SSF2_TELEMETRY=1` | the runtime sends full telemetry (function samples, allocations) to whatever `~/.telemetry.cfg` names |

`e ftStart()` then `e ftReport()` gives each frame's time between them (mean, percentiles, worst,
how many past 33 ms) and which slow frames had a collection in them; `e filtersReport()` lists the
objects on screen that carry filters. what these found is in `docs/STATUS.md`.

### 3.1 headless content load · 4. engine symbol map

> **not in this repo (compliance).** this repo doesn't document how custom content loads into a
> headless engine, or the engine's internal **symbol map** (the named move-dispatch /
> telemetry / load functions, type/field layout, `CState` integer values, the live-character
> access path). to respect Team Fray's wishes, that material -- specific non-hscript engine
> class/function/field names and the decompilation technique -- stays out of the tracked repo.
>
> to orient without it: the engine surface the harness uses is enumerated in code. read the
> **`MANIFEST` table in `src/manifest.rs`** (grouped by subsystem, each entry annotated with
> what it's for) and the **`connect_edit`** patcher in `src/patch/connect.rs`, which consumes those
> symbols. re-resolve anything that moved on a new build with the read-only inspection
> subcommands (`doctor`, `inspect`, `fnsof`, `dis`, …), and keep deeper notes in the gitignored
> `docs/` scratch space. full pointer: [`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) "engine-side
> knowledge is not in this repo". the drive-and-read validation walk itself (`LAUNCHED → STAND
> → drive a move → read state → match-live`) runs through the `spawn` + hscript commands above
> and shows up in the validation status below.

---

## 5. in-engine validation status

stop-condition for "a converted character is validated" (sandbag as the
reference character):

| # | Criterion | sandbag | mario |
|---|---|---|---|
| 1 | **Conversion clean** -- exit 0; `conversion_log.json` triaged | **MET** | **MET** |
| 2 | **Engine boots + spawns**, no crash | **MET** -- spawn → `T:STAND` | **MET** -- spawn → INTRO → STAND, stable |
| 3 | **Every move runs** via the internal control path | **MET** (spot-checked across categories) | **MET** -- full moveset driven |
| 4 | **Animations play** (per-state `ANIM:` stream) | **MET** | **MET** |
| 5 | **Physics within tolerance** of `CharacterStats.hx` | readback live | readback live (dash_attack moves x −130→49) |

**both reference characters (sandbag, mario) drive their full movesets in-engine, verified
live.** every state produces the expected `ANIM:<STATE>` transition + `M:OK` and recovers to
`STAND`, no crash. the generic load+drive pipeline is validated broadly across the roster too;
per-character coverage lives in [`docs/STATUS.md`](docs/STATUS.md).

**a callback the source hands to a timer or an event is the function it names.** a charge
smash's `effects` is both the clip's effects array and the clip's `effects()` method; the
handed name goes to the method (its own clip's copy, `effects__DSmash_223`), and a callback
held in an instance var goes through `__cb`, which hands over the closure it holds or a
function that does nothing while the slot is empty. nothing is neutralized with a TODO.

---

## 6. pitfalls

- **stale-output trap -- verify you're debugging FRESH output.** the converter **merges into**
  whatever already exists in `characters/<id>/`; it doesn't wipe the dir first, so files from
  old converter versions (renamed-away paths, scripts with a broken
  loop, old `library/sounds/*.ogg`) silently persist. before trusting a runtime result, confirm
  the `.fra` you published came from a fresh regen (check
  `characters/<id>/library/scripts/<Pascal>/` mtimes; the dir should hold *only*
  current-converter paths). a full corpus purge once removed ~7,300 such files. *prevention
  idea:* have the converter `library/`-scope clean each char's output dir at the start of a run.
- **engine builds shift the integration target.** a new Fraymakers build can move the engine
  symbols the harness depends on, so the harness re-resolves them by name at patch time and
  fails loudly if one is missing. the how-to for re-resolving is compliance-sensitive and lives
  only in local notes, see [`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) "engine-side knowledge is not
  in this repo".
- **wedged `hl` processes.** orphaned `hl .peptide-tmp/_conn-<pid>-<port>.dat` procs from earlier boots occasionally
  wedge into uninterruptible sleep (`ps` STAT contains `U`, e.g. `UNE`); `kill -9` can't reap
  them and they only clear on a full reboot. a wedged orphan does **not** block a new engine
  from launching, so the "kill prior instance" step gets a hard ~2-second budget, then move on.
  don't loop / retry / wait it out.
- **stale `.fra` haunting -- verify the LOADED file, not just the source.** converter fixes
  silently never reach the game until every affected `.fra` is re-exported. before judging any
  in-game behavior: check `ls -la <install>/custom/*/` dates against the fix date, and grep the
  install `.fra` for a marker only the new build emits (`grep -ac <marker> <install .fra>`).
  a week-old character `.fra` once presented as a fresh animation-mapping bug ("spinning
  falls"), and a stage `.fra` raced an export twice and faked two thwomp regressions.
- **serialize session tests.** overlapping launches make the log reader match the PREVIOUS
  session's `out.log`. the discipline: kill `peptide session` AND the engine process, sleep a
  few seconds, regen + export, verify the install `.fra` marker, truncate `out.log` in the
  FOREGROUND, then launch once and wait for `LAUNCHED`.
- **silent engine-launch failure after heavy cycling.** occasionally a launch produces no
  engine process and an empty `out.log` (distinct from the harmless wedged-`U` orphans above).
  kill the session daemon, wait ~12 s, retry once; it has always come up on the second try.
- **live probing without a debugger.** the `.fra` embeds hscript SOURCE, so same-length text
  swaps byte-patched into the install `.fra` make cheap probes: rename a call (`inc()` to
  `inq()`) and the SCRIPTERR line number proves the statement runs; replace a condition with a
  padded `true` to test a branch body. for value probes, encode state in position
  (`self.setX(800 + bitmask)`) and read it through the `tree` command.
- **output is not the deliverable.** `characters/` is git-ignored, so converter output never
  shows in git. commit `src/` + docs changes, and re-derive output by re-running the converter
  (deterministic GUIDs make regen idempotent).

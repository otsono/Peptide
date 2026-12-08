# Peptide -- a modder's guide

Peptide drives a running Fraymakers from the command line: spawn a character, make it do any
move, and read back what happens. it's built for testing converted SSF2 characters, but it's
handy for any Fraymakers mod work.

> Peptide drives your *local* install over a loopback socket by booting a throwaway patched
> copy of the engine. it never touches your real install (beyond the `custom/<id>/` mod
> folder the publish step writes) and contains **no Fraymakers code, assets, bytecode, or
> strings**. the engine files, patched copy, and `.fra` packages stay on your machine. see
> [`NOTICE.md`](../NOTICE.md).

## how it works

`peptide` parses your local Fraymakers engine's bytecode, injects a small per-frame block, and
writes a patched **throwaway copy**. on launch the patched engine:

1. waits for content load (the title screen's "press any button" state),
2. dials a loopback TCP socket back to Peptide (auth handshake first), and
3. on `spawn <char> <stage> <assist>`, runs the engine's **own** offline match-start flow, so
   the match renders exactly like it would from the menus.

content ids accept short names: a bare `commandervideo` resolves against the engine's loaded
content, or pass a full `namespace::package.id`.

(the engine's internal symbol map stays out of the tracked repo at Team Fray's
request. see [`AGENT_CONTEXT.md`](../AGENT_CONTEXT.md) "engine-side knowledge is not in this
repo".)

## 30-second start

```
./tools/run.sh "spawn sandbag" 20          # boot, spawn sandbag, hold 20s
```

you'll see the engine boot, then lines like:

```
<< LAUNCHED private::sandbag.sandbag ...   (match launched)
<< ANIM:INTRO                              (animation: INTRO)
<< ANIM:STAND                              (animation: STAND)
```

`ANIM:` lines stream as the character changes state; the `(...)` gloss is plain english.
`tools/run.sh` builds the binary, patches the engine, launches it, sends the command over the link, and
cleans up after. override the install path with `FRAY_DIR=...`.

## commands -- and the hscript model

the command set is deliberately **tiny**. the real interface is **hscript**: any line Peptide
doesn't recognize as a command below runs as an hscript expression against the full Fraymakers
script API. run `./build/release/peptide help` for the live list.

| Command | What it does |
|---|---|
| `spawn <char[,…]> [stage] [assist] [--versus]` | start a 1-4 player match (loads your custom `.fra`s); comma-separate the roster (e.g. `spawn sandbag,sandbag` mirror, `spawn sandbag,mario,sandbag,mario` 4-player); 3-4 players auto-engage versus mode, `--versus` forces it for 1-2; stage/assist default to thespire / commandervideoassist |
| `eval <hscript>` | run an hscript expression and print `E:<result>`. **also the default for any unrecognized line** |
| `dmg <player> <value>` | set a player's damage percent (e.g. `dmg p1 80`) for knockback / KO-threshold testing |
| `gvar <player> <name> [value]` | read or set a value a fighter keeps by name between its moves, on either engine (a stored charge: `gvar p0 NarutoNSpecCharge 30`), so a move that carries state is measured from a known one |
| `gvar <player> __peptideHits` | which box landed each hit the fighter dealt, in order (`attackBox,attackBox2,…`), on either engine; `gvar <player> __peptideHits 0` starts it afresh. two boxes of one move that state the same numbers can only be told apart this way |
| `info` | one-shot readout of both players: `[x, state, damage, team]` for p0 and p1 |
| `reset` | reset both players to neutral with zero momentum (clean slate between tests) |
| `kill <player>` | fling a player into the bottom blast zone to force a KO (e.g. `kill p1`) for respawn / stock testing |
| `hold <control[+control…]>` | hold control inputs (e.g. `hold down+special`); feeds the engine's input→action mapping, not a synthetic keypress. *Fraymakers; SSF2 input injection is pending.* |
| `speed <1..8>` | run N engine frames per tick (1 = the engine's own rate). every measurement paces on the frame count, so a test arrives sooner and reads the same; SSF2 answers that it runs at its own rate |
| `release` | release all injected controls. *Fraymakers; SSF2 input injection is pending.* |
| `seq <controls:frames> …` | play a frame-accurate input timeline (e.g. `seq down+special:2 right:12`), one input per frame, auto-releases at the end. *Fraymakers; SSF2 input injection is pending.* |
| `load` | synchronous custom-`.fra` load probe (diagnostic; `spawn` does this itself) |
| `console` | run the engine's debug-console `help`. *Fraymakers only; SSF2 has no debug console.* |
| `exit` | cleanly shut the engine down |
| `help` | list these + the hscript model (sends nothing) |

the roster is comma-separated and accepted everywhere a character is (the `spawn` command,
`--char a,b,c,d`, and the `FRAY_ROSTER` env / config `roster` for a fast boot). 1-4 players work on
**both** Fraymakers and SSF2; each live fighter binds to `p0`/`p1`/`p2`/`p3` for driving (e.g.
`p3.getStateName()`), and `match.getCharacters().length` reports the real count on either engine.
distinct characters in one roster work (e.g. `sandbag,mario`).

mode differs by engine, and that is deliberate (each applies the subset it has):
- **Fraymakers**: 1-2 players launch in training mode (the parity-harness "fighter + dummy" path),
  3-4 auto-engage versus mode. `spawn --versus a,b` forces versus for a 1-2 player roster, and
  `PEPTIDE_FORCE_TRAINING=1` pins training for the session.
- **SSF2**: every match is a versus match (SSF2 has no separate training match mode), so `--versus`
  is parsed but a **no-op** there, and idle extra players are simply human slots that get no input.

### engine parity

one command vocabulary, two engines, through the same `DebugTarget` seam. SSF2 reaches its live
match over AVM2 reflection plus a per-frame input applicator injected into the engine's controller
read, so the same lines drive both:

| command | fraymakers | ssf2 |
|---|---|---|
| `spawn` / `eval` / `load` / `console` | yes | yes |
| `eval@<p0..p3|stage>` (run inside an entity's own script) | yes. a converted fighter or stage: that script's own interpreter, its locals and its `self`. a built-in fighter, whose script is compiled: an interpreter made for it on the spot, with `self` the same character api a scripted fighter gets, `match` live, `script` the compiled object (its state is fields: `script.beamTime.get()`), `exports` its exports; kept beside the entity, so what one line declares the next still has, and a new match gets fresh ones | yes (`self` bound to that entity; no per-script interpreter to enter) |
| `hold` / `release` / `seq` / `scenario` | yes | yes (input applicator) |
| `addCharacter` | yes (live deferred-spawn) | yes (live add into a reserved slot) |
| `tune` | yes (`tune p0 <hitboxIndex> …`) | yes (`tune p0 <moveName> …`) |
| `hits` (hit measurement) | yes (about one sample per frame) | yes (one sample covers many frames) |
| `status` (matchStatus feed) | yes | partial (not 100% yet) |

notes on the SSF2 realizations:
- `hold`/`seq` control masks are translated to SSF2's control-bit layout host-side; `scenario`'s
  setup lowers `setX`/`setY`/`setXVelocity`/`toState(CState.STAND)` to SSF2 field writes and `setState`.
- `addCharacter` adds a real, drivable fighter live. SSF2's per-match player containers are
  fixed-size at match start, so `spawn` reserves one spare slot and `addCharacter` fills it
  (drops in `sandbag`). the added fighter may bind to a different `pN` slot than expected.
- `tune` addresses by MOVE NAME on SSF2 (its attacks are move-name keyed, not a flat hitbox
  index): `tune p0 a damage=15 angle=45` mutates the `a` move's stored box. move keys are the
  raw SSF2 attack names (`a`, `a_forward_tilt`, `special`, …). it maps damage/baseKnockback/
  knockbackGrowth/angle to the SSF2 box's Damage/KBConstant/Power/Direction.
- `hits [pN] [frames] [raw]` samples damage + position and reports each hit as damage dealt plus
  the launch it gave (distance per sample, angle 0 = right, counter-clockwise). the reads are each
  engine's own (`getDamage()` + `X`/`Y` on SSF2), so the record compared is the same one. SSF2's
  reflection round trips make a sample cover many frames, so its launch is per sample, not per
  frame; damage totals are unaffected because damage persists.
- the link reports engine-side errors as `ERR:<exception>` (e.g. an unknown move name) instead
  of timing out silently.

everything else is hscript. the engine already exposes the entire Fraymakers script API
(`CState`, `HitboxStats`, `Assist`, `MatchModifier`, `Announcer`, …) plus live character
access, so you write the script directly:

```
match.getCharacters()[0].getStateName()                  # current state
match.getCharacters()[0].toState(CState.SPECIAL_NEUTRAL) # drive a move
match.getCharacters()[0].damage._damage                  # read damage %
match.getCharacters()[0].body.x                          # read position
log("hi")                                                # write to the in-game console
```

the helpers that wrap the live match/character context (which a non-entity script can't
reach) live in [`commands.hsx`](../commands.hsx): `match.getCharacters()`, `matchStatus()`,
`log()`. the host-side command vocabulary lives in
[`src/interpreter.rs`](../src/interpreter.rs); see
[`PEPTIDE_DESIGN.md`](PEPTIDE_DESIGN.md) for how the layers fit.

## driving a sequence (one engine session)

a match doesn't survive a reboot, so to drive several commands against the *same* match use
`tools/runseq.sh <gap_seconds> "cmd1" "cmd2" …`. it boots once, fires the first command at
engine-ready, paces the rest by `gap_seconds`, and shuts down cleanly at the end:

```
./tools/runseq.sh 3 "spawn mario" \
  "match.getCharacters()[0].getStateName()" \
  "match.getCharacters()[0].toState(CState.SPECIAL_NEUTRAL)" \
  "match.getCharacters()[0].body.x"
```

## the iteration loop (converted character → fix → re-test)

when a converted character misbehaves:

```
# 1. regenerate from the converter
./build/release/peptide convert ../ssf2-ssfs/<id>.ssf

# 2. publish a FRESH .fra  (ALWAYS -- an old .fra silently lingers and lies)
./build/release/peptide pack \
  --project "$PWD/characters/<id>/<id>.fraytools"

# 3. drive it and observe
FRAY_CHAR=<id> ./tools/runseq.sh 3 "spawn <id>" \
  "match.getCharacters()[0].toState(CState.JAB)" \
  "match.getCharacters()[0].toState(CState.SPECIAL_NEUTRAL)" \
  "match.getCharacters()[0].body.x"
```

**the #1 gotcha:** the published `.fra` in `custom/<id>/` only gets rebuilt by the publish
step (`peptide pack`), not the converter. skip step 2 and you're testing stale output!

## identifying SSF2 assets (`peptide ssf2 identify`)

SSF2 ships its content as numbered `DATn.ssf` archives (characters, stages, items, ui, audio)
with no type field. to find what a `.ssf` actually is without converting it:

```
# classify one file, or scan a whole dir (e.g. the SSF2 install's data folder)
./build/release/peptide ssf2 identify <dir|file> [--kind character|stage|other]

# copy the stages out (renamed to <id>.ssf) for iteration
./build/release/peptide ssf2 identify "<SSF2.app>/Contents/Resources/data" \
  --kind stage --copy-stages ../ssf2-ssfs/stages
```

it prints `file / id / kind / detail` per `.ssf`: **character** (declares a `characters[]`
roster), **stage** (carries the boundary instances `deathBoundary`/`camBoundary`/`smashBallBoundary`),
or **other** (audio `bgm_*`, items, ui). this is the front end for stage porting -- it locates a
stage's source DAT (e.g. battlefield = `DAT328.ssf`).

## batch-testing, recipes, and regression checks

- **`tools/tests/batch_spawn_test.sh <id> …`** regenerates, packs, and spawn-drives each
  character, recording PASS/FAIL (PASS = launched + reached STAND + moves dispatched + no
  crash). pass `FRAY_PORT=<n>` / `BATCH_RESULTS=<file>` to avoid collisions across concurrent
  runs.
- **`tools/recipe.sh <file>`** runs a *recipe*: a text file of friendly commands (plus
  `#!char`/`#!stage`/`#!gap` directives) driven into one session. reusable and shareable.
- **`tools/tests/ab_compare.sh <char> <recipe> --save`** captures a character's behavioral
  signature (anim states + move acks + resting position, timing noise normalized out) as a
  golden; re-running without `--save` diffs against it and exits non-zero on drift.

## parity verification (does it behave like SSF2?)

`DUMP_PARITY=1 ./build/release/peptide convert ../ssf2-ssfs/<id>.ssf` dumps the raw SSF2
hitbox values; `tools/tests/parity_check.py <id>` diffs them against the generated
`HitboxStats.hx` (damage/angle/knockback/hit-freeze) and reports hitbox frame-coverage. for
move *momentum*, drive the move and sample `match.getCharacters()[0].body` / velocity over
successive frames (use `seq` for frame-accurate input). see [`STATUS.md`](STATUS.md).

## the console UI (recommended for interactive use)

```
./build/release/peptide        # boots Fraymakers + opens the console
```

`peptide` patches a throwaway copy of the engine, boots it, and opens a full-screen console
(ratatui). override the install path with `FRAY_DIR` if Steam isn't in the default location.
type a command, press Enter, replies stream into the color-coded scrollback:

- **Tab** -- command palette
- **↑ / ↓** -- command history
- **PgUp / PgDn** -- scroll the output
- **F1** -- help panel
- **Esc / Ctrl+C** -- quit (shuts the engine down cleanly)

everything from the CLI works here, including raw hscript. errors never crash the engine, they
just show up red in the scrollback and in `Engine.log`. use `tools/run.sh` / `tools/runseq.sh`
for scripted runs, the console for poking around.

## match settings (`match_settings.conf`)

headless matches default to **999 lives, no timer**. tune that without touching Rust by
editing [`match_settings.conf`](../match_settings.conf):

```
lives = 999   # stock count per player
time  = 0     # match timer in seconds (0 = unlimited)
```

it's read at patch time, so an edit takes effect next run with no rebuild. resolution order:
`$PEPTIDE_MATCH_SETTINGS` → `match_settings.conf` next to the binary → the repo's copy →
`./match_settings.conf` → the built-in default.

## see also

- [`PEPTIDE_DESIGN.md`](PEPTIDE_DESIGN.md) -- layering, version-resilience, roadmap.
- [`TESTING.md`](../TESTING.md) -- validation harnesses + iteration loop.
- [`STATUS.md`](STATUS.md) -- parity / character status.

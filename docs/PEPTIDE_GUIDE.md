# Peptide -- user guide

Peptide is a desktop app for Fraymakers modding with a command line beside it. this guide covers
the app in brief, then the command line: spawn a character, make it do any move, and read back
what happens.

> Peptide drives your *local* install over a loopback socket by booting a throwaway copy of
> the engine. it never touches your real install (beyond the `custom/<id>/` mod folder the
> publish step writes) and contains **no Fraymakers code, assets, bytecode, or strings**. the
> engine files, the throwaway copy, and `.fra` packages stay on your machine. see
> [`NOTICE.md`](../NOTICE.md).

## the app

run `peptide` with no arguments (or open the app). the first run walks you through Setup
(where your games are installed). either game, or both, can be left out.
on Windows, Graphics under the Fraymakers folder picks which of the game's two builds Peptide runs:
SDL (the default) or DirectX. it shows once the folder has both, and counts from the next launch.

- **home screen**: Open Project… (any `.fraytools` project, or a `.ssf`/`.swf`, opened as a
  project kept in SSF2's code), New Project… (from an official Fraymakers template), Convert
  SSF2 → FM (convert a `.ssf` into a Fraymakers project).
- **the editor**: animations, layers, keyframes, collision boxes, palettes and scripts, with
  api completion and error checks in the code editor.
  right-click animations to cut, copy or paste them into another entity, or to copy them to a new one
  (shift or ⌘/Ctrl-click picks several). their hitbox and animation stats go with them where the other
  entity has stats scripts. a new one is art alone, so they stay behind. frame scripts come as they
  are, so check any that call their old entity's code. in an SSF2 project animations can only be
  copied into the fighter.
- **Live**: plays the animation you're editing in the running game, next to the draft view.
  the loop plays the animation that was open when you pressed Live, named beside the loop button.
  the console says which of your changes the game is playing without.
  the game it started closes when you leave the editor, or after ten minutes out of Live.
- **Export / Publish**: Export (⌘/Ctrl+E) builds the project's `.fra` into the game's custom
  folder and the project's publish folders, asking first about one outside the project and the
  game. Quick Export (Ctrl+Enter, Control on a mac too) goes to every folder without asking.
  in an SSF2 project each publish folder says which file it gets: DAT, SSF or SWF (Project Settings).
  Publish… in the status menu does the same as Export for any project and launches it.

everything below is the command line.

## how it works

`peptide` boots a throwaway copy of your local Fraymakers set up to talk back to it. once
running, the engine:

1. waits for content load (the title screen's "press any button" state),
2. dials a loopback TCP socket back to Peptide (auth handshake first), and
3. on `spawn <char> <stage> <assist>`, starts an offline match the same way the menus do, so
   it renders exactly like a match started from the menus.

content ids accept short names: a bare `commandervideo` resolves against the engine's loaded
content, or pass a full `namespace::package.id`.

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
`tools/run.sh` builds the binary, prepares the engine copy, launches it, sends the command over
the link, and cleans up after. override the install path with `FRAY_DIR=...`.

## commands -- and the hscript model

the command set is deliberately **small**. the real interface is **hscript**: any line Peptide
doesn't recognize as a command below runs as an hscript expression against the full Fraymakers
script API. run `peptide help` for the live list (it also lists every CLI mode).

| command [aliases] | what it does |
|---|---|
| `startMatch` [`spawn`, `start`, `launch`, `s`] `<char[,…]> [stage] [assist] [--versus]` | start a 1-4 player match (loads custom content if needed). comma-separate the roster (`spawn sandbag,mario`); 3-4 players auto-engage versus, `--versus` forces it for 1-2. stage/assist default to thespire / commandervideoassist; the assist can be one per player (`a1,a2`) |
| `eval` [`e`] `<hscript>` | run hscript and print `E:<result>`. **also the default for any unrecognized line** |
| `eval@` [`e@`] `<p0..p3\|stage> <hscript>` | run hscript inside one entity's own script: its locals, its `self` |
| `addCharacter` [`addchar`, `add`] | drop one more fighter into the live match, no relaunch |
| `move` [`play`] `<name> [pN]` | play a named move, whatever input reaches it. the same word on both engines |
| `hold` [`press`, `keys`, `input`] `<control[+control…]>` | hold control inputs (`hold down+special`) |
| `release` [`unpress`] | release all held controls |
| `seq` [`inputs`] `<controls:frames> …` | a frame-accurate input timeline (`seq down+special:2 right:12`), auto-releases at the end |
| `scenario` [`scene`, `replay`] `<p0 x,y[,vx,vy]> <p1 x,y[,vx,vy]> [ctrl:frames…]` | place both players, reset them to STAND, play a timeline on p0. re-run to replay |
| `speed` [`turbo`, `rate`] `<1..8>` | run N engine frames per tick. measurements pace on the frame count, so a test arrives sooner and reads the same |
| `tick` [`after`] `<frames>` | wait N engine frames on the engine's own clock (`TICK:N frames`). the pacing primitive |
| `clock` [`frame`] | how many engine frames the session has seen (`CLOCK:N frames`) |
| `await` [`settle`, `playout`] `[pN] [budgetFrames]` | let the current animation play out; reports how it ended, frames seen, end position. default budget 240 |
| `awaitmatch` [`ready`, `awaitspawn`] `[pN] [tries]` | block until a character is readable (the match is really up). use it after `spawn` |
| `catch` [`until`] `<label> [budgetFrames]` | run forward and report the first frame the fighter reaches animation `<label>` |
| `record` [`rec`] `[off]` | arm the per-frame recorder and clear its buffer |
| `trace` [`frames`] `[raw [all]]` | read back the recorded frames and stop recording (`raw`: one line per frame with position) |
| `hits` [`hitwatch`] `[pN] [frames] [raw] [ctrl:frames…]` | measure each hit taken: damage, knockback speed and angle |
| `tune` [`movestat`] `<player> <hitbox\|move> <stat>=<value> …` | hot-reload a move's hitbox stats into the running match |
| `dmg` [`damage`, `percent`] `<player> <value>` | set a player's damage percent (`dmg p1 80`) |
| `gvar` [`globalvar`] `<player> <name> [value]` | read or set a value a fighter keeps by name between moves; `gvar pN __peptideHits` lists which box landed each hit |
| `info` [`status`, `players`] | one-shot readout of the players: x, state, damage, team |
| `reset` [`neutral`] | every player to neutral STAND, zero momentum |
| `kill` [`ko`, `blast`] `<player>` | force a KO through the bottom blast zone |
| `cam` [`camera`] `[stage\|free\|normal\|p1\|<x> <y>] [zoom]` | report or drive the camera, the same on both engines. `p1` (to `p4`) keeps that fighter in the middle with no easing (needs `--hooks`) |
| `shot` [`screenshot`, `png`] `[path]` | screenshot the live frame to a PNG (the whole display, not the camera view) |
| `tree` [`dump`] `[depth]` | dump the live object tree (name/class/position/size/frame per node). default depth 6 |
| `load` [`l`] | custom-`.fra` load probe (diagnostic; `spawn` does this itself) |
| `console` [`c`] | run the engine's debug-console `help`. *Fraymakers only* |
| `exit` [`quit`, `stop`, `x`] | cleanly shut the engine down |
| `help` [`h`, `?`] | list the commands, the hscript model and the CLI modes (sends nothing) |

controls for `hold` / `seq`: `up` `down` `left` `right` `attack` `special` `jump` `shield` `grab` `taunt` `dash` `shorthop` `strong`. a smash is `right+strong` (held with `attack` to charge: `hold right+strong+attack`); `right+attack` is a tilt on Fraymakers, which reads a smash off a flicked stick, and `strong` is `attack` on SSF2.

the roster is comma-separated and accepted everywhere a character is (the `spawn` command,
`--char a,b,c,d`, and the `FRAY_ROSTER` env / config `roster` for a fast boot). 1-4 players work on
**both** Fraymakers and SSF2; each live fighter binds to `p0`/`p1`/`p2`/`p3` for driving (e.g.
`p3.getStateName()`), and `match.getCharacters().length` reports the real count on either engine.

mode differs by engine, and that is deliberate (each applies the subset it has):
- **Fraymakers**: 1-2 players launch in training mode (the parity-harness "fighter + dummy" path),
  3-4 auto-engage versus mode. `spawn --versus a,b` forces versus for a 1-2 player roster, and
  `PEPTIDE_FORCE_TRAINING=1` pins training for the session.
- **SSF2**: every match is a versus match (SSF2 has no separate training match mode), so `--versus`
  is parsed but a **no-op** there, and idle extra players are simply human slots that get no input.

### engine parity

one command vocabulary, two engines, through the same `DebugTarget` seam, so the same lines
drive both:

| command | fraymakers | ssf2 |
|---|---|---|
| `spawn` / `eval` / `load` / `console` | yes | yes |
| `eval@<p0..p3\|stage>` | yes. a scripted entity: its own interpreter, locals and `self`. a built-in fighter: an interpreter made for it on the spot, with `self` the character api, `match` live and `script` its compiled object; kept beside the entity, so what one line declares the next still has | yes (`self` bound to that entity) |
| `hold` / `release` / `seq` / `scenario` | yes | yes |
| `addCharacter` | yes | yes (into a slot `spawn` reserves) |
| `tune` | yes (`tune p0 <hitboxIndex> …`) | yes (`tune p0 <moveName> …`) |
| `hits` (hit measurement) | yes (about one sample per frame) | yes (one sample covers many frames) |
| `matchStatus()` feed (the app's match panel) | yes | partial |

notes on SSF2:
- `addCharacter` adds a real, drivable fighter live. SSF2 fixes its player count at match
  start, so `spawn` reserves one spare slot and `addCharacter` fills it (drops in `sandbag`).
  the added fighter may bind to a different `pN` slot than expected.
- `tune` addresses by MOVE NAME on SSF2 (its attacks are keyed by move, not a flat hitbox
  index): `tune p0 a damage=15 angle=45` changes the `a` move's box. move keys are the raw
  SSF2 attack names (`a`, `a_forward_tilt`, `special`, …); damage, baseKnockback,
  knockbackGrowth and angle map onto that box's equivalents.
- `hits [pN] [frames] [raw]` samples damage + position and reports each hit as damage dealt plus
  the launch it gave (distance per sample, angle 0 = right, counter-clockwise). each engine is
  read through its own damage and position, so the record compared is the same one. an SSF2
  sample covers many frames, so its launch is per sample, not per frame; damage totals are
  unaffected because damage persists.
- the link reports engine-side errors as `ERR:<exception>` (e.g. an unknown move name) instead
  of timing out silently.

everything else is hscript. the full Fraymakers script API (`CState`, `HitboxStats`, `Assist`,
`MatchModifier`, `Announcer`, …) plus live character access is in scope, so you write the
script directly:

```
match.getCharacters()[0].getStateName()                  # current state
match.getCharacters()[0].toState(CState.SPECIAL_NEUTRAL) # drive a move
match.getCharacters()[0].getDamage()                     # read damage %
match.getCharacters()[0].getX()                          # read position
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
engine-ready and shuts down cleanly at the end. pass a gap of `0` and pace on the engine
instead: `awaitmatch` after `spawn`, `await` after a move, and the next line waits for them:

```
./tools/runseq.sh 0 "spawn mario" awaitmatch \
  "match.getCharacters()[0].getStateName()" \
  "match.getCharacters()[0].toState(CState.SPECIAL_NEUTRAL)" await \
  "match.getCharacters()[0].getX()"
```

for frame counts (`tick N`, `catch`, `record`/`trace`), hold the engine with `peptide session`
and send lines with `peptide tell "<command>"`; there every command waits on the engine's own
frames.

## the iteration loop (converted character → fix → re-test)

when a converted character misbehaves:

```
# 1. regenerate from the converter
./build/release/peptide convert ../ssf2-ssfs/<id>.ssf

# 2. publish a FRESH .fra  (ALWAYS -- an old .fra silently lingers and lies)
./build/release/peptide pack \
  --project "$PWD/characters/<id>/<id>.fraytools"

# 3. drive it and observe
FRAY_CHAR=<id> ./tools/runseq.sh 0 "spawn <id>" awaitmatch \
  "match.getCharacters()[0].toState(CState.JAB)" await \
  "match.getCharacters()[0].toState(CState.SPECIAL_NEUTRAL)" await \
  "match.getCharacters()[0].getX()"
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
roster), **stage** (carries the stage's death, camera and smash-ball boundaries),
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
move *momentum*, drive the move and `record` / `trace raw` its frames (use `seq` for
frame-accurate input). see [`STATUS.md`](STATUS.md).

## the console TUI (for terminal debugging)

```
./build/release/peptide        # launches the desktop app
./build/release/peptide tui    # boots Fraymakers + opens the terminal console
```

`peptide tui` prepares a throwaway copy of the engine, boots it, and opens a full-screen console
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

it's read when the engine copy is prepared, so an edit takes effect next run with no rebuild. resolution order:
`$PEPTIDE_MATCH_SETTINGS` → `match_settings.conf` next to the binary → the repo's copy →
`./match_settings.conf` → the built-in default.

## see also

- [`PEPTIDE_DESIGN.md`](PEPTIDE_DESIGN.md) -- layering, version-resilience, roadmap.
- [`TESTING.md`](../TESTING.md) -- validation harnesses + iteration loop.
- [`STATUS.md`](STATUS.md) -- parity / character status.

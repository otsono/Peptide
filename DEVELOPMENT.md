# Peptide -- converter developer guide

> **Audience:** a developer or AI agent picking up this project cold.
> this doc covers what the project is, how to build and run it, how the
> conversion pipeline is wired together, what every module does, what works,
> what's unfinished, and what to do next.
>
> **companion docs (all top-level):**
> - [`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) -- the authoritative *format* reference
>   (SSF2 `.ssf`/SWF internals and the Fraymakers `.entity` JSON schema). read it
>   alongside this file.
> - [`README.md`](README.md) -- short user-facing summary.
> - [`TESTING.md`](TESTING.md) -- the live-engine harness, publishing with
>   `peptide pack`, the end-to-end iteration loop, and in-engine
>   validation status.
> - [`CONTRIBUTING.md`](CONTRIBUTING.md) -- hot-file → doc-section map + the
>   per-change checklist.
> - known issues and prioritized next steps live in
>   [`docs/STATUS.md`](docs/STATUS.md) -- the single home for converter status and
>   TODOs ("what should I fix next" work).

---

## table of contents

1. [what this project is](#1-what-this-project-is)
2. [repository layout](#2-repository-layout)
3. [setup, build & run](#3-setup-build--run)
4. [the conversion pipeline](#4-the-conversion-pipeline)
5. [module-by-module reference](#5-module-by-module-reference)
6. [mapping files (`mappings/`)](#6-mapping-files-mappings)
7. [30 → 60 fps doubling](#7-30--60-fps-doubling)
8. [input format: SSF2 `.ssf`](#8-input-format-ssf2-ssf)
9. [output format: Fraymakers character package](#9-output-format-fraymakers-character-package)
10. [current status -- what works](#10-current-status--what-works)
11. [tips for the next agent](#11-tips-for-the-next-agent)

---

## 1. what this project is

**Peptide** is a Fraymakers modding toolkit: one app and one binary (Rust) with three jobs.
- **convert** -- turn a Super Smash Flash 2 (SSF2) character `.ssf` into a complete
  Fraymakers character package (sprites, animations, collision boxes,
  costumes, sounds, projectiles, effects, menu art, decompiled logic).
- **test live** -- boot Fraymakers and drive a real match (spawn, run moves, read state, eval
  hscript) to validate a conversion in the engine. see [`TESTING.md`](TESTING.md) and
  [`docs/PEPTIDE_GUIDE.md`](docs/PEPTIDE_GUIDE.md).
- **publish** -- build a project's `.fra` itself (`peptide pack`, the editor's Publish).

this doc is the developer guide for the **converter** side. both SSF2 and Fraymakers are indie
platform-fighting games: SSF2 ships its characters as Flash content; Fraymakers characters are
a project: a directory of JSON + Haxe + PNG assets. feed the converter an SSF2 `.ssf` file and
it writes a complete Fraymakers character folder.

it converts, per character:

| SSF2 source | → | Fraymakers output |
|---|---|---|
| Bitmap sprites (one per animation frame) | → | `library/sprites/*.png` + `.meta` sidecars |
| Per-frame collision boxes (hitboxes, hurtboxes, grab/ledge/reflect/absorb/touch boxes…) | → | `COLLISION_BOX` / `COLLISION_BODY` / `POINT` layers in the character entity (`<Pascal>.entity`) |
| Animation timelines | → | `animations` / `layers` / `keyframes` in the character entity |
| AS3 character logic and frame scripts (ABC bytecode) | → | `Script.hx`, written as plain Fraymakers code (`emit::fighter`, §5.3); a frame's code goes on its `FRAME_SCRIPT` keyframe |
| Character stats (weight, gravity, speeds…) | → | `CharacterStats.hx` (data-driven via `mappings/character/stats.jsonc`) |
| Attack / hitbox data | → | `HitboxStats.hx` (data-driven via `mappings/character/hitbox_stats.jsonc`) |
| Animation flags | → | `AnimationStats.hx` |
| Costume palettes (`misc.ssf`) | → | `costumes.palettes` + entity `paletteMap` |
| Sounds | → | `library/audio/*.wav` + per-sound `.wav.meta` content entries |
| Projectiles | → | `library/entities/<name>.entity` + `library/scripts/Projectile/<Pascal>*.hx` |
| Effects (VFX) | → | `library/entities/<effect>.entity` (one per effect; no scripts/stats); referenced from `Script.hx` via `match.createVfx(…)` |
| Menu / portrait head sprite | → | `Menu.entity` (full / css / icon / hud variants; `<Pascal>_Menu.entity` in multi-char projects) |

the conversion is **fully automatic and deterministic** -- every GUID in the
output is derived (UUID v5) from the character id + a context string, so
re-running on the same input reproduces byte-identical GUIDs.

**scope note:** the converter is a *data* converter, it doesn't run SSF2 or Fraymakers (that's
Peptide's live-engine harness side, see [`TESTING.md`](TESTING.md)). translated logic lands in
`.hx` files a human must still review: many lines are emitted with `/*TODO*/` markers or as
`// [SSF2-only: NAME] …` comments where there's no equivalent. the per-run SSF2-only calls are
logged to `conversion_log.json`.

---

## 2. repository layout

```
peptide/  (repo root, Cargo workspace; the `peptide` binary is the product)
├── Cargo.toml                Workspace + the `peptide` package
├── Cargo.lock
├── README.md                 Short user-facing readme
├── AGENT_CONTEXT.md          Authoritative SSF2 / Fraymakers FORMAT reference
├── DEVELOPMENT.md            ← this file (the converter library internals)
├── CONTRIBUTING.md           Hot-file → doc-section map + per-change checklist
├── TESTING.md                Validation harnesses + validation status
├── LICENSE                   Apache License 2.0
├── NOTICE                    Peptide's attribution notice (carry on redistribution; Apache 4d)
├── NOTICE.md                 Dependency attribution (Ruffle swf crate, etc.)
├── .gitignore                Ignores *.ssf, *.swf, /build, characters/ media, engine artifacts
│
├── src/                       Peptide: engine harness, webview UI, bytecode patcher
│   ├── main.rs                CLI dispatch (gui/tui/convert/pack/patcher) + allocator
│   ├── patch/                 the bytecode patcher: lookups + doctor, connect_edit, the inject_* parts, rollback
│   ├── convert.rs             `peptide convert` adapter → ssf2_converter::run_conversion
│   ├── config.rs              persisted config + env-override resolvers
│   ├── platform.rs            Fraymakers/SSF2 path discovery + publish-folder editing
│   ├── gui/                   webview glue (wry/tao): screen router, IPC, previews, boot flow
│   ├── github.rs              a project on github: sign-in, OS keychain auth, repository sync
│   ├── ui/                    the UI partials (styles, body, dock/glass, palette, editor, script editor, app)
│   ├── trail_view/            `peptide trail-view` + animation editor reader, library ops, atomic saver
│   ├── fray_api.rs            `peptide fray-api`: the published scripting api, fetched from the community reference and kept in `~/.peptide/cache`
│   ├── trail_engine.rs        the editor's Live: the open animation played for real in a game kept in the background
│   ├── trail_stage.rs         the stage Live plays on, written out as a Fraymakers project
│   ├── plugins.rs             the plugins built into peptide (`plugins/`), and putting the trail into an SSF2 package as it is published
│   ├── trail_textures.rs      images as trail textures: sized, cut into slices, and the entity that holds them
│   ├── trail_update.rs        a project's older copy of the trail brought up to the version built in, as the editor opens it
│   ├── ui.rs / engine_link.rs ratatui TUI + headless TCP runtime + the launcher
│   ├── manifest.rs            engine-symbol dependency table (doctor preflight)
│   ├── places.rs              where a project may read and write on this computer (see below)
│   ├── pack.rs                `peptide pack`: reads a project's library, crates/fra-pack builds the .fra
│   ├── project_check.rs       `peptide check`: what would stop the game loading a project (manifest ids, `.meta`, entities), by file and line
│   └── asm.rs / interpreter.rs  opcode helpers + the friendly-command vocabulary
│
├── crates/ssf2-converter/     The SSF2 → Fraymakers converter, as a library crate
│   ├── Cargo.toml             package `ssf2_converter` (lib; dev bins gated by `dev-tools`)
│   ├── src/
│   │   ├── lib.rs             pub mod declarations + run_conversion re-export
│   │   ├── convert.rs         run_conversion(ConvertOptions): the in-process entry point
│   │   ├── ssf.rs             .ssf → raw SWF decompression
│   │   ├── swf_parser.rs      SWF tag parsing (thin wrapper over the Ruffle `swf` crate)
│   │   ├── swf_timeline.rs    display list frame by frame: the ONE reader, shared by the
│   │   │                      character and stage paths (matrix, ratio, blend, alpha, visibility)
│   │   ├── nest.rs            what a clip placed in a clip shows, at any depth: its age and its
│   │   │                      own frame scripts (the converter and the editor's drawing share it)
│   │   ├── abc_parser.rs      AVM2/ABC bytecode parser + semantic extractors (~2650 LOC)
│   │   ├── decompiler.rs      ABC bytecode → Haxe-ish source, or ActionScript (`as_is`)
│   │   ├── as3_source.rs      a package's classes written out whole as ActionScript
│   │   ├── model/             the source model and its decompiler (see §5.3)
│   │   ├── compile/           the native writer: the model's trees as Fraymakers code (see §5.3)
│   │   ├── emit/              each object's script, filled into its skeleton (see §5.3)
│   │   ├── extractor.rs       Bridges abc_parser output into CharacterData
│   │   ├── anim_splitter.rs   Splits multi-move SSF2 sprites into FM animations
│   │   ├── sprite_parser.rs   Per-frame collision-box geometry from SWF timelines
│   │   ├── image_extractor.rs PNG extraction, placement, skew baking, projectile/effect/head
│   │   ├── vector_raster.rs   Rasterizes vector-shape sprites (shape-only heads/effects)
│   │   ├── morph.rs           Morphing shapes: `read` parses a package with a still shape for each state its clips show
│   │   ├── sound_extractor.rs Audio extraction (Nellymoser / MP3 / ADPCM → WAV, music → Ogg)
│   │   ├── palette_gen.rs      Costume palette generation
│   │   ├── api_mappings.rs     Decompiled-Haxe rewriter pipeline (JSONC-driven, ~2530 LOC)
│   │   ├── mappings.rs         JSONC loader + OnceLock-cached accessors for mappings/*.jsonc
│   │   ├── entity_gen.rs       Fraymakers .entity JSON builder (~2300 LOC)
│   │   ├── entity_compact.rs   post-pass on every finished entity: share identical symbols,
│   │   │                       empty out invisible ones, fold runs of identical keyframes
│   │   ├── haxe_gen.rs         Top-level output orchestrator: writes the whole package
│   │   ├── fraytools_project.rs  Emits the `<name>.fraytools` project file
│   │   ├── package_code.rs    adds compiled code and pictures to an SSF2 package, and a call to it from a class's method
│   │   ├── entity_transform.rs  Shared `.entity` transform/coordinate helpers
│   │   ├── project.rs         Shared project / manifest structs
│   │   ├── uuid_gen.rs         Deterministic UUID v5 generation
│   │   └── bin/               ~30 diagnostic binaries (dump_*/check_*/probe_*/find_*/audit_*; gated: --features dev-tools)
│   ├── mappings/              ← editable runtime config (JSONC), baked in via include_str!
│   │   ├── commands.jsonc      universal SSF2 → FM API command conversions
│   │   └── character/          animations.jsonc / stats.jsonc / hitbox_stats.jsonc
│   └── tests/suite/           integration tests, one program (as every crate's are)
│
├── crates/test-content/       made-up SSF2 packages for the tests, written by as3c and `package_build`
│
├── crates/as3-parser/         the ActionScript 3 parser (hydroper/as3parser, vendored so it builds on stable rust)
├── crates/as3c/               the AS3 compiler, a library and a command (`crates/as3c/README.md`): source to an ABC block
│                              a package can carry, or into one it already has (`src/transplant.rs`). it knows nothing of
│                              peptide: the converter reads and writes code blocks through its `abc`, `bytecode` and
│                              `tags`. its tests run what they compile on the test machine in `test_content::avm`; `cargo run --release -p as3c --example air` runs the same cases on a Mac's
│                              installed player, and `--example real` (`just real`) the checks on SSF2's own files
│
├── plugins/                   features a project takes into its library, each in two halves kept line for line:
│   └── trail/                 `fraymakers/` (hscript, taken as is) and `ssf2/` (AS3, compiled into the package
│                              as it is published). see `plugins/trail/README.md`
│
├── crates/fra-pack/           package `fra_pack`: the .fra builder, from a library in memory
│
├── tools/                     Build + engine-harness orchestration (shell + Node)
│   ├── make-app.sh             macOS: build peptide + wrap it in build/Peptide.app
│   ├── make-win.sh             Cross-compile the Windows peptide.exe into build/windows/
│   ├── run.sh / runseq.sh      Boot Fraymakers + send one / a sequence of console commands
│   ├── lib.sh / procs.py       What differs per platform, for the shell and python harnesses
│   │                          (engine binary, install folders, ending processes, following a log)
│   ├── recipe.sh               Run a shareable .recipe (commands + #!char/#!gap directives)
│   ├── rebuild-sandbag.sh      Quick: rebuild peptide + convert sandbag.ssf
│   └── tests/                  Test + parity harnesses and golden fixtures
│       ├── ab_compare.sh        Capture/diff a golden behavior signature (regression gate)
│       ├── batch_spawn_test.sh  Batch pack + in-engine spawn-test a set of characters
│       ├── parity_check.py      Static SSF2-source-vs-output hitbox-parity diff
│       ├── translation_completeness.sh  Per-character untranslated-marker dashboard
│       └── recipes/             .recipe scripts + .golden behavior signatures
├── characters/                Converter OUTPUT (`*.hx`, `*.json`, `*.entity` tracked; media ignored)
└── build/                     Cargo build output (git-ignored; target-dir → build/release/peptide)
```

**where SSF2's packages live.** the `.ssf` files are SSF2 game content
(© McLeodGaming), so they're never committed (`.gitignore` excludes `*.ssf`) -- you
bring your own. by default they're expected in a **sibling directory** of the repo:

```
<workspace>/
├── Peptide/                     ← this repo
└── ssf2-ssfs/                   ← your SSF2 .ssf files + misc.ssf
```

so from the repo root the corpus is `../ssf2-ssfs` -- the relative path the CLI
examples and `tools/rebuild-sandbag.sh` use. keeping the corpus somewhere else? point
`$SSF2_SSFS_DIR` at it (the `just` recipes honor it; the `src/bin/` diagnostics take the corpus
path as their first CLI arg).

`ssf2-ssfs/` holds the SSF2 roster (`mario.ssf`, `fox.ssf`, `link.ssf`, …) plus
**`misc.ssf`** (costume palette data). you only need the files to convert or sweep real
content: every test reads packages made up by `crates/test-content` (TESTING "the tests").

---

## 3. setup, build & run

### 3.1 prerequisites

- **Rust** (stable toolchain) -- required to build the core converter.
- sound needs nothing installed: Nellymoser, MP3 and ADPCM are decoded in-process and music is
  written as Ogg Vorbis in-process (`sound_extractor.rs`). the Vorbis encoder is C built by
  cargo, so a C compiler has to be there (it is wherever Rust already builds).
- the desktop app is the `peptide` binary itself (a system webview) -- no extra
  toolchain or OS-specific SDK. the converter is platform-agnostic.

there's **no external Rust runtime dependency** for SWF decompression, bitmap
decoding, or ABC parsing -- those all happen in-process (`src/ssf.rs`,
`src/swf_parser.rs`, `src/abc_parser.rs`, `src/decompiler.rs`).

### 3.2 build

```bash
cargo build --release
```

this produces `build/release/peptide` -- the single binary (engine harness +
in-process converter + packer). the converter is a **library**
(`crates/ssf2-converter`) with no binary of its own. the ~30 **diagnostic binaries**
live in the converter crate behind the `dev-tools` feature (see
[§5.7](#57-diagnostic-binaries-srcbin)); they're excluded from the default build.

the builds people download (`tools/make-app.sh`, `make-win.sh`, `make-linux.sh`) turn on the
`release` feature: the command line then answers only what a person making a mod uses (the
list `peptide help` prints) and the commands the app runs itself (`overlay`, `session`, the
patcher's `connect`). everything else (the patcher's inspection modes, the `trail-*` and
`ssf2` dev commands, `fray-api`, `headless`) is in every other build. a command meant for
modders goes in `RELEASE_COMMANDS` (or `RELEASE_SSF2`) and `CLI_HELP` in `src/main.rs`.

### 3.3 run the converter (CLI)

conversion is a Peptide subcommand:

```
peptide convert <FILE.ssf> [OPTIONS]

Arguments:
  <FILE>                 Path to the .ssf file to convert

Options:
  -o, --output <DIR>     Output directory            [default: ./characters]
  -n, --name <NAME>      Character-name override. For a multi-character .ssf,
                         selects only that character. Auto-detected if omitted.
      --id <ID>          What to file the project under. Defaults to the package's id,
                         or the fighter's own name as an id when it is built into
                         another fighter's slot.
      --display-name <NAME>  What the fighter goes by. Defaults to the name it declares.
      --misc-ssf <FILE>  Path to misc.ssf for costume palettes.
                         Auto-detected next to the input file if omitted.
      --game <PATH>      The installed SSF2 (app or data folder): its shared packages
                         hold the items, sounds and effects a fighter uses without
                         carrying them. Defaults to the configured SSF2 path; the
                         GUI's convert screen has the same field.
      --with <FILE>      Another SSF2 file to search first for what the fighter borrows
                         (and for the costume table). Repeat for more.
  -v, --verbose          Debug-level logging
```

the same conversion runs behind the app's **SSF2 → Fraymakers Converter** screen
and programmatically via `ssf2_converter::run_conversion(ConvertOptions)`.

costume extraction is **in-process** -- `convert.rs::extract_costumes_to_temp`
unwraps `misc.ssf` and runs `abc_parser::scan_all_costume_methods` directly,
writing a temporary JSON cache deleted after the run. there's no separate
`extract_costumes` binary anymore.

examples:

```bash
# Convert mario; costumes auto-loaded from ssf2-ssfs/misc.ssf next to it
./build/release/peptide convert ../ssf2-ssfs/mario.ssf

# Explicit output dir + explicit misc.ssf
./build/release/peptide convert ../ssf2-ssfs/fox.ssf \
    --output ./characters --misc-ssf ../ssf2-ssfs/misc.ssf
```

output for character `mario` lands in `./characters/mario/` -- a complete
Fraymakers character package (see [§9](#9-output-format-fraymakers-character-package)).

### 3.4 quick rebuild loop

`tools/rebuild-sandbag.sh` is the inner dev loop: rebuild the release binary,
re-convert `sandbag.ssf`, then print a sprite count.

```bash
./tools/rebuild-sandbag.sh
```

> **input path.** the script reads `../ssf2-ssfs/sandbag.ssf` (relative to the
> repo root), so run it from the repo root. `sandbag` is the standard smoke-test
> character (small, simple) -- keep using it for fast iteration.

### 3.5 the desktop app

the graphical app **is** `peptide` -- running the binary with no arguments opens
the system-webview window (wry/tao; WKWebView on macOS, WebView2 on Windows,
WebKitGTK on Linux). the whole UI is one page, put together from the partials in `src/ui/`. on first run a
**Setup** screen captures where Fraymakers lives and the current
character; after that a **Home** screen: the name over a wall of the projects' own art
drifting in lanes (`homeWall`, built from the cards' pictures; still under reduced motion),
the ways in (Open Project…, New Project…, Convert SSF2 → FM), then the projects as
cards, the ones opened lately first, then every project in the projects folder and beside
those. a card shows the project's
palette preview and what its manifest says it is; the app sends the cards at once and each
picture as it finds it (`@@home:list`, `home_cards`, `home_thumb`, `onHomeThumb`). the list of
projects opened lately is kept with the panels' places in `~/.peptide/ui-prefs.json`: a page
shown from its own text has no storage, so `prefGet` / `prefSet` go through the app. the
editor with no project open shows the same two ways in and the latest cards over its panels
(`trailEmptyDraw`). there is no bar across the top of the app: the window's title is the
open project's name (`appTitle`, `@@title:`), Save and Export sit in the editor's own bar,
Settings and Injections are in the app's menu (the File menu on windows and linux) and
the home screen's corner. playing the project:

- **Live** -- the editor's stage plays the open animation in the editor's own game (below), and the Console
  pane holds that game's console while it does. a line typed there is run as a session's own line is, the whole
  command vocabulary on both games, between the loop's own lines, and what the game answered is shown under it
  (`@@trail:live-ask:`, `trail_engine::live_ask`, `Link::ask`, `onTrailLine`). Watch runs a `hits` watch on the
  fighter picked: it goes in right behind the turn's move, so the move plays inside what is watched, and each hit
  taken is listed from its reply (damage, the knockback the engine set, the state). Cmd+K has Log Hits too.
  on macOS the game's own picture is shown on the stage, at the game's own
  rate: the game loads a small library (`src/frametap/`, built by its
  `build.sh` into the `frametap.dylib` kept beside it) that copies each frame the game
  presents into a surface on the graphics card, and a native layer over the page shows that
  surface (`src/game_view.rs`, `@@game:view:`). nothing of the game is patched
  for it. the library posts `peptide.frametap` as each frame is copied and Peptide wakes on it
  (`PEPTIDE_GAME_VIEW_LATENCY=1` prints how long after the game presents a frame it reaches the
  layer). on windows and linux (X11, `src/game_view_x11.rs`) Live takes the
  game's own window into Peptide's, as a child laid over that place, and gives it back as it was
  when the view goes or Peptide closes: it is still the game's window, so it takes keys as it
  always does. on windows the game is known by Peptide having started it (a program under one of
  its own sessions), whichever game it is. while it starts, each window it makes is moved off the
  screen and off the taskbar before the game shows it, so it is never a window on the desktop, and
  the page's own window is cut away where the game lies, since the page is composed over a game
  that draws in the plain way. a child always lies over the page, so while glass, a menu or a dialog lies over
  the game (`cover` in the view's `@@game:view:`) its window steps out to just under Peptide's
  at the same place and the page shows it as captured (windows: `PrintWindow` paced on the
  screen's composition; linux: the composite extension, paced on the game's own damage events),
  at `peptidelens://cover/<n>`. on macOS the game's own
  window is made see-through and click-through while the view is on (`PEPTIDE_FRAMETAP_HIDE`),
  so the game shows only inside Peptide.
  the editor's stage has a second way to show the open animation beside Draft (macOS and Windows):
  Live plays it for real in the editor's own game, over and over, the project as the editor
  has it (unsaved edits too) with the game's physics on and a second fighter stood in front to be
  hit, and the game's picture takes the stage over (`trail_engine::live_start`, the same
  view fed from that game's own file). it plays on a stage of its own (`trail_stage::write`):
  one long floor with the editor's grid as its backdrop, the two fighters coming in side by
  side and the camera kept close on them. a move the ground will not start is tried from the
  air, and one the game starts neither way is said so.
  on Windows the game's own window is laid over the stage once it is up, is hidden when the stage
  goes back to Draft, and the game is ended when Peptide closes, however it closes. Live takes only the
  window of the game it started itself, never one the player has open beside it.
  a call that changes another program's window waits for that program, so on windows nothing asks a
  game for its window without checking that it answers (`answers` in `src/game_view.rs`), its window
  is hidden before the game is held still, and it is let go on before Peptide closes.
  the editor's game is not given the mouse on windows (`EnableWindow` in `take`): a game that takes it
  pins the pointer in place and, inside another window, never lets it go. a click on the game reaches
  Peptide's own window, which tells the page (`onGameClick`), and the page passes the controls on.
  in windows' volume mixer Peptide and the games it runs are one entry, named Peptide
  (`src/gui/mixer.rs`): their sound sessions are one group, and a level given to either is given to
  both. a mixer already open as a game starts lists the game too until it is opened again. the game
  gets the level it had before back once it has ended, as Peptide closes (`mixer-levels.json` keeps
  those levels meanwhile, for a Peptide that ended without closing). Live's own volume comes on top of that one.
  on macOS the game's picture lies under the page (the page is see-through there, the window's own
  colour behind the rest), so it takes the whole stage and the stage's trays float over it. the
  trays are faint until the mouse nears them.
  a strip under the game holds what is used most: the loop on or off (off as Live opens), record, the clip's
  length with a button to clear it, the game's own collision boxes, the damage counters, how loud the game is, and a gear for the rest (what the second
  fighter does and the damage it starts at, the online rollback test, the controls).
  while Live is up every key goes to the game, Escape and the editor's own single keys included, but for
  one typed in a text field, one for an open menu or dialog, and the app's shortcuts (cmd, ctrl off a
  Mac). the first controller goes to it too, text field or not. the stage is outlined while keys are the
  game's, and the first of them (or a click on the game, which also leaves a text field) has the loop stand
  aside until its button is pressed again (`live_by_hand`, `live_hold`; the page's `liveUp`, `liveTyping`).
  record keeps a clip: how the match stands as it begins and the controls held each frame until it is
  pressed again (`Clip`, `LiveGame::mark` and `cut`). the loop then plays the clip from that moment, over and
  over, in place of the move, until it is cleared or another is recorded; a key takes over by hand, the loop button goes back
  to it. Fraymakers saves the match and puts it back; SSF2 cannot, so there the two fighters are stood where and how they were
  (on their feet or in the air, not mid-move), as Fraymakers does when a new match has begun since (`back`).
  an edit goes into the match as it plays, saved or not: the page sends its unsaved edits (`liveDraft`), a copy of the project
  gets them (`drafted`, in `live-draft` beside the test packages), that copy is packed, and the loop takes it at its next turn
  (`live_draft`, `LiveGame::take`). what a package is made of (`pack::Parts`, kept in the session's `holding`) says how much has to
  start over (`Need`):

  | changed | Fraymakers |
  |---|---|
  | a fighter's stats, boxes, timelines and pictures; what the functions of its scripts do, a function or a plain variable added or changed | nothing, taken in place (`src/live_take.hsx`) |
  | what `initialize` does itself, state made with `self.make...`, a stat added or taken out | a new match, once Restart is pressed |
  | the manifest, sounds, palettes, `.meta` files, a stage's or an assist's pictures | the game, once Restart is pressed |

  SSF2 takes box numbers in place and needs the game started again for the rest, its scripts included. nothing starts over by itself, a save
  included: a change that waits for it says Restart to Update on the game, with the button (`liveOwed`, `liveAgain`), and goes when the
  change is undone. files changed on disk while Live plays (a library command, a restore, Reload) go in the same way (`liveStale`).
  an edit the package has no place for, and what the packer warns of, is a line each in the console as Live starts and then only as
  it is new (`tell_left`, `onTrailLeft`), and the game says Partly Updated while an edit is missing. a script that cannot be read, or a stats script that does not run, is not taken, and says so.
  a function already running is given its new body, so listeners and timers go on and call the new code (`tvSame`, `tvGive`). a new match
  begun for an edit (`LiveGame::renew`) takes about a second, as the game has the package read by then: the clip goes on, or played by hand the
  two are stood where they were. a start compares the same marks, made as the package is
  packed, so it shows whatever changed since, a save made while it was starting too.
  what is held is written to the fighter at the start of every frame and kept by frame.
  the online rollback test (Live options, Fraymakers only) has nothing to do with the clip buttons: it plays the clip once, else the
  open move, else two seconds as they are, puts the match back to where that began and plays it again in one step, each frame given the
  controls it was given first, then compares the two. online style does it a few frames every few frames. it says how many
  frames and whether each fighter came out the same; a difference reads DESYNC with what differed under it
  (`live_test`, `rolled`, `LIVE_SCRIPT`). a difference is state the fighter's scripts keep that a rollback does not put
  back; the official template and a stock fighter come out the same.
  no pause or frame step: the game offers none to a match started this way. the game is held
  still while Live is not showing (Draft, Game or another screen, `trail_engine::live_pause`)
  and goes on when it shows again, but is never held while a start or the end of a loop still talks
  to it (`InUse`); keys and pads reach it while Peptide's window is in front.
  Live plays the game the project is native to (the project's notes), and only that one. a project
  native to SSF2 is built into its package and played in SSF2 on the game's own final destination with its
  art hidden and Live's grid drawn in its place (`trail_stage::grid_ssf2`), so both games look the same (a stage chosen in Testing is played as it is), with the
  loop, hand play, the second fighter and its starting damage (a kept `peptide ssf2 session`
  beside the Fraymakers one). its picture is shared the same way by a second library
  (`src/frametap/airtap.m`), with the patched copy told to draw through the graphics card. SSF2
  starts with no countdown, no entrances and only its damage counters on screen (`PEPTIDE_SSF2_AT_ONCE`, for Live alone). it
  cannot save a match and put it back, so it has no rollback test; its boxes and the second
  fighter's behaviour have no switch.
  on macOS the drawn fighter melts into the live one: the page keeps a copy of the drawing (`meltTake`), the grid is found in
  the game's first picture (`trail_stage::grid_seen`), and the copy moves to where the game's fighter stands as it fades.
  each hit is written to `hits` beside the session's log as it lands (Fraymakers by script, `LIVE_HITS`; SSF2 by its
  session, from the frame lines), and the page runs a soft wave of light over the panels for it (`onTrailHit`; off in Live
  options, under reduced motion and while the window is hidden).
  a project that declares no fighter (shared effects like SSF2's `misc`) is played by hand, in a
  match of the game's default fighter. in Fraymakers a stage project is played by hand on that
  stage, a music project by hand on Live's own stage with the track open in the editor playing
  (else the first the manifest declares, `trail_stage::write_with_music`), and an assist project
  has its assist called, full, every turn of the loop (`resolve_live_target`). SSF2 plays a stage
  project by hand on that stage, the game's own stage of the package's file name
  (`ssf2::stage_known_as`), and tests an assist or music project as it tests a project of no fighter
  (it has no assists, and a stage picks its own music). Project Settings' Testing rows set the fighter and stage
  instead (the project's notes' `test`): the fighter for a project of none, the stage for every project but a stage or music one,
  each row shown only where it applies (`projTests`).
  the loop plays the animation that was open as Live started, named beside its button. one of an entity other than the fighter's
  is not looped, and the console says so (`of_another`).
  each window keeps its own Live games, tested packages and frames: the first in `~/.peptide`, one
  open beside it in `~/.peptide/instances/<n>` (`trail_engine::instance_root`). converting a project
  kept in SSF2 code carries both over under their converted ids, leaving out any whose conversion
  isn't installed in Fraymakers (said in the conversion's warnings).
- **SSF2 publish folders** -- a folder's `id` says which file it gets (`native_project::form_of`):

  | id | file |
  | --- | --- |
  | `dat0` | the archive the game reads, under the name the linked game has for it |
  | `ssf0`, `swf0` | the movie in it, named for the project |
  | any other | not one of SSF2's |

  a Fraymakers project publishes nothing to a folder of the first three, and says so.

  FrayTools keeps only `id` and `path` of a folder, and lets the user type any id, so nothing else may
  carry it. a project that lists none exports to `export/`, as it was imported.
- **where a project may reach** -- a project can come from anyone, so `src/places.rs` decides where one may reach. what the notes keep of an
  import is a path in the project, or `{ "ssf2": "<path in the install>" }`; anything else is copied into
  `source/packages/` or `source/beside/` (both left out of github sync). read a path a project's own
  files give through `places::at`, and call `places::sealed` before the first read or write: it refuses
  links that lead out. publish folders are FrayTools' own, `../` and all, judged by where they end up:
  the project and the game's `custom` are written to, anywhere else is asked about once and the answer
  kept on this computer. quick export (`peptide pack --everywhere`) skips the question.
- **native projects** -- a project is always in the one format the editor works on; what
  differs is its code, and its notes say which game it is native to
  (`src/native_project.rs`). the notes are in the project's own files, under `com.peptide.Peptide` in
  `pluginMetadata` (the format's place for a tool's data, which FrayTools keeps through its saves):
  the project file holds what goes for the whole project, a script's `.meta` holds which class it
  is and which stats it holds. a `peptide.json` beside an older project is read, and taken into
  those files when the project is opened. `peptide import <file.ssf>` (the import screen's first choice) makes
  one native to SSF2: the structure converted the way the package has it (`ssf2_converter::kept`:
  one animation for each frame label of the fighter's own timeline, named as the label, in its
  order, a label that places no clip of its own showing the one still there, one that places a clip
  an earlier label placed first showing that clip, moved to where it is placed; nothing split, added
  or turned as a Fraymakers fighter needs), and the package kept in `source/`. its library is laid
  out as the conversion for Fraymakers lays it out: the same folders, file names, manifest and
  ids, each script a `.as` file whose `.meta` says `as3` and holding what the package itself has
  for it (the import swaps each translated script for it in place, keeping its id and guid):

  | script | holds |
  |---|---|
  | `<Fighter>/Script.as` | the fighter's own class, written out whole by `ssf2_converter::as3_source` |
  | `<Fighter>/CharacterStats.as`, `AnimationStats.as`, `HitboxStats.as` | what it declares: its stats, each attack's stats, each attack's boxes (`hitbox<n>`, `n` the box it is for) |
  | `Projectile/<Name>Script.as`, `<Name>Stats.as`, `<Name>HitboxStats.as` | the projectile's class, its declared stats and boxes |
  | `Source/<Class>.as` | every other class of the package with something to edit |
  | any other (`AiScript.as`, a projectile's `AnimationStats.as`) | a one-line comment: the package has nothing for it |

  the stats scripts are one ActionScript object each, in the package's own names and units.
  where the package states all of it outright (`said_whole`; `declared.<fighter>.whole` in
  the project's notes) they keep every value, texts and lists with the numbers, an `ItemStats.as` beside
  them for its items, and the classes that stated the same values name the script by its id in
  their place (`var local1 = heroCharacterStats;`). an attack's `attackBoxes` are its entry in
  `HitboxStats.as` and a projectile's are filed under the part of it that has them. on export a
  name is the script's value again (`said_names`, `as3c::literal::with_names`), read from the
  library and from the copy kept at import (`source/stats`), so a class is compiled only where a
  script changed. a package that works a value out in code keeps the numbers-only scripts.
  `native_project::declared_of` reads them back (through `as3c::literal`) and `declared_put`
  writes them; the project's notes say which script is which (`declared`: guids by fighter and
  projectile; `code`: the class each script holds), taken from the links the conversion notes as
  it writes each fighter's and projectile's script (`declared::links`). a project laid out the
  earlier way (classes as `Source/*.hx`, values in `library/stats/*.json`) is moved when it is
  opened or exported (`layout_ensure`), edits kept. a fighter's costumes are the ones the
  game's table files under the name its stats declare (`statsName`), so a fighter built on
  another's slot does not take that fighter's. one with none there (or no table near) keeps one
  costume, the colours its art is drawn in. it is made a Fraymakers project only by publishing its package (SSF2 export) and
  converting that (`for_fraymakers`, kept in `build/translated` and done again when the project
  changes), so an untouched one converts to exactly what `peptide convert` makes of the file.
  `pack` publishes that for Fraymakers, and the File menu's Convert to Fraymakers writes it beside
  the project as a project of its own (`convert_project`). renaming one of its animations renames
  that label in the package (`clip_write::rename_labels`, from the `labels` the import keeps in
  the project's notes), and its frame code follows it. what a conversion looked for in other packages
  and found nowhere (no costume table; a sound, projectile, effect or clip borrowed by name) comes back as
  `ConversionSummary::missing`, and the app names it and asks for the files (only names it when the
  linked game was searched too, `missing.searched_game`); the ones picked go in
  as `ConvertOptions::packages`, searched first, and a project native to SSF2 keeps them in
  the project's notes' `packages` for its conversions to Fraymakers. what the project leaves out of its
  source comes back as `ConversionSummary::left_out` (`convert::left_out`: `port_report.json`'s gaps, each once,
  with a count), which the page lists when the conversion is done. `peptide convert` makes one native to Fraymakers, its code
  translated at once, to be edited as Fraymakers scripts. Live in a project native to SSF2 plays
  in SSF2 only; one native to Fraymakers starts in Fraymakers. there SSF2 is asked for a move by
  the name it had in the package, read from the `conversion_stats.json` beside the project
  (`ssf2_label_in`), and starts it as an attack: a move it won't start (standing, a revival) says so
  in the status line, to be played by hand. both games start through `game_up`, which reuses a
  kept game where it can. on macOS the game lies under the page, which turns see-through over it
  (`holed`, on the page's root, `#screen-trail` and `#dk-root` too). a session whose game has
  exited is not kept: `pid_alive` counts a game its session has not reaped as gone.
- **SSF2 stage projects** -- a stage opened in the app keeping its code is imported as a package
  of no fighter is (its code, pictures, sounds and clips, kept and exported the same way), with the
  stage conversion's own view of it beside (`stage_view_into`: its entities, art and music, so it
  opens as a stage). the tag lists those entities with their digests. export writes what was edited of the
  stage's own into its layout (`layout_write`): each boundary, floor and point is moved with the placement that
  moves it alone, and the rest is said. the package is read again for this. the view shows four starts and four respawns; the ones the
  package lacks stand where its first start is, and one moved apart, or a start or respawn added, becomes that
  player's. any other added point is a hidden clip placed under the layer's name, of type `collision`, with its kind in
  `point`: the stage's code reads it with `getCollisionBoundary("name")`, and it comes back as the point it was.
  a project imported before the layout was kept is imported again to one side when its view is edited
  (`imported_ensure`). for Fraymakers it is translated by the stage converter (`for_fraymakers`).
- **SSF2 music** -- a package whose code registers a loop point or the song's details converts to a
  Fraymakers music project (`stage_emit::emit_music`): its track as Ogg Vorbis and a `music`
  content of it. kept in its code, it is a package of no fighter.
- **new SSF2 projects** -- New Project's SSF2 choice starts a fighter, stage or music project from
  the official Fraymakers template of that kind, written as an SSF2 package and opened as any
  package is (`src/ssf2_new.rs`). the template's code is ported by hand in `templates/ssf2/<kind>/`:
  `port.jsonc` says which template animations make each fighter frame label, the frame scripts,
  stats, attacks, projectile and menu pictures in SSF2's names and units, and the `.as` files are the
  classes it is written with. the template's costumes go in the project's palettes. the
  api layer a package is built on is read out of the installed game as the project is made. From SSF2 File starts from a package instead.
- **SSF2 export** -- a project native to SSF2 publishes as its own package: `peptide export
  --project <project.fraytools> [--out <dir>]` and the editor's Export (the costume table beside the
  package when its colours changed), `peptide ssf2 export
  <project.fraytools> [-o out.ssf]`, and SSF2 Live all go through `native_project::for_ssf2`.
  (`peptide export` on any other project is `peptide pack`.) only what differs from what the package
  declares is written, in place, by `ssf2_converter::declared_write`: every number of the block is
  swapped for a tag and the block read again as an import reads it, so each value names the one
  instruction it came from, and that instruction alone is given the new number (branches and
  handlers moved to match). the result is read back and has to match the project. it is kept in
  `build/ssf2` and made again only when the package or a script changes, so an unchanged
  project costs nothing and a changed one about 25 ms. a value the package works out from others
  (`gravity: 0.65 * 2`) is solved for: the instructions it reads are found by nudging them in
  groups, and the one it moves with is given the number that makes the value come out right. a
  stat new to the file goes in beside one of the same block, its object built one entry longer.
  both are read back like the rest. the project's own
  ActionScript (`.as` files anywhere under `library/scripts`, the stats scripts and the one-line notes aside; a script anywhere else is said) is compiled in by `as3c::into_package`:
  a class the package has takes the members a file states (a method in place of its own, keeping
  its signature; a constant field's value; anything new added) and keeps the rest, its constructor
  too unless the file states one. so a file holds only what it changes. a new `override` takes
  the signature of what it overrides; a member a class under it already has (not as an override)
  is refused, as the game would refuse it. a file's static fields and loose code run after the
  class's own static initializer (`as3c::bytecode::run_after`). a class the package hasn't is
  added. the classes the
  import wrote (the fighter's `Script.as`, the projectiles', `library/scripts/Source`) count too: the
  import keeps each as it wrote it (`source/classes`), and an edited one is cut to the members
  that read differently (`as3c::changed_members`), so an untouched class leaves the package as it
  came. where two classes' names differ only by capitals, which most disks take as one name, the later one's script and copy are
  numbered (`name-2.as`), and its text still declares the class by its own name. `transplant*.rs` in `crates/as3c/tests/suite/` hold this to made-up packages. this runs before the plugins, so they start from the code as edited.
- **SSF2 frame rate** -- a project native to SSF2 is one editor frame to each package frame: the
  conversion's keyframes (two to a source frame) are halved on import (`native_frames::at_package_rate`,
  a keyframe that would come to nothing taking a frame from the one before) and the tag says
  `"fps": 30` (`PACKAGE_FPS`), which the editor plays at (`fps_of`, `TRAIL.fps`), as do the project's
  home screen card and a GIF's frames when one is imported. a tag without `fps` is 60 a second, each
  package frame two editor frames.
- **SSF2 frame scripts** -- each animation of a project native to SSF2 shows a clip of its package,
  and its frame script layer holds that clip's own frame code, in ActionScript (the layer's
  `language` is `as3`). the import records which clip and which of its frames each animation frame
  is (`ssf2_converter::frame_map`, kept as `frameScripts` in the project's notes) and puts each frame's
  method body on its keyframe (`native_frames::put`); a project imported before that gets it the
  first time it opens (`frame_scripts_ensure`). publishing compares every frame's code with the
  clip's and compiles in only what changed (`native_frames::sources`): a changed body replaces
  that frame's method, a frame that gains or loses code restates the constructor's frame list. an
  untouched project publishes byte for byte as it came. the editor checks a frame's ActionScript
  by compiling it into its clip the same way (`native_frames::check`, `@@trail:as3check`) and
  completes from the package's own classes (`native_frames::api_table`), `self` and the clip's
  fields typed as the clip declares them. the script helpers, the sound drop and the sounds rows
  read and write the calls the package's own frame code makes (`SHS` entries with `lang: "as3"`); a projectile named the package's way finds its entity by `contentNames`. the
  package's numbers are its art's own units (a fighter there is drawn at 1), so its handles sit where
  the game puts things: a fired projectile's x already turns with the fighter, an effect's does not.
- **SSF2 boxes** -- a project native to SSF2 keeps, from its import, every box layer as it was made
  and, for each of its frames, the clip frame it shows and the placement of its box there: the clip,
  the depth, the shape, its matrix, where the clip is placed and the animation's shift
  (`ssf2_converter::box_map`, in `source/boxes.json`; a project imported before that has its package
  converted again for it, once). a layer cut out of another (a projectile's label) keeps the frames
  it was cut from; a box layer the package has no box for (the converter's own) is kept as it was,
  so only an edit to it is said. publishing compares each layer frame by frame with how it was
  imported:
  - a changed box is the change from the old box to the new one in its own frame (FrayTools turns
    a box about its pivot), carried back through the clip's placement, the shift and a turned
    throw's mirror, and applied to the placement's matrix on that clip frame
  - a box gone takes the placement off that frame; a box put on a frame that had none places the
    layer's shape there, sized by how the layer's other boxes come from their placements (an
    upright one first)
  - a new layer is placed as a new instance named the way the package names its kind
    (`attackBox2`), shaped after a box of that kind, on the clip its animation shows. a box of no kind
    (`NONE`) has no name to go by, and is said
  - a tween is written a frame at a time, where the editor shows it (`fra_pack::tween_frame`)
  - an animation taken out leaves its clip as the package has it, and that is said. a layer that ends while its animation goes on has its boxes taken off
  - an entity is found again by its layers' ids when its file is renamed (`entities_moved`); one no
    longer in the project stays in the package, said
  - `box_map::write` changes only those frames: the frames after get back what the clip had. an
    untouched layer writes nothing, and two layers that go back to one placement on one frame have
    to agree.
- **SSF2 clips of their own** -- two of a fighter's labels can place one clip each for itself. each such
  placement's animations are planned alone, and where two placements change one thing of the clip
  differently (a box, a picture, a frame's code, the length) the later one places a copy
  (`native_split::fit`): `Change::Copy`, and a `Change::Point` for that label's frame. the import's
  record is turned to the copy, so the rest of the export writes to it as to any clip. the copy is linked
  to a copy of its clip's class under a new name, compiled in before the frame code (to the class itself
  where only the look differs and the class did not read). what both animations put on one frame alike
  goes there once (`once`). a clip changed on some of its animations alone changes for the rest, and each of
  those is said.
- **SSF2 points** -- a package has no points, so each is a box (`box_map::name_of`): a grab's hold point the
  `touchBox` it is imported from, any other a small `customBox` with the point in its middle.
- **SSF2 labels** -- the import keeps each animation's labels and any code that is not its clip's
  own (`native_marks::keep`, in `source/marks.json`). publishing compares them (`native_marks::into`): a label
  moved, renamed, added or taken off is changed on the clip frame the animation shows
  (`clip_write::put_labels`), and code with no place in the package is said.
- **SSF2 projects from an older Peptide** -- where the import's labels, points or clip frames were not kept,
  the project's own package is imported again to one side, once, before it is published
  (`native_project::imported_ensure`). what that import has is taken for the baseline
  (`native_marks::keep_late`, `box_map::points_from`), so an edit made before then is still an edit. where it can't be
  imported again, the label and point edits are said not to be in the package.
- **SSF2 trails to Fraymakers** -- Convert to Fraymakers puts the trail kit in the project it makes, with the list, the
  defaults, the styles and the textures (`plugins::trails_converted`). a move is matched by the label and clip
  frames each side's `conversion_stats.json` has for it, so a move the conversion parts goes on each part that has a box of the
  trail's kind, and `frames` are counted at the Fraymakers rate.
- **SSF2 new animations** -- an animation that is none of its entity's imported labels is put in the package, on the
  clip the entity was made from (`source/timelines.json`: a fighter's, a projectile's or an effect's; `native_label::add`). on a
  projectile or an effect it is a run of frames of its own under a new label (`clip_write::add_range`), its code in the
  clip's class, jumps by frame number counted from its own first frame. on a fighter it is a clip of its own. another label whose clip's class read is the model: the new clip is
  placed as most are (`clip_write::add_label`: one frame more at the end of the timeline), its class
  is after the clip whose fields and methods its frame scripts use (`native_frames::class_for`), the model's where they use none:
  its fields, its constructor and the methods those and the scripts call, with the new frame scripts
  (`native_frames::new_class`; a bare constructor where that can't be copied), and the
  frame's own code is what most label frames run, with the new name in it (`native_frames::label_code`).
  the clip starts empty, and the layers go on it as any new layer goes on a clip (`box_map::Fresh`),
  boxes under the names the package gives their kind.
- **SSF2 clip lengths** -- before the boxes, pictures and frame code are compared, each clip is made
  as long as the animations showing it (`ssf2_converter::clip_length::fit`). a longer animation's
  import record is given the clip's new frames, each as the clip's last one was, so what its layers show
  there is written like any other edit; a shorter one's record ends where the animation does, and the
  clip with it, its frame code past that dropped from the constructor's list (`Change::Length`). a clip
  grows only where every animation showing it grew alike, and is cut to the longest of them. it keeps its
  length, and why is said, where an animation shows part of it, a label outside those animations or
  another clip places it, a cut would take a frame with a label or one its code goes to by number, or a
  cut clip's class is another clip's too.
- **SSF2 colours** -- a project native to SSF2 keeps its palettes as imported (`source/palettes.json`),
  each file with the fighter it was made for. a costume is known by its id, so a renamed one keeps
  its place; a name, an order other than the table's, a colour taken out of the palette and the
  default or a team's costume taken out have no place in the table and are said. the fighter's
  entry is the one under the name its stats state (case and spaces aside), never one like it.
  what differs is written into a copy of the game's costume table, the archive the import read the
  costumes from (`ssf2_converter::costume_write`), the same way a stat is: every number of the
  table's code tagged, the table read again as an import reads it, each colour given its new number
  on the instruction that pushed it, then read back.
  - the table an edit starts from is kept (`build/ssf2/table.from`), with the digests of the ones made
    from it (`source/tables.json`): one of those put in the game is not edited a second time
  - a costume's colour: its swap colour in that costume
  - a base colour (the art's own): the colour every costume swaps from
  - a portrait slot (the colours the HUD and menu portrait swap, kept as their own slots by
    `palette_gen::take_portrait_slots`): the portrait's lists
  - a costume taken out: its statement taken out of the code; a new costume: a copy of the
    statement of one the fighter has, holding the new one's numbers
  - a fighter the table has no costumes for: an entry of its own once its colours are edited,
    written as the table writes another fighter's (the statement that starts that fighter's
    list, then one costume statement for each of the project's, with the name this fighter's stats
    declare and its colours). one the table names in a form nothing here reads is left alone
    and said so
  - a fighter whose costumes are colour settings over the whole art (hue, saturation, brightness,
    contrast, a multiplier and an offset for each channel) keeps them on each costume of its
    palettes file (`adjust`, in the costume's own metadata). the page and `palette_gen::adjusted` do
    the same sums, the Palette panel edits them with sliders, and `write_settings` puts them in the
    costume's entry. costumes are told apart there by id. in a Fraymakers project, whose costumes
    are lists only, `write_previews` brings the fighter's pictures to 192 colours and has every
    costume swap each of them
  every other fighter's costumes have to read as they did. the table is the one beside where the
  package was imported from, else the linked game's. the copy goes beside the package under
  the game's own name for the table, and Live puts it in place of the game's
  (`ssf2::live_swap`).
- **SSF2 pictures and sounds** -- the import fingerprints every picture and sound it writes
  (`source/media.json`: size, time and sha256 per file, and the package id a picture or sound came
  from). publishing hashes only a file whose size or time moved, and writes what differs
  (`ssf2_converter::media_write`):
  - a picture the same size: its bitmap replaced in place, by id
  - a renamed or moved picture is found by the guid its `.meta` keeps
  - two files drawn from one picture of the package are one edit: painted apart, the first is put
    in and the other said, and one painted alone says which others it changes
  - a sound: its sound replaced in place, as 16 bit pcm at the nearest rate the format has
  - a new sound in the library: a new sound linked under its file name, with the class the package
    links sounds by (compiled with the package's code), so frame code plays it by that name
  - a picture of a new size, or a new picture an animation shows: a new bitmap and a shape that
    paints it, which the animation's placements then show
- **SSF2 animation pictures** -- the import keeps, for each image layer of each animation, the
  placement each of its frames came from: the clip, the clip frame, the depth, the shape and its
  matrix (`ssf2_converter::image_map`, in `source/images.json`), and the shape that paints each
  bitmap. publishing compares each image keyframe with how it was imported and writes only what
  differs, through `box_map::write`:
  - a picture moved, turned or scaled: the change in editor space carried back through the
    placement into the placement's matrix
  - a frame showing a different picture: the placement swapped to the shape that paints it
  - a picture taken off a frame, or put on one that had none, and a new image layer: the placement
    taken off, or placed
  - an opacity: the alpha of the placement's own colours on that frame, whatever tint they hold kept
    (`Change::Fade`). a piece of a clip the animation places was imported at its own opacity times the
    clip's, so it is written as so many times what it was (`Opacity::Times`)
  - a tween, a deleted animation and a renamed entity: as for the boxes
  a piece of a clip the animation places is its innermost placement there (the import records the
  placements it goes through, `FrameImageEntry::nest`, and `placement()` gives the innermost), so
  its edit is written into that clip and shows wherever the clip is placed. a picture the import
  merged from several pieces (`flatten`) keeps the placements it is drawn from (`parts`): each
  piece's own placement unless another picture on the frame shows it, else the one inside the
  clip, each with its own picture-to-clip affine (`LayerRead.piece_at` where they differ), and an
  edit moves or swaps them all alike. a picture the import redrew to bake a skew keeps the
  placement it was drawn from (`FrameImageEntry::baked`), its fill carrying the skew, so an edit is
  written there. projectiles and effects record each part's chain of placements
  (`image_extractor::Part::path`) and are written the same way, and so is the menu: kept in SSF2,
  each slot shows the head clip's own parts (`MenuImageInfo::pieces`, placed where the portrait
  sat, `DiscoveredHead::placed`). a frame held past its clip's last frame keeps its placement
  with its own frame number (`Drawn::Held`) and is written onto that frame, the clip lengthened to
  reach it (`box_map::write` pads the missing frames). an editor frame inside one package frame
  (`Kept::step`, in a project played at 60 a second) is written only when edited.
  frames showing one frame of the package's clip have to agree, a frame left as imported giving
  way to one that was edited. two that disagree through different placements of the clip that
  places it (`LayerRead.via`, the placement of the clip holding the frame's) give the later one a
  copy: `plan` plans again with that placement's frames on a copy of the clip (`Change::Copy`,
  `Change::Point`, a free id handed out as it is written). two that disagree through one
  placement are reported, not written: the package draws both from it.
- the editor writes an edit to a keyframe's own symbol: a symbol other keyframes show too (the
  converter writes a placement shown twice once, `entity_compact`) is copied under a new id first
  (`edOwnSym`, from the counts `symbolUses` loads), so editing one move's frame leaves the other's.
- **masks** -- a placement that masks the depths over it. Fraymakers has none, so a conversion
  draws each mask into the pictures it covers (`flatten`: the piece is cut to the mask's alpha).
  a project kept in SSF2 keeps a mask as an image layer of its own, one inside a clip the animation
  places too (it masks that clip's depths in the same placement),
  marked in the layer's `pluginMetadata` (`com.peptide.PeptideMetadata`: `mask: true`, and
  `maskedBy: <layer id>` on each layer it masks); the import never merges across a mask. the
  editor shows a mask as a group: the layers it masks sit right over it, folded under its row in
  the timeline; a layer dropped among them joins the group and one dragged out leaves it
  (`edMaskTidy`). it draws a masked layer cut to its mask's picture on that frame and the mask
  itself only while selected (`edCan("masks")`, from `src/publish_features.jsonc`). `image_map`
  records where each layer frame stands in its clip (`Stack`); publishing stacks each clip frame
  as the layers are stacked (`Change::Order`: the clip's depths handed out again in that order,
  where they differ, per stretch of frames that stack alike) and sets each mask placement's range to its group (`Change::Clip`), placing
  it again where the range changes and back to the package's own on frames that ask nothing of it.
  a nested layer stands among the animation's clip's placements where its clip is placed, and is
  a mask or masked among its own clip's, and a clip placed twice on a frame is stacked and masked
  inside each placement apart. a projectile's or effect's parts are laid on layers bottom first: in
  a conversion the k-th part of each frame on layer k, its masks cut into its pictures
  (`cut_masks`, after the clips it holds are drawn in, each cut saved beside its picture); in a
  project kept in SSF2 one layer per chain of placements, its masks kept as layers
  (`entity_gen::part_lanes`).
- **SSF2 Live on a project's package** -- the session is started with the package in the slot the
  game's inventory names for that fighter, in the game's own container (`ssf2::live_swap`). a
  fighter the game has no slot for is listed instead in a copy of the game's mappings package (the
  file the boot manifest names; `ssf2_manifest::mappings` reads it, `add_fighter` gives each
  fighter the package registers its file, guid, name, series icon, a place on the select screen's
  shortest row and in the random pool), and the package goes in beside it under a new file name. the
  game reads packages as it starts, and builds every match from what it read then: a kept game
  whose package has since changed only in attack box values gets them set on the fighters of each
  new match and read back (`declared_write::box_changes`); any other change starts a new game.
  for running a package's code as script text in SSF2: `peptide ssf2 hook <package> <out> [list.json]`
  puts an override point in every method of the package's own classes (the game's own classes are
  left alone: its copy is the one that runs) and gives each class `__pg` / `__ps`, which the
  interpreter falls back to for members the class keeps in its own namespaces. a method runs as
  it is until a script is kept under its key (`abc_inject::hook_key`). `ssf2 decompile --source`
  writes the source's own calls as ActionScript, not the Fraymakers names the converter writes;
  with no method named it prints each matching class whole, as the import writes it.
  `crates/as3c/tests/suite/written_source.rs` holds the written source to being ActionScript that
  compiles again.
- **Convert SSF2 → FM** -- run a conversion to Fraymakers code in-process (a worker thread
  calling `run_conversion`), with a progress bar and a result panel. opening an SSF2 file
  (File > Open, or the file handed to the app) skips this screen: the file becomes a project kept
  in SSF2's code in the background and opens in the editor.
- **the editor** -- what a project opens in. File holds Export and Publish (the packer); a job's
  result comes up in a dialog (`runPack`, `jobDone`). an animation of a stage entity (the entity whose type is
  `STAGE`) is drawn with the stage's backgrounds: the `backgrounds` list of the StageStats the
  manifest gives the stage, each an animation of the content it names, drawn behind the stage's
  art (in front, when `foreground`), deepest `depth` first, at its `scaleMultiplier` and
  `offsetX`/`offsetY`. a background belongs to the camera: its origin sits at the centre of the
  stage's camera box (the `CAMERA_BOX` in its animation; else the camera's `startX`/`startY`), and
  moves by its `xPanMultiplier`/`yPanMultiplier` share of how far the view is from there
  (`stageCamera`). with "Game camera limits" on (View menu, the default) the stage view is the
  game's camera: it zooms in only to the stats' `minZoomHeight` and out only until its 640 by 360
  view fills the camera box on one side, and pans only where that view stays inside the box. the
  backgrounds keep their screen size at any zoom, as the game draws them. past where the back
  backgrounds end, their edge colours carry straight on and fade into their overall colour over a
  distance set by the backdrop's size, the same at any zoom ("Continue the backdrop";
  off, darkened), and outside the camera box (the backdrop's bounds, with "Rounded camera bounds"
  its corners rounded) is dimmed. outside the game's view is darkened, a dashed frame marks it, and a side of the box turns red while the view is stopped
  against it (`stageReach`). this matches the game on Dream Land at zoom 1 and at full zoom-out.
  off, the view pans and zooms freely, with the backgrounds drawn as the game would at the nearest
  zoom it can have. also measured on Bomb Factory (zoom-out limit and clamp). a stage opens framed on its
  camera box. one
  that loops (`loopWidth`/`loopHeight` with `horizontalScroll`/`verticalScroll` on, or `BOUNDS`
  mode at its `originalBGWidth`/`Height`) repeats across the view (`stageBgs`, `stageBgDraw`). on a stage the picture pans at any zoom, by a drag
  on empty stage or the wheel, so the layers slide against each other as in the game.
  open a `.fraytools` project and work on its animations on the
  project's own files. the stage sits in the middle and the panels dock
  round it: Library, Animations, Timeline, Properties, Script, Console, Palette. a panel's bar is
  a row of tabs, each with a small x to close it, and panels stack as tabs of one place
  (`s.stacks`, Library and Animations to begin with; `dkStack`, `dkUnstack`, `dkBarsDraw`). with
  more than one, the shown tab sits on a glass lozenge that slides to the tab picked (`dkThumbs`)
  as the panel's body comes up (`dkFrontIn`). a tab dragged out of the bar takes that panel
  alone, and a tab let go over another panel's bar flows into a tab opened there and is that
  stack's shown tab; the bar round the tabs moves the whole stack. drag the bar over a place it can dock (left, right or bottom, at any place among the panels
  already there) and that place opens for it; let go anywhere else in the window it floats
  there, and past the window's edge it becomes a window of its own (so does Open in New Window in its
  menu). double-click it, or the icon in it, to pop it out and put it back: a button sends it
  through the same motion as a hand does (`dkGo`). a window of its own is loaded out of sight and
  shown once it has drawn (`paneWarm`, `paneShow`), and held over a place it can dock it flows
  back into this one (`dkCome`). the edges between panels and the stage,
  between two panels of a zone, and of a floating window all drag to resize. panels close and
  reopen from the editor's View button, from a right click on any panel's name or on the top
  bar, and on macOS from the app's own View menu (`src/app_menu.rs`, which also gives the Edit
  menu its keys; on windows and linux the system's menu bar under the title bar holds File,
  Edit and View (`src/menu_bar.rs`), filled from the page's own menus (`appMenuTell`), and the
  editor's bar carries File and Edit itself only where that bar cannot be made (`appMenu`); `PEPTIDE_MENU_CHECK=1` prints what the menu holds and chooses an item, for a
  run with nobody at the mouse); each of those can put every panel back. where they are is
  remembered. a small screen (narrower than 720 unless short and wider than tall, shorter than 520, or
  narrower than 960 on a touch screen and 800 with a mouse: every phone, the iphone duo open or
  closed, a window made small) gets the phone layout (`dkLayCompact`), built for picking up a
  project started on a desktop and carrying on. it has no panel tabs:
  - a project opens on the animation it was left at. back goes to the project's animations and
    files, a list that fills the screen (`phList`); picking an animation goes back to it.
  - the timeline is always along the bottom. held upright it has three heights (`DKC.detent`):
    folded to its transport, half, and the whole screen; drag the grabber to any of them.
  - what is tapped on the stage or the timeline gets its settings in a card (the inspector, `phSel`):
    over the timeline held upright, which shrinks to a few rows under it, beside it held sideways.
    nothing picked, no card; closed by hand, it stays down until something else is picked.
  - the script, the palette and the console take the whole screen while used (`paneMax`, from the
    toolbar's ⋯ menu); the console asked for while the script has it comes in under it.
  - the toolbar folds its view switches and File into the ⋯ menu (`tbMore`), and where the
    panels go on a big screen is kept for when there is room again.
  - the keyboard up, what is on screen sits on it (`kbSync`, from `visualViewport`), and over it
    the script gets a row of the keys code needs that a phone's keyboard hides and a row of
    completions matched by prefix, initials or letters in order (`hxMatch`), with Run and Done
    (`hxKeysMake`). the script's text is 16 px so the phone does not zoom into it (`phoneTouch`).
  - the script opens for reading, keyboard down (`hxTyping`): its functions are chips to jump to
    (`hxFnsDraw`), a tap on a number gives a slider, on true or false flips it, on a quoted id
    offers the project's ids, else picks the line with move, copy, comment and delete
    (`hxTapAt`); the move plays small in a corner (`phPipDraw`).
  - a rail of the stage's tools floats beside it (`phRailSync`): undo, new layer, onion, grid,
    script, and on a stage a platform tool (a drag draws a line segment, `edLineDraw`) and tilt to
    look around (`phTilt`). held upright, a strip of the frames' own pictures sits over the
    timeline with a bar per kind of box; a drag scrubs and a flick carries on (`phStripDraw`).
    held sideways a stage starts with the timeline folded.
  - the inspector puts what is picked first: a hit box's angle as a dial (`phDialHtml`), then its
    place with a nudge pad and arrows (`phNudgeHtml`); a number dragged sideways steps it. a
    handle dragged shows a loupe over the finger (`phLoupe`), and a finger reaches handles and
    hit arrows from 20 px.
  - a long press does what a right click does (`touchDown`). on the timeline a tap goes to that
    frame or picks the keyframe, a drag scrolls, a press held still picks up a keyframe, a layer or
    a sweep (and opens the menu if let go without moving), and the ruler scrubs at once
    (`laneTouch`); frames and rows are finger sized. one finger on empty stage moves the view and
    two fingers pinch and move it (`pinchDown`).
  the phone layout follows apple's liquid glass guidance: the stage runs on under a toolbar that
  floats over it (`stageClear` keeps that part clear), the timeline is inset with corners concentric
  to the screen, a grabber, and turns solid when pulled up past most of it, words and icons never
  share a group of the toolbar, menus give their common actions icons, rows are a finger tall,
  and asking for more contrast or less transparency turns the glass solid.
  the GitHub account is the app's: Settings' last section (`ghDrawApp`, `src/github.rs`) signs in
  and out and holds the defaults, whether new repositories are private and whether saves are sent
  as you work. each project's own settings are its Project Settings window (`psetOpen`), from its
  card's right-click menu on the home screen or File > Project Settings… while it is open: "Back up
  to GitHub" (a repository made for it under a name, private or public, then synced), then its
  repository's link, private or public (made public only after asking), its own sync switch over the
  default, its sync state with a sync now, and stop backing up (the repository stays on github). the
  project open in the editor also gets its project file's and manifest's settings there. it is all
  github's rest api over the system's `curl`, so git need not be installed:
  - signing in is github's device flow: the browser opens github's page and the code Peptide shows
    is pasted there. it needs the oauth app's client id (`CLIENT_ID`, or
    `PEPTIDE_GITHUB_CLIENT_ID`) with device flow on; the token is kept in the config folder as
    `github.json`, readable by this user alone.
  - nothing is written into a project: the settings and which repository each project is kept in
    (with its own sync switch) are the config folder's `github-projects.json`, and what was last sent its `github-sync/`.
  - a save, a file change or a project opened syncs both ways, each file told by its git blob hash
    from where it was at the last sync: what changed here is sent as one commit on top of what the
    branch has now, what changed there is brought here, and what both changed is put together
    (`github_merge.rs`) or waits in Project Settings to be chosen. a file and its `.meta` are decided
    together, and so are names that differ by capitals alone. a sync asked for while one runs is done
    once after it.
  - the files here are written under the save lock (`SAVE_LOCK`), never held while github is talked
    to: a file saved since it was read starts the sync again. a reply says what it brought as `paths`.
  - a file that cannot be read stops the sync, and so does a folder that has lost its `.fraytools`
    file or most of what was synced. a folder a new project is put in is unlinked.
  - the project's `.gitignore` is read (plain patterns), and `.DS_Store`, `*.fra` and
    `.peptide-trash/` are never sent. a file that becomes ignored stays on github. one over 50 MB is
    not sent, and Project Settings names it.
  - each sync is a version. Project Settings' Versions lists them (`gh::history`); one opened shows its
    files and, in each entity, which animations it added, removed or changed (`gh::animations` reads
    each animation with its layers, keyframes and symbols written in, ids left out, so an id that
    changes alone changes nothing). Restore puts back a whole version or one file of it
    (`gh::restore`): what the project has now is sent first, files the version did not have and ones
    that could not be sent go to `.peptide-trash/`, and the restore is sent as a version of its own.
  the script's full screen button (`codeMax`) gives the editor the whole window, on any screen;
  Done, the button again or Esc gives it back.
  the timeline, the stage and the script each have a size of their own: Ctrl (or a
  pinch) and the wheel over one changes it, and so does the small "- 100% +" beside it; the stage
  and the palette zoom about the pointer (`stageZoomAt`), the buttons about the middle;
  two fingers move the stage's picture at any zoom, and pinching while moving does both. the screen says nothing a hand does not need: no
  counts, paths or how-to lines, and the status line only says what is happening or wrong.
  the Console lists what the script check found and what the game reported; an
  error in the script opens it under the Script panel by itself, and it closes again when the
  script is clean, unless it was closed or opened by hand. a panel
  popped out is a real window with no title bar, moved by its panel's name: the same page again in a second webview, showing that panel
  alone (`@@pane:open:` / `@@pane:close:` in `src/gui/mod.rs`). every window holds the whole editor,
  so each tells the others what changed after anything is done in it (the animation, the
  frame, what is picked, the unsaved edits, what the check found) through `@@peer:`, which the
  app only passes along; only the main window talks to the app, and hands on what comes back.
  closing a panel's window puts it back in the main one, and so does dragging it over a place
  it can dock and letting it rest there; a panel's window keeps the size it was given. an
  export also reaches a game that is running: if a session is up (`peptide session`), the
  fighter is started again from the new package and put into the animation that is open
  (`trail_engine::live_play`, `peptide trail-live <id> <animation> [--respawn]`; the stage's
  menu does the same without an export). every change is a step that Undo and Redo walk
  (Cmd/Ctrl+Z, Shift+Cmd+Z or Ctrl+Y; in a box being typed in the keys are the typing's own), up
  to the last Save. opening another project, reading the files again or closing the app with
  changes not yet saved asks first. Save and Export sit at the top right of the app while
  the editor is up, with Cmd/Ctrl+S and Cmd/Ctrl+E (and the File menu on macOS). the Library panel has two
  tabs, Library and Animations: each closes on its x and comes back from the View menu (which
  ones are open is
  remembered). the library shows the project by kind (`libByKind`): the main entity first with the
  scripts its manifest content runs on under it, then the other entities by the `objectType` each
  declares (projectiles, custom game objects, then any other type), then sprites, sounds and
  palettes, each with its own folders under the folder its files share, then scripts no content
  names. the format finds a file by its guid (a picture) or id (a sound, a script), never by its
  folder, so folders are free (`pack::read_library` takes every kind from anywhere in the library but hidden folders); the right-click menu switches to the plain disk tree. a file
  brought into the library as a whole goes to its kind's usual folder (`kind_folder`), and gets an
  id no other file has (`unique_id`: `sheik_jump` beside `jump`).
  a GIF or an Aseprite file (`.aseprite`, `.ase`) comes in as its frames, PNGs in a folder named after
  it, each tagged with how many game frames it shows (`file_frames`, `frames:N` in its `.meta`). an
  Aseprite frame is drawn as Aseprite shows it (`aseprite.rs`): hidden and reference layers left
  out, blend modes, opacity, tilemaps and each frame's own layer order kept, tags not read; an MP3 comes in as Ogg (`write_ogg`).
  a project native to SSF2 also lists every movie clip its package exports, as folders under
  `library/sprites/clips`; opening one or dropping it on the timeline brings it in the same way, its
  frames drawn as the game shows them, a run of identical frames held as one picture
  (`clip_frames`, the `clip` library op). nested clips play through their own frame scripts
  (stops, jumps, a guide that hides itself); boxes the format names are left out. the pictures are
  the raw art, and the entity's costume recolours them on the stage like any other.
  a clip folder opens in Properties with which of its frames it draws, and the clips nested in it,
  opened a level at a time as Flash's edit bar does, each set to play as Flash lets a placed symbol
  play (as scripted, loop, play once, single frame, from a first frame) and blend (Flash's blend
  modes, where the format has them). publishing the package writes those settings into it
  (`clip_write`): a nested clip set to loop, play once or hold one frame becomes a clip of its own
  laid out in that order, without its frame scripts or class; a blend goes on its placements;
  every other tag is kept byte for byte. the editor draws a nested clip's own nested clips on by
  time, so a clip held on one frame still lets the ones in it play, as the game does. any nested clip can be
  brought in as a folder of its own inside its parent's. each clip folder's settings are kept in
  the project's notes (`clips`, a `ClipDef` each); a change draws the folder again, every picture
  keeping its file and guid (pictures past the new end go to `.peptide-trash`). a folder dragged
  onto the timeline places its own pictures, not its folders'.
- **what the editor may build** is what the open project's own format carries: a Fraymakers
  project's files or an SSF2 package. `src/publish_features.jsonc` lists each format's features
  (nested clips and blend modes are the package's only), `native_project::can` reads the project's
  row, the page asks `edCan(feature)` before offering one and the library refuses it otherwise
  (`native_project::require`). a feature the formats differ on gets its row there first.
  pictures dragged from the library (one, or a folder of them) or dropped from the desktop onto the
  timeline or the stage become a new picture layer from that frame, a keyframe each, shown for the
  file's own timing or every n frames, asked in a popover only when there are several
  (`edPlaceAsk`, `edPlacePictures`); one picture goes on over the frames of the picture it lands
  on, else one frame. a folder holding several pictures of its own is a run of frames as a movie
  clip is, and shows the same icon as the package's clips (`TRAIL_ICONS.clip`, `libPics`).
  Fraymakers plays a sound from a frame script, so each script layer has a Sounds row under it showing each
  `AudioClip.play` line of its keyframes as a clip as long as the sound (`sndClips`, `sndRowHtml`). the row
  has a mute (heard or not as the animation plays) and a lock (its clips stay put) in place of the eye
  and lock, kept on the page only, and goes with its layer when the layer is dragged. a sound dropped on
  a row or on a script layer becomes
  such a line on that frame, in the plain api (`self.getResource().getContent`), and one dropped
  into the script being edited goes in as a line where it fell (`hxDropLine`, `hxSoundPut`). the
  stage does not take a sound: it plays from a script, so that is where it goes. a clip dragged
  or deleted moves or takes out its line. one inside a condition shows faint and stays put. files dropped from the
  desktop come through wry's drag-and-drop handler (`onFilesDropped`). an entity opens
  as its animations in the Animations tab (the fighter's own with their trails counted, and
  first) and on its timeline: every animation end to end on one lane, a block each (`overEnter`,
  `overLanes`, lengths from the listing's `lengths`). the stage shows the animation under the
  playhead at its frame and the list lights it, so scrubbing or playing runs through them all; a
  click on its name or its block opens it to edit (`overOpen`). nothing is edited on the entity's timeline. a script opens in the code editor, to change and save. a picture or a sound takes the
  stage (`fileOpen`, `fileStage`): a picture pixel for pixel on a checkerboard at a whole-number
  zoom, a sound as its shape with a seconds ruler, seeked by a click or drag and played from a glass
  tray (Space plays). the app decodes a sound for its shape and length (`sound_json`) and sends an
  `.ogg` as WAV too, since WebKit may not play Ogg. the timeline shows the open file: a sound as one
  lane its length in the project's frames (`TRAIL.fps`) with its shape in it, the playhead following it as it
  plays and seeking it when moved (`fileLanes`, `fileWave`, which draws only the part in view); a
  picture as one frame. opening an entity or an animation goes back. a script that is one object
  (a stats file, a trail's entry) has a Fields / Script switch: as fields it lists only what
  the script itself sets, each with its value and a way to take it out, and an Add box that
  offers what that kind of script can hold (a trail's settings; for stats, what the api says
  character, animation or hitbox stats have, by the role the manifest gives the script). a
  value typed there is put into the script's text where the old one was, so comments and
  layout stay. a frame script opens there too (double-click its keyframe, or its menu):
  its text is the keyframe's code, a change is an edit of that keyframe saved into the entity,
  and the check knows the names the entity's own script makes, since the two run together.
  in the text: Cmd/Ctrl+F finds and replaces, a rest of the mouse on a name shows what it is
  (an api member's signature and notes, or the comment over one of the script's own), and
  F12 or a Cmd/Ctrl click goes to where a name is made, from a frame script into the
  entity's own script. a line whose shape the editor knows gets a bolt in the gutter
  (`SHS`, `shScan`); clicked, a panel sets what the line says, written back into the line as it
  stands (a missing field or call added after it): where a projectile starts, an effect's place,
  size, turn and frames, a speed, a hitbox's damage, angle, knockback and hitstop, a camera shake
  (with Try it, shaking the stage), the sound played, the animation, frame or label gone to, the
  state, and any `0xRRGGBB` colour. where the line puts something on the fighter (a projectile's
  start, an effect's place, a speed, a hit's angle on its box) a handle on the stage drags it, with
  the projectile or effect itself drawn under it (the entity its content id names, at the line's
  animation, playing from the line's frame: `shArt`). the line's numbers are world units and the
  stage draws the animation unscaled, so they are divided by the fighter's `baseScaleX`; a
  projectile's art draws at its own `baseScaleX`, an effect's at its `scaleX` alone (`shScaleOf`,
  read from each entity's stats as the manifest links them). a project kept as an SSF2 package
  gets all of it in ActionScript (below). a
  frame script's panel moves the playhead to its frame. it reads only the plain api as written, so
  any project's scripts get it, and a value set by code it cannot read is shown and left alone.
  the editor colours the
  script, numbers its lines and checks it as it is typed, the way the game's script reader
  reads it: an unclosed bracket or string, a missing `;`, a `,` before a closing bracket, a `(`
  on the line after a `}`, each said under the editor with its line (a click goes there). it
  completes from the published api (`.` after `self`, `match`, `camera`, `stage`, a class, or a
  variable holding one of them; Ctrl+Space anywhere) and from the script's own functions,
  with what the comment over each says: `@param`, `@return`, `@deprecated`, `@example`, `@see`
  and any other tag are each shown under their own name. it shows what the call the caret is in
  wants, and warns when an api call is given the wrong number of arguments. it also says
  ahead of time what the More Hscript Errors patch would report when the game runs: a name
  nothing in the script makes and the api lacks ("Unknown variable"), and a `playAnimation` of
  an animation the entity does not have. and what the game DID report is listed under the
  check's findings: `trail_engine::script_errors` reads the patch's lines out of the session
  logs (`~/.peptide/session`, and the editor's own Live view in either game), and one that names the open
  script's content is marked on its line. they stay listed until the game runs again. the api is not
  carried: `src/fray_api.rs` fetches it each time the editor opens from
  github.com/shifterbit/fraymakers-api-docs (the official type definitions and class pages at
  the versions that repository pins, plus its own notes) and keeps the result in
  `~/.peptide/cache/fray-api`, replacing it when the repository has changed. offline it uses
  the kept copy. `self` is
  the class the script's own `.meta` names. a picture or a sound shows
  on the right; anything else opens as text to read. middle, the stage:
  one large picture of the frame the timeline is on, every layer's box and point drawn on
  it; a click picks one, dragging moves it, and a corner of the picked box or picture dragged
  sizes it with the far corner held (`edGripDown`: a box keeps its turn, a picture's scale
  follows the pointer and shift keeps its shape). the handle past its top edge turns it (a box
  about its pivot, a picture about its middle, shift by 15 degrees) and the crossed circle is
  its pivot, moved without moving the thing. a hit box carries an arrow at the angle its
  entity's hitbox stats script gives it for the open animation, as long as its base knockback,
  with dashes for the growth (`edHitStats`; the reader's `hitboxStats` says which script is
  whose). the arrow's tip dragged sets the angle (alt by 15 degrees, shift sets the base
  knockback from its length too), and the hit box's Properties list every field the script
  gives it: a change is written into the script's text where it stands (`edHitWrite`).
  a collision body (the ECB) is drawn as its diamond (`edBodyPts`). selected, its head and foot
  are dragged up and down and either hip anywhere between them, the other hip held and the two
  kept either side of the origin's line, and Properties lists its five numbers. only a format
  whose files carry a body edits one (`collisionBody` in `src/publish_features.jsonc`).
  a stage's line segments (floors, walls, ceilings) are drawn in their own color, dashed where
  they drop through, with a dot at a ledge end; a corner of the picked one dragged moves that
  corner and snaps to another line's end in reach, the line dragged moves it all, and its
  Properties set its kind, drop through, ledges and points (`edLineDown`). the layer menu adds one
  on a stage, modelled on a line the project has (`edLineAdd`).
  a frame script that plays a sound outright (`AudioClip.play` of content named in quotes,
  outside any condition) is heard when playback reaches its keyframe, which shows a clay dot
  (`sndOf`, `sndAt`); the stage's menu can have the ones inside conditions heard too. its corner has
  icons for the grid and for the sheet of every frame side by side. under it,
  icon transport and the timeline: a lane for each layer of the animation in the file's
  order (pictures, labels, the body, every collision box, points, frame scripts), each
  keyframe a block, hollow where it shows nothing, with the layer's eye and lock. dragging
  along the ruler scrubs. dragging across a layer's frames picks every keyframe the sweep
  touches, on every lane from the one pressed to the one under the pointer (cmd or shift adds
  to what is picked). a press on a layer's name picks the layer and all its keyframes (cmd adds
  the layer to those picked or takes it out, shift picks every layer from the last one picked,
  `edLayerPick`, `edLaysPicked`), and the name dragged up or down moves the layer there in the
  file's order, the other layers picked with it going along as one block (`edLayersPlace`). what is
  picked is copied, cut, pasted at the playhead, moved or deleted together; the copy is kept
  across animations and shared with the editor's other windows. one layer's keyframes go into
  the selected layer when it is their kind and into a new layer made under it when it is not;
  several layers' go each into the layer they came from, else one like it, else a new one,
  keeping how far apart they started (`edKeyPaste`). right, the properties of what is selected: a layer's name,
  hidden and locked, its keyframe's length, its symbol's place, size, turn, pivot and
  alpha. a change is only ever to a field the entity file already holds (`settable` in
  `src/trail_view/save.rs`), is made on the page at once as an unsaved edit, and Save writes it
  into the entity's text where the value stands, so not one other byte of the file differs.
  a trail is a layer of the editor's own, not of the file: the trail's entry in the project's trail
  list, shown as a folder over the custom box layers it reads. one is added from the new layer
  menu where the project has the trail kit (`trailLayerAdd`), with a box layer for it to draw from.
  the kit's scripts say their version, and an older copy is updated as the project is opened, its
  owner's changes put in line by line (`src/trail_update.rs`). where they overlap the update, or the
  project's trails set something the new version doesn't have, nothing is written and the issues list
  offers to replace it.
  custom boxes are for anything (a converted fighter keeps its item boxes on them), so a new trail
  takes a kind nothing else on the entity uses and names it as its `frontBox`. a trail's boxes are
  only the ones its entry names (the kit has no fallback and reads none from modes or
  `trailDefaults`), and only kinds nothing else uses go in a trail's folder (`trailBoxesTaken`, from
  each animation's custom box kinds the reader lists, `customBoxes`). only a box in a trail's folder
  is drawn as a trail's, with the path it went (`trailUnder`); every other custom box is drawn as a
  box. its
  menu adds a box behind, and deleting it takes its boxes with it and its entry out of the list on
  Save. picking it shows its look in place of the properties (`trkDraw`, `src/ui/script_editor.js`): each
  mode as a picture of it on an example move that suits it (`src/ui/look_examples.js`, picked by what the mode's row is made
  of), colours with swatches, a slider for each number with a
  range, then the rest of its entry's fields and the draft's preview movement. Save as New Look names the trail's mode and
  settings in the script's `exports.trailLooks`, beside its trails, for any move to use; Reset to Defaults takes its settings out.
  the + after the looks (`src/ui/look_wizard.js`) makes one in five steps beside the open move playing in it (paused, stepped and scrubbed under it), by the project's own
  scripts: a mode, the recipe it starts from as changed, and its colours. a move whose boxes draw nothing yet plays an example instead.
  a control a texture does nothing with (its tail) is disabled (`lwOff`). one that is part of another (a glow's colour) sits under it,
  and changing it raises that one to the least that shows (`LW_UNDER`).
  the same controls are in the Properties panel under More Settings (`lwMore`), on the open trail: changing one, or picking the Custom
  tile, makes the trail `mode: "CUSTOM"` with the recipe it had on its own line (`lwInto`), and a look with a changed recipe is
  CUSTOM too. Reset to Defaults, and Drawn on one with a texture, go back to the mode its recipe is nearest to (`trkNear`).
  a picture is added there as a texture (`src/trail_textures.rs`: `library/sprites/trails/`, cut into slices for Fraymakers, one picture
  for SSF2), and one drawn over later is cut again as the project is opened or published. an SSF2 project's first trail is an
  empty list in its fighter's scripts folder (`Trails.hx`). what is dragged draws at
  once, and a setting's reset takes it out of the entry.
  the settings script says which settings there are and what each can be (`setting(...)` for one every
  mode takes, `taken(...)` for one a mode's row has to name, read by `parse_settings`), so the panel
  offers only what the trail's mode takes, a number is kept to its range and a colour has a picker. an
  SSF2 project has no settings script of its own, so it is offered the built-in one's, and the draft draws its trails
  with the kit's Fraymakers half (`built_in_kit`), run twice on each frame of a project kept at 30. the code icon swaps the inspector for the
  code editor.
  everything has a right-click menu (`ctxFor` in `src/ui/dock_glass.js`, one menu for the whole
  app): a layer, a keyframe, a trail, a box on the stage, an animation in the library, a
  setting, and the other screens' own things (a console message, an injection, a field).
  every item is something a button already does; text being typed keeps the system's menu.
  Save writes every change made here in one go (`trail_view::save`: entity fields, entries
  changed or added, scripts edited), and Export saves and then builds the character's
  package into its publish folders. what it left out or warns of is a line each in the console, which comes up for it
  (`exportWarnings`, `warnSaid`). testing never writes there: Live packs
  the project into `~/.peptide/test-packages` and the game they start reads it from there
  (`PEPTIDE_TEST_PACKAGES`), so what was exported stays as it was. an SSF2 Live plays the package
  from its own session folder the same way.
  the reader is `src/trail_view/`: each animation's layers and keyframes, the trail list
  in the character's script, the modes, fallbacks and notes in the settings script, the
  costume colours in the palettes. what a file does not state shows as unread, and a project
  with no trail list at all (any plain Fraymakers project) opens the same, with no trails.
  an animation's menu in the Animations tab makes, duplicates, renames and deletes animations
  and the library's menu makes an entity (`animOp`, `entityNew`; `library_op`'s `animation`
  and `entity`: done in the file at once, a delete keeping the entity as it was in
  `.peptide-trash`). what is kept by an animation's name goes with it: its entry in the
  entity's animation and hitbox stats scripts is renamed, copied or taken out, and a rename
  reaches the trails listed for it (`keyed_field`, `trail_moves_renamed`). a new entity is
  made like the one its menu was opened on: where that one belongs to content, the new one
  gets a manifest entry of the same type and a script for each that content names, its
  object stats copied with the new entity as their sprite and the rest empty
  (`content_like`).
  animations go between entities by Cut, Copy and Paste in the list (the selected ones together,
  `animCopy`, `animPaste`) or by Copy to Entity…, which also makes a new entity for them (`animSend`).
  both are `library_op`'s `animations`: each animation has layers, keyframes and symbols of its own in the
  other entity, a name taken there gets `_copy`, and its entries in the hitbox and animation stats
  scripts go into the other's scripts. an entry with nowhere to go stays and is said. a copy names what it
  copies, so a paste has it as it is by then. the scripts and trails that name an animation are left alone.
  a new entity made this way is art alone (`VFX`). an SSF2 package takes a new animation only where
  it has a clip for the entity, so there it is copies into those only (`takesAnimations`).
  on the timeline a click picks one frame and a double click the
  whole keyframe with the frames it holds, cmd adds a keyframe to the
  picked and shift takes the run from the last one picked. they copy and paste in at the
  playhead (cmd/ctrl + C, V; with shift the paste takes the place of as many frames), change
  places with a neighbour (alt + arrows), drag along the frames together, on every layer they are picked on, and
  delete together (`edKeyCopy`, `edKeyPaste`, `edKeyMove`, `edKeysShift`,
  `edKeysRemove`). one frame picked out of a longer keyframe copies alone, and Delete leaves it empty
  (`edPart`, `edClear`). a right click picks the frame under it unless that is picked already. its Delete Frame
  takes one frame and never the keyframe (a keyframe of one frame keeps it), and it clears what is picked: the
  frame, or the whole keyframes (`edKeysClear`), every frame after staying where it is. either edge of what is picked drags: inward, a blank keyframe fills the
  frames it leaves, so nothing after it moves; outward, it takes the place of what is there
  (`edEdgeDrag`, `edEdgeMove`). Project settings (File menu) shows in Properties the
  project file's pixel snap and publish folders and the manifest's package id and content,
  each with the scripts it names, changed in those files' text (`edProjectProps`). in an SSF2 project the
  content has its name and description alone (`manifestLinks`).
  an animation's shape changes too: a new layer of any kind the format has (the + by the
  transport, or a layer's menu), a layer deleted, a keyframe started at the playhead or
  deleted, a box or point put on a keyframe or taken off. the page changes its own copy at
  once and Save sends the animation's whole shape; `trail_view::sync_shape` puts in what is
  new (each new layer and keyframe written as one of its type already in the file is, with its own
  tween, and a point with the fields its kind has). the boxes offered are in one menu and the points in
  another, a stage's own on a stage and the rest elsewhere, and only the ones the project's format has
  (`ED_KINDS`, each with the feature it needs: `ownBoxes` for the boxes only SSF2 has, `plainKinds` for the
  kinds a package has no name for: `edLayerMenu`). it also
  takes out what is gone, rewrites the lists that name them, and refuses to write an entity
  that names something that is not there.
  the library's own files change from the tree's menu: a new script or folder, a rename, files
  brought in from anywhere, a delete (`trail_view::library_op`). a new or imported file gets a
  `.meta` written as a file of its kind already there has it, with a guid of its own, and a sound or a
  script always gets an id and `"export": true` (without either it is not in the package); what an import can't take
  (a folder, a kind of file a project doesn't use) is named; a rename
  takes the `.meta` along (everything names a file by its guid or id, so nothing else changes);
  a file put in the library by hand gets the same `.meta` from the project check's Add .meta, and Fix .meta
  sets right one with no id or export off;
  a delete says how many places use the file, or the files in a folder (`file_references`: guids, manifest ids, and the
  ids code asks for with `getContent` or `playSound`), and moves it to `.peptide-trash` beside the
  project.
  pictures: one is picked and dragged on the stage like a box (where no box is over it), and
  a picture opened from the library goes onto the picture layer at the playhead with "Use
  on". the onion-skin switch by the grid draws the frames before and after, faint. an entity
  picked in the library shows its own properties: its palette
  collection and which of that collection's maps it wears (greyed out on a stage, which wears
  none). the Palette panel (from there, from
  a right click on an entity that has a palette, or by opening a palette file) is that
  collection. it opens as a picker: the collection's costumes in a list, and the one picked is
  the one the stage wears while the panel is up. Edit on a costume (or "Edit palette" on an
  entity) opens it: the file's preview picture on top wearing it (ctrl + scroll or the zoom
  buttons to zoom, drag to move), its name, and under that its colours as pairs, the stored
  colour beside what it becomes. a click on the picture picks the colour under the pointer, a
  pair pointed at stands out on the picture, and the picked colour's name and stored colour can
  be changed. costumes are added, duplicated and deleted in the picker (one an entity wears
  stays), colours with the + after the pairs (shift + click the picture adds the colour under
  the pointer) and the bin by the picked one (`palChange`, which writes the file back whole),
  and a right click on a costume or a colour moves it a place. the colours show sorted (greys
  dark to light, then each hue; the button by the costume's name shows the file's order
  instead), and a colour's menu writes that order into the file (`palSorted`, `palSortFile`). a
  colour or a name changed is changed in the file's text where it stands, and a library
  picture's "Use as palette preview" writes the file's `imageAsset` the same way. the reader
  sends the art in the colours it is stored in and each palette's tables, and the page colours
  every picture for the map its entity wears (`palTint`).
  the timeline is frame cells of one width that scroll sideways under the layer names: a
  keyframe is the cell with the dot, the frames it holds are the plain run after it, a blank
  keyframe is a ring on empty cells, and a tweened keyframe carries a line with an arrow to the
  next. a keyframe's tween (none, linear, or ease in / out / in-out of quad, cubic, quart,
  quint) is set in its properties or its menu and saved as `tweened` + `tweenType`. a publish
  writes a tween as one keyframe a frame, each eased toward the next keyframe's symbol (the
  layer's first, after its last), as `fra_pack` does. a tweened
  keyframe's "every" is how many frames each of those steps holds (`tweenStep`, 1 unless set),
  kept on the keyframe under `pluginMetadata["com.peptide.PeptideMetadata"]`, and nothing under
  it reaches the package. the reader and the page (`edSymAt`) work a tweened frame out with the packer's maths
  (`fra_pack::tween_frame`), which a packer test pins the page's numbers against.
  Draft is the page drawing the trail itself: it runs the project's own trail scripts (the
  TRAIL RUNNER block in `src/ui/app.js` turns their text into JavaScript and stands in for
  the calls they make) on the move frame by frame and on until the trail has faded. the
  inspector's Preview numbers move the fighter each frame, for trails that need movement. a
  call the page has no stand-in for stops the run and is shown as the reason. the scripts'
  own log lines show in the inspector.
  a project can come from anyone, so its scripts never run in the page: `trailAsk` sends a job to a
  worker in a sandboxed frame with nothing but the language in it (`trailWorker`), one that runs past
  `RUN_MOST` is stopped, and the answer is read as plain numbers and text (`trailTaken`). project
  text in markup goes through `trailEsc`, and `jsArg` as an argument of an inline handler. a trail
  that fails by itself (`trailWrong`) gets a warning on its layer and a strip over its settings,
  with whichever repair works when tried: the entry's defaults, or the trail's own scripts.
  the code editor works on the open trail's entry or either trail script: Run (ctrl/cmd +
  enter) redraws from the edited text and writes nothing, Revert drops the edit. the round
  arrow in the top bar reads files changed elsewhere. the boxes and the inspector's text
  always show the saved files.
  `peptide trail-view <project.fraytools> [out.json]` prints the same data as JSON.
  the entities read are kept by date and size (`entities_read`), so opening, the check and a redraw parse a file once.
  Validate Project lists what `project_check` finds, with the ids scripts ask the library for that it lacks, and the first
  syntax error of every hscript file and frame script (`scripts_json` sends them, `hxErrorIn` reads them); an export says only
  what `project_check::check` finds. a project opens or saves with that list
  shown when the game would not load it. Publish stops on those errors.

the webview glue lives in `src/gui/` (see [`docs/PEPTIDE_DESIGN.md`](docs/PEPTIDE_DESIGN.md)
for the harness internals); there's no separate GUI crate anymore.

**the design system.** the app follows Apple's Human Interface Guidelines for macOS, Liquid Glass
included. the tokens and components are at the top and bottom of `src/ui/styles.css`;
the older rules are written against aliases of the tokens (`--paper`, `--clay`, `--muted`...), so
they follow the theme too. the rules:

- **two layers.** content (the stage, the timeline, code, lists) sits on solid surfaces (`--bg`,
  `--content`, `--raised`, `--well`). what floats over it is glass: menus, sheets, floating panels,
  the stage's trays. glass never goes inside content.
- **glass is a material**, not a colour: a tint, a blur that lifts the colour of what is behind it, a
  rim of light brightest top-left (`--rim`) and a sheen from the top (`--sheen`).
- **four glasses.** `--glass` for bars and trays, `--glass-panel` for panes of text, `--glass-thick`
  for menus and sheets, `--glass-clear` only over the running game.
- **one accent** (`--accent`), on the primary action's background, selection and the playhead.
  at most one prominent action per view, on the trailing edge. toolbars stay monochrome.
- **labels and fills** are one ink at fixed strengths (`--label` to `--label-4`, `--fill` to
  `--fill-3`, `--sep`), so they read on any surface. status colours (`--red`, `--yellow`,
  `--blue`, `--green`, `--orange`, `--purple`) double as the box kinds.
- **type** is macOS points, written as tokens, never raw pixels: `--fs-caption` 10, `--fs-label` 11,
  `--fs-callout` 12, `--fs-body` 13, `--fs-title3` 15, `--fs-title2` 17, `--fs-title1` 22, `--fs-large` 26
  (only zoom-scaled text and the home screen's display type sit off the scale). weights are SF's own, also
  tokens: `--w-regular`, `--w-medium` (controls), `--w-semibold` (labels, names), `--w-bold` (titles),
  `--w-heavy` (display only). section labels are sentence case, 11 semibold. every control inherits the
  app's font. monospace (`--mono`) only for code, values and frame numbers.
- **shape**: a 4pt grid; radii nest (inner = outer minus the gap): window 20, panel 12, control 8,
  small 6, pill. controls are 22, 28 or 34 tall. symbol buttons are borderless; fields are a fill
  with a hairline and an accent focus ring; switches and slider knobs turn to glass while held.
- **the editor's toolbar** has three groups: back and the library toggle with the animation's name
  (`edTitle`) leading, Draft / Live in the middle, the view toggles and Save / Export trailing.
  the stage preview and the converter use the same back button and groups.
- **pages without a stage** (the converter) sit on `--ambient`, a lit backdrop for their glass to
  lift: the converter's form is one glass sheet.
- **glass moves like a liquid**: a segmented choice (and a row of name-only `.pick-card`s) is one lozenge that
  stretches as it slides (`segSync`); a menu grows out of the point it was asked from; a control on glass swells and
  lights when pressed, where a solid one squashes. a panel dragged rides in a drop of glass (`dkCarry`, `dkLiquid`):
  the panel itself goes into `#dk-carrier`, laid out at the drop's own size and drawn at its own scale, so what is in it stays
  sharp and reflows as the drop goes from the docked size to the floating one (`sl.out`), hanging still in the middle while the
  glass stretches round it. a floating panel is carried the same way. over any place it can go it draws in to a small drop
  (`sl.big`, sprung on `g.over`), scaled down (`sl.k`). the room it left is a gap (`DK.gaps`) that closes as the panels beside it flow in. the
  places it can go are dark wells; held over one a moment, the panels there part and the gap is a pool of glass that
  the drop leans into (`dkGapOpen`); let go over one before that moment has passed, as a quick flick does, it opens then and the drop goes there. held over another panel's tabs, a tab opens there (`dkJoinOpen`) and the drop reaches up into it; let go there, it flows into that tab as the panel draws in to it. let go elsewhere, the drop fills the pool with the panel growing in it, and the panel is handed over at
  the size it is drawn at (`dkLet`); the glass stays hollow as it fades, so what is in the panel never goes out of sight. gaps move by
  their share of the column (`dkFlowApply`), so panels reflow for real and nothing is stretched; an emptied or filled
  column folds the same way (`DK.zf`). every flow is a critically damped spring from rest (`flowEase`). nothing bounces.
- **everything carried rides the same glass** (`lqLift`, with `lqPress` for the press that becomes a drag): a layer
  (its whole row, name and frames, carried up and down the lanes as the others part to make room; layers picked
  together go as one stack of rows), the picked keyframes on every layer at once (carried as one along whole frames,
  `keysLift`; let go they take the place of what is on those frames and leave empty frames where they were,
  `edKeysShift`, `edLayOver`) and a file of the library (it goes on any frame of a layer that takes its kind, a picture
  an image layer and a sound a script layer or its Sounds row, `libTakes`; over a picture already there it takes its
  place and pose). the glass is as thick as the drop is big (`thk`), so a keyframe's is a thin sliver and a panel's
  a deep lens. the caller says where it may go (`aim`), what letting go
  there does (`drop`) and what has moved under it (`stale`); the drop, its springs (`lqDropStep`) and the places it
  joins (`lqPlace`) are shared with the dock's carry. what a drop changes is a step of undo, and nothing on the page is
  selected as text while something is carried (`lq-busy`). a new thing that can be dragged uses `lqLift`, never its own
  ghost or drop line, so the motion stays one design as the editor grows.
- **resizing is held by a glass handle** (`DKG`, detached layout): a pill rides the gap under the pointer
  (`dkgOver`), stretches with its speed and tints when pressed (`dkgHold`), and the panels on either side squeeze
  like a balloon, trailing the pointer by its speed and springing back past their place on release (`dkgFrame`).
  none of it moves under reduced motion.
- **moves shown, not jumped** (`flipTake`, `flipPlay`): a change that redraws the timeline at once, undo and redo,
  slides each layer and keyframe still there from where it was to where it is now on the spring, and grows in each one
  that is new.
- **what a frame of glass costs**: each separate blurred piece has the graphics chip read the page back, however small it
  is, so the toolbar's groups share the strip's blur and nothing inside glass blurs again. a changing size is never a
  variable on the dock while it moves (that restyles all it holds each frame): `dkEdgeVar` hands it to the few things
  placed by it, and `dkLay` sets it for all once it settles. measure first and move after, never by turns in one frame.
- **liquid glass** (`lqDraw`): the drop and the gaps are one body in one shader. each is a rounded box and they are
  joined with a polynomial smooth minimum of their distance fields, so a filleted neck grows as they near, thins as they
  part and snaps. the join's reach shrinks while two still overlap, so they don't swell. holding the panel, the drop is a rim of glass round it
  (`hollow`); elsewhere it is clear and bends what is under it; the gaps are translucent glass over the live page, and so is the drop over any column that has moved
  since the page was pictured. on landing the two become one glass and let go of the panel.
- **the lens** (`src/lens.rs`): the dragged glass bends what is under it, the same on every system. a web
  view cannot read back what it painted, so as a panel is lifted the app takes a picture of the page at its own size, read off the main thread (`@@lens:snap`;
  WKWebView, WebView2 and WebKitGTK each have their own call) and hands it over at `peptidelens://snap/<n>` as RGBA
  rows. the liquid shader lays the stage's own canvas over it (it keeps moving) and bends the lot: the rim pulls in what
  lies past the edge, the middle magnifies a little, colours part at the rim, light catches the top edge. where the
  game lies under the glass the app hands over that part of each frame (`@@lens:game:`, `peptidelens://game/<n>`).
  `PEPTIDE_LENS_DEBUG=1` logs each picture and what was asked for.
- **the project's colours**: the open project's fighter or stage gives the app two hues (`tintFrom`, `--tint-a`/`--tint-b`)
  that the backdrop and the home veil take on; the glass keeps its own colour. the glass rim catches the pointer's light (`.glint`).
- **home's top** (`homeStage`): the library's newest stage plays behind the name and its newest fighter idles in front,
  each drifting with the pointer at its own depth, with the project opened last a press away. a library with neither
  keeps the wall of pictures.
- **moments**: a hit sends a ripple and sparks out from the fighter's chip with its damage rising off it (`fxHit`), a KO shakes the test
  page, and a conversion's pictures fly in and assemble before the fighter steps out (`convReveal`). all of it is
  skipped when motion is turned down (`MOTION_OK`).
- **feedback**: something finished is a toast (`toast(text, kind)`), not a dialog; a dialog is for
  a failure the user has to read or copy. the editor's console stays shut until an error (the check's
  or the game's) and comes back for each new one. Cmd+K / Ctrl+K opens the command palette (`cmdkAll`
  lists what it offers: places, project actions, panels, the stage's switches, every entity's
  animations and the project's files); a press held or a right click on undo / redo lists the steps (`histLabel`).
- **pop-up buttons**: a `<select>` opens the app's glass menu (`selOpen`), the chosen item ticked and laid over
  the button as macOS does; picking sends the select the usual `input` and `change` events, so write plain
  selects with an `onchange` and they get this for free.
  right-click menus and the panels menu (`ctxOpen`) take the same keys: arrows, Home / End, Enter, letters, Esc.
- **dialogs**: every `.overlay` is handled in one place (`DLG_CANCEL`, `dlgWatch`): Esc cancels where it can be
  left, Return presses the visible primary button, Tab stays inside, focus goes back after, and VoiceOver hears a
  dialog named by its `h2`. a new dialog adds its cancel to `DLG_CANCEL` and needs nothing else. reopened, setup is
  Settings (Cmd+, from the app menu, Ctrl+, elsewhere): every section at once, Cancel and Save.
- **window**: the app's window opens where it was, as large, and maximized if it was
  (`gui/window_place.rs`, kept as `peptide.window` beside the page's own preferences); a first window is
  1280 by 820 or what the screen has room for. a place on a screen that is gone is not used.
- **programs**: a program the app starts (the game, `curl`, a session) goes through `platform::no_console`:
  on windows one started without it opens a terminal window in front of the app.
- **about**: About Peptide (the app's menu, Cmd+K, a right-click on Home) shows the version and the open source Peptide is
  built on, each row a link. the list is read from `NOTICE.md` (`gui/about.rs`, `@@about`, `onAbout`), so a
  dependency is credited by adding it there.
- **focus**: keyboard focus is one accent ring on every control (`:focus-visible`); fields keep their own.
- **connection**: losing the game never blocks the app: the not-connected capsule shows the reconnect with Stop, and
  only a failed reconnect opens a dialog. the game a session was on is the game it boots again (`engineName`):
  closing SSF2 offers Boot SSF2, never Fraymakers.
- **motion**: three springs (`--spring`, `--spring-soft`, `--spring-bouncy`) and one ease (`--ease-out`, with `--dur-*`), sampled into `linear()` (beziers where an engine has none); script-run animations use the same curves via `ease(name)` and `moveBy`. menus and sheets grow out of where they open, segmented controls slide (`segSync`), presses squash and spring back, glass catches light under the pointer, panels that dock/float/open morph with FLIP (`dkFlip` when `DK.morph` is set, never during pointer drags or resizes), fresh lists stagger in (`stagger`), and `screenGo` transitions screens (while `showScreen` switches immediately for code that measures layout). everything checks `MOTION_OK()` or respects `prefers-reduced-motion`.
- **fighters on their own**: `@@sprite:<project>` returns the main entity's `stand` (the animation Fraymakers plays while
  a fighter stands; else its first) with its pictures and base costume, and `spritePlay` draws it at sixty frames a second
  on any canvas. the newest home card plays it, any other card on hover, and a finished conversion shows its fighter.
  a project with a stage and no character returns its scene instead (`stage_scene`): the animation its manifest renders
  it by, its camera box, and the backgrounds its stats list. `spriteScene` frames it as the game opens on it, and a stage's
  card shows that standing still and plays it on hover.
- **canvases** draw in the theme's colours: `tcRead` reads the tokens into `TC` and `TRAIL_PAPER` / `TRAIL_INK` /
  `TRAIL_MUTED`, and runs again when the theme changes. draw with those (`tcA(alpha)` for the ink at an alpha), never a
  literal colour, so light mode follows. box hues (`ED_HUE`) stay as they are.
- **appearance** is a pref (`peptide.look`, set in Settings > Appearance, `lookApply`): theme
  (dark, light, system), panels (detached: the stage fills the window and everything floats over it on
  glass, the toolbar, the side panes and the timeline between them (a pane's contents are see-through, so
  the stage shows through it, and each pane is shaped as a folder by `dkCut`: its tabs and buttons on a
  tab of glass, the bar beside them faint glass (a mask of css gradients: a picture is decoded apart from the page and blinks), the slot it is docked in, so a pane reads as
  something to pick up); the picture is centred in the opening they leave (`stageClear`), and in
  Live on macOS all of the game's picture shows sharp in the opening with a blurred, enlarged copy of it filling the
  stage behind the glass (`game_view::surround`). SSF2 draws at whatever size its window is, so it is asked for the
  opening's (`game_view::fit`, read by `airtap.m`) once the panels are still; Fraymakers draws one shape only, and what
  is left of the opening is the Live grid's colour; attached: the panes sit flush beside the stage with
  hairlines) and transparency (glass, or reduced: every glass solid, as the
  system's Reduce Transparency also does).

**double-clickable macOS app.** `./tools/make-app.sh` builds the `peptide`
binary and wraps it in `build/Peptide.app` -- a normal Finder app (name, dock
icon, the files it opens) with `peptide` as the bundle executable. it
ad-hoc-codesigns the bundle so Gatekeeper allows a locally-built app to launch,
then opens it on success (`--no-open` to just build). `build/` is git-ignored.

a `.fraytools` or `.swf` file is offered under Open With and stays with the app that opens it now.
on windows Peptide lists itself there for `.fraytools`, `.ssf` and `.swf` each time it starts
(`windows_keys` in `src/gui/ipc.rs`).

```bash
./tools/make-app.sh            # build + assemble build/Peptide.app + launch
./tools/make-app.sh --no-open  # build + assemble only (packaging / CI)
```

**Windows build.** `./tools/make-win.sh` cross-compiles `peptide.exe` into
`build/windows/` (prefers `cargo-xwin` for the MSVC ABI, falls back to
`mingw-w64`; prints the exact install command if neither toolchain is present),
or build natively on Windows with `cargo build --release`. the webview uses the
WebView2 runtime that ships with Windows 10/11.
WebView2 takes no page over about 1.5 MB handed to it as text, so there the page fetches its
script from the app (`ui_page`, `lens.rs` `SCRIPT_AT`); CI opens the app on Windows to check it.

**the app icon.** `assets/icon/peptide.svg` is the source; `tools/make-icons.sh` (macOS: Chrome,
`iconutil`, Pillow, `brew install llvm`) makes the rest beside it, and they are tracked so no build
needs those tools: `peptide.icns` goes in the Mac bundle (`make-app.sh`), `peptide.res` /
`peptide-res.o` are linked into the Windows `.exe` by `build.rs` (MSVC / GNU), `peptide-256.png` is
the window icon the app sets at runtime (`app_icon`, the taskbar on Windows and Linux), and
`make-linux.sh` stages it with a `peptide.desktop` entry. run it again after changing the svg.

---

## 4. the conversion pipeline

end to end, one `run_conversion` call does this (`crates/ssf2-converter/src/convert.rs`):

```
 .ssf file
    │
    ▼
[1] ssf::decompress              .ssf → raw SWF bytes
    │                            (.ssf = 8-byte header + zlib payload, OR a raw SWF)
    ▼
[2] swf_parser::parse            SWF → { version, symbols (id→class name),
    │                                    abc_blocks (raw ABC bytecode) }
    ▼
[3] detect_char_names            Walk `Main`'s constructor:
    │                            `self.register("characters", [self.getX(), …])`
    │                            → list of character ids to process. The id
    │                            comes from each method name (strip `get`,
    │                            lowercase). `Main`'s constructor is the
    │                            SSF's canonical "table of contents".
    │                            Fallback path (defensive, for one release):
    │                            enumerate `Main`'s instance `get*` methods.
    │                            (`--name` overrides; filename is the
    │                            last-resort fallback for misc.ssf-style SWFs.)
    │                            See §5.1 (and `git log` for the detection history).
    │
    ├─ (once) extract_costumes_to_temp:
    │     misc.ssf → ssf::decompress → swf_parser::parse →
    │     abc_parser::scan_all_costume_methods → temp costumes JSON
    │     (in-process; temp file deleted at end of run)
    │
    ▼  for each character id:
process_character():
    │
    ├─ api_mappings::reset_conversion_log()   start a fresh per-character log
    │
[4] extractor::extract           ABC → CharacterData {
    │                              attacks + hitboxes, stats, decompiled Ext methods,
    │                              frame scripts, ssf2→fm anim-map, ext_vars +
    │                              ext_var_inits, projectile_data (per-projectile
    │                              SSF2 physics + hitboxes from getProjectileStats()) }
    │                            (delegates to abc_parser + decompiler)
    ▼
[5] sprite_parser::extract_xframe_scale     root placement scale (logged; it is already in the
    │                                       art and boxes, so baseScale is size_multiplier)
    │
[6] sprite_parser::parse_sprite_boxes       SWF timelines → per-animation,
    │                                       per-frame collision-box geometry
    ▼
[7] image_extractor::extract_images         SWF bitmaps → PNG files + per-frame
    │                                       image PLACEMENT (full affine matrix) data
    │                                       + skew-bake on sheared placements
    ▼
[8] sound_extractor::extract_all_sounds     SWF audio → library/audio/*.wav
    │
[9] image_extractor::discover_projectiles_and_head_from_swf
    │                                       projectile clips, the effects the code asks
    │                                       for, and the picture the stats name
    ▼
[10] haxe_gen::generate          Writes everything but the fighter's script:
       │
       ├─ EffectAnimGuard::install(effect→primary-animation map)
       │   so all translate_ssf2_to_fm calls in this scope can resolve
       │   attachEffect("name") → match.createVfx(…) with the right animation.
       │
       ├─ HitboxStats.hx / CharacterStats.hx / AnimationStats.hx
       │   (+ .hx.meta sidecars, Script.hx.meta included)
       ├─ anim_splitter::split_animations  (jab→jab1/2/3/4, taunt→3 slots,
       │                                    aerial → active + land, strong → in/charge/attack,
       │                                    grab → grab/dash_grab/grab_hold/grab_pummel, …)
       ├─ entity_gen::generate_entity      → library/entities/<Pascal>.entity
       │   (every frame, no code; drops empty animations; jab-count-driven jab keep-list)
       ├─ <project>.fraytools  (fraytools_project)   + library/manifest.json (+ .meta)
       ├─ entity_gen::get_image_meta_guids → a .meta sidecar per sprite PNG
       ├─ palette_gen::generate_palettes_and_remap
       │     → costumes.palettes (+ .meta), palette_preview.png,
       │       then REWRITES <Pascal>.entity with paletteMap filled in
       ├─ entity_gen::generate_menu_entity      from the discovered head sprite
       ├─ for each projectile:
       │     ├─ <proj>.entity   (visuals + boxes + multi-state animations)
       │     └─ library/scripts/Projectile/<Pascal>{Script,Stats,HitboxStats,AnimationStats}.hx
       │        (Annie / aJewelofRarity convention: single Projectile/ dir,
       │        Pascal-cased filename per projectile)
       ├─ for each effect:
       │     └─ <effect>.entity   (image-only; one animation per inner FrameLabel,
       │                          or single `active` if no labels)
       ├─ generate_sound_entries  (per-WAV .meta sidecar)
       └─ conversion_stats.json
    │
[10b] emit::fighter              the fighter's Script.hx and one for each projectile and item
    │                            it declares (§5.3), code onto the entity's keyframes,
    │                            port_report.json
    │
[11] write_conversion_log        Snapshot api_mappings::snapshot_conversion_log()
                                 → <char>/conversion_log.json with:
                                   - character (the derived id),
                                   - unknown + ssf2_only counts (from the text passes;
                                     what the written scripts leave out is in
                                     port_report.json),
                                   - ssf2_source: { package_id, package_guid,
                                     source_method } (always present when
                                     `Main` exists); adds parent_normal_stats_id
                                     + note for transformations (Giga Bowser,
                                     Wario Man, bundles whose cData.normalStats_id
                                     mismatches the derived id),
                                   - validation_warnings (Tier 1 soft logs:
                                     empty stats/attacks, char_name not in
                                     declared roster, id ≠ filename stem).
                                 Used by the GUI "Unhandled Calls" popup.
```

three sub-systems are worth calling out:

- **ABC path** (`abc_parser` + `decompiler`): SSF2 keeps character *logic*,
  *stats*, *attack tables*, *projectile stats* and *costume data* inside AS3
  bytecode. `abc_parser` is a from-scratch ABC (AVM2) parser; `decompiler`
  reconstructs control flow (a CFG with proper if/else/while) and renders
  Haxe-like source.

- **SWF-timeline path** (`sprite_parser` + `image_extractor`): SSF2 keeps all
  *visual* and *collision* data in the SWF display list (`DefineSprite`
  timelines of `PlaceObject` / `ShowFrame` / `RemoveObject` tags). these two
  modules walk those timelines frame-by-frame and produce per-animation,
  per-frame, per-layer data structures.

- **rewriter pipeline** (`api_mappings::translate_ssf2_to_fm`): the text passes over decompiled
  code. no converted script comes from it: every fighter, projectile, item and stage is written by
  the native writer (§5.3). see [§5.5](#55-the-translation-pipeline-api_mappingsrs) for the
  exact order.

`haxe_gen::generate` and then `emit::fighter` write the *output* -- `main.rs` just
prepares the inputs and hands everything to them.

---

## 5. module-by-module reference

sizes are approximate (Rust LOC). modules are grouped by pipeline role. this is a map of what
each module does plus its real entry points; the code is the detail.

### 5.1 entry point & wiring

#### `convert.rs` (~715 LOC)
the in-process conversion entry point. `run_conversion` + `process_character` orchestrate the
run (`peptide convert` and the Peptide GUI both call `run_conversion(ConvertOptions)`).
`detect_char_names` walks `Main`'s constructor for `register("characters", [self.getX(), …])`
and derives an id per array entry (strip `get`, lowercase, preserve `_`: `getGigaBowser` →
`gigabowser`); sub-characters (Sheik, Giga Bowser, Wario Man) fall out as extra array elements,
with a `get*`-enumeration fallback if the walk comes back empty. `extract_costumes_to_temp`
pulls per-character costume data from `misc.ssf` into a temp cache. `process_character` runs
pipeline steps [4]–[10] for one character, wrapping each stage so a failure warns and continues
with a default. `run_tier1_validation` soft-logs warnings (empty attacks, all-default stats,
char_name not in the roster, Main.id ≠ filename stem) into `conversion_log.json ::
validation_warnings`. `write_conversion_log` writes `<char_dir>/conversion_log.json` (fields in
§4 step [11]).

#### `lib.rs`
`pub mod` declarations + the `run_conversion` re-export. every module is public so `src/bin/`
can `use ssf2_converter::*`. the crate is a library, no standalone binary.

### 5.2 SSF / SWF / mapping layer

#### `ssf.rs`
`decompress(data) -> Vec<u8>`: `.ssf` → raw SWF bytes. a `.ssf` is either a raw SWF
(`FWS`/`CWS`/`ZWS` magic, passed through) or an SSF-wrapped file: `u32 swf_len` + `u32
garbage_header_size` + zlib payload.

#### `swf_parser.rs`
`parse(data) -> SwfFile`: thin wrapper over the **`swf` crate** (Ruffle), returning `SwfFile {
version, frame_count, frame_rate, symbols, abc_blocks }`. **Note**: several downstream modules
re-run `swf::decompress_swf` + `swf::parse_swf` on the raw buffer instead of reusing this
(see [`docs/STATUS.md`](docs/STATUS.md)).

#### `mappings.rs`
JSONC loader for `mappings/*.jsonc`: `strip_jsonc` removes comments + trailing commas, then
`serde_json` parses. each accessor is `OnceLock`-cached: `character_animations()` →
`AnimationMappings`, `character_stats()` → `StatMappings`, `character_hitbox_stats()` →
`HitboxStatsMapping`, `api_commands()` → `ApiCommands`. an on-disk copy (working-dir,
next-to-binary, or repo root) overrides the `include_str!`'d default; malformed overrides warn
and fall back. `evaluate_stat_derivation` compiles `stats.jsonc :: derivations` expressions via
`fasteval` against the converted stats (so e.g. `aerialSpeedCap = max(air_mobility_raw,
aerial_friction) * 5.0`).

### 5.3 ABC (ActionScript bytecode) layer

#### `abc_parser.rs` (~2650 LOC -- largest module)
a complete AVM2/ABC parser written from scratch (constant pool, `Method`s / `Class`es /
`Trait`s / `Script`s / `MethodBody`s → `AbcFile`), plus semantic extraction tuned to SSF2's
code shape:
- **Stage A (stats / attacks / projectiles)** runs off `Main::get<X>()`. `extract_character`
  finds the bundle via `find_bundle_method`, runs `extract_attack_objects` /
  `extract_projectile_objects` / `extract_ssf2_stats`, and sets `derived_from` when
  `cData.normalStats_id` mismatches the name (drives the transformation banner). then Stage B
  walks the `<X>Ext` class (frame scripts, ext_methods, ext_vars + iinit inits) and `_fla.*`
  sub-classes. `extract_normal_stats_id` drives transformation detection.
- **detection / package metadata:** `extract_main_package_metadata` pulls `id`, `guid`, and
  the `characters` array (`Vec<(derived_id, method_name)>`) out of Main's iinit in one pass and
  feeds `conversion_log.json :: ssf2_source`. `derive_id_from_bundle_method_name` is the shared
  strip-`get`/lowercase rule.
- **shared plumbing:** `scan_method<V: AbcVisitor>` is the single AVM2 stack simulator behind
  `AttackVisitor` / `ProjectileVisitor` / `StatsVisitor` / `CostumeVisitor`.
  `scan_all_costume_methods` / `decode_costume_objects` recover costume tables from `misc.ssf`;
  `extract_xframe_name` maps internal frame methods to animation labels.

#### `decompiler.rs` (~2050 LOC)
turns ABC method bytecode into readable Haxe-ish source, rebuilding real control flow (well
past a disassembler). `build_blocks` splits into basic blocks; `BlockDecoder` / `StructuredDecoder`
reconstruct a CFG and recover structured control flow (`if`/`else`/`while`, short-circuit
`&&`/`||`, branch inversion); a short-circuit is a chain of `dup` + branch links whose grouping
is read off the jump targets (`combine_chain`: an `&&` link jumping to a later test closes an
and-group, an `||` link an or-group, a jump onto the very next test merges the two terms), so any
nesting reads; a chain whose
join block negates the kept value (`!(a && b) || !(c && d)`) or works on it (`now - (last ||
-999)`) is read as a VALUE, not the join's condition; a value-position `||`/`&&` renders as
`__or`/`__and` (the host's operators answer a bool, the source answers the operand it settled
on), defined beside the speed helpers in every preamble; a short-circuit `if` whose then-side
jumps forward over its else decodes the then-body up to the MERGE, not up to the else's start.
`Expr` / `Stmt` ASTs render via
`render_stmts` / `render_closure`;
`infer_activation_slots` / `rename_loop_counters` / `rename_locals_in_*` name locals. a
parameter's declared default (an AS3 `start = true`) is applied on the way in
(`with_param_defaults`: `if (argN == null) { argN = <literal>; }`), since the target's script
ignores a default written in the signature and a bare call read it as nothing (game and
watch's release timer was stopped where the source started it). a clip's own `currentLabel`
is the label the clip is on (`_currentLabel(self)`, off the script's label tables), while the
fighter's stance clip's is the animation.
`guard_loop_termination` appends `i = i + 1` to any `while (i < ….length)` counter loop whose
body doesn't advance the counter (SSF2 mutates arrays mid-iteration via `splice`); it only
touches loops missing the advance. `decompile_method` / `decompile_closure` are the entry
points; `lookup_api` is a small inline SSF2 → FM table used during decompilation, distinct from
the JSONC rewriter in `api_mappings`. a literal kept in a local stays in it, so a change made
through the local reaches every read; it is put back where it is read only when that is its one
read, outside any loop or closure (`inline_single_reads`).

inside `as_is` it writes ActionScript instead: the source's own operators and tests, brackets
only where precedence needs them, no host helpers, `new Vector.<T>()`, `as`/`is`, `super(...)` as
a call, every literal kept in its local, `x += v`, `else if`, a counted `while` as a `for`, `for in` / `for each`,
and locals declared where first written. `this.` is dropped before a call and before a member the
class or an ancestor in the package declares, unless a local or parameter has the name. a literal
or a `&&`/`||` test longer than a line is broken over lines. the loop guard the host form adds is
not used.
`statements` / `render_body` give a body this way, writes nothing reads left out; `as3_source`
builds each class from them, putting the field values a constructor or static setup sets first
back onto the fields.

#### `model/` (the source model)
reads a package once, in the source's own shape, for the native writer to translate (see
[`docs/CONVERTER_DESIGN.md`](docs/CONVERTER_DESIGN.md)). `SourceModel::read` gives every class
(superclass, fields, methods as trees, the frame scripts its constructor registers), every
symbol binding, and every sprite's frames and labels. `peptide ssf2 model <file.ssf> [class]
[method]` prints it.

its decompiler knows AS3 and nothing about either engine:

| file | job |
|---|---|
| `ast.rs` | the tree (`Expr`, `Stmt`, `Function`) and an AS3-like printer |
| `decode.rs` | bytecode (read with the swf crate's decoder) to basic blocks on a symbolic stack; a value left on the stack at a block's end reaches its successors through a join slot |
| `structure.rs` | blocks to `if`/loops/`switch`/`try`: loops from back edges to dominating blocks, rejoins from post-dominators (or the first block every continuing way reaches), `a && b` tests merged back into one condition |
| `tidy.rs` | folds join slots and temps back into `c ? a : b`, `a && b`, `a \|\| b`, gives loops their `while`/`do` form and switches their source values; each rewrite keeps evaluation order |

`tests/suite/source_model.rs` holds the bar: every class of a package reads with nothing
unreadable and no join slot left.

#### `compile/` (the native writer) and `runtime/`
`compile/native.rs` writes the model's trees as plain Fraymakers code: a class's fields become the
engine's state containers (a rollback puts them back), its methods and frame scripts the script's
functions, and every API call the engine's own. there is one path and no fallback: a statement
the writer has no plain form for is left out with a `// (not ported: <why>)` comment where it
stood and listed in that object's gaps; a writer failure that isn't a statement (a structural
problem) fails the conversion.

it writes code the way a person would: an operand is bracketed only where the host's own
operator order needs it (`binding`, which is not the source's: `%` binds tighter than `*` and
`&` than `==` there), an `else` holding one `if` is `else if`, and `x = x + v` is `x += v` when
`v` is one term. a call row that brackets a slot, `({0})`, gets the value bracketed only when it
needs to be.

it settles what it can before it writes. `compile/facts.rs` reads every class the project's objects
may run (the fighter's package, and the classes each borrowed clip or lent item reaches in its own)
and says which shared names, fighter stats and box stats any of them writes, what they ask of other
objects, and whether any turns a fighter metal. from that and the declarations:

| in the source | written as |
|---|---|
| a stat or shared name nothing writes | its declared value, or nothing |
| `getMetalStatus()` where nothing turns metal | false |
| a field that only ever holds the value it states | `var limit = 50;`, or its true or false in place |
| a costume colour against one written out | a test of `getCostumeIndex()` |
| a test known either way | the branch that runs; a call it would still make is kept |
| a speed, place or box stat | in this engine's units: `getYSpeed() - 3.9`, not `(getYSpeed() / 0.65 - 6) * 0.65` |
| a function whose every call was settled | nothing |

`runtime/` holds the API's tables and the skeletons every script is filled from:

| file | holds |
|---|---|
| `api_classes.jsonc` | the API's class surface as data: each class, what it extends, its members, getters and setters, plus `globals`. the writer resolves a name content inherits from an API class against it (`compile/runtime.rs` reads it) |
| `native_calls.jsonc` | each API call as the engine's code, what its value is, the `utils.hx` block it calls (`helper`) and the gap it leaves (`gap`) |
| `api_names.jsonc` | SSF2's API and SDK names against the ones output uses (`playFrame`, `GROUND_TOUCH`; a verb takes Fraymakers' name where Fraymakers has one). a package is read through it (`Runtime::read_package` renames the model first); the rename reports an entry that would merge two of content's names |
| `api_constants.jsonc`, `native_classes.jsonc`, `inert.jsonc` | the API's constants; Flash's classes the engine has its own version of; drawing calls this engine does nothing for |
| `attack_stats.jsonc`, `engine_animations.jsonc`, `events.jsonc`, `projectile_stats.jsonc`, `states.jsonc` | what declared stats, the source engine's own states, events, projectile stats and fighter states become |
| `engine.names` | the engine's own script globals; content's field, method or class by one of those names is written under another name |
| `native/*.hx` | the skeletons (`fighter.hx`, `projectile.hx`, `item.hx`, `object.hx`, `stage.hx`) and the blocks they take only where an object's code needs them (`fighter_rules.hx`, `fighter_tables.hx`, `object_rules.hx`, `stage_boot.hx`, `helpers.hx`, `utils.hx`, `classes.hx`, `floor.hx`, `touch.hx`, `refresh.hx`, `parts.hx`) |

the SDK classes every package bundles are answered by these tables and never emitted.

checks, in `tests/suite/`: `native_parses.rs` parses every `runtime/native/*.hx` and runs the rules in
it, `native_fighters.rs` and `native_projectiles.rs` hold converted fighters and projectiles to plain
scripts with no statement left out, `engine_calls.rs` holds every call they make to
`mappings/fm_api.jsonc` or the runtime tables. `verify.py`'s S1/C1 parse every script a conversion wrote.

#### `emit/` (each object's script)
`haxe_gen::generate` writes a fighter's art, entities (every frame, no code in them), stats and
sounds, then `emit::fighter` writes the fighter's script and one for each projectile and item it
declares, each its skeleton filled in. once the whole project is written, `compile/prune.rs` takes
out of each script every runtime function and plain value nothing it keeps names (its own code, its
engine hooks and every entity's frame code are where that starts). `port_report.json` beside the project lists what each
leaves out: `gaps` (the fighter's own), `projectile_gaps` (by entity), `items_without_own_code`,
`unplaced` (an animation no source frame shows or a source frame no animation shows),
`projectiles` and `box_writes`. a stage's is `gaps`, `objects` (each `{gaps}`), `projectiles`
(each `{gaps, unplaced}`) and `unplaced`. `tools/tests/gap_scan.py` tallies the gaps across the
installed game, so the next row to write is the one most content needs.

a stage's last step (`emit/flat.rs`) keeps a big picture of one colour as 8 pixels square, scaled where it is
shown: a light fading over the whole stage is a picture for each of its states, megabytes apiece once loaded.

a projectile (`emit/native_projectile.rs`): its classes' fields are the engine's state
containers, its methods and frame scripts the script's functions (the entity's keyframes call
them). the parts every projectile has (lifetime, costume, reflection, the source's fresh-hit
bonus) are `runtime/native/projectile.hx`, the source's floor touch is `floor.hx`, the functions
its code may need (an owner's attack stat, its owner's label, firing another projectile) are
blocks of `helpers.hx`, what its declared stats do each frame are the rows of
`runtime/projectile_stats.jsonc`, and fighter states are `runtime/states.jsonc`. a class of its
own (`classAPI`) runs as the object itself: its `initialize` as it starts, its `update` each
source frame. link's arrow is about 160 lines this way.

a fighter goes the same way (`emit/native_fighter.rs`, the same writer): its own class runs as
the fighter, the classes of the clips its animations show are its frame scripts (each class's
members its own), and its entity's keyframes call them. its script is `runtime/native/fighter.hx`
filled in; what the source's engine does around every fighter (a hit's hold, a throw's let-go,
one hit a source frame, freshness, refresh rate, an attack's start and end, items it holds,
attacks turned off by name) are the blocks of `runtime/native/fighter_rules.hx` its code needs.
what the source says of each animation is the animation's own metadata in `AnimationStats.hx`
(`getAnimationStatsMetadata()`): its label, its clip's class, the labels inside it, and for an
attack the attack and what it declares that this engine has no stat for (its boxes' as `boxes`),
written last (`native_fighter::write_attack_meta`). a stat named outright reads its field
(`attackStat("k", attackMeta().k)`). where it holds an item is a custom box on each animation
(`CUSTOM_BOX_A`, read with `getCollisionBoxes`). an attack turned off by name takes its animations
and declared `reenableTimer` at conversion. what other objects ask by a name worked out as they
run (an animation by label, an item's content, a clip's field) stays in `fighter_tables.hx`. a jump by label on the clip it shows goes to the animation that shows the label in
the clip of the one playing (`stanceJump`), and a jump in a clip several animations show stays in the one playing (a ground and an air version showing one clip whole only cross where the engine links them). a method nothing in the package names is a template's
leftover and is not written. what each field holds is learned from all its code before any of it
is written; a typed field keeps its type. each frame's code is its keyframe's code, written there
as it is (a frame other code calls by name stays a function its keyframe calls). keyframe code and
the script share one scope, but a rollback does not put a frame's plain variables back, so a clip's
fields are containers in the script like the fighter's own (a member two clips an animation shows
state the same way is one member under one name, unless its code comes out differently in each),
set to what they start at by its frame
code where the fighter comes to the clip: outright where one
attack's animation shows the whole clip and its code never jumps it, else unless the fighter was
showing that clip already (a loop or a jump between its labels keeps the clip it has). a frame's own
variables keep clear of the names the script defines, and hold nothing a later frame needs. a list
or map in a container is stored anew on each change, never changed in place (a rollback puts back
the value a container held, not what was inside it). what a clip listens for on
the fighter goes with the clip, as the source's does: the engine drops a listener added without
`persistent` as the animation changes, so a clip one animation shows listens that way for an event
heard while the animation plays (`runtime/events.jsonc` `heard_in_animation`). so does a clip shown
by animations the engine links at the same frame (a link-frames land or leave type in its animation
stats): the link drops the listener, and the engine's `LINK_FRAMES` event adds it again in the
animation linked to (`frame_links`). any other listener, and any on a clip several unlinked
animations show, stays until the fighter leaves the clip (`fresh_clip`). a root clip with nothing to run, whose frames only set its fields, answers
them by the label it shows. a jump to the frame it is on stays there (playing an animation again
from inside its own first frame would run that frame again, forever). a native fighter or
projectile plays its clip on into the next animation itself (`playOn`, a charge's base into its
attack), where the engine would end the move or hold the frame. what other objects' code asks of a fighter it publishes on its exports (its clips'
fields as containers, an attack started, a rocket, its attack's stats, its label). where
some class of the package reads another object's clip label, each native object publishes its
own (`__stanceLabel`, read with `stanceLabelOf`); where some class writes another object's
projectile stats, the writer sets one the engine keeps straight on it (`proj.updateProjectileStats`),
and each projectile publishes a setter for every other one (`proj.exports.__controlDirection.set(-1)`:
a switch of its steering, a stat it keeps, its lifetime). a field of the record an
event hands a listener is read as `runtime/events.jsonc` `record` says (a wall's side is the
structure type the engine's wall event carries: a wall on the object's left is a structure's
right side); one no record of the source's carries reads as nothing, as it does there.
a fighter's parts (named clips its code turns, cut from the animations' art) are each a vfx
riding it (`runtime/native/parts.hx`, `placeParts`). an effect named as it runs looks its art up
by name (`namedEffect`), and a clip it holds is sent to a label or frame with `effectLabel` /
`effectFrame` and tinted with `tintClip`; its costumes' colours are a table read from the
palettes the conversion writes. a field that only ever holds a new one of a class
`runtime/native/classes.hx` writes out (FrameTimer) is that class flattened under the field's
name (`soundLoop_tick()`), keeping only what the code uses. a row's optional argument is
`{,1}` (`native_calls.jsonc`). a clip an effect places that its holder's code turns (`fruitMC.chargingFruit.gotoAndStop(n)`)
is cut from the effect's art into an animation of its own on the effect's entity, made with the
effect and kept on its place (`withInners`, `innerClip`, `followInners`). an effect whose clip's own frames only turn
it (stop, jump to a label, take itself off) is kept, and each frame does what its frame's code
says (`keepCoded`, `runEffectCode`). every item is a custom game object carrying
`runtime/native/item.hx`'s SSF2ItemHandler: its state (free, held, thrown, gone), anyone picking
it up with grab and its own code throwing it on that holder's next attack (the holder plays its
throw stance, `item_throw_<way>`, and the item leaves the hand on the stance's `item_toss_frame`,
at its toss speed times the holder's tilt or smash multiplier and `item_toss_angle` up, both in
`mappings/character/stats.jsonc`), hits while thrown or
once its own code sets up its attack (writes its box stats or refreshes it) since its state last
changed, slows along the floor by its own `slideDecay` (a positive one keeps that share of its
speed each source frame, else it is linear friction), and the events it raises (`events.jsonc`
`item`; `itemTouch` is its box meeting another's, hit or not). each of its stances' labels is an
animation (`toss_spinRight`), and its own jumps go to the stance its state shows (`playStance`).
an item whose own code has no plain form carries the handler alone, and `port_report.json`'s
`items_without_own_code` says why. another object's code reads an item's state through what the
handler publishes (`__inItemState`), and `setColorFilters` is `colorFilters`.
what an item, a projectile or an enemy declares is its stats' metadata (`metadata` in its
`Stats.hx`, `emit::declare_in_stats`): another object's code reads a stat named outright as
`getMetadataSafely(o).k` (`getGameObjectStatsMetadata()`), and its own reads resolve at conversion. one
fired under a declaration its entity isn't written from takes that one on as it's fired
(`updateGameObjectStatsMetadata`). a stat its own code writes that the engine has no field for is
a variable of its own, so another object reads the declared value.
a top-level name a written script declares twice fails the conversion (`declared_twice`).
a class of the package's own that a field holds one of (`new InhaleController(this)`) is written out
under the field's name: its fields containers (`inhale__state`), its methods functions
(`inhale_update()`), its constructor `inhale_new()`, and a field it fills with the object itself is
`self`. one the code keeps several of (a field it pushes them onto, writes them into by index, or
fills with a list of them) is a record: `K_new()` makes it, its methods are functions handed it first
(`me`), its fields read straight off it, and a call that writes it (on `list[i]`, or a variable
holding one) works on a copy (`K_copy`) written back where it sits as a new list, so a rollback puts
the old one back; a `FrameTimer` inside a record is its record form (`classes.hx`).
copied powers: a fighter whose stats declare a `power` publishes `exports.__kirbyPower`: its name, its
own `files`, and what it declares there for another to make (`shots`, `items`, and the `arts` of its
effects; `effect` and `inner` where an effect has clips inside it its code turns). a fighter whose code
takes powers (`KirbyPower`, `getCurrentKirbyPower`) gets `fighter_rules.hx`'s `copy_power`: one it grabs
in its copy move goes inside it (full), an attack spits it out, a special or down swallows it. a
projectile its code fires that its package does not declare and another fighter's does is the power's:
it is not carried (`image_extractor::fighters_own`), and `powerShot(power.get(), name, x, y)`
(`utils.hx`) makes it out of the files of the one it copied, as `powerItem` and `powerEffect` make an
item and an effect. what a shared package lends any fighter (a capsule, a beam sword) is carried as
ever, and so is what a fighter that takes no powers borrows. a power may have no such projectile, so
what the code asks of whatever holds one is asked only while there is one (`plain::power_shots`). the
values such a shot reads off its owner by name are published whether or not the project itself asks
(`power_asks`). the copy move is read off its clip
(`native_fighter::copy_move`): the clip whose frame code takes the power is the move, the label over
that frame is where it swallows, the label over the frame that lets the one it holds out is where it
spits, the `xframe` its first frame sets says it is drawing one in, and the field the power is read
from gets the swallowed one's record.
a power it has no art for (a fighter from any mod, peptide's or not) still comes with a move:
`powerOf` has the swallowed fighter play its own `special_neutral` / `special_neutral_air` once,
unseen while it is held, and writes down each frame (the frame shown, its hitboxes with their numbers
and stats, the projectiles its code made, the speed it gave itself). when its code asks for a move it
has no animation for while it holds that power (`forceAttackAsked`), `borrowedMove` plays the
recording in its own art: it stays in its neutral special on its own body, the move's boxes hitting
with that fighter's stats and its projectiles fired as its own, and shows one of its own standard
poses (`borrowedPose`): `item_shoot` (`item_throw_air_forward` in the air) when the move makes
projectiles, else a tilt (an aerial in the air) toward where the move's hitboxes reach. the pose is
drawn, not played, so its own boxes and frame code stay out of it, and it's timed so its first
hitbox frame (`STRIKE_FRAMES`, read off the entity at conversion) lands on the move's first hit.
where the swallowed fighter lets it, the move runs its real frame code instead of the recording's
projectiles and speeds: every native fighter publishes `__moveCode(me, anim, frame)`, its neutral
special's frame code as one switch (read off its entity), played by `me`. the copier calls it each
frame of the move with itself as `me`; hitboxes are entity data, not code, so they still come from
the recording. a converted fighter's code is written against `self`, so its `moveCode` points its
script's `self` at `me` while it runs (`actAs`; what it leaves to a timer or a listener too, `asPlayed`)
and finds content through `ownResource`, so its own
projectiles and sounds still resolve. a mod made anywhere can publish the same one to be copied in
full, with no swap: its function takes `self` as its first parameter (the one playing the move) and
reads its own content through a script-level `var copiedChar = self;`. or it publishes the whole move
as one call, `__kirbyPower.start(me)`: the copier enters its neutral special, holds one frame (the
record's `art`, a sprite of the mod's own, else its pose where it lands its blow), calls `start` once
and takes only the hitboxes from the recording. the move is the mod's from there: its timers on `me`
(non-persistent, so a hit ends them with the move) fire the later frames, and its last one sends
`me` back to stand or fall, which ends the move. one that publishes nothing is played from the
recording.
nothing per fighter is written anywhere: the same rule copies any fighter.
a jump to a label inside another animation goes through `playLabelIn`, and that animation's
first frame's own code skips while it does (the engine runs the first frame as it starts an
animation; the source goes straight to the label). a named clip its clip places whose own code
only moves its own playhead is art drawn into the fighter's: a test of it reads the clips'
placements (`hasName()`), and turning its frames is a noted gap. a colour transform set on its
clip is one `RgbaColorShader` (`showTint`), Flash's classes are made as `native_classes.jsonc`
says, and the game's tick end is the end of its update.

### 5.4 extraction layer

#### `extractor.rs`
bridges abc_parser → the generator and owns the `CharacterData` struct (`attacks`, `stats`,
`animations`, `scripts`, `ext_vars`, `ext_var_inits`, `projectile_data`, `ssf2_to_fm_anim`,
`derived_from`; `derived_from` drives the transformation banner). key fns: `extract()` (drives
abc_parser, dedupes raw SSF2 names against FM names, seeds split sub-anims), `build_ssf2_to_fm_anim`
(via `animations.jsonc`), `convert_hitboxes` / `convert_stats` (field mapping via
`hitbox_stats.jsonc` / `stats.jsonc`), `expand_split_anim` (`jab`→`jab1..4`, `taunt`→up/down).

#### `anim_splitter.rs`
`split_animations(...)`: some SSF2 sprites pack several FM moves into one timeline split by
internal frame labels (a "Jab" sprite = jab1 → jab2 → jab3). the cut rules are **hardcoded
match arms** keyed on `anim_name` (aerial / strong / grab / jump / special / taunt / …),
derived by scanning the corpus' inner FrameLabels.

#### `sprite_parser.rs`
extracts **collision-box geometry** from SWF `DefineSprite` timelines. `parse_sprite_boxes`
produces per-animation, per-frame boxes (`BoxType` enum → `FrameBox` / `AnimationBoxData`);
`extract_xframe_transforms` recovers the root-MovieClip affine matrix; `find_collision_box_base_size`
measures the `CollisonBox_6` shape at runtime (note SSF2's internal typo "Collison"), finding it
by which box-typed instances actually place since the symbol isn't reliably named `CollisonBox`;
`matrix_to_box` / `matrix_to_itembox` turn a `PlaceObject` matrix
into an FM box; `split_jab` / `split_taunt` mirror `anim_splitter` so box and image splits stay
aligned; `apply_fallbacks` clones box data from a related anim (`stunned ← hurt`, `swim ← fall`,
…).

#### `image_extractor.rs` (~1970 LOC)
extracts the **visual sprites** and their **per-frame placement**. `extract_images` decodes
every `DefineBitsLossless` / `DefineBitsJpeg3` / `DefineBitsJpeg2` / `DefineBits` to PNG and builds `shape_to_bitmap` (skipping the
SWF null bitmap id `65535`) + `shape_pivot`. `build_anim_frame_images` walks each timeline
recording every placed image's world-space affine matrix (`FrameImageEntry`), every clip it
places flattened at any depth; a projectile's clips are read off `swf_timeline::frames`. `ImageLocalMatrix` does the SWF matrix decomposition (scale,
rotation via `atan2(b, a)`, flip as negative `sy`, `has_skew()`). `prerender_skewed_frames`
bakes sheared placements (which the `.entity` IMAGE symbol can't express) into fresh PNGs and
rewrites them as plain translations. `discover_projectiles_and_head_from_swf` finds projectile sprites
(`attack_idle` FrameLabel), the effects the package's code asks for by name
(`SourceModel::names_written`), and the menu head (the clip the stats name as `thumbnail`); see
AGENT_CONTEXT "per-projectile and per-effect entities".

#### `morph.rs`
a morphing shape is its start, its end and how far along a clip shows it on each frame. everything that
draws reads a package with `morph::read`, which puts a still shape of its own in place of each of those
states, so nothing else follows a morph. (saving goes through the raw package, which keeps its morphs.)

#### `sound_extractor.rs`
`extract_all_sounds(...)`: pulls `DefineSound` out of the SWF and writes `library/audio/*.wav`
(PCM 16-bit). `decode` turns any codec a package carries into samples: Nellymoser through
Ruffle's decoder, MP3 through `symphonia`, Flash's ADPCM by a decoder of our own. uncompressed
sound is copied across. `convert_to_ogg` writes a music track as Ogg Vorbis (`vorbis_rs`).
`decode_file`, `write_wav` and `write_float_pcm` do the same for a sound file an injection carries.

> the hand-rolled SWF tag walker (`parse_sounds`) could be replaced with the `swf` crate's
> `DefineSound` support (see [`docs/STATUS.md`](docs/STATUS.md)).

### 5.5 the translation pipeline (`api_mappings.rs`)

the text passes over decompiled code. no converted script comes from here: every script is the
native writer's (§5.3). `translate_ssf2_to_fm(code)` is the single entry every block of decompiled
Haxe passes through. the fixed order:

1. **`remove_readiness_guards`** -- strip `if (SSF2API.isReady())` wrappers, inline the body.
2. **`double_frame_counts`** -- 30 → 60 fps scaling via `commands.jsonc :: frame_params`; runs
   before the rename pass so SSF2 field names still match (see [§7](#7-30--60-fps-doubling)).
3. **`apply_call_splits`** -- fan out SSF2 umbrella calls (`updateAttackStats`) into multiple FM
   calls per `commands.jsonc :: call_splits`; bracket- and comment-aware; unmapped fields become
   `// TODO:`, `skip_if_value` matches drop silently.
4. **literal `replacements`** -- ordered find/replace from `commands.jsonc :: replacements`
   (order matters).
5. **`call_rewrites`**, then **`regex_replacements`** -- `commands.jsonc :: call_rewrites`
   rewrites a call from its parsed arguments (brackets and strings balanced, nested calls
   rewritten too); `regex_replacements` covers what is not a call (arg-dropping, dispatch on a
   literal). a rule that reads a call's arguments belongs in `call_rewrites`: a regex over nested
   arguments stops at some depth and misses an indexed receiver.
6. **`rewrite_attach_effect_calls`** -- `attachEffect(...)` → `match.createVfx(new
   VfxStats({…}), self)`. `build_vfx_head` emits a `global_vfx_map` constant route or a
   per-character `getResource().getContent(...)` route; per-prop translation via `commands.jsonc
   :: attach_effect_props` (`Simple` renames, `Detailed` 1→N `expand_to`, `todo`).
7. **`strip_last_frame_end_animation`** -- drop the redundant `self.endAnimation();` on the last
   frame.
8. **`comment_out_unknown_calls`** -- `ssf2_only` names → `// [SSF2-only: NAME]`, counted into
   `ConversionLog::ssf2_only`. also records any `.NAME(` absent from every `commands.jsonc`
   section into `ConversionLog::unknown` (drives the GUI "Unhandled Calls" popup).

### 5.6 generation layer

#### `haxe_gen.rs` (~3500 LOC)
writes everything of the character package but the fighter's script (pipeline step [10]). it
installs the `EffectAnimGuard` (effect → primary-animation map), counts the populated jabs
(`count_populated_jabs`: `populated_jabs == 2` keeps `jab3` as an allowlisted empty
placeholder), and runs the stat-scaling wrappers (`ssf2_gravity_to_fm`, …) that route every
value through `stats.jsonc :: multipliers`. it emits the three character stats files via
`generate_hitbox_stats` / `generate_character_stats` / `generate_animation_stats`; `Script.hx`
is `emit::fighter`'s. `generate_manifest` writes `library/manifest.json`. `identity.rs` then settles what the
project is called and filed under: the name is the fighter's declared `displayName`, and the id
is the package's own unless the game's roster lists that id under a different name (a mod built
into another fighter's slot), in which case the project is made aside and filed under the
fighter's name as an id, with its own guids, so it installs beside the fighter it borrowed from.
without the installed game at hand the declared id stands; `--id` and `--display-name` override. the
`generate_projectile_*` fns pull real values from `getProjectileStats()` data via
`best_match_projectile_data`. `generate_sound_entries` writes per-WAV `.meta` sidecars, and
`script_meta` emits the `.hx.meta` sidecar variants.

#### `entity_gen.rs` (~2700 LOC)
builds the Fraymakers `.entity` JSON. `generate_entity` / `generate_entity_with_palette` write
`library/entities/<Pascal>.entity`; `double_keyframe_lengths` doubles every keyframe `length`
for 30 → 60 fps ([§7](#7-30--60-fps-doubling)); an empty-animation drop pass removes IMAGE-empty
anims except a `populated_jabs`-driven `keep_empty` allowlist. the fighter entity keeps every
frame and carries no code (`emit::clock_entity` writes each frame's code onto its keyframe).
`generate_menu_entity` builds the head entity (`full` / `css` / `icon` / `stock` / ten `hud*`
variants); `generate_projectile_entity` handles multi-state projectiles (anim names from inner
FrameLabels, else the FM template trio), with the clip's frame scripts on its keyframes for a
stage and none for a fighter's projectile (`runtime_runs_frames`: its script's keyframes are
written by `emit::fighter`);
`generate_effect_entity` emits one image-only `.entity` per effect.
`box_type_to_fm` & friends do the SSF2-box → FM-layer mapping (table in `AGENT_CONTEXT.md`).
COLLISION_BOX and IMAGE rotation both use the CW-positive, 0-360-normalized convention (no
negation, matching SWF's `atan2(b, a)`).

#### `palette_gen.rs`
`generate_palettes_and_remap(...)`: `build_from_ssf2` is the real path (uses `misc.ssf` costume
tables, ~15 costumes); `build_from_sprites` / `kmeans` / `rotate_hue` is the fallback (k-means
from idle-sprite pixels + hue-rotated team variants; an import keeps the art's own most used
colours and the one costume instead, since the game swaps exact colours and made-up costumes
are not the package's). a conversion that finds a table without the fighter in it warns that the
costumes were made from its art. `build_output` writes `costumes.palettes`,
its `.meta`, and the preview PNG. the conversion's last step
(`write_previews`) first gives colours the game would take for one another keys of their own in the
table and the art (`keys_apart`: an `RG_MAP` palette is looked up by red and green alone, and a
see-through pixel is read less exactly), then gives each palette file its preview: the art of every entity that wears
the palette (the fighter, its menu art, its projectiles), in the colours it is stored in. each
such entity gives its picture showing the most palette colours, then whichever picture adds the
most colours not yet shown joins until every colour that art shows is on the sheet.

#### `fraytools_project.rs`
`generate_fraytools_project(char_name)`: the `<name>.fraytools` descriptor, including the
default collision-box layer preset (hitbox / hurtbox / grabbox / counterbox / reflectbox /
ledgegrabbox / holdbox / absorbbox / custom × 3) and the `frame_rate: 60` / `paletteShaderMode:
"RG_MAP"` settings.

#### `uuid_gen.rs`
`det_uuid(seed)` -- RFC-4122 **UUID v5** (SHA-1 namespace). every GUID is
`det_uuid("{char_id}::{context}")`, which is what makes conversions reproducible.

### 5.6b debug environment variables

env-gated diagnostics on the normal `peptide convert` / `peptide ssf2 stage` runs, no
rebuild or special binary needed:

| Variable | Effect |
|---|---|
| `PEPTIDE_STAGE_DEBUG` | stage parse trace: per-instance art walk, plane map, element emission (`[bg-emit]` name/frames/canvas/holds), placement modifiers (clip_depth/blend/cxform), platform + faller extraction |
| `PEPTIDE_DUMP_CLASS=<name>` | decompile every instance method of an AS3 class in the input |
| `PEPTIDE_CLIP_TAGS=<ids>` | raw timeline dump of a sprite (frames, labels, PlaceObject depth + ratio) |
| `PEPTIDE_DUMP_SHAPE=<ids>` | a shape's bounds + fill styles, gradients with stops + matrices |
| `PEPTIDE_DUMP_BMPS=<ids>` | write bitmaps to `/tmp/bmp_<id>.png` |
| `PEPTIDE_WALK_TRACE=<substr>` | trace clip placements whose name/symbol matches during the stage walk |
| `PEPTIDE_DUMP_ANIM_LABELS` | each character source animation's internal frame labels + content-switch frames |
| `PEPTIDE_BG_INLINE` | force backdrop elements baked into the stage layer (debug/diff aid) |

### 5.7 diagnostic binaries (`src/bin/`)

**reverse-engineering / debugging tools**, separate from the conversion, each its own executable
in `build/release/`. useful when a conversion looks wrong. the everyday SWF-inspection set:

| Binary | Purpose |
|---|---|
| `dump_sprites` | List every `DefineSprite` symbol in a SWF |
| `dump_images` | List all extracted bitmaps |
| `dump_image_placement` | Per-frame `PlaceObject` data for a named sprite |
| `dump_collision_box` | Collision-box geometry for an animation |
| `dump_shape_bounds` | Measure the true bounds of the `CollisonBox` shape |
| `dump_shape_origins` | Shape origin offsets |
| `dump_pivots` | Pivot points |
| `dump_frame_labels` | Frame labels inside a sprite timeline |
| `dump_raw_frame` | Raw tag dump for one frame |
| `dump_inner_sprite` | Inspect a nested (effect) sprite |
| `dump_proj_states` | Projectile state discovery |
| `dump_stage` | Stage / root timeline inspection |
| `dump_costumes` | Costume tables from `misc.ssf` |
| `dump_trail_matrices` | Trail-effect matrix inspection |
| `check_shape_bitmap` | Inspect a shape's bitmap fill + fill matrix |
| `what_is_id` | Identify what a numeric SWF character id refers to |

plus a few corpus-audit bins for constructor-walk and sub-character work:
`audit_main_iinit`, `decompile_main_iinit`, `dump_main_class`, `diff_inline_vs_bundle`.

typical use: `./build/release/dump_image_placement ../ssf2-ssfs/mario.ssf "FAir_42"`.

---

## 6. mapping files (`mappings/`)

most of the converter's *behaviour* is data -- JSONC files loaded at runtime
with `include_str!`'d defaults as a guaranteed-valid fallback. edit these
files (the JSONC, not the Rust source) to tune the conversion. they live in
`mappings/` at the repo root.

### 6.1 `mappings/commands.jsonc` (universal SSF2 → FM API conversions)

sections, in the order they're applied by `translate_ssf2_to_fm`:

- **`replacements`** -- ordered literal find/replace pairs. ORDER MATTERS.
  covers the bulk of SSF2 → FM API renames (`self.self.` → `self.`,
  `.endAttack()` → `.endAnimation()`, `.setXSpeed(` → `.setXVelocity(`,
  `SSF2API.print(` → `Engine.log(`, hitbox field renames like `direction:` →
  `angle:`, etc.).
- **`call_rewrites`** -- `{ call, receiver?, args?, template, note? }`. `receiver` is `any`
  (default), `self` or `none` (a bare call); `args` the count it applies to. the template takes
  `{recv}`, `{1}`.., `{args}` and `{1.name}` (a field of an object-literal argument; the rewrite
  skips a call where the field is missing).
- **`regex_replacements`** -- `{ pattern, replacement, note? }`. compiled
  once into a `OnceLock` cache; bad patterns log a warning and are skipped.
  used for cases the literal table can't express (arg-dropping, arg-aware
  dispatch). a pattern built at run time elsewhere in the converter goes through
  `crate::dyn_re`, which compiles each distinct pattern once per process.
- **`call_splits`** -- map of `<source_method>` → `{ fields: { <ssf2_field>
  → <"target_method.fm_field"> | { target?, value_map?, skip_if_value?,
  todo? } } }`. drives the fan-out of SSF2 umbrella calls into multiple FM
  target methods (currently `updateAttackStats` → `updateAnimationStats` +
  `updateHitboxStats`). fields sharing a target method are GROUPED into a
  single combined call. fields with no mapping become `// TODO:` comments
  above the emitted calls.
- **`attach_effect_props`** -- map of `<ssf2_prop>` → `"fmPropName"` |
  `{ target?, expand_to?, todo? }`. drives the inline translation that
  injects translated fields into `new VfxStats({…})`. `expand_to` lets one
  SSF2 prop become several FM props (e.g. `parentLock` →
  `relativeWith` + `resizeWith` + `flipWith`).
- **`global_vfx_map`** -- `<effect_name>` → `<GlobalVfx constant name>`.
  names listed here are rewritten to `spriteContent: "global::vfx.vfx",
  animation: GlobalVfx.<C>` instead of the per-character resource lookup.
- **`frame_params`** -- `[{ kind: "call" | "field", name, arg?, isframe,
  sentinel? }]`. drives 30 → 60 fps doubling. `kind: "call"` doubles the
  literal at positional arg index `arg` of every `name(...)` call. `kind:
  "field"` doubles the literal that follows `name:`. only entries with
  `isframe: true` are doubled; values ≥ `sentinel` are left alone (e.g.
  255 / -1 "no override" sentinels for hitStun).
- **`passthrough_fm_apis`** -- `[{ name, note? }]`. names listed here are
  "known FM API calls" -- left untouched and suppressed from the
  `conversion_log.json :: unknown` stream.
- **`ssf2_only`** -- `[{ name, note? }]`. names listed here have no FM
  equivalent -- every call site gets replaced with
  `// [SSF2-only: <name>] <original>` and counted in `conversion_log.json
  :: ssf2_only`.

### 6.1b `mappings/character/animation_template.jsonc`

the Fraymakers animation set with its props (`AnimationStats.hx`). every attack's animation
plays on through a landing (`landType:LandType.NONE`, `attacks_keep_on_landing` in
`generate_animation_stats`): the source's engine never ends an attack because the fighter
touched the ground, the move's own code lands it. the attack's declared stats are its
animation's own, as `runtime/attack_stats.jsonc` maps them.

a projectile's declared steering (x slowdown, homing, stick influence, stick aim, rotation) and trail are code
in `runtime/projectile_stats.jsonc`: each row its stats take writes its variables and a named
function into the projectile's script, gathered in `flyByStats()`, which its `update()` calls every
frame it flies. a row is left to the projectile's own code where that code writes the stat as it
flies (unless the write only turns it on and off), or another declaration sharing its clip states
one otherwise.

an attack's `code` rows in `runtime/attack_stats.jsonc`, and the source's own states in
`runtime/engine_animations.jsonc`, keep the timer in the timeline: the per-frame function and its
variables go into the fighter's script once, and each animation's first frame sets the attack's
values and starts a timer on that function (`chargeMost = 40; ... chargeTimer =
self.addTimer(1, -1, chargeAttack, { persistent: true });`). the function takes its own timer off
once another animation plays.

### 6.2 `mappings/character/animations.jsonc`

```jsonc
{
  "ssf2_to_fm":     { "stand": "stand", "a_air_forward": "aerial_forward", ... }
}
```

- `ssf2_to_fm` is the primary table; used everywhere SSF2 anim names need
  to become FM anim names (extractor, sprite_parser, image_extractor,
  haxe_gen).

### 6.3 `mappings/character/stats.jsonc`

drives **every value** in `CharacterStats.hx`. sections:

- **`field_keys`** -- `<fm_field>` → `[<ssf2_key>, …]`. ordered list of
  SSF2 keys to try when extracting an FM stat (the first matching key wins).
- **`multipliers`** -- `<name>` → `{ divisor, target, floor }`. applied as
  `(raw / divisor * target).max(floor)`. referenced by the `scale("name",
  v)` wrappers in `haxe_gen.rs` (gravity / speed / jump / walk / dash /
  air_friction).
- **`offsets`** -- `<stat>` → integer offset added after extraction (used
  for `max_jumps + 1` to bridge SSF2's midair-jumps count and FM's total-
  jumps count).
- **`derivations`** -- `<stat>` → expression string. compiled once with
  `fasteval` (built-ins `max` / `min` plus our `clamp(x, lo, hi)`);
  evaluated against the already-converted stats exposed as variables. used
  for `shortHopSpeed`, `aerialSpeedCap`, etc.
- **`constants`** -- `<field>` → raw JSON value. emitted Haxe-literally for
  fields the converter derives from no SSF2 source (ECB, camera box,
  shield 9-slice, voice IDs).

### 6.4 `mappings/character/hitbox_stats.jsonc`

```jsonc
{
  "fields": [
    { "fm_field": "damage",          "ssf2_keys": ["damage"] },
    { "fm_field": "angle",           "ssf2_keys": ["direction", "angle"] },
    { "fm_field": "baseKnockback",   "ssf2_keys": ["power", "kbConstant", "weightKB"] },
    { "fm_field": "knockbackGrowth", "ssf2_keys": ["kbGrowth"] },
    { "fm_field": "hitstop",         "ssf2_keys": ["hitLag", "hitstop"], "isframe": true },
    { "fm_field": "selfHitstop",     "ssf2_keys": ["selfHitLag"],       "isframe": true },
    { "fm_field": "hitstun",         "ssf2_keys": ["hitStun", "hitstun"], "isframe": true }
  ]
}
```

per FM hitbox field, the converter takes the **max** over all listed SSF2
source keys (an absent key counts as 0). `isframe: true` flags the field as
a frame count → it gets doubled for the 30 → 60 fps move. this same canon
is used by `entity_gen` (character hitboxes), `haxe_gen`
(`generate_projectile_hitbox_stats`), and `extractor::convert_hitboxes`
(single source of truth across the codebase).

`flags` gives a true-or-false stat an engine field and value, `same` a stat both state alike, `named` a hit's
sound and effect (an effect only where the package has its own: one of the game's is the engine's own), `stun`
a count of frames that is a field here, and `ssf2_stats` lists the stats the source's boxes have (any other does nothing there). a stat in `no_counterpart` goes into the
box's metadata, which code reads back; a write of one, or of a stat no table names, is a gap in
`port_report.json`, and so is one declared with a value (not `false`, 0 or -1), unless `unsaid` lists it:
those lose nothing a player would miss. attacks (`runtime/attack_stats.jsonc`, whose `elsewhere` names what other
code reads) and projectiles (`projectile_tables.jsonc`) are told the same way. `shieldDamage` is worked out (`mappings.rs`, `shield_share`): the source's amount
over the box's damage is `shieldDamageMultiplier`. so is `bury` (`Bury::fields`): the source's one
count of frames is the engine's bury type, base and scaling.

---

## 7. 30 → 60 fps doubling

SSF2 plays at 30 fps; Fraymakers at 60 fps. to preserve playback speed,
every frame-count value must be doubled. the converter does this in **two
unified places** (a project kept in SSF2 halves its timelines back on import:
see **SSF2 frame rate** in §3):

1. **Timeline lengths** -- `entity_gen::double_keyframe_lengths` doubles the
   `length` field of every keyframe (LABEL, FRAME_SCRIPT, COLLISION_BODY,
   COLLISION_BOX, POINT, IMAGE) right before the entity JSON is finalized.
   Fraymakers timelines are laid out purely by sequential keyframe length, so
   doubling every length doubles every layer's span and every keyframe's start
   position in lockstep -- image, collision-box, frame-script and label layers
   can never fall out of sync.

2. **Frame-count arguments / fields in code** --
   `api_mappings::double_frame_counts` doubles specific literal arguments
   and object-literal fields based on `commands.jsonc :: frame_params`. two
   helpers do the work:
   - `double_int_after_marker(code, "name:", skip_at)` for `kind: "field"`.
   - `double_call_arg(code, "fn_name", arg_idx, skip_at)` for `kind:
     "call"` -- bracket-depth-aware so commas inside nested calls / arrays /
     objects don't miscount.

   runs **first** in the translation pipeline so SSF2 field names still
   match the `frame_params` entries (the literal `replacements` pass below
   it renames `hitStun:` → `hitstop:`, etc.). it covers every script that
   still goes through `translate_ssf2_to_fm` (§5.5).

3. **Speeds a script states or reads** -- a stat is scaled once, in its table, but a
   script's own `setXSpeed(26)` is source pixels per source frame, and copied verbatim it
   runs about 1.5x too fast against everything the stats drive (a bolt reaches its target
   frames early). `api_mappings::speeds_cross_the_boundary` runs first in
   `translate_ssf2_to_fm`: a write goes through `__sv(v)`, a read comes back through
   `__isv(..)`, zero is left alone, and the script's own arithmetic and comparisons stay in
   the units its author wrote. the helpers sit in every text-path projectile preamble: one rule for
   every script, a speed kept in a variable included. the helpers carry the whole conversion
   (`api_mappings::speed_boundary_helpers`): a write crosses by `velocity_scale`, a read by its inverse,
   and the decompiler leaves every number as the source wrote it, so a speed read back, kept
   in a local and written again comes out as it went in (measured with `tools/trajectory.py`:
   ganondorf writes -23 and both engines record -21.4, one step of gravity taken off).
   a y write goes through `__svy`, which adds one source frame of gravity (1.5 of this engine's
   steps): the source adds its gravity to a speed a script sets before it moves on it, this
   engine moves on the value as set, and without the step every scripted rise ran a source
   frame's worth higher (simon's swing bottomed 15 px short of the floor it lands on). an x
   write goes through `__svx`: a nonzero one on the floor under a held direction carries one
   source frame of the walk's acceleration (the x side of the same step: bowser's scripted 2
   reads 2.5, its cap, on the very next source frame), and a zero written on the floor holds
   (`__xHold`: the source's walk does not accelerate from a scripted zero; this engine walks
   the fighter after the update whatever the speed, so the hold pins the position until the
   next write or animation).
   `air_ease` is a cap on the downward speed, in the source's units: an animation starts with
   the value its attack declares, a frame script's write replaces it, 0 and -1 are none, and
   `__applyAirEase` in `update` clamps the y velocity to it every frame.
   a position a script states is in the source's pixels and crosses through `__sp` (the size
   scale; `__isp` for a read): a `setX/setY` write and a `getX/getY` read of any object go
   through the pair in the same pass, so a nudge of 3 source pixels moves 3.9 here and the
   script's own arithmetic and comparisons stay in the source's units; a projectile offset
   the `fireProjectile` call states goes through it too (a declared one is scaled when read),
   so pikachu's cloud sits where the source puts it and its bolt lands on the source's frame. a label names a split only when one clip
   carries that label (`_jumpLabel`'s fallback); a name several clips use resolves within the
   playing clip as the script runs.

4. **HitboxStats.hx and projectile-hitbox values** -- `entity_gen` and
   `haxe_gen::generate_projectile_hitbox_stats` both consult
   `hitbox_stats.jsonc :: isframe` to decide which extracted hitbox values
   to double (hitstop / hitstun / selfHitstop, with sentinel handling for
   the 255 / -1 "no override" values).

---

## 8. input format: SSF2 `.ssf`

summary of what the code assumes -- full detail in
[`AGENT_CONTEXT.md`](AGENT_CONTEXT.md).

- a `.ssf` file is a **renamed/SSF-wrapped SWF (Flash)**. `ssf.rs` unwraps it.
- **character logic, stats, attack tables and costume data live in AS3 bytecode**
  (`DoABC` tags) -- parsed by `abc_parser`, decompiled by `decompiler`.
- **sprites, animation timelines and collision boxes live in the SWF display
  list** -- `DefineBitsLossless` / `DefineBitsJpeg3` / `DefineShape` /
  `DefineSprite` tags with `PlaceObject` / `ShowFrame` / `RemoveObject` --
  parsed by `sprite_parser` / `image_extractor`.
- the roster is detected by **walking `Main`'s constructor** for its
  `register("characters", [self.getX(), …])` table (see §4 / §5.1); each
  character's stats/attacks/projectiles come from the matching `Main::get<X>()`
  bundle method (Stage A) and its behaviour code from the per-character `XxxExt`
  AS3 class where one exists (`MarioExt`, `FoxExt`, … -- Stage B). sub-characters
  sharing an Ext class (Sheik shares `ZeldaExt`) still appear as their own
  `Main::getSheik` bundle, so the constructor walk picks them up.
- animation sprites are named `{char}_fla.{AnimLabel}_{index}` (e.g.
  `mario_fla.FAir_42`).
- collision boxes are a square shape (`CollisonBox_6` -- note SSF2's internal
  typo) scaled/positioned by a `PlaceObject` matrix; box *type* comes from
  the instance name (`attackBox` → hitbox, `hitBox` → hurtbox, `grabBox`,
  `touchBox`, `ledgeBox`, `reflectBox`, …).
- SWF matrices use fixed-point components; translations are in **twips**
  (÷20 = pixels). both SSF2 and Fraymakers use **y-down** screen coordinates,
  so no vertical flip is needed.
- both SWF (`atan2(b, a)`) and Fraymakers use **CW-positive rotation** -- the
  converter does NOT negate; it normalizes to `[0, 360)`.
- costume data is in `misc.ssf` → `Misc.as` → `getCostumeData()`: ~15
  costumes per character (Red / Green / Blue / Default + ~11 alts), each
  with parallel `colors` and `replacements` arrays.

---

## 9. output format: Fraymakers character package

entity files and the per-character scripts subdir are named after the
character in **PascalCase**, derived from the `Main::get<X>` method name
(`getMario` → `Mario`, `getBandanaDee` → `BandanaDee`, `getWario_Man` →
`WarioMan`, `getgameandwatch` → `Gameandwatch`) by the `pascal_form` rule.

for the single-character SSF `mario`:

```
characters/mario/
├── mario.fraytools                       Fraymakers project file (project settings only)
├── conversion_stats.json                 debug summary of the run
├── conversion_log.json                   unhandled / SSF2-only counts + ssf2_source + validation_warnings
└── library/
    ├── manifest.json (+ .meta)            ← one type:"character" entry + AI + per-projectile entries
    ├── costumes.palettes  (+ .meta)        15 SSF2 costumes as FM palettes
    ├── entities/
    │   ├── Mario.entity                    main entity, PascalCase = character id
    │   ├── Menu.entity                     full / css / icon / stock / hud variants
    │   ├── <projectile>.entity             one per discovered projectile
    │   └── <effect>.entity                 one per discovered VFX sprite
    ├── sprites/
    │   ├── *.png                           extracted frame bitmaps
    │   ├── *.png.meta                      GUID sidecar per PNG (entity refs the GUID)
    │   └── palette_preview.png (+ .meta)
    ├── scripts/
    │   ├── Mario/                          <Pascal>/
    │   │   ├── CharacterStats.hx           movement physics
    │   │   ├── HitboxStats.hx              per-attack hitbox data
    │   │   ├── AnimationStats.hx           animation flags
    │   │   ├── Script.hx                   the fighter, as plain Fraymakers code
    │   │   └── *.hx.meta
    │   └── Projectile/
    │       └── <Pascal>{Script,Stats,HitboxStats,AnimationStats}.hx (+ .meta)
    └── audio/
        ├── *.wav                           extracted sounds (PCM 16-bit), flat for single-char
        └── *.wav.meta                      per-sound content sidecar
```

### multi-character SSFs

`zelda.ssf` (Zelda + Sheik), `bowser.ssf` (Bowser + Giga Bowser), and
`wario.ssf` (Wario + Wario Man) each emit **one shared project**
containing both characters as peer entities -- a forward requirement for
Fraymakers' future transformation API, which needs both forms in one
project to swap between them at runtime. for `zelda.ssf`:

```
characters/zelda/
├── zelda.fraytools                       one project for both characters
├── conversion_log.json                   project-scoped, characters:[…] array (per-char ssf2_source)
└── library/
    ├── manifest.json (+ .meta)            TWO type:"character" entries (zelda + sheik), namespaced ids
    ├── costumes.palettes  (+ .meta)        Zelda's (constructor-walk slot 0)
    ├── costumes.palettes2 (+ .meta)        Sheik's (slot 1 → numeric collision suffix)
    ├── palette_preview.png / .png2         same collision-suffix rule
    ├── entities/
    │   ├── Zelda.entity   Sheik.entity     one character entity each
    │   ├── Zelda_Menu.entity  Sheik_Menu.entity   per-character portraits
    │   └── <projectile>.entity             shared projectile entities
    ├── scripts/
    │   ├── Zelda/   Sheik/                  per-character script subdirs
    │   └── Projectile/                      shared
    ├── sprites/                             shared (PNG names are SSF2 <char>_fla.-prefixed)
    └── audio/
        ├── zelda/*.wav                      per-character audio subdirs (multi-char only)
        └── sheik/*.wav
```

collision-suffix rule: files that would collide at a shared library
path (`costumes.palettes`, `palette_preview.png`) get a numeric suffix
in constructor-walk order -- slot 0 unsuffixed, slot 1 → `2`, etc.
per-character entities/scripts don't collide (the PascalCase name is in
the path). `--per-character-projects` reverts a multi-char SSF to the
single-character standalone layout. transformation forms (Giga Bowser,
Wario Man) carry a TODO banner in `CharacterStats.hx` about the manual
wiring still owed for the not-yet-shipped FM transformation API.

`.entity` files are JSON. the top-level shape is `{ animations[], layers[],
keyframes[], symbols[], paletteMap, pluginMetadata, plugins, version: 14, … }`.
each animation owns an ordered layer stack -- `LABEL`, `FRAME_SCRIPT`,
`COLLISION_BODY`, one `COLLISION_BOX` / `POINT` per box instance, and `IMAGE`
layers for the frame's pieces (the fighter's own drawing keeps its own; the effect art behind
and in front of it is flattened into one picture per run, `flatten.rs`; pixel art in a run is never
smoothed: the picture is drawn on the art's own grid where all of it is at one size, and at twice
the source's detail where it is not) -- and layers reference keyframes which reference symbols. the
full schema (every layer/symbol/keyframe shape, the box-type enum, `.meta`
sidecar format) is the ground truth in [`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) --
keep it open when working on `entity_gen.rs`.

projectile scripts use the Annie/aJewelofRarity convention: a **single**
`library/scripts/Projectile/` directory holds files for every projectile,
each prefixed by the projectile name in PascalCase
(`DeeNspecScript.hx`, `DeeNspecStats.hx`, `DeeNspecHitboxStats.hx`,
`DeeNspecAnimationStats.hx`, …).

effects (VFX) are emitted as plain entities under
`library/entities/<effect>.entity` -- one IMAGE layer per inner FrameLabel
segment (or a single `active` animation if there are no labels). no scripts,
no stats. scripts play them with
`match.createVfx(...)` (`attachEffect` in the source).

---

## 10. current status -- what works

**the pipeline runs end to end and produces complete Fraymakers
character packages.** evidence in the repo:

- `characters/sandbag/` -- the smoke-test character (small, simple).
- `characters/mario/`, `characters/fox/`, `characters/link/`,
  `characters/naruto/`, `characters/jigglypuff/`, `characters/samus/`,
  `characters/bandanadee/`, `characters/captainfalcon/`, … -- full
  conversions across the roster.
- multi-character SSFs (`zelda.ssf` → Zelda + Sheik, `bowser.ssf` →
  Bowser + Giga Bowser, `wario.ssf` → Wario + Wario Man) emit a package per
  registered character, so the converter produces more packages than input
  files. all are registered peers in their SSFs' `Main::<init>` rosters.

> **coverage, known issues, and next steps live in [`docs/STATUS.md`](docs/STATUS.md).**
> that doc is the single home for converter status and the TODO list. the
> feature inventory below ("what is solid") stays here.

what is solid:

- `.ssf` → SWF decompression, SWF parsing, ABC parsing.
- **constructor-walk character detection** from `Main`'s iinit
  `register("characters", […])` array; sub-characters (Sheik, Giga
  Bowser, Wario Man) fall out naturally; transformations carry a
  `derived_from` marker driving a TODO banner in `CharacterStats.hx`
  and metadata in `conversion_log.json`. Tier 1 validation hooks
  (empty stats / id ≠ filename / declared-vs-extracted) emit soft logs
  to `conversion_log.json :: validation_warnings`.
- character / stats / attack / frame-script / projectile-stat / ext-var
  extraction from ABC. stats / attacks / projectiles come from the
  `Main::get<X>()` bundle method body (Stage A); behavior code (frame
  scripts, ext methods, ext vars + iinit-derived inits) comes from the
  matching `<X>Ext` class (Stage B).
- the AS3 decompiler (CFG reconstruction, structured control flow,
  short-circuit `&&` / `||` collapsing, loop counter renaming).
- bitmap extraction → PNG, sprite `.meta` generation.
- collision-box geometry extraction; full affine matrix composition with
  root MC transform; CW-positive 0-360 rotation on both IMAGE and
  COLLISION_BOX symbols; itemBox pivot-at-bottom-centre.
- shear-bake fallback for sheared image placements
  (`prerender_skewed_frames`).
- display-list flattening and tween detection (`flatten.rs`, and the IMAGE keyframes in
  `entity_gen.rs`).
- costume/palette extraction from `misc.ssf` (with k-means fallback).
- sound extraction to WAV (Nellymoser, MP3, ADPCM).
- deterministic GUIDs.
- entity JSON assembly: LABEL / FRAME_SCRIPT / COLLISION_BODY /
  COLLISION_BOX / POINT / IMAGE layers; per-frame ECB diamond auto-fit
  to hurtboxes; run-length-encoded keyframes; 30 → 60 fps length doubling.
- multi-state projectile entities (LState local state machine in the
  emitted script).
- per-effect entities (`<name>.entity`) split by inner FrameLabels;
  `match.createVfx(new VfxStats({…}), self)` rewrite for both 1-arg and
  2-arg `attachEffect` calls; `global_vfx_map` constant routing for FM
  built-in VFX.
- empty-animation dropping (with a jab-aware keep-list).
- `Menu.entity` from the clip the fighter's stats name as its `thumbnail`.
- conversion log + the converter screen's warnings panel.
- Peptide as the single-binary parent product (webview UI; converter folded in as a library).

---

## 11. tips for the next agent

- **smoke test = `sandbag`.** `./tools/rebuild-sandbag.sh` is the fast loop.
  mario is the heavy, full-featured test (projectiles, costumes, big
  roster of moves).
- **`AGENT_CONTEXT.md` is the format bible** -- formats are reverse-
  engineered and documented nowhere else.
- **edit the JSONC, leave the Rust alone.** most behaviour lives in
  `mappings/`. a new API rename, marking a method SSF2-only, tweaking a
  stat scaling -- all JSONC edits, no rebuild needed beyond a fresh run.
- **reach for the `dump_*` binaries** before guessing. they exist
  precisely so you can inspect a SWF without re-deriving the format.
  example: `./build/release/dump_collision_box ../ssf2-ssfs/mario.ssf
  "a_air_forward"`.
- **inputs are the sibling `../ssf2-ssfs/` folder**, outside this repo
  (`.gitignore` excludes `*.ssf`). `misc.ssf` lives there too and is
  needed for real costume colours.
- **output is git-tracked partially** -- `.hx`, `.json`, `.entity`,
  `.meta` are committed in `characters/`, but binary media (PNGs,
  WAVs) are git-ignored. deleting `characters/` and re-running is safe;
  the entity / script files regenerate identically (deterministic
  GUIDs).
- **GUIDs are deterministic** -- re-running is idempotent w.r.t. GUIDs,
  so diffs between runs reflect real logic changes, no GUID churn.
- **always check `conversion_log.json`** after a conversion. the
  `unknown` list tells you which SSF2 API calls slipped past every
  mapping table; the `ssf2_only` list tells you which calls we
  deliberately gave up on. both are good signals when something feels
  off in the converted output.
- **reference resources** (from `AGENT_CONTEXT.md`): the official
  [Fraymakers character-template](https://github.com/Fraymakers/character-template)
  repo's `library/entities/character.entity` is ground truth for the
  entity format; the [Fraymakers API docs](https://shifterbit.github.io/fraymakers-api-docs/)
  (community-run, high utility -- the reference for engine
  functions/scripts/classes) and
  [SSF2 modding docs](https://ssf2-modding.readthedocs.io/) cover the
  rest.
- **the pipeline is fail-soft.** a stage that errors logs a warning and
  continues -- always scan the run log, `conversion_stats.json`, and
  `conversion_log.json`. a non-crashing run isn't necessarily a clean run.
</content>
</invoke>

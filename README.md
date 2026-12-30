# 💉 Peptide

### the mod development + debugging platform for Fraymakers -- and your way over from Super Smash Flash 2. ⚔️

**Peptide is one app for making, editing and playing Fraymakers mods.** it opens any
FrayTools project, plays it in the real game inside the editor, builds the package, and
runs injections (small add-ons for the game, better online play among them). it also edits
SSF2 content and converts SSF2 characters, stages and music into Fraymakers projects. 🚀

Peptide is an unofficial fan tool, not affiliated with or endorsed by McLeodGaming or Team Fray.

---

## ⬇️ download and run

grab the zip for your system from [releases](https://github.com/otsono/Peptide/releases).

- **macOS**: unzip and move `Peptide.app` to Applications. the app isn't notarized, so the
  first time, right-click it and pick Open (or try to open it, then go to System Settings >
  Privacy & Security and click Open Anyway).
- **Windows**: unzip and run `peptide.exe`, keeping the `data` folder next to it. if
  SmartScreen stops it, click More info > Run anyway. it needs the WebView2 runtime, which
  Windows 11 already has.
- **Linux**: needs WebKitGTK (`libwebkit2gtk-4.1`, e.g. `sudo apt install libwebkit2gtk-4.1-0`).
  unzip, keep `peptide` and `data/` together, and run `./peptide` (`chmod +x peptide` if
  the zip lost the bit).

bugs and requests: [github.com/otsono/Peptide/issues](https://github.com/otsono/Peptide/issues).

the first run asks where your games are. both are optional: editing and converting work without
Fraymakers or SSF2, and Peptide says so where something does need one.

---

## ✨ what it does

### 🛠️ edit any FrayTools project
a timeline with layers, keyframes, tweens and masks, a stage you move and scale things on,
hit box stats, collision boxes, sounds, costumes and colours, and a script editor with
autocomplete and error checks. it works on projects Peptide didn't convert. **Export**
builds the `.fra` straight into Fraymakers' custom folder, or an SSF2 project as a DAT, SSF or
SWF. **Quick Export** does it for every publish folder at once. GIF and Aseprite files come in
as their frames, and **Align to Stage** stands them on the ground the way the character's other art
stands. pick several keyframes, or whole layers and trails of any kind,
to move, size, align or flip them together.

### ⚔️ add trails to moves
pick a style for a sword swing or a kick, set its color and size, and watch it on the move as
you go. a move can have its own, and you can draw your own texture. trails work in Fraymakers
and SSF2.

### 🎮 play it live
Live runs your project in Fraymakers or SSF2 (whichever you have) inside the editor: fighters, stages, assists and
music, with the game's console, a log of every hit and a rollback recorder.

### 💉 injections -- add-ons for the game
switch them on in the Injections menu, then start the game with **Launch Game**, online play
included. each one says whether it's safe online. some that come with Peptide:

| injection | what it does | who needs it |
|---|---|---|
| GGPO-Inspired Rollback Netcode | a match picks up again on the first packet after a lag spike | both players |
| Faster Local Rollbacks | shorter freezes and less stutter when a match rolls back | just you |
| Better Rollback Camera | the camera glides after a rollback instead of jumping | just you |
| Fix Engine Slowdowns | stops SSF2 redoing work every frame | just you |

there are more in the menu. made one? send a pull request: see [community](#-community).

### 🔁 work together over GitHub
link a project to a GitHub repository to send your changes and get everyone else's. work on
the same entity or script is combined, and if two people changed the same thing you pick
which to keep. any version can be restored.

### 🔬 debug live -- drive the real engine
An external sandbox debugger for Fraymakers. Spawn an entity, run any move, and read
back exactly what happens, all scripted from the command line. You can even run
higher-level un-sandboxed hscript against any object live. (careful with that one! 😅)

### 🛟 load anything -- no more mystery crashes
Peptide keeps Fraymakers from falling over when it loads broken or half-finished
files, and tells you *why* a file is broken instead of just dying. iterate without
fear.

### 🧯 guards -- a mod bug shouldn't end the match
Some content mistakes don't raise an error, they take the whole game down. Ask for an
animation your entity doesn't have and Fraymakers dies deep in the camera, saying
nothing about which script asked for what. Peptide's patched engine checks first and
tells you instead:

```
SCRIPTERR: playAnimation: this entity has no animation named uncrouch
```

your fighter keeps playing what it was playing, the move looks wrong, and you go fix
the typo. a bug you can see beats a game that vanished. more guards get added as we
find them -- [TESTING.md](TESTING.md) says how to add one. 🧑‍🔧

### ⚡ quick-launch -- straight into a match
Boot directly into a sandbox-mode match from the command line, skipping the menus.
perfect for a tight test loop.

### 🔄 convert from SSF2 -- characters and stages
Point Peptide at a single `.ssf` file and it rebuilds the fighter or stage as a
ready-to-open Fraymakers project -- sprites, animations, collision boxes, costumes,
sounds, projectiles, effects, menu art, and gameplay logic -- then you keep working on
it in Peptide.

```bash
peptide convert mario.ssf      # → a Fraymakers character you can keep building 🎉
```

opening an `.ssf` or `.swf` in the app instead makes a FrayTools project that keeps
SSF2's own code and publishes back to SSF2: fighters, stages, music and the game's shared
packages. its animations are the file's own frame labels. File → Convert to Fraymakers makes a
Fraymakers copy of it later, your edits included (all but trails, which are added again there). New Project → SSF2 starts a fighter, stage or
music project from the official template, written in SSF2's code. a music package converts to a
Fraymakers music project. when a file uses things kept in other SSF2 files (`misc.ssf`'s costumes,
another fighter's projectile or sound) and they aren't beside it or in your SSF2 install, Peptide
names them and asks for the files (`--with <file>` on the command line).

> 💡 Peptide reads the `.ssf` files itself and translates their bytecode and timelines,
> so even logic that needs manual adjustment lands as readable hscript in the entity
> scripts. nothing is a black box.

---

## 🌟 what the converter brings over

- 🎨 **Pixel-faithful sprites** -- every frame extracted and re-placed (position,
  rotation, scale, flip), plus inline effects like trails, with shears the source
  engine could draw pre-baked so they still look right in Fraymakers.
- 📐 **Sub-pixel collision** -- hit / hurt / touch / grab / ledge / reflect / absorb
  boxes, plus an auto-fitted body diamond, with rotated boxes un-broken via a bounding
  box. validated against the SSF2 source.
- 🚀 **Projectiles** -- ripped out into their own entity files.
- 🧠 **Readable logic** -- a from-scratch ActionScript decompiler reconstructs each
  character's behavior into Haxe, rewritten to the Fraymakers API.
- 🎨 **Every costume** -- all the SSF2 color variants become Fraymakers palettes.
- 🔊 **Sounds included** -- character audio converted to Fraymakers `.wav`.
- ⚡ **30 → 60 fps** -- every timing value doubled in lockstep, so playback speed is
  preserved exactly.
- 🔁 **Deterministic** -- re-running the converter is reproducible; diffs reflect real
  changes, not churn.
- 👥 **Two-in-one fighters** -- SSFs that ship a pair (Zelda + Sheik, Bowser + Giga
  Bowser, Wario + Wario Man) convert into a single shared project.

> 🚧 the converter is still under active refinement -- stat tuning, menu wiring, and
> edge-case item/transform behaviors continue to improve. see
> [`docs/STATUS.md`](docs/STATUS.md) for current character and stage parity status.

---

## 🌍 community

two parts of Peptide come from open repositories anyone can add to:

- **injections**: [otsono/Peptide-Injections](https://github.com/otsono/Peptide-Injections) is
  where the Injections menu gets its list ([browse them](https://otsono.github.io/Peptide-Injections/)).
  pull requests are welcome from anyone, and a merged one shows up in everybody's menu.
  [CONTRIBUTING](https://github.com/otsono/Peptide-Injections/blob/main/CONTRIBUTING.md) has the
  steps and the [API notes](https://github.com/otsono/Peptide-Injections/blob/main/API.md) say
  what an injection can use.
- **autocomplete**: the script editor's Fraymakers completion and its descriptions come from
  [shifterbit/fraymakers-api-docs](https://github.com/shifterbit/fraymakers-api-docs), the
  community's [searchable API docs](https://shifterbit.github.io/fraymakers-api-docs/). fix or
  add a description there and it shows up in Peptide too. it builds on Fraymakers' own
  [API docs](https://github.com/Fraymakers/fraymakers-api-docs) and
  [API types](https://github.com/Fraymakers/api-types-plugin). thank you to everyone who works on them! 💛

New Project starts Fraymakers projects from the official templates at
[github.com/Fraymakers](https://github.com/Fraymakers).

---

## 🚀 building from source

the fallback if there's no release for your system, or you want to hack on it.

```bash
cargo build --release        # builds the single `peptide` binary
./build/release/peptide      # launch the app (guided Setup on first run)

# …or straight from the CLI:
./build/release/peptide convert ../ssf2-ssfs/mario.ssf
```

A conversion lands in `./characters/mario/` as a ready-to-open Fraymakers project. ✅

> 💡 You bring the assets. Peptide is for personal mod development against SSF2 files
> you already own -- none are shipped in this repo, and the tests don't need them.

---

## 📚 learn more

| Doc | What's inside |
|---|---|
| 📘 [`DEVELOPMENT.md`](DEVELOPMENT.md) | The developer guide -- build, the conversion pipeline, every module, the mapping config, and output layout. **Start here to hack on it.** |
| 🧭 [`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) | The authoritative SSF2 / Fraymakers **format** reference (the `.ssf` internals and the `.entity` schema). |
| 🧪 [`TESTING.md`](TESTING.md) | The two validation harnesses, the end-to-end iteration loop, and in-engine validation status. |
| 🎮 [`docs/PEPTIDE_GUIDE.md`](docs/PEPTIDE_GUIDE.md) | The user guide: the app in brief, then driving the live engine from the command line -- commands, the iteration loop, recipes. |
| 🏗️ [`docs/PEPTIDE_DESIGN.md`](docs/PEPTIDE_DESIGN.md) | Harness internals -- layering, version-resilience, and the roadmap. |
| 📊 [`docs/STATUS.md`](docs/STATUS.md) | Converter coverage and parity status -- plus the live **known-issues list and prioritized TODOs**. |
| 🤝 [`CONTRIBUTING.md`](CONTRIBUTING.md) | The per-change checklist + hot-file → doc-section map. |

---

## 📦 requirements

- **Fraymakers** (Steam) for Live, quick launch and publishing.
- **SSF2** (optional): an install and its `.ssf` files, for converting and for driving SSF2 live.
- FrayTools isn't needed: Peptide opens, edits and builds `.fraytools` projects itself.
- **Rust** (stable), only to build from source. sound and stage music are decoded and
  encoded by Peptide itself, so there's nothing else to install.

## 📄 licence + disclaimers

Licensed under the **Apache License 2.0** -- see [`LICENSE`](LICENSE). Peptide's own
attribution notice is in [`NOTICE`](NOTICE) (keep it with any redistribution); dependency
attribution is collected in [`NOTICE.md`](NOTICE.md).

> Original SSF2 character data © McLeodGaming; Fraymakers © Team Fray. Peptide is
> unofficial and not affiliated with or endorsed by McLeodGaming or Team Fray.
> Peptide is for personal mod development against assets you already own -- never
> commit or publish their source, bytecode, or assets. See
> [`NOTICE.md`](NOTICE.md) "Reverse-engineering & copyright boundary".

> 🤖 most of Peptide's code was written with Claude Code (AI); the app itself uses no AI.

> 🛡️ Peptide contains **no copyrighted code** from Fraymakers or Adobe. SWF
> files are parsed with [Ruffle](https://ruffle.rs)'s `swf` crate.

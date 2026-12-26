# contributing

a working agreement for keeping the code, tests, and docs in sync as the project grows.
the intent is light-touch: small habits that catch the routine drift, no bureaucratic
gates.

## copyright boundary (read first)

SSF2 (© McLeodGaming) and Fraymakers (© Team Fray) are proprietary.
**never commit or publish their source, bytecode, decompiled output, disassembly, stack
traces, assets, or extracted strings** -- not in code, not in docs, not in commit
messages. reverse-engineering notes are fine **in our own words** for interoperability, so
paraphrase, never paste. full policy is in [`NOTICE.md`](NOTICE.md) "Reverse-engineering &
copyright boundary". the git-ignored `docs/` scratch folder is still subject to all of
this, it's just not where durable notes belong (see "the `docs/` folder" below).

**special case -- engine internals, both games.** for Fraymakers and SSF2 alike, two things
stay out of every tracked file (docs, code comments, commit messages): (1) how to **decompile
or patch** the engine, and (2) **specific engine class / function / field names**, the
engine's internal symbol map, or engine code lines (`name@12345`). that detail lives only in
the gitignored `docs/*.local.md` notes. it's **fine** to document what Peptide does and how to
contribute to it (resolve-by-name, the `doctor` workflow, where handlers go), to use the
public Fraymakers hscript API, and to describe the SSF2 / SWF / ABC *input* format the
converter reads. no tracked file is exempt, the patcher source included. details:
[`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) "engine-side knowledge is not in this repo".

## injections

- **changed what an injection can use?** (an event, a `draw` or `Peptide` call, a manifest field)
  put it in `injections/API.md`. a test fails if a name is missing from it, and the injections
  repository publishes that file from each release, so it is what people writing injections read.
  what Peptide's own native parts do stays out of it.
- **changed what a built-in injection does?** its manifest and script are kept in the injections
  repository's `built-in/` folder (the marketplace reads them there); `injections/built-in` here
  is a copy. edit it there, then `tools/sync-built-in.sh`. a change to it, or to the patcher code
  behind a native part it names, means its `version` goes up (there), and then
  `PEPTIDE_RECORD_INJECTIONS=1 cargo test built_in_injections` records it (and fails; the run after
  it checks). `tools/sync-built-in.sh --check` says whether the copy is current. tests fail until that
  is done (`src/injections/freshness.rs`), and a release takes a fresh copy and runs them. a new
  native part gets a row in that file's `PART_SOURCES`.

## plugins

- **changed the trail's Fraymakers scripts?** projects carry a copy of them, updated by version. keep both
  scripts as they were in `plugins/trail/past/<their version>/`, raise `VERSION` in `src/trail_update.rs`
  and the version line in both halves' scripts, then `PEPTIDE_RECORD_TRAIL=1 cargo test trail_versions`
  records it (and fails; the run after it checks). a test fails until that is done. an update carries scripts only: a changed picture, `.entity`
  or `.meta` fails the test until `src/trail_update.rs` can carry it too.

## quick checklist (do before opening a PR / pushing a branch)

a few questions, in order:

1. **did you change `src/**` or `crates/**`?**
   run `cargo test --workspace` and `cargo clippy --workspace -- -D warnings`. the tests need nothing
   but the checkout and node, and take seconds. a new one makes its own content and is seen to fail once
   (TESTING "the tests").

2. **did you touch one of the "hot files" below?**
   check the doc section listed next to it. if the change shifts the description, update the
   doc in the same commit.

3. **did you add or rename anything user-facing?**
   - new CLI flag? update DEVELOPMENT §3.3 (and the README quick-start if basic usage changes).
   - new `conversion_log.json` field? update DEVELOPMENT §4 step [11].
   - new diagnostic binary? add a row in DEVELOPMENT §5.7.
   - new mapping JSONC section? update DEVELOPMENT §6.

4. **did you change what the converter emits, for stages or characters?**
   run the verify sample: `just verify` (`tools/verify.py sample`). it converts, publishes,
   boots and drives ten stages and ten fighters chosen for coverage, and a subject only passes
   when its own running script reports what the converter planned. it is the bar for "ported";
   a green `cargo test` is not (TESTING "the verify gates"). one subject: `tools/verify.py
   stage <id>` / `char <id>`.

5. **did you change the stage converter** (`stage_parser.rs` / `stage_emit.rs` / `stage_abc.rs`)?
   the fix must be universal (pattern detected structurally or from source data, with an
   exact-semantics fallback + conversion-log warning), never keyed to one stage or hazard by
   name. then prove stages still convert: `just sweep-stages` (fails on any error, and reads
   what was emitted for the shapes the engine refuses: it drops a script it cannot parse WHOLE,
   so one stray bracket costs a stage every object it makes, silently). that is a
   fixed TEN-stage sample, not the corpus: converting all 110 takes hours and writes tens of
   gigabytes (one stage emits 687MB on its own). there is deliberately no full-corpus convert
   recipe: the sample IS the gate. when you need to know how widespread something is, SCAN with
   `peptide ssf2 stage <file> --info`, which parses without emitting. the
   sample covers plain geometry, hazards declared in both initialize and update, weather, moving
   platforms, backdrop elements, and boundary/parallax handling. spot-check one OTHER stage's
   output if the change touches shared rendering.

6. **did you add a host-facing debug command or feature?**
   it has to work **identically on both engines** (Fraymakers + SSF2). define it once
   through the shared seam: a `DebugTarget` trait method (default = `eval`) plus the engine
   helper in `commands.hsx` (one file, both engines), never an `if engine == …` branch in
   command/feature logic. full rule in [`AGENT_CONTEXT.md`](AGENT_CONTEXT.md) "ONE command
   vocabulary, TWO engines".

that's it! the rest is just tooling that backs the checklist (see "tooling" below).

## hot file → doc-section map

when you change one of these, skim the listed doc section in the same commit. if the change
is big enough to need a doc edit, the linked section is where it goes.

the converter source is the `crates/ssf2-converter/` library; Peptide (live-engine harness,
webview UI, engine driver) is the root `src/`.

| Hot file | Affected doc sections |
|---|---|
| `crates/ssf2-converter/src/convert.rs` (orchestration: `detect_char_names`, `process_character`, `write_conversion_log`, `run_conversion`) | DEVELOPMENT §3.3, §4, §5.1 |
| `src/convert.rs` (peptide `convert` CLI adapter) | DEVELOPMENT §3.3 |
| `crates/ssf2-converter/src/extractor.rs` (`CharacterData` struct) | DEVELOPMENT §5.4 |
| `crates/ssf2-converter/src/abc_parser.rs` (Stage A bundle extraction, constructor walker, normalStats_id) | DEVELOPMENT §5.3 |
| `crates/ssf2-converter/src/decompiler.rs` | DEVELOPMENT §5.3 |
| `crates/ssf2-converter/src/sprite_parser.rs` (box geometry, xframe transforms) | DEVELOPMENT §5.4; AGENT_CONTEXT §"Collision Boxes" |
| `crates/ssf2-converter/src/image_extractor.rs` (PNG / placement / skew bake / projectile-and-head discovery) | DEVELOPMENT §5.4; AGENT_CONTEXT §"Image Sprites" |
| `crates/ssf2-converter/src/sound_extractor.rs` | DEVELOPMENT §5.4 |
| `crates/ssf2-converter/src/api_mappings.rs` (translation pipeline) | DEVELOPMENT §5.5 |
| `crates/ssf2-converter/src/mappings.rs` | DEVELOPMENT §5.2 |
| `crates/ssf2-converter/src/entity_gen.rs` | DEVELOPMENT §5.6; AGENT_CONTEXT §"Fraymakers Entity Format" |
| `crates/ssf2-converter/src/haxe_gen.rs` (output orchestrator + transformation banner) | DEVELOPMENT §5.6 |
| `crates/ssf2-converter/src/palette_gen.rs` | DEVELOPMENT §5.6 |
| `crates/ssf2-converter/src/uuid_gen.rs` | DEVELOPMENT §5.6; AGENT_CONTEXT §"Top-Level Structure" if GUID seeding changes |
| Peptide root `src/` (gui/, ui/, config.rs, platform.rs, manifest.rs, pack.rs) | docs/PEPTIDE_DESIGN.md; docs/PEPTIDE_GUIDE.md; TESTING.md |
| `crates/ssf2-converter/mappings/commands.jsonc` | DEVELOPMENT §6.1 |
| `crates/ssf2-converter/mappings/character/*.jsonc` | DEVELOPMENT §6.2–§6.4 |
| `src/bin/*` | DEVELOPMENT §5.7 (add a row to the table) |
| `crates/*/tests/suite/*`, `tests/suite/*`, `crates/test-content` | TESTING "the tests". Update coverage/status in `docs/STATUS.md` if the change is significant |

## when you delete code

deletion is the doc-drift case the tests have the hardest time catching. the convention:

- **removed a function?** grep the repo for references first:
  `git grep -n <fn_name> -- '*.md' '*.rs'`. update any doc hits.
- **removed a flag / mapping / output field?** same drill. watch out for the `*` substring
  matches especially, e.g. removing `extract_costume_*` meant grepping for any
  `extract_costume_*` reference.
- **removed a "known issue" because you fixed it?** strike its entry in `docs/STATUS.md`
  (both the "known issues & gaps" list and the matching "prioritized next steps" item).

## when you fix a "known issue"

known issues and prioritized next steps all live in
**`docs/STATUS.md`** (the single home for converter status and TODOs). when you fix
something, strike its entry in the "known issues & gaps" list there, plus the matching
"prioritized next steps" item.

## tooling

we don't gate on docs. we do have a few light checks, in
`crates/ssf2-converter/tests/suite/`:

- **`doc_freshness.rs`** -- two guards. `no_stale_terms_in_tracked_docs` flags
  known-stale terms (references to deleted functions, a detection paradigm we replaced,
  etc.); add a pattern whenever you remove something user-visible.
  `no_engine_internals_in_tracked_docs` is the **compliance trip-wire**, and it fails if any
  tracked doc names a Fraymakers engine-internal symbol (see the "special case"
  above; its list is Fraymakers-side only, so SSF2 names are on review). keep those names in the gitignored `docs/` scratch space only. both run in
  `cargo test`.
- **`conventions.rs :: no_engine_internals_in_code_comments`** -- the same compliance
  trip-wire for `.rs` comments: it fails if a comment names a Fraymakers engine
  symbol or cites an engine code line (`name@12345`). it skips a few files that still carry
  names (`manifest.rs`, `connect_edit` in `patch/connect.rs`, the `src/bin/` tools); that exemption
  is a gap to close, not a license. its needle list is Fraymakers-side only, so SSF2 names
  are on review.
- **`conventions.rs :: tests_need_nothing_but_the_checkout_and_never_pass_unchecked`** -- a test
  that reads a package folder, an installed game or the shell, returns early or says it was
  skipped fails here, named by file and line.

- **the other platforms, from a mac.** CI lints and tests on linux, and the release builds a
  windows `.exe`; code a `#[cfg]` hides on one platform can fail only on another (a POSIX call on
  windows, a constant only macOS uses read as dead on linux). before a release:
  `cargo xwin clippy --workspace --release --target x86_64-pc-windows-msvc -- -D warnings`, and
  for linux the same with `--target x86_64-unknown-linux-gnu`, run with `PKG_CONFIG` pointed at a
  stand-in that reports every library present (a type check links nothing, and the GUI's system
  libraries are not on a mac) and `PKG_CONFIG_ALLOW_CROSS=1`.

no pre-commit / pre-push hooks. they add friction for a one-person / small-team flow and
miss the real failure mode anyway (someone confidently breaking a doc reference). the test
suite + the checklist are the gates.

## commit hygiene

- one logical change per commit. big mixes (`fix X + refactor Y`) make doc drift harder to
  spot, so split them.
- the commit message body explains the *why* and lists files-changed by intent group. see
  `git log` for recent examples.
- when the change touches docs, mention the section in the message: "DEVELOPMENT §5.3:
  updated abc_parser description." future you will grep for it.

## architectural rationale

the *why* behind major design decisions (the path 1 → path 2 stat-extraction switch, the
constructor-walk detection, the multi-character project layout) lives in `git log` / commit
messages, not in a dedicated doc section. when you land a substantial design change, explain
the *why* in the commit message. keep the durable, current-state docs at the repo top level
(README / DEVELOPMENT / AGENT_CONTEXT / TESTING / CONTRIBUTING / NOTICE) plus the Peptide
docs in `docs/`, and don't let development history pile up in them.

## the `docs/` folder

`docs/` holds the **tracked** Peptide harness docs -- `PEPTIDE_GUIDE.md`,
`PEPTIDE_DESIGN.md`, `STATUS.md` (re-included via `.gitignore` negations) -- and is
otherwise a **gitignored scratch space** for working notes during a task (investigation
logs, RE findings mid-flight, throwaway plans).

the rule: **if a scratch note would help anyone else** (a fact, a gotcha, an RE finding, a
design decision, a "what's still open") **promote it into the relevant durable doc** (a
top-level doc, or one of the tracked `docs/` files), then delete the scratch note. don't let
durable knowledge live only in untracked scratch, because the next person (or agent) cloning
the repo never sees it.

**the one exception:** Fraymakers engine RE notes (see the "special
case" under copyright boundary above) are **never** promoted. they stay in the gitignored
scratch space permanently. `docs/ENGINE_INTERNALS.local.md` is the seed for that material,
so extend it locally and never move it into a tracked file.

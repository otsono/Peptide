# notice

this project is licensed under the Apache License 2.0, see [`LICENSE`](LICENSE) for full terms.
Peptide's own attribution notice (the one redistributors must carry, per Apache section 4d)
lives in the [`NOTICE`](NOTICE) file; this `NOTICE.md` covers attribution to dependencies as
required by their respective licenses.

this project depends on the open-source crates below. each one is listed with the licence it's
distributed under. their attribution requirements (MIT, Apache-2.0, BSD-3-Clause, MPL-2.0) are
met by this file when the project is redistributed.

## SWF / Flash parsing

* **`swf`** (0.4, built from the project's main branch at a fixed commit) -- part of the [Ruffle](https://github.com/ruffle-rs/ruffle) project. MIT OR
  Apache-2.0. the converter's entire Flash-parsing path (decompression, tag walking, ABC block
  extraction) sits on top of this crate. ABC decompilation and SSF-wrapper handling are written
  from scratch in this repo, but the SWF binary parsing itself is `swf`'s.

all Flash decompilation (SWF decompression, bitmap decoding, and ABC (ActionScript bytecode)
parsing) happens **in-process** in this repo's own Rust code (`src/ssf.rs`,
`src/swf_parser.rs`, `src/abc_parser.rs`, `src/decompiler.rs`), built only on the `swf` crate
above. there's no external decompiler dependency and **no GPL code** is statically or
dynamically linked (see `DEVELOPMENT.md` §3).

## ActionScript parsing

* **`as3_parser`** (1.0.25) -- [hydroper/as3parser](https://github.com/hydroper/as3parser), copyright
  2024 hydroper. Apache-2.0. vendored in `crates/as3-parser` (its licence is kept there) with its
  macros rewritten as `macro_rules!` so it builds on stable rust; `crates/as3c` reads AS3 source
  with it.

## Aseprite blending

* **`asefile`** -- [alpine-alpaca/asefile](https://github.com/alpine-alpaca/asefile), copyright (c) 2020
  Alpine Alpaca Games. MIT. the blend arithmetic in `src/trail_view/aseprite.rs` follows its; the crate
  itself is not linked.

## all direct Rust dependencies

the crates the shipped `peptide` binary links, across the `peptide`, `ssf2_converter` and
`fra_pack` crates (versions from `Cargo.lock`). test-only and dev-tool crates aren't listed.

| crate           | version | licence |
|-----------------|---------|---------|
| anyhow          | 1.0     | MIT OR Apache-2.0 |
| base64          | 0.22    | MIT OR Apache-2.0 |
| byteorder       | 1.5     | Unlicense OR MIT |
| bytes           | 1.11    | MIT |
| clap            | 4.6     | MIT OR Apache-2.0 |
| **colored**     | 2.2     | **MPL-2.0** -- file-level copyleft; no modification needed for our use, but the source remains under MPL-2.0 |
| core-foundation | 0.10    | MIT OR Apache-2.0 (macOS only) |
| core-graphics   | 0.25    | MIT OR Apache-2.0 (macOS only) |
| crc32fast       | 1.5     | MIT OR Apache-2.0 |
| crossterm       | 0.29    | MIT |
| dirs            | 6.0     | MIT OR Apache-2.0 |
| **encoding_rs** | 0.8     | (Apache-2.0 OR MIT) **AND BSD-3-Clause** -- combined |
| env_logger      | 0.11    | MIT OR Apache-2.0 |
| fasteval        | 0.2     | MIT |
| flate2          | 1.1     | MIT OR Apache-2.0 |
| gtk             | 0.18    | MIT (Linux only) |
| hlbc            | 0.7     | MIT -- Fraymakers engine bytecode reader/writer |
| image           | 0.25    | MIT OR Apache-2.0 |
| indicatif       | 0.17    | MIT |
| libc            | 0.2     | MIT OR Apache-2.0 |
| libm            | 0.2     | MIT |
| log             | 0.4     | MIT OR Apache-2.0 |
| nellymoser-rs   | 0.1     | MIT ([Ruffle](https://github.com/ruffle-rs/nellymoser), from its git repository) -- Nellymoser decoding |
| objc2           | 0.6     | MIT (macOS only) |
| objc2-app-kit   | 0.3     | Zlib OR Apache-2.0 OR MIT (macOS only) |
| ratatui         | 0.30    | MIT |
| rayon           | 1.11    | MIT OR Apache-2.0 |
| regex           | 1       | MIT OR Apache-2.0 |
| rfd             | 0.15    | MIT |
| serde           | 1.0     | MIT OR Apache-2.0 |
| serde_json      | 1.0     | MIT OR Apache-2.0 |
| sha1            | 0.10    | MIT OR Apache-2.0 |
| sha2            | 0.10    | MIT OR Apache-2.0 |
| **swf**         | 0.4 (git) | MIT OR Apache-2.0 (Ruffle) |
| **symphonia**   | 0.5     | **MPL-2.0** -- MP3, WAV and Ogg Vorbis decoding; used unmodified |
| tao             | 0.35    | Apache-2.0 |
| **tiny-skia**   | 0.11    | **BSD-3-Clause** -- vector-shape rasteriser |
| toml            | 0.8     | MIT OR Apache-2.0 |
| tungstenite     | 0.21    | MIT OR Apache-2.0 |
| **vorbis_rs**   | 0.5     | **BSD-3-Clause** -- Ogg Vorbis encoding; builds in libogg and libvorbis with the aoTuV and Lancer patches (BSD-3-Clause, Xiph.Org Foundation and contributors) |
| webview2-com    | 0.38    | MIT (Windows only) |
| windows         | 0.61    | MIT OR Apache-2.0 (Windows only) |
| windows-sys     | 0.61    | MIT OR Apache-2.0 (Windows only) |
| wry             | 0.55    | Apache-2.0 OR MIT |

the MPL-2.0 (`colored`, `symphonia`) and BSD-3-Clause (`encoding_rs`, `tiny-skia`, `vorbis_rs`
with libogg and libvorbis) licences require the
licence text to travel with redistributions. each licence text is reproduced in full under
that crate's published source repository; for a binary distribution, this `NOTICE.md` file
together with the named source URLs satisfies the attribution requirement.

## bundled templates and fetched references

* **[Fraymakers character template](https://github.com/Fraymakers/character-template)**
  (`vendor/character-template/`, imported at commit `b23f663`, see its `PROVENANCE.txt`).
  only its scripts (`.hx`) and their `.meta` files are vendored. the template's code is MIT
  licensed, Source Copyright (c) 2022 Team Fray. its creative elements (Fraynkie, visuals,
  sounds) are CC BY-NC-SA 4.0 per its `CREDITS.txt` and aren't included here.
* **[fraymakers-api-docs](https://github.com/shifterbit/fraymakers-api-docs)**, copyright
  2025 shifterbit, MIT. the code editor's api completion and checks are built from it. it
  isn't bundled: Peptide fetches it when the editor opens and keeps a copy in its own folder.

## asset and game data

Peptide is an unofficial fan tool. it is not affiliated with or endorsed by McLeodGaming or
Team Fray.

original Super Smash Flash 2 character data, sprites, sounds, and costumes are © McLeodGaming.
this tool is meant for personal mod development against assets the user already owns; but for a few
icon-sized poses in the app's trail panel, no SSF2 game data ships in this repository (`.gitignore` excludes `*.ssf` / `misc.ssf`).

the Fraymakers asset format is © Team Fray /
[Fraymakers](https://fraymakers.com). the output this tool produces is meant for
use with Fraymakers to develop custom characters; no Fraymakers engine code or proprietary
tooling is included.

## reverse-engineering & copyright boundary -- NEVER PUBLISH

SSF2 (© McLeodGaming), and Fraymakers (© Team Fray) are **proprietary,
copyrighted software**. this repository reverse-engineers their file formats and behaviour
**for interoperability only**, and it does that by describing observations **in our own
words**.

the following must **never be committed, published, or redistributed** in this repo (or
anywhere), because it's copyrighted third-party material:

- **source code, bytecode, or disassembly** from the
  Fraymakers engine (`hlboot-sdl.dat` / engine bytecode / Haxe source / `.hx:line` stack
  traces), or SSF2 (AS3 / ABC bytecode).
- **decompiled output of their code** pasted verbatim (it's a derivative work of their
  copyrighted source).
- **their assets or data files** -- `.ssf` / `.swf` / `misc.ssf`, `.fra` packages, sprites,
  sounds, palettes, or any extracted strings.
  (the one exception: the icon-sized poses on the trail looks' tiles, `src/ui/look_examples.js`,
  which are SSF2's and © McLeodGaming.)

these are all git-ignored (`*.ssf`, `*.swf`, `characters/`, `tools/**/node_modules`, the
`docs/` scratch folder, etc.) and stay only on the user's machine.

**engine internals -- kept out, for both games.** on top of the rule above (never publish
their *material*), tracked files don't **explain how to decompile or patch** either engine
and don't **name specific engine classes, functions, or fields** or document an engine's
internal symbol map. Team Fray asked for this for Fraymakers, and the same goes for SSF2.
that material lives only in the user's local, gitignored `docs/*.local.md` notes. what's
fine to document is what Peptide does and how to work on it (the commands, resolve-by-name,
the `doctor` preflight), the public Fraymakers hscript scripting API, and the SSF2 / SWF /
ABC *input* format the converter reads. see [`AGENT_CONTEXT.md`](AGENT_CONTEXT.md)
"engine-side knowledge is not in this repo".

what this repo **may** contain: our own Rust/JS/docs, format descriptions and RE notes written
in our own words, the public scripting API, and **illustrative** schema
examples we authored (e.g. the `.entity` JSON shapes in `AGENT_CONTEXT.md`), never copied from
a specific copyrighted file. if you add RE notes, paraphrase, don't paste.

## the script interpreter added to SSF2 and to the app

`src/ssf2_interp/peptide_interp.swf` is built from `src/ssf2_interp/PeptideInterp.hx` and is
added to the patched game so both engines run one script language.
`src/peptide_side/peptide_side.js` is built from `src/peptide_side/PeptideSide.hx` and runs an
injection's Peptide-side script in the app. each contains:

* **[hscript](https://github.com/HaxeFoundation/hscript) 2.7.0** -- the interpreter. MIT.
* **the [Haxe](https://haxe.org) standard library** (the parts the compiler links in). MIT.

## bundled fonts

none. the Peptide UI is a system webview (WKWebView / WebView2 / WebKitGTK) and uses the host's
system fonts, so no fonts are bundled or redistributed.

## this project's own licence

this project is licensed under the **Apache License 2.0**, see [`LICENSE`](LICENSE) for the
full text. Apache-2.0 is compatible with every dependency listed above (all are MIT,
MIT/Apache-2.0, BSD-3-Clause, or file-level MPL-2.0, which carry only attribution-style
requirements that this NOTICE satisfies). redistributors must also carry the [`NOTICE`](NOTICE)
file's contents alongside this attribution.

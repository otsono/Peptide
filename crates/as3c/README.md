# as3c

an ActionScript 3 compiler in rust: source to a SWF, or to a code block (AVM2's ABC) to put in one.
no Java, Flex or AIR SDK needed. [Peptide](../../README.md) uses it to compile a project's scripts
into its SSF2 package.

```sh
cargo run --release -p as3c -- -o game.swf --main Main src/   # every .as file under src/
cargo run --release -p as3c -- -o code.abc A.as B.as          # the code block alone
cargo run --release -p as3c -- --check src/                   # errors only
```

`--help` lists the options. a SWF it writes is 800x600 at 30 frames a second, with the code and
nothing else. errors go to stderr as `file:line:column`, with exit code 1; 2 is a wrong command.

## as a library

| call | gives |
|---|---|
| `compile_bytes(&[Source])` | the code block |
| `movie(&abc, "pkg.Main", 29)` | a SWF that starts with that class |
| `compile_beside(&names, &[Source])` | a block built on classes another block of the movie defines |
| `into_package(&swf, &[Source])` | the SWF with those classes changed or added, the rest untouched |
| `abc`, `bytecode`, `tags` | code blocks, method code and SWF tags, read and written |

## what it does not do

- **tell you about a wrong name or type.** a name is looked up as the code runs, as the player
  does it, so a misspelled method or text given to an `int` compiles.
- **some of the language:** interfaces, a parameter's default that is not a literal, some rarer
  expressions and statements, and one of the player's own classes as a base when only `import pkg.*`
  covers it. each stops with an error that says so.
- **`implements`.** it is read and left out: the class compiles, but `is` and a parameter of the
  interface's type do not take it for one.
- **embed files** (`[Embed]`), MXML, or SWC libraries.

## where things are

the parser is [`as3-parser`](../as3-parser), vendored. the compiler and its command line need only
that and the `swf` crate, nothing of Peptide's. the tests and `examples/` do use Peptide's: they run
what is compiled on its test machine, or on a Mac's AIR player.

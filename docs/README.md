# Cyz Documentation

Documentation for the Cyz compiler and language as implemented in this repository
(version `0.0.2`).

## Contents

- [Language Overview](language.md) — practical guide with examples
- [Specification](spec.md) — grammar, types, scoping, evaluation, limitations
- [Compiler Usage](compiler.md) — CLI options, environment variables, output modes
- [Semantic Rules](semantics.md) — typing, data flow, pointer/reference lifetimes, modules
- [Standard Library](stdlibs/README.md) — one page per module, plus array and runtime notes

## Quick start

```sh
cargo build --release
./target/release/cyz new hello
cd hello
../target/release/cyz src/main.cyz -o hello
./hello
```

Or compile an existing example:

```sh
cargo run -- example/main.cyz -o app
./app
```

## Project layout

```text
src/
  lexer.rs        tokenization and spans
  parser.rs       AST construction
  ast.rs          AST definitions
  sema.rs         name resolution, typing, data-flow analysis
  codegen.rs      C emission and runtime helpers
  diagnostics.rs  source locations and diagnostic rendering
  messages.rs     localized message catalog (en, es)
  main.rs         CLI driver
stdlib/           standard modules (`io`)
example/          conformance examples
tests/            semantic and feature tests
docs/             this documentation
```

## Testing

```sh
cargo test
```

The suite covers lexer/parser/codegen unit tests, semantic diagnostics, and end-to-end
feature tests (arrays, bounds checks, modules, include cycles, CLI, localization, debug
output, and project scaffolding).

## Status

The language and compiler are under active development. See the
[Limitations](spec.md#14-limitations) section for constructs that are parsed but not
implemented. All tracked work in [the TODO](../todo.md) is complete; the checklist records
the decisions and features that were delivered.

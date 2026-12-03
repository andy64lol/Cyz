# Cyz Documentation

Documentation for the Cyz compiler and language as implemented in this repository
(version `0.0.3`).

## Contents

### Getting started

- [Installation](install.md) — build, install, and runtime dependencies
- [CLI reference](CLI.md) — options, output modes, environment variables
- [Language overview](language.md) — practical guide and topic links
- [Error list](errorlist.md) — compiler and runtime diagnostics
- [Language server](language-server.md) — LSP capabilities and protocol

### Language guides

- [Types and variables](types.md)
- [Functions](functions.md)
- [Control flow](control-flow.md)
- [Classes](classes.md) — constructors, methods, inheritance, feature decisions
- [Pointers, arrays, and memory](memory.md) — `unvar`, arena checkpoints
- [Modules and program structure](modules.md)
- [Strings and interpolation](strings.md)
- [Standard library](stdlib/README.md) — one page per module

### Reference

- [Specification](spec.md) — grammar, types, scoping, evaluation
- [Semantic rules](semantics.md) — typing, data flow, pointer/reference lifetimes
- [Limitations](limitations.md) — current gaps

## Website

The documentation site is generated from these Markdown files:

```sh
make docs          # or: python3 site/build.py
```

Generated HTML lands in `site/docs/`, with `site/search-index.json` for the in-page search.
Open `site/index.html` locally or deploy `site/` as a static site.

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
src/             compiler implementation (Rust)
stdlib/          standard library wrappers and backends
docs/            Markdown documentation (this directory)
site/            generated static website
example/         conformance examples
tests/           unit, semantic, feature, LSP, stdlib, and class tests
```

## Testing

```sh
cargo test
```

The suite covers the lexer/parser/codegen unit tests plus semantic, feature, LSP, stdlib, and
class conformance tests.

## Status

See [Limitations](limitations.md) for constructs that are not yet supported. All tracked work
in [the TODO](../todo.md) is complete; the checklist records the decisions and features that
were delivered.

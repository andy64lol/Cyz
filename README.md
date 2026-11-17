# Cyz

Cyz is a small statically typed language that compiles `.cyz` source to C and invokes a
system C compiler. The compiler is written in Rust and prioritizes explicit typing, strict
scoping, and compile-time pointer/reference lifetime checking.

```cyz
include io;

int main() {
    arr[int32] scores = [10, 20, 30];
    io.printf("scores: {} ({} items)\n", scores, scores.len);
    return 0;
}
```

## Build

```sh
cargo build --release
```

The binary is `target/release/cyz`.

## Quick start

```sh
# Compile and run an example
cargo run -- example/main.cyz -o app
./app

# Scaffold a project
cargo run -- new hello
cd hello
../target/release/cyz src/main.cyz -o hello
./hello
```

## Features

- Signed/unsigned integers (8–128 bit), floats, `bool`, `char`, `string`.
- Exact static typing with no implicit conversions; explicit `as` casts.
- `const` and `global` variables.
- Functions, `if`/`else`, C-style `for` loops.
- Heap-backed arrays with `.len`, bounds-checked indexing, nesting, and printing.
- `ptr`/`ref` handles with transparent access and compile-time lifetime/destruction checks.
- Modules via `include` with exported functions (`module.name(...)`) and privacy.
- Localized diagnostics (`en`, `es`).
- Executables, object files (`-c`), shared libraries (`-shared`), and C emission
  (`--emit-c`).

## Documentation

- [Language overview](docs/language.md)
- [Specification](docs/spec.md)
- [Compiler usage](docs/compiler.md)
- [Semantic rules](docs/semantics.md)
- [Standard library](docs/stdlib.md)

## Testing

```sh
cargo test
```

## Status

Version `0.0.1`. The language is under active development. See the
[specification's limitations](docs/spec.md#14-limitations) and [TODO](todo.md) for what is
not implemented yet.

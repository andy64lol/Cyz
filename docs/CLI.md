# CLI

Compiler command-line reference.

## Basic usage

```sh
cyz <file.cyz> [options]
cyz new <project-name>
```

## Options

| Option | Description |
|---|---|
| `-o <file>` | Output file path. |
| `-c` | Compile only; produce an object file. |
| `-shared`, `--shared` | Produce a shared library (compiled with `-fPIC`). |
| `--emit-c` | With the C backend, write generated C and stop. |
| `--cc <prog>` | C backend compiler. Defaults to `$CYZ_CC`, then `cc`. |
| `--backend <name>` | Select `c` (default) or `native` (direct machine code). |
| `--target <arch>` | Native target: `x86_64` or `aarch64`/`arm64`; defaults to the host. |
| `-I <dir>` | Add an include search directory. Repeatable; `-Idir` also works. |
| `--lang <code>` | Message locale: `en` or `es`. |
| `--debug` | Emit C `#line` directives and compile with `-g -O0`. |
| `-h`, `--help` | Show help and exit. |
| `-V`, `--version` | Show the compiler version and exit. |
| `--` | Treat all following arguments as the input file. |

Long options that take a value accept both `--opt value` and `--opt=value`.

### Default output names

| Mode | Default output |
|---|---|
| executable | `a.out` |
| `-c` | `<input-stem>.o` |
| `-shared` | `lib<input-stem>.so` |
| `--emit-c` | `<input-stem>.c` |

`-c` and `-shared` cannot be used together. Exactly one input file is accepted. Options that
require a value must receive one; unknown options are rejected.

### Intermediate C file

With the C backend, normal builds write `<output>.c`, invoke the C compiler, then remove the
C file. Set `CYZ_KEEP_C=1` to keep it:

```sh
CYZ_KEEP_C=1 cyz main.cyz -o app
# leaves app.c next to app
```

## Native backend

`--backend native` lowers the supported scalar subset to machine code and writes a native
relocatable object directly—there is no assembly output or assembler invocation. It supports
x86-64 and AArch64 Linux object targets, integer, boolean, and pointer types in function
signatures, local functions, scalar expressions, conditionals, and fixed-arity `extern "C"`
calls. Cross-target `-c` output is supported; linking executables is currently host-target
only. String values, includes, variadic calls, aggregate types, and most other language
features are not supported yet; unsupported programs fail explicitly instead of falling back
to C. The system linker driver is used only to link the emitted object into an executable.

```sh
cyz main.cyz --backend native -o app
# Cross-compile an ARM64 object file without an assembler:
cyz main.cyz --backend native --target aarch64 -c -o main-arm64.o
```

## Examples

```sh
# Build an executable
cyz example/main.cyz -o app
./app

# Build an object file
cyz example/example.cyz -c -o example.o

# Build a shared library
cyz example/example.cyz -shared -o libexample.so

# Emit generated C and inspect it
cyz example/main.cyz --emit-c -o main.c

# Keep the generated C during a normal build
CYZ_KEEP_C=1 cyz example/main.cyz -o app

# Choose a compiler and an include directory
cyz src/main.cyz --cc clang -I vendor -o app

# Spanish diagnostics
cyz --lang es src/main.cyz

# Debug-friendly C with source mapping
cyz --debug src/main.cyz -o app

# Scaffold a project
cyz new hello
cd hello
cyz src/main.cyz -o hello
```

## Project scaffolding

`cyz new <name>` creates:

```text
<name>/
  cyz.toml
  src/main.cyz
```

`cyz.toml`:

```toml
[package]
name = "<name>"
version = "0.0.3"
entry = "src/main.cyz"
```

`src/main.cyz` is a minimal program that includes `io` and prints a greeting.

Manifest-driven builds are available: `cyz build`, `cyz run`, and `cyz check` read
`cyz.toml` (see `cyz new`). The incremental cache key includes source files, dependency
contents, compiler version, command, build flags, and `--cc`, so changing any of those forces a
rebuild.

`cyz fmt` formats a file (or the manifest entry) canonically from the AST and is idempotent.
`cyz lint` reports non-fatal warnings such as unused variables/parameters, shadowed globals,
unreachable code, and deprecated C-style `io.printf` format strings.

`cyz lsp` runs a JSON-RPC language server over stdio. It publishes diagnostics on open/change
and supports completion, hover, go-to-definition, and document symbols with matching
`initialize` capabilities.

Dependency commands: `cyz add`, `cyz remove`, `cyz fetch`, and `cyz update`.

## C compiler flags

| Mode | Flags |
|---|---|
| normal | `-O2` |
| `--debug` | `-g -O0` |
| `-c` | `-c <c-file> -o <object>` |
| `-shared` | `-shared -fPIC <c-file> -o <library>` |

Add your own flags by wrapping the C compiler, for example `--cc 'cc -Wall'` is not
supported as a single string; use `CYZ_CC` with a wrapper script if you need extra flags.

## Exit status

- `0` on success.
- `1` on any lexer, parser, semantic, codegen, driver, or C compiler failure.
- Generated programs exit `1` on an array bounds failure.

[← Docs index](README.md)

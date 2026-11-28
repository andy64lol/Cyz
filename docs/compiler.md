# Compiler Usage

`cyz` is a C-transpiling compiler for `.cyz` source files. It lexes, parses, performs
semantic analysis, generates C, and invokes a system C compiler.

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
| `--emit-c` | Write generated C and stop; does not invoke `cc`. |
| `--cc <prog>` | C compiler to invoke. Defaults to `$CYZ_CC`, then `cc`. |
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

For normal builds, the compiler writes `<output>.c`, invokes the C compiler, then removes
the C file. Set `CYZ_KEEP_C=1` to keep it:

```sh
CYZ_KEEP_C=1 cyz main.cyz -o app
# leaves app.c next to app
```

## Environment variables

| Variable | Effect |
|---|---|
| `CYZ_CC` | Default C compiler when `--cc` is not given. |
| `CYZ_LANG` | Default message locale (`en`, `es`). `--lang` overrides it. |
| `CYZ_KEEP_C` | `1` keeps the generated C file after a successful build. |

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
version = "0.0.2"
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

## Compilation pipeline

1. Read the main source file.
2. Lex into tokens with byte spans.
3. Parse into an AST.
4. Resolve includes (recursively) and run semantic analysis:
   types, scopes, literal ranges, definite assignment, pointer/reference lifetimes, module
   visibility, include cycles, and name collisions.
5. Run the optimizer: integer constant folding and removal of code after terminators.
6. Generate C:
   runtime prelude, array helpers, `.len`, typed formatting, module name mangling,
   constant folding, global hoisting, and optional `#line` directives.
7. Invoke the C compiler to produce an executable, object file, or shared library.

## Include resolution

`include name;` searches:

1. the directory of the including file,
2. the main input file's directory,
3. each `-I` directory, in order,
4. `<main-dir>/stdlib`,
5. `<cwd>/stdlib`,
6. `<cwd>`,
7. `stdlib/` and the plain name under up to four ancestors of the compiler executable,
8. if `name` has no extension, the same locations with `name.cyz`.

The first match wins. `io` is also available as a compiler-provided module even without
`include io;`.

## Diagnostics

```text
example/main.cyz:12:5: error: Type mismatch in assignment: expected Int32, got Int64
  note: Cyz requires exact static types with no implicit conversions
```

- Errors and notes include `filename:line:column`.
- Warnings use `warning:` and do not stop the build.
- Diagnostics are localized. All messages live in `src/messages.rs`.

## C compiler flags

| Mode | Flags |
|---|---|
| normal | `-O2` |
| `--debug` | `-g -O0` |
| `-c` | `-c <c-file> -o <object>` |
| `-shared` | `-shared -fPIC <c-file> -o <library>` |

Add your own flags by wrapping the C compiler, for example `--cc 'cc -Wall'` is not
supported as a single string; use `CYZ_CC` with a wrapper script if you need extra flags.

## Platform notes

Arch packages are produced for `x86_64` and `aarch64`. The `x86_64` image emits an additional
`cyz-debug` package with detached symbols; the Arch Linux ARM image does not generate that
package, so `cyz-debug` is **x86_64 only**. Release notes and package listings state this
explicitly.

Publishing a `vX.Y.Z` tag creates a GitHub Release with binaries, Arch packages, and
`SHA256SUMS`. When the repository secret `ANDY_REPO_TOKEN` is configured with write access to
`andy64lol/andy-repo`, the published release is also synced into that pacman repository;
without the secret the sync job skips.

## Exit status

- `0` on success.
- `1` on any lexer, parser, semantic, codegen, driver, or C compiler failure.
- Generated programs exit `1` on an array bounds failure.

## See also

- [Language overview](language.md)
- [Specification](spec.md)
- [Semantic rules](semantics.md)
- [Standard library](stdlibs/README.md)

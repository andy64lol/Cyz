# Compiler Usage

`cyz` is a C-transpiling compiler for `.cyz` source files. It lexes, parses, performs semantic analysis, generates C, and invokes `cc`.

## Basic usage
```sh
cyz <file.cyz> [options]
```

## Options
- `-o <file>`: output file path
  - default: `a.out` (executable), `<input>.o` with `-c`, `lib<input>.so` with `-shared`
- `-c`: compile only, produce an object file (`.o`)
- `-shared`: produce a shared library (`.so`, built with `-fPIC`)
- `--emit-c`: emit generated C source (`<output>.c`) and stop

## Examples
```sh
# Build executable
cyz example/main.cyz -o app

# Build object file
cyz example/example.cyz -c -o example.o

# Build shared library
cyz example/example.cyz -shared -o libexample.so

# Emit generated C
cyz example/main.cyz --emit-c -o out
```

## Pipeline
1. Lex source into tokens (with spans)
2. Parse into AST
3. Semantic analysis (types, scopes, definite assignment, pointer/reference rules, etc.)
4. C code generation
5. Invoke system C compiler (`cc`) unless `--emit-c`

Diagnostics are reported as `filename:line:column: error: ...` with notes when available.

## Next milestones (P0–P4 complete)

### P0 — correctness and usability (complete)

- [x] **Parser error spans**: `ParseError` carries the furthest failure span (kept across
      backtracking). CLI, lint, LSP, and module loading now render the offending
      `filename:line:column` instead of the last token.
- [x] **Nested-scope decision**: chose C-like visibility inward. Locals and parameters are
      visible in nested blocks; inner declarations still do not escape. Analyzer, tests,
      examples, `bench/fib.cyz`, and the scope docs were updated together.
- [x] **Formatter quality**: `cyz fmt` is now AST-based (`src/formatter.rs`) with canonical
      spacing/indentation; source spans preserve literal spellings. Idempotency and
      compile-after-format tests were added.

### P1 — tooling (complete)

- [x] **LSP beyond bootstrap**: extracted `src/lsp.rs`; added completion, hover,
      go-to-definition, document symbols, and advertised capabilities. Diagnostics now use
      precise spans. Added a JSON-RPC protocol test harness (`tests/lsp.rs`).
- [x] **Lint expansion**: added unused-parameter, shadowed-global, and deprecated raw
      `printf` warnings (with localized messages and notes); unreachable-code warning was
      already present and is covered by the analyzer.
- [x] **Cache key completeness**: the incremental hash now includes compiler version,
      command, flags, `--cc`, include/dependency directories, and their file contents.

### P2 — releases and packaging (complete)

- [x] **Tag-driven releases**: added `release.yml` for `vX.Y.Z` tags and manual dispatch.
      It builds binaries and both Arch packages, verifies the tag against `PKGBUILD`, writes
      release notes from git history, and attaches assets plus `SHA256SUMS`.
- [x] **Pacman repo sync**: added `sync-andy-repo.yml` (on release publish or dispatch).
      It downloads release assets and runs `andy-repo`'s `publish.sh` so pacman versions
      follow `Cargo.toml`. `publish.sh` was also fixed to tolerate docs without the old
      version; the workflow skips cleanly when `ANDY_REPO_TOKEN` is not configured.
- [x] **arm64 debug symbols**: documented that `cyz-debug` is x86_64-only because the
      Arch Linux ARM image does not emit detached symbols; release notes state this too.
- [x] **Test matrix coverage**: `ci.yml` now tests Ubuntu, aarch64, and macOS. The driver
      builds stdlib backends as `.dylib` on macOS instead of linking Linux `.so` files.

### P3 — language and runtime (complete)

- [x] **Unsigned 128-bit arithmetic**: added `u128` constant folding in the optimizer and
      code generator; signed expressions still fold as `i128`. Tests cover full-range
      literals and folded expressions.
- [x] **Multiple-error recovery**: `parse_all` recovers per item (up to 8 errors) and CLI,
      lint, fmt, and LSP report every parse diagnostic; the analyzer already aggregates
      semantic errors.
- [x] **Warning controls**: added `-Werror` and `--warn allow|warn|error`, wired through
      `sema::analyze_with` so warnings can be promoted to errors, with localized messages.
- [x] **Long-running memory policy**: added `arena.checkpoint()` / `arena.reset(id)`
      runtime hooks with a 200k-iteration stress test; 5M iterations stay at ~2 MB RSS.
      Added `unvar <type> <name>;` to release locals (owned strings/arrays are freed
      immediately) with checks against globals, handles, and live pointer/reference targets.

### P4 — stdlib and docs (complete)

- [x] **Module conformance tests**: added `tests/stdlib.rs` with a smoke test for every
      shipped module. Deterministic modules are compiled and executed; `net`, `tui`, and
      `raylib` are compile-only because they need a network, terminal, or display.
- [x] **Stdlib API reference**: `docs/stdlib/README.md` now lists signatures, return values, and
      error behavior for all modules, including the compiler-provided `arena` hooks.
- [x] **More stdlib backends**: added `text` and `fs` (C++17), `bits` (plain C), and `hash`
      and `path` (dependency-free Rust cdylibs). Each ships a `.cyz` wrapper, a backend under
      `stdlib/`, API docs, and conformance tests. Future modules follow the same pattern.

## Follow-up work (2026-11-28)

- [x] **Docs split**: `docs/stdlib.md` was replaced by `docs/stdlib/` with an index, one
      page per module, and separate array/runtime pages; all doc links were updated.
- [x] **`unvar`**: language, analyzer, code generator, formatter, runtime owned-allocation
      registry, tests, and documentation for explicit local-variable release.

## Classes (2026-11-28)

- [x] **Class syntax**: `class C()` with `init(...)`, `fn` methods, `type this.field = value;`
      field declarations, `new C -> name(args);`, and `this` as the instance receiver.
      Constructor parameter types are inferred from field declarations; method return types
      are inferred when omitted.
- [x] **Inheritance**: `class D extends B()` inherits fields and methods. Inherited methods
      are called through a base-view cast; inherited fields can be re-declared in a derived
      constructor to infer parameter types (duplicates are collapsed).
- [x] **Feature decisions documented**: fields are public by default; no static members yet;
      `unvar C x;` is the drop equivalent; one `init` per class (no overloads yet); methods
      can modify fields via `this.field = value;`. See `docs/language.md` and `docs/spec.md`.
- [x] **Tests**: `tests/classes.rs` covers the requested example, inheritance with field
      mutation, duplicate-constructor rejection, and formatter round-tripping.

## Documentation website (2026-11-28)

- [x] **Docs structure from Lynxer**: split the guides into `install.md`, `CLI.md`,
      `types.md`, `functions.md`, `control-flow.md`, `classes.md`, `memory.md`, `modules.md`,
      `strings.md`, `language-server.md`, `errorlist.md`, and `limitations.md`. Stdlib pages
      live under `docs/stdlib/` with an index, mirroring Lynxer's layout.
- [x] **Static site generator**: copied and adapted Lynxer's `site/build.py`, `search.js`, and
      `style.css` for Cyz. `make docs` (or `python3 site/build.py`) renders 41 HTML pages with
      sidebar navigation, breadcrumbs, and JSON search into `site/`.
- [x] **Pages workflow**: `.github/workflows/docs.yml` rebuilds and deploys the generated
      `site/` on docs changes. All generated internal links were verified (0 broken).

## Workflow reorganization (2026-11-29)

- [x] **Per-platform workflows**: replaced the matrix `ci.yml`, `build-binaries.yml`, and
      `arch-package.yml` with `ci-linux-amd64.yml`, `ci-linux-arm64.yml`, `ci-macos.yml`,
      `build-linux-amd64.yml`, `build-linux-arm64.yml`, `arch-package-amd64.yml`, and
      `arch-package-arm64.yml`, following Lynxer's one-workflow-per-platform layout.
- [x] **Shared scripts**: extracted repeated CI logic into `.github/scripts/`:
      `install-arch-deps.sh`, `build-arch-package.sh`, `stage-release-assets.sh`,
      `write-release-notes.sh`, and `sync-andy-repo.sh`. `release.yml` and
      `sync-andy-repo.yml` now call them instead of duplicating shell blocks.
- [x] **Validation**: all workflow YAML parses and all shell scripts pass `bash -n`.

## Examples (2026-11-29)

- [x] **Updated `example/main.cyz`**: now also demonstrates classes, inheritance, `unvar`,
      full-width `uint128` literals, arena checkpoints, and the C++/Rust stdlib modules.
- [x] **New guides**: `example/classes.cyz` (constructor, methods, inheritance, field
      mutation, release) and `example/variables.cyz` (typing, definite assignment, arrays,
      `unvar`, arena checkpoints).
- [x] **Coverage**: `valid_examples_compile` and all three CI jobs now compile every
      `example/*.cyz`.

## Future language features

- [x] **Closures / lambda expressions** and function values (non-capturing lambdas + function values).
- [x] **Macros / compile-time metaprogramming** (expression and statement macros via `macro`).
- [x] **Async/await and concurrency primitives** (pthread-backed `async`/`await` task handles).
- [x] **Dynamic dispatch / vtables** for traits (`dyn Trait`).
- [x] **Pattern guards** with complex expressions.
- [x] **Package manager** and remote dependency resolution (`cyz add`, git/cargo/path deps).
- [x] **Incremental compilation and caching** (`cyz build` hash cache).
- [x] **Language server (LSP)** and editor integration (`cyz lsp`).
- [x] **Formatter** (`cyz fmt`) and linter (`cyz lint`).

## Completed

### Baseline
- [x] **Versioning**: project version `0.0.3`.
- [x] **Diagnostics**: source locations (line/column/span) across lexer, parser, semantic
      analysis, and codegen; `filename:line:column: error: ...` with notes.
- [x] **Translation/i18n keys**: all user-facing messages centralized in
      `src/messages.rs` with stable functions, including CLI, diagnostics, lexer, parser,
      semantic, codegen, and runtime messages.
- [x] **Type checking & semantic analysis (baseline)**: symbol tables/scopes, strict scope
      visibility, exact static typing, no implicit numeric conversions, validated `as`
      casts, pointer/reference tracking, lifetime/target validation, required
      `unptr`/`unref`, meaningful-use checks, and invalid destroy detection.
- [x] **Module/include system (baseline)**: include resolution for local files and stdlib,
      module/export handling, duplicate include handling, and `io` as a stdlib module.
- [x] **String interpolation (baseline)**: `{expr}` and positional `{}` placeholders,
      including `io.printf` formatting and general interpolated strings.
- [x] **Scoping/name resolution rules (baseline)**: globals, block scopes, ordinary-variable
      nested-scope inaccessibility, and function/module resolution.
- [x] **Standard library / `io` separation**: `stdlib/io.cyz` with compiler/runtime-backed
      `io.printf` and `io.input`.
- [x] **Automated tests (baseline)**: `tests/semantic.rs` compiles valid/invalid programs
      and checks diagnostics and behavior.
- [x] **Example-driven conformance**: `example/*.cyz` compile; `example/main.cyz` runs with
      the expected output under current semantics.

### Specification and documentation
- [x] **Spec & semantics**: added `docs/spec.md` covering lexical structure, full grammar,
      types, scopes, expressions, literal typing, arrays, pointers/references, modules,
      data flow, evaluation, diagnostics, and limitations.
- [x] **Documentation refresh**: `docs/language.md`, `docs/CLI.md`,
      `docs/semantics.md`, `docs/stdlib/README.md`, and `docs/README.md` now describe the
      implemented language, CLI, semantics, array runtime, and `io` module.

### Language implementation
- [x] **Arrays**: heap-backed runtime descriptor (`data`, `len`, `elem_size`, `kind`),
      literals, `.len`, typed element storage, nested arrays, passing/assignment with
      shared storage, runtime bounds checking, and recursive pretty-printing.
- [x] **Pointers & refs correctness**: target/type validation, same-scope rules, global
      targets, transparent read/write, path-sensitive destruction, meaningful-use checks,
      double-destroy rejection, and handle parameters.
- [x] **Definite assignment**: path-sensitive analysis across branches and loops, including
      constant-condition pruning and per-symbol initialized sets.
- [x] **Module/include system**: canonical-path deduplication, include-cycle detection with
      chain reporting, module-stem collision detection, exported-function lookup as
      `module.member`, private module functions, internal name rewriting, and C
      namespacing.
- [x] **Literals/conversions**: value-based integer literal typing, contextual range
      checks (signed/unsigned/char), rejection of negative unsigned literals, float literal
      compatibility, and constant integer folding.
- [x] **Codegen/runtime**: type-directed formatting instead of heuristic `%d`, booleans as
      `true`/`false`, typed array printing, pointer/reference transparency, simple constant
      folding, global hoisting, non-constant global initializer insertion, and optional
      `#line` source mapping.
- [x] **Testing**: 13 lexer/parser/codegen unit tests, 14 end-to-end feature tests
      (`tests/features.rs`), and 15 semantic tests (`tests/semantic.rs`); 42 tests total.
- [x] **CLI**: `-h/--help`, `-V/--version`, `-o`, `-c`, `-shared`, `--emit-c`, `--cc`,
      repeatable `-I`, `--lang`, `--debug`, `--`, option validation, output naming, and
      `cyz new`.
- [x] **Localization runtime**: locale selection through `CYZ_LANG` and `--lang` with `en`
      and `es` catalogs.
- [x] **CI/build checks**: `.github/workflows/ci.yml` builds and tests on Ubuntu and macOS
      and compiles the examples.

## Remaining / next

- [x] **Memory ownership**: arrays, interpolated strings, and `io.input` results are
      heap-allocated and never freed. Design an ownership/destruction model (or document a
      deliberate leak policy) before adding long-running workloads.
- [x] **Array completeness**: typed empty literals, growth/slicing (if specified), and
      full 128-bit element printing.
- [x] **Return completeness**: diagnose non-`void` functions that can fall off the end.
- [x] **Loop scope consistency**: the analyzer treats a `for` body as sharing the enclosing
      scope (matching existing examples), while C scopes the body. Decide whether to make
      the analyzer reject post-loop use of body-only declarations or to change the
      language rule.
- [x] **Module globals**: decide whether to support `module.global` access.
- [x] **Manifest builds**: `cyz new` writes `cyz.toml`, but there is no build command that
      reads it yet.
- [x] **Raw `printf` safety**: `io.printf` with a plain string and extra arguments is a C
      `printf` pass-through; consider validating or deprecating it.
- [x] **Warnings**: unused variables and other non-fatal lints are not implemented.
- [x] **Platform coverage**: broaden CI beyond Ubuntu and macOS if other targets are
      supported.

## Deferred / not applicable

These features are **not specified** by the current language; implementing them would
require a language design decision, parser changes, and new semantics. They are
intentionally not implemented:

- [x] Structs, enums, unions, type aliases, generics, traits/interfaces.
- [x] Methods on user-defined types.
- [x] Pattern matching.
- [x] Exceptions / error handling.
- [x] `while`, `break`, `continue`, `switch`, `do`, ternary.
- [x] Operator overloading and user-defined literals.

## Future

- [x] Optimization passes or an improved backend strategy.
- [x] Richer debug information (DWARF mapping beyond `#line`).
- [x] Package/module management and tooling for `.cyz` projects.

## Borrowed from Lynxer (future work)

- [x] **Debugger** (`--debug` runtime) and source-level debugging (C `#line` mapping).
- [x] **Macros** and file-scoped public macros.
- [x] **First-class functions and closures** (non-capturing lambdas + function values).
- [x] **Templates / classes** with inheritance (`extends`, `super`).
- [x] **Enums with payloads** and pattern matching on payloads.
- [x] **Tuples** as first-class values (tuple type and indexing).
- [x] **importAs** — import a module under a custom alias (via `include X as alias`).
- [x] **Async I/O** and networking stdlib (TCP sockets via `net`).
- [x] **File system, process, and OS stdlib** modules (fileio, process, time).
- [x] **JSON, CSV, regex, encoding, compress, crypto** stdlib modules.
- [x] **SQLite and database** stdlib module.
- [x] **Graphics/game** stdlib (raylib via Rust backend).
- [x] **TUI** stdlib module (ncurses).
- [x] **Benchmark harness** (`make bench`).
- [x] **AUR / packaging** (PKGBUILD + release workflow).
- [x] **Authenticode signing** for Windows binaries/installers (N/A: Windows support out of scope).

## Verification (2026-11-28)

All checklist items above were audited against the implementation. `cargo build --release`,
`cargo test` (17 unit + 4 class + 24 feature + 3 LSP + 21 semantic + 22 stdlib tests), every `example/*.cyz`, every stdlib
module, and `make bench` pass.

Gaps found and fixed during the audit:

- Match-guard pattern bindings were dropped by the definite-assignment merge, so using a
  binding inside the arm body reported a false "used before assignment" error.
- `cyz run` on an up-to-date project printed "Project is up to date." and never executed it.
- Integer literals above `i128::MAX` could not be written even for `uint128`; literals now
  cover the full `u128` range and are range-checked against the target type.
- Every compile rebuilt and overwrote the shared `stdlib/raylib.so`, racing with concurrent
  compilers linking it; it is now refreshed only when missing and replaced atomically.
- `bench/fib.cyz` used ordinary locals inside a nested scope, which the language rejected;
  P0 adopted C-like nested visibility and restored the original recursive benchmark.


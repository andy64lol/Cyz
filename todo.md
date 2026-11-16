# Cyz Compiler TODO

## Completed (current baseline)
- [x] **Versioning**: set project version to `0.0.1`.
- [x] **Diagnostics**: add source locations (line/column/span) to lexer/parser/semantic/codegen-reported errors; improve messages and reporting (`filename:line:column: error`, notes where applicable).
- [x] **Translation/i18n keys**: centralize user-facing compiler messages (CLI, diagnostics labels, lexer/parser/codegen/semantic errors and notes) in `src/messages.rs` with stable translation keys and message catalog functions.
- [x] **Type checking & semantic analysis (baseline)**: symbol table/scope tracking; strict scope visibility (ordinary vars not accessible from nested scopes, `global` visibility rules); exact static type checks; reject implicit numeric conversions; validate explicit `as` casts; baseline definite-assignment checks; pointer/reference tracking, lifetime/target validation, required `unptr`/`unref`, meaningful-use checks, and invalid destroy detection.
- [x] **Module/include system (baseline)**: include path resolution for local files and stdlib, module/export handling, and duplicate include handling; `io` provided as a separate stdlib module (`stdlib/io.cyz`).
- [x] **String interpolation (baseline)**: expression/placeholder interpolation support in supported contexts (including `io.printf` formatting paths as implemented).
- [x] **Scoping/name resolution rules (baseline)**: globals, block scopes, ordinary-variable nested-scope inaccessibility, and function/module resolution consistent with current examples.
- [x] **Standard library / `io` separation (baseline)**: `stdlib/io.cyz` module with compiler/runtime-intrinsic-backed `io.printf`/`io.input`.
- [x] **Automated tests (baseline)**: integration/e2e semantic tests compiling valid/invalid `.cyz` programs and validating diagnostics/behavior (`tests/semantic.rs`).
- [x] **Example-driven conformance (current examples)**: `example/*.cyz` compile and `example/main.cyz` runs with expected/improved output under current semantics.
- [x] **Documentation**: usage guide, language overview, semantic rules, stdlib docs, and architecture/pipeline notes (`docs/`).

## Remaining / next
- [ ] **Spec & semantics**: define/document full `.cyz` language semantics formally (types, scoping, pointers/refs, arrays, modules, evaluation rules).
- [ ] **Arrays**: complete array representation/metadata (length), safe indexing behavior, literals/returns/passing semantics, and general printing/formatting support.
- [ ] **Pointers & refs correctness**: complete full intended semantics (target forms/aliasing/lifetimes/interactions) and path-sensitive enforcement (e.g. destruction on all control-flow paths).
- [ ] **Definite assignment**: path-sensitive analysis across all control-flow branches.
- [ ] **Module/include system**: full namespace/import/visibility semantics, multi-file build model details, and include-cycle handling.
- [ ] **Literals/conversions**: fully specified/enforced numeric/char/string literal rules and conversions (including overflows and complete literal typing).
- [ ] **Language features**: add missing specified features (e.g. structs/enums, methods, pattern matching, generics, error handling), if/when specified.
- [ ] **Codegen/runtime**: replace heuristic printf/type lowering with fully correct formatting/conversions; safer memory/runtime model; improve C emission quality/portability.
- [ ] **Testing**: expand coverage (lexer/parser/codegen unit tests, more semantic/control-flow/path and runtime/output tests).
- [ ] **CLI**: help/version flags, better option validation, configurable `cc`, include paths, output naming controls.
- [ ] **Localization runtime**: load/select alternate translation catalogs/locales using the existing message keys.
- [ ] **CI/build checks** and regression coverage for supported platforms.

## Future
- [ ] Optimization passes or improved backend strategy.
- [ ] Debug info/source mapping.
- [ ] Package/module management and tooling ecosystem for `.cyz`.

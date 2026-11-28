# Limitations

## Current limitations

The following are **not** implemented and are not specified by the current language:

- Pointer arithmetic and explicit address-of (`&`) / dereference (`*`) expressions. Use
  `ptr`/`ref` declarations with `-> target` plus `unptr`/`unref` instead.
- Overflow/underflow diagnostics for runtime arithmetic. Literal ranges are checked, but
  wrapping results at runtime are not reported.
- Automatic reference counting for heap-backed values. `unvar` frees a value explicitly, but
  arrays copied by assignment share storage, so the programmer must release only the last
  alias. Internal arena allocations are still freed at process exit.
- C symbol isolation for top-level names that are not in modules; a name colliding with a
  libc symbol (for example `log` or `printf`) can produce a C compiler error.
- Debug information beyond C `#line` directives and the compiler's `-g -O0` output.

Implemented extensions are documented in [Language overview](language.md) and include
structs, unions, enums, type aliases, generics, traits/impls, methods, pattern matching,
exception handling, richer control flow, operator overloading, user literals, the package
manager and manifest builds, module-qualified globals, array growth/slicing,
return-completeness checking, and full 128-bit formatting.

Language extension proposals should update this document together with the parser,
analyzer, code generator, and tests.


[← Docs index](README.md)

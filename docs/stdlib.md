# Standard Library

The Cyz standard library is provided as modules that can be included from source.

## Module resolution
When compiling, `include <name>;` is resolved by searching (in order, implementation-dependent):
1. Relative to the including/source file directory
2. The compiler/input base directory
3. `stdlib/` under the input base directory
4. `stdlib/` next to the compiler executable (if present)

## `io`
Defined in [`stdlib/io.cyz`](../stdlib/io.cyz).

```cyz
include io;

io.printf("Hello {name}\n");
string line = io.input();
```

### `io.printf(...)`
- Prints formatted/interpolated output.
- Supports interpolation placeholders in format strings (e.g. `{expr}`, `{}` with positional arguments) as implemented by the compiler.

### `io.input() -> string`
- Reads a line from standard input and returns it as a `string`.

> Note: `io` operations are currently provided as compiler/runtime intrinsics for code generation and behavior, exposed as a standard library module.

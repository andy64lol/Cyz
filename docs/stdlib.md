# Standard Library

The Cyz standard library is provided as modules that can be included from source. The
current implementation ships `io` and a compiler-provided array runtime.

## Module resolution

`include <name>;` is resolved by searching, in order:

1. the directory of the including file,
2. the main input file's directory,
3. each `-I` directory, in order,
4. `<main-dir>/stdlib`,
5. `<cwd>/stdlib`,
6. `<cwd>`,
7. `stdlib/` and the plain name under up to four ancestors of the compiler executable,
8. if the name has no extension, the same locations with `.cyz` appended.

The first existing path wins. Exact names are tried before `.cyz`-appended names.

`io` is also a compiler-provided module: its members are available even without
`include io;`, for compatibility with existing programs. Including `stdlib/io.cyz`
documents the dependency and is recommended.

## `io`

Source: [`stdlib/io.cyz`](../stdlib/io.cyz).

```cyz
include io;

io.printf("Hello {name}\n");
string line = io.input();
```

### `io.printf(...)`

Prints formatted/interpolated output to standard output.

Supported forms:

```cyz
io.printf("plain text\n");
io.printf("{name}\n");                 // interpolation
io.printf("sum = {a + b}\n");          // expression interpolation
io.printf("value: {}\n", name);        // positional placeholder + argument
io.printf("%d\n", n);                  // C-style pass-through (no {})
```

Formatting rules:

- `{expr}` is formatted according to the static type of `expr`.
- `{}` consumes the next extra argument; unmatched `{}` is printed literally.
- Literal `%` in interpolated text is escaped.
- Booleans print `true` / `false`.
- Arrays print recursively as `[a, b, c]`.
- Pointers and references print their target values.
- `int128`/`uint128` are printed with full precision by the runtime formatter.
- Floats use `%f`; array elements use `%g`.

If the first argument is a plain string with no interpolation and no `{}`, remaining
arguments are passed through to C `printf`. This is an escape hatch: the string must then
contain valid C format specifiers.

### `io.input() -> string`

Reads one line from standard input, strips the trailing newline, and returns a newly
allocated `string`. The buffer is limited to 4095 bytes per call.

```cyz
string name = io.input();
io.printf("Hello {name}\n");
```

## Array runtime

Arrays are implemented by generated C helpers, not by a `.cyz` module. This section
describes the observable behavior.

### Representation

```c
typedef struct {
    void   *data;
    size_t  len;
    size_t  elem_size;
    int32_t kind;
} cyz_array;
```

- `data` points to heap storage allocated with `malloc`.
- `len` is the number of elements, exposed as `.len` (`int32`).
- `elem_size` is the size of one element.
- `kind` identifies the element type for printing and nested arrays.

### Creation

Array literals are compiled to `cyz_make_array`, which allocates storage and copies the
elements:

```cyz
arr[int32] values = [10, 20, 30];
arr[char] letters = ['a', 'b'];
arr[arr[int32]] matrix = [[1, 2], [3, 4]];
arr[int32] empty = [];
```

- The element type is inferred from the first element.
- An empty literal is `arr[int32]`.
- Elements are evaluated left to right, then copied.

### Indexing and bounds

```cyz
int32 first = values[0];
values[1] = 42;
```

Every index goes through a bounds check:

```c
cyz_index(array, index)
```

If `index < 0` or `index >= len`, the program prints:

```text
Array index out of bounds
```

to stderr and exits with status `1`.

### Length

```cyz
int32 n = values.len;
```

`.len` has type `int32`. It reflects the descriptor's length and never changes because
there is no growth API.

### Copy and aliasing

```cyz
arr[int32] a = [1, 2];
arr[int32] b = a;   // descriptor copy, shared storage
b[0] = 99;
io.printf("{}\n", a); // [99, 2]
```

Passing an array to a function also copies the descriptor and shares storage.

### Printing

Arrays are formatted recursively:

```cyz
io.printf("{}\n", [1, 2, 3]);          // [1, 2, 3]
io.printf("{}\n", [[1, 2], [3, 4]]);   // [[1, 2], [3, 4]]
io.printf("{}\n", ['a', 'b']);         // [a, b]
```

The runtime uses the `kind` tag to pick the correct element formatter. `int128` and
`uint128` elements print through `long long`, so values outside the 64-bit range are
truncated.

### Memory

There is no array destruction API. Array storage is never freed; programs that create
arrays in long-running loops will grow memory use. Strings produced by `io.input` and
interpolated strings are also heap-allocated and not freed.

## Runtime errors

| Condition | Message | Exit code |
|---|---|---|
| Array index out of bounds | `Array index out of bounds` | 1 |
| Allocation failure | `out of memory` | 1 |

## Localization

Runtime messages are emitted from generated C but sourced from `src/messages.rs`, so they
follow the `--lang` / `CYZ_LANG` selection at compile time.

## Future modules

No other standard modules are currently shipped. Additional modules should be added under
`stdlib/` and documented here.

## math

`include math;`

- `math.sqrt(x)`, `math.pow(a, b)`, `math.sin(x)`, `math.cos(x)`, `math.tan(x)`
- `math.abs(x)` (int32), `math.floor(x)`, `math.ceil(x)`

Backed by the C++ standard library (`stdlib/math.cpp`).

## strings

`include strings;`

- `strings.length(s)` — byte length of a string.
- `strings.compare(a, b)` — `strcmp`-style ordering.
- `strings.concat(a, b)` — concatenate two strings.

## random

`include random;`

- `random.rand()` — pseudo-random integer.
- `random.srand(seed)` — seed the generator.
- `random.rand_range(lo, hi)` — inclusive range.

## fileio

`include fileio;`

- `fileio.read(path)` — read entire file as string.
- `fileio.write(path, data)` — write string to file (truncate).
- `fileio.exists(path)` — 1 if file exists.

## time

`include time;`

- `time.now_ms()` — current time in milliseconds.
- `time.year()` — current year.

## process

`include process;`

- `process.system(cmd)` — run a shell command.
- `process.getenv(name)` — environment variable value.

## json

`include json;`

- `json.quote(s)` — quote and escape a string as a JSON string.

## csv

`include csv;`

- `csv.escape(s)` — quote a field for CSV.

## regex

`include regex;`

- `regex.is_match(pattern, text)` — full-match test.

## encoding

`include encoding;`

- `encoding.base64(s)` — Base64-encode a string.

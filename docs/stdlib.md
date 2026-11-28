# Standard Library

The Cyz standard library is provided as modules that can be included from source. It ships
console I/O, math, string/encoding helpers, file/process/time/OS modules, SQLite, networking,
TUI, raylib graphics, and a compiler-provided arena and array runtime.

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

## Module API reference

All modules except `io` are `.cyz` wrappers under `stdlib/` that call a shared-library
backend (`<name>.so` on Linux, `<name>.dylib` on macOS). C++ backends are compiled on demand
when the library is missing; `raylib` is a Rust cdylib built by its `Cargo.toml`. `include
<name>;` normally resolves the wrapper; use `include <name>.cyz;` when a directory with the
same name exists (`raylib`). Every function listed below is explicitly `export`ed.

Functions returning `string` return a newly allocated buffer owned by the process-lifetime
arena. Functions returning `int32` use `1` for success and `0` for failure unless noted.

### math

`include math;` — backed by `stdlib/math.cpp`.

| Function | Signature | Notes |
|---|---|---|
| `sqrt` | `float64 sqrt(float64 x)` | square root |
| `pow` | `float64 pow(float64 a, float64 b)` | `a` raised to `b` |
| `sin`, `cos`, `tan` | `float64 f(float64 x)` | radians |
| `abs` | `int32 abs(int32 x)` | absolute value |
| `floor`, `ceil` | `float64 f(float64 x)` | rounding |

### strings

`include strings;` — backed by `stdlib/strings.cpp`.

| Function | Signature | Notes |
|---|---|---|
| `length` | `int32 length(string s)` | byte length |
| `compare` | `int32 compare(string a, string b)` | `strcmp`-style ordering |
| `concat` | `string concat(string a, string b)` | new string |

### json, csv, encoding

`include json;`, `include csv;`, `include encoding;`

| Module | Function | Signature | Notes |
|---|---|---|---|
| `json` | `quote` | `string quote(string s)` | JSON string with surrounding quotes and escapes |
| `csv` | `escape` | `string escape(string s)` | quoted CSV field (`"` doubled) |
| `encoding` | `base64` | `string base64(string s)` | standard Base64 with padding |

### compress

`include compress;` — zlib backend (`-lz`).

| Function | Signature | Notes |
|---|---|---|
| `compress` | `string compress(string data)` | zlib-compressed bytes as a string |
| `decompress` | `string decompress(string data)` | inverse of `compress` |

Compressed data may contain NUL bytes; treating it as a C string truncates it. This module is
best suited to payloads where the compressed form stays printable.

### crypto

`include crypto;` — OpenSSL backend (`-lcrypto`).

| Function | Signature | Notes |
|---|---|---|
| `sha256` | `string sha256(string data)` | 64 lowercase hex digits |
| `md5` | `string md5(string data)` | 32 lowercase hex digits |

### regex

`include regex;` — C++ `std::regex`.

| Function | Signature | Notes |
|---|---|---|
| `is_match` | `int32 is_match(string pattern, string text)` | full match; `0` for invalid patterns |

### random

`include random;`

| Function | Signature | Notes |
|---|---|---|
| `rand` | `int32 rand()` | underlying `rand()` |
| `srand` | `void srand(uint32 seed)` | seed the generator |
| `rand_range` | `int32 rand_range(int32 lo, int32 hi)` | inclusive range |

### time

`include time;`

| Function | Signature | Notes |
|---|---|---|
| `now_ms` | `int64 now_ms()` | epoch milliseconds |
| `year` | `int32 year()` | local calendar year |

### fileio

`include fileio;`

| Function | Signature | Notes |
|---|---|---|
| `read` | `string read(string path)` | whole file; empty on failure |
| `write` | `int32 write(string path, string data)` | `1` on success (truncates) |
| `exists` | `int32 exists(string path)` | `1` if readable |

### process

`include process;`

| Function | Signature | Notes |
|---|---|---|
| `system` | `int32 system(string cmd)` | result of `system(3)` |
| `getenv` | `string getenv(string name)` | value or empty string |

`system` passes its argument to the shell; do not pass untrusted input.

### sqlite

`include sqlite;` — SQLite3 backend (`-lsqlite3`).

| Function | Signature | Notes |
|---|---|---|
| `open` | `int64 open(string path)` | handle index, `-1` on failure; `":memory:"` is supported |
| `exec` | `int32 exec(int64 h, string sql)` | `1` on success |
| `query` | `string query(int64 h, string sql)` | rows of `col|col\n`; empty on error |
| `close` | `void close(int64 h)` | release the handle |

### net

`include net;`

| Function | Signature | Notes |
|---|---|---|
| `connect` | `int64 connect(string host, int32 port)` | handle, negative on failure |
| `send` | `int32 send(int64 h, string data)` | `1` on success |
| `recv` | `string recv(int64 h)` | received bytes |
| `close` | `void close(int64 h)` | close the socket |

### tui

`include tui;` — ncurses backend (`-lncurses`), needs a terminal.

| Function | Signature |
|---|---|
| `init` | `void init()` |
| `end` | `void end()` |
| `clear` | `void clear()` |
| `refresh` | `void refresh()` |
| `print` | `void print(int32 y, int32 x, string s)` |
| `getch` | `int32 getch()` |

### raylib

`include raylib.cyz;` — Rust/cdylib backend, needs a display.

| Function | Signature |
|---|---|
| `init_window` | `void init_window(int32 w, int32 h, string title)` |
| `close_window` | `void close_window()` |
| `window_should_close` | `int32 window_should_close()` |

### arena

`arena` is compiler-provided (no include needed) and manages the process-lifetime allocation
arena used by strings, arrays, and interpolated results.

| Function | Signature | Notes |
|---|---|---|
| `checkpoint` | `uint64 checkpoint()` | snapshot of the current arena state; `UINT64_MAX` if exhausted |
| `reset` | `void reset(uint64 id)` | free everything allocated since that checkpoint |

Use checkpoints around long-running loop bodies to keep memory bounded. Values allocated after
a checkpoint must not be used after `reset`.


# Standard Library

The Cyz standard library is provided as modules included from source. Backends are written
in C++, C, and Rust; see each module page for signatures and behavior.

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

## Modules

| Page | Include | Backend | Purpose |
|---|---|---|---|
| [io](io.md) | `io` | compiler-provided + C++ backend | formatted output and input |
| [math](math.md) | `math` | C++ | square root, powers, trigonometry, rounding |
| [strings](strings.md) | `strings` | C++ | length, comparison, concatenation |
| [json](json.md) | `json` | C++ | JSON string quoting |
| [csv](csv.md) | `csv` | C++ | CSV field escaping |
| [encoding](encoding.md) | `encoding` | C++ | Base64 encoding |
| [compress](compress.md) | `compress` | C++ / zlib | zlib compression and decompression |
| [crypto](crypto.md) | `crypto` | C++ / OpenSSL | SHA-256 and MD5 |
| [regex](regex.md) | `regex` | C++ | regular-expression full match |
| [random](random.md) | `random` | C | seeding and bounded random integers |
| [time](time.md) | `time` | C++ | epoch milliseconds and calendar year |
| [fileio](fileio.md) | `fileio` | C++ | read, write, exists |
| [fs](fs.md) | `fs` | C++17 | mkdir, remove, exists, list |
| [process](process.md) | `process` | C | system command and environment lookup |
| [bits](bits.md) | `bits` | C | bitwise operations and popcount |
| [sqlite](sqlite.md) | `sqlite` | C++ / SQLite3 | open, exec, query, close |
| [net](net.md) | `net` | C++ | TCP connect, send, recv, close |
| [tui](tui.md) | `tui` | C++ / ncurses | terminal UI helpers |
| [raylib](raylib.md) | `raylib` | Rust cdylib | window init/close and close-query |
| [text](text.md) | `text` | C++17 | trim, case, replace, prefix/suffix tests |
| [hash](hash.md) | `hash` | Rust cdylib | FNV-1a and djb2 hashes |
| [path](path.md) | `path` | Rust cdylib | join, filename, extension, parent |

Every function listed on the module pages is explicitly `export`ed. `include <name>;`
normally resolves the wrapper; use `include <name>.cyz;` when a directory with the same
name exists (`hash`, `path`, `raylib`).

Shared runtime behavior is documented separately:

- [Console I/O](io.md)
- [Array runtime](arrays.md)
- [Runtime errors and localization](runtime.md)

Source wrappers live in [`stdlib/`](../../stdlib/) and are built on first use.

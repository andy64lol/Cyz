# sqlite

[← Stdlib index](README.md)

Backend: **C++ / SQLite3**.

`include sqlite;` — SQLite3 backend (`-lsqlite3`).

| Function | Signature | Notes |
|---|---|---|
| `open` | `int64 open(string path)` | handle index, `-1` on failure; `":memory:"` is supported |
| `exec` | `int32 exec(int64 h, string sql)` | `1` on success |
| `query` | `string query(int64 h, string sql)` | rows of `col|col\n`; empty on error |
| `close` | `void close(int64 h)` | release the handle |

[← Stdlib index](README.md)

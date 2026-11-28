# fileio

[← Stdlib index](README.md)

Backend: **C++**.

`include fileio;`

| Function | Signature | Notes |
|---|---|---|
| `read` | `string read(string path)` | whole file; empty on failure |
| `write` | `int32 write(string path, string data)` | `1` on success (truncates) |
| `exists` | `int32 exists(string path)` | `1` if readable |

[← Stdlib index](README.md)

# compress

[← Stdlib index](README.md)

Backend: **C++ / zlib**.

`include compress;` — zlib backend (`-lz`).

| Function | Signature | Notes |
|---|---|---|
| `compress` | `string compress(string data)` | zlib-compressed bytes as a string |
| `decompress` | `string decompress(string data)` | inverse of `compress` |

Compressed data may contain NUL bytes; treating it as a C string truncates it. This module is
best suited to payloads where the compressed form stays printable.

[← Stdlib index](README.md)

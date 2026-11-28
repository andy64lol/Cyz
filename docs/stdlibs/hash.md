# hash

[← Stdlib index](README.md)

Backend: **Rust cdylib**.

`include hash.cyz;` — dependency-free Rust cdylib (`stdlib/hash/`).

| Function | Signature | Notes |
|---|---|---|
| `fnv1a64` | `uint64 fnv1a64(string s)` | 64-bit FNV-1a |
| `djb2` | `uint64 djb2(string s)` | djb2 with multiplier 33 |

Use the explicit `.cyz` include because a directory named `hash` also holds the Rust crate.

[← Stdlib index](README.md)

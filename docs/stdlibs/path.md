# path

[← Stdlib index](README.md)

Backend: **Rust cdylib**.

`include path.cyz;` — dependency-free Rust cdylib (`stdlib/path/`).

| Function | Signature | Notes |
|---|---|---|
| `join` | `string join(string a, string b)` | platform-aware join |
| `filename` | `string filename(string p)` | final component |
| `extension` | `string extension(string p)` | extension without the dot |
| `parent` | `string parent(string p)` | parent path |

Use the explicit `.cyz` include because a directory named `path` also holds the Rust crate.

All new backends follow the same rules as the existing ones: C/C++ libraries are built on
first use if missing, and Rust crates are built with `cargo build --release` and copied to
`stdlib/<module>.so` (`.dylib` on macOS).

[← Stdlib index](README.md)

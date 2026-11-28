# Installation

Building and configuring Cyz.

## Environment variables

| Variable | Effect |
|---|---|
| `CYZ_CC` | Default C compiler when `--cc` is not given. |
| `CYZ_LANG` | Default message locale (`en`, `es`). `--lang` overrides it. |
| `CYZ_KEEP_C` | `1` keeps the generated C file after a successful build. |

## Build from source

```sh
make build          # cargo build --release
make test
make install        # installs target/release/cyz to /usr/bin
```

Runtime dependencies for linked stdlib backends: `gcc`, `zlib`, `openssl`, `sqlite`, and
`ncurses`. Rust-backed modules are built on demand with `cargo`.

[← Docs index](README.md)

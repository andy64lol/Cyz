# Cyz

![Cyz](https://img.shields.io/badge/Cyz-compiler-blue?style=for-the-badge)
[![Build](https://github.com/andy64lol/Cyz/actions/workflows/ci.yml/badge.svg)](https://github.com/andy64lol/Cyz/actions/workflows/ci.yml)

Cyz is a small, statically typed language that compiles `.cyz` source to C and then
to a native executable via `cc`.

→ **[Documentation](docs/README.md)** | **[Language reference](docs/language.md)** | **[Stdlib](docs/stdlibs/README.md)**

## Quick start

```bash
make build
./target/release/cyz example/main.cyz -o main
./main
```

## Project layout

```
src/        Compiler (Rust)
stdlib/     Standard library (.cyz + C++ backends)
example/    Example programs
docs/       Documentation
tests/      Test suite
```

## License

MIT

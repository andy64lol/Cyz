# tui

[← Stdlib index](README.md)

Backend: **C++ / ncurses**.

`include tui;` — ncurses backend (`-lncurses`), needs a terminal.

| Function | Signature |
|---|---|
| `init` | `void init()` |
| `end` | `void end()` |
| `clear` | `void clear()` |
| `refresh` | `void refresh()` |
| `print` | `void print(int32 y, int32 x, string s)` |
| `getch` | `int32 getch()` |

[← Stdlib index](README.md)

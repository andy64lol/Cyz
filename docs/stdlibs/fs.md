# fs

[← Stdlib index](README.md)

Backend: **C++17**.

`include fs;` — C++17 `std::filesystem` backend (`stdlib/fs.cpp`).

| Function | Signature | Notes |
|---|---|---|
| `mkdir` | `int32 mkdir(string path)` | create directories recursively |
| `remove` | `int32 remove(string path)` | remove a file or empty directory |
| `exists` | `int32 exists(string path)` | `1` if the path exists |
| `list` | `string list(string path)` | entry names, one per line |

[← Stdlib index](README.md)

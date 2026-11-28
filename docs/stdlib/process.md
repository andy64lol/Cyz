# process

[← Stdlib index](README.md)

Backend: **C**.

`include process;`

| Function | Signature | Notes |
|---|---|---|
| `system` | `int32 system(string cmd)` | result of `system(3)` |
| `getenv` | `string getenv(string name)` | value or empty string |

`system` passes its argument to the shell; do not pass untrusted input.

[← Stdlib index](README.md)

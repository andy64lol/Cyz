# bits

[← Stdlib index](README.md)

Backend: **C**.

`include bits;` — plain C backend (`stdlib/bits.c`), no extra libraries.

| Function | Signature | Notes |
|---|---|---|
| `bit_and` | `int64 bit_and(int64 a, int64 b)` | bitwise AND |
| `bit_or` | `int64 bit_or(int64 a, int64 b)` | bitwise OR |
| `bit_xor` | `int64 bit_xor(int64 a, int64 b)` | bitwise XOR |
| `bit_not` | `int64 bit_not(int64 a)` | bitwise NOT |
| `shift_left` | `uint64 shift_left(uint64 v, int32 n)` | shift count masked to 0–63 |
| `shift_right` | `uint64 shift_right(uint64 v, int32 n)` | shift count masked to 0–63 |
| `popcount` | `int32 popcount(uint64 v)` | number of set bits |

[← Stdlib index](README.md)

# net

[← Stdlib index](README.md)

Backend: **C++**.

`include net;`

| Function | Signature | Notes |
|---|---|---|
| `connect` | `int64 connect(string host, int32 port)` | handle, negative on failure |
| `send` | `int32 send(int64 h, string data)` | `1` on success |
| `recv` | `string recv(int64 h)` | received bytes |
| `close` | `void close(int64 h)` | close the socket |

[← Stdlib index](README.md)

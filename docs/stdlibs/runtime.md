# Runtime errors and memory

[← Stdlib index](README.md)

## Error messages

| Condition | Message | Exit code |
|---|---|---|
| Array index out of bounds | `Array index out of bounds` | 1 |
| Invalid slice range | `Slice range out of bounds` | 1 |
| Allocation failure | `out of memory` | 1 |

Runtime messages are emitted from generated C but sourced from `src/messages.rs`, so they
follow the `--lang` / `CYZ_LANG` selection at compile time.

## Memory model

Cyz uses two allocation domains in generated C:

- The **arena** (`cyz_alloc`) holds internal runtime structures such as task handles and
  trait objects. It is released once at process exit.
- **Owned allocations** (`cyz_owned_alloc`) hold values the program can release: strings,
  interpolated results, and array data. They are registered so individual values can be
  freed; anything still owned at exit is reclaimed automatically.

`arr[T]` values copied by assignment share their backing storage. Treat an array value as
aliased until you know no other variable, parameter, or array holds it.

## `unvar`

```cyz
string line = io.input();
unvar string line;           // frees the string and invalidates the binding
```

`unvar <type> <name>;` requires an exact type match and a local variable. Globals and
pointer/reference handles are rejected: use `unptr`/`unref` for handles. A variable cannot be
released while a live pointer or reference still targets it. Reading or assigning a released
variable is a compile error.

Heap-backed strings and arrays are freed immediately; scalar bindings are simply marked
unusable. Do not `unvar` an array that another variable still aliases.

## `arena`

`arena` is compiler-provided (no include needed) and manages the process-lifetime arena.

| Function | Signature | Notes |
|---|---|---|
| `checkpoint` | `uint64 checkpoint()` | snapshot of the current arena state; `UINT64_MAX` if exhausted |
| `reset` | `void reset(uint64 id)` | free everything allocated since that checkpoint |

Use checkpoints around long-running loop bodies to keep arena memory bounded. Values
allocated after a checkpoint must not be used after `reset`.

[← Stdlib index](README.md)

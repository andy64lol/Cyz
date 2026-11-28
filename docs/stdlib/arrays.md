# Array runtime

Arrays are implemented by generated C helpers, not by a `.cyz` module. This section
describes the observable behavior.

## Representation

```c
typedef struct {
    void   *data;
    size_t  len;
    size_t  elem_size;
    int32_t kind;
} cyz_array;
```

- `data` points to heap storage allocated with `malloc`.
- `len` is the number of elements, exposed as `.len` (`int32`).
- `elem_size` is the size of one element.
- `kind` identifies the element type for printing and nested arrays.

## Creation

Array literals are compiled to `cyz_make_array`, which allocates storage and copies the
elements:

```cyz
arr[int32] values = [10, 20, 30];
arr[char] letters = ['a', 'b'];
arr[arr[int32]] matrix = [[1, 2], [3, 4]];
arr[int32] empty = [];
```

- The element type is inferred from the first element.
- An empty literal is `arr[int32]`.
- Elements are evaluated left to right, then copied.

## Indexing and bounds

```cyz
int32 first = values[0];
values[1] = 42;
```

Every index goes through a bounds check:

```c
cyz_index(array, index)
```

If `index < 0` or `index >= len`, the program prints:

```text
Array index out of bounds
```

to stderr and exits with status `1`.

## Length

```cyz
int32 n = values.len;
```

`.len` has type `int32`. It reflects the descriptor's length and never changes because
there is no growth API.

## Copy and aliasing

```cyz
arr[int32] a = [1, 2];
arr[int32] b = a;   // descriptor copy, shared storage
b[0] = 99;
io.printf("{}\n", a); // [99, 2]
```

Passing an array to a function also copies the descriptor and shares storage.

## Printing

Arrays are formatted recursively:

```cyz
io.printf("{}\n", [1, 2, 3]);          // [1, 2, 3]
io.printf("{}\n", [[1, 2], [3, 4]]);   // [[1, 2], [3, 4]]
io.printf("{}\n", ['a', 'b']);         // [a, b]
```

The runtime uses the `kind` tag to pick the correct element formatter. `int128` and
`uint128` elements print through `long long`, so values outside the 64-bit range are
truncated.

## Memory

Array data is heap-backed and owned. Use `unvar arr[T] name;` to release it when no other
variable aliases the same storage; see [runtime memory](runtime.md#memory) for details and for
`arena.checkpoint()` / `arena.reset()` hooks for long-running loops. Strings produced by
`io.input` and interpolated strings can be released with `unvar string name;` as well.

[← Stdlib index](README.md)

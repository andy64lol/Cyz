# `io`

Source: [`stdlib/io.cyz`](../../stdlib/io.cyz).

```cyz
include io;

io.printf("Hello {name}\n");
string line = io.input();
```

## `io.printf(...)`

Prints formatted/interpolated output to standard output.

Supported forms:

```cyz
io.printf("plain text\n");
io.printf("{name}\n");                 // interpolation
io.printf("sum = {a + b}\n");          // expression interpolation
io.printf("value: {}\n", name);        // positional placeholder + argument
io.printf("%d\n", n);                  // C-style pass-through (no {})
```

Formatting rules:

- `{expr}` is formatted according to the static type of `expr`.
- `{}` consumes the next extra argument; unmatched `{}` is printed literally.
- Literal `%` in interpolated text is escaped.
- Booleans print `true` / `false`.
- Arrays print recursively as `[a, b, c]`.
- Pointers and references print their target values.
- `int128`/`uint128` are printed with full precision by the runtime formatter.
- Floats use `%f`; array elements use `%g`.

If the first argument is a plain string with no interpolation and no `{}`, remaining
arguments are passed through to C `printf`. This is an escape hatch: the string must then
contain valid C format specifiers.

## `io.input() -> string`

Reads one line from standard input, strips the trailing newline, and returns a newly
allocated `string`. The buffer is limited to 4095 bytes per call.

```cyz
string name = io.input();
io.printf("Hello {name}\n");
```

[← Stdlib index](README.md)

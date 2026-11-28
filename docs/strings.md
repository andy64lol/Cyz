# Strings

String literals and interpolation.

## Strings and interpolation

```cyz
string name = "Cyz";
string greeting = "hello {name}";
io.printf("{}\n", greeting);
io.printf("sum = {1 + 2}\n");
io.printf("value: {}\n", name);     // positional placeholder
```

- `{expr}` interpolates an expression.
- `{}` is a positional placeholder and is meaningful in `io.printf` with extra arguments.
- Arrays, booleans, characters, numbers, and handles all have defined formatted forms.
- `io.input()` reads a line from standard input.

[← Docs index](README.md)

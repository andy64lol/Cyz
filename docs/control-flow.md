# Control Flow

Conditions must be `bool`; there is no truthiness.

## Control flow

```cyz
if (condition) {
    // ...
} else if (other) {
    // ...
} else {
    // ...
}

for (i = 0; i < 10; i += 1) {
    // ...
}

for (int32 j = 0; j < 10; j += 1) {
    // ...
}
```

- Conditions must be `bool`; there is no truthiness.
- A `for` initializer of the form `i = ...` implicitly declares `i` as `int32` if it is not
  already accessible.
- Loops create their own scope (init plus body). Blocks and `if`/`else` bodies also create
  scopes. Ordinary variables and parameters declared in an outer scope remain visible in
  nested scopes; declarations inside a nested scope do not escape it. `global` is only
  needed to share across functions or included files.
- `break` and `continue` may only appear inside a loop; `break` also exits a `switch`.
- `while`, `do ... while`, and `switch` are supported.

## Loops, switch, and ternary

```cyz
while (i < 3) { i += 1; }
do { i -= 1; } while (i > 0);

switch (i) {
    case 0: io.printf("zero\n"); break;
    default: io.printf("other\n"); break;
}

int32 t = i == 0 ? 7 : 8;
```

- `break` and `continue` are supported inside loops; `break` exits a `switch`.

## Pattern matching

```cyz
string kind(int32 n) {
    match (n) {
        0 => { return "zero"; }
        1 | 2 => { return "small"; }
        _ => { return "big"; }
    }
}
```

- `match` is an expression statement with arms `pattern => body`.
- Patterns: wildcards `_`, bindings, literals, enum variants, struct patterns, `or`.
- Guards: `pattern if (cond) => body`.
- `match` must be exhaustive for non-`void` use.

## Error handling

```cyz
try { throw "boom"; } catch (e) { io.printf("caught {e}\n"); }
```

- `throw` requires a `string` value.
- `try`/`catch` uses `setjmp`/`longjmp` at runtime.

[← Docs index](README.md)

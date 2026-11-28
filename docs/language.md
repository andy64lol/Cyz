# Language Overview

## Hello world

```cyz
include io;
include mylib/math as math;  // import under an alias

int main() {
    io.printf("Hello World!\n");
    return 0;
}
```

`int` is accepted as an alias for `int32`.

## Expressions and operators

- Arithmetic: `+ - * / %`
- Comparison: `== != < <= > >=`
- Logical: `&& || !`
- Assignment: `= += -= *= /=`
- Casts: `value as int64` or `(value as int64)`
- Indexing: `values[0]`
- Member access: `array.len`, `module.function(...)`

Cyz does not silently convert between typed values:

```cyz
int32 a = 1;
int64 b = a;          // error
int64 c = (a as int64); // ok
```

## Comments

```cyz
// line comment

/*
   block comment
*/
```

## Further reading

- [Specification](spec.md) — grammar, exact rules, limitations
- [Compiler usage](CLI.md) — CLI, environment variables, output formats
- [Semantic rules](semantics.md) — scoping, typing, data flow, pointer lifetimes
- [Standard library](stdlib/README.md) — `io` and the runtime array model

## Topic guides

- [Types and variables](types.md)
- [Functions](functions.md)
- [Control flow](control-flow.md)
- [Classes](classes.md)
- [Pointers, arrays, and memory](memory.md)
- [Modules and program structure](modules.md)
- [Strings and interpolation](strings.md)

[← Docs index](README.md)

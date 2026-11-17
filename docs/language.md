# Language Overview

This is a practical guide to the `.cyz` language as supported by the current compiler. For
the precise grammar and rule-by-rule semantics, see [the specification](spec.md).

## Hello world

```cyz
include io;

int main() {
    io.printf("Hello World!\n");
    return 0;
}
```

`int` is accepted as an alias for `int32`.

## Types

Scalar types:

- Signed integers: `int8`, `int16`, `int32`, `int64`, `int128`
- Unsigned integers: `uint8`, `uint16`, `uint32`, `uint64`, `uint128`
- Floats: `float32`, `float64`
- `bool`, `char`, `string`, `void`

Composite forms:

- Arrays: `arr[T]` (for example `arr[int32]`, `arr[arr[char]]`)
- Pointers: `ptr T`
- References: `ref T`

Cyz uses **exact static typing**. There are no implicit conversions between typed values;
use an explicit cast. Numeric literals and constant integer expressions are allowed in a
typed integer context and are range-checked.

```cyz
int8 small = 100;              // ok
int8 tooBig = 300;             // compile error
uint8 negative = -1;           // compile error
int64 converted = (small as int64);
```

## Variables and constants

```cyz
int32 value = 10;
const uint8 age = 30;
global string message = "Hello";
```

- Variables are mutable by default; `const` prevents assignment.
- `global` gives explicit global visibility, including from nested scopes and other files.
- Ordinary variables are visible **only in the exact scope where they are declared** — not
  in nested blocks. Use `global` when a value must be shared.
- Reading a variable before it is definitely assigned is a compile error.

```cyz
int32 count;
count = 1;          // assignment makes it initialized
int32 copy = count; // ok
```

## Functions

```cyz
arr[int32] getScores() {
    return [10, 20, 30];
}

void say(string message) {
    io.printf("{message}\n");
}

int main() {
    say("hi");
    return 0;
}
```

Function arguments are checked exactly. A non-`void` function should return on all paths;
the current compiler does not diagnose a missing final `return`.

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
- Per established Cyz behavior, a loop body does **not** create a scope. Blocks and
  `if`/`else` bodies do.
- `break`, `continue`, and `while` are not part of the language.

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

## Arrays

```cyz
arr[int32] scores = [10, 20, 30];

io.printf("{}\n", scores);       // [10, 20, 30]
io.printf("{}\n", scores.len);   // 3
io.printf("{}\n", scores[0]);    // 10
scores[1] = 42;                  // [10, 42, 30]

arr[arr[int32]] matrix = [[1, 2], [3, 4]];
io.printf("{}\n", matrix[1][0]); // 3
```

- Array literals allocate heap storage.
- `.len` is the array length as `int32`.
- Indexes must be integers and are bounds-checked at runtime. An out-of-bounds access
  prints `Array index out of bounds` and exits with status 1.
- Array assignment and passing copy the descriptor but **share storage**:
  ```cyz
  arr[int32] a = [1, 2];
  arr[int32] b = a;
  b[0] = 99;
  // a[0] is also 99
  ```
- Arrays are printed recursively in `[a, b, c]` form.
- There is currently no array destruction API; storage lives for the process lifetime.

## Pointers and references

```cyz
int32 x = 1;

ptr int32 p -> x;
io.printf("{p}");   // prints x
p = 2;              // writes through to x
unptr int32 p -> x;

int32 y = 1;
ref int32 r -> y;
r = 3;              // writes through to y
unref int32 r -> y;
```

- `ptr T name -> target;` and `ref T name -> target;` create handles to an existing
  variable.
- The target must be an identifier with the exact type `T`.
- For local targets, the handle and target must be declared in the same scope and the
  target must be initialized.
- A global target may be used from any scope.
- Reading a handle yields the target's value; assigning to a handle writes through to the
  target. Handles are never retargeted.
- Handles must be explicitly destroyed with `unptr`/`unref` before leaving their scope, on
  every control-flow path.
- A handle must be meaningfully used (read, written through, or passed to a handle
  parameter).

Handle parameters:

```cyz
void show(ptr int32 p) {
    io.printf("{p}\n");
}

void bump(ref int32 r) {
    r = r + 1;
}
```

## Modules and exports

```cyz
include io;            // standard module
include example.cyz;   // local module

export isTrue;         // make this module's function importable
```

- Importers access exported functions as `module.name(...)`.
- Non-exported module functions are private.
- Exported functions are namespaced in generated C.
- File-scope `global` variables from included files are visible by plain name.
- Include paths are searched relative to the including file, the main file directory,
  `-I` directories, and standard library locations.
- Include cycles and module-name collisions are compile errors.

```cyz
// example.cyz
include io;

bool isTrue(bool value) {
    return value;
}

export isTrue;
```

```cyz
// main.cyz
include io;
include example.cyz;

int main() {
    io.printf("{}\n", example.isTrue(false));
    return 0;
}
```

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

## Comments

```cyz
// line comment

/*
   block comment
*/
```

## Program structure

- If `int main()` exists, it is the entry point.
- Top-level ordinary declarations and statements are only executed when no `main` exists;
  they are not visible inside functions.
- A `global` declaration inside a function is hoisted to file scope and initialized where
  it is declared.
- File-scope globals with non-constant initializers are initialized at the start of
  `main`.

## Further reading

- [Specification](spec.md) — grammar, exact rules, limitations
- [Compiler usage](compiler.md) — CLI, environment variables, output formats
- [Semantic rules](semantics.md) — scoping, typing, data flow, pointer lifetimes
- [Standard library](stdlib.md) — `io` and the runtime array model

# Language Overview

This is a practical overview of the `.cyz` language features supported by the current compiler implementation (based on existing examples and implemented semantics). It is not a complete formal specification.

## Modules / includes / exports
```cyz
include io;           // standard library module
include example.cyz;  // include a local .cyz file

export isTrue;        // export a symbol from a module/file
```
- `include` loads another module/file. `io` is provided by the standard library.
- Included files are resolved relative to the including file, the input base directory, and standard library locations (e.g. `stdlib/`).
- `export` marks names for module-style access/visibility as implemented by the compiler.

## Types
Primitive/scalar types include:
- Signed integers: `int8`, `int16`, `int32`, `int64`, `int128`
- Unsigned integers: `uint8`, `uint16`, `uint32`, `uint64`, `uint128`
- Floats: `float32`, `float64`
- `bool`, `char`, `string`, `void`

Composite/special forms:
- Arrays: `arr[T]` (e.g. `arr[int32]`, `arr[char]`)
- Pointers: `ptr T`
- References: `ref T`

## Variables and constants
```cyz
int32 value = 10;
const uint8 age = 30;
global string message = "Hello";
```
- Variables are mutable by default; `const` makes them immutable.
- `global` gives explicit global visibility (see semantic rules).
- Numeric literals may appear in typed contexts; implicit conversions between typed values are not allowed.

## Functions
```cyz
arr[int32] getScores() {
    return [10, 20, 30];
}

int main() {
    return 0;
}
```

## Control flow
```cyz
if (condition) {
    // ...
} else {
    // ...
}

for (i = 1; i >= 20; i += 1) {
    // ...
}
```
- `if`/`else` supported (including `else if` form as parsed).
- `for (init; cond; post) { ... }` supported.
- Per established example behavior, loops do not create a scope by themselves; block `{ ... }` creates a lexical scope.

## Expressions
- Literals: integers, floats, booleans (`true`/`false`), chars, strings
- Arrays: `[1, 2, 3]`, indexing: `arr[0]`
- Arithmetic/comparison/logical operators: `+ - * / % == != < <= > >= && || !`
- Assignment and compound assignment: `= += -= *= /=`
- Member access/calls: `io.printf(...)`, `example.isTrue(...)`
- Casts: `(expr as T)`
- Interpolated strings: `"hello {name}"`, with expression/placeholder support as implemented

## Pointers and references
```cyz
int32 x = 1;
ptr int32 p -> x;
unptr int32 p -> x;

int32 y = 1;
ref int32 r -> y;
r = 2;
unref int32 r -> y;
```
- `ptr T name -> target;` creates a pointer to a target variable.
- `ref T name -> target;` creates a reference/alias to a target variable.
- `unptr`/`unref` explicitly destroy pointer/reference bindings and are required by semantic rules.

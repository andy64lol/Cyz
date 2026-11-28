# Types

Cyz has exact static types with no implicit numeric conversions.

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
- `global` gives explicit visibility across functions, nested scopes, and other files.
- Ordinary variables are visible in their declaring scope and all nested scopes; they do
  not escape to an enclosing scope. Parameters behave the same way.
- Reading a variable before it is definitely assigned is a compile error.

```cyz
int32 count;
count = 1;          // assignment makes it initialized
int32 copy = count; // ok
```

Local variables can be released explicitly with `unvar`:

```cyz
string line = io.input();
// ... use line ...
unvar string line;   // invalidates the binding and frees its owned storage

arr[int32] values = [1, 2, 3];
unvar arr[int32] values;
```

- `unvar` requires the declared type and a local variable; globals cannot be `unvar`red.
- A pointer or reference that still targets the variable must be destroyed first with
  `unptr`/`unref`.
- Reading or assigning a variable after `unvar` is a compile error.
- Heap-backed strings and arrays are released immediately; scalar variables only lose their
  binding. Arrays shared by assignment are aliases: only `unvar` the last owner.

## Structs, unions, enums, and aliases

```cyz
struct Point { int32 x; int32 y; }
union Bits { int32 i; float32 f; }
enum Color { Red, Green = 4, Blue }
type Meters = float64;
```

- Struct literals: `Point { x: 3, y: 4 }`.
- Union literals initialize exactly one field: `Bits { i: 65 }`.
- Enums may have explicit values; variants are used as `Color.Green`.
- Type aliases may be generic: `type Box[T] = ...` (alias to a type).

## Generics

Generic functions and structs use explicit type arguments only:

```cyz
T identity[T](T x) { return x; }
struct Box[T] { T value; }

int32 main() {
    int32 v = identity[int32](42);
    Box[int32] b = Box[int32] { value: 9 };
    return 0;
}
```

[← Docs index](README.md)

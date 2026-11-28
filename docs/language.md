# Language Overview

This is a practical guide to the `.cyz` language as supported by the current compiler. For
the precise grammar and rule-by-rule semantics, see [the specification](spec.md).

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
- Loops create their own scope (init plus body). Blocks and `if`/`else` bodies also create
  scopes. Ordinary variables and parameters declared in an outer scope remain visible in
  nested scopes; declarations inside a nested scope do not escape it. `global` is only
  needed to share across functions or included files.
- `break` and `continue` may only appear inside a loop; `break` also exits a `switch`.
- `while`, `do ... while`, and `switch` are supported.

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
- [Standard library](stdlibs/README.md) — `io` and the runtime array model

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

## Classes

Classes are declared with `class`, optionally with `()` and an `extends` clause. An
`init(...)` constructor declares fields with `type this.field = value;`, and methods are
declared with `fn`:

```cyz
include io;

class Person() {
  init(name, age) {
    string this.name = name;
    int8 this.age = age;
  }
  fn introduce() {
    io.printf("I'm {this.name}, and I'm {this.age} old.\n");
    return 0;
  }
}

fn main() {
  new Person -> dude("Andy", 15);
  dude.introduce();
  unvar Person dude;
  return 0;
}
```

Constructor parameter types are inferred from the field declarations, so `name` becomes
`string` and `age` becomes `int8` in the example. Methods with no explicit return type infer
`int32` when they return a value and `void` otherwise.

| Question | Answer |
|---|---|
| Visibility | Fields are **public by default**; there is no `private` keyword. |
| Inheritance | Yes: `class Student extends Person()` inherits fields and methods. |
| Static methods | Not supported yet; define top-level functions instead. |
| Destructors | `unvar Class name;` is the drop equivalent. Heap-backed fields should be released explicitly; there is no automatic field destructor. |
| Constructors | One `init` per class; overloads are not supported yet. |
| Methods | Yes: methods can modify instance fields with `this.field = value;`. |

`new Class -> name(args);` declares a local instance and calls its constructor. Inherited
fields can be re-declared in a derived constructor to infer parameter types; duplicates are
collapsed. Inherited methods are called on derived instances and see the base fields.

## Traits and impls

```cyz
trait Show { string show(); }

impl Show for Point {
    string show() { return "point"; }
}

impl Point {
    int32 add(int32 other) { return self.x + other; }
}
```

- Methods receive `self` by value.
- Generic impls: `impl Box[T] { T get() { return self.value; } }`.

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

## Error handling

```cyz
try { throw "boom"; } catch (e) { io.printf("caught {e}\n"); }
```

- `throw` requires a `string` value.
- `try`/`catch` uses `setjmp`/`longjmp` at runtime.

## Operator overloading and user literals

```cyz
impl Vec2 {
    Vec2 add(Vec2 o) { return Vec2 { x: self.x + o.x, y: self.y + o.y }; }
}

literal ms = to_ms;
int32 to_ms(int32 n) { return n; }
// usage: 10ms
```

- Operator methods: `add sub mul div mod eq ne lt le gt ge neg not`.
- User literals are adjacent numeric suffixes: `10ms`.

## Arrays

```cyz
arr[int32] a = [1, 2, 3];
a.push(4);
int32 last = a.pop();
arr[int32] s = a.slice(0, 2);
a.insert(1, 9);
int32 removed = a.remove(0);
a.clear();
```

- `.len` and `.capacity` are available.
- Empty literals are typed by context: `arr[int32] a = [];`.
- Storage is shared and lives for the process lifetime; runtime bounds checks abort with a
  localized message.

## Warnings

- Unused variables and unreachable code after terminators (`return`, `break`, `continue`,
  `throw`) are reported as non-fatal warnings.

## Manifest builds

A `cyz.toml` describes a project:

```toml
[package]
name = "demo"
entry = "src/main.cyz"

[dependencies]
# local path dependencies
```

- `cyz build [--release] [--debug]` builds into `target/{debug,release}/`.
- `cyz run [--release]` builds and runs.
- `cyz check` analyzes without producing a binary.
- `cyz new <name>` scaffolds a project with `cyz.toml`.

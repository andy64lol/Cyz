# Cyz Language Specification

This document describes the `.cyz` language **as implemented by the compiler in this
repository** (version `0.0.2`). It is an implementation reference, not a promise about
future versions. Constructs that are parsed but not supported end-to-end are listed in
[Limitations](#14-limitations).

---

## 1. Source files

A Cyz program is one or more UTF-8 source files with the extension `.cyz`. The file passed
to the compiler is the *main file*; other files are loaded with `include`.

### 1.1 Lexical structure

- Whitespace separates tokens and is otherwise insignificant.
- Line comments start with `//` and run to the end of the line.
- Block comments start with `/*` and end with `*/`. They do **not** nest.
- Identifiers start with an ASCII letter or `_` and continue with ASCII letters, digits,
  or `_`.
- Keywords:

  ```
  include export global const
  int8 int16 int32 int64 int128
  uint8 uint16 uint32 uint64 uint128
  float32 float64 bool string char void
  arr ptr ref unptr unref unvar as
  return if else for true false
  ```

- Integer literals are decimal digits. `_` may be used as a digit separator
  (`100_000`). There are no hexadecimal, octal, binary, or exponent-only integer forms.
- Float literals are decimal digits, a `.`, and at least one digit (`3.14`, `0.5`).
  `_` is allowed in either part.
- String literals use double quotes and support the escapes `\n`, `\t`, `\r`, `\\`, `\"`,
  `\{`, `\}`, and `\0`. A backslash before any other character yields that character.
  Strings may contain interpolation braces (see [§6.8](#68-interpolated-strings)).
- Character literals use single quotes and support `\n`, `\t`, `\r`, `\\`, `\'`, and
  `\0`. A character literal holds one Unicode scalar value, but character *typing* uses
  the 0–255 range (see [§7](#7-literals-and-conversions)).
- Operators and punctuation: `( ) { } [ ] ; , . -> : + - * / % = == != < <= > >= += -= *= /=
  && || !`

### 1.2 Source encoding and locations

Spans are byte offsets into the source. Diagnostics report `filename:line:column`, where
lines and columns are 1-based and columns count characters.

---

## 2. Grammar

The following EBNF describes the parser. `(* ... *)` is a comment.

```ebnf
program        = item* EOF ;

item           = include
               | export
               | variable-decl
               | function
               | class-decl
               | statement ;

class-decl     = "class" IDENT [ "(" ")" ] [ "extends" IDENT [ "(" ")" ] ]
                 "{" { field-decl | constructor | method } "}" ;
field-decl     = type IDENT [ ";" | "," ] ;
constructor    = "init" "(" [ IDENT { "," IDENT } ] ")" block ;
method         = "fn" IDENT "(" [ param { "," param } ] ")" [ "->" type ] block ;

include        = "include" include-path ";" ;
include-path   = ( IDENT | "." | "/" )+ ;

export         = "export" IDENT ";" ;

function       = type IDENT "(" [ param { "," param } ] ")" block ;
param          = type IDENT ;

variable-decl  = [ "global" ] [ "const" ] [ "global" ] type IDENT
                 [ "=" expression ] ";" ;

type           = "int8"  | "int16" | "int32" | "int64" | "int128"
               | "uint8" | "uint16" | "uint32" | "uint64" | "uint128"
               | "float32" | "float64"
               | "bool" | "string" | "char" | "void"
               | "arr" "[" type "]"
               | "ptr" type
               | "ref" type
               | "this"                      (* instance receiver *)
               | IDENT ;                     (* `int` is accepted as `int32` *)

block          = "{" statement* "}" ;

statement      = variable-decl
               | expression ";"
               | "return" [ expression ] ";"
               | "if" "(" expression ")" block
                 [ "else" ( block | statement ) ]
               | "for" "(" [ for-init ] ";" [ expression ] ";" [ expression ] ")" block
               | block
               | ptr-decl
               | unptr
               | ref-decl
               | unref
               | unvar ;

for-init       = variable-decl | expression ";" ;

ptr-decl       = "ptr" type IDENT "->" expression ";" ;
unptr          = "unptr" type IDENT "->" expression ";" ;
ref-decl       = "ref" type IDENT "->" expression ";" ;
unref          = "unref" type IDENT "->" expression ";" ;
unvar          = "unvar" type IDENT ";" ;

expression     = assignment ;
assignment     = logical-or [ ( "=" | "+=" | "-=" | "*=" | "/=" ) assignment ] ;
logical-or     = logical-and { "||" logical-and } ;
logical-and    = equality { "&&" equality } ;
equality       = comparison { ( "==" | "!=" ) comparison } ;
comparison     = additive { ( "<" | "<=" | ">" | ">=" ) additive } ;
additive       = multiplicative { ( "+" | "-" ) multiplicative } ;
multiplicative = unary { ( "*" | "/" | "%" ) unary } ;
unary          = ( "-" | "!" ) unary | postfix ;
postfix        = primary { call | member | index | cast } ;
call           = "(" [ expression { "," expression } ] ")" ;
member         = "." IDENT ;
index          = "[" expression "]" ;
cast           = "as" type ;

primary        = INT | FLOAT | "true" | "false" | STRING | CHAR | IDENT
               | "(" expression ")"
               | "[" [ expression { "," expression } ] "]" ;
```

Notes:

- `else if (...)` is parsed as `else` followed by a single `if` statement.
- There is no `while`, `break`, `continue`, `switch`, `do`, or ternary operator.
- `%=` does not exist; `+= -= *= /=` do.
- A type name that is not a keyword is accepted syntactically (`Type::Named`). Only
  `int` has defined semantics today: it is treated as `int32` by the analyzer while C
  emission keeps the spelling `int`.
- A declaration such as `ref int32 r = other;` is an ordinary variable whose type is
  `ref int32`; it is *not* a reference binding. Reference bindings use `->`.

---

## 3. Types

### 3.1 Scalar types

| Cyz type | Meaning | C type |
|---|---|---|
| `int8` `int16` `int32` `int64` `int128` | signed integers | `int8_t` … `__int128` |
| `uint8` `uint16` `uint32` `uint64` `uint128` | unsigned integers | `uint8_t` … `unsigned __int128` |
| `float32` `float64` | IEEE floating point | `float` / `double` |
| `bool` | boolean | `bool` |
| `char` | character / byte | `char` |
| `string` | immutable string | `cyz_string` (`const char *`) |
| `void` | no value | `void` |

`int` is accepted as an alias for `int32` in type checking. `Type::Named` values other
than `int` are passed through to C verbatim and have no analyzer semantics.

### 3.2 Composite types

- `arr[T]` — an array of `T`.
- `ptr T` — a pointer handle whose target has type `T`.
- `ref T` — a reference handle whose target has type `T`.

Arrays are runtime values. Pointers and references are compiler-checked handles; they are
not first-class C-like pointers (see [§9](#9-pointers-and-references)).

### 3.3 Type equality

Types are compared for **exact** equality after normalizing `int` and recursively comparing
array/pointer/reference element types. There are no subtyping, coercions, or widening
rules between typed values.

---

## 4. Declarations and scopes

### 4.1 Variables

```cyz
int32 count = 0;          // mutable ordinary variable
const uint8 age = 30;     // immutable ordinary variable
global string message;    // explicit global
```

- `global` marks a variable as globally visible; it may appear before or after `const`.
- `const` prevents assignment after declaration.
- An initializer is optional. Reading a variable before it is definitely assigned is an
  error (see [§11](#11-data-flow-analysis)), except for parameters and initialized globals.
- A variable declaration without an initializer still introduces the name.

### 4.2 Functions

```cyz
arr[int32] scores() { return [10, 20, 30]; }
int main() { return 0; }
void say(string message) { io.printf("{message}\n"); }
```

- Parameters are `type name` pairs.
- Parameters are initialized and immutable-by-rebinding (ordinary assignment to a
  parameter is currently allowed; there is no `const` parameter syntax).
- A `main` function takes no parameters and returns `int`.
- Return statements are type-checked against the declared return type. Falling off the end
  of a non-`void` function is **not** diagnosed; the generated C function simply has no
  final `return`.

### 4.3 Scope rules

Cyz uses lexical scoping with C-like visibility inward and no visibility outward:

1. **Ordinary variables are visible from their declaration through the end of their scope**,
   including nested blocks, `if` bodies, loop bodies, and match arms. They are not visible in
   other functions. Declarations inside a nested scope do not escape that scope.
2. **`global` variables are visible everywhere**, including nested scopes and included
   files.
3. Parameters live in the function's outer scope (the same scope as the function body's
   top-level statements) and are visible in its nested blocks.
4. A block `{ ... }` introduces a new lexical scope.
5. An `if`/`else` body introduces a new lexical scope.
6. A `for` statement introduces one scope covering its initializer, condition, post
   expression, and body. An assignment-form initializer to an undeclared name implicitly
   declares an `int32` variable in that scope; if the name is already accessible it is
   assigned instead.
7. Included files are analyzed in their own function scopes. Only exported functions and
   globals cross a module boundary (see [§10](#10-modules-includes-and-exports)).
8. Duplicate declarations in the same scope are rejected. A local shadows a global of the
   same name, and a nested declaration shadows an outer ordinary variable.
9. Top-level ordinary declarations and statements are not visible inside functions.

### 4.4 Globals declared inside functions

A `global` declaration inside a function or block is hoisted to file scope and initialized
at its declaration position. Because globals are collected in analysis order, a global
declared inside a later function is not visible to earlier functions; prefer file-scope
globals.

---

## 5. Statements

### 5.1 Expression statements

Any expression followed by `;`.

### 5.2 Return

```cyz
return;          // only in a void function
return expr;     // must match the function's return type
```

All `return` statements also verify that every outstanding pointer/reference handle has
been destroyed and meaningfully used (see [§9.4](#94-lifetime-and-usage-rules)).

### 5.3 Conditionals

```cyz
if (condition) {
    ...
} else if (other) {
    ...
} else {
    ...
}
```

The condition must have type `bool`; there is no truthiness. If the condition is the
literal `true` or `false`, only the reachable branch contributes to data-flow facts.

### 5.4 Loops

```cyz
for (i = 0; i < 10; i += 1) {
    ...
}

for (int32 i = 0; i < 10; i += 1) {
    ...
}

for (;;) {
    ...
}
```

- `for (init; cond; post)`. Any clause may be omitted.
- `cond`, when present, must be `bool`.
- The init clause may be a declaration or an expression statement.
- The loop body is part of the loop's scope; the initializer does not escape it (see
  [§4.3](#43-scope-rules)).
- Data-flow facts after the loop are the intersection of the entry facts and the facts
  after one iteration, because the body may execute zero times.

### 5.5 Blocks

```cyz
{
    int32 temporary = 1;
}
```

A block introduces a scope. At scope exit, every pointer/reference declared in that scope
must have been destroyed on every path that reaches the exit.

### 5.6 Classes

```cyz
class Student extends Person() {
  init(name, age, school) {
    string this.name = name;
    int8 this.age = age;
    string this.school = school;
  }
  fn describe() { io.printf("{} {} {}\n", this.name, this.age, this.school); return 0; }
}

new Student -> s("Andy", 15, "Cyz High");
s.describe();
```

- Fields are public by default. They are laid out as a C struct and can be read/written as
  `instance.field` or `this.field` inside methods.
- `class C()` and `class C` are equivalent. `class D extends B()` inherits `B`'s fields and
  methods; inherited methods receive a cast view of the derived instance.
- `init` parameter types are inferred from `type this.field = param;` declarations. One
  constructor per class is supported; overloads are not.
- Methods use `fn`; an omitted return type is inferred as `int32` if any path returns a value,
  otherwise `void`. Methods receive `this` by value.
- `new C -> x(args);` declares a local `x` of type `C` and calls `C`'s constructor.
- Static members are not supported. Use top-level functions for class-independent behavior.
- `unvar C x;` is the drop equivalent. There is no automatic destructor for heap-backed
  fields.

---

## 6. Expressions

### 6.1 Precedence

From lowest to highest:

1. `=` `+=` `-=` `*=` `/=` (right-associative)
2. `||`
3. `&&`
4. `==` `!=`
5. `<` `<=` `>` `>=`
6. `+` `-`
7. `*` `/` `%`
8. unary `-` `!`
9. postfix call `(...)`, member `.`, index `[...]`, cast `as`

### 6.2 Arithmetic

`+ - * / %` require numeric operands. The operand types must be exactly equal, or one
operand must be a literal/constant expression compatible with the other operand's type
(see [§7](#7-literals-and-conversions)). No implicit conversion between two typed
variables is performed.

### 6.3 Comparison

`== != < <= > >=` require compatible operand types and produce `bool`.

### 6.4 Logical operators

`&& || !` require `bool` operands and produce `bool`. Both operands are always emitted in
C; there is no short-circuit guarantee at the language level beyond C's own behavior.

### 6.5 Assignment

The left side must be an identifier or an array element. Assigning to a `const` variable is
an error. Assigning to a `ptr`/`ref` handle writes through the handle to the target; it does
not retarget the handle.

Compound assignments are expanded to `lhs = lhs op rhs`.

Assignment to an array element checks the element type against the right-hand side.

### 6.6 Casts

```cyz
value as int64
(value as int64)
```

Casts are postfix and right-associative through repeated `as`. Valid casts:

- numeric ↔ numeric,
- `char` ↔ integer,
- `bool` ↔ integer.

Casting between unrelated types (for example `string as int32`) is rejected.

### 6.7 Member access

- `array.len` yields the array length as `int32`.
- `module.function` refers to an exported function of an included module.
- `io.printf` and `io.input` are built-in members of the `io` module.

Any other member is an error.

### 6.8 Interpolated strings

A string literal may embed expressions in braces:

```cyz
"hello {name}"
"{pointer}"
"sum = {a + b}"
"{io.input()}\n"
```

- `{expr}` is replaced by the formatted value of `expr`.
- `{}` is a *positional* placeholder. It is only meaningful as an argument to
  `io.printf`, where it consumes the next extra argument. In other expression positions it
  produces nothing.
- `\{` and `\}` escape literal braces.

Formatted representations:

| Value type | Presentation |
|---|---|
| `bool` | `true` / `false` |
| `string` | the string |
| `char` | the character |
| `float32`, `float64` | decimal (`%f`; array printing uses `%g`) |
| signed integers | decimal |
| unsigned integers | unsigned decimal |
| `int128` / `uint128` | full 128-bit decimal (via a runtime conversion helper) |
| `arr[...]` | recursive `[a, b, c]` form |
| `ptr` / `ref` | the target value (handles are transparent on read) |

### 6.9 Arrays

Array literals:

```cyz
[1, 2, 3]                 // arr[int32]
['a', 'b']                // arr[char]
[[1, 2], [3, 4]]          // arr[arr[int32]]
[]
```

- The element type is inferred from the first element; an empty literal is `arr[int32]`.
- Every element must be compatible with the first element's type.
- An array literal allocates heap storage; the resulting value is a descriptor.

Array indexing:

```cyz
values[0]
matrix[1][0]
```

- The base must be an array and the index must be an integer.
- Indexing is bounds-checked at runtime. Out-of-bounds access prints
  `Array index out of bounds` to stderr and exits with status 1.
- Negative indices are out of bounds.

`.len`:

```cyz
int32 n = values.len;
```

`.len` is available only on arrays and has type `int32`.

### 6.10 Function calls

```cyz
getScores()
example.isTrue(false)
io.printf("hello {}", name)
```

- Local functions are called by plain name.
- Exported module functions are called as `module.name`.
- Arity and argument types are checked exactly (with literal/constant allowances).
- `io.printf` and `io.input` are compiler/runtime intrinsics.

---

## 7. Literals and conversions

### 7.1 Integer literals

An integer literal is typed by its value:

1. `int32` if it fits,
2. otherwise `int64` if it fits,
3. otherwise `int128`.

In an explicitly typed integer context (`int8 x = ...`, a parameter, a return, an array
element, an assignment), a *constant integer expression* is accepted and range-checked
against the destination type. A constant integer expression is built from integer literals,
`-`, `+`, `-`, `*`, `/`, `%`, parentheses, and integer casts.

Examples:

```cyz
int8 ok = 100;          // accepted and range-checked
int8 bad = 300;         // error: does not fit in Int8
uint8 bad = -1;         // error: cannot be negative for unsigned type Uint8
int32 sum = 2 + 3 * 4;  // constant-folded by the compiler
```

Unsigned literals are range-checked against the target type. Values above `i128::MAX` are
tracked as unsigned literals and require `uint128`; they cannot initialize signed types.

### 7.2 Float literals

A float literal has type `float64`. It may initialize or be assigned to `float32` or
`float64`; no narrowing diagnostic is emitted.

### 7.3 Character literals

A character literal has type `char`. In a `char` context its numeric value must be in
0–255.

### 7.4 Strings

A plain string has type `string`. An interpolated string also has type `string`.

### 7.5 Booleans

`true` and `false` have type `bool`.

### 7.6 Conversion policy

- Between two **typed values** of different types, no implicit conversion is allowed.
  Use an explicit `as` cast.
- Numeric literals and constant integer expressions may adapt to an explicitly typed
  integer destination, after range checking.
- Float literals may adapt to `float32`/`float64`.

---

## 8. Arrays

### 8.1 Runtime representation

Generated C uses:

```c
typedef struct {
    void  *data;
    size_t len;
    size_t elem_size;
    int32_t kind;
} cyz_array;
```

`kind` is a tag used to print elements and nested arrays correctly. Storage is allocated on
the heap with `malloc`.

### 8.2 Value semantics

- Array values are copied as descriptors: `arr[int32] b = a;` copies `data`, `len`,
  `elem_size`, and `kind`.
- The underlying storage is **shared**. Mutating `b[0]` is visible through `a`.
- Passing an array to a function passes the descriptor by value; storage is shared.
- Returning an array returns the descriptor; the heap storage survives because it is never
  freed.

### 8.3 No destruction

There is no array `free`/`destroy` operation and arrays are not part of the pointer/reference
lifetime rules. Array storage is intentionally leaked for the lifetime of the process.

### 8.4 Length

The length is stored in the descriptor and exposed as `.len` (`int32`). It does not change;
there is no `push`, `pop`, or concatenation.

### 8.5 Printing

Interpolating or `io.printf`-ing an array produces a bracketed, comma-separated,
recursively formatted list, for example `[1, 2, 3]` or `[[1, 2], [3, 4]]`.

### 8.6 Current limitations

- Empty array literals are typed by the declared element type, e.g. `arr[int32] a = [];`.
- 128-bit array elements are printed with full precision through the runtime formatter.

---

## 9. Pointers and references

### 9.1 Declaration

```cyz
int32 x = 1;

ptr int32 p -> x;   // pointer handle to x
ref int32 r -> x;   // reference handle to x
```

- The target must be written as a single identifier.
- The declared element type must exactly match the target's type.
- For ordinary local targets, the target must be declared in the **same scope** as the
  handle and must be definitely initialized.
- A `global` target may be targeted from any scope and must be initialized.
- Handles cannot target other handles.
- Handles are immutable in their target: there is no retargeting operation.

### 9.2 Transparency

Reading a handle yields the target's current value:

```cyz
io.printf("{p}");   // prints x
```

Assigning to a handle writes through to the target:

```cyz
p = 42;             // x becomes 42
```

The same is true for references. `ptr` and `ref` currently have identical runtime behavior
(both are emitted as C pointers); the distinction is documentary and is checked in
`unptr`/`unref`.

### 9.3 Destruction

```cyz
unptr int32 p -> x;
unref int32 r -> x;
```

- `unptr` must name a pointer, and `unref` must name a reference.
- The type and target identifier must match the declaration exactly.
- Destruction must occur in the handle's declaration scope.
- A handle cannot be destroyed twice on the same path.
- Destroying a handle does not destroy or modify its target.
- `unptr`/`unref` cannot be applied to global variables.
- Handle parameters (`void f(ptr int32 q)`) are not required to be destroyed inside the
  callee.

### 9.4 Variable release (`unvar`)

```cyz
string s = io.input();
unvar string s;          // invalidates s and frees its owned storage
```

- `unvar` names a **local** variable and an exact type; globals and handles are rejected.
- Every live pointer/reference whose target is that variable must be destroyed first with
  `unptr`/`unref`.
- A variable cannot be `unvar`red twice on the same path.
- Reads, assignments, and new pointer/reference targets using a released variable are
  compile errors.
- Heap-backed strings and array data are freed immediately. Scalar variables only lose
  their binding. Arrays assigned to another variable share storage, so `unvar` must only be
  used when no other variable still aliases the value.

### 9.5 Lifetime and usage rules

The analyzer enforces these rules:

1. A pointer/reference handle lives only in its declaration scope.
2. Every reachable path out of that scope must destroy the handle.
3. Every `return` must have destroyed all outstanding handles on that path.
4. A handle must be **meaningfully used** on every path where it is destroyed: reading its
   value, assigning through it, or passing it to a `ptr`/`ref` parameter.
5. A handle cannot outlive its target (enforced structurally by the same-scope rule for
   local targets and by scope exit for global targets).
6. A handle targeting a global may be used from any scope, but must still be destroyed
   before its own scope exits.
7. Destroying a handle never destroys a global variable.

### 9.5 Parameters

```cyz
void show(ptr int32 q) {
    io.printf("{q}\n");
}

void bump(ref int32 r) {
    r = r + 1;
}
```

- A handle parameter has type `ptr T` or `ref T`.
- Passing a matching handle identifier passes the underlying pointer; this counts as a
  meaningful use in the caller.
- Handle parameters are initialized and are not subject to the destroy requirement.
- Calling a `ptr` parameter with a `ref` handle (or vice versa) is a type mismatch.

---

## 10. Modules, includes, and exports

### 10.1 Include syntax

```cyz
include io;
include example.cyz;
include vendor/math.cyz;
```

The include name may contain identifiers, `.`, and `/`.

### 10.2 Resolution order

For an include name `name`, the compiler tries, in order:

1. `<directory of the including file>/<name>`
2. `<main file directory>/<name>`
3. each `-I <dir>/<name>`
4. `<main file directory>/stdlib/<name>`
5. `<current working directory>/stdlib/<name>`
6. `<current working directory>/<name>`
7. `<ancestor of the compiler executable>/stdlib/<name>` and
   `<ancestor>/<name>`, walking up to four ancestors
8. If `name` has no extension, all of the above with `<name>.cyz` appended.

The first existing path wins. Exact names are tried before `.cyz`-appended names.

### 10.3 `io`

`io` is a compiler-provided module. Its members are available even without an explicit
`include io;` for backward compatibility, and `stdlib/io.cyz` documents/exports them.

### 10.4 Module identity and cycles

- Included files are identified by canonical path.
- Including the same canonical file twice is a no-op.
- Including a file that is already on the active include stack is an error; the diagnostic
  prints the include chain (`a.cyz -> b.cyz -> a.cyz`).
- The *module stem* is the file stem of the include string (`vendor/math.cyz` → `math`).
  Two different canonical files with the same stem are a module-name collision.

### 10.5 Exports and privacy

```cyz
// math.cyz
export add;
int helper() { return 40; }
int add(int32 a, int32 b) { return a + b + helper(); }
```

- Only functions named by an `export` item are accessible to importers, using
  `module.function(...)`.
- Non-exported functions are private to the module. They cannot be called as
  `module.name`. Internal calls are rewritten to the namespaced C name.
- In generated C, every module function is namespaced as `<stem>_<name>`, whether exported
  or private.
- Exporting an unknown name is currently accepted but has no effect.

### 10.6 Globals across modules

- `global` variables declared at file scope in an included file are visible by plain name in
  the importer.
- The compiler does not support `module.global` access.
- Only file-scope `global` declarations cross module boundaries. Ordinary top-level
  variables and top-level statements in included files are not exported.

### 10.7 Program entry and top-level code

- If the program defines `int main()`, it is the entry point.
- File-scope globals with constant initializers are emitted as C globals.
- File-scope globals with non-constant initializers are initialized at the start of
  `main`.
- If **no** `main` exists, the compiler synthesizes one that runs file-scope global
  initializers, then top-level ordinary declarations and statements in source order, and
  returns 0.
- If a `main` exists, top-level ordinary declarations and statements in the main file are
  **not** executed. Declare them inside `main` or make them `global`.

---

## 11. Data-flow analysis

Semantic analysis is path-sensitive. For each program point it tracks:

```text
Flow {
    reachable:   bool,
    initialized: set of symbol ids,
    destroyed:   set of symbol ids,
    used:        set of symbol ids,
}
```

Rules:

- **Reads** require the symbol to be definitely initialized.
- **Initializers** are checked before marking the variable initialized.
- **Branch merge** (`if`/`else`): `initialized` and `destroyed` are intersected; `used` is
  unioned.
- **Missing `else`**: the fall-through path is merged with the then-branch.
- **Constant condition**: only the reachable branch is analyzed.
- **Loops**: after the loop, `initialized`/`destroyed` are the intersection of the entry
  facts and the facts after one iteration; `used` is unioned.
- **Return**: checks all outstanding handles for destruction and meaningful use, then marks
  the path unreachable.
- **Unreachable code**: the first unreachable statement in a block produces one warning;
  the rest of that block is skipped.
- **Scope exit**: checks every handle declared in that scope on every reachable path.

Known gaps:

- Falling off the end of a non-`void` function is not diagnosed.
- The `used` requirement is per handle, not per path in a fine-grained way; a use on any
  merged path satisfies it.
- Because loop bodies share the enclosing scope, a variable declared only in a loop body is
  considered declared after the loop, while its C lifetime ends with the loop body.

---

## 12. Evaluation semantics

- Expressions follow C evaluation order for operands (the compiler does not reorder or
  short-circuit beyond what the emitted C operator does).
- Integer arithmetic is performed in the operand type's C representation. Overflow wraps
  according to the C implementation's behavior for unsigned types and is undefined for
  signed types.
- Division or modulo by zero at runtime follows C behavior (undefined / trap).
- Array literals evaluate their elements left to right, then allocate and copy.
- Function arguments are emitted left to right in the C call; the C compiler's evaluation
  order rules then apply.
- `io.printf` formatting:
  - `{expr}` and `{}` placeholders are compiled to C `printf` format specifiers chosen from
    the static type of the expression.
  - Literal `%` in interpolated/placeholder format text is escaped as `%%`.
  - Interpolated strings used outside `io.printf` are built with `cyz_format`, which
    allocates a new string.
- `io.input()` reads a line from stdin (up to 4095 bytes), strips a trailing newline, and
  returns a newly allocated string.
- `const` is enforced by the analyzer; it does not imply compile-time evaluation.

---

## 13. Diagnostics

### 13.1 Format

```text
path/to/file.cyz:12:5: error: message
  note: additional context
```

Warnings use `warning:` and do not stop compilation.

### 13.2 Categories

- **Lexer/parser**: unexpected characters, unterminated strings/comments/chars, unexpected
  tokens, malformed declarations.
- **Semantic**: undefined names, scope violations, type mismatches, literal range errors,
  duplicate declarations, invalid casts, invalid pointer/reference operations, defnite
  assignment/destruction failures, module/member errors, include cycles/collisions.
- **Codegen**: missing includes, unreadable files, include cycles.
- **Driver**: bad CLI options, missing values, conflicting flags, locale errors, failed C
  compiler invocation.

### 13.3 Localization

All user-facing messages live in `src/messages.rs`. The active locale is selected by
`CYZ_LANG` or `--lang`. Supported values: `en`, `es`.

### 13.4 Runtime failures

- Array bounds: `Array index out of bounds` on stderr, exit code 1.
- Allocation failure: `out of memory` on stderr, exit code 1.

---

## 14. Limitations

The following are **not** implemented and are not specified by the current language:

- Pointer arithmetic and explicit address-of (`&`) / dereference (`*`) expressions. Use
  `ptr`/`ref` declarations with `-> target` plus `unptr`/`unref` instead.
- Overflow/underflow diagnostics for runtime arithmetic. Literal ranges are checked, but
  wrapping results at runtime are not reported.
- Automatic reference counting for heap-backed values. `unvar` frees a value explicitly, but
  arrays copied by assignment share storage, so the programmer must release only the last
  alias. Internal arena allocations are still freed at process exit.
- C symbol isolation for top-level names that are not in modules; a name colliding with a
  libc symbol (for example `log` or `printf`) can produce a C compiler error.
- Debug information beyond C `#line` directives and the compiler's `-g -O0` output.

Implemented extensions are documented in [Language overview](language.md) and include
structs, unions, enums, type aliases, generics, traits/impls, methods, pattern matching,
exception handling, richer control flow, operator overloading, user literals, the package
manager and manifest builds, module-qualified globals, array growth/slicing,
return-completeness checking, and full 128-bit formatting.

Language extension proposals should update this document together with the parser,
analyzer, code generator, and tests.

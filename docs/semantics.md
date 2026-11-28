# Semantic Rules

The compiler performs semantic analysis before code generation. This document describes
the rules enforced by the current implementation. See [the specification](spec.md) for the
grammar and type system.

## 1. Symbol table and scopes

The analyzer tracks variables, parameters, globals, functions, pointers, and references
across lexical scopes. Every declaration receives a unique symbol id used by the data-flow
analysis.

- Duplicate declarations in the same scope are rejected.
- Duplicate functions or globals at file scope are rejected.
- A function name and a global name share the file-scope namespace.

## 2. Scope visibility

- **Ordinary variables** are visible from their declaration to the end of their scope,
  including nested blocks, `if` bodies, and loop bodies. Parameters follow the same rule.
  Declarations inside a nested scope are not visible after that scope ends.
- **`global` variables** are visible everywhere: nested scopes, functions, and included
  files.
- Parameters are declared in the function's outer scope together with the function body's
  top-level statements.
- Block `{ ... }` and `if`/`else` bodies introduce scopes.
- Top-level ordinary declarations and statements are not visible inside functions and are
  not executed when a `main` function exists.

Example:

```cyz
int main() {
    int32 outer = 1;
    if (true) {
        int32 inner = outer; // error: outer is not accessible here
    }
    return 0;
}
```

Use `global` when a value must cross a scope boundary.

## 3. Exact static typing

Types are checked for exact equality (after mapping `int` to `int32`) in:

- variable initializers,
- assignments,
- return values,
- function arguments,
- conditions,
- binary operands,
- array elements.

There are no implicit conversions between typed values, no subtyping, and no widening
rules. `int32` and `int64` are distinct types even though both are integers. Use an explicit
`as` cast.

`void` is a valid type only in positions where no value is expected.

## 4. Numeric literal rules

Integer literals are typed by value:

1. `int32` if the value fits,
2. otherwise `int64`,
3. otherwise `int128`.

A numeric literal or a **constant integer expression** may be used in an explicitly typed
integer context. The analyzer evaluates the constant and checks the destination range:

```cyz
int8 a = 100;         // ok
int8 b = 300;         // error: does not fit in Int8
uint8 c = -1;         // error: cannot be negative for an unsigned type
int32 d = 2 + 3 * 4;  // ok, folded
```

Constant integer expressions consist of integer literals, unary `-`, `+`, `-`, `*`, `/`,
`%`, parentheses, and integer casts.

`uint128` range checking is limited to `i128::MAX` because the analyzer uses `i128`.

Float literals have type `float64` and may initialize/assign to `float32` or `float64`.

Character literals must fit in 0–255 when used in a `char` context.

## 5. Explicit casts (`as`)

A cast is accepted when:

- the source and destination types are equal,
- both are numeric,
- one is `char` and the other is an integer,
- one is `bool` and the other is an integer.

All other casts are rejected:

```cyz
int32 n = 1;
int64 ok = (n as int64);
string bad = (n as string); // error
```

## 6. Definite assignment

The analyzer is path-sensitive. It tracks whether each symbol is initialized on **all**
paths that can reach a program point.

- A local variable declared without an initializer is uninitialized.
- An initializer is analyzed before the variable becomes initialized.
- Parameters and initialized globals are always initialized.
- A variable assigned in only one branch of an `if` is not definitely initialized after
  the `if`.
- A variable assigned in both branches (or in the only reachable branch of a constant
  condition) is definitely initialized after the `if`.
- Facts after a loop are the intersection of entry facts and the facts after one iteration,
  because the loop may execute zero times.
- A `global` declared without an initializer must be assigned on all reachable paths before
  it is read.

```cyz
global int32 g;

int main() {
    if (false) {
        g = 1;
    }
    int32 x = g; // error: may be used before assignment
    return 0;
}
```

## 7. Pointer/reference tracking and lifetime rules

`ptr`/`ref` declarations are tracked with their target name and type, and are checked for
destruction and meaningful use.

Cyz lifetime rules:

1. Variables have scope-bound lifetimes.
2. Pointers and references must exist in the exact same scope as their targets (for
   non-global targets).
3. Pointers cannot outlive their targets.
4. References cannot outlive their targets.
5. Pointers must be explicitly destroyed using `unptr`.
6. References must be explicitly destroyed using `unref`.
7. Leaving a scope with an undestroyed pointer is a compile-time error.
8. Leaving a scope with an undestroyed reference is a compile-time error.
9. `unptr` destroys the pointer, not its target.
10. `unref` destroys the reference, not its target.
11. Existing pointers cannot be redirected to another target.
12. Existing references cannot be redirected to another target.
13. To change targets, destroy the existing pointer/reference and create a new one.
14. Assigning through a reference modifies its target's value; it does not redirect the
    reference.
15. Pointers and references must be meaningfully used.
16. `unvar` releases a local variable; globals and pointer/reference handles are rejected.
17. A variable cannot be `unvar`red while a live pointer or reference targets it.
18. Using a variable after `unvar` is a compile-time error.

In addition to the numbered rules, the implementation enforces:

- Every `return` must have destroyed all outstanding handles on that path.
- A handle cannot be destroyed twice on the same path.
- `unptr` must name a pointer and `unref` must name a reference; the element type and target
  identifier must match the declaration.
- `unptr`/`unref` must occur in the handle's declaration scope.
- A handle is *meaningfully used* when it is read, written through, or passed to a function
  parameter of matching `ptr`/`ref` type.
- Handle parameters (`void f(ptr int32 p)`) are initialized and are not required to be
  destroyed in the callee.

Example:

```cyz
include io;
global int32 score = 100;

int main() {
    ptr int32 scorePtr -> score;

    score = 200;
    io.printf("{scorePtr}");

    unptr int32 scorePtr -> score;
    return 0;
}
```

This is rejected:

```cyz
int main() {
    int32 x = 1;
    ptr int32 p -> x;
    if (x == 1) {
        return 0; // error: p not destroyed on this path
    }
    io.printf("{p}");
    unptr int32 p -> x;
    return 0;
}
```

## 8. Global variable lifetime rules

1. Global variables live for the entire program execution.
2. They are accessible from any scope, including other files/modules, according to global
   visibility rules.
3. Pointers and references from local scopes may target global variables.
4. A pointer/reference targeting a global variable cannot outlive its own declared scope.
5. `unptr` and `unref` must still happen inside the handle's declaration scope.
6. Destroying a pointer/reference never destroys the global variable.
7. Global variables cannot be destroyed using `unptr` or `unref`.

## 9. Arrays

Arrays are runtime values with heap storage. The rules are:

- `arr[T]` is an array of `T`.
- Array literals infer their element type from the first element; empty literals are
  `arr[int32]`.
- Every element must be compatible with the inferred element type.
- The index expression must be an integer; the base must be an array.
- Indexing is bounds-checked at runtime.
- `.len` is valid only on arrays and has type `int32`.
- Assignment and function passing copy the descriptor but share storage.
- Arrays are not subject to pointer/reference destruction rules and are never freed.

See [Standard library](stdlibs/README.md) for the runtime representation and printing.

## 10. Modules, includes, and visibility

- `include name;` loads another file. Resolution order is documented in
  [Compiler usage](compiler.md#include-resolution).
- `io` is a compiler-provided module and remains available without an explicit include.
- Duplicate includes of the same canonical path are ignored.
- Include cycles are errors and report the chain.
- Two different files with the same module stem are a collision.
- Only functions listed in `export name;` are importable, as `module.name(...)`.
- Non-exported functions are private to their module and are rewritten to namespaced C
  names internally.
- File-scope `global` variables from included files are visible by plain name and as
  `module.name` (reads and writes through the module-qualified name are supported).

## 11. Invalid pointer/reference operations

The compiler rejects:

- targets that are not bare identifiers,
- targets with the wrong type,
- targets that are not initialized,
- local targets not in the handle's declaration scope,
- targeting another handle,
- destroying a non-existent or inaccessible handle in the current scope,
- type, element-type, or target mismatches in `unptr`/`unref`,
- destroying a pointer with `unref` or a reference with `unptr`,
- double destruction,
- attempting to destroy a global variable,
- handles that are never meaningfully used,
- handles not destroyed on every reachable exit path.

## 12. Control-flow facts

The analyzer maintains:

```text
Flow {
    reachable:   bool,
    initialized: set of symbol ids,
    destroyed:   set of symbol ids,
    used:        set of symbol ids,
}
```

- Branch merge intersects `initialized` and `destroyed`, and unions `used`.
- A missing `else` merges the then-branch with the fall-through path.
- A constant `true`/`false` condition analyzes only the reachable branch.
- Loops intersect entry facts with after-iteration facts.
- `return` checks outstanding handles and marks the path unreachable.
- The first unreachable statement in a block emits one warning; the rest of that block is
  skipped.
- Scope exit checks all handles declared in that scope.

Known gaps:

- A non-`void` function that falls off its end is not diagnosed.
- A handle used somewhere on a merged path satisfies the meaningful-use rule.
- Variables declared only in a loop body are considered declared after the loop by the
  analyzer, but C scoping ends their lifetime at the loop body; avoid relying on them after
  the loop.

## 13. Diagnostics

- Frontend, semantic, and codegen errors include a source location
  (`filename:line:column`) and an explanatory message.
- Notes clarify the rule when useful.
- Warnings are printed to stderr and do not stop compilation.
- Messages are localized through `src/messages.rs` (`en`, `es`).

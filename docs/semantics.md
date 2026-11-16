# Semantic Rules

The compiler performs semantic analysis before code generation. The following rules are enforced (as implemented).

## 1. Symbol table and scopes
- The compiler tracks declarations (variables, parameters, globals, functions, pointers/references) across lexical scopes.
- Duplicate declarations in the same scope are rejected.

## 2. Scope visibility
- **Ordinary variables**: accessible only in the exact scope where they are declared; they are not accessible from nested scopes.
- **`global` variables**: explicitly global variables follow global visibility rules (visible where global resolution applies).
- Block `{ ... }` introduces a lexical scope. Loop bodies follow the established language behavior used by existing examples.

## 3. Exact static typing
- Types are checked for exact compatibility in assignments, initializers, returns, calls, conditions, and operations as applicable.
- No implicit conversions between typed values.

## 4. Numeric conversions
- Implicit numeric conversions are rejected (e.g. assigning an `int8` variable to an `int32` variable without a cast).
- Numeric literals may be used in compatible explicitly-typed numeric contexts (compiler implementation detail for literal typing/compatibility).

## 5. Explicit casts (`as`)
- Explicit casts are validated. Valid numeric and supported primitive casts are accepted; invalid casts are rejected with a diagnostic.

## 6. Definite assignment (baseline)
- Variables must be initialized/assigned before use in checked cases (e.g. using an uninitialized local is rejected).
- Note: analysis is currently baseline and may not prove all control-flow paths.

## 7. Pointer/reference tracking and lifetime rules
- `ptr`/`ref` declarations are tracked with their target and type information.
- Targets must be valid, accessible variables with matching types.
- **Cyz lifetime rules**:
  1. Variables have scope-bound lifetimes.
  2. Pointers and references must exist in the exact same scope as their targets (for non-global targets).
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
  14. Assigning through a reference modifies its target's value; it does not redirect the reference.
  15. Pointers and references must be meaningfully used.

## 8. Global variable lifetime rules
1. Global variables live for the entire program execution.
2. They are accessible from any scope, including other files/modules, according to global visibility rules.
3. Pointers and references from local scopes may target global variables.
4. A pointer/reference targeting a global variable cannot outlive its own declared scope.
5. `unptr` and `unref` must still happen inside the handle's declaration scope.
6. Destroying a pointer/reference never destroys the global variable.
7. Global variables cannot be destroyed using `unptr` or `unref`.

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

## 9. Invalid pointer/reference operations
The compiler rejects cases such as:
- invalid or inaccessible targets
- targets not in the same scope as the pointer/reference handle (except valid global targets)
- destroying a non-existent or inaccessible pointer/reference in the current scope
- target/type/kind mismatches in `unptr`/`unref`
- double destruction
- attempting to destroy a global variable with `unptr`/`unref`
- pointers/references that are not meaningfully used

## 10. Diagnostics
- Semantic and frontend errors include source location (`filename:line:column`) and an explanatory message when available.
- Some diagnostics include additional notes to clarify the rule.

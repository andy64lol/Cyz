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

## 7. Pointer/reference tracking
- `ptr`/`ref` declarations are tracked with their target and type information.
- Targets must be valid, accessible variables with matching types.

## 8. Required destruction
- Every pointer/reference must be explicitly destroyed with the appropriate form:
  - `unptr T name -> target;`
  - `unref T name -> target;`
- Failing to destroy a pointer/reference before leaving scope is a compile-time error.

## 9. Invalid pointer/reference operations
The compiler rejects cases such as:
- invalid or inaccessible targets
- destroying a non-existent or inaccessible pointer/reference in the current scope
- target/type/kind mismatches in `unptr`/`unref`
- double destruction

## 10. Diagnostics
- Semantic and frontend errors include source location (`filename:line:column`) and an explanatory message when available.
- Some diagnostics include additional notes to clarify the rule.

# errorlist

Compiler and runtime diagnostic reference.

## Diagnostics

```text
example/main.cyz:12:5: error: Type mismatch in assignment: expected Int32, got Int64
  note: Cyz requires exact static types with no implicit conversions
```

- Errors and notes include `filename:line:column`.
- Warnings use `warning:` and do not stop the build.
- Diagnostics are localized. All messages live in `src/messages.rs`.

[← Docs index](README.md)

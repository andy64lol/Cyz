# Modules

Includes, exports, and program layout.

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

## Program structure

- If `int main()` exists, it is the entry point.
- Top-level ordinary declarations and statements are only executed when no `main` exists;
  they are not visible inside functions.
- A `global` declaration inside a function is hoisted to file scope and initialized where
  it is declared.
- File-scope globals with non-constant initializers are initialized at the start of
  `main`.

[← Docs index](README.md)

# Memory

Pointers, references, arrays, and explicit release with `unvar`.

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

[← Docs index](README.md)

## Variable release (`unvar`)

```cyz
string line = io.input();
unvar string line;           // invalidates the binding and frees its owned storage

arr[int32] values = [1, 2, 3];
unvar arr[int32] values;
```

- `unvar` requires the declared type and a local variable; globals cannot be `unvar`red.
- A pointer or reference that still targets the variable must be destroyed first with
  `unptr`/`unref`.
- Reading or assigning a variable after `unvar` is a compile error.
- Heap-backed strings and arrays are released immediately; scalar variables only lose their
  binding. Arrays shared by assignment are aliases: only `unvar` the last owner.
- `arena.checkpoint()` / `arena.reset(id)` reclaim process-lifetime arena allocations for
  long-running loops. See [runtime memory](stdlib/runtime.md#memory).

[← Docs index](README.md)

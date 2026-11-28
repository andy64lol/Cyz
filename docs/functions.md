# Functions

Functions use a return type or the `fn` form.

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

[← Docs index](README.md)

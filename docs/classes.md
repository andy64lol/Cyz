# Classes

Classes provide fields, constructors, methods, and inheritance.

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

[← Docs index](README.md)

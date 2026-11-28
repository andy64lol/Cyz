//! Conformance tests for class declarations, constructors, methods, and inheritance.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn cyz_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cyz"))
}

fn tmp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cyz_class_{}_{}_{}", name, std::process::id(), nanos));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn compile(dir: &Path, name: &str, source: &str) -> (PathBuf, Output) {
    let file = dir.join(format!("{}.cyz", name));
    fs::write(&file, source).unwrap();
    let out = dir.join(name);
    let output = Command::new(cyz_bin()).arg(&file).arg("-o").arg(&out).output().unwrap();
    (out, output)
}

fn run_ok(name: &str, source: &str, expected: &str) {
    let dir = tmp_dir(name);
    let (bin, output) = compile(&dir, name, source);
    assert!(output.status.success(), "compile failed: {}", String::from_utf8_lossy(&output.stderr));
    let run = Command::new(&bin).output().unwrap();
    assert!(run.status.success(), "runtime failed: {}", String::from_utf8_lossy(&run.stderr));
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains(expected), "expected {:?}, got {:?}", expected, stdout);
}

fn compile_err(name: &str, source: &str, expected: &str) {
    let dir = tmp_dir(name);
    let (_, output) = compile(&dir, name, source);
    assert!(!output.status.success(), "expected failure but compilation succeeded");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(expected), "expected {:?}, got:\n{}", expected, stderr);
}

#[test]
fn class_constructor_and_methods_run() {
    run_ok(
        "person",
        r#"
include io;
class Person(){
  init(name, age){
    string this.name = name;
    int8 this.age = age;
  }
  fn introduce(){
    io.printf("I'm {this.name}, and I'm {this.age} old.\n");
    return 0;
  }
}
fn main(){
  new Person -> dude("Andy", 15);
  dude.introduce();
  unvar Person dude;
  return 0;
}
"#,
        "I'm Andy, and I'm 15 old.",
    );
}

#[test]
fn inheritance_and_field_mutation() {
    run_ok(
        "student",
        r#"
include io;
class Person() {
  init(name) { string this.name = name; }
  fn greeting() { io.printf("Hi {}\n", this.name); return 0; }
}
class Student extends Person() {
  init(name, school) {
    string this.name = name;
    string this.school = school;
  }
  fn show() { io.printf("{} at {}\n", this.name, this.school); return 0; }
}
fn main() {
  new Student -> s("Andy", "Cyz High");
  s.show();
  s.greeting();
  s.name = "Renamed";
  s.show();
  return 0;
}
"#,
        "Andy at Cyz High\nHi Andy\nRenamed at Cyz High",
    );
}

#[test]
fn duplicate_constructor_is_rejected() {
    compile_err(
        "dup_ctor",
        "class C() { init(a) { int32 this.a = a; } init(b) { int32 this.b = b; } }\nint main() { return 0; }\n",
        "Duplicate constructor",
    );
}

#[test]
fn formatter_round_trips_classes() {
    let dir = tmp_dir("fmt_class");
    let source = "class C(){init(x){int32 this.x=x;}fn get()->int32{return this.x;}}\n";
    let file = dir.join("c.cyz");
    fs::write(&file, source).unwrap();
    let first = Command::new(cyz_bin()).arg("fmt").arg(&file).output().unwrap();
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let once = fs::read_to_string(&file).unwrap();
    assert!(once.contains("class C()"));
    assert!(once.contains("int32 this.x = x"));
    let second = Command::new(cyz_bin()).arg("fmt").arg(&file).output().unwrap();
    assert!(second.status.success());
    assert_eq!(fs::read_to_string(&file).unwrap(), once);
}

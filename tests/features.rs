use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn cyz_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cyz"))
}

fn tmp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cyz_feat_{}_{}_{}", name, std::process::id(), nanos));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, source: &str) -> PathBuf {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, source).unwrap();
    path
}

fn run(args: &[&str], cwd: &Path) -> Output {
    Command::new(cyz_bin()).args(args).current_dir(cwd).output().expect("failed to run cyz")
}

fn compile(src: &str, name: &str) -> (PathBuf, Output) {
    let dir = tmp_dir(name);
    let file = write(&dir, "test.cyz", src);
    let out = dir.join("a.out");
    let output = Command::new(cyz_bin())
        .arg(&file)
        .arg("-o")
        .arg(&out)
        .current_dir(&dir)
        .output()
        .unwrap();
    (out, output)
}

fn compile_ok(src: &str, name: &str) -> PathBuf {
    let (out, output) = compile(src, name);
    assert!(
        output.status.success(),
        "expected success, got {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    out
}

fn compile_err(src: &str, name: &str, expected: &[&str]) -> String {
    let (_out, output) = compile(src, name);
    assert!(
        !output.status.success(),
        "expected failure but compilation succeeded\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    for e in expected {
        assert!(stderr.contains(e), "expected stderr to contain {:?}, got:\n{}", e, stderr);
    }
    stderr
}

fn run_binary(path: &Path, stdin: Option<&str>) -> Output {
    use std::io::Write;
    use std::process::Stdio;
    let mut cmd = Command::new(path);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    if let Some(input) = stdin {
        child.stdin.as_mut().unwrap().write_all(input.as_bytes()).unwrap();
    }
    drop(child.stdin.take());
    child.wait_with_output().unwrap()
}

#[test]
fn arrays_have_length_bounds_and_runtime_printing() {
    let bin = compile_ok(
        r#"
include io;
arr[int32] getScores() {
    return [10, 20, 30];
}
int main() {
    arr[int32] scores = [1, 2, 3];
    io.printf("{}\n", scores.len);
    io.printf("{}\n", scores);
    scores[1] = 42;
    io.printf("{}\n", scores);
    io.printf("{}\n", getScores());
    arr[arr[int32]] nested = [scores, getScores()];
    io.printf("{}\n", nested);
    io.printf("{}\n", nested[1].len);
    return 0;
}
"#,
        "arrays",
    );
    let out = run_binary(&bin, None);
    assert!(out.status.success(), "runtime failed: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout, "3\n[1, 2, 3]\n[1, 42, 3]\n[10, 20, 30]\n[[1, 42, 3], [10, 20, 30]]\n3\n");
}

#[test]
fn arrays_can_be_passed_to_functions() {
    let bin = compile_ok(
        r#"
include io;
void show(arr[int32] values) {
    io.printf("{}:{}\n", values.len, values);
}
int main() {
    arr[int32] values = [7, 8];
    show(values);
    return 0;
}
"#,
        "array_param",
    );
    let out = run_binary(&bin, None);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "2:[7, 8]\n");
}

#[test]
fn array_bounds_are_checked_at_runtime() {
    let bin = compile_ok(
        r#"
include io;
int main() {
    arr[int32] values = [1];
    io.printf("{}\n", values[5]);
    return 0;
}
"#,
        "array_bounds",
    );
    let out = run_binary(&bin, None);
    assert!(!out.status.success(), "out-of-bounds access should fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("out of bounds"), "got: {}", stderr);
}

#[test]
fn literal_ranges_are_checked() {
    compile_err("int main() { int8 x = 300; return 0; }", "lit_range", &["does not fit", "Int8"]);
    compile_err("int main() { int32 x = 3000000000; return 0; }", "lit_range2", &["does not fit", "Int32"]);
    compile_err("int main() { uint8 x = -1; return 0; }", "lit_unsigned", &["cannot be negative", "Uint8"]);
}

#[test]
fn index_types_are_checked() {
    compile_err(
        r#"int main() {
    arr[int32] values = [1];
    string key = "x";
    int32 v = values[key];
    return 0;
}"#,
        "index_type",
        &["Index must be an integer"],
    );
    compile_err(
        r#"int main() {
    int32 value = 1;
    int32 v = value[0];
    return 0;
}"#,
        "index_not_indexable",
        &["cannot be indexed"],
    );
}

#[test]
fn definite_assignment_is_path_sensitive() {
    compile_ok(
        r#"
global int32 g;
int main() {
    if (true) { g = 1; } else { g = 2; }
    int32 y = g;
    return 0;
}
"#,
        "def_assign_paths_ok",
    );
    compile_err(
        r#"
global int32 g;
int main() {
    if (false) { g = 1; }
    int32 y = g;
    return 0;
}
"#,
        "def_assign_paths_bad",
        &["used before assignment"],
    );
}

#[test]
fn destruction_is_checked_on_return_paths() {
    compile_err(
        r#"
int main() {
    int32 x = 1;
    ptr int32 p -> x;
    if (x == 1) {
        return 0;
    }
    io.printf("{p}");
    unptr int32 p -> x;
    return 0;
}
"#,
        "destroy_return_path",
        &["must be explicitly destroyed"],
    );
}

#[test]
fn include_cycles_are_reported() {
    let dir = tmp_dir("include_cycle");
    write(
        &dir,
        "a.cyz",
        "include b.cyz;\nexport fa;\nint fa() { return 1; }\n",
    );
    write(
        &dir,
        "b.cyz",
        "include a.cyz;\nexport fb;\nint fb() { return 2; }\n",
    );
    let main = write(&dir, "main.cyz", "include a.cyz;\nint main() { return a.fa(); }\n");
    let out = Command::new(cyz_bin())
        .arg(&main)
        .arg("-o")
        .arg(dir.join("a.out"))
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Include cycle detected"), "got: {}", stderr);
}

#[test]
fn modules_export_only_named_functions() {
    let dir = tmp_dir("modules");
    write(
        &dir,
        "math.cyz",
        "export add;\nint hidden() { return 40; }\nint add(int32 a, int32 b) { return a + b + hidden(); }\n",
    );
    let good = write(
        &dir,
        "good.cyz",
        "include math.cyz;\nint main() { return math.add(1, 1); }\n",
    );
    let out = Command::new(cyz_bin())
        .arg(&good)
        .arg("-o")
        .arg(dir.join("good"))
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "module build failed: {}", String::from_utf8_lossy(&out.stderr));
    let run = Command::new(dir.join("good")).status().unwrap();
    assert_eq!(run.code(), Some(42));

    let bad = write(
        &dir,
        "bad.cyz",
        "include math.cyz;\nint main() { return math.hidden(); }\n",
    );
    let out = Command::new(cyz_bin())
        .arg(&bad)
        .arg("-o")
        .arg(dir.join("bad"))
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Unknown member 'hidden'"));
}

#[test]
fn include_search_paths_are_configurable() {
    let dir = tmp_dir("include_dirs");
    let inc = dir.join("vendor");
    fs::create_dir_all(&inc).unwrap();
    write(&inc, "lib.cyz", "export value;\nint value() { return 7; }\n");
    let main = write(
        &dir,
        "main.cyz",
        "include lib.cyz;\nint main() { return lib.value(); }\n",
    );
    let out = Command::new(cyz_bin())
        .arg(&main)
        .arg("-I")
        .arg(&inc)
        .arg("-o")
        .arg(dir.join("a.out"))
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "include -I failed: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn cli_help_version_and_locale() {
    let dir = tmp_dir("cli");
    let help = run(&["--help"], &dir);
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("Usage: cyz"), "got: {}", text);
    assert!(text.contains("--cc"));
    assert!(text.contains("-I"));

    let version = run(&["--version"], &dir);
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).starts_with("cyz "));

    let es = run(&["--lang", "es", "--help"], &dir);
    assert!(es.status.success());
    assert!(String::from_utf8_lossy(&es.stdout).contains("Uso: cyz"));

    let bad = run(&["--lang", "xx", "--help"], &dir);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("Unknown locale"));
}

#[test]
fn cli_validates_options_and_outputs() {
    let dir = tmp_dir("cli_opts");
    let main = write(&dir, "main.cyz", "int main() { return 0; }\n");
    let m = main.to_str().unwrap();

    let out = run(&[m, "-c", "-shared"], &dir);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot be used together"));

    let out = run(&[m, "-o"], &dir);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Missing argument"));

    let out = run(&[m, "--nope"], &dir);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Unknown option"));

    let obj = dir.join("main.o");
    let out = run(&[m, "-c", "-o", obj.to_str().unwrap()], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(obj.exists());

    let so = dir.join("libmain.so");
    let out = run(&[m, "-shared", "-o", so.to_str().unwrap()], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(so.exists());
}

#[test]
fn debug_mode_emits_line_directives() {
    let dir = tmp_dir("debug");
    let main = write(&dir, "main.cyz", "int main() { return 0; }\n");
    let c_file = dir.join("main.c");
    let out = run(&[main.to_str().unwrap(), "--emit-c", "--debug", "-o", c_file.to_str().unwrap()], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let c = fs::read_to_string(&c_file).unwrap();
    assert!(c.contains("#line"), "expected #line directives");
    assert!(c.contains("main.cyz"));
}

#[test]
fn new_scaffolds_a_project() {
    let dir = tmp_dir("new");
    let project = dir.join("hello");
    let out = run(&["new", project.to_str().unwrap()], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(project.join("cyz.toml").exists());
    assert!(project.join("src/main.cyz").exists());
    let manifest = fs::read_to_string(project.join("cyz.toml")).unwrap();
    assert!(manifest.contains("name = \"hello\""));
    let main = project.join("src/main.cyz");
    let out = Command::new(cyz_bin())
        .arg(&main)
        .arg("-o")
        .arg(project.join("hello"))
        .current_dir(&project)
        .output()
        .unwrap();
    assert!(out.status.success(), "scaffold failed: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn match_guard_bindings_are_available_in_arm_body() {
    let bin = compile_ok(
        r#"
include io;
int main() {
    int32 n = 5;
    match (n) {
        x if (x > 3) => { io.printf("big {}\n", x); }
        _ => { io.printf("small\n"); }
    }
    return 0;
}
"#,
        "match_guard",
    );
    let out = run_binary(&bin, None);
    assert!(out.status.success(), "runtime failed: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "big 5\n");
}

#[test]
fn uint128_literals_up_to_maximum_are_supported() {
    let bin = compile_ok(
        r#"
include io;
int main() {
    uint128 max = 340282366920938463463374607431768211455;
    int128 min = -170141183460469231731687303715884105728;
    io.printf("{} {}\n", max, min);
    return 0;
}
"#,
        "uint128_max",
    );
    let out = run_binary(&bin, None);
    assert!(out.status.success(), "runtime failed: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "340282366920938463463374607431768211455 -170141183460469231731687303715884105728\n"
    );
}

#[test]
fn lint_reports_extended_warnings() {
    let dir = tmp_dir("lint_warnings");
    let file = write(
        &dir,
        "main.cyz",
        "global int32 g = 1;\nint32 f(int32 unused) { int32 g = 5; return g; }\nint main() { return f(1); }\n",
    );
    let out = run(
        &[file.to_str().unwrap(), "-o", dir.join("a.out").to_str().unwrap()],
        &dir,
    );
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Unused parameter 'unused'"), "{}", stderr);
    assert!(stderr.contains("shadows a global"), "{}", stderr);
}

#[test]
fn cache_key_includes_build_flags() {
    let dir = tmp_dir("cache_flags");
    let project = dir.join("hello");
    let out = run(&["new", project.to_str().unwrap()], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let first = run(&["build"], &project);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let cached = run(&["build"], &project);
    assert!(String::from_utf8_lossy(&cached.stdout).contains("up to date"));

    let debug = run(&["build", "--debug"], &project);
    assert!(
        !String::from_utf8_lossy(&debug.stdout).contains("up to date"),
        "changing --debug must invalidate the cache"
    );
    let other_cc = run(&["build", "--cc", "cc"], &project);
    assert!(
        !String::from_utf8_lossy(&other_cc.stdout).contains("up to date"),
        "changing --cc must invalidate the cache"
    );
}

#[test]
fn unvar_releases_values_and_invalidates_bindings() {
    let bin = compile_ok(
        r#"
include io;
int main() {
    int32 i = 0;
    while (i < 1000) {
        string s = "temporary {i}";
        unvar string s;
        arr[int32] a = [1, 2, 3];
        unvar arr[int32] a;
        i += 1;
    }
    io.printf("{}\n", i);
    return 0;
}
"#,
        "unvar_release",
    );
    let out = run_binary(&bin, None);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1000\n");
}

#[test]
fn unsigned_128_bit_expressions_fold_and_run() {
    let bin = compile_ok(
        r#"
include io;
int main() {
    uint128 max = 340282366920938463463374607431768211455;
    uint128 folded = 340282366920938463463374607431768211454 + 1;
    io.printf("{} {}\n", max - 1 + 1, folded);
    return 0;
}
"#,
        "u128_fold",
    );
    let out = run_binary(&bin, None);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "340282366920938463463374607431768211455 340282366920938463463374607431768211455\n"
    );
}

#[test]
fn warning_flags_control_severity() {
    let dir = tmp_dir("warn_flags");
    let file = write(&dir, "main.cyz", "int f(int32 unused) { return 0; }\nint main() { return f(1); }\n");
    let path = file.to_str().unwrap();
    let out = run(&[path, "-Werror", "-o", dir.join("a.out").to_str().unwrap()], &dir);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("error: Unused parameter 'unused'"));

    let allowed = run(&[path, "--warn", "allow", "-o", dir.join("b.out").to_str().unwrap()], &dir);
    assert!(allowed.status.success(), "{}", String::from_utf8_lossy(&allowed.stderr));
    assert!(String::from_utf8_lossy(&allowed.stderr).contains("warning: Unused parameter 'unused'"));

    let bad = run(&[path, "--warn", "bogus", "-o", dir.join("c.out").to_str().unwrap()], &dir);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("Unknown warning level"));
}

#[test]
fn arena_checkpoint_bounds_long_running_allocations() {
    let bin = compile_ok(
        r#"
include io;
int main() {
    int32 i = 0;
    while (i < 200000) {
        uint64 cp = arena.checkpoint();
        arr[int32] scratch = [1, 2, 3, 4];
        arena.reset(cp);
        i += 1;
    }
    io.printf("{}\n", i);
    return 0;
}
"#,
        "arena_stress",
    );
    let out = run_binary(&bin, None);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "200000\n");
}

#[test]
fn formatter_is_canonical_and_idempotent() {
    let dir = tmp_dir("formatter");
    let file = write(
        &dir,
        "messy.cyz",
        "include io;\nint main( ){int32 n=5;match(n){x  if ( x >  3 )=>{io . printf ( \"{}\" , x ) ; }_=>{return 1;}}return 0;}\n",
    );
    let path = file.to_str().unwrap();
    let first = run(&["fmt", path], &dir);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let once = fs::read_to_string(&file).unwrap();
    assert!(!once.contains("io ;"), "unexpected spacing:\n{}", once);
    assert!(!once.contains("io . printf"), "unexpected spacing:\n{}", once);
    assert!(once.contains("io.printf(\"{}\", x)"), "{}", once);

    let second = run(&["fmt", path], &dir);
    assert!(second.status.success(), "{}", String::from_utf8_lossy(&second.stderr));
    assert_eq!(fs::read_to_string(&file).unwrap(), once, "formatter is not idempotent");

    let out = run(&[path, "-o", dir.join("messy").to_str().unwrap()], &dir);
    assert!(out.status.success(), "formatted source failed to compile: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn run_command_runs_cached_projects() {
    let dir = tmp_dir("run_cached");
    let project = dir.join("hello");
    let out = run(&["new", project.to_str().unwrap()], &dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    for _ in 0..2 {
        let out = run(&["run"], &project);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("Hello from hello!"),
            "expected program output, got: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

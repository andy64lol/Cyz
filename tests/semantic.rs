use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn cyz_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cyz"))
}

fn tmp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cyz_test_{}_{}_{}", name, std::process::id(), nanos));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_cyz(src: &str, name: &str) -> std::process::Output {
    let dir = tmp_dir(name);
    let file = dir.join("test.cyz");
    let out_bin = dir.join("a.out");
    fs::write(&file, src).unwrap();
    Command::new(cyz_bin())
        .arg(&file)
        .arg("-o")
        .arg(&out_bin)
        .current_dir(&dir)
        .output()
        .expect("failed to run cyz")
}

fn compile_ok(src: &str, name: &str) {
    let out = run_cyz(src, name);
    assert!(out.status.success(), "expected success, got status {:?}\nstdout: {}\nstderr: {}", out.status.code(), String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

fn compile_err(src: &str, name: &str, expected: &[&str]) {
    let out = run_cyz(src, name);
    assert!(!out.status.success(), "expected failure but compilation succeeded\nstdout: {}\nstderr: {}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let stderr = String::from_utf8_lossy(&out.stderr);
    for e in expected {
        assert!(stderr.contains(e), "expected stderr to contain {:?}, got:\n{}", e, stderr);
    }
}

#[test]
fn unvar_rejects_use_after_release() {
    compile_err(
        "int main() { int32 x = 1; unvar int32 x; return x; }\n",
        "unvar_use",
        &["already released with unvar", "test.cyz:"],
    );
}

#[test]
fn unvar_rejects_live_pointer_targets() {
    compile_err(
        r#"
include io;
int main() {
    int32 x = 1;
    ptr int32 p -> x;
    unvar int32 x;
    io.printf("{}\n", p);
    unptr int32 p -> x;
    return 0;
}
"#,
        "unvar_ptr",
        &["while 'p' still points to it", "test.cyz:"],
    );
}

#[test]
fn unvar_rejects_globals_and_handles() {
    compile_err(
        "global int32 g = 1;\nint main() { unvar int32 g; return 0; }\n",
        "unvar_global",
        &["Cannot unvar global variable", "test.cyz:"],
    );
    compile_err(
        r#"
include io;
int main() {
    int32 x = 1;
    ptr int32 p -> x;
    io.printf("{}\n", p);
    unvar ptr int32 p;
    unptr int32 p -> x;
    return 0;
}
"#,
        "unvar_handle",
        &["Use unptr/unref", "test.cyz:"],
    );
}

#[test]
fn parser_reports_multiple_errors_in_one_run() {
    compile_err(
        "int32 a = ;\nint32 b = ;\nint32 main() { return 0; }\n",
        "multi_parse",
        &["test.cyz:1:11:", "test.cyz:2:11:"],
    );
}

#[test]
fn parse_errors_report_offending_location() {
    // The failure is on line 2; older diagnostics pointed at the final token (line 3).
    compile_err(
        "int32 main() {\n  int32 x = ;\n}\n",
        "parse_span",
        &["test.cyz:2:13:", "Unexpected token in expression"],
    );
}

#[test]
fn valid_examples_compile() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new(cyz_bin())
        .arg(root.join("example/example.cyz"))
        .args(["-c", "-o"])
        .arg(std::env::temp_dir().join("cyz_example_mod.o"))
        .output().unwrap();
    assert!(out.status.success(), "example.cyz -c failed: {}", String::from_utf8_lossy(&out.stderr));

    let out = Command::new(cyz_bin())
        .arg(root.join("example/main.cyz"))
        .args(["-o"])
        .arg(std::env::temp_dir().join("cyz_example_main"))
        .output().unwrap();
    assert!(out.status.success(), "example/main.cyz failed: {}", String::from_utf8_lossy(&out.stderr));

    // Every example in the directory must compile, including the newer guides.
    let examples = root.join("example");
    for entry in fs::read_dir(&examples).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|x| x.to_str()) != Some("cyz") {
            continue;
        }
        let out = Command::new(cyz_bin())
            .arg(&path)
            .args(["-o"])
            .arg(std::env::temp_dir().join(format!("cyz_example_{}", path.file_stem().unwrap().to_string_lossy())))
            .output()
            .unwrap();
        assert!(out.status.success(), "{} failed: {}", path.display(), String::from_utf8_lossy(&out.stderr));
    }
}

#[test]
fn scope_ordinary_var_visible_in_nested_scope() {
    compile_ok(r#"
int main() {
    int32 x = 1;
    {
        int32 y = x;
    }
    return 0;
}
"#, "nested_access");
}

#[test]
fn scope_inner_block_variables_do_not_escape() {
    compile_err(r#"
int main() {
    {
        int32 y = 1;
    }
    return y;
}
"#, "nested_leak", &["Undefined variable 'y'", "test.cyz:"]);
}

#[test]
fn scope_global_accessible() {
    compile_ok(r#"
global int32 g = 10;
int main() {
    int32 x = g;
    return 0;
}
"#, "global_access");
}

#[test]
fn exact_type_mismatch_rejected() {
    compile_err(r#"
int main() {
    int8 x = 10;
    int32 y = x;
    return 0;
}
"#, "exact_type", &["Type mismatch"]);
}

#[test]
fn implicit_numeric_conversion_rejected() {
    compile_err(r#"
int main() {
    int32 a = 1;
    int64 b = a;
    return 0;
}
"#, "implicit_conv", &["Type mismatch", "no implicit conversions"]);
}

#[test]
fn explicit_cast_valid() {
    compile_ok(r#"
int main() {
    int8 a = 10;
    int64 b = (a as int64);
    return 0;
}
"#, "cast_valid");
}

#[test]
fn explicit_cast_invalid() {
    compile_err(r#"
int main() {
    string s = "hi";
    int32 x = (s as int32);
    return 0;
}
"#, "cast_invalid", &["Invalid cast"]);
}

#[test]
fn definite_assignment_use_before_init() {
    compile_err(r#"
int main() {
    int32 x;
    int32 y = x;
    return 0;
}
"#, "def_assign", &["used before assignment"]);
}

#[test]
fn pointer_requires_destroy() {
    compile_err(r#"
int main() {
    int32 x = 1;
    ptr int32 p -> x;
    return 0;
}
"#, "ptr_destroy", &["must be explicitly destroyed"]);
}

#[test]
fn ref_requires_destroy() {
    compile_err(r#"
int main() {
    int32 x = 1;
    ref int32 r -> x;
    return 0;
}
"#, "ref_destroy", &["must be explicitly destroyed"]);
}

#[test]
fn invalid_pointer_target() {
    compile_err(r#"
int main() {
    int32 x = 1;
    ptr int32 p -> y;
    unptr int32 p -> y;
    return 0;
}
"#, "ptr_target", &["Invalid pointer/reference target"]);
}

#[test]
fn invalid_unptr_target_mismatch_or_not_found() {
    compile_err(r#"
int main() {
    int32 x = 1;
    int32 y = 2;
    ptr int32 p -> x;
    unptr int32 p -> y;
    return 0;
}
"#, "unptr_mismatch", &["target mismatch"]);
}

#[test]
fn wrong_destroy_kind() {
    compile_err(r#"
int main() {
    int32 x = 1;
    ptr int32 p -> x;
    unref int32 p -> x;
    return 0;
}
"#, "wrong_destroy", &["pointer; use unptr"]);
}

#[test]
fn diagnostics_include_location() {
    compile_err(r#"
int main() {
    int32 x = y;
    return 0;
}
"#, "diag_loc", &["test.cyz:", ": error:"]);
}

#[test]
fn valid_pointer_ref_program() {
    compile_ok(r#"
int main() {
    {
        int32 score = 100;
        ref int32 scoreRef -> score;
        scoreRef = 200;
        unref int32 scoreRef -> score;
    }
    int32 x = 1;
    ptr int32 p -> x;
    x = (x as int32);
    io.printf("{p}");
    unptr int32 p -> x;
    return 0;
}
"#, "valid_ref_ptr");
}

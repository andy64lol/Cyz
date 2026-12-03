use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("cyz_native_{}_{}", std::process::id(), nonce));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
#[cfg(target_os = "linux")]
fn native_backend_calls_c_abi_without_c_compiler() {
    let dir = temp_dir();
    let source = dir.join("main.cyz");
    let output = dir.join("native-app");
    fs::write(
        &source,
        r#"
extern "C" {
    int abs(int value);
}

int identity(int value) {
    return value;
}

int main() {
    int value = identity(-17);
    if (value < 0) {
        return abs(value);
    } else {
        return 1;
    }
}
"#,
    )
    .unwrap();

    let compiled = Command::new(env!("CARGO_BIN_EXE_cyz"))
        .arg(&source)
        .arg("--backend")
        .arg("native")
        .arg("--cc")
        .arg("compiler-that-does-not-exist")
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "native compilation failed: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    let run = Command::new(&output).status().unwrap();
    assert_eq!(run.code(), Some(17));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn native_backend_reports_unsupported_constructs() {
    let dir = temp_dir();
    let source = dir.join("main.cyz");
    fs::write(&source, "include io;\nint main() { return 0; }\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cyz"))
        .arg(&source)
        .args(["--backend", "native"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("does not support include"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn native_backend_emits_aarch64_object_without_an_assembler() {
    let dir = temp_dir();
    let source = dir.join("main.cyz");
    let object = dir.join("main.o");
    fs::write(&source, "int main() { return 42; }\n").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_cyz"))
        .arg(&source)
        .args(["--backend", "native", "--target", "arm64", "-c", "-o"])
        .arg(&object)
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "ARM64 object generation failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let bytes = fs::read(&object).unwrap();
    assert_eq!(&bytes[..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 183);
    let _ = fs::remove_dir_all(dir);
}

#[test]
#[cfg(target_os = "linux")]
fn native_backend_preserves_unsigned_comparisons() {
    let dir = temp_dir();
    let source = dir.join("main.cyz");
    let output = dir.join("native-unsigned");
    fs::write(
        &source,
        "int main() { uint64 value = 18446744073709551615; uint64 zero = 0; if (value > zero) { return 7; } return 3; }\n",
    )
    .unwrap();
    let compiled = Command::new(env!("CARGO_BIN_EXE_cyz"))
        .arg(&source)
        .args(["--backend", "native", "-o"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "native compilation failed: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    assert_eq!(Command::new(&output).status().unwrap().code(), Some(7));
    let _ = fs::remove_dir_all(dir);
}

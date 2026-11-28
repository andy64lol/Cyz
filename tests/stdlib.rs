//! Conformance smoke tests for the shipped stdlib modules.
//!
//! Tests that need a terminal, a display, or network access are compile-only;
//! all deterministic modules are compiled and executed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn cyz_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cyz"))
}

fn tmp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cyz_stdlib_{}_{}_{}", name, std::process::id(), nanos));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, source: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, source).unwrap();
    path
}

fn compile(dir: &Path, name: &str, source: &str) -> (PathBuf, Output) {
    // Prefix the file name so `include <module>;` cannot resolve back to the test file.
    let file = write(dir, &format!("smoke_{}.cyz", name), source);
    let out = dir.join(format!("smoke_{}", name));
    let output = Command::new(cyz_bin())
        .arg(&file)
        .arg("-o")
        .arg(&out)
        .current_dir(dir)
        .output()
        .unwrap();
    (out, output)
}

fn run_module(name: &str, source: &str, expected: &str) {
    let dir = tmp_dir(name);
    let (bin, output) = compile(&dir, name, source);
    assert!(output.status.success(), "compile failed: {}", String::from_utf8_lossy(&output.stderr));
    let run = Command::new(&bin).current_dir(&dir).output().unwrap();
    assert!(run.status.success(), "runtime failed: {}", String::from_utf8_lossy(&run.stderr));
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains(expected), "expected {:?}, got {:?}", expected, stdout);
}

fn compile_module(name: &str, source: &str) {
    let dir = tmp_dir(name);
    let (_, output) = compile(&dir, name, source);
    assert!(output.status.success(), "compile failed: {}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn io_reads_and_prints() {
    let dir = tmp_dir("io");
    let (bin, output) = compile(
        &dir,
        "io_smoke",
        "include io;\nint main() { string s = io.input(); io.printf(\"got {s}\\n\"); return 0; }\n",
    );
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(&bin).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"Cyz\n").unwrap();
    let run = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "got Cyz\n");
}

#[test]
fn math_module() {
    run_module(
        "math",
        "include io;\ninclude math;\nint main() { io.printf(\"{} {} {}\\n\", math.sqrt(16.0), math.pow(2.0, 3.0), math.abs(-7)); return 0; }\n",
        "4.000000 8.000000 7",
    );
}

#[test]
fn strings_module() {
    run_module(
        "strings",
        "include io;\ninclude strings;\nint main() { io.printf(\"{} {}\\n\", strings.length(\"hello\"), strings.concat(\"ab\", \"cd\")); return 0; }\n",
        "5 abcd",
    );
}

#[test]
fn json_module() {
    run_module(
        "json",
        "include io;\ninclude json;\nint main() { io.printf(\"{}\\n\", json.quote(\"abc\")); return 0; }\n",
        "\"abc\"",
    );
}

#[test]
fn csv_module() {
    run_module(
        "csv",
        "include io;\ninclude csv;\nint main() { io.printf(\"{}\\n\", csv.escape(\"a\\\"b\")); return 0; }\n",
        "\"a\"\"b\"",
    );
}

#[test]
fn encoding_module() {
    run_module(
        "encoding",
        "include io;\ninclude encoding;\nint main() { io.printf(\"{}\\n\", encoding.base64(\"Cyz\")); return 0; }\n",
        "Q3l6",
    );
}

#[test]
fn compress_module() {
    run_module(
        "compress",
        "include io;\ninclude strings;\ninclude compress;\nint main() { string z = compress.compress(\"hello hello hello\"); io.printf(\"{}\\n\", strings.length(z) > 0); return 0; }\n",
        "true",
    );
}

#[test]
fn crypto_module() {
    run_module(
        "crypto",
        "include io;\ninclude crypto;\nint main() { io.printf(\"{} {}\\n\", crypto.sha256(\"abc\"), crypto.md5(\"abc\")); return 0; }\n",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad 900150983cd24fb0d6963f7d28e17f72",
    );
}

#[test]
fn regex_module() {
    run_module(
        "regex",
        "include io;\ninclude regex;\nint main() { io.printf(\"{} {}\\n\", regex.is_match(\"a+\", \"aaa\"), regex.is_match(\"a+\", \"bbb\")); return 0; }\n",
        "1 0",
    );
}

#[test]
fn random_module() {
    run_module(
        "random",
        "include io;\ninclude random;\nint main() { random.srand(7); int32 v = random.rand_range(5, 5); io.printf(\"{}\\n\", v); return 0; }\n",
        "5",
    );
}

#[test]
fn time_module() {
    run_module(
        "time",
        "include io;\ninclude time;\nint main() { io.printf(\"{} {}\\n\", time.now_ms() > 0, time.year() >= 2020); return 0; }\n",
        "true true",
    );
}

#[test]
fn process_module() {
    run_module(
        "process",
        "include io;\ninclude process;\ninclude strings;\nint main() { io.printf(\"{}\\n\", strings.length(process.getenv(\"PATH\")) > 0); return 0; }\n",
        "true",
    );
}

#[test]
fn fileio_module() {
    let dir = tmp_dir("fileio");
    let path = dir.join("data.txt");
    let source = format!(
        "include io;\ninclude fileio;\nint main() {{ int32 w = fileio.write(\"{}\", \"hello\"); int32 e = fileio.exists(\"{}\"); string s = fileio.read(\"{}\"); io.printf(\"{{}} {{}} {{}}\\n\", w, e, s); return 0; }}\n",
        path.display(), path.display(), path.display()
    );
    run_module("fileio", &source, "1 1 hello");
}

#[test]
fn sqlite_module() {
    run_module(
        "sqlite",
        "include io;\ninclude sqlite;\nint main() { int64 db = sqlite.open(\":memory:\"); int32 ok = sqlite.exec(db, \"create table t(x integer); insert into t values (42);\"); string r = sqlite.query(db, \"select x from t;\"); sqlite.close(db); io.printf(\"{} {}\\n\", ok, r); return 0; }\n",
        "1 42",
    );
}

#[test]
fn network_module_compiles() {
    compile_module(
        "net",
        "include net;\nint main() { int64 h = net.connect(\"127.0.0.1\", 1); if (h >= 0) { net.close(h); } return 0; }\n",
    );
}

#[test]
fn tui_module_compiles() {
    compile_module(
        "tui",
        "include tui;\nint main() { tui.init(); tui.clear(); tui.print(0, 0, \"hi\"); tui.refresh(); tui.end(); return 0; }\n",
    );
}

#[test]
fn raylib_module_compiles() {
    compile_module(
        "raylib",
        "include raylib.cyz;\nint main() { raylib.init_window(1, 1, \"test\"); int32 c = raylib.window_should_close(); raylib.close_window(); return c; }\n",
    );
}

#[test]
fn text_module() {
    run_module(
        "text",
        "include io;\ninclude text;\nint main() { io.printf(\"{} {} {} {} {}\\n\", text.trim(\"  hi  \"), text.upper(\"ab\"), text.replace(\"a-b\", \"-\", \"+\"), text.starts_with(\"abc\", \"ab\"), text.ends_with(\"abc\", \"bc\")); return 0; }\n",
        "hi AB a+b 1 1",
    );
}

#[test]
fn fs_module() {
    let dir = tmp_dir("fs");
    let path = dir.join("created");
    let source = format!(
        "include io;\ninclude fs;\nint main() {{ int32 a = fs.mkdir(\"{}\"); int32 b = fs.exists(\"{}\"); int32 c = fs.remove(\"{}\"); io.printf(\"{{}} {{}} {{}}\\n\", a, b, c); return 0; }}\n",
        path.display(), path.display(), path.display()
    );
    run_module("fs", &source, "1 1 1");
}

#[test]
fn bits_module() {
    run_module(
        "bits",
        "include io;\ninclude bits;\nint main() { io.printf(\"{} {} {} {}\\n\", bits.bit_and(12, 10), bits.bit_xor(12, 10), bits.popcount(7), bits.shift_left(1, 4)); return 0; }\n",
        "8 6 3 16",
    );
}

#[test]
fn hash_module() {
    run_module(
        "hash",
        "include io;\ninclude hash.cyz;\nint main() { io.printf(\"{} {}\\n\", hash.fnv1a64(\"hello\"), hash.djb2(\"hello\")); return 0; }\n",
        "11831194018420276491 210714636441",
    );
}

#[test]
fn path_module() {
    run_module(
        "path",
        "include io;\ninclude path.cyz;\nint main() { io.printf(\"{} {} {} {}\\n\", path.join(\"a\", \"b\"), path.filename(\"/tmp/x.txt\"), path.extension(\"/tmp/x.txt\"), path.parent(\"/tmp/x.txt\")); return 0; }\n",
        "a/b x.txt txt /tmp",
    );
}

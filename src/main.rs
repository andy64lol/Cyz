mod ast;
mod codegen;
mod diagnostics;
mod formatter;
mod lsp;
mod lexer;
mod messages;
mod native;
mod optimize;
mod parser;
mod sema;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
struct CompileArgs {
    input: Option<String>,
    output: Option<String>,
    output_explicit: bool,
    emit_c: bool,
    compile_only: bool,
    shared: bool,
    cc: Option<String>,
    backend: Option<String>,
    target: Option<String>,
    include_dirs: Vec<PathBuf>,
    link_inputs: Vec<PathBuf>,
    debug: bool,
    warn_error: bool,
}

enum CommandLine {
    Help,
    Version,
    New(String),
    Project { command: String, args: Vec<String> },
    Compile(CompileArgs),
}

fn main() {
    // Environment locale first; --lang can override it below.
    if let Ok(lang) = env::var("CYZ_LANG") {
        if let Err(e) = messages::set_locale(&lang) {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    }

    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = match parse_args(&args) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("{}", msg);
            eprintln!("{}", messages::cli_note_run_help());
            std::process::exit(1);
        }
    };

    match cmd {
        CommandLine::Help => print_help(),
        CommandLine::Version => println!("{}", messages::cli_version(VERSION)),
        CommandLine::New(name) => create_project(&name),
        CommandLine::Project { command, args } => project_command(&command, &args),
        CommandLine::Compile(a) => compile(a),
    }
}

fn parse_args(args: &[String]) -> Result<CommandLine, String> {
    if let Some(first) = args.first() {
        if matches!(first.as_str(), "build" | "run" | "check" | "add" | "remove" | "fetch" | "update" | "lsp" | "fmt" | "lint") {
            return Ok(CommandLine::Project {
                command: first.clone(),
                args: args[1..].to_vec(),
            });
        }
    }
    if args.first().map(|s| s.as_str()) == Some("new") {
        if args.len() != 2 {
            return Err(messages::cli_new_usage().to_string());
        }
        return Ok(CommandLine::New(args[1].clone()));
    }

    let mut a = CompileArgs::default();
    let mut help = false;
    let mut version = false;
    let mut i = 0;
    let mut only_inputs = false;
    while i < args.len() {
        let arg = &args[i];
        if only_inputs {
            set_input(&mut a, arg)?;
            i += 1;
            continue;
        }
        let (name, inline_value) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        match name.as_str() {
            "--" => only_inputs = true,
            "-h" | "--help" => help = true,
            "-V" | "--version" => version = true,
            "--emit-c" => a.emit_c = true,
            "--backend" => {
                let backend = take_value(args, &mut i, inline_value, "--backend")?;
                if !matches!(backend.as_str(), "c" | "native") {
                    return Err(format!("unknown backend '{}'; expected 'c' or 'native'", backend));
                }
                a.backend = Some(backend);
            }
            "--target" => {
                let target = take_value(args, &mut i, inline_value, "--target")?;
                let target = match target.as_str() {
                    "x86_64" | "x86_64-unknown-linux-gnu" => "x86_64",
                    "aarch64" | "arm64" | "aarch64-unknown-linux-gnu" => "aarch64",
                    _ => return Err(format!("unsupported native target '{}'; use x86_64 or aarch64", target)),
                };
                a.target = Some(target.to_string());
            }
            "-c" => a.compile_only = true,
            "-shared" | "--shared" => a.shared = true,
            "--debug" => a.debug = true,
            "-Werror" => a.warn_error = true,
            "--warn" => {
                let v = take_value(args, &mut i, inline_value, "--warn")?;
                a.warn_error = match v.as_str() {
                    "allow" | "warn" => false,
                    "error" => true,
                    other => return Err(messages::cli_unknown_warn_level(other)),
                };
            }
            "-o" => {
                let v = take_value(args, &mut i, inline_value, "-o")?;
                a.output = Some(v);
                a.output_explicit = true;
            }
            "--cc" => {
                let v = take_value(args, &mut i, inline_value, "--cc")?;
                a.cc = Some(v);
            }
            "-I" => {
                let v = take_value(args, &mut i, inline_value, "-I")?;
                a.include_dirs.push(PathBuf::from(v));
            }
            "--lang" => {
                let v = take_value(args, &mut i, inline_value, "--lang")?;
                messages::set_locale(&v)?;
            }
            _ if name.starts_with("-I") && name.len() > 2 => {
                a.include_dirs.push(PathBuf::from(&name[2..]));
            }
            _ if name.starts_with("-o") && name.len() > 2 => {
                a.output = Some(name[2..].to_string());
                a.output_explicit = true;
            }
            _ if name.starts_with('-') => return Err(messages::cli_unknown_option(&name)),
            _ => set_input(&mut a, arg)?,
        }
        i += 1;
    }

    if help {
        return Ok(CommandLine::Help);
    }
    if version {
        return Ok(CommandLine::Version);
    }
    if a.compile_only && a.shared {
        return Err(messages::cli_conflicting_flags("-c", "-shared"));
    }
    if a.input.is_none() {
        return Err(messages::cli_no_input().to_string());
    }
    Ok(CommandLine::Compile(a))
}

fn take_value(args: &[String], i: &mut usize, inline_value: Option<String>, opt: &str) -> Result<String, String> {
    if let Some(v) = inline_value {
        if v.is_empty() {
            return Err(messages::cli_missing_arg(opt));
        }
        return Ok(v);
    }
    *i += 1;
    match args.get(*i) {
        Some(v) if !v.is_empty() => Ok(v.clone()),
        _ => Err(messages::cli_missing_arg(opt)),
    }
}

fn set_input(a: &mut CompileArgs, value: &str) -> Result<(), String> {
    if let Some(first) = &a.input {
        return Err(messages::cli_multiple_inputs(first, value));
    }
    a.input = Some(value.to_string());
    Ok(())
}

fn print_help() {
    println!("{}", messages::cli_about(VERSION));
    println!("{}", messages::cli_usage());
    println!();
    println!("{}", messages::cli_opt_o());
    println!("{}", messages::cli_opt_c());
    println!("{}", messages::cli_opt_shared());
    println!("{}", messages::cli_opt_emit_c());
    println!("{}", messages::cli_opt_cc());
    println!("  --backend <name>  Compiler backend: c or native");
    println!("  --target <arch>   Native target architecture: x86_64 or aarch64");
    println!("{}", messages::cli_opt_include());
    println!("{}", messages::cli_opt_lang());
    println!("{}", messages::cli_opt_debug());
    println!("{}", messages::cli_opt_warn());
    println!("{}", messages::cli_opt_help());
    println!("{}", messages::cli_opt_version());
    println!();
    println!("{}", messages::cli_opt_build());
    println!("{}", messages::cli_opt_run());
    println!("{}", messages::cli_opt_check());
    println!();
    println!("{}", messages::cli_new_usage());
}



fn compile(a: CompileArgs) {
    if a.target.is_some() && a.backend.as_deref() != Some("native") {
        eprintln!("--target can only be used with --backend native");
        std::process::exit(1);
    }
    let input_path = a.input.as_deref().unwrap_or("");
    let input_stem = Path::new(input_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out");

    let output = a.output.clone().unwrap_or_else(|| {
        if a.compile_only {
            format!("{}.o", input_stem)
        } else if a.shared {
            if cfg!(windows) {
                format!("{}.dll", input_stem)
            } else {
                format!("lib{}.{}", input_stem, if cfg!(target_os = "macos") { "dylib" } else { "so" })
            }
        } else if cfg!(windows) {
            format!("{}.exe", input_stem)
        } else {
            "a.out".to_string()
        }
    });

    let source = match fs::read_to_string(input_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", messages::cli_failed_read(input_path, e));
            std::process::exit(1);
        }
    };

    let tokens = match lexer::lex(&source) {
        Ok(t) => t,
        Err((msg, span)) => {
            eprintln!("{}", diagnostics::render_error(input_path, &source, span, &msg, None));
            std::process::exit(1);
        }
    };

    let parsed = parser::parse_all(&tokens);
    if !parsed.errors.is_empty() {
        report_parse_errors(input_path, &source, parsed.errors);
    }
    let mut program = parsed.program;

    if let Err(e) = sema::analyze_with(&program, input_path, &source, &a.include_dirs, a.warn_error) {
        eprintln!("{}", e);
        std::process::exit(1);
    }

    optimize::optimize(&mut program);

    if a.backend.as_deref() == Some("native") {
        if a.emit_c {
            eprintln!("--emit-c cannot be used with --backend native");
            std::process::exit(1);
        }
        let target = a
            .target
            .clone()
            .unwrap_or_else(|| native::host_arch().to_string());
        compile_native(&program, &output, a.compile_only, a.shared, &target);
        return;
    }

    let mut link_inputs: Vec<PathBuf> = Vec::new();
    // Ensure C/C++ stdlib backends exist before codegen resolves `include <name>.so`.
    let stdlib_dir = {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(cwd) = env::current_dir() { dirs.push(cwd.join("stdlib")); }
        if let Ok(exe) = env::current_exe() {
            let mut cur = exe.parent().map(|p| p.to_path_buf());
            for _ in 0..4 {
                let Some(d) = cur else { break; };
                dirs.push(d.join("stdlib"));
                cur = d.parent().map(|p| p.to_path_buf());
            }
        }
        dirs.push(PathBuf::from("stdlib"));
        dirs.into_iter().find(|d| d.exists())
    };
    let lib_ext = if cfg!(target_os = "macos") { "dylib" } else { "so" };
    let shared_flag = if cfg!(target_os = "macos") { "-dynamiclib" } else { "-shared" };
    if let Some(dir) = &stdlib_dir {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                // C and C++ backends. Build to a temporary file and rename so
                // concurrent compilers never link a partially written library.
                let source_ext = p.extension().and_then(|x| x.to_str());
                if source_ext == Some("cpp") || source_ext == Some("c") {
                    let so = p.with_extension(lib_ext);
                    if !so.exists() {
                        let mut cmd = if source_ext == Some("cpp") {
                            let mut c = Command::new("c++");
                            c.args([shared_flag, "-fPIC", "-O2", "-std=c++17"]);
                            if cfg!(target_os = "macos") {
                                c.args(["-undefined", "dynamic_lookup"]);
                            }
                            c
                        } else {
                            let mut c = Command::new("cc");
                            c.args([shared_flag, "-fPIC", "-O2"]);
                            c
                        };
                        let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("");
                        match stem {
                            "compress" => { cmd.arg("-lz"); }
                            "crypto" => { cmd.arg("-lcrypto"); }
                            "sqlite" => { cmd.arg("-lsqlite3"); }
                            "tui" => { cmd.arg("-lncurses"); }
                            _ => {}
                        }
                        let tmp = p.with_extension(format!("{}.tmp", lib_ext));
                        let built = cmd.arg(&p).arg("-o").arg(&tmp).status()
                            .map(|status| status.success()).unwrap_or(false);
                        if built {
                            let _ = fs::rename(&tmp, &so);
                        }
                    }
                    if so.exists() && !link_inputs.iter().any(|x| x == &so) {
                        link_inputs.push(so);
                    }
                }
                // Rust crate backends (directory with Cargo.toml). Only build and
                // refresh the shared .so when it is missing: rebuilding it on every
                // compile races with other compilers linking the same file.
                if p.is_dir() && p.join("Cargo.toml").exists() {
                    let name = p.file_name().and_then(|x| x.to_str()).unwrap_or("");
                    let target_so = dir.join(format!("{}.{}", name, lib_ext));
                    if !target_so.exists() {
                        let _ = Command::new("cargo")
                            .args(["build", "--release"])
                            .current_dir(&p)
                            .status();
                        let release_dir = p.join("target").join("release");
                        let mut found: Option<PathBuf> = None;
                        if let Ok(es) = std::fs::read_dir(&release_dir) {
                            for e in es.flatten() {
                                let fp = e.path();
                                let fnm = fp.file_name().and_then(|x| x.to_str()).unwrap_or("");
                                if fnm.starts_with("lib") && (fnm.ends_with(".so") || fnm.ends_with(".dylib")) {
                                    found = Some(fp);
                                    break;
                                }
                            }
                        }
                        if let Some(so_path) = found {
                            let tmp_so = dir.join(format!(".{}.{}.tmp", name, lib_ext));
                            if fs::copy(&so_path, &tmp_so).is_ok() {
                                let _ = fs::rename(&tmp_so, &target_so);
                            }
                        }
                    }
                    if target_so.exists() && !link_inputs.iter().any(|x| x == &target_so) {
                        link_inputs.push(target_so);
                    }
                }
            }
        }
    }

    let base_dir = Path::new(input_path).parent().unwrap_or(Path::new("."));
    let options = codegen::Options { include_dirs: a.include_dirs.clone(), debug: a.debug };
    let (c_code, generated_inputs) = match codegen::generate(&program, base_dir, input_path, &source, &options) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    for li in generated_inputs {
        if !link_inputs.iter().any(|x| x == &li) {
            link_inputs.push(li);
        }
    }
    for li in &a.link_inputs {
        if !link_inputs.iter().any(|x| x == li) {
            link_inputs.push(li.clone());
        }
    }

    if a.emit_c {
        let c_path = if a.output_explicit {
            output.clone()
        } else {
            format!("{}.c", input_stem)
        };
        if let Err(e) = fs::write(&c_path, &c_code) {
            eprintln!("{}", messages::cli_failed_write(&c_path, e));
            std::process::exit(1);
        }
        println!("{}", messages::cli_wrote(&c_path));
        return;
    }

    let c_path = format!("{}.c", output);
    if let Err(e) = fs::write(&c_path, &c_code) {
        eprintln!("{}", messages::cli_failed_write(&c_path, e));
        std::process::exit(1);
    }

    let cc = a
        .cc
        .clone()
        .or_else(|| env::var("CYZ_CC").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "cc".to_string());

    let mut cmd = Command::new(&cc);
    if a.debug {
        cmd.args(["-g", "-O0"]);
    } else {
        cmd.arg("-O2");
    }
    if a.compile_only {
        cmd.args(["-c", &c_path, "-o", &output]);
    } else if a.shared {
        let mut args = vec![shared_flag.to_string(), "-fPIC".to_string(), c_path.clone()];
        for li in &link_inputs {
            args.push(li.to_string_lossy().to_string());
            if let Some(parent) = li.parent() {
                args.push(format!("-Wl,-rpath,{}", parent.display()));
            }
        }
        args.push("-lm".to_string());
        args.push("-pthread".to_string());
        args.push("-o".to_string());
        args.push(output.clone());
        cmd.args(args);
    } else {
        let mut args = vec![c_path.clone()];
        for li in &link_inputs {
            args.push(li.to_string_lossy().to_string());
            if let Some(parent) = li.parent() {
                args.push(format!("-Wl,-rpath,{}", parent.display()));
            }
        }
        args.push("-lm".to_string());
        args.push("-pthread".to_string());
        args.push("-o".to_string());
        args.push(output.clone());
        cmd.args(args);
    }

    let status = match cmd.status() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", messages::cli_failed_run_cc(e));
            std::process::exit(1);
        }
    };
    if !status.success() {
        std::process::exit(1);
    }

    if env::var("CYZ_KEEP_C").ok().as_deref() != Some("1") {
        let _ = fs::remove_file(&c_path);
    }
    println!("{}", messages::cli_wrote(&output));
}

fn compile_native(program: &ast::Program, output: &str, compile_only: bool, shared: bool, target: &str) {
    if !compile_only && !cfg!(target_os = "linux") {
        eprintln!("native executable linking currently supports Linux hosts only; use -c to emit an ELF object");
        std::process::exit(1);
    }
    if !compile_only && target != native::host_arch() {
        eprintln!("cross-target executable linking is not supported yet; use -c to emit a {} object", target);
        std::process::exit(1);
    }
    let object = match native::generate(program, target) {
        Ok(object) => object,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    let object_path = if compile_only { output.to_string() } else { format!("{}.{}.o", output, std::process::id()) };
    if let Err(e) = fs::write(&object_path, object) {
        eprintln!("{}", messages::cli_failed_write(&object_path, e));
        std::process::exit(1);
    }
    if !compile_only {
        let mut linker = Command::new("cc");
        if shared {
            linker.args(["-shared", "-fPIC"]);
        }
        let status = linker.arg(&object_path).args(["-lm", "-pthread", "-o", output]).status();
        let _ = fs::remove_file(&object_path);
        match status {
            Ok(status) if status.success() => {}
            Ok(_) => std::process::exit(1),
            Err(e) => {
                eprintln!("failed to run system linker: {}", e);
                std::process::exit(1);
            }
        }
    }
    println!("{}", messages::cli_wrote(output));
}

fn create_project(name: &str) {
    let dir = Path::new(name);
    if dir.exists() {
        eprintln!("{}", messages::cli_failed_write(name, "path already exists"));
        std::process::exit(1);
    }
    let package_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("cyz_project");
    let src_dir = dir.join("src");
    if let Err(e) = fs::create_dir_all(&src_dir) {
        eprintln!("{}", messages::cli_failed_write(&src_dir.display().to_string(), e));
        std::process::exit(1);
    }
    let manifest = format!(
        "[package]\nname = \"{}\"\nversion = \"{}\"\nentry = \"src/main.cyz\"\n",
        package_name, VERSION
    );
    let main_cyz = format!(
        "include io;\n\nint main() {{\n    io.printf(\"Hello from {}!\\n\");\n    return 0;\n}}\n",
        package_name.replace('\\', "\\\\").replace('"', "\\\"")
    );
    if let Err(e) = fs::write(dir.join("cyz.toml"), manifest) {
        eprintln!("{}", messages::cli_failed_write("cyz.toml", e));
        std::process::exit(1);
    }
    if let Err(e) = fs::write(src_dir.join("main.cyz"), main_cyz) {
        eprintln!("{}", messages::cli_failed_write("src/main.cyz", e));
        std::process::exit(1);
    }
    println!("{}", messages::cli_created_project(name));
}

// ------------------------------------------------------------------
// Project commands: cyz build / run / check
// ------------------------------------------------------------------

struct Manifest {
    name: String,
    entry: String,
    deps: Vec<PathBuf>,
    link_inputs: Vec<PathBuf>,
    dir: PathBuf,
}

fn find_manifest() -> Option<PathBuf> {
    let mut cur = env::current_dir().ok()?;
    loop {
        let candidate = cur.join("cyz.toml");
        if candidate.exists() {
            return Some(candidate);
        }
        cur = cur.parent()?.to_path_buf();
    }
}

fn unquote(v: &str) -> String {
    v.trim().trim_matches('"').trim_matches('\'').to_string()
}

fn parse_inline_table(value: &str) -> Option<std::collections::HashMap<String, String>> {
    let v = value.trim();
    if !v.starts_with('{') || !v.ends_with('}') {
        return None;
    }
    let inner = &v[1..v.len() - 1];
    let mut map = std::collections::HashMap::new();
    for part in inner.split(',') {
        let Some((k, val)) = part.split_once('=') else { continue; };
        map.insert(k.trim().to_string(), unquote(val));
    }
    Some(map)
}

fn git_clone(url: &str, dest: &Path, opts: &std::collections::HashMap<String, String>) -> Result<(), String> {
    if dest.exists() {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| messages::cli_failed_write(&parent.display().to_string(), e))?;
    }
    let mut cmd = Command::new("git");
    cmd.args(["clone", "--depth", "1"]);
    if let Some(b) = opts.get("branch").or_else(|| opts.get("tag")) {
        cmd.args(["--branch", b]);
    }
    cmd.arg(url).arg(dest);
    let status = cmd.status().map_err(|e| messages::cli_failed_run("git", e))?;
    if !status.success() {
        return Err(messages::cli_dependency_fetch_failed(url));
    }
    if let Some(rev) = opts.get("rev") {
        let status = Command::new("git")
            .args(["-C", &dest.display().to_string(), "fetch", "--depth", "1", "origin", rev])
            .status()
            .map_err(|e| messages::cli_failed_run("git", e))?;
        if status.success() {
            let _ = Command::new("git")
                .args(["-C", &dest.display().to_string(), "checkout", rev])
                .status();
        }
    }
    Ok(())
}

fn cargo_build_dep(path: &Path) -> Result<Vec<PathBuf>, String> {
    let status = Command::new("cargo")
        .args(["build", "--release"])
        .current_dir(path)
        .status()
        .map_err(|e| messages::cli_failed_run("cargo", e))?;
    if !status.success() {
        return Err(messages::cli_dependency_build_failed(&path.display().to_string()));
    }
    let mut libs = Vec::new();
    for sub in ["target/release", "target/release/deps"] {
        let dir = path.join(sub);
        let Ok(entries) = fs::read_dir(&dir) else { continue; };
        for e in entries.flatten() {
            let p = e.path();
            let is_lib = p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with("lib")).unwrap_or(false);
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
            if is_lib && matches!(ext, "a" | "so" | "dylib") {
                libs.push(p);
            }
        }
    }
    Ok(libs)
}

fn prepare_dependency(
    project_dir: &Path,
    name: &str,
    value: &str,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let mut include_dirs = Vec::new();
    let mut link_inputs = Vec::new();
    let table = parse_inline_table(value);
    let mut opts = table.clone().unwrap_or_default();
    if table.is_none() {
        let raw = unquote(value);
        if raw.contains("://") || raw.ends_with(".git") || raw.starts_with("git@") {
            opts.insert("git".into(), raw);
        } else if !raw.is_empty() {
            opts.insert("path".into(), raw);
        }
    }
    let dep_dir = if let Some(url) = opts.get("git") {
        let dest = project_dir.join(".cyz").join("deps").join(name);
        git_clone(url, &dest, &opts)?;
        dest
    } else if let Some(p) = opts.get("path").or_else(|| opts.get("cargo")) {
        let p = PathBuf::from(p);
        if p.is_absolute() { p } else { project_dir.join(p) }
    } else {
        return Err(messages::cli_dependency_invalid(name));
    };
    if !dep_dir.exists() {
        return Err(messages::cli_failed_read(&dep_dir.display().to_string(), "path does not exist"));
    }
    if dep_dir.join("src").exists() {
        include_dirs.push(dep_dir.join("src"));
    } else {
        include_dirs.push(dep_dir.clone());
    }
    if dep_dir.join("Cargo.toml").exists() {
        link_inputs.extend(cargo_build_dep(&dep_dir)?);
    }
    Ok((include_dirs, link_inputs))
}

fn parse_manifest(path: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(path).map_err(|e| messages::cli_failed_read(&path.display().to_string(), e))?;
    let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("project")
        .to_string();
    let mut entry: Option<String> = None;
    let mut deps: Vec<PathBuf> = Vec::new();
    let mut link_inputs: Vec<PathBuf> = Vec::new();
    let mut section = String::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(messages::cli_manifest_bad(line));
        };
        let key = key.trim();
        let value = value.trim();
        match section.as_str() {
            "package" => {
                if key == "name" {
                    name = unquote(value);
                } else if key == "entry" {
                    entry = Some(unquote(value));
                }
            }
            "dependencies" => {
                let (includes, links) = prepare_dependency(&dir, key, value)?;
                deps.extend(includes);
                link_inputs.extend(links);
            }
            _ => {}
        }
    }
    let entry = entry.ok_or_else(messages::cli_manifest_no_entry)?;
    Ok(Manifest { name, entry, deps, link_inputs, dir })
}

fn dependency_command(command: &str, args: &[String]) -> ! {
    let Some(manifest_path) = find_manifest() else {
        eprintln!("{}", messages::cli_manifest_missing("cyz.toml"));
        std::process::exit(1);
    };
    let dir = manifest_path.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut text = match fs::read_to_string(&manifest_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}", messages::cli_failed_read(&manifest_path.display().to_string(), e));
            std::process::exit(1);
        }
    };
    if command == "fetch" || command == "update" {
        if command == "update" {
            let _ = fs::remove_dir_all(dir.join(".cyz").join("deps"));
        }
        match parse_manifest(&manifest_path) {
            Ok(m) => {
                println!("{}", messages::cli_check_ok(&format!("{} dependencies", m.deps.len())));
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{}", e);
                std::process::exit(1);
            }
        }
    }
    let mut name: Option<String> = None;
    let mut git: Option<String> = None;
    let mut path: Option<String> = None;
    let mut cargo: Option<String> = None;
    let mut branch: Option<String> = None;
    let mut tag: Option<String> = None;
    let mut rev: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let mut take = |opt: &str| -> String {
            i += 1;
            match args.get(i) {
                Some(v) if !v.is_empty() => v.clone(),
                _ => {
                    eprintln!("{}", messages::cli_missing_arg(opt));
                    std::process::exit(1);
                }
            }
        };
        match arg.as_str() {
            "--git" => git = Some(take("--git")),
            "--path" => path = Some(take("--path")),
            "--cargo" => cargo = Some(take("--cargo")),
            "--branch" => branch = Some(take("--branch")),
            "--tag" => tag = Some(take("--tag")),
            "--rev" => rev = Some(take("--rev")),
            _ if arg.starts_with('-') => {
                eprintln!("{}", messages::cli_unknown_option(arg));
                std::process::exit(1);
            }
            _ => {
                if name.is_some() {
                    eprintln!("{}", messages::cli_add_usage());
                    std::process::exit(1);
                }
                name = Some(arg.clone());
            }
        }
        i += 1;
    }
    let Some(name) = name else {
        eprintln!("{}", messages::cli_add_usage());
        std::process::exit(1);
    };
    let line = if command == "remove" {
        let mut out = String::new();
        let mut skip = false;
        for l in text.lines() {
            if l.trim_start().starts_with(&format!("{} ", name)) || l.trim_start().starts_with(&format!("{}=", name)) {
                skip = true;
                continue;
            }
            if skip && !l.trim().is_empty() && !l.trim_start().starts_with(&format!("{} ", name)) {
                skip = false;
            }
            if !skip {
                out.push_str(l);
                out.push('\n');
            }
        }
        text = out;
        fs::write(&manifest_path, &text).ok();
        println!("{}", messages::cli_dependency_removed(&name));
        std::process::exit(0);
    } else if let Some(url) = git {
        let mut opts = format!("git = \"{}\"", url);
        if let Some(b) = branch { opts.push_str(&format!(", branch = \"{}\"", b)); }
        if let Some(t) = tag { opts.push_str(&format!(", tag = \"{}\"", t)); }
        if let Some(r) = rev { opts.push_str(&format!(", rev = \"{}\"", r)); }
        format!("{} = {{ {} }}", name, opts)
    } else if let Some(p) = path {
        format!("{} = {{ path = \"{}\" }}", name, p)
    } else if let Some(p) = cargo {
        format!("{} = {{ cargo = \"{}\" }}", name, p)
    } else if name.contains("://") || name.ends_with(".git") {
        format!("dep = {{ git = \"{}\" }}", name)
    } else {
        eprintln!("{}", messages::cli_add_usage());
        std::process::exit(1);
    };
    // Drop an existing declaration for this dependency.
    let dep_name = line.split('=').next().unwrap_or("").trim().to_string();
    let mut out = String::new();
    let mut inserted = false;
    let mut in_deps = false;
    for l in text.lines() {
        if l.trim_start().starts_with(&format!("{} ", dep_name)) || l.trim_start().starts_with(&format!("{}=", dep_name)) {
            continue;
        }
        out.push_str(l);
        out.push('\n');
        if l.trim() == "[dependencies]" {
            in_deps = true;
            out.push_str(&line);
            out.push('\n');
            inserted = true;
        }
    }
    if !in_deps {
        out.push_str("\n[dependencies]\n");
        out.push_str(&line);
        out.push('\n');
    }
    let _ = inserted;
    if let Err(e) = fs::write(&manifest_path, &out) {
        eprintln!("{}", messages::cli_failed_write(&manifest_path.display().to_string(), e));
        std::process::exit(1);
    }
    // Fetch and build immediately so errors surface early.
    match prepare_dependency(&dir, &dep_name, line.split_once('=').map(|(_, v)| v.trim()).unwrap_or("")) {
        Ok(_) => {}
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    }
    println!("{}", messages::cli_dependency_added(&dep_name));
    std::process::exit(0);
}

fn compute_project_hash(dir: &Path, cache_key: &str, extra_dirs: &[PathBuf]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut files: Vec<PathBuf> = Vec::new();
    fn walk(d: &Path, files: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(d) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if n == ".git" || n == "target" || n == ".cyz" {
                        continue;
                    }
                    walk(&p, files);
                } else {
                    files.push(p);
                }
            }
        }
    }
    walk(dir, &mut files);
    files.sort();
    for p in files {
        p.hash(&mut hasher);
        if let Ok(b) = fs::read(&p) {
            b.hash(&mut hasher);
        }
    }
    // Flags and toolchain changes must invalidate the cache even when sources
    // are untouched, and local dependencies may live outside the project dir.
    cache_key.as_bytes().hash(&mut hasher);
    for extra in extra_dirs {
        if !extra.exists() {
            continue;
        }
        let mut dep_files = Vec::new();
        walk(extra, &mut dep_files);
        dep_files.sort();
        for p in dep_files {
            p.hash(&mut hasher);
            if let Ok(b) = fs::read(&p) {
                b.hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

fn args_warn_error(args: &[String]) -> bool {
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "-Werror" || arg == "--warn=error" {
            return true;
        }
        if arg == "--warn" && it.next().map(|v| v == "error").unwrap_or(false) {
            return true;
        }
    }
    false
}

fn project_command(command: &str, args: &[String]) -> ! {
    if matches!(command, "add" | "remove" | "fetch" | "update") {
        dependency_command(command, args);
    }
    if command == "lsp" {
        run_lsp();
        std::process::exit(0);
    }
    if command == "fmt" {
        run_fmt(args);
        std::process::exit(0);
    }
    if command == "lint" {
        run_lint(args, args_warn_error(args));
        std::process::exit(0);
    }
    let mut release = false;
    let mut debug = false;
    let mut emit_c = false;
    let mut warn_error = false;
    let mut cc: Option<String> = None;
    let mut include_dirs: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let (name, inline_value) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        match name.as_str() {
            "--release" => release = true,
            "--debug" => debug = true,
            "--emit-c" => emit_c = true,
            "-Werror" => warn_error = true,
            "--warn" => {
                let v = match take_value(args, &mut i, inline_value, "--warn") {
                    Ok(v) => v,
                    Err(e) => { eprintln!("{}", e); std::process::exit(1); }
                };
                warn_error = match v.as_str() {
                    "allow" | "warn" => false,
                    "error" => true,
                    other => { eprintln!("{}", messages::cli_unknown_warn_level(other)); std::process::exit(1); }
                };
            }
            "--cc" => {
                let v = match take_value(args, &mut i, inline_value, "--cc") {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("{}", e);
                        std::process::exit(1);
                    }
                };
                cc = Some(v);
            }
            "-I" => {
                let v = match take_value(args, &mut i, inline_value, "-I") {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("{}", e);
                        std::process::exit(1);
                    }
                };
                include_dirs.push(PathBuf::from(v));
            }
            _ if name.starts_with("-I") && name.len() > 2 => include_dirs.push(PathBuf::from(&name[2..])),
            _ if name.starts_with('-') => {
                eprintln!("{}", messages::cli_unknown_option(&name));
                std::process::exit(1);
            }
            _ => {
                eprintln!("{}", messages::cli_unknown_option(&name));
                std::process::exit(1);
            }
        }
        i += 1;
    }

    let Some(manifest_path) = find_manifest() else {
        eprintln!("{}", messages::cli_manifest_missing("cyz.toml"));
        std::process::exit(1);
    };
    let manifest = match parse_manifest(&manifest_path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    let entry_path = {
        let p = PathBuf::from(&manifest.entry);
        if p.is_absolute() { p } else { manifest.dir.join(p) }
    };
    let entry_str = entry_path.to_string_lossy().to_string();
    include_dirs.extend(manifest.deps.clone());

    if command == "check" {
        let source = match fs::read_to_string(&entry_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{}", messages::cli_failed_read(&entry_str, e));
                std::process::exit(1);
            }
        };
        let tokens = match lexer::lex(&source) {
            Ok(t) => t,
            Err((msg, span)) => {
                eprintln!("{}", diagnostics::render_error(&entry_str, &source, span, &msg, None));
                std::process::exit(1);
            }
        };
        let parsed = parser::parse_all(&tokens);
        if !parsed.errors.is_empty() {
            report_parse_errors(&entry_str, &source, parsed.errors);
        }
        let program = parsed.program;
        if let Err(e) = sema::analyze_with(&program, &entry_str, &source, &include_dirs, warn_error) {
            eprintln!("{}", e);
            std::process::exit(1);
        }
        println!("{}", messages::cli_check_ok(&entry_str));
        std::process::exit(0);
    }

    let profile = if release { "release" } else { "debug" };
    let out_dir = manifest.dir.join("target").join(profile);
    if let Err(e) = fs::create_dir_all(&out_dir) {
        eprintln!("{}", messages::cli_failed_write(&out_dir.display().to_string(), e));
        std::process::exit(1);
    }
    let mut output = out_dir.join(&manifest.name);
    if cfg!(windows) && env::consts::EXE_SUFFIX == ".exe" {
        output.set_extension("exe");
    }
    let output_str = output.to_string_lossy().to_string();

    let cache_dir = manifest.dir.join(".cyz").join("cache");
    let cache_file = cache_dir.join("build.hash");
    let cache_key = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        VERSION,
        command,
        release,
        debug,
        emit_c,
        warn_error,
        cc.clone().unwrap_or_default(),
        include_dirs.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>().join("|")
    );
    let current_hash = compute_project_hash(&manifest.dir, &cache_key, &include_dirs);
    let prev_hash = fs::read_to_string(&cache_file).ok();
    let output_exists = std::path::Path::new(&output_str).exists();
    if prev_hash.as_deref() == Some(&current_hash.to_string()) && output_exists {
        println!("{}", messages::cli_build_up_to_date());
        if command == "run" {
            run_output(&output_str);
        }
        std::process::exit(0);
    }

    let compile_args = CompileArgs {
        input: Some(entry_str.clone()),
        output: Some(output_str.clone()),
        output_explicit: true,
        emit_c,
        compile_only: false,
        shared: false,
        cc,
        backend: None,
        target: None,
        include_dirs,
        link_inputs: manifest.link_inputs.clone(),
        debug,
        warn_error,
    };
    compile(compile_args);

    let _ = fs::create_dir_all(&cache_dir);
    let _ = fs::write(&cache_file, current_hash.to_string());
    if command == "run" {
        run_output(&output_str);
    }
    std::process::exit(0);
}

fn run_output(output_str: &str) -> ! {
    println!("{}", messages::cli_running(output_str));
    let status = match Command::new(output_str).status() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", messages::cli_failed_run_cc(e));
            std::process::exit(1);
        }
    };
    std::process::exit(status.code().unwrap_or(1));
}

fn report_parse_errors(filename: &str, source: &str, errors: Vec<parser::ParseError>) -> ! {
    for e in errors {
        eprintln!("{}", diagnostics::render_error(filename, source, Some(e.span), &e.message, None));
    }
    std::process::exit(1);
}

fn run_fmt(args: &[String]) {
    let path = args.first().cloned().unwrap_or_else(|| {
        find_manifest()
            .and_then(|p| parse_manifest(&p).ok())
            .map(|m| {
                let e = if Path::new(&m.entry).is_absolute() { m.entry } else { m.dir.join(m.entry).to_string_lossy().to_string() };
                e
            })
            .unwrap_or_else(|| "main.cyz".to_string())
    });
    let source = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", messages::cli_failed_read(&path, e));
            std::process::exit(1);
        }
    };
    let tokens = match lexer::lex(&source) {
        Ok(t) => t,
        Err((msg, span)) => {
            eprintln!("{}", diagnostics::render_error(&path, &source, span, &msg, None));
            std::process::exit(1);
        }
    };
    let parsed = parser::parse_all(&tokens);
    if !parsed.errors.is_empty() {
        report_parse_errors(&path, &source, parsed.errors);
    }
    let program = parsed.program;
    let out = formatter::format(&program, &source);
    if let Err(e) = fs::write(&path, &out) {
        eprintln!("{}", messages::cli_failed_write(&path, e));
        std::process::exit(1);
    }
    println!("{}", messages::cli_wrote(&path));
}

fn run_lint(args: &[String], warn_error: bool) {
    let path = args.first().cloned().unwrap_or_else(|| {
        find_manifest()
            .and_then(|p| parse_manifest(&p).ok())
            .map(|m| {
                if Path::new(&m.entry).is_absolute() { m.entry } else { m.dir.join(m.entry).to_string_lossy().to_string() }
            })
            .unwrap_or_else(|| "main.cyz".to_string())
    });
    let source = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", messages::cli_failed_read(&path, e));
            std::process::exit(1);
        }
    };
    let tokens = match lexer::lex(&source) {
        Ok(t) => t,
        Err((msg, span)) => {
            eprintln!("{}", diagnostics::render_error(&path, &source, span, &msg, None));
            std::process::exit(1);
        }
    };
    let parsed = parser::parse_all(&tokens);
    if !parsed.errors.is_empty() {
        report_parse_errors(&path, &source, parsed.errors);
    }
    let program = parsed.program;
    let include_dirs = Vec::new();
    if let Err(e) = sema::analyze_with(&program, &path, &source, &include_dirs, warn_error) {
        eprintln!("{}", e);
        std::process::exit(1);
    }
    println!("{}", messages::cli_lint_ok(&path));
    std::process::exit(0);
}

// Minimal JSON-RPC LSP over stdio.
fn run_lsp() {
    lsp::run();
}

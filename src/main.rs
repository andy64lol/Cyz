mod ast;
mod codegen;
mod diagnostics;
mod lexer;
mod messages;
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
    include_dirs: Vec<PathBuf>,
    link_inputs: Vec<PathBuf>,
    debug: bool,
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
            "-c" => a.compile_only = true,
            "-shared" | "--shared" => a.shared = true,
            "--debug" => a.debug = true,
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
    println!("{}", messages::cli_opt_include());
    println!("{}", messages::cli_opt_lang());
    println!("{}", messages::cli_opt_debug());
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
                format!("lib{}.so", input_stem)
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

    let mut program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(e) => {
            let span = tokens.last().map(|t| t.span);
            eprintln!("{}", diagnostics::render_error(input_path, &source, span, &e, None));
            std::process::exit(1);
        }
    };

    if let Err(e) = sema::analyze(&program, input_path, &source, &a.include_dirs) {
        eprintln!("{}", e);
        std::process::exit(1);
    }

    optimize::optimize(&mut program);

    let base_dir = Path::new(input_path).parent().unwrap_or(Path::new("."));
    let options = codegen::Options { include_dirs: a.include_dirs.clone(), debug: a.debug };
    let (c_code, mut link_inputs) = match codegen::generate(&program, base_dir, input_path, &source, &options) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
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

    // Ensure core C++ backends are available and linked.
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
    if let Some(dir) = &stdlib_dir {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                // C++ backends
                if p.extension().and_then(|x| x.to_str()) == Some("cpp") {
                    let so = p.with_extension("so");
                    if !so.exists() {
                        let mut cmd = Command::new("c++");
                        cmd.args(["-shared", "-fPIC", "-O2", "-std=c++17"]);
                        let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("");
                        match stem {
                            "compress" => { cmd.arg("-lz"); }
                            "crypto" => { cmd.arg("-lcrypto"); }
                            "sqlite" => { cmd.arg("-lsqlite3"); }
                            "net" => {}
                            "tui" => { cmd.arg("-lncurses"); }
                            _ => {}
                        }
                        let _ = cmd.arg(&p).arg("-o").arg(&so).status();
                    }
                    if so.exists() && !link_inputs.iter().any(|x| x == &so) {
                        link_inputs.push(so);
                    }
                }
                // Rust crate backends (directory with Cargo.toml)
                if p.is_dir() && p.join("Cargo.toml").exists() {
                    let name = p.file_name().and_then(|x| x.to_str()).unwrap_or("");
                    let so_name = format!("{}.so", name);
                    let so = p.join("target").join("release").join(format!("libcyz_{}.so", name));
                    // try build
                    let _ = Command::new("cargo")
                        .args(["build", "--release"])
                        .current_dir(&p)
                        .status();
                    // find produced cdylib
                    let release_dir = p.join("target").join("release");
                    let mut found: Option<PathBuf> = None;
                    if let Ok(es) = std::fs::read_dir(&release_dir) {
                        for e in es.flatten() {
                            let fp = e.path();
                            let fnm = fp.file_name().and_then(|x| x.to_str()).unwrap_or("");
                            if fnm.starts_with("lib") && fnm.ends_with(".so") {
                                found = Some(fp);
                                break;
                            }
                        }
                    }
                    if let Some(so_path) = found {
                        let target_so = dir.join(format!("{}.so", name));
                        let _ = std::fs::copy(&so_path, &target_so);
                        if target_so.exists() && !link_inputs.iter().any(|x| x == &target_so) {
                            link_inputs.push(target_so);
                        } else if !link_inputs.iter().any(|x| x == &so_path) {
                            link_inputs.push(so_path);
                        }
                    }
                }
            }
        }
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
        let mut args = vec!["-shared".to_string(), "-fPIC".to_string(), c_path.clone()];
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
        "[package]\nname = \"{}\"\nversion = \"0.0.1\"\nentry = \"src/main.cyz\"\n",
        package_name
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

fn compute_project_hash(dir: &Path) -> u64 {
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
    hasher.finish()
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
        run_lint(args);
        std::process::exit(0);
    }
    let mut release = false;
    let mut debug = false;
    let mut emit_c = false;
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
        let program = match parser::parse(&tokens) {
            Ok(p) => p,
            Err(e) => {
                let span = tokens.last().map(|t| t.span);
                eprintln!("{}", diagnostics::render_error(&entry_str, &source, span, &e, None));
                std::process::exit(1);
            }
        };
        if let Err(e) = sema::analyze(&program, &entry_str, &source, &include_dirs) {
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
    let current_hash = compute_project_hash(&manifest.dir);
    let prev_hash = fs::read_to_string(&cache_file).ok();
    let output_exists = std::path::Path::new(&output_str).exists();
    if prev_hash.as_deref() == Some(&current_hash.to_string()) && output_exists {
        println!("{}", messages::cli_build_up_to_date());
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
        include_dirs,
        link_inputs: manifest.link_inputs.clone(),
        debug,
    };
    compile(compile_args);

    let _ = fs::create_dir_all(&cache_dir);
    let _ = fs::write(&cache_file, current_hash.to_string());
    if command == "run" {
        println!("{}", messages::cli_running(&output_str));
        let status = match Command::new(&output).status() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{}", messages::cli_failed_run_cc(e));
                std::process::exit(1);
            }
        };
        std::process::exit(status.code().unwrap_or(1));
    }
    std::process::exit(0);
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
    let mut out = String::new();
    let mut indent: usize = 0;
    for t in &tokens {
        if t.kind == lexer::TokenKind::Eof {
            break;
        }
        let text = &source[t.span.start..t.span.end];
        if text == "}" {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            indent = indent.saturating_sub(1);
            out.push_str(&"  ".repeat(indent));
        }
        out.push_str(text);
        if text == "{" {
            out.push('\n');
            indent += 1;
            out.push_str(&"  ".repeat(indent));
        } else if text == "}" {
            out.push('\n');
            out.push_str(&"  ".repeat(indent));
        } else if text == ";" {
            out.push('\n');
            out.push_str(&"  ".repeat(indent));
        } else {
            out.push(' ');
        }
    }
    if let Err(e) = fs::write(&path, &out) {
        eprintln!("{}", messages::cli_failed_write(&path, e));
        std::process::exit(1);
    }
    println!("{}", messages::cli_wrote(&path));
}

fn run_lint(args: &[String]) {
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
    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(e) => {
            let span = tokens.last().map(|t| t.span);
            eprintln!("{}", diagnostics::render_error(&path, &source, span, &e, None));
            std::process::exit(1);
        }
    };
    let include_dirs = Vec::new();
    if let Err(e) = sema::analyze(&program, &path, &source, &include_dirs) {
        eprintln!("{}", e);
        std::process::exit(1);
    }
    println!("{}", messages::cli_lint_ok(&path));
    std::process::exit(0);
}

// Minimal JSON-RPC LSP over stdio.
fn run_lsp() {
    use std::io::{BufRead, Read, Write};
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut buf = String::new();
    loop {
        // read headers
        let mut content_length: Option<usize> = None;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            if line == "\r\n" || line == "\n" {
                break;
            }
            if let Some(rest) = line.trim_end_matches(['\r', '\n']).split_once(':') {
                if rest.0.trim().eq_ignore_ascii_case("content-length") {
                    content_length = rest.1.trim().parse().ok();
                }
            }
        }
        let Some(len) = content_length else { continue; };
        let mut body = vec![0u8; len];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let msg = String::from_utf8_lossy(&body).to_string();
        // Extract method (minimal)
        let method = extract_json_string(&msg, "method");
        let id = extract_json_raw(&msg, "id");
        match method.as_deref() {
            Some("initialize") => {
                let resp = format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"capabilities\":{{\"textDocumentSync\":1}}}}}}",
                    id.clone().unwrap_or_else(|| "null".into())
                );
                write_lsp(&mut out, &resp);
            }
            Some("initialized") => {}
            Some("shutdown") => {
                let resp = format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":null}}", id.clone().unwrap_or_else(|| "null".into()));
                write_lsp(&mut out, &resp);
            }
            Some("exit") => return,
            Some("textDocument/didOpen") | Some("textDocument/didChange") => {
                let uri = extract_json_string(&msg, "uri").unwrap_or_default();
                let text = if method.as_deref() == Some("textDocument/didChange") {
                    // last content change
                    extract_last_change_text(&msg)
                } else {
                    extract_json_string(&msg, "text").unwrap_or_default()
                };
                publish_diagnostics(&mut out, &uri, &text);
            }
            _ => {
                if let Some(id) = id {
                    let resp = format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":null}}", id);
                    write_lsp(&mut out, &resp);
                }
            }
        }
    }
}

fn write_lsp<W: std::io::Write>(out: &mut W, body: &str) {
    let _ = write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body);
    let _ = out.flush();
}

fn extract_json_string(msg: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = msg.find(&needle)?;
    let rest = &msg[idx + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            return Some(out);
        }
        if c == '\\' {
            if let Some(next) = chars.next() {
                match next {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    _ => out.push(next),
                }
            }
        } else {
            out.push(c);
        }
    }
    None
}

fn extract_json_raw(msg: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let idx = msg.find(&needle)?;
    let rest = &msg[idx + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    // read until comma or }
    let mut end = 0;
    for (i, c) in rest.char_indices() {
        if c == ',' || c == '}' || c == ']' {
            end = i;
            break;
        }
        end = i + c.len_utf8();
    }
    Some(rest[..end].trim().to_string())
}

fn extract_last_change_text(msg: &str) -> String {
    // find all "text":"..." and return last
    let mut last = None;
    let mut search = msg;
    while let Some(idx) = search.find("\"text\"") {
        let rest = &search[idx + 6..];
        if let Some(colon) = rest.find(':') {
            let r = rest[colon + 1..].trim_start();
            if r.starts_with('"') {
                // parse string
                let mut out = String::new();
                let mut chars = r[1..].chars();
                let mut consumed = 0;
                for c in r[1..].chars() {
                    consumed += c.len_utf8();
                    if c == '"' {
                        break;
                    }
                }
                // Use extract on slice
                if let Some(s) = extract_json_string(&search[idx..], "text") {
                    last = Some(s);
                }
            }
        }
        search = &search[idx + 6..];
    }
    last.unwrap_or_default()
}

fn publish_diagnostics<W: std::io::Write>(out: &mut W, uri: &str, text: &str) {
    // Run sema
    let tokens = match lexer::lex(text) {
        Ok(t) => t,
        Err((msg, span)) => {
            let sp = span.unwrap_or_default();
            let (line, col) = diagnostics::line_col(text, sp.start);
            let diag = format!(
                "{{\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}},\"severity\":1,\"message\":\"{}\"}}",
                line.saturating_sub(1),
                col.saturating_sub(1),
                line.saturating_sub(1),
                col.saturating_sub(1) + 1,
                json_escape(&msg)
            );
            let body = format!(
                "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
                json_escape(uri),
                diag
            );
            write_lsp(out, &body);
            return;
        }
    };
    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(e) => {
            let diag = format!(
                "{{\"range\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":0,\"character\":1}}}},\"severity\":1,\"message\":\"{}\"}}",
                json_escape(&e)
            );
            let body = format!(
                "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
                json_escape(uri),
                diag
            );
            write_lsp(out, &body);
            return;
        }
    };
    let include_dirs = Vec::new();
    match sema::analyze(&program, uri, text, &include_dirs) {
        Ok(()) => {
            let body = format!(
                "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[]}}}}",
                json_escape(uri)
            );
            write_lsp(out, &body);
        }
        Err(e) => {
            let diag = format!(
                "{{\"range\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":0,\"character\":1}}}},\"severity\":1,\"message\":\"{}\"}}",
                json_escape(&e)
            );
            let body = format!(
                "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
                json_escape(uri),
                diag
            );
            write_lsp(out, &body);
        }
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

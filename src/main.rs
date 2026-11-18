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
        if matches!(first.as_str(), "build" | "run" | "check") {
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


fn find_stdlib_cpp() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push_dir = |d: PathBuf| {
        if !dirs.iter().any(|x| x == &d) { dirs.push(d); }
    };
    if let Ok(cwd) = env::current_dir() {
        push_dir(cwd.join("stdlib"));
    }
    if let Ok(exe) = env::current_exe() {
        let mut cur = exe.parent().map(|p| p.to_path_buf());
        for _ in 0..4 {
            let Some(d) = cur else { break; };
            push_dir(d.join("stdlib"));
            cur = d.parent().map(|p| p.to_path_buf());
        }
    }
    push_dir(PathBuf::from("stdlib"));
    let mut out: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if let Ok(entries) = std::fs::read_dir(&d) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("cpp") {
                    let name = p.file_name();
                    if !out.iter().any(|x| x.file_name() == name) { out.push(p); }
                }
            }
        }
    }
    out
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
    let (c_code, link_inputs) = match codegen::generate(&program, base_dir, input_path, &source, &options) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };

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
    // Compile every C++ backend in stdlib/ and link them.
    let mut cpp_objs: Vec<PathBuf> = Vec::new();
    for (i, cpp) in find_stdlib_cpp().into_iter().enumerate() {
        let obj = std::env::temp_dir().join(format!("cyz_cpp_{}.o", i));
        let status = Command::new("c++")
            .args(["-c", "-O2", "-fPIC", "-std=c++17"])
            .arg(&cpp)
            .arg("-o")
            .arg(&obj)
            .status();
        if status.map(|s| s.success()).unwrap_or(false) {
            cpp_objs.push(obj);
        }
    }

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
        for obj in &cpp_objs { args.push(obj.to_string_lossy().to_string()); }
        args.push("-lm".to_string());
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
        for obj in &cpp_objs { args.push(obj.to_string_lossy().to_string()); }
        args.push("-lm".to_string());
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

fn extract_dependency_path(value: &str) -> Option<String> {
    if let Some(pos) = value.find("path") {
        let rest = &value[pos + 4..];
        let rest = rest.trim_start_matches(|c: char| c == '=' || c.is_whitespace());
        if let Some(quote) = rest.chars().next() {
            if quote == '"' || quote == '\'' {
                let end = rest[1..].find(quote)?;
                return Some(rest[1..1 + end].to_string());
            }
        }
    }
    let trimmed = value.trim().trim_matches('"').trim_matches('\'');
    if !trimmed.is_empty() && !trimmed.contains('=') {
        return Some(trimmed.to_string());
    }
    None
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
                    name = value.trim_matches('"').trim_matches('\'').to_string();
                } else if key == "entry" {
                    entry = Some(value.trim_matches('"').trim_matches('\'').to_string());
                }
            }
            "dependencies" => {
                let Some(dep) = extract_dependency_path(value) else {
                    return Err(messages::cli_dependency_invalid(key));
                };
                let dep_path = {
                    let p = PathBuf::from(&dep);
                    if p.is_absolute() { p } else { dir.join(p) }
                };
                if !dep_path.exists() {
                    return Err(messages::cli_failed_read(&dep_path.display().to_string(), "path does not exist"));
                }
                let include = if dep_path.join("src").exists() { dep_path.join("src") } else { dep_path };
                deps.push(include);
            }
            _ => {}
        }
    }
    let entry = entry.ok_or_else(messages::cli_manifest_no_entry)?;
    Ok(Manifest { name, entry, deps, dir })
}

fn project_command(command: &str, args: &[String]) -> ! {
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

    let compile_args = CompileArgs {
        input: Some(entry_str.clone()),
        output: Some(output_str.clone()),
        output_explicit: true,
        emit_c,
        compile_only: false,
        shared: false,
        cc,
        include_dirs,
        debug,
    };
    compile(compile_args);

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

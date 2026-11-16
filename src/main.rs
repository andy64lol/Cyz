mod lexer;
mod parser;
mod ast;
mod codegen;
mod diagnostics;
mod sema;
mod messages;

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("{}", messages::cli_usage());
        eprintln!("{}", messages::cli_opt_o());
        eprintln!("{}", messages::cli_opt_c());
        eprintln!("{}", messages::cli_opt_shared());
        eprintln!("{}", messages::cli_opt_emit_c());
        std::process::exit(1);
    }

    let input_path = &args[1];
    let mut output: Option<String> = None;
    let mut emit_c = false;
    let mut compile_only = false;
    let mut shared = false;

    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                if i < args.len() { output = Some(args[i].clone()); }
            }
            "--emit-c" => emit_c = true,
            "-c" => compile_only = true,
            "-shared" => shared = true,
            _ => {
                eprintln!("{}", messages::cli_unknown_option(&args[i]));
                std::process::exit(1);
            }
        }
        i += 1;
    }

    let input_stem = Path::new(input_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("out");

    let output = output.unwrap_or_else(|| {
        if compile_only { format!("{}.o", input_stem) }
        else if shared { format!("lib{}.so", input_stem) }
        else { "a.out".to_string() }
    });

    let source = match fs::read_to_string(input_path) {
        Ok(s) => s,
        Err(e) => { eprintln!("{}", messages::cli_failed_read(input_path, e)); std::process::exit(1); }
    };

    let tokens = match lexer::lex(&source) {
        Ok(t) => t,
        Err((msg, span)) => {
            eprintln!("{}", diagnostics::render_error(input_path, &source, span, &msg, None));
            std::process::exit(1);
        }
    };

    let program = match parser::parse(&tokens) {
        Ok(p) => p,
        Err(e) => {
            // parser currently returns String; try to attach EOF span if no better info
            let span = tokens.last().map(|t| t.span);
            eprintln!("{}", diagnostics::render_error(input_path, &source, span, &e, None));
            std::process::exit(1);
        }
    };

    if let Err(e) = sema::analyze(&program, input_path, &source) {
        eprintln!("{}", e);
        std::process::exit(1);
    }

    let base_dir = Path::new(input_path).parent().unwrap_or(Path::new("."));
    let c_code = match codegen::generate(&program, base_dir, input_path, &source) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };

    let c_path = format!("{}.c", output);
    if let Err(e) = fs::write(&c_path, &c_code) {
        eprintln!("{}", messages::cli_failed_write(&c_path, e));
        std::process::exit(1);
    }
    if emit_c {
        println!("{}", messages::cli_wrote(&c_path));
        return;
    }

    let mut cmd = Command::new("cc");
    if compile_only {
        cmd.args(["-c", &c_path, "-o", &output]);
    } else if shared {
        cmd.args(["-shared", "-fPIC", &c_path, "-o", &output]);
    } else {
        cmd.args(["-O2", &c_path, "-o", &output]);
    }

    let status = match cmd.status() {
        Ok(s) => s,
        Err(e) => { eprintln!("{}", messages::cli_failed_run_cc(e)); std::process::exit(1); }
    };
    if !status.success() {
        std::process::exit(1);
    }

    let _ = fs::remove_file(&c_path);
    println!("{}", messages::cli_wrote(&output));
}

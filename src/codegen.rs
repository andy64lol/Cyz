use crate::ast::*;
use crate::diagnostics;
use crate::{lexer, messages, parser};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub struct Options {
    pub include_dirs: Vec<PathBuf>,
    pub debug: bool,
}

pub fn generate(
    program: &Program,
    base_dir: &Path,
    filename: &str,
    source: &str,
    options: &Options,
) -> Result<String, String> {
    let mut cg = Codegen::new(base_dir.to_path_buf(), filename.to_string(), source.to_string(), options);
    let main_canon = fs::canonicalize(filename).unwrap_or_else(|_| PathBuf::from(filename));
    cg.include_stack.push(main_canon);
    cg.collect_program(program, base_dir)?;
    cg.emit()
}

struct Codegen {
    base_dir: PathBuf,
    include_dirs: Vec<PathBuf>,
    filename: String,
    source: String,
    debug: bool,
    included: HashSet<PathBuf>,
    include_stack: Vec<PathBuf>,
    module_paths: HashMap<String, PathBuf>,
    functions: Vec<Function>,
    globals: Vec<VarDecl>,
    global_names: HashSet<String>,
    /// Globals declared inside statements are initialised where declared.
    global_stmt_names: HashSet<String>,
    /// Initializers for file-scope globals that are not constant expressions.
    global_inits: Vec<Stmt>,
    exports: HashSet<String>,
    top_stmts_as_main: Vec<Stmt>,
    scopes: Vec<HashMap<String, Type>>,
    func_ret: HashMap<String, Type>,
    func_params: HashMap<String, Vec<Type>>,
}

impl Codegen {
    fn new(base_dir: PathBuf, filename: String, source: String, options: &Options) -> Self {
        Self {
            base_dir,
            include_dirs: options.include_dirs.clone(),
            filename,
            source,
            debug: options.debug,
            included: HashSet::new(),
            include_stack: Vec::new(),
            module_paths: HashMap::new(),
            functions: Vec::new(),
            globals: Vec::new(),
            global_names: HashSet::new(),
            global_stmt_names: HashSet::new(),
            global_inits: Vec::new(),
            exports: HashSet::new(),
            top_stmts_as_main: Vec::new(),
            scopes: vec![HashMap::new()],
            func_ret: HashMap::new(),
            func_params: HashMap::new(),
        }
    }

    fn register_function(&mut self, f: &Function) {
        self.func_ret.insert(f.name.clone(), f.ret_type.clone());
        self.func_params.insert(f.name.clone(), f.params.iter().map(|p| p.0.clone()).collect());
    }

    fn add_global(&mut self, v: &VarDecl, from_stmt: bool) {
        if self.global_names.contains(&v.name) {
            return;
        }
        self.global_names.insert(v.name.clone());
        self.scopes[0].insert(v.name.clone(), v.ty.clone());
        let mut stored = v.clone();
        if from_stmt {
            // Initialisation is emitted at the original statement position.
            self.global_stmt_names.insert(v.name.clone());
            stored.init = None;
        } else if let Some(init) = &v.init {
            if !is_const_init(init) {
                let assign = Expr::new(
                    ExprKind::Assign(
                        Box::new(Expr::new(ExprKind::Ident(v.name.clone()), v.span)),
                        Box::new(init.clone()),
                    ),
                    v.span,
                );
                self.global_inits.push(Stmt::Expr(assign));
                stored.init = None;
            }
        }
        self.globals.push(stored);
    }

    fn collect_stmt_globals(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            match s {
                Stmt::VarDecl(v) if v.is_global => self.add_global(v, true),
                Stmt::If { then_body, else_body, .. } => {
                    self.collect_stmt_globals(then_body);
                    if let Some(eb) = else_body {
                        self.collect_stmt_globals(eb);
                    }
                }
                Stmt::For { init, body, .. } => {
                    if let Some(init) = init {
                        self.collect_stmt_globals(std::slice::from_ref(init.as_ref()));
                    }
                    self.collect_stmt_globals(body);
                }
                Stmt::Block(b, _) => self.collect_stmt_globals(b),
                _ => {}
            }
        }
    }

    fn collect_program(&mut self, program: &Program, dir: &Path) -> Result<(), String> {
        for item in &program.items {
            match item {
                Item::Include(name, span) => self.handle_include(name, dir, *span)?,
                Item::Function(f) => {
                    self.collect_stmt_globals(&f.body);
                    self.register_function(f);
                    self.functions.push(f.clone());
                }
                Item::GlobalVar(v) => self.add_global(v, false),
                Item::Export(name, _) => {
                    self.exports.insert(name.clone());
                }
                Item::VarDecl(v) => {
                    if v.is_global {
                        self.add_global(v, false);
                    } else {
                        self.scopes[0].insert(v.name.clone(), v.ty.clone());
                        self.top_stmts_as_main.push(Stmt::VarDecl(v.clone()));
                    }
                }
                Item::Stmt(s) => {
                    self.collect_stmt_globals(std::slice::from_ref(s));
                    self.top_stmts_as_main.push(s.clone());
                }
            }
        }
        Ok(())
    }

    fn resolve_include_path(&self, name: &str, dir: &Path) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        let mut push = |p: PathBuf| {
            if !candidates.iter().any(|x| x == &p) {
                candidates.push(p);
            }
        };
        push(dir.join(name));
        push(self.base_dir.join(name));
        for inc in &self.include_dirs {
            push(inc.join(name));
        }
        push(self.base_dir.join("stdlib").join(name));
        if let Ok(cwd) = std::env::current_dir() {
            push(cwd.join("stdlib").join(name));
            push(cwd.join(name));
        }
        if let Ok(exe) = std::env::current_exe() {
            let mut cur = exe.parent().map(|p| p.to_path_buf());
            for _ in 0..4 {
                let Some(d) = cur else { break; };
                push(d.join("stdlib").join(name));
                push(d.join(name));
                cur = d.parent().map(|p| p.to_path_buf());
            }
        }
        if Path::new(name).extension().is_none() {
            let name_cyz = format!("{}.cyz", name);
            push(dir.join(&name_cyz));
            push(self.base_dir.join(&name_cyz));
            for inc in &self.include_dirs {
                push(inc.join(&name_cyz));
            }
            push(self.base_dir.join("stdlib").join(&name_cyz));
            if let Ok(cwd) = std::env::current_dir() {
                push(cwd.join("stdlib").join(&name_cyz));
                push(cwd.join(&name_cyz));
            }
            if let Ok(exe) = std::env::current_exe() {
                let mut cur = exe.parent().map(|p| p.to_path_buf());
                for _ in 0..4 {
                    let Some(d) = cur else { break; };
                    push(d.join("stdlib").join(&name_cyz));
                    push(d.join(&name_cyz));
                    cur = d.parent().map(|p| p.to_path_buf());
                }
            }
        }
        candidates.into_iter().find(|p| p.exists())
    }

    fn handle_include(&mut self, name: &str, dir: &Path, _span: diagnostics::Span) -> Result<(), String> {
        let Some(path) = self.resolve_include_path(name, dir) else {
            return Err(messages::codegen_could_not_find_include(name));
        };
        let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if let Some(pos) = self.include_stack.iter().position(|p| p == &canon) {
            let mut chain: Vec<String> = self.include_stack[pos..].iter().map(|p| p.display().to_string()).collect();
            chain.push(canon.display().to_string());
            return Err(messages::codegen_include_cycle(&chain.join(" -> ")));
        }
        if self.included.contains(&canon) {
            return Ok(());
        }

        let src = fs::read_to_string(&path).map_err(|e| messages::codegen_failed_read(name, e))?;
        let filename_str = path.to_string_lossy().to_string();
        let toks = lexer::lex(&src).map_err(|(msg, span)| diagnostics::render_error(&filename_str, &src, span, &msg, None))?;
        let prog = parser::parse(&toks).map_err(|e| {
            let span = toks.last().map(|t| t.span);
            diagnostics::render_error(&filename_str, &src, span, &e, None)
        })?;

        let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name).to_string();
        if let Some(prev) = self.module_paths.get(&stem) {
            if prev != &canon {
                return Err(messages::codegen_module_name_collision(&stem, &canon.display().to_string()));
            }
        } else {
            self.module_paths.insert(stem.clone(), canon.clone());
        }
        self.included.insert(canon.clone());

        let subdir = path.parent().unwrap_or(dir).to_path_buf();
        let mut items = prog.items.clone();

        // Every function in an included module is namespaced by the module
        // stem. Exported names are also visible as `module.name`; private
        // helpers stay private to the module.
        let mut func_names: HashMap<String, String> = HashMap::new();
        let mut exports: HashSet<String> = HashSet::new();
        for it in &items {
            if let Item::Export(n, _) = it {
                exports.insert(n.clone());
            }
            if let Item::Function(f) = it {
                func_names.insert(f.name.clone(), format!("{}_{}", stem, f.name));
            }
        }
        for it in &mut items {
            match it {
                Item::Function(f) => {
                    let orig = f.name.clone();
                    let new_name = format!("{}_{}", stem, orig);
                    f.name = new_name.clone();
                    rewrite_stmts(&mut f.body, &func_names);
                    self.register_function(f);
                    if exports.contains(&orig) {
                        self.func_ret.insert(format!("{}.{}", stem, orig), f.ret_type.clone());
                        self.func_params.insert(format!("{}.{}", stem, orig), f.params.iter().map(|p| p.0.clone()).collect());
                    }
                }
                Item::GlobalVar(v) => rewrite_expr_opt(&mut v.init, &func_names),
                Item::VarDecl(v) => rewrite_expr_opt(&mut v.init, &func_names),
                Item::Stmt(s) => rewrite_stmt(s, &func_names),
                _ => {}
            }
        }

        self.include_stack.push(canon);
        let result = self.collect_program(&Program { items }, &subdir);
        self.include_stack.pop();
        result
    }

    fn emit(&mut self) -> Result<String, String> {
        let mut out = String::new();
        out.push_str("#include <stdio.h>\n#include <stdlib.h>\n#include <stdint.h>\n#include <stdbool.h>\n#include <string.h>\n#include <math.h>\n#include <stdarg.h>\n\n");

        out.push_str(RUNTIME_PRELUDE);
        out.push_str(&format!(
            "static void cyz_bounds_fail(void) {{ fputs(\"{}\", stderr); fputc('\\n', stderr); exit(1); }}\n",
            escape_c(messages::runtime_bounds_error())
        ));
        out.push_str(RUNTIME_ARRAYS);
        out.push('\n');

        if self.debug {
            let (line, _) = diagnostics::line_col(&self.source, 0);
            out.push_str(&format!("#line {} \"{}\"\n", line, escape_c(&self.filename)));
        }

        for f in &self.functions.clone() {
            out.push_str(&format!("{} {}(", c_type(&f.ret_type), f.name));
            for (i, (ty, nm, _)) in f.params.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&format!("{} {}", c_type(ty), nm));
            }
            out.push_str(");\n");
        }
        out.push('\n');

        for g in &self.globals.clone() {
            let cty = c_type(&g.ty);
            if let Some(init) = &g.init {
                out.push_str(&format!("{} {} = {};\n", cty, g.name, self.emit_expr(init)?));
            } else {
                out.push_str(&format!("{} {};\n", cty, g.name));
            }
        }
        if !self.globals.is_empty() {
            out.push('\n');
        }

        let has_main = self.functions.iter().any(|f| f.name == "main");
        for f in &self.functions.clone() {
            out.push_str(&self.emit_function(f)?);
            out.push('\n');
        }
        if !has_main {
            out.push_str("int main(void){\n");
            self.scopes.push(HashMap::new());
            if self.debug {
                out.push_str(&format!("#line 1 \"{}\"\n", escape_c(&self.filename)));
            }
            for s in &self.global_inits.clone() {
                out.push_str(&self.emit_stmt(s, 1)?);
            }
            for s in &self.top_stmts_as_main.clone() {
                out.push_str(&self.emit_stmt(s, 1)?);
            }
            self.scopes.pop();
            out.push_str("  return 0;\n}\n");
        }
        Ok(out)
    }

    fn emit_function(&mut self, f: &Function) -> Result<String, String> {
        let mut s = String::new();
        if self.debug {
            let (line, _) = diagnostics::line_col(&self.source, f.span.start);
            s.push_str(&format!("#line {} \"{}\"\n", line, escape_c(&self.filename)));
        }
        s.push_str(&format!("{} {}(", c_type(&f.ret_type), f.name));
        if f.params.is_empty() && f.name == "main" {
            s.push_str("void");
        } else {
            for (i, (ty, nm, _)) in f.params.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                s.push_str(&format!("{} {}", c_type(ty), nm));
            }
        }
        s.push_str("){\n");
        self.scopes.push(HashMap::new());
        for (ty, nm, _) in &f.params {
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(nm.clone(), ty.clone());
            }
        }
        if f.name == "main" {
            for init in &self.global_inits.clone() {
                s.push_str(&self.emit_stmt(init, 1)?);
            }
        }
        for st in &f.body {
            s.push_str(&self.emit_stmt(st, 1)?);
        }
        self.scopes.pop();
        s.push_str("}\n");
        Ok(s)
    }

    fn emit_stmt(&mut self, st: &Stmt, indent: usize) -> Result<String, String> {
        let pad = "  ".repeat(indent);
        Ok(match st {
            Stmt::VarDecl(v) => {
                if v.is_global {
                    if self.global_stmt_names.contains(&v.name) {
                        if let Some(init) = &v.init {
                            format!("{}{} = {};\n", pad, v.name, self.emit_expr(init)?)
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    }
                } else {
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.insert(v.name.clone(), v.ty.clone());
                    }
                    let cty = c_type(&v.ty);
                    let qual = if v.is_const { "const " } else { "" };
                    if let Some(init) = &v.init {
                        format!("{}{}{} {} = {};\n", pad, qual, cty, v.name, self.emit_expr(init)?)
                    } else {
                        format!("{}{}{} {};\n", pad, qual, cty, v.name)
                    }
                }
            }
            Stmt::Expr(e) => format!("{}{};\n", pad, self.emit_expr(e)?),
            Stmt::Return(Some(e), _) => format!("{}return {};\n", pad, self.emit_expr(e)?),
            Stmt::Return(None, _) => format!("{}return;\n", pad),
            Stmt::If { cond, then_body, else_body, .. } => {
                let mut s = format!("{}if ({}) {{\n", pad, self.emit_expr(cond)?);
                self.scopes.push(HashMap::new());
                for st in then_body {
                    s.push_str(&self.emit_stmt(st, indent + 1)?);
                }
                self.scopes.pop();
                if let Some(eb) = else_body {
                    s.push_str(&format!("{}}} else {{\n", pad));
                    self.scopes.push(HashMap::new());
                    for st in eb {
                        s.push_str(&self.emit_stmt(st, indent + 1)?);
                    }
                    self.scopes.pop();
                }
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::For { init, cond, post, body, .. } => {
                let init_s = match init {
                    None => String::new(),
                    Some(b) => match &**b {
                        Stmt::VarDecl(v) => {
                            if let Some(scope) = self.scopes.last_mut() {
                                scope.insert(v.name.clone(), v.ty.clone());
                            }
                            if let Some(ini) = &v.init {
                                format!("{} {} = {}", c_type(&v.ty), v.name, self.emit_expr(ini)?)
                            } else {
                                format!("{} {}", c_type(&v.ty), v.name)
                            }
                        }
                        Stmt::Expr(e) => {
                            if let ExprKind::Assign(l, r) = &e.kind {
                                if let ExprKind::Ident(name) = &l.kind {
                                    if self.lookup(name).is_none() {
                                        if let Some(scope) = self.scopes.last_mut() {
                                            scope.insert(name.clone(), Type::Int32);
                                        }
                                        format!("int32_t {} = {}", name, self.emit_expr(r)?)
                                    } else {
                                        self.emit_expr(e)?
                                    }
                                } else {
                                    self.emit_expr(e)?
                                }
                            } else {
                                self.emit_expr(e)?
                            }
                        }
                        _ => String::new(),
                    },
                };
                let cond_s = match cond {
                    Some(e) => self.emit_expr(e)?,
                    None => "1".into(),
                };
                let post_s = match post {
                    Some(e) => self.emit_expr(e)?,
                    None => String::new(),
                };
                let mut s = format!("{}for ({}; {}; {}) {{\n", pad, init_s, cond_s, post_s);
                self.scopes.push(HashMap::new());
                for st in body {
                    s.push_str(&self.emit_stmt(st, indent + 1)?);
                }
                self.scopes.pop();
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::Block(stmts, _) => {
                let mut s = format!("{}{{\n", pad);
                self.scopes.push(HashMap::new());
                for st in stmts {
                    s.push_str(&self.emit_stmt(st, indent + 1)?);
                }
                self.scopes.pop();
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::PtrDecl { ty, name, target, .. } => {
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), Type::Ptr(Box::new(ty.clone())));
                }
                let tgt = self.emit_lvalue_addr(target)?;
                format!("{}{}* {} = {};\n", pad, c_type(ty), name, tgt)
            }
            Stmt::Unptr { name, .. } => format!("{}{} = NULL;\n", pad, name),
            Stmt::RefDecl { ty, name, target, .. } => {
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), Type::Ref(Box::new(ty.clone())));
                }
                let tgt = self.emit_lvalue_addr(target)?;
                format!("{}{}* {} = {};\n", pad, c_type(ty), name, tgt)
            }
            Stmt::Unref { name, .. } => format!("{}{} = NULL;\n", pad, name),
        })
    }

    fn emit_lvalue_addr(&self, e: &Expr) -> Result<String, String> {
        match &e.kind {
            ExprKind::Ident(name) => Ok(format!("&{}", name)),
            _ => Ok(format!("&({})", self.emit_expr(e)?)),
        }
    }

    fn lookup(&self, name: &str) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(t.clone());
            }
        }
        None
    }

    fn emit_expr(&self, e: &Expr) -> Result<String, String> {
        Ok(match &e.kind {
            ExprKind::Int(v) => v.to_string(),
            ExprKind::Float(v) => {
                let mut s = v.to_string();
                if !s.contains('.') && !s.contains('e') {
                    s.push_str(".0");
                }
                s
            }
            ExprKind::Bool(b) => {
                if *b {
                    "true".into()
                } else {
                    "false".into()
                }
            }
            ExprKind::Str(s) => format!("\"{}\"", escape_c(s)),
            ExprKind::Char(c) => format!("'{}'", escape_c_char(*c)),
            ExprKind::Ident(name) => match self.lookup(name) {
                // Pointers and references are transparent alias handles when
                // read as values: reading them yields the target value.
                Some(Type::Ref(_)) | Some(Type::Ptr(_)) => format!("(*{})", name),
                _ => name.clone(),
            },
            ExprKind::Array(elems) => {
                let parts: Result<Vec<_>, _> = elems.iter().map(|e| self.emit_expr(e)).collect();
                let elem_ty = elems.first().and_then(|e| self.infer_expr_type(e)).unwrap_or(Type::Int32);
                let cty = c_type(&elem_ty);
                let vals = if elems.is_empty() {
                    format!("({}[]){{0}}", cty)
                } else {
                    format!("({}[]){{{}}}", cty, parts?.join(", "))
                };
                format!("cyz_make_array({}, {}, sizeof({}), {})", vals, elems.len(), cty, c_kind(&elem_ty))
            }
            ExprKind::Index(a, i) => self.emit_index(a, i)?,
            ExprKind::Member(obj, field) => {
                if field == "len" && matches!(self.infer_expr_type(obj), Some(Type::Array(_))) {
                    return Ok(format!("({}).len", self.emit_expr(obj)?));
                }
                if let ExprKind::Ident(m) = &obj.kind {
                    return Ok(format!("{}_{}", m, field));
                }
                format!("{}.{}", self.emit_expr(obj)?, field)
            }
            ExprKind::Call(callee, args) => self.emit_call(callee, args)?,
            ExprKind::Binary(l, op, r) => {
                if let Some(v) = fold_int_binary(l, op, r) {
                    return Ok(v.to_string());
                }
                let o = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Mod => "%",
                    BinOp::Eq => "==",
                    BinOp::Ne => "!=",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                };
                format!("({} {} {})", self.emit_expr(l)?, o, self.emit_expr(r)?)
            }
            ExprKind::Unary(op, inner) => {
                if let Some(v) = fold_int_unary(op, inner) {
                    return Ok(v.to_string());
                }
                let o = match op {
                    UnOp::Neg => "-",
                    UnOp::Not => "!",
                };
                format!("({}{})", o, self.emit_expr(inner)?)
            }
            ExprKind::Assign(l, r) => {
                let lhs = self.emit_assign_lhs(l)?;
                format!("({} = {})", lhs, self.emit_expr(r)?)
            }
            ExprKind::Cast(e, ty) => format!("(({}){})", c_type(ty), self.emit_expr(e)?),
            ExprKind::InterpolatedString(parts) => {
                let mut fmt = String::new();
                let mut cargs: Vec<String> = Vec::new();
                for p in parts {
                    match p {
                        InterpPart::Lit(s) => fmt.push_str(&escape_c_fmt(s)),
                        InterpPart::Positional => {}
                        InterpPart::Expr(e) => {
                            let (spec, expr_s) = self.format_for_expr(e)?;
                            fmt.push_str(&spec);
                            cargs.push(expr_s);
                        }
                    }
                }
                if cargs.is_empty() {
                    format!("\"{}\"", fmt)
                } else {
                    format!("cyz_format(\"{}\", {})", fmt, cargs.join(", "))
                }
            }
            ExprKind::Group(e) => format!("({})", self.emit_expr(e)?),
        })
    }

    fn emit_index(&self, base: &Expr, idx: &Expr) -> Result<String, String> {
        let idx_s = self.emit_expr(idx)?;
        match self.infer_expr_type(base) {
            Some(Type::Array(inner)) => {
                let base_s = self.emit_expr(base)?;
                Ok(format!("(*(({}*)cyz_index({}, (int64_t)({}))))", c_type(&inner), base_s, idx_s))
            }
            _ => Ok(format!("{}[{}]", self.emit_expr(base)?, idx_s)),
        }
    }

    fn emit_assign_lhs(&self, e: &Expr) -> Result<String, String> {
        match &e.kind {
            ExprKind::Ident(name) => match self.lookup(name) {
                Some(Type::Ref(_)) | Some(Type::Ptr(_)) => Ok(format!("(*{})", name)),
                _ => Ok(name.clone()),
            },
            ExprKind::Index(a, i) => self.emit_index(a, i),
            _ => self.emit_expr(e),
        }
    }

    fn emit_args(&self, args: &[Expr], params: Option<&Vec<Type>>) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for (i, a) in args.iter().enumerate() {
            if let Some(ps) = params {
                if let Some(p) = ps.get(i) {
                    if matches!(p, Type::Ptr(_) | Type::Ref(_)) {
                        if let ExprKind::Ident(n) = &a.kind {
                            if self.lookup(n).map(|t| t == *p).unwrap_or(false) {
                                out.push(n.clone());
                                continue;
                            }
                        }
                    }
                }
            }
            out.push(self.emit_expr(a)?);
        }
        Ok(out)
    }

    fn emit_call(&self, callee: &Expr, args: &[Expr]) -> Result<String, String> {
        if let ExprKind::Member(obj, method) = &callee.kind {
            if let ExprKind::Ident(m) = &obj.kind {
                if m == "io" && method == "printf" {
                    return self.emit_printf(args);
                }
                if m == "io" && method == "input" {
                    return Ok("cyz_input()".into());
                }
                let fname = format!("{}_{}", m, method);
                let params = self.func_params.get(&format!("{}.{}", m, method));
                let a = self.emit_args(args, params)?;
                return Ok(format!("{}({})", fname, a.join(", ")));
            }
        }
        if let ExprKind::Ident(name) = &callee.kind {
            let params = self.func_params.get(name);
            let a = self.emit_args(args, params)?;
            return Ok(format!("{}({})", name, a.join(", ")));
        }
        let c = self.emit_expr(callee)?;
        let a: Result<Vec<_>, _> = args.iter().map(|e| self.emit_expr(e)).collect();
        Ok(format!("{}({})", c, a?.join(", ")))
    }

    fn emit_printf(&self, args: &[Expr]) -> Result<String, String> {
        if args.is_empty() {
            return Ok("printf(\"\")".into());
        }
        if let ExprKind::InterpolatedString(parts) = &args[0].kind {
            let mut fmt = String::new();
            let mut cargs: Vec<String> = Vec::new();
            let mut pos_i = 1usize;
            for p in parts {
                match p {
                    InterpPart::Lit(s) => fmt.push_str(&escape_c_fmt(s)),
                    InterpPart::Positional => {
                        if pos_i < args.len() {
                            let (spec, expr_s) = self.format_for_expr(&args[pos_i])?;
                            fmt.push_str(&spec);
                            cargs.push(expr_s);
                            pos_i += 1;
                        } else {
                            fmt.push_str("{}");
                        }
                    }
                    InterpPart::Expr(e) => {
                        let (spec, expr_s) = self.format_for_expr(e)?;
                        fmt.push_str(&spec);
                        cargs.push(expr_s);
                    }
                }
            }
            if cargs.is_empty() {
                return Ok(format!("printf(\"{}\")", fmt));
            }
            return Ok(format!("printf(\"{}\", {})", fmt, cargs.join(", ")));
        }
        if let ExprKind::Str(fmt_s) = &args[0].kind {
            if fmt_s.contains("{}") && args.len() > 1 {
                let mut out_fmt = String::new();
                let mut arg_i = 1;
                let mut chars = fmt_s.chars().peekable();
                let mut cargs = Vec::new();
                while let Some(c) = chars.next() {
                    if c == '{' && chars.peek() == Some(&'}') {
                        chars.next();
                        if arg_i < args.len() {
                            let (spec, expr_s) = self.format_for_expr(&args[arg_i])?;
                            out_fmt.push_str(&spec);
                            cargs.push(expr_s);
                            arg_i += 1;
                        } else {
                            out_fmt.push_str("{}");
                        }
                    } else {
                        out_fmt.push_str(&escape_c_fmt(&c.to_string()));
                    }
                }
                if cargs.is_empty() {
                    return Ok(format!("printf(\"{}\")", out_fmt));
                }
                return Ok(format!("printf(\"{}\", {})", out_fmt, cargs.join(", ")));
            }
            let mut call = format!("printf(\"{}\"", escape_c(fmt_s));
            for a in &args[1..] {
                call.push_str(&format!(", {}", self.emit_expr(a)?));
            }
            call.push(')');
            return Ok(call);
        }
        let a: Result<Vec<_>, _> = args.iter().map(|e| self.emit_expr(e)).collect();
        Ok(format!("printf({})", a?.join(", ")))
    }

    fn format_for_expr(&self, e: &Expr) -> Result<(String, String), String> {
        let expr_s = self.emit_expr(e)?;
        let ty = self.infer_expr_type(e);
        if matches!(ty, Some(Type::Bool)) {
            return Ok(("%s".to_string(), format!("({} ? \"true\" : \"false\")", expr_s)));
        }
        let spec = match ty.as_ref() {
            Some(Type::String) => "%s".to_string(),
            Some(Type::Array(_)) => {
                return Ok(("%s".to_string(), format!("cyz_array_to_string({})", expr_s)));
            }
            Some(Type::Char) => "%c".to_string(),
            Some(Type::Float32) | Some(Type::Float64) => "%f".to_string(),
            Some(Type::Int64) => {
                return Ok(("%lld".to_string(), format!("(long long)({})", expr_s)));
            }
            Some(Type::Uint64) => {
                return Ok(("%llu".to_string(), format!("(unsigned long long)({})", expr_s)));
            }
            Some(Type::Int128) => {
                return Ok(("%lld".to_string(), format!("(long long)({})", expr_s)));
            }
            Some(Type::Uint128) => {
                return Ok(("%llu".to_string(), format!("(unsigned long long)({})", expr_s)));
            }
            Some(Type::Uint8) | Some(Type::Uint16) | Some(Type::Uint32) => {
                return Ok(("%u".to_string(), format!("(unsigned int)({})", expr_s)));
            }
            Some(Type::Ptr(_)) | Some(Type::Ref(_)) => "%p".to_string(),
            _ => "%d".to_string(),
        };
        let expr_s = match ty.as_ref() {
            Some(Type::Int8) | Some(Type::Int16) | Some(Type::Int32) => format!("(int)({})", expr_s),
            _ => expr_s,
        };
        Ok((spec, expr_s))
    }

    fn infer_expr_type(&self, e: &Expr) -> Option<Type> {
        match &e.kind {
            ExprKind::Int(v) => Some(int_literal_type(*v)),
            ExprKind::Float(_) => Some(Type::Float64),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Str(_) | ExprKind::InterpolatedString(_) => Some(Type::String),
            ExprKind::Char(_) => Some(Type::Char),
            ExprKind::Ident(name) => self.lookup(name).map(|t| match t {
                Type::Ref(inner) | Type::Ptr(inner) => *inner,
                other => other,
            }),
            ExprKind::Array(elems) => {
                let inner = elems.first().and_then(|e| self.infer_expr_type(e)).unwrap_or(Type::Int32);
                Some(Type::Array(Box::new(inner)))
            }
            ExprKind::Index(base, _) => match self.infer_expr_type(base)? {
                Type::Array(inner) => Some(*inner),
                _ => None,
            },
            ExprKind::Cast(_, ty) => Some(ty.clone()),
            ExprKind::Call(callee, _) => {
                if let ExprKind::Member(o, m) = &callee.kind {
                    if let ExprKind::Ident(modn) = &o.kind {
                        if modn == "io" && m == "input" {
                            return Some(Type::String);
                        }
                        let k = format!("{}.{}", modn, m);
                        if let Some(t) = self.func_ret.get(&k) {
                            return Some(t.clone());
                        }
                        let k2 = format!("{}_{}", modn, m);
                        if let Some(t) = self.func_ret.get(&k2) {
                            return Some(t.clone());
                        }
                    }
                }
                if let ExprKind::Ident(n) = &callee.kind {
                    return self.func_ret.get(n.as_str()).cloned();
                }
                None
            }
            ExprKind::Member(obj, field) => {
                if field == "len" && matches!(self.infer_expr_type(obj), Some(Type::Array(_))) {
                    Some(Type::Int32)
                } else {
                    None
                }
            }
            ExprKind::Binary(l, op, _r) => match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::And | BinOp::Or => Some(Type::Bool),
                _ => self.infer_expr_type(l),
            },
            ExprKind::Unary(UnOp::Not, _) => Some(Type::Bool),
            ExprKind::Unary(UnOp::Neg, inner) => self.infer_expr_type(inner),
            ExprKind::Assign(l, _) => self.infer_expr_type(l),
            ExprKind::Group(inner) => self.infer_expr_type(inner),
        }
    }
}

fn is_const_init(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Char(_) => true,
        ExprKind::Unary(UnOp::Neg, inner) => is_const_init(inner),
        ExprKind::Group(inner) => is_const_init(inner),
        ExprKind::Cast(inner, _) => is_const_init(inner),
        _ => false,
    }
}

fn int_literal_type(v: i128) -> Type {
    if (i32::MIN as i128..=i32::MAX as i128).contains(&v) {
        Type::Int32
    } else if (i64::MIN as i128..=i64::MAX as i128).contains(&v) {
        Type::Int64
    } else {
        Type::Int128
    }
}

fn fold_int_binary(l: &Expr, op: &BinOp, r: &Expr) -> Option<i128> {
    let a = fold_int(l)?;
    let b = fold_int(r)?;
    match op {
        BinOp::Add => a.checked_add(b),
        BinOp::Sub => a.checked_sub(b),
        BinOp::Mul => a.checked_mul(b),
        BinOp::Div => {
            if b == 0 { None } else { a.checked_div(b) }
        }
        BinOp::Mod => {
            if b == 0 { None } else { a.checked_rem(b) }
        }
        _ => None,
    }
}

fn fold_int_unary(op: &UnOp, inner: &Expr) -> Option<i128> {
    match op {
        UnOp::Neg => fold_int(inner)?.checked_neg(),
        UnOp::Not => None,
    }
}

fn fold_int(e: &Expr) -> Option<i128> {
    match &e.kind {
        ExprKind::Int(v) => Some(*v),
        ExprKind::Group(inner) => fold_int(inner),
        ExprKind::Unary(UnOp::Neg, inner) => fold_int(inner)?.checked_neg(),
        ExprKind::Binary(l, op, r) => fold_int_binary(l, op, r),
        _ => None,
    }
}

/// Rewrite identifiers that refer to functions of an included module.
fn rewrite_stmts(stmts: &mut [Stmt], map: &HashMap<String, String>) {
    for s in stmts {
        rewrite_stmt(s, map);
    }
}

fn rewrite_stmt(st: &mut Stmt, map: &HashMap<String, String>) {
    match st {
        Stmt::VarDecl(v) => rewrite_expr_opt(&mut v.init, map),
        Stmt::Expr(e) => rewrite_expr(e, map),
        Stmt::Return(e, _) => {
            if let Some(e) = e {
                rewrite_expr(e, map);
            }
        }
        Stmt::If { cond, then_body, else_body, .. } => {
            rewrite_expr(cond, map);
            rewrite_stmts(then_body, map);
            if let Some(eb) = else_body {
                rewrite_stmts(eb, map);
            }
        }
        Stmt::For { init, cond, post, body, .. } => {
            if let Some(init) = init {
                rewrite_stmt(init, map);
            }
            if let Some(cond) = cond {
                rewrite_expr(cond, map);
            }
            if let Some(post) = post {
                rewrite_expr(post, map);
            }
            rewrite_stmts(body, map);
        }
        Stmt::Block(b, _) => rewrite_stmts(b, map),
        Stmt::PtrDecl { target, .. } | Stmt::Unptr { target, .. } | Stmt::RefDecl { target, .. } | Stmt::Unref { target, .. } => {
            rewrite_expr(target, map);
        }
    }
}

fn rewrite_expr_opt(e: &mut Option<Expr>, map: &HashMap<String, String>) {
    if let Some(e) = e {
        rewrite_expr(e, map);
    }
}

fn rewrite_expr(e: &mut Expr, map: &HashMap<String, String>) {
    match &mut e.kind {
        ExprKind::Ident(name) => {
            if let Some(new_name) = map.get(name) {
                *name = new_name.clone();
            }
        }
        ExprKind::Array(elems) => {
            for el in elems {
                rewrite_expr(el, map);
            }
        }
        ExprKind::Index(a, i) => {
            rewrite_expr(a, map);
            rewrite_expr(i, map);
        }
        ExprKind::Call(callee, args) => {
            rewrite_expr(callee, map);
            for a in args {
                rewrite_expr(a, map);
            }
        }
        ExprKind::Member(obj, _) => rewrite_expr(obj, map),
        ExprKind::Binary(l, _, r) => {
            rewrite_expr(l, map);
            rewrite_expr(r, map);
        }
        ExprKind::Unary(_, inner) => rewrite_expr(inner, map),
        ExprKind::Assign(l, r) => {
            rewrite_expr(l, map);
            rewrite_expr(r, map);
        }
        ExprKind::Cast(inner, _) => rewrite_expr(inner, map),
        ExprKind::InterpolatedString(parts) => {
            for p in parts {
                if let InterpPart::Expr(ex) = p {
                    rewrite_expr(ex, map);
                }
            }
        }
        ExprKind::Group(inner) => rewrite_expr(inner, map),
        _ => {}
    }
}

fn c_type(ty: &Type) -> String {
    match ty {
        Type::Int8 => "int8_t".into(),
        Type::Int16 => "int16_t".into(),
        Type::Int32 => "int32_t".into(),
        Type::Int64 => "int64_t".into(),
        Type::Int128 => "__int128".into(),
        Type::Uint8 => "uint8_t".into(),
        Type::Uint16 => "uint16_t".into(),
        Type::Uint32 => "uint32_t".into(),
        Type::Uint64 => "uint64_t".into(),
        Type::Uint128 => "unsigned __int128".into(),
        Type::Float32 => "float".into(),
        Type::Float64 => "double".into(),
        Type::Bool => "bool".into(),
        Type::String => "cyz_string".into(),
        Type::Char => "char".into(),
        Type::Void => "void".into(),
        Type::Array(_) => "cyz_array".into(),
        Type::Ptr(inner) => format!("{}*", c_type(inner)),
        Type::Ref(inner) => format!("{}*", c_type(inner)),
        Type::Named(n) => n.clone(),
    }
}

fn c_kind(ty: &Type) -> &'static str {
    match ty {
        Type::Int8 => "CYZ_I8",
        Type::Int16 => "CYZ_I16",
        Type::Int32 => "CYZ_I32",
        Type::Int64 => "CYZ_I64",
        Type::Int128 => "CYZ_I128",
        Type::Uint8 => "CYZ_U8",
        Type::Uint16 => "CYZ_U16",
        Type::Uint32 => "CYZ_U32",
        Type::Uint64 => "CYZ_U64",
        Type::Uint128 => "CYZ_U128",
        Type::Float32 => "CYZ_F32",
        Type::Float64 => "CYZ_F64",
        Type::Bool => "CYZ_BOOL",
        Type::Char => "CYZ_CHAR",
        Type::String => "CYZ_STRING",
        Type::Array(_) => "CYZ_ARRAY",
        Type::Ptr(_) | Type::Ref(_) => "CYZ_PTR",
        Type::Void | Type::Named(_) => "CYZ_PTR",
    }
}

fn escape_c(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            '\0' => o.push_str("\\0"),
            _ => o.push(c),
        }
    }
    o
}

fn escape_c_char(c: char) -> String {
    match c {
        '\\' => "\\\\".into(),
        '\'' => "\\'".into(),
        '\n' => "\\n".into(),
        '\t' => "\\t".into(),
        '\r' => "\\r".into(),
        '\0' => "\\0".into(),
        _ => c.to_string(),
    }
}

fn escape_c_fmt(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '%' => o.push_str("%%"),
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            _ => o.push(c),
        }
    }
    o
}

const RUNTIME_PRELUDE: &str = r#"typedef const char* cyz_string;

static char* cyz_input(void){static char buf[4096]; if(!fgets(buf,sizeof(buf),stdin)) buf[0]=0; size_t n=strlen(buf); if(n&&buf[n-1]=='\n') buf[n-1]=0; return strdup(buf);}
static char* cyz_format(const char* fmt, ...){va_list ap; va_start(ap, fmt); va_list ap2; va_copy(ap2, ap); int n = vsnprintf(NULL, 0, fmt, ap); va_end(ap); if(n < 0){va_end(ap2); char* e = (char*)malloc(1); e[0]=0; return e;} char* buf = (char*)malloc((size_t)n + 1); vsnprintf(buf, (size_t)n + 1, fmt, ap2); va_end(ap2); return buf;}
"#;

const RUNTIME_ARRAYS: &str = r#"typedef struct { void* data; size_t len; size_t elem_size; int32_t kind; } cyz_array;
enum { CYZ_I8=1, CYZ_I16=2, CYZ_I32=3, CYZ_I64=4, CYZ_I128=5, CYZ_U8=6, CYZ_U16=7, CYZ_U32=8, CYZ_U64=9, CYZ_U128=10, CYZ_F32=11, CYZ_F64=12, CYZ_BOOL=13, CYZ_CHAR=14, CYZ_STRING=15, CYZ_ARRAY=16, CYZ_PTR=17 };
static void* cyz_index(cyz_array a, int64_t i){ if(i < 0 || (uint64_t)i >= (uint64_t)a.len) cyz_bounds_fail(); return (char*)a.data + (size_t)i * a.elem_size; }
static cyz_array cyz_make_array(const void* vals, size_t n, size_t esz, int32_t kind){ cyz_array a; a.data = malloc(n ? n * esz : 1); if(!a.data){ fputs("out of memory\n", stderr); exit(1);} a.len = n; a.elem_size = esz; a.kind = kind; if(n && vals) memcpy(a.data, vals, n * esz); return a; }
static void cyz_str_append(char** buf, size_t* cap, size_t* len, const char* s){ size_t n = strlen(s); if(*len + n + 1 > *cap){ while(*len + n + 1 > *cap) *cap = *cap ? *cap * 2 : 64; *buf = (char*)realloc(*buf, *cap); if(!*buf) exit(1);} memcpy(*buf + *len, s, n); *len += n; (*buf)[*len] = 0; }
static char* cyz_array_to_string(cyz_array a){ char* buf = (char*)malloc(1); size_t cap = 1, len = 0; if(!buf) exit(1); buf[0] = 0; cyz_str_append(&buf, &cap, &len, "["); char tmp[128]; for(size_t i = 0; i < a.len; i++){ if(i) cyz_str_append(&buf, &cap, &len, ", "); void* p = (char*)a.data + i * a.elem_size; switch(a.kind){ case CYZ_I8: snprintf(tmp,sizeof(tmp),"%d",(int)*(int8_t*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_I16: snprintf(tmp,sizeof(tmp),"%d",(int)*(int16_t*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_I32: snprintf(tmp,sizeof(tmp),"%d",(int)*(int32_t*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_I64: snprintf(tmp,sizeof(tmp),"%lld",(long long)*(int64_t*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_I128: snprintf(tmp,sizeof(tmp),"%lld",(long long)*(__int128*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_U8: snprintf(tmp,sizeof(tmp),"%u",(unsigned)*(uint8_t*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_U16: snprintf(tmp,sizeof(tmp),"%u",(unsigned)*(uint16_t*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_U32: snprintf(tmp,sizeof(tmp),"%u",(unsigned)*(uint32_t*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_U64: snprintf(tmp,sizeof(tmp),"%llu",(unsigned long long)*(uint64_t*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_U128: snprintf(tmp,sizeof(tmp),"%llu",(unsigned long long)*(unsigned __int128*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_F32: snprintf(tmp,sizeof(tmp),"%g",(double)*(float*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_F64: snprintf(tmp,sizeof(tmp),"%g",*(double*)p); cyz_str_append(&buf,&cap,&len,tmp); break; case CYZ_BOOL: cyz_str_append(&buf,&cap,&len,*(bool*)p ? "true" : "false"); break; case CYZ_CHAR: { char s[2] = { *(char*)p, 0 }; cyz_str_append(&buf,&cap,&len,s); break; } case CYZ_STRING: { const char* s = *(const char**)p; cyz_str_append(&buf,&cap,&len,s ? s : "(null)"); break; } case CYZ_ARRAY: { char* s = cyz_array_to_string(*(cyz_array*)p); cyz_str_append(&buf,&cap,&len,s); free(s); break; } default: snprintf(tmp,sizeof(tmp),"%p",*(void**)p); cyz_str_append(&buf,&cap,&len,tmp); break; } } cyz_str_append(&buf, &cap, &len, "]"); return buf; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn int_expr(v: i128) -> Expr {
        Expr::new(ExprKind::Int(v), diagnostics::Span::default())
    }

    #[test]
    fn c_type_mapping() {
        assert_eq!(c_type(&Type::Int32), "int32_t");
        assert_eq!(c_type(&Type::String), "cyz_string");
        assert_eq!(c_type(&Type::Array(Box::new(Type::Int32))), "cyz_array");
        assert_eq!(c_type(&Type::Ptr(Box::new(Type::Int32))), "int32_t*");
    }

    #[test]
    fn integer_literal_types() {
        assert_eq!(int_literal_type(1), Type::Int32);
        assert_eq!(int_literal_type(i32::MAX as i128 + 1), Type::Int64);
        assert_eq!(int_literal_type(i64::MAX as i128 + 1), Type::Int128);
    }

    #[test]
    fn constant_folding_evaluates_integer_arithmetic() {
        let expr = Expr::new(
            ExprKind::Binary(
                Box::new(int_expr(2)),
                BinOp::Add,
                Box::new(Expr::new(
                    ExprKind::Binary(Box::new(int_expr(3)), BinOp::Mul, Box::new(int_expr(4))),
                    diagnostics::Span::default(),
                )),
            ),
            diagnostics::Span::default(),
        );
        assert_eq!(fold_int(&expr), Some(14));
    }

    #[test]
    fn format_specs_cover_scalar_types() {
        // Formatting is exercised end-to-end in tests/features.rs; this checks
        // the kind tags used by the runtime array printer.
        assert_eq!(c_kind(&Type::Int32), "CYZ_I32");
        assert_eq!(c_kind(&Type::String), "CYZ_STRING");
        assert_eq!(c_kind(&Type::Array(Box::new(Type::Int32))), "CYZ_ARRAY");
    }
}

use crate::ast::*;
use crate::{lexer, parser};
use crate::diagnostics;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub fn generate(program: &Program, base_dir: &Path, _filename: &str, _source: &str) -> Result<String, String> {
    let mut cg = Codegen::new(base_dir.to_path_buf());
    cg.collect_program(program, base_dir)?;
    cg.emit()
}

struct Codegen {
    base_dir: PathBuf,
    included: HashSet<String>,
    functions: Vec<Function>,
    globals: Vec<VarDecl>,
    exports: HashSet<String>,
    top_stmts_as_main: Vec<Stmt>,
    // type env rough: name -> Type (for codegen formatting)
    scopes: Vec<HashMap<String, Type>>,
    func_ret: HashMap<String, Type>,
    func_ret_array_len: HashMap<String, usize>,
}

impl Codegen {
    fn new(base_dir: PathBuf) -> Self {
        Self {
            base_dir, included: HashSet::new(), functions: Vec::new(), globals: Vec::new(),
            exports: HashSet::new(), top_stmts_as_main: Vec::new(),
            scopes: vec![HashMap::new()], func_ret: HashMap::new(), func_ret_array_len: HashMap::new(),
        }
    }

    fn collect_program(&mut self, program: &Program, dir: &Path) -> Result<(), String> {
        for item in &program.items {
            match item {
                Item::Include(name, _) => self.handle_include(name, dir)?,
                Item::Function(f) => {
                    self.func_ret.insert(f.name.clone(), f.ret_type.clone());
                    if let Some(len) = Self::find_return_array_len(&f.body) {
                        self.func_ret_array_len.insert(f.name.clone(), len);
                    }
                    self.functions.push(f.clone());
                }
                Item::GlobalVar(v) => { self.globals.push(v.clone()); self.scopes[0].insert(v.name.clone(), v.ty.clone()); }
                Item::Export(name, _) => { self.exports.insert(name.clone()); }
                Item::VarDecl(v) => {
                    // top-level non-global var: put into generated main wrapper if needed
                    if v.is_global { self.globals.push(v.clone()); self.scopes[0].insert(v.name.clone(), v.ty.clone()); }
                    else { self.top_stmts_as_main.push(Stmt::VarDecl(v.clone())); self.scopes[0].insert(v.name.clone(), v.ty.clone()); }
                }
                Item::Stmt(s) => { self.top_stmts_as_main.push(s.clone()); }
            }
        }
        Ok(())
    }

    fn resolve_include_path(&self, name: &str, dir: &Path) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        let mut push = |p: PathBuf| { if !candidates.iter().any(|x| x == &p) { candidates.push(p); } };
        // as written
        push(dir.join(name));
        push(self.base_dir.join(name));
        push(self.base_dir.join("stdlib").join(name));
        if let Ok(cwd) = std::env::current_dir() {
            push(cwd.join("stdlib").join(name));
            push(cwd.join(name));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                push(exe_dir.join("stdlib").join(name));
                push(exe_dir.join(name));
            }
        }
        // with .cyz if no extension
        if Path::new(name).extension().is_none() {
            let name_cyz = format!("{}.cyz", name);
            push(dir.join(&name_cyz));
            push(self.base_dir.join(&name_cyz));
            push(self.base_dir.join("stdlib").join(&name_cyz));
            if let Ok(cwd) = std::env::current_dir() {
                push(cwd.join("stdlib").join(&name_cyz));
                push(cwd.join(&name_cyz));
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(exe_dir) = exe.parent() {
                    push(exe_dir.join("stdlib").join(&name_cyz));
                    push(exe_dir.join(&name_cyz));
                }
            }
        }
        candidates.into_iter().find(|p| p.exists())
    }

    fn handle_include(&mut self, name: &str, dir: &Path) -> Result<(), String> {
        let key = format!("{}::{}", dir.display(), name);
        if self.included.contains(&key) { return Ok(()); }
        self.included.insert(key);
        let Some(path) = self.resolve_include_path(name, dir) else {
            return Err(crate::messages::codegen_could_not_find_include(name));
        };
        let src = fs::read_to_string(&path).map_err(|e| crate::messages::codegen_failed_read(name, e))?;
        let filename_str = path.to_string_lossy().to_string();
        let toks = lexer::lex(&src).map_err(|(msg, span)| diagnostics::render_error(&filename_str, &src, span, &msg, None))?;
        let prog = parser::parse(&toks).map_err(|e| {
            let span = toks.last().map(|t| t.span);
            diagnostics::render_error(&filename_str, &src, span, &e, None)
        })?;
        let subdir = path.parent().unwrap_or(dir);
        // collect but namespace exports? simplistic: prefix exported functions with module stem
        let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name).to_string();
        let mut sub_cg_items = prog.items.clone();
        // handle exports by renaming
        // first pass collect exports
        let mut sub_exports = HashSet::new();
        for it in &sub_cg_items { if let Item::Export(n, _) = it { sub_exports.insert(n.clone()); } }
        for it in &mut sub_cg_items {
            if let Item::Function(f) = it {
                if sub_exports.contains(&f.name) {
                    let orig = f.name.clone();
                    let new_name = format!("{}_{}", stem, orig);
                    f.name = new_name.clone();
                    self.func_ret.insert(format!("{}.{}", stem, orig), f.ret_type.clone());
                    if let Some(len) = Self::find_return_array_len(&f.body) {
                        self.func_ret_array_len.insert(format!("{}.{}", stem, orig), len);
                        self.func_ret_array_len.insert(new_name, len);
                    }
                }
            }
        }
        // also register module.var for globals?
        self.collect_program(&Program { items: sub_cg_items }, subdir)?;
        Ok(())
    }

    fn find_return_array_len(stmts: &[Stmt]) -> Option<usize> {
        for st in stmts {
            match st {
                Stmt::Return(Some(e), _) => { if let ExprKind::Array(elems) = &e.kind { return Some(elems.len()); } }
                Stmt::If { then_body, else_body, .. } => {
                    if let Some(l) = Self::find_return_array_len(then_body) { return Some(l); }
                    if let Some(eb) = else_body { if let Some(l) = Self::find_return_array_len(eb) { return Some(l); } }
                }
                Stmt::Block(b, _) => { if let Some(l) = Self::find_return_array_len(b) { return Some(l); } }
                _ => {}
            }
        }
        None
    }

    fn emit(&mut self) -> Result<String, String> {
        let mut out = String::new();
        out.push_str("#include <stdio.h>\n#include <stdlib.h>\n#include <stdint.h>\n#include <stdbool.h>\n#include <string.h>\n#include <math.h>\n#include <stdarg.h>\n\n");
        out.push_str("typedef const char* cyz_string;\n\n");
        // helpers
        out.push_str("static char* cyz_input(void){static char buf[4096]; if(!fgets(buf,sizeof(buf),stdin)) buf[0]=0; size_t n=strlen(buf); if(n&&buf[n-1]=='\\n') buf[n-1]=0; return strdup(buf);} \n");
        out.push_str("static char* cyz_format(const char* fmt, ...){va_list ap; va_start(ap, fmt); va_list ap2; va_copy(ap2, ap); int n = vsnprintf(NULL, 0, fmt, ap); va_end(ap); if(n < 0){va_end(ap2); char* e = (char*)malloc(1); e[0]=0; return e;} char* buf = (char*)malloc((size_t)n + 1); vsnprintf(buf, (size_t)n + 1, fmt, ap2); va_end(ap2); return buf;} \n");
        // forward decls
        for f in &self.functions.clone() {
            out.push_str(&format!("{} {}(", c_type(&f.ret_type), f.name));
            for (i,(ty,nm,_)) in f.params.iter().enumerate() {
                if i>0 { out.push_str(", "); }
                out.push_str(&format!("{} {}", c_type(ty), nm));
            }
            out.push_str(");\n");
        }
        out.push_str("\n");
        // globals
        for g in &self.globals.clone() {
            let cty = c_type(&g.ty);
            if let Some(init) = &g.init {
                out.push_str(&format!("{} {} = {};\n", cty, g.name, self.emit_expr(init)?));
            } else {
                out.push_str(&format!("{} {};\n", cty, g.name));
            }
        }
        if !self.globals.is_empty() { out.push_str("\n"); }
        // functions
        let has_main = self.functions.iter().any(|f| f.name == "main");
        for f in &self.functions.clone() {
            out.push_str(&self.emit_function(f)?);
            out.push_str("\n");
        }
        if !has_main {
            // synthesize main from top-level stmts
            out.push_str("int main(void){\n");
            self.scopes.push(HashMap::new());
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
        s.push_str(&format!("{} {}(", c_type(&f.ret_type), f.name));
        if f.params.is_empty() && f.name == "main" {
            s.push_str("void");
        } else {
            for (i,(ty,nm,_)) in f.params.iter().enumerate() {
                if i>0 { s.push_str(", "); }
                s.push_str(&format!("{} {}", c_type(ty), nm));
            }
        }
        s.push_str("){\n");
        self.scopes.push(HashMap::new());
        // register params
        for (ty,nm,_) in &f.params { if let Some(scope)=self.scopes.last_mut(){scope.insert(nm.clone(), ty.clone());} }
        for st in &f.body { s.push_str(&self.emit_stmt(st, 1)?); }
        self.scopes.pop();
        s.push_str("}\n");
        Ok(s)
    }

    fn emit_stmt(&mut self, st: &Stmt, indent: usize) -> Result<String, String> {
        let pad = "  ".repeat(indent);
        Ok(match st {
            Stmt::VarDecl(v) => {
                if let Some(scope)=self.scopes.last_mut(){ scope.insert(v.name.clone(), v.ty.clone()); }
                let cty = c_type(&v.ty);
                let qual = if v.is_const { "const " } else { "" };
                if let Some(init) = &v.init {
                    format!("{}{}{} {} = {};\n", pad, qual, cty, v.name, self.emit_expr(init)?)
                } else {
                    format!("{}{}{} {};\n", pad, qual, cty, v.name)
                }
            }
            Stmt::Expr(e) => format!("{}{};\n", pad, self.emit_expr(e)?),
            Stmt::Return(Some(e), _) if matches!(&e.kind, ExprKind::Array(_)) => {
                let ExprKind::Array(elems) = &e.kind else { unreachable!() };
                let parts: Result<Vec<_>,_> = elems.iter().map(|e| self.emit_expr(e)).collect();
                let elem_ty = elems.first().and_then(|e| self.infer_expr_type(e)).unwrap_or(Type::Int32);
                // Use static storage so returning pointer to array literal is safe
                static mut RET_COUNTER: usize = 0;
                let id = unsafe { let v = RET_COUNTER; RET_COUNTER += 1; v };
                let arr_name = format!("__cyz_retarr_{}", id);
                let cty = c_type(&elem_ty);
                // declare static array in this scope and return it
                format!("{}static {} {}[] = {{{}}};\n{}return {};\n", pad, cty, arr_name, parts?.join(", "), pad, arr_name)
            }
            Stmt::Return(Some(e), _) => format!("{}return {};\n", pad, self.emit_expr(e)?),
            Stmt::Return(None, _) => format!("{}return;\n", pad),
            Stmt::If { cond, then_body, else_body, .. } => {
                let mut s = format!("{}if ({}) {{\n", pad, self.emit_expr(cond)?);
                self.scopes.push(HashMap::new());
                for st in then_body { s.push_str(&self.emit_stmt(st, indent+1)?); }
                self.scopes.pop();
                if let Some(eb) = else_body {
                    s.push_str(&format!("{}}} else {{\n", pad));
                    self.scopes.push(HashMap::new());
                    for st in eb { s.push_str(&self.emit_stmt(st, indent+1)?); }
                    self.scopes.pop();
                }
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::For { init, cond, post, body, .. } => {
                // cyz for doesn't create scope per example comment, but init might declare; we'll handle simply
                let init_s = match init {
                    None => String::new(),
                    Some(b) => match &**b {
                        Stmt::VarDecl(v) => {
                            if let Some(scope)=self.scopes.last_mut(){ scope.insert(v.name.clone(), v.ty.clone()); }
                            if let Some(ini) = &v.init { format!("{} {} = {}", c_type(&v.ty), v.name, self.emit_expr(ini)?) } else { format!("{} {}", c_type(&v.ty), v.name) }
                        }
                        Stmt::Expr(e) => {
                            if let ExprKind::Assign(l, r) = &e.kind {
                                if let ExprKind::Ident(name) = &l.kind {
                                    if self.lookup(name).is_none() {
                                        if let Some(scope)=self.scopes.last_mut(){ scope.insert(name.clone(), Type::Int32); }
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
                    }
                };
                let cond_s = match cond { Some(e)=>self.emit_expr(e)?, None=>"1".into() };
                let post_s = match post { Some(e)=>self.emit_expr(e)?, None=>String::new() };
                let mut s = format!("{}for ({}; {}; {}) {{\n", pad, init_s, cond_s, post_s);
                for st in body { s.push_str(&self.emit_stmt(st, indent+1)?); }
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::Block(stmts, _) => {
                let mut s = format!("{}{{\n", pad);
                self.scopes.push(HashMap::new());
                for st in stmts { s.push_str(&self.emit_stmt(st, indent+1)?); }
                self.scopes.pop();
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::PtrDecl { ty, name, target, .. } => {
                // ptr T p -> var  =>  T* p = &var; (alias-like pointer)
                if let Some(scope)=self.scopes.last_mut(){ scope.insert(name.clone(), Type::Ptr(Box::new(ty.clone()))); }
                let tgt = self.emit_lvalue_addr(target)?;
                format!("{}{}* {} = {};\n", pad, c_type(ty), name, tgt)
            }
            Stmt::Unptr { name, .. } => {
                format!("{}{} = NULL;\n", pad, name) // simple
            }
            Stmt::RefDecl { ty, name, target, .. } => {
                // model ref as pointer in C for simplicity
                if let Some(scope)=self.scopes.last_mut(){ scope.insert(name.clone(), Type::Ref(Box::new(ty.clone()))); }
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
            if let Some(t) = scope.get(name) { return Some(t.clone()); }
        }
        None
    }

    fn emit_expr(&self, e: &Expr) -> Result<String, String> {
        Ok(match &e.kind {
            ExprKind::Int(v) => v.to_string(),
            ExprKind::Float(v) => {
                let mut s = v.to_string();
                if !s.contains('.') && !s.contains('e') { s.push_str(".0"); }
                s
            }
            ExprKind::Bool(b) => if *b { "true".into() } else { "false".into() },
            ExprKind::Str(s) => format!("\"{}\"", escape_c(s)),
            ExprKind::Char(c) => format!("'{}'", escape_c_char(*c)),
            ExprKind::Ident(name) => {
                // ref variables are modeled as pointers; auto-deref on read for transparent reference semantics
                if let Some(Type::Ref(_)) = self.lookup(name) {
                    format!("(*{})", name)
                } else {
                    name.clone()
                }
            }
            ExprKind::Array(elems) => {
                let parts: Result<Vec<_>,_> = elems.iter().map(|e| self.emit_expr(e)).collect();
                let elem_ty = elems.first().and_then(|e| self.infer_expr_type(e)).unwrap_or(Type::Int32);
                format!("(({}[]){{{}}})", c_type(&elem_ty), parts?.join(", "))
            }
            ExprKind::Index(a, i) => format!("{}[{}]", self.emit_expr(a)?, self.emit_expr(i)?),
            ExprKind::Member(obj, field) => {
                // handle module.function like example.isTrue -> example_isTrue
                if let ExprKind::Ident(m) = &obj.kind {
                    return Ok(format!("{}_{}", m, field));
                }
                format!("{}.{}", self.emit_expr(obj)?, field)
            }
            ExprKind::Call(callee, args) => self.emit_call(callee, args)?,
            ExprKind::Binary(l, op, r) => {
                let o = match op { BinOp::Add=>"+", BinOp::Sub=>"-", BinOp::Mul=>"*", BinOp::Div=>"/", BinOp::Mod=>"%", BinOp::Eq=>"==", BinOp::Ne=>"!=", BinOp::Lt=>"<", BinOp::Le=>"<=", BinOp::Gt=>">", BinOp::Ge=>">=", BinOp::And=>"&&", BinOp::Or=>"||" };
                format!("({} {} {})", self.emit_expr(l)?, o, self.emit_expr(r)?)
            }
            ExprKind::Unary(op, e) => {
                let o = match op { UnOp::Neg=>"-", UnOp::Not=>"!" };
                format!("({}{})", o, self.emit_expr(e)?)
            }
            ExprKind::Assign(l, r) => {
                // if l is a ref var, assign through pointer: *ref = ...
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
                        InterpPart::Positional => {
                            // positional not meaningful without external args; emit empty
                        }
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

    fn emit_assign_lhs(&self, e: &Expr) -> Result<String, String> {
        match &e.kind {
            ExprKind::Ident(name) => {
                if let Some(Type::Ref(_)) = self.lookup(name) {
                    return Ok(format!("(*{})", name));
                }
                Ok(name.clone())
            }
            ExprKind::Index(a, i) => Ok(format!("{}[{}]", self.emit_expr(a)?, self.emit_expr(i)?)),
            _ => self.emit_expr(e),
        }
    }

    fn emit_call(&self, callee: &Expr, args: &[Expr]) -> Result<String, String> {
        // detect io.printf / io.input
        if let ExprKind::Member(obj, method) = &callee.kind {
            if let ExprKind::Ident(m) = &obj.kind {
                if m == "io" && method == "printf" {
                    return self.emit_printf(args);
                }
                if m == "io" && method == "input" {
                    return Ok("cyz_input()".into());
                }
                // module function
                let fname = format!("{}_{}", m, method);
                let a: Result<Vec<_>,_> = args.iter().map(|e| self.emit_expr(e)).collect();
                return Ok(format!("{}({})", fname, a?.join(", ")));
            }
        }
        if let ExprKind::Ident(name) = &callee.kind {
            let a: Result<Vec<_>,_> = args.iter().map(|e| self.emit_expr(e)).collect();
            return Ok(format!("{}({})", name, a?.join(", ")));
        }
        let c = self.emit_expr(callee)?;
        let a: Result<Vec<_>,_> = args.iter().map(|e| self.emit_expr(e)).collect();
        Ok(format!("{}({})", c, a?.join(", ")))
    }

    fn emit_printf(&self, args: &[Expr]) -> Result<String, String> {
        if args.is_empty() { return Ok("printf(\"\")".into()); }
        // if first arg is interpolated string, expand it
        if let ExprKind::InterpolatedString(parts) = &args[0].kind {
            let mut fmt = String::new();
            let mut cargs: Vec<String> = Vec::new();
            let mut pos_i = 1usize;
            for p in parts {
                match p {
                    InterpPart::Lit(s) => fmt.push_str(&escape_c_fmt(s)),
                    InterpPart::Positional => {
                        if pos_i < args.len() {
                            if let Some((f, a)) = self.try_format_array(&args[pos_i])? {
                                fmt.push_str(&f);
                                cargs.extend(a);
                            } else {
                                let (spec, expr_s) = self.format_for_expr(&args[pos_i])?;
                                fmt.push_str(&spec);
                                cargs.push(expr_s);
                            }
                            pos_i += 1;
                        } else {
                            fmt.push_str("{}");
                        }
                    }
                    InterpPart::Expr(e) => {
                        if let Some((f, a)) = self.try_format_array(e)? {
                            fmt.push_str(&f);
                            cargs.extend(a);
                        } else {
                            let (spec, expr_s) = self.format_for_expr(e)?;
                            fmt.push_str(&spec);
                            cargs.push(expr_s);
                        }
                    }
                }
            }
            if cargs.is_empty() {
                return Ok(format!("printf(\"{}\")", fmt));
            } else {
                return Ok(format!("printf(\"{}\", {})", fmt, cargs.join(", ")));
            }
        }
        // printf("{}", val) style
        if let ExprKind::Str(fmt_s) = &args[0].kind {
            // check if it contains {} placeholders
            if fmt_s.contains("{}") && args.len() > 1 {
                let mut out_fmt = String::new();
                let mut arg_i = 1;
                let mut chars = fmt_s.chars().peekable();
                let mut cargs = Vec::new();
                while let Some(c) = chars.next() {
                    if c == '{' && chars.peek() == Some(&'}') {
                        chars.next();
                        if arg_i < args.len() {
                            if let Some((f, a)) = self.try_format_array(&args[arg_i])? {
                                out_fmt.push_str(&f);
                                cargs.extend(a);
                            } else {
                                let (spec, expr_s) = self.format_for_expr(&args[arg_i])?;
                                out_fmt.push_str(&spec);
                                cargs.push(expr_s);
                            }
                            arg_i += 1;
                        } else { out_fmt.push_str("{}"); }
                    } else { out_fmt.push_str(&escape_c_fmt(&c.to_string())); }
                }
                if cargs.is_empty() { return Ok(format!("printf(\"{}\")", out_fmt)); }
                return Ok(format!("printf(\"{}\", {})", out_fmt, cargs.join(", ")));
            }
            let mut call = format!("printf(\"{}\"", escape_c(fmt_s));
            for a in &args[1..] { call.push_str(&format!(", {}", self.emit_expr(a)?)); }
            call.push(')');
            return Ok(call);
        }
        // fallback
        let a: Result<Vec<_>,_> = args.iter().map(|e| self.emit_expr(e)).collect();
        Ok(format!("printf({})", a?.join(", ")))
    }

    fn try_format_array(&self, e: &Expr) -> Result<Option<(String, Vec<String>)>, String> {
        // Pretty-print arrays with known length (e.g. functions returning array literals)
        let (len, elem_ty, base_expr) = match &e.kind {
            ExprKind::Call(callee, args) if args.is_empty() => {
                let name = if let ExprKind::Ident(n) = &callee.kind { Some(n.clone()) }
                else if let ExprKind::Member(o, m) = &callee.kind { if let ExprKind::Ident(modn) = &o.kind { Some(format!("{}_{}", modn, m)) } else { None } }
                else { None };
                if let Some(n) = name {
                    if let Some(len) = self.func_ret_array_len.get(&n).copied().or_else(|| {
                        // try qualified lookup
                        if let ExprKind::Member(o, m)=&callee.kind { if let ExprKind::Ident(modn) = &o.kind { self.func_ret_array_len.get(&format!("{}.{}", modn, m)).copied() } else { None } } else { None }
                    }) {
                        let ret_ty = self.func_ret.get(&n).cloned().or_else(|| {
                            if let ExprKind::Member(o, m)=&callee.kind { if let ExprKind::Ident(modn) = &o.kind { self.func_ret.get(&format!("{}.{}", modn, m)).cloned().or_else(|| self.func_ret.get(&format!("{}_{}", modn, m)).cloned()) } else { None } } else { None }
                        });
                        let elem = match ret_ty { Some(Type::Array(inner)) => *inner, _ => Type::Int32 };
                        (len, elem, self.emit_expr(e)?)
                    } else { return Ok(None); }
                } else { return Ok(None); }
            }
            _ => return Ok(None),
        };
        let mut fmt = String::from("[");
        let mut args_out = Vec::new();
        for i in 0..len {
            if i > 0 { fmt.push_str(", "); }
            let idx_expr = format!("({})[{}]", base_expr, i);
            let (spec, expr_s) = self.format_typed_expr(&idx_expr, &elem_ty, e, false)?;
            fmt.push_str(&spec);
            args_out.push(expr_s);
        }
        fmt.push(']');
        Ok(Some((fmt, args_out)))
    }

    fn format_for_expr(&self, e: &Expr) -> Result<(String, String), String> {
        let expr_s = self.emit_expr(e)?;
        // very rough type inference for formatting
        let ty = self.infer_expr_type(e);
        // io.input() returns string
        let is_input = if let ExprKind::Call(c, _) = &e.kind {
            if let ExprKind::Member(o, m) = &c.kind {
                matches!(&o.kind, ExprKind::Ident(x) if x == "io") && m == "input"
            } else { false }
        } else { false };

        if matches!(ty, Some(Type::Bool)) {
            return Ok(("%s".to_string(), format!("({} ? \"true\" : \"false\")", expr_s)));
        }
        // ptr to string: print the pointed-to string value
        if let Some(Type::Ptr(inner)) = &ty {
            if **inner == Type::String {
                if let ExprKind::Ident(name) = &e.kind {
                    return Ok(("%s".to_string(), format!("(*{})", name)));
                }
            }
        }
        // ref values are auto-derefed in emit_expr; format based on inner type
        if let Some(Type::Ref(inner)) = &ty {
            let inner_ty = (**inner).clone();
            return self.format_typed_expr(&expr_s, &inner_ty, e, is_input);
        }
        if matches!(ty, Some(Type::String)) || is_input {
            return Ok(("%s".to_string(), expr_s));
        }
        let spec = match ty.as_ref() {
            Some(Type::Char) => "%c".to_string(),
            Some(Type::Float32) | Some(Type::Float64) => "%f".to_string(),
            Some(Type::Int64) | Some(Type::Uint64) => "%lld".to_string(),
            Some(Type::Uint32) => "%u".to_string(),
            Some(Type::Ptr(_)) => "%p".to_string(),
            Some(Type::Array(_)) => "%p".to_string(),
            _ => "%d".to_string(),
        };
        Ok((spec, expr_s))
    }

    fn format_typed_expr(&self, expr_s: &str, ty: &Type, _e: &Expr, is_input: bool) -> Result<(String, String), String> {
        if matches!(ty, Type::Bool) {
            return Ok(("%s".to_string(), format!("({} ? \"true\" : \"false\")", expr_s)));
        }
        if matches!(ty, Type::String) || is_input {
            return Ok(("%s".to_string(), expr_s.to_string()));
        }
        let spec = match ty {
            Type::Char => "%c".to_string(),
            Type::Float32 | Type::Float64 => "%f".to_string(),
            Type::Int64 | Type::Uint64 => "%lld".to_string(),
            Type::Uint32 => "%u".to_string(),
            Type::Ptr(_) => "%p".to_string(),
            Type::Array(_) => "%p".to_string(),
            _ => "%d".to_string(),
        };
        Ok((spec, expr_s.to_string()))
    }

    fn infer_expr_type(&self, e: &Expr) -> Option<Type> {
        match &e.kind {
            ExprKind::Int(_) => Some(Type::Int32),
            ExprKind::Float(_) => Some(Type::Float64),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Str(_) | ExprKind::InterpolatedString(_) => Some(Type::String),
            ExprKind::Char(_) => Some(Type::Char),
            ExprKind::Ident(name) => self.lookup(name),
            ExprKind::Cast(_, ty) => Some(ty.clone()),
            ExprKind::Call(callee, _) => {
                if let ExprKind::Member(o, m) = &callee.kind {
                    if let ExprKind::Ident(modn) = &o.kind {
                        if modn=="io" && m=="input" { return Some(Type::String); }
                        let k = format!("{}.{}", modn, m);
                        if let Some(t) = self.func_ret.get(&k) { return Some(t.clone()); }
                        let k2 = format!("{}_{}", modn, m);
                        if let Some(t) = self.func_ret.get(&k2) { return Some(t.clone()); }
                    }
                }
                if let ExprKind::Ident(n) = &callee.kind { return self.func_ret.get(n.as_str()).cloned(); }
                None
            }
            ExprKind::Binary(l, op, _r) => match op {
                BinOp::Eq|BinOp::Ne|BinOp::Lt|BinOp::Le|BinOp::Gt|BinOp::Ge|BinOp::And|BinOp::Or => Some(Type::Bool),
                _ => self.infer_expr_type(l),
            },
            ExprKind::Index(base, _) => {
                match self.infer_expr_type(base) {
                    Some(Type::Array(inner)) => Some(*inner),
                    Some(Type::Ptr(inner)) => Some(*inner),
                    _ => None,
                }
            }
            ExprKind::Member(_obj, _field) => {
                // not handled generally
                None
            }
            ExprKind::Group(inner) => self.infer_expr_type(inner),
            _ => None,
        }
    }
}

fn c_type(ty: &Type) -> String {
    match ty {
        Type::Int8=>"int8_t".into(), Type::Int16=>"int16_t".into(), Type::Int32=>"int32_t".into(), Type::Int64=>"int64_t".into(), Type::Int128=>"__int128".into(),
        Type::Uint8=>"uint8_t".into(), Type::Uint16=>"uint16_t".into(), Type::Uint32=>"uint32_t".into(), Type::Uint64=>"uint64_t".into(), Type::Uint128=>"unsigned __int128".into(),
        Type::Float32=>"float".into(), Type::Float64=>"double".into(),
        Type::Bool=>"bool".into(), Type::String=>"cyz_string".into(), Type::Char=>"char".into(), Type::Void=>"void".into(),
        Type::Array(inner) => format!("{}*", c_type(inner)),
        Type::Ptr(inner) => format!("{}*", c_type(inner)),
        Type::Ref(inner) => format!("{}*", c_type(inner)),
        Type::Named(n) => n.clone(),
    }
}

fn escape_c(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c { '\\'=>o.push_str("\\\\"), '"'=>o.push_str("\\\""), '\n'=>o.push_str("\\n"), '\t'=>o.push_str("\\t"), '\r'=>o.push_str("\\r"), '\0'=>o.push_str("\\0"), _=>o.push(c) }
    }
    o
}
fn escape_c_char(c: char) -> String {
    match c { '\\'=>"\\\\".into(), '\''=>"\\'".into(), '\n'=>"\\n".into(), '\t'=>"\\t".into(), '\r'=>"\\r".into(), '\0'=>"\\0".into(), _=>c.to_string() }
}
fn escape_c_fmt(s: &str) -> String {
    // for printf format string literal parts, escape % as %%
    let mut o = String::new();
    for c in s.chars() {
        match c { '%'=>o.push_str("%%"), '\\'=>o.push_str("\\\\"), '"'=>o.push_str("\\\""), '\n'=>o.push_str("\\n"), '\t'=>o.push_str("\\t"), '\r'=>o.push_str("\\r"), _=>o.push(c) }
    }
    o
}

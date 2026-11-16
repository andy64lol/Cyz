use crate::ast::*;
use crate::diagnostics::{Span, render_error};
use crate::{lexer, parser};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct Symbol {
    ty: Type,
    is_const: bool,
    is_global: bool,
    initialized: bool,
    decl_span: Span,
    // for ordinary variables, the exact scope depth where declared (to enforce "not accessible from nested scopes")
    decl_depth: usize,
    kind: SymKind,
}

#[derive(Debug, Clone, PartialEq)]
enum SymKind {
    Var,
    Param,
    Ptr { target: TargetInfo, destroyed: bool, used: bool },
    Ref { target: TargetInfo, destroyed: bool, used: bool },
}

#[derive(Debug, Clone, PartialEq)]
struct TargetInfo {
    name: String,
    ty: Type,
}

#[derive(Debug, Clone)]
struct FuncSig {
    ret: Type,
    params: Vec<Type>,
    #[allow(dead_code)]
    span: Span,
}

struct Scope {
    // variables declared in this scope (by name). value is key into symbols? simpler: store symbols here
    vars: HashMap<String, Symbol>,
    // pointer/ref names declared in this scope that must be destroyed before scope ends
    must_destroy: Vec<String>,
    #[allow(dead_code)]
    is_loop: bool,
    #[allow(dead_code)]
    allows_ordinary_vars: bool,
}

pub struct Analyzer<'a> {
    filename: &'a str,
    source: &'a str,
    base_dir: PathBuf,
    // global symbols (explicitly global)
    globals: HashMap<String, Symbol>,
    // functions
    funcs: HashMap<String, FuncSig>,
    // known module exported function signatures: ("example", "isTrue") or qualified names
    module_funcs: HashMap<String, FuncSig>,
    scopes: Vec<Scope>,
    errors: Vec<String>,
    // track if inside a function
    current_ret: Option<Type>,
    included: HashSet<String>,
}

impl<'a> Analyzer<'a> {
    fn new(filename: &'a str, source: &'a str, base_dir: PathBuf) -> Self {
        Self {
            filename, source, base_dir,
            globals: HashMap::new(),
            funcs: HashMap::new(),
            module_funcs: HashMap::new(),
            scopes: Vec::new(),
            errors: Vec::new(),
            current_ret: None,
            included: HashSet::new(),
        }
    }

    fn err(&mut self, span: Span, msg: impl Into<String>) {
        self.errors.push(render_error(self.filename, self.source, Some(span), &msg.into(), None));
    }
    fn err_note(&mut self, span: Span, msg: impl Into<String>, note: impl Into<String>) {
        self.errors.push(render_error(self.filename, self.source, Some(span), &msg.into(), Some(&note.into())));
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope { vars: HashMap::new(), must_destroy: Vec::new(), is_loop: false, allows_ordinary_vars: true });
    }
    fn pop_scope(&mut self, end_span: Span) {
        if let Some(scope) = self.scopes.pop() {
            for name in scope.must_destroy {
                if let Some(sym) = scope.vars.get(&name) {
                    let (destroyed, used, kind_str) = match &sym.kind {
                        SymKind::Ptr { destroyed, used, .. } => (*destroyed, *used, "pointer"),
                        SymKind::Ref { destroyed, used, .. } => (*destroyed, *used, "reference"),
                        _ => (true, true, "value"),
                    };
                    let (dline, dcol) = crate::diagnostics::line_col(self.source, sym.decl_span.start);
                    if !destroyed {
                        self.errors.push(render_error(self.filename, self.source, Some(end_span), &crate::messages::sema_must_destroy(kind_str, &name), Some(&crate::messages::sema_declared_here(self.filename, dline, dcol))));
                    } else if !used {
                        self.errors.push(render_error(self.filename, self.source, Some(end_span), &crate::messages::sema_ptr_ref_not_meaningfully_used(kind_str, &name), Some(&crate::messages::sema_declared_here(self.filename, dline, dcol))));
                    }
                }
            }
        }
    }

    fn declare_global(&mut self, decl: &VarDecl) {
        if self.globals.contains_key(&decl.name) || self.funcs.contains_key(&decl.name) {
            self.err(decl.span, crate::messages::sema_duplicate_global(&decl.name));
            return;
        }
        let sym = Symbol {
            ty: decl.ty.clone(),
            is_const: decl.is_const,
            is_global: true,
            initialized: decl.init.is_some(),
            decl_span: decl.span,
            decl_depth: 0,
            kind: SymKind::Var,
        };
        self.globals.insert(decl.name.clone(), sym);
    }

    fn declare_local(&mut self, name: &str, ty: Type, is_const: bool, initialized: bool, span: Span, kind: SymKind) {
        let depth = self.scopes.len();
        if depth == 0 {
            // top-level non-global ordinary variable (file scope) - treat as special scope level 0 in scopes?
            // but we didn't push a scope for top-level; handle separately
        }
        if let Some(scope) = self.scopes.last_mut() {
            if scope.vars.contains_key(name) {
                self.err(span, crate::messages::sema_duplicate_scope(name));
                return;
            }
            let must = matches!(kind, SymKind::Ptr{..} | SymKind::Ref{..});
            scope.vars.insert(name.to_string(), Symbol {
                ty, is_const, is_global: false, initialized, decl_span: span, decl_depth: depth, kind,
            });
            if must { scope.must_destroy.push(name.to_string()); }
        }
    }

    // Lookup for reading/using a variable according to Cyz rules:
    // - explicit globals are visible everywhere
    // - ordinary (non-global) variables are inaccessible from nested scopes
    //   => an ordinary var declared at depth D is visible only at depth D (same scope), not in deeper scopes
    fn lookup_var(&self, name: &str, _span: Span) -> Option<&Symbol> {
        let cur_depth = self.scopes.len();
        // check current scope and only current scope for ordinary locals/params/ptr/ref declared there?
        // but params are in function scope (depth 1 typically) and accessible in that scope and? 
        // "ordinary variables are inaccessible from nested scopes" - so a var in scope D not accessible in D+1.
        // accessible in D itself: yes.
        // check scopes from current down to 0 but only allow if symbol.decl_depth == that scope depth and that depth == cur_depth
        for (i, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(sym) = scope.vars.get(name) {
                if sym.is_global { return Some(sym); } // shouldn't happen here
                // ordinary: only accessible in the exact scope where declared
                if sym.decl_depth == cur_depth && i == cur_depth.saturating_sub(1) {
                    return Some(sym);
                }
                // if declared in current scope, i == cur_depth-1
                if i + 1 == cur_depth && sym.decl_depth == cur_depth {
                    return Some(sym);
                }
                // not accessible (declared in outer scope)
                return None;
            }
        }
        // globals visible everywhere
        self.globals.get(name)
    }

    #[allow(dead_code)]
    fn lookup_var_mut(&mut self, name: &str) -> Option<&mut Symbol> {
        let cur_depth = self.scopes.len();
        for (i, scope) in self.scopes.iter_mut().enumerate().rev() {
            if scope.vars.contains_key(name) {
                if i + 1 == cur_depth {
                    return scope.vars.get_mut(name);
                } else {
                    return None; // inaccessible from nested scope
                }
            }
        }
        self.globals.get_mut(name)
    }

    // for assignment/init checks we may need to find if accessible
    fn is_accessible(&self, name: &str) -> bool {
        self.lookup_var(name, Span::default()).is_some()
    }

    fn check_type_eq(&mut self, expected: &Type, got: &Type, span: Span, ctx: &str) {
        if !types_exact_eq(expected, got) {
            self.err_note(span, crate::messages::sema_type_mismatch(ctx, &format!("{:?}", expected), &format!("{:?}", got)), crate::messages::sema_no_implicit_conversions().to_string());
        }
    }
    fn check_type_compat(&mut self, expected: &Type, got: &Type, got_expr: Option<&Expr>, span: Span, ctx: &str) {
        if !types_compatible(expected, got, got_expr) {
            self.err_note(span, crate::messages::sema_type_mismatch(ctx, &format!("{:?}", expected), &format!("{:?}", got)), crate::messages::sema_no_implicit_conversions().to_string());
        }
    }
}

fn normalize_type(t: &Type) -> Type {
    match t {
        Type::Named(n) if n == "int" => Type::Int32,
        other => other.clone(),
    }
}

fn types_exact_eq(a: &Type, b: &Type) -> bool {
    normalize_type(a) == normalize_type(b)
}

fn types_compatible(expected: &Type, got: &Type, got_expr: Option<&Expr>) -> bool {
    let e = normalize_type(expected);
    let g = normalize_type(got);
    if e == g { return true; }
    // Allow integer literals (inferred as Int32) to satisfy any integer type in explicit typed context
    if let Some(expr) = got_expr {
        if is_integer(&e) {
            if let ExprKind::Int(_) = expr.kind { if is_integer(&e) { return true; } }
            // also allow unary neg of int literal
            if let ExprKind::Unary(UnOp::Neg, inner) = &expr.kind {
                if let ExprKind::Int(_) = inner.kind { if is_integer(&e) { return true; } }
            }
        }
        if matches!(e, Type::Float32 | Type::Float64) {
            if let ExprKind::Float(_) = expr.kind { return true; }
            if let ExprKind::Unary(UnOp::Neg, inner) = &expr.kind {
                if let ExprKind::Float(_) = inner.kind { return true; }
            }
        }
    }
    false
}

fn is_numeric(t: &Type) -> bool {
    matches!(t, Type::Int8|Type::Int16|Type::Int32|Type::Int64|Type::Int128|Type::Uint8|Type::Uint16|Type::Uint32|Type::Uint64|Type::Uint128|Type::Float32|Type::Float64)
}
fn is_integer(t: &Type) -> bool {
    matches!(t, Type::Int8|Type::Int16|Type::Int32|Type::Int64|Type::Int128|Type::Uint8|Type::Uint16|Type::Uint32|Type::Uint64|Type::Uint128)
}

fn valid_cast(from: &Type, to: &Type) -> bool {
    if types_exact_eq(from, to) { return true; }
    // allow numeric <-> numeric, char <-> integer (common explicit casts) - but do not invent semantics; be permissive only for obvious explicit casts
    if is_numeric(from) && is_numeric(to) { return true; }
    if (matches!(from, Type::Char) && is_integer(to)) || (is_integer(from) && matches!(to, Type::Char)) { return true; }
    if matches!(from, Type::Bool) && is_integer(to) { return true; }
    if is_integer(from) && matches!(to, Type::Bool) { return true; }
    // pointer/reference casts not specified - reject unless identical
    false
}

impl<'a> Analyzer<'a> {
    fn load_includes(&mut self, program: &Program, dir: &Path) {
        for item in &program.items {
            if let Item::Include(name, _) = item {
                self.load_include(name, dir);
            }
        }
    }

    fn resolve_include_path(&self, name: &str, dir: &Path) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        let mut push = |p: PathBuf| { if !candidates.iter().any(|x| x == &p) { candidates.push(p); } };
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

    fn load_include(&mut self, name: &str, dir: &Path) {
        let key = format!("{}::{}", dir.display(), name);
        if self.included.contains(&key) { return; }
        self.included.insert(key);
        let Some(path) = self.resolve_include_path(name, dir) else {
            return; // codegen will report
        };
        let src = match fs::read_to_string(&path) { Ok(s) => s, Err(_) => return };
        let toks = match lexer::lex(&src) { Ok(t) => t, Err(_) => return };
        let prog = match parser::parse(&toks) { Ok(p) => p, Err(_) => return };
        let subdir = path.parent().unwrap_or(dir).to_path_buf();
        let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name).to_string();

        // collect exports
        let mut exports: HashSet<String> = HashSet::new();
        for it in &prog.items { if let Item::Export(n, _) = it { exports.insert(n.clone()); } }

        for it in &prog.items {
            match it {
                Item::Function(f) => {
                    let sig = FuncSig { ret: f.ret_type.clone(), params: f.params.iter().map(|p| p.0.clone()).collect(), span: f.span };
                    // Register as callable by plain name (codegen includes non-exported too in compiled unit; keep compatible)
                    self.funcs.entry(f.name.clone()).or_insert(sig.clone());
                    if exports.contains(&f.name) {
                        self.module_funcs.insert(format!("{}.{}", stem, f.name), sig);
                    }
                }
                Item::GlobalVar(v) => { self.globals.entry(v.name.clone()).or_insert(Symbol { ty: v.ty.clone(), is_const: v.is_const, is_global: true, initialized: v.init.is_some(), decl_span: v.span, decl_depth: 0, kind: SymKind::Var }); }
                Item::VarDecl(v) if v.is_global => { self.globals.entry(v.name.clone()).or_insert(Symbol { ty: v.ty.clone(), is_const: v.is_const, is_global: true, initialized: v.init.is_some(), decl_span: v.span, decl_depth: 0, kind: SymKind::Var }); }
                Item::Include(_, _) => {}
                _ => {}
            }
        }
        // recurse into includes of included file
        self.load_includes(&prog, &subdir);
    }
}

pub fn analyze(program: &Program, filename: &str, source: &str) -> Result<(), String> {
    let base_dir = Path::new(filename).parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut a = Analyzer::new(filename, source, base_dir.clone());
    // Preload included modules' declarations so calls/members can be resolved
    a.load_includes(program, &base_dir);

    // Predeclare functions and globals (signatures) for forward refs within file
    // Also handle top-level ordinary vars: per example, top-level `int8 variable = 10;` is in a scope and not accessible from nested scopes (like inside main).
    // We'll model top-level as an implicit scope (depth 1 conceptually) for ordinary vars? But globals must be visible everywhere.
    // First pass: collect function signatures and explicit globals
    for item in &program.items {
        match item {
            Item::Function(f) => {
                if a.funcs.contains_key(&f.name) || a.globals.contains_key(&f.name) {
                    a.err(f.span, crate::messages::sema_duplicate_decl(&f.name));
                } else {
                    a.funcs.insert(f.name.clone(), FuncSig { ret: f.ret_type.clone(), params: f.params.iter().map(|p| p.0.clone()).collect(), span: f.span });
                }
            }
            Item::GlobalVar(v) => {
                a.declare_global(v);
            }
            Item::VarDecl(v) if v.is_global => {
                a.declare_global(v);
            }
            _ => {}
        }
    }

    // analyze global initializers and top-level
    // create top-level scope for ordinary top-level variables
    a.push_scope(); // top-level ordinary scope
    // register ordinary top-level vars declarations in order (they exist in this scope)
    for item in &program.items {
        match item {
            Item::VarDecl(v) if !v.is_global => {
                // declare in top-level scope
                let inited = v.init.is_some();
                a.declare_local(&v.name, v.ty.clone(), v.is_const, inited, v.span, SymKind::Var);
            }
            _ => {}
        }
    }
    // now analyze items
    for item in &program.items {
        match item {
            Item::GlobalVar(v) => { a.analyze_global_var(v); }
            Item::VarDecl(v) => { a.analyze_var_decl_item(v); }
            Item::Function(f) => { a.analyze_function(f); }
            Item::Stmt(s) => { a.analyze_stmt(s); }
            Item::Include(_,_) | Item::Export(_,_) => {}
        }
    }
    // top-level scope ends - but ordinary top-level vars are not ptr/ref in examples; if any, require destroy
    let top_end = program.items.last().map(|i| match i { Item::Function(f)=>f.span, Item::GlobalVar(v)=>v.span, Item::VarDecl(v)=>v.span, Item::Stmt(s)=>s.span(), Item::Include(_,s)=>*s, Item::Export(_,s)=>*s }).unwrap_or(Span::default());
    a.pop_scope(top_end);

    // also need to ensure globals that are ptr/ref? "explicitly global variables follow global visibility rules" - destruction still required if they are ptr/ref
    // globals live for program duration; destruction requirement applies - but where? probably before program end; not modeled. skip for now unless in scope.

    if a.errors.is_empty() { Ok(()) } else { Err(a.errors.join("\n")) }
}

impl<'a> Analyzer<'a> {
    fn analyze_global_var(&mut self, v: &VarDecl) {
        if let Some(init) = &v.init {
            let t = self.infer_expr_type(init);
            if let Some(t) = t { self.check_type_compat(&v.ty, &t, Some(init), init.span, "global initializer"); }
            self.check_expr(init);
        }
    }

    fn analyze_var_decl_item(&mut self, v: &VarDecl) {
        if v.is_global { return self.analyze_global_var(v); }
        if let Some(init) = &v.init {
            let t = self.infer_expr_type(init);
            if let Some(t) = t { self.check_type_compat(&v.ty, &t, Some(init), init.span, "variable initializer"); }
            self.check_expr(init);
        }
        if let Some(scope) = self.scopes.last_mut() {
            if let Some(sym) = scope.vars.get_mut(&v.name) {
                sym.initialized = v.init.is_some();
            }
        }
    }

    fn analyze_function(&mut self, f: &Function) {
        let prev_ret = self.current_ret.clone();
        self.current_ret = Some(f.ret_type.clone());
        self.push_scope();
        // params in function scope
        for (ty, name, sp) in &f.params {
            self.declare_local(name, ty.clone(), false, true, *sp, SymKind::Param);
        }
        // analyze body
        self.analyze_block_stmts(&f.body);
        self.pop_scope(f.span);
        self.current_ret = prev_ret;
    }

    fn analyze_block_stmts(&mut self, stmts: &[Stmt]) {
        let mut i = 0;
        while i < stmts.len() {
            self.analyze_stmt(&stmts[i]);
            i += 1;
        }
    }

    fn analyze_stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::VarDecl(v) => {
                if v.is_global {
                    // Global variable: lives for entire program, accessible from any scope per global visibility rules.
                    self.declare_global(v);
                    if let Some(init) = &v.init {
                        self.check_expr(init);
                        if let Some(t) = self.infer_expr_type(init) {
                            self.check_type_compat(&v.ty, &t, Some(init), init.span, "variable initializer");
                        }
                    }
                } else {
                    let inited = v.init.is_some();
                    self.declare_local(&v.name, v.ty.clone(), v.is_const, inited, v.span, SymKind::Var);
                    if let Some(init) = &v.init {
                        self.check_expr(init);
                        if let Some(t) = self.infer_expr_type(init) {
                            self.check_type_compat(&v.ty, &t, Some(init), init.span, "variable initializer");
                        }
                    }
                }
            }
            Stmt::Expr(e) => { self.check_expr(e); }
            Stmt::Return(e, sp) => {
                if let Some(ret) = &self.current_ret.clone() {
                    match e {
                        Some(ex) => {
                            self.check_expr(ex);
                            if let Some(t) = self.infer_expr_type(ex) {
                                self.check_type_compat(ret, &t, Some(ex), ex.span, "return value");
                            }
                        }
                        None => {
                            if *ret != Type::Void {
                                self.err(*sp, crate::messages::sema_missing_return(&format!("{:?}", ret)));
                            }
                        }
                    }
                } else {
                    self.err(*sp, crate::messages::sema_return_outside_function().to_string());
                }
            }
            Stmt::If { cond, then_body, else_body, .. } => {
                self.check_expr(cond);
                // condition should be bool in strict typing; but be careful not to invent - allow bool
                if let Some(t) = self.infer_expr_type(cond) { self.check_type_eq(&Type::Bool, &t, cond.span, "if condition"); }
                self.push_scope();
                self.analyze_block_stmts(then_body);
                self.pop_scope(then_body.last().map(|s| s.span()).unwrap_or(cond.span));
                if let Some(eb) = else_body {
                    self.push_scope();
                    self.analyze_block_stmts(eb);
                    self.pop_scope(eb.last().map(|s| s.span()).unwrap_or(cond.span));
                }
            }
            Stmt::For { init, cond, post, body, span: _ } => {
                // loops do NOT create a scope per example comment; init may implicitly declare in surrounding scope (compat)
                if let Some(init_stmt) = init {
                    if let Stmt::Expr(e) = init_stmt.as_ref() {
                        if let ExprKind::Assign(lhs, rhs) = &e.kind {
                            if let ExprKind::Ident(name) = &lhs.kind {
                                if !self.is_accessible(name) && !self.is_declared_in_outer_scope(name) && !self.globals.contains_key(name) {
                                    // implicit declaration in current (surrounding) scope, like codegen (int32)
                                    self.check_expr(rhs);
                                    self.declare_local(name, Type::Int32, false, true, lhs.span, SymKind::Var);
                                    if let Some(rt) = self.infer_expr_type(rhs) {
                                        self.check_type_compat(&Type::Int32, &rt, Some(rhs), e.span, "for initializer");
                                    }
                                } else {
                                    self.analyze_stmt(init_stmt);
                                }
                            } else {
                                self.analyze_stmt(init_stmt);
                            }
                        } else {
                            self.analyze_stmt(init_stmt);
                        }
                    } else {
                        self.analyze_stmt(init_stmt);
                    }
                }
                if let Some(cond) = cond { self.check_expr(cond); if let Some(t)=self.infer_expr_type(cond){ self.check_type_eq(&Type::Bool,&t,cond.span,"for condition"); } }
                if let Some(post) = post { self.check_expr(post); }
                // per comment loops do not create scope - treat body as same scope
                self.analyze_block_stmts(body);
            }
            Stmt::Block(stmts, span) => {
                self.push_scope();
                self.analyze_block_stmts(stmts);
                self.pop_scope(*span);
            }
            Stmt::PtrDecl { ty, name, target, span } => {
                self.check_expr(target);
                self.validate_ptr_ref_target(ty, target, *span, true);
                let depth = self.scopes.len();
                let tinfo = self.extract_target_info(target);
                if let Some(scope) = self.scopes.last_mut() {
                    if scope.vars.contains_key(name) { self.err(*span, crate::messages::sema_duplicate_scope(name)); }
                    else {
                        scope.vars.insert(name.clone(), Symbol { ty: Type::Ptr(Box::new(ty.clone())), is_const: false, is_global: false, initialized: true, decl_span: *span, decl_depth: depth, kind: SymKind::Ptr { target: tinfo, destroyed: false, used: false } });
                        scope.must_destroy.push(name.clone());
                    }
                }
            }
            Stmt::RefDecl { ty, name, target, span } => {
                self.check_expr(target);
                self.validate_ptr_ref_target(ty, target, *span, false);
                let depth = self.scopes.len();
                let tinfo = self.extract_target_info(target);
                if let Some(scope) = self.scopes.last_mut() {
                    if scope.vars.contains_key(name) { self.err(*span, crate::messages::sema_duplicate_scope(name)); }
                    else {
                        scope.vars.insert(name.clone(), Symbol { ty: Type::Ref(Box::new(ty.clone())), is_const: false, is_global: false, initialized: true, decl_span: *span, decl_depth: depth, kind: SymKind::Ref { target: tinfo, destroyed: false, used: false } });
                        scope.must_destroy.push(name.clone());
                    }
                }
            }
            Stmt::Unptr { ty, name, target, span } => {
                self.check_expr(target);
                self.validate_unptr_unref(name, ty, target, *span, true);
            }
            Stmt::Unref { ty, name, target, span } => {
                self.check_expr(target);
                self.validate_unptr_unref(name, ty, target, *span, false);
            }
        }
    }

    fn extract_target_info(&self, target: &Expr) -> TargetInfo {
        if let ExprKind::Ident(n) = &target.kind {
            // try to get type from accessible symbol or globals
            let ty = self.lookup_var(n, target.span).map(|s| s.ty.clone())
                .or_else(|| self.globals.get(n).map(|s| s.ty.clone()))
                .unwrap_or(Type::Void);
            TargetInfo { name: n.clone(), ty }
        } else {
            TargetInfo { name: "<expr>".into(), ty: Type::Void }
        }
    }

    fn validate_ptr_ref_target(&mut self, declared_ty: &Type, target: &Expr, span: Span, is_ptr: bool) {
        if let ExprKind::Ident(n) = &target.kind {
            let _kind_str = if is_ptr { "pointer" } else { "reference" };
            // Global variable targets: accessible per global visibility rules, may be targeted from local scopes.
            if let Some(gsym) = self.globals.get(n).cloned() {
                if !types_exact_eq(declared_ty, &gsym.ty) {
                    self.err(span, crate::messages::sema_invalid_ptr_ref_target_type(n, &format!("{:?}", gsym.ty), &format!("{:?}", declared_ty)));
                }
                return;
            }
            // Local/ordinary target must exist in the exact same scope as the pointer/reference handle.
            if let Some(sym) = self.find_symbol_in_current_scope(n).cloned() {
                // disallow taking ptr/ref to another ptr/ref handle as "target variable"? target should be a variable
                if !types_exact_eq(declared_ty, &sym.ty) {
                    self.err(span, crate::messages::sema_invalid_ptr_ref_target_type(n, &format!("{:?}", sym.ty), &format!("{:?}", declared_ty)));
                }
                return;
            }
            if self.is_declared_in_outer_scope(n) {
                // cannot access ordinary outer-scope variable (and thus cannot form same-scope target)
                self.err_note(target.span, crate::messages::sema_invalid_ptr_ref_target(n), crate::messages::sema_invalid_ptr_ref_target_note().to_string());
            } else {
                self.err_note(target.span, crate::messages::sema_invalid_ptr_ref_target(n), crate::messages::sema_invalid_ptr_ref_target_note().to_string());
            }
        } else {
            self.err(target.span, crate::messages::sema_invalid_ptr_ref_target_expect_ident().to_string());
        }
    }

    fn validate_unptr_unref(&mut self, name: &str, ty: &Type, target: &Expr, span: Span, is_ptr: bool) {
        let cur_depth = self.scopes.len();
        if cur_depth == 0 {
            self.err(span, crate::messages::sema_cannot_destroy_outside_scope(if is_ptr {"pointer"} else {"reference"}, name));
            return;
        }
        let scope_idx = cur_depth - 1;
        if self.globals.contains_key(name) && !self.scopes[scope_idx].vars.contains_key(name) {
            // Global variables cannot be destroyed using unptr/unref.
            self.err(span, crate::messages::sema_not_a_pointer_or_ref(name, if is_ptr {"pointer"} else {"reference"}));
            return;
        }
        let Some(sym_snapshot) = self.scopes[scope_idx].vars.get(name).cloned() else {
            self.err(span, crate::messages::sema_cannot_destroy_not_found(if is_ptr {"pointer"} else {"reference"}, name));
            return;
        };
        let mut destroy_now = false;
        match (&sym_snapshot.kind, is_ptr) {
            (SymKind::Ptr { target: tinfo, destroyed, .. }, true) => {
                let expected_ptr_ty = Type::Ptr(Box::new(ty.clone()));
                if !types_exact_eq(&sym_snapshot.ty, &expected_ptr_ty) {
                    self.err(span, crate::messages::sema_unptr_type_mismatch(name, &format!("{:?}", sym_snapshot.ty), &format!("{:?}", expected_ptr_ty)));
                }
                if let ExprKind::Ident(tn) = &target.kind {
                    if &tinfo.name != tn { self.err(span, crate::messages::sema_unptr_target_mismatch(name, &tinfo.name, tn)); }
                } else { self.err(target.span, crate::messages::sema_unptr_target_expect_ident().to_string()); }
                if *destroyed { self.err(span, crate::messages::sema_ptr_already_destroyed(name)); }
                else { destroy_now = true; }
            }
            (SymKind::Ref { target: tinfo, destroyed, .. }, false) => {
                let expected_ref_ty = Type::Ref(Box::new(ty.clone()));
                if !types_exact_eq(&sym_snapshot.ty, &expected_ref_ty) {
                    self.err(span, crate::messages::sema_unref_type_mismatch(name, &format!("{:?}", sym_snapshot.ty), &format!("{:?}", expected_ref_ty)));
                }
                if let ExprKind::Ident(tn) = &target.kind {
                    if &tinfo.name != tn { self.err(span, crate::messages::sema_unref_target_mismatch(name, &tinfo.name, tn)); }
                } else { self.err(target.span, crate::messages::sema_unref_target_expect_ident().to_string()); }
                if *destroyed { self.err(span, crate::messages::sema_ref_already_destroyed(name)); }
                else { destroy_now = true; }
            }
            (SymKind::Ptr {..}, false) => { self.err(span, crate::messages::sema_wrong_destroy_use_unptr(name)); }
            (SymKind::Ref {..}, true) => { self.err(span, crate::messages::sema_wrong_destroy_use_unref(name)); }
            _ => { self.err(span, crate::messages::sema_not_a_pointer_or_ref(name, if is_ptr {"pointer"} else {"reference"})); }
        }
        if destroy_now {
            if let Some(sym) = self.scopes[scope_idx].vars.get_mut(name) {
                match &mut sym.kind {
                    SymKind::Ptr { destroyed, .. } | SymKind::Ref { destroyed, .. } => *destroyed = true,
                    _ => {}
                }
            }
        }
    }

    fn check_expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Ident(name) => {
                if self.funcs.contains_key(name) {
                    // function name; valid as callee/identifier in supported contexts
                } else if !self.is_accessible(name) {
                    if self.globals.contains_key(name) { /* ok */ }
                    else if self.is_declared_in_outer_scope(name) {
                        self.err_note(e.span, crate::messages::sema_var_not_accessible_nested(name), crate::messages::sema_var_not_accessible_nested_note().to_string());
                    } else {
                        self.err(e.span, crate::messages::sema_undefined_var(name));
                    }
                } else {
                    if let Some(sym) = self.lookup_var(name, e.span) {
                        if !sym.initialized {
                            self.err(e.span, crate::messages::sema_used_before_assignment(name));
                        }
                    }
                    self.mark_used(name);
                }
            }
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Char(_) => {}
            ExprKind::Array(elems) => {
                for el in elems { self.check_expr(el); }
                // check all same type
                if let Some(first_t) = elems.first().and_then(|e| self.infer_expr_type(e)) {
                    for el in elems.iter().skip(1) {
                        if let Some(t) = self.infer_expr_type(el) { self.check_type_compat(&first_t, &t, Some(el), el.span, "array element"); }
                    }
                }
            }
            ExprKind::Index(base, idx) => { self.check_expr(base); self.check_expr(idx); }
            ExprKind::Call(callee, args) => {
                self.check_expr(callee);
                for a in args { self.check_expr(a); }
                self.check_call(callee, args, e.span);
            }
            ExprKind::Member(_, _) => { /* module access - handled specially */ }
            ExprKind::Binary(l, op, r) => {
                self.check_expr(l); self.check_expr(r);
                self.check_binary(l, op, r, e.span);
            }
            ExprKind::Unary(op, inner) => { self.check_expr(inner); self.check_unary(op, inner, e.span); }
            ExprKind::Assign(l, r) => {
                self.check_expr(r);
                self.check_assign(l, r, e.span);
            }
            ExprKind::Cast(inner, to) => {
                self.check_expr(inner);
                if let Some(from) = self.infer_expr_type(inner) {
                    if !valid_cast(&from, to) {
                        self.err(e.span, crate::messages::sema_invalid_cast(&format!("{:?}", from), &format!("{:?}", to)));
                    }
                }
            }
            ExprKind::InterpolatedString(parts) => {
                for p in parts { if let InterpPart::Expr(ex) = p { self.check_expr(ex); } }
            }
            ExprKind::Group(inner) => { self.check_expr(inner); }
        }
    }

    fn is_declared_in_outer_scope(&self, name: &str) -> bool {
        let cur = self.scopes.len();
        for (i, scope) in self.scopes.iter().enumerate() {
            if scope.vars.contains_key(name) && i + 1 < cur { return true; }
        }
        false
    }

    fn mark_used(&mut self, name: &str) {
        let cur_depth = self.scopes.len();
        if cur_depth > 0 {
            let idx = cur_depth - 1;
            if let Some(sym) = self.scopes[idx].vars.get_mut(name) {
                match &mut sym.kind {
                    SymKind::Ptr { used, .. } | SymKind::Ref { used, .. } => { *used = true; return; }
                    _ => {}
                }
            }
        }
        // if declared in outer scope it's not accessible for ordinary vars; globals aren't ptr/ref handles
    }

    fn find_symbol_in_current_scope(&self, name: &str) -> Option<&Symbol> {
        let cur_depth = self.scopes.len();
        if cur_depth == 0 { return None; }
        self.scopes[cur_depth - 1].vars.get(name)
    }

    fn check_assign(&mut self, lhs: &Expr, rhs: &Expr, span: Span) {
        match &lhs.kind {
            ExprKind::Ident(name) => {
                let rhs_ty = self.infer_expr_type(rhs);
                if self.globals.contains_key(name) {
                    let (is_const, ty) = {
                        let sym = self.globals.get(name).unwrap();
                        (sym.is_const, sym.ty.clone())
                    };
                    if is_const { self.err(lhs.span, crate::messages::sema_cannot_assign_const(name)); }
                    let target_ty = match &ty { Type::Ref(inner) => (**inner).clone(), t => t.clone() };
                    if let Some(rt) = rhs_ty { self.check_type_compat(&target_ty, &rt, Some(rhs), span, "assignment"); }
                    return;
                }
                let cur_depth = self.scopes.len();
                if cur_depth == 0 {
                    // allow implicit for-init style declaration of undeclared name? handled elsewhere
                    self.err(lhs.span, crate::messages::sema_undefined_var(name));
                    return;
                }
                let scope_idx = cur_depth - 1;
                if let Some(sym) = self.scopes[scope_idx].vars.get(name).cloned() {
                    if sym.is_const { self.err(lhs.span, crate::messages::sema_cannot_assign_const(name)); }
                    let target_ty = match &sym.ty { Type::Ref(inner) => (**inner).clone(), _ => sym.ty.clone() };
                    if let Some(rt) = rhs_ty { self.check_type_compat(&target_ty, &rt, Some(rhs), span, "assignment"); }
                    if let Some(s) = self.scopes[scope_idx].vars.get_mut(name) {
                        s.initialized = true;
                        match &mut s.kind {
                            SymKind::Ref { used, .. } => *used = true, // assigning through ref modifies target (meaningful use)
                            _ => {}
                        }
                    }
                    return;
                }
                if self.is_declared_in_outer_scope(name) {
                    self.err_note(lhs.span, crate::messages::sema_var_not_accessible_nested(name), crate::messages::sema_var_not_accessible_nested_note().to_string());
                } else {
                    self.err(lhs.span, crate::messages::sema_undefined_var(name));
                }
            }
            ExprKind::Index(base, idx) => {
                self.check_expr(base); self.check_expr(idx);
                if let Some(bt) = self.infer_expr_type(base) {
                    if let Some(et) = element_type(&bt) {
                        if let Some(rt) = self.infer_expr_type(rhs) { self.check_type_compat(&et, &rt, Some(rhs), span, "assignment"); }
                    }
                }
            }
            _ => { self.err(lhs.span, crate::messages::sema_invalid_assign_target().to_string()); }
        }
    }

    fn check_binary(&mut self, l: &Expr, op: &BinOp, r: &Expr, span: Span) {
        let lt = self.infer_expr_type(l);
        let rt = self.infer_expr_type(r);
        if let (Some(lt), Some(rt)) = (lt, rt) {
            match op {
                BinOp::Add|BinOp::Sub|BinOp::Mul|BinOp::Div|BinOp::Mod => {
                    let ok = is_numeric(&lt) && is_numeric(&rt) && (types_exact_eq(&lt, &rt) || types_compatible(&lt, &rt, Some(r)) || types_compatible(&rt, &lt, Some(l)));
                    if !ok {
                        self.err(span, crate::messages::sema_arith_type_mismatch(&format!("{:?}", lt), &format!("{:?}", rt)));
                    }
                }
                BinOp::Eq|BinOp::Ne|BinOp::Lt|BinOp::Le|BinOp::Gt|BinOp::Ge => {
                    let ok = types_exact_eq(&lt, &rt) || types_compatible(&lt, &rt, Some(r)) || types_compatible(&rt, &lt, Some(l));
                    if !ok {
                        self.err(span, crate::messages::sema_cmp_type_mismatch(&format!("{:?}", lt), &format!("{:?}", rt)));
                    }
                }
                BinOp::And|BinOp::Or => {
                    if lt != Type::Bool || rt != Type::Bool {
                        self.err(span, crate::messages::sema_logical_bool_required().to_string());
                    }
                }
            }
        }
    }
    fn check_unary(&mut self, op: &UnOp, inner: &Expr, span: Span) {
        if let Some(t) = self.infer_expr_type(inner) {
            match op {
                UnOp::Neg => { if !is_numeric(&t) { self.err(span, crate::messages::sema_neg_numeric_required().to_string()); } }
                UnOp::Not => { if t != Type::Bool { self.err(span, crate::messages::sema_not_bool_required().to_string()); } }
            }
        }
    }

    fn check_call(&mut self, callee: &Expr, args: &[Expr], _span: Span) {
        // resolve function signature if possible
        if let ExprKind::Ident(name) = &callee.kind {
            if name == "printf" || name == "input" { return; }
            if let Some(sig) = self.funcs.get(name).cloned() {
                if sig.params.len() != args.len() {
                    self.err(callee.span, crate::messages::sema_func_arity(name, sig.params.len(), args.len()));
                } else {
                    for (p,a) in sig.params.iter().zip(args.iter()) {
                        if let Some(at) = self.infer_expr_type(a) { self.check_type_compat(p, &at, Some(a), a.span, "function argument"); }
                    }
                }
                return;
            }
        }
        if let ExprKind::Member(obj, method) = &callee.kind {
            if let ExprKind::Ident(m) = &obj.kind {
                if m == "io" { return; }
                let key = format!("{}.{}", m, method);
                if let Some(sig) = self.module_funcs.get(&key).cloned() {
                    if sig.params.len() != args.len() {
                        self.err(callee.span, crate::messages::sema_func_arity(&key, sig.params.len(), args.len()));
                    } else {
                        for (p,a) in sig.params.iter().zip(args.iter()) {
                            if let Some(at) = self.infer_expr_type(a) { self.check_type_compat(p, &at, Some(a), a.span, "function argument"); }
                        }
                    }
                }
                return;
            }
        }
    }

    fn infer_expr_type(&self, e: &Expr) -> Option<Type> {
        match &e.kind {
            ExprKind::Int(_) => Some(Type::Int32),
            ExprKind::Float(_) => Some(Type::Float64),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Str(_) | ExprKind::InterpolatedString(_) => Some(Type::String),
            ExprKind::Char(_) => Some(Type::Char),
            ExprKind::Ident(name) => self.lookup_var(name, e.span).map(|s| match &s.kind {
                SymKind::Ref { .. } => if let Type::Ref(inner) = &s.ty { (**inner).clone() } else { s.ty.clone() },
                _ => s.ty.clone(),
            }),
            ExprKind::Array(elems) => {
                let inner = elems.first().and_then(|e| self.infer_expr_type(e))?;
                Some(Type::Array(Box::new(inner)))
            }
            ExprKind::Index(base, _) => element_type(&self.infer_expr_type(base)?),
            ExprKind::Call(callee, _) => {
                if let ExprKind::Ident(name) = &callee.kind { return self.funcs.get(name).map(|s| s.ret.clone()); }
                if let ExprKind::Member(obj, method) = &callee.kind {
                    if let ExprKind::Ident(m) = &obj.kind {
                        if m == "io" && method == "input" { return Some(Type::String); }
                        let key = format!("{}.{}", m, method);
                        if let Some(sig) = self.module_funcs.get(&key) { return Some(sig.ret.clone()); }
                    }
                }
                None
            }
            ExprKind::Member(_,_) => None,
            ExprKind::Binary(l, op, _) => match op {
                BinOp::Eq|BinOp::Ne|BinOp::Lt|BinOp::Le|BinOp::Gt|BinOp::Ge|BinOp::And|BinOp::Or => Some(Type::Bool),
                _ => self.infer_expr_type(l),
            },
            ExprKind::Unary(UnOp::Not, _) => Some(Type::Bool),
            ExprKind::Unary(UnOp::Neg, inner) => self.infer_expr_type(inner),
            ExprKind::Assign(l, _) => self.infer_expr_type(l),
            ExprKind::Cast(_, t) => Some(t.clone()),
            ExprKind::Group(inner) => self.infer_expr_type(inner),
        }
    }
}

fn element_type(t: &Type) -> Option<Type> {
    match t { Type::Array(inner) | Type::Ptr(inner) => Some((**inner).clone()), _ => None }
}

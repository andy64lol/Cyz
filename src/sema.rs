use crate::ast::*;
use crate::diagnostics::{render_error, render_warning, Span};
use crate::{lexer, parser};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct Symbol {
    /// Unique declaration id, used by the path-sensitive data-flow analysis.
    id: usize,
    ty: Type,
    is_const: bool,
    is_global: bool,
    initialized: bool,
    decl_span: Span,
    kind: SymKind,
}

#[derive(Debug, Clone, PartialEq)]
enum SymKind {
    Var,
    Param,
    Ptr { target: TargetInfo, used: bool },
    Ref { target: TargetInfo, used: bool },
}

#[derive(Debug, Clone, PartialEq)]
struct TargetInfo {
    name: String,
    ty: Type,
    id: Option<usize>,
}

#[derive(Debug, Clone)]
struct FuncSig {
    ret: Type,
    params: Vec<Type>,
    #[allow(dead_code)]
    span: Span,
}

/// Path-sensitive state used for definite assignment and pointer/reference
/// lifetime checks.
#[derive(Clone, Debug)]
struct Flow {
    reachable: bool,
    initialized: HashSet<usize>,
    destroyed: HashSet<usize>,
    /// "Meaningfully used" is monotonic: a use on any path counts.
    used: HashSet<usize>,
}

impl Flow {
    fn new() -> Self {
        Self {
            reachable: true,
            initialized: HashSet::new(),
            destroyed: HashSet::new(),
            used: HashSet::new(),
        }
    }

    /// Combine two alternative control-flow paths. Only facts true on *all*
    /// reachable paths survive (intersection); unreachable paths are ignored.
    fn merge(a: &Flow, b: &Flow) -> Flow {
        if !a.reachable && !b.reachable {
            return Flow { reachable: false, initialized: HashSet::new(), destroyed: HashSet::new(), used: HashSet::new() };
        }
        if !a.reachable {
            return b.clone();
        }
        if !b.reachable {
            return a.clone();
        }
        Flow {
            reachable: true,
            initialized: a.initialized.intersection(&b.initialized).copied().collect(),
            destroyed: a.destroyed.intersection(&b.destroyed).copied().collect(),
            used: a.used.union(&b.used).copied().collect(),
        }
    }

    /// Facts valid after a loop that may execute zero times.
    fn merge_loop(entry: &Flow, after_iteration: &Flow) -> Flow {
        if !after_iteration.reachable {
            return entry.clone();
        }
        Flow {
            reachable: entry.reachable,
            initialized: entry.initialized.intersection(&after_iteration.initialized).copied().collect(),
            destroyed: entry.destroyed.intersection(&after_iteration.destroyed).copied().collect(),
            used: entry.used.union(&after_iteration.used).copied().collect(),
        }
    }
}

struct Scope {
    vars: HashMap<String, Symbol>,
    /// Pointer/reference names declared in this scope that must be destroyed.
    must_destroy: Vec<String>,
}

pub struct Analyzer<'a> {
    filename: &'a str,
    source: &'a str,
    base_dir: PathBuf,
    include_dirs: Vec<PathBuf>,
    globals: HashMap<String, Symbol>,
    funcs: HashMap<String, FuncSig>,
    /// Exported module functions addressed as `module.member`.
    module_funcs: HashMap<String, FuncSig>,
    /// Stems of every included module, for unknown-member diagnostics.
    module_names: HashSet<String>,
    module_paths: HashMap<String, PathBuf>,
    scopes: Vec<Scope>,
    errors: Vec<String>,
    warnings: Vec<String>,
    current_ret: Option<Type>,
    included: HashSet<PathBuf>,
    include_stack: Vec<PathBuf>,
    flow: Flow,
    next_id: usize,
}

impl<'a> Analyzer<'a> {
    fn new(filename: &'a str, source: &'a str, base_dir: PathBuf, include_dirs: Vec<PathBuf>) -> Self {
        let mut a = Self {
            filename,
            source,
            base_dir,
            include_dirs,
            globals: HashMap::new(),
            funcs: HashMap::new(),
            module_funcs: HashMap::new(),
            module_names: HashSet::new(),
            module_paths: HashMap::new(),
            scopes: Vec::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
            current_ret: None,
            included: HashSet::new(),
            include_stack: Vec::new(),
            flow: Flow::new(),
            next_id: 0,
        };
        // `io` is a compiler-provided module; `include io;` documents it, but
        // the built-in members remain available for compatibility.
        a.module_names.insert("io".to_string());
        a
    }

    fn alloc_id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn err(&mut self, span: Span, msg: impl Into<String>) {
        self.errors.push(render_error(self.filename, self.source, Some(span), &msg.into(), None));
    }
    fn err_note(&mut self, span: Span, msg: impl Into<String>, note: impl Into<String>) {
        self.errors.push(render_error(self.filename, self.source, Some(span), &msg.into(), Some(&note.into())));
    }
    fn warn_note(&mut self, span: Span, msg: impl Into<String>, note: impl Into<String>) {
        self.warnings.push(render_warning(self.filename, self.source, Some(span), &msg.into(), Some(&note.into())));
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope { vars: HashMap::new(), must_destroy: Vec::new() });
    }

    fn pop_scope(&mut self, end_span: Span) {
        let Some(scope) = self.scopes.pop() else { return; };
        if !self.flow.reachable {
            return;
        }
        for name in scope.must_destroy {
            let Some(sym) = scope.vars.get(&name).cloned() else { continue; };
            let (kind_str, used_flag) = match &sym.kind {
                SymKind::Ptr { used, .. } => ("pointer", *used),
                SymKind::Ref { used, .. } => ("reference", *used),
                _ => continue,
            };
            let destroyed = self.flow.destroyed.contains(&sym.id);
            let used = used_flag || self.flow.used.contains(&sym.id);
            let (dline, dcol) = crate::diagnostics::line_col(self.source, sym.decl_span.start);
            let note = crate::messages::sema_declared_here(self.filename, dline, dcol);
            if !destroyed {
                self.errors.push(render_error(self.filename, self.source, Some(end_span), &crate::messages::sema_must_destroy(kind_str, &name), Some(&note)));
            } else if !used {
                self.errors.push(render_error(self.filename, self.source, Some(end_span), &crate::messages::sema_ptr_ref_not_meaningfully_used(kind_str, &name), Some(&note)));
            }
        }
    }

    /// Called on `return`, which also leaves every enclosing scope. Ensures the
    /// current path destroyed and used its outstanding pointer/reference handles.
    fn check_pending_destroys(&mut self, span: Span) {
        let mut pending: Vec<(String, Symbol)> = Vec::new();
        for scope in &self.scopes {
            for name in &scope.must_destroy {
                if let Some(sym) = scope.vars.get(name) {
                    pending.push((name.clone(), sym.clone()));
                }
            }
        }
        for (name, sym) in pending {
            let (kind_str, used_flag) = match &sym.kind {
                SymKind::Ptr { used, .. } => ("pointer", *used),
                SymKind::Ref { used, .. } => ("reference", *used),
                _ => continue,
            };
            let destroyed = self.flow.destroyed.contains(&sym.id);
            let used = used_flag || self.flow.used.contains(&sym.id);
            let (dline, dcol) = crate::diagnostics::line_col(self.source, sym.decl_span.start);
            let note = crate::messages::sema_declared_here(self.filename, dline, dcol);
            if !destroyed {
                self.errors.push(render_error(self.filename, self.source, Some(span), &crate::messages::sema_destroy_not_all_paths(kind_str, &name), Some(&note)));
            } else if !used {
                self.errors.push(render_error(self.filename, self.source, Some(span), &crate::messages::sema_ptr_ref_not_meaningfully_used(kind_str, &name), Some(&note)));
            }
        }
    }

    fn make_global(&mut self, decl: &VarDecl) -> Symbol {
        Symbol {
            id: self.alloc_id(),
            ty: decl.ty.clone(),
            is_const: decl.is_const,
            is_global: true,
            initialized: decl.init.is_some(),
            decl_span: decl.span,
            kind: SymKind::Var,
        }
    }

    fn declare_global(&mut self, decl: &VarDecl) {
        if self.globals.contains_key(&decl.name) || self.funcs.contains_key(&decl.name) {
            self.err(decl.span, crate::messages::sema_duplicate_global(&decl.name));
            return;
        }
        let sym = self.make_global(decl);
        self.globals.insert(decl.name.clone(), sym);
    }

    fn declare_include_global(&mut self, decl: &VarDecl) {
        if self.globals.contains_key(&decl.name) {
            return;
        }
        let sym = self.make_global(decl);
        self.globals.insert(decl.name.clone(), sym);
    }

    fn declare_local(&mut self, name: &str, ty: Type, is_const: bool, initialized: bool, span: Span, kind: SymKind) -> Option<usize> {
        let id = self.alloc_id();
        let must = matches!(kind, SymKind::Ptr { .. } | SymKind::Ref { .. });
        let scope = self.scopes.last_mut()?;
        if scope.vars.contains_key(name) {
            self.errors.push(render_error(self.filename, self.source, Some(span), &crate::messages::sema_duplicate_scope(name), None));
            return None;
        }
        scope.vars.insert(
            name.to_string(),
            Symbol { id, ty, is_const, is_global: false, initialized, decl_span: span, kind },
        );
        if must {
            scope.must_destroy.push(name.to_string());
        }
        Some(id)
    }

    // Lookup for reading/using a variable according to Cyz rules:
    // - explicit globals are visible everywhere
    // - ordinary variables are visible only in their exact declaration scope
    fn lookup_var(&self, name: &str, _span: Span) -> Option<&Symbol> {
        if let Some(scope) = self.scopes.last() {
            if let Some(sym) = scope.vars.get(name) {
                return Some(sym);
            }
        }
        self.globals.get(name)
    }

    fn find_symbol_in_current_scope(&self, name: &str) -> Option<&Symbol> {
        self.scopes.last().and_then(|s| s.vars.get(name))
    }

    fn is_accessible(&self, name: &str) -> bool {
        self.lookup_var(name, Span::default()).is_some()
    }

    fn is_declared_in_outer_scope(&self, name: &str) -> bool {
        let cur = self.scopes.len();
        if cur <= 1 {
            return false;
        }
        self.scopes[..cur - 1].iter().any(|s| s.vars.contains_key(name))
    }

    fn is_initialized(&self, sym: &Symbol) -> bool {
        if sym.is_global {
            sym.initialized || self.flow.initialized.contains(&sym.id)
        } else {
            matches!(sym.kind, SymKind::Param) || self.flow.initialized.contains(&sym.id)
        }
    }

    fn check_type_eq(&mut self, expected: &Type, got: &Type, span: Span, ctx: &str) {
        if !types_exact_eq(expected, got) {
            self.err_note(
                span,
                crate::messages::sema_type_mismatch(ctx, &format!("{:?}", expected), &format!("{:?}", got)),
                crate::messages::sema_no_implicit_conversions().to_string(),
            );
        }
    }

    fn check_type_compat(&mut self, expected: &Type, got: &Type, got_expr: Option<&Expr>, span: Span, ctx: &str) {
        if !types_compatible(expected, got, got_expr) {
            self.err_note(
                span,
                crate::messages::sema_type_mismatch(ctx, &format!("{:?}", expected), &format!("{:?}", got)),
                crate::messages::sema_no_implicit_conversions().to_string(),
            );
            return;
        }
        if let Some(expr) = got_expr {
            self.check_literal_range(expected, expr, span);
        }
    }

    fn check_literal_range(&mut self, expected: &Type, expr: &Expr, span: Span) {
        let Some(v) = const_int_eval(expr) else { return; };
        if is_integer(expected) {
            if is_unsigned(expected) && v < 0 {
                self.err(span, crate::messages::sema_unsigned_literal_negative(&v.to_string(), &format!("{:?}", expected)));
                return;
            }
            if let Some((min, max)) = int_bounds(expected) {
                if v < min || v > max {
                    self.err(span, crate::messages::sema_int_literal_out_of_range(&v.to_string(), &format!("{:?}", expected)));
                }
            }
        } else if matches!(expected, Type::Char) && !(0..=255).contains(&v) {
            self.err(span, crate::messages::sema_int_literal_out_of_range(&v.to_string(), "Char"));
        }
    }

    fn mark_used(&mut self, name: &str) {
        let Some(sym) = self.scopes.last().and_then(|s| s.vars.get(name)) else { return; };
        let id = sym.id;
        let is_handle = matches!(sym.kind, SymKind::Ptr { .. } | SymKind::Ref { .. });
        if !is_handle {
            return;
        }
        if let Some(sym) = self.scopes.last_mut().and_then(|s| s.vars.get_mut(name)) {
            match &mut sym.kind {
                SymKind::Ptr { used, .. } | SymKind::Ref { used, .. } => *used = true,
                _ => {}
            }
        }
        self.flow.used.insert(id);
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
    if e == g {
        return true;
    }
    // Integer literals and constant integer expressions may be used in any
    // explicitly typed integer context; range checking happens separately.
    if let Some(expr) = got_expr {
        if is_integer(&e) && const_int_eval(expr).is_some() {
            return true;
        }
        if matches!(e, Type::Float32 | Type::Float64) {
            if let ExprKind::Float(_) = expr.kind {
                return true;
            }
            if let ExprKind::Unary(UnOp::Neg, inner) = &expr.kind {
                if let ExprKind::Float(_) = inner.kind {
                    return true;
                }
            }
        }
    }
    false
}

fn is_numeric(t: &Type) -> bool {
    matches!(
        t,
        Type::Int8
            | Type::Int16
            | Type::Int32
            | Type::Int64
            | Type::Int128
            | Type::Uint8
            | Type::Uint16
            | Type::Uint32
            | Type::Uint64
            | Type::Uint128
            | Type::Float32
            | Type::Float64
    )
}

fn is_integer(t: &Type) -> bool {
    matches!(
        t,
        Type::Int8
            | Type::Int16
            | Type::Int32
            | Type::Int64
            | Type::Int128
            | Type::Uint8
            | Type::Uint16
            | Type::Uint32
            | Type::Uint64
            | Type::Uint128
    )
}

fn is_unsigned(t: &Type) -> bool {
    matches!(t, Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128)
}

fn int_bounds(t: &Type) -> Option<(i128, i128)> {
    Some(match t {
        Type::Int8 => (i8::MIN as i128, i8::MAX as i128),
        Type::Int16 => (i16::MIN as i128, i16::MAX as i128),
        Type::Int32 => (i32::MIN as i128, i32::MAX as i128),
        Type::Int64 => (i64::MIN as i128, i64::MAX as i128),
        Type::Int128 => (i128::MIN, i128::MAX),
        Type::Uint8 => (0, u8::MAX as i128),
        Type::Uint16 => (0, u16::MAX as i128),
        Type::Uint32 => (0, u32::MAX as i128),
        Type::Uint64 => (0, u64::MAX as i128),
        Type::Uint128 => (0, i128::MAX),
        _ => return None,
    })
}

fn const_int_eval(e: &Expr) -> Option<i128> {
    match &e.kind {
        ExprKind::Int(v) => Some(*v),
        ExprKind::Group(inner) => const_int_eval(inner),
        ExprKind::Unary(UnOp::Neg, inner) => const_int_eval(inner)?.checked_neg(),
        ExprKind::Binary(l, op, r) => {
            let a = const_int_eval(l)?;
            let b = const_int_eval(r)?;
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
        ExprKind::Cast(inner, ty) if is_integer(ty) => {
            let v = const_int_eval(inner)?;
            match ty {
                Type::Int8 => Some(v as i8 as i128),
                Type::Int16 => Some(v as i16 as i128),
                Type::Int32 => Some(v as i32 as i128),
                Type::Int64 => Some(v as i64 as i128),
                Type::Uint8 => Some(v as u8 as i128),
                Type::Uint16 => Some(v as u16 as i128),
                Type::Uint32 => Some(v as u32 as i128),
                Type::Uint64 => Some(v as u64 as i128),
                _ => Some(v),
            }
        }
        _ => None,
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

fn valid_cast(from: &Type, to: &Type) -> bool {
    if types_exact_eq(from, to) {
        return true;
    }
    if is_numeric(from) && is_numeric(to) {
        return true;
    }
    if (matches!(from, Type::Char) && is_integer(to)) || (is_integer(from) && matches!(to, Type::Char)) {
        return true;
    }
    if matches!(from, Type::Bool) && is_integer(to) {
        return true;
    }
    if is_integer(from) && matches!(to, Type::Bool) {
        return true;
    }
    false
}

impl<'a> Analyzer<'a> {
    fn load_includes(&mut self, program: &Program, dir: &Path) {
        for item in &program.items {
            if let Item::Include(name, span) = item {
                self.load_include(name, dir, *span);
            }
        }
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

    fn load_include(&mut self, name: &str, dir: &Path, span: Span) {
        let Some(path) = self.resolve_include_path(name, dir) else {
            // Code generation reports a user-facing error for missing includes.
            return;
        };
        let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if self.include_stack.contains(&canon) {
            // Cycle: code generation reports it with the full chain.
            return;
        }
        if !self.included.insert(canon.clone()) {
            return;
        }
        let src = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(_) => return,
        };
        let toks = match lexer::lex(&src) {
            Ok(t) => t,
            Err(_) => return,
        };
        let prog = match parser::parse(&toks) {
            Ok(p) => p,
            Err(_) => return,
        };
        let subdir = path.parent().unwrap_or(dir).to_path_buf();
        let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name).to_string();

        if let Some(prev) = self.module_paths.get(&stem) {
            if prev != &canon {
                self.err(span, crate::messages::codegen_module_name_collision(&stem, &canon.display().to_string()));
            }
        } else {
            self.module_paths.insert(stem.clone(), canon.clone());
        }
        self.module_names.insert(stem.clone());

        let mut exports: HashSet<String> = HashSet::new();
        for it in &prog.items {
            if let Item::Export(n, _) = it {
                exports.insert(n.clone());
            }
        }

        for it in &prog.items {
            match it {
                Item::Function(f) => {
                    // Non-exported module functions are private: they are not
                    // callable from the importer. Exported functions are
                    // addressed as `module.name`.
                    if exports.contains(&f.name) {
                        let sig = FuncSig {
                            ret: f.ret_type.clone(),
                            params: f.params.iter().map(|p| p.0.clone()).collect(),
                            span: f.span,
                        };
                        self.module_funcs.insert(format!("{}.{}", stem, f.name), sig);
                    }
                }
                Item::GlobalVar(v) => self.declare_include_global(v),
                Item::VarDecl(v) if v.is_global => self.declare_include_global(v),
                _ => {}
            }
        }

        self.include_stack.push(canon);
        self.load_includes(&prog, &subdir);
        self.include_stack.pop();
    }
}

pub fn analyze(program: &Program, filename: &str, source: &str, include_dirs: &[PathBuf]) -> Result<(), String> {
    let base_dir = Path::new(filename).parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut a = Analyzer::new(filename, source, base_dir.clone(), include_dirs.to_vec());
    a.load_includes(program, &base_dir);

    // First pass: collect function signatures and explicit globals so forward
    // references work within the file.
    for item in &program.items {
        match item {
            Item::Function(f) => {
                if a.funcs.contains_key(&f.name) || a.globals.contains_key(&f.name) {
                    a.err(f.span, crate::messages::sema_duplicate_decl(&f.name));
                } else {
                    a.funcs.insert(
                        f.name.clone(),
                        FuncSig { ret: f.ret_type.clone(), params: f.params.iter().map(|p| p.0.clone()).collect(), span: f.span },
                    );
                }
            }
            Item::GlobalVar(v) => a.declare_global(v),
            Item::VarDecl(v) if v.is_global => a.declare_global(v),
            _ => {}
        }
    }

    a.push_scope(); // top-level ordinary scope
    for item in &program.items {
        if let Item::VarDecl(v) = item {
            if !v.is_global {
                let inited = v.init.is_some();
                a.declare_local(&v.name, v.ty.clone(), v.is_const, inited, v.span, SymKind::Var);
            }
        }
    }

    for item in &program.items {
        match item {
            Item::GlobalVar(v) => a.analyze_global_var(v),
            Item::VarDecl(v) => a.analyze_var_decl_item(v),
            Item::Function(f) => a.analyze_function(f),
            Item::Stmt(s) => a.analyze_stmt(s),
            Item::Include(_, _) | Item::Export(_, _) => {}
        }
    }

    let top_end = program
        .items
        .last()
        .map(|i| match i {
            Item::Function(f) => f.span,
            Item::GlobalVar(v) => v.span,
            Item::VarDecl(v) => v.span,
            Item::Stmt(s) => s.span(),
            Item::Include(_, s) => *s,
            Item::Export(_, s) => *s,
        })
        .unwrap_or(Span::default());
    a.pop_scope(top_end);

    for warning in &a.warnings {
        eprintln!("{}", warning);
    }

    if a.errors.is_empty() {
        Ok(())
    } else {
        Err(a.errors.join("\n"))
    }
}

impl<'a> Analyzer<'a> {
    fn analyze_global_var(&mut self, v: &VarDecl) {
        if let Some(init) = &v.init {
            self.check_expr(init);
            if let Some(t) = self.infer_expr_type(init) {
                self.check_type_compat(&v.ty, &t, Some(init), init.span, "global initializer");
            }
        }
        if v.init.is_some() {
            if let Some(g) = self.globals.get_mut(&v.name) {
                g.initialized = true;
            }
        }
    }

    fn analyze_var_decl_item(&mut self, v: &VarDecl) {
        if v.is_global {
            return self.analyze_global_var(v);
        }
        if let Some(init) = &v.init {
            self.check_expr(init);
            if let Some(t) = self.infer_expr_type(init) {
                self.check_type_compat(&v.ty, &t, Some(init), init.span, "variable initializer");
            }
        }
        let id = self.find_symbol_in_current_scope(&v.name).map(|s| s.id);
        if v.init.is_some() {
            if let Some(id) = id {
                self.flow.initialized.insert(id);
            }
        }
        if let Some(sym) = self.scopes.last_mut().and_then(|s| s.vars.get_mut(&v.name)) {
            sym.initialized = v.init.is_some();
        }
    }

    fn analyze_function(&mut self, f: &Function) {
        let prev_ret = self.current_ret.clone();
        let prev_flow = std::mem::replace(&mut self.flow, Flow::new());
        self.current_ret = Some(f.ret_type.clone());
        self.push_scope();
        for (ty, name, sp) in &f.params {
            if let Some(id) = self.declare_local(name, ty.clone(), false, true, *sp, SymKind::Param) {
                self.flow.initialized.insert(id);
            }
        }
        self.analyze_block_stmts(&f.body);
        self.pop_scope(f.span);
        self.current_ret = prev_ret;
        self.flow = prev_flow;
    }

    fn analyze_block_stmts(&mut self, stmts: &[Stmt]) {
        let mut unreachable_reported = false;
        for s in stmts {
            if !self.flow.reachable {
                if !unreachable_reported {
                    self.warn_note(s.span(), crate::messages::sema_unreachable_code(), crate::messages::sema_unreachable_code_note());
                    unreachable_reported = true;
                }
                continue;
            }
            self.analyze_stmt(s);
        }
    }

    fn analyze_stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::VarDecl(v) => {
                if v.is_global {
                    if !self.globals.contains_key(&v.name) {
                        self.declare_global(v);
                    }
                    if let Some(init) = &v.init {
                        self.check_expr(init);
                        if let Some(t) = self.infer_expr_type(init) {
                            self.check_type_compat(&v.ty, &t, Some(init), init.span, "variable initializer");
                        }
                    }
                    if v.init.is_some() {
                        if let Some(g) = self.globals.get_mut(&v.name) {
                            g.initialized = true;
                        }
                    }
                } else {
                    let id = self.declare_local(&v.name, v.ty.clone(), v.is_const, v.init.is_some(), v.span, SymKind::Var);
                    if let Some(init) = &v.init {
                        self.check_expr(init);
                        if let Some(t) = self.infer_expr_type(init) {
                            self.check_type_compat(&v.ty, &t, Some(init), init.span, "variable initializer");
                        }
                    }
                    if v.init.is_some() {
                        if let Some(id) = id {
                            self.flow.initialized.insert(id);
                        }
                    }
                }
            }
            Stmt::Expr(e) => self.check_expr(e),
            Stmt::Return(e, sp) => {
                if let Some(ret) = self.current_ret.clone() {
                    match e {
                        Some(ex) => {
                            self.check_expr(ex);
                            if let Some(t) = self.infer_expr_type(ex) {
                                self.check_type_compat(&ret, &t, Some(ex), ex.span, "return value");
                            }
                        }
                        None => {
                            if ret != Type::Void {
                                self.err(*sp, crate::messages::sema_missing_return(&format!("{:?}", ret)));
                            }
                        }
                    }
                } else {
                    self.err(*sp, crate::messages::sema_return_outside_function().to_string());
                }
                self.check_pending_destroys(*sp);
                self.flow.reachable = false;
            }
            Stmt::If { cond, then_body, else_body, span: _ } => {
                self.check_expr(cond);
                if let Some(t) = self.infer_expr_type(cond) {
                    self.check_type_eq(&Type::Bool, &t, cond.span, "if condition");
                }
                // Constant conditions only make one branch reachable.
                if let ExprKind::Bool(b) = cond.kind {
                    if b {
                        self.push_scope();
                        self.analyze_block_stmts(then_body);
                        self.pop_scope(then_body.last().map(|s| s.span()).unwrap_or(cond.span));
                    } else if let Some(eb) = else_body {
                        self.push_scope();
                        self.analyze_block_stmts(eb);
                        self.pop_scope(eb.last().map(|s| s.span()).unwrap_or(cond.span));
                    }
                    return;
                }
                let input = self.flow.clone();
                self.push_scope();
                self.analyze_block_stmts(then_body);
                self.pop_scope(then_body.last().map(|s| s.span()).unwrap_or(cond.span));
                let then_flow = self.flow.clone();
                self.flow = input.clone();
                if let Some(eb) = else_body {
                    self.push_scope();
                    self.analyze_block_stmts(eb);
                    self.pop_scope(eb.last().map(|s| s.span()).unwrap_or(cond.span));
                    let else_flow = self.flow.clone();
                    self.flow = Flow::merge(&then_flow, &else_flow);
                } else {
                    self.flow = Flow::merge(&then_flow, &input);
                }
            }
            Stmt::For { init, cond, post, body, span: _ } => {
                // The init clause runs in the enclosing scope (so an implicit
                // loop variable remains visible after the loop), while the body
                // is a block with its own scope.
                if let Some(init_stmt) = init {
                    if let Stmt::Expr(e) = init_stmt.as_ref() {
                        if let ExprKind::Assign(lhs, rhs) = &e.kind {
                            if let ExprKind::Ident(name) = &lhs.kind {
                                if !self.is_accessible(name) && !self.is_declared_in_outer_scope(name) {
                                    // Implicit int32 declaration, matching existing Cyz behaviour.
                                    self.check_expr(rhs);
                                    let id = self.declare_local(name, Type::Int32, false, true, lhs.span, SymKind::Var);
                                    if let Some(id) = id {
                                        self.flow.initialized.insert(id);
                                    }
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
                if let Some(cond) = cond {
                    self.check_expr(cond);
                    if let Some(t) = self.infer_expr_type(cond) {
                        self.check_type_eq(&Type::Bool, &t, cond.span, "for condition");
                    }
                }
                let entry = self.flow.clone();
                // Cyz loops do not create a scope: variables declared in the
                // body live in the enclosing scope (matching existing examples).
                self.analyze_block_stmts(body);
                let body_flow = self.flow.clone();
                // Check the post expression, but its effects are not guaranteed
                // to have happened before the loop is left.
                self.flow = body_flow.clone();
                if let Some(post) = post {
                    self.check_expr(post);
                }
                let after_iteration = self.flow.clone();
                self.flow = Flow::merge_loop(&entry, &after_iteration);
            }
            Stmt::Block(stmts, span) => {
                self.push_scope();
                self.analyze_block_stmts(stmts);
                self.pop_scope(*span);
            }
            Stmt::PtrDecl { ty, name, target, span } => {
                self.check_expr(target);
                self.validate_ptr_ref_target(ty, target, *span, true);
                let tinfo = self.extract_target_info(target);
                let id = self.alloc_id();
                if let Some(scope) = self.scopes.last_mut() {
                    if scope.vars.contains_key(name) {
                        self.errors.push(render_error(self.filename, self.source, Some(*span), &crate::messages::sema_duplicate_scope(name), None));
                    } else {
                        scope.vars.insert(
                            name.clone(),
                            Symbol {
                                id,
                                ty: Type::Ptr(Box::new(ty.clone())),
                                is_const: false,
                                is_global: false,
                                initialized: true,
                                decl_span: *span,
                                kind: SymKind::Ptr { target: tinfo, used: false },
                            },
                        );
                        scope.must_destroy.push(name.clone());
                        self.flow.initialized.insert(id);
                    }
                }
            }
            Stmt::RefDecl { ty, name, target, span } => {
                self.check_expr(target);
                self.validate_ptr_ref_target(ty, target, *span, false);
                let tinfo = self.extract_target_info(target);
                let id = self.alloc_id();
                if let Some(scope) = self.scopes.last_mut() {
                    if scope.vars.contains_key(name) {
                        self.errors.push(render_error(self.filename, self.source, Some(*span), &crate::messages::sema_duplicate_scope(name), None));
                    } else {
                        scope.vars.insert(
                            name.clone(),
                            Symbol {
                                id,
                                ty: Type::Ref(Box::new(ty.clone())),
                                is_const: false,
                                is_global: false,
                                initialized: true,
                                decl_span: *span,
                                kind: SymKind::Ref { target: tinfo, used: false },
                            },
                        );
                        scope.must_destroy.push(name.clone());
                        self.flow.initialized.insert(id);
                    }
                }
            }
            Stmt::Unptr { ty, name, target, span } => {
                self.check_expr(target);
                if let Some(id) = self.validate_unptr_unref(name, ty, target, *span, true) {
                    self.flow.destroyed.insert(id);
                }
            }
            Stmt::Unref { ty, name, target, span } => {
                self.check_expr(target);
                if let Some(id) = self.validate_unptr_unref(name, ty, target, *span, false) {
                    self.flow.destroyed.insert(id);
                }
            }
        }
    }

    fn extract_target_info(&self, target: &Expr) -> TargetInfo {
        if let ExprKind::Ident(n) = &target.kind {
            let sym = self.lookup_var(n, target.span);
            TargetInfo {
                name: n.clone(),
                ty: sym.map(|s| s.ty.clone()).unwrap_or(Type::Void),
                id: sym.map(|s| s.id),
            }
        } else {
            TargetInfo { name: "<expr>".into(), ty: Type::Void, id: None }
        }
    }

    fn validate_ptr_ref_target(&mut self, declared_ty: &Type, target: &Expr, span: Span, is_ptr: bool) {
        let kind_str = if is_ptr { "pointer" } else { "reference" };
        if let ExprKind::Ident(n) = &target.kind {
            // Global variable targets: accessible per global visibility rules,
            // may be targeted from local scopes.
            if let Some(gsym) = self.globals.get(n).cloned() {
                if !types_exact_eq(declared_ty, &gsym.ty) {
                    self.err(span, crate::messages::sema_invalid_ptr_ref_target_type(n, &format!("{:?}", gsym.ty), &format!("{:?}", declared_ty)));
                }
                if !self.is_initialized(&gsym) {
                    self.err(target.span, crate::messages::sema_used_before_assignment(n));
                }
                return;
            }
            // Local/ordinary target must exist in the exact same scope as the
            // pointer/reference handle.
            if let Some(sym) = self.find_symbol_in_current_scope(n).cloned() {
                if !types_exact_eq(declared_ty, &sym.ty) {
                    self.err(span, crate::messages::sema_invalid_ptr_ref_target_type(n, &format!("{:?}", sym.ty), &format!("{:?}", declared_ty)));
                }
                if !self.is_initialized(&sym) {
                    self.err(target.span, crate::messages::sema_used_before_assignment(n));
                }
                if !matches!(sym.kind, SymKind::Var | SymKind::Param) {
                    self.err_note(span, crate::messages::sema_ptr_ref_same_scope(kind_str, &format!("{:?}", declared_ty), n), crate::messages::sema_invalid_ptr_ref_target_note().to_string());
                }
                return;
            }
            self.err_note(target.span, crate::messages::sema_invalid_ptr_ref_target(n), crate::messages::sema_invalid_ptr_ref_target_note().to_string());
        } else {
            self.err(target.span, crate::messages::sema_invalid_ptr_ref_target_expect_ident().to_string());
        }
    }

    fn validate_unptr_unref(&mut self, name: &str, ty: &Type, target: &Expr, span: Span, is_ptr: bool) -> Option<usize> {
        let cur_depth = self.scopes.len();
        if cur_depth == 0 {
            self.err(span, crate::messages::sema_cannot_destroy_outside_scope(if is_ptr { "pointer" } else { "reference" }, name));
            return None;
        }
        let scope_idx = cur_depth - 1;
        if self.globals.contains_key(name) && !self.scopes[scope_idx].vars.contains_key(name) {
            // Global variables cannot be destroyed using unptr/unref.
            self.err(span, crate::messages::sema_not_a_pointer_or_ref(name, if is_ptr { "pointer" } else { "reference" }));
            return None;
        }
        let Some(sym_snapshot) = self.scopes[scope_idx].vars.get(name).cloned() else {
            self.err(span, crate::messages::sema_cannot_destroy_not_found(if is_ptr { "pointer" } else { "reference" }, name));
            return None;
        };
        let already_destroyed = self.flow.destroyed.contains(&sym_snapshot.id);
        let mut result = None;
        match (&sym_snapshot.kind, is_ptr) {
            (SymKind::Ptr { target: tinfo, .. }, true) => {
                let expected_ptr_ty = Type::Ptr(Box::new(ty.clone()));
                if !types_exact_eq(&sym_snapshot.ty, &expected_ptr_ty) {
                    self.err(span, crate::messages::sema_unptr_type_mismatch(name, &format!("{:?}", sym_snapshot.ty), &format!("{:?}", expected_ptr_ty)));
                }
                if let ExprKind::Ident(tn) = &target.kind {
                    if &tinfo.name != tn {
                        self.err(span, crate::messages::sema_unptr_target_mismatch(name, &tinfo.name, tn));
                    }
                } else {
                    self.err(target.span, crate::messages::sema_unptr_target_expect_ident().to_string());
                }
                if already_destroyed {
                    self.err(span, crate::messages::sema_ptr_already_destroyed(name));
                } else {
                    result = Some(sym_snapshot.id);
                }
            }
            (SymKind::Ref { target: tinfo, .. }, false) => {
                let expected_ref_ty = Type::Ref(Box::new(ty.clone()));
                if !types_exact_eq(&sym_snapshot.ty, &expected_ref_ty) {
                    self.err(span, crate::messages::sema_unref_type_mismatch(name, &format!("{:?}", sym_snapshot.ty), &format!("{:?}", expected_ref_ty)));
                }
                if let ExprKind::Ident(tn) = &target.kind {
                    if &tinfo.name != tn {
                        self.err(span, crate::messages::sema_unref_target_mismatch(name, &tinfo.name, tn));
                    }
                } else {
                    self.err(target.span, crate::messages::sema_unref_target_expect_ident().to_string());
                }
                if already_destroyed {
                    self.err(span, crate::messages::sema_ref_already_destroyed(name));
                } else {
                    result = Some(sym_snapshot.id);
                }
            }
            (SymKind::Ptr { .. }, false) => self.err(span, crate::messages::sema_wrong_destroy_use_unptr(name)),
            (SymKind::Ref { .. }, true) => self.err(span, crate::messages::sema_wrong_destroy_use_unref(name)),
            _ => self.err(span, crate::messages::sema_not_a_pointer_or_ref(name, if is_ptr { "pointer" } else { "reference" })),
        }
        result
    }

    fn check_expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Ident(name) => {
                if self.funcs.contains_key(name) {
                    return;
                }
                if let Some(sym) = self.lookup_var(name, e.span) {
                    if !self.is_initialized(sym) {
                        self.err(e.span, crate::messages::sema_used_before_assignment(name));
                    }
                    self.mark_used(name);
                } else if self.is_declared_in_outer_scope(name) {
                    self.err_note(e.span, crate::messages::sema_var_not_accessible_nested(name), crate::messages::sema_var_not_accessible_nested_note().to_string());
                } else {
                    self.err(e.span, crate::messages::sema_undefined_var(name));
                }
            }
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Char(_) => {}
            ExprKind::Array(elems) => {
                for el in elems {
                    self.check_expr(el);
                }
                if let Some(first_t) = elems.first().and_then(|e| self.infer_expr_type(e)) {
                    for el in elems.iter().skip(1) {
                        if let Some(t) = self.infer_expr_type(el) {
                            self.check_type_compat(&first_t, &t, Some(el), el.span, "array element");
                        }
                    }
                }
            }
            ExprKind::Index(base, idx) => {
                self.check_expr(base);
                self.check_expr(idx);
                self.check_index(base, idx, e.span);
            }
            ExprKind::Call(callee, args) => {
                for a in args {
                    self.check_expr(a);
                }
                if !matches!(callee.kind, ExprKind::Ident(_) | ExprKind::Member(_, _)) {
                    self.check_expr(callee);
                }
                self.check_call(callee, args, e.span);
            }
            ExprKind::Member(obj, field) => {
                self.check_member(obj, field, e.span);
            }
            ExprKind::Binary(l, op, r) => {
                self.check_expr(l);
                self.check_expr(r);
                self.check_binary(l, op, r, e.span);
            }
            ExprKind::Unary(op, inner) => {
                self.check_expr(inner);
                self.check_unary(op, inner, e.span);
            }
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
                for p in parts {
                    if let InterpPart::Expr(ex) = p {
                        self.check_expr(ex);
                    }
                }
            }
            ExprKind::Group(inner) => self.check_expr(inner),
        }
    }

    fn check_index(&mut self, base: &Expr, idx: &Expr, span: Span) {
        if let Some(bt) = self.infer_expr_type(base) {
            match bt {
                Type::Array(_) => {
                    if let Some(it) = self.infer_expr_type(idx) {
                        if !is_integer(&it) {
                            self.err(span, crate::messages::sema_index_type(&format!("{:?}", it)));
                        }
                    }
                }
                other => self.err(span, crate::messages::sema_index_not_indexable(&format!("{:?}", other))),
            }
        }
    }

    fn check_member(&mut self, obj: &Expr, field: &str, span: Span) {
        if field == "len" {
            if let Some(Type::Array(_)) = self.infer_expr_type(obj) {
                self.check_expr(obj);
                return;
            }
        }
        if let ExprKind::Ident(m) = &obj.kind {
            if self.lookup_var(m, obj.span).is_some() {
                self.err(span, crate::messages::sema_member_unknown(field));
                return;
            }
            if self.module_names.contains(m) {
                let known = self.module_funcs.contains_key(&format!("{}.{}", m, field))
                    || (m == "io" && (field == "printf" || field == "input"));
                if !known {
                    self.err(span, crate::messages::sema_module_unknown_member(m, field));
                }
                return;
            }
        }
        self.check_expr(obj);
        self.err(span, crate::messages::sema_member_unknown(field));
    }

    fn check_assign(&mut self, lhs: &Expr, rhs: &Expr, span: Span) {
        let rhs_ty = self.infer_expr_type(rhs);
        match &lhs.kind {
            ExprKind::Ident(name) => {
                if self.globals.contains_key(name) && self.find_symbol_in_current_scope(name).is_none() {
                    let (id, is_const, ty) = {
                        let sym = self.globals.get(name).unwrap();
                        (sym.id, sym.is_const, sym.ty.clone())
                    };
                    if is_const {
                        self.err(lhs.span, crate::messages::sema_cannot_assign_const(name));
                    }
                    let target_ty = match &ty {
                        Type::Ref(inner) | Type::Ptr(inner) => (**inner).clone(),
                        t => t.clone(),
                    };
                    if let Some(rt) = rhs_ty {
                        self.check_type_compat(&target_ty, &rt, Some(rhs), span, "assignment");
                    }
                    self.flow.initialized.insert(id);
                    return;
                }
                let Some(sym) = self.find_symbol_in_current_scope(name).cloned() else {
                    if self.is_declared_in_outer_scope(name) {
                        self.err_note(lhs.span, crate::messages::sema_var_not_accessible_nested(name), crate::messages::sema_var_not_accessible_nested_note().to_string());
                    } else {
                        self.err(lhs.span, crate::messages::sema_undefined_var(name));
                    }
                    return;
                };
                if sym.is_const {
                    self.err(lhs.span, crate::messages::sema_cannot_assign_const(name));
                }
                let target_ty = match &sym.ty {
                    Type::Ref(inner) | Type::Ptr(inner) => (**inner).clone(),
                    t => t.clone(),
                };
                if let Some(rt) = rhs_ty {
                    self.check_type_compat(&target_ty, &rt, Some(rhs), span, "assignment");
                }
                self.flow.initialized.insert(sym.id);
                if matches!(sym.kind, SymKind::Ref { .. } | SymKind::Ptr { .. }) {
                    self.mark_used(name);
                }
            }
            ExprKind::Index(base, idx) => {
                self.check_expr(base);
                self.check_expr(idx);
                self.check_index(base, idx, span);
                if let Some(Type::Array(inner)) = self.infer_expr_type(base) {
                    if let Some(rt) = rhs_ty {
                        self.check_type_compat(&inner, &rt, Some(rhs), span, "assignment");
                    }
                }
            }
            _ => self.err(lhs.span, crate::messages::sema_invalid_assign_target().to_string()),
        }
    }

    fn check_binary(&mut self, l: &Expr, op: &BinOp, r: &Expr, span: Span) {
        let lt = self.infer_expr_type(l);
        let rt = self.infer_expr_type(r);
        if let (Some(lt), Some(rt)) = (lt, rt) {
            match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                    let ok = is_numeric(&lt)
                        && is_numeric(&rt)
                        && (types_exact_eq(&lt, &rt) || types_compatible(&lt, &rt, Some(r)) || types_compatible(&rt, &lt, Some(l)));
                    if !ok {
                        self.err(span, crate::messages::sema_arith_type_mismatch(&format!("{:?}", lt), &format!("{:?}", rt)));
                    }
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    let ok = types_exact_eq(&lt, &rt) || types_compatible(&lt, &rt, Some(r)) || types_compatible(&rt, &lt, Some(l));
                    if !ok {
                        self.err(span, crate::messages::sema_cmp_type_mismatch(&format!("{:?}", lt), &format!("{:?}", rt)));
                    }
                }
                BinOp::And | BinOp::Or => {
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
                UnOp::Neg => {
                    if !is_numeric(&t) {
                        self.err(span, crate::messages::sema_neg_numeric_required().to_string());
                    }
                }
                UnOp::Not => {
                    if t != Type::Bool {
                        self.err(span, crate::messages::sema_not_bool_required().to_string());
                    }
                }
            }
        }
    }

    fn check_argument(&mut self, expected: &Type, arg: &Expr) {
        // Pointer/reference handles may be passed to a matching handle parameter.
        if matches!(expected, Type::Ptr(_) | Type::Ref(_)) {
            if let ExprKind::Ident(n) = &arg.kind {
                if let Some(sym) = self.lookup_var(n, arg.span) {
                    if types_exact_eq(&sym.ty, expected) {
                        self.mark_used(n);
                        return;
                    }
                }
            }
        }
        if let Some(at) = self.infer_expr_type(arg) {
            self.check_type_compat(expected, &at, Some(arg), arg.span, "function argument");
        }
    }

    fn check_call(&mut self, callee: &Expr, args: &[Expr], _span: Span) {
        if let ExprKind::Ident(name) = &callee.kind {
            if name == "printf" || name == "input" {
                return;
            }
            if let Some(sig) = self.funcs.get(name).cloned() {
                if sig.params.len() != args.len() {
                    self.err(callee.span, crate::messages::sema_func_arity(name, sig.params.len(), args.len()));
                } else {
                    for (p, a) in sig.params.iter().zip(args.iter()) {
                        self.check_argument(p, a);
                    }
                }
            } else {
                self.err(callee.span, crate::messages::sema_undefined_function(name));
            }
            return;
        }
        if let ExprKind::Member(obj, method) = &callee.kind {
            self.check_member(obj, method, callee.span);
            if let ExprKind::Ident(m) = &obj.kind {
                if m == "io" {
                    return;
                }
                let key = format!("{}.{}", m, method);
                if let Some(sig) = self.module_funcs.get(&key).cloned() {
                    if sig.params.len() != args.len() {
                        self.err(callee.span, crate::messages::sema_func_arity(&key, sig.params.len(), args.len()));
                    } else {
                        for (p, a) in sig.params.iter().zip(args.iter()) {
                            self.check_argument(p, a);
                        }
                    }
                }
                return;
            }
        }
    }

    fn infer_expr_type(&self, e: &Expr) -> Option<Type> {
        match &e.kind {
            ExprKind::Int(v) => Some(int_literal_type(*v)),
            ExprKind::Float(_) => Some(Type::Float64),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Str(_) | ExprKind::InterpolatedString(_) => Some(Type::String),
            ExprKind::Char(_) => Some(Type::Char),
            ExprKind::Ident(name) => self.lookup_var(name, e.span).map(|s| match &s.ty {
                Type::Ref(inner) | Type::Ptr(inner) => (**inner).clone(),
                other => other.clone(),
            }),
            ExprKind::Array(elems) => {
                let inner = elems.first().and_then(|e| self.infer_expr_type(e)).unwrap_or(Type::Int32);
                Some(Type::Array(Box::new(inner)))
            }
            ExprKind::Index(base, _) => match self.infer_expr_type(base)? {
                Type::Array(inner) => Some(*inner),
                _ => None,
            },
            ExprKind::Call(callee, _) => {
                if let ExprKind::Ident(name) = &callee.kind {
                    return self.funcs.get(name).map(|s| s.ret.clone());
                }
                if let ExprKind::Member(obj, method) = &callee.kind {
                    if let ExprKind::Ident(m) = &obj.kind {
                        if m == "io" && method == "input" {
                            return Some(Type::String);
                        }
                        let key = format!("{}.{}", m, method);
                        if let Some(sig) = self.module_funcs.get(&key) {
                            return Some(sig.ret.clone());
                        }
                    }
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
            ExprKind::Binary(l, op, _) => match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::And | BinOp::Or => Some(Type::Bool),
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

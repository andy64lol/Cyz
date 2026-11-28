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
    /// True when the variable is read (used for unused-variable warnings).
    read: bool,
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
    #[allow(dead_code)]
    generics: Vec<String>,
    #[allow(dead_code)]
    is_variadic: bool,
}

#[derive(Debug, Clone)]
struct StructDef {
    #[allow(dead_code)]
    name: String,
    generics: Vec<String>,
    fields: Vec<(String, Type, Span)>,
    is_union: bool,
}

#[derive(Debug, Clone)]
struct EnumDef {
    #[allow(dead_code)]
    name: String,
    variants: Vec<(String, i128, Vec<Type>, Span)>,
}

#[derive(Debug, Clone)]
struct AliasDef {
    generics: Vec<String>,
    ty: Type,
}

#[derive(Debug, Clone)]
struct TraitDef {
    methods: HashMap<String, FuncSig>,
}

#[derive(Debug, Clone)]
struct MethodDef {
    owner: Type,
    generics: Vec<String>,
    name: String,
    sig: FuncSig,
    func: Function,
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
    /// Declaration order, used for deterministic unused-variable warnings.
    order: Vec<String>,
}

pub struct Analyzer<'a> {
    filename: &'a str,
    source: &'a str,
    base_dir: PathBuf,
    include_dirs: Vec<PathBuf>,
    globals: HashMap<String, Symbol>,
    funcs: HashMap<String, FuncSig>,
    async_funcs: HashSet<String>,
    generic_funcs: HashMap<String, Function>,
    /// Exported module functions addressed as `module.member`.
    module_funcs: HashMap<String, FuncSig>,
    /// Module globals addressed as `module.member`.
    module_globals: HashMap<String, Symbol>,
    /// Stems of every included module, for unknown-member diagnostics.
    module_names: HashSet<String>,
    module_paths: HashMap<String, PathBuf>,
    structs: HashMap<String, StructDef>,
    enums: HashMap<String, EnumDef>,
    aliases: HashMap<String, AliasDef>,
    traits: HashMap<String, TraitDef>,
    methods: Vec<MethodDef>,
    class_bases: HashMap<String, String>,
    constructor_params: HashMap<String, Vec<Type>>,
    literals: HashMap<String, String>,
    literal_sigs: HashMap<String, FuncSig>,
    scopes: Vec<Scope>,
    errors: Vec<String>,
    warnings: Vec<String>,
    warn_error: bool,
    current_ret: Option<Type>,
    current_self: Option<Type>,
    current_base: Option<Type>,
    current_generics: Vec<String>,
    loop_depth: usize,
    switch_depth: usize,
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
            async_funcs: HashSet::new(),
            generic_funcs: HashMap::new(),
            module_funcs: HashMap::new(),
            module_globals: HashMap::new(),
            module_names: HashSet::new(),
            module_paths: HashMap::new(),
            structs: HashMap::new(),
            enums: HashMap::new(),
            aliases: HashMap::new(),
            traits: HashMap::new(),
            methods: Vec::new(),
            class_bases: HashMap::new(),
            constructor_params: HashMap::new(),
            literals: HashMap::new(),
            literal_sigs: HashMap::new(),
            scopes: Vec::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
            warn_error: false,
            current_ret: None,
            current_self: None,
            current_base: None,
            current_generics: Vec::new(),
            loop_depth: 0,
            switch_depth: 0,
            included: HashSet::new(),
            include_stack: Vec::new(),
            flow: Flow::new(),
            next_id: 0,
        };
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
        let (msg, note) = (msg.into(), note.into());
        let rendered = if self.warn_error {
            render_error(self.filename, self.source, Some(span), &msg, Some(&note))
        } else {
            render_warning(self.filename, self.source, Some(span), &msg, Some(&note))
        };
        if self.warn_error { self.errors.push(rendered); } else { self.warnings.push(rendered); }
    }
    fn warn(&mut self, span: Span, msg: impl Into<String>) {
        let msg = msg.into();
        let rendered = if self.warn_error {
            render_error(self.filename, self.source, Some(span), &msg, None)
        } else {
            render_warning(self.filename, self.source, Some(span), &msg, None)
        };
        if self.warn_error { self.errors.push(rendered); } else { self.warnings.push(rendered); }
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope { vars: HashMap::new(), must_destroy: Vec::new(), order: Vec::new() });
    }

    fn pop_scope(&mut self, end_span: Span) {
        let Some(scope) = self.scopes.pop() else { return; };
        // Unused-variable warnings are reported even on paths that later become
        // unreachable, so check them before the reachability guard below.
        for name in &scope.order {
            let Some(sym) = scope.vars.get(name) else { continue; };
            if sym.read || name.starts_with('_') || name == "self" || self.flow.destroyed.contains(&sym.id) {
                continue;
            }
            match sym.kind {
                SymKind::Var => self.warn(sym.decl_span, crate::messages::sema_unused_variable(name)),
                SymKind::Param => self.warn(sym.decl_span, crate::messages::sema_unused_parameter(name)),
                _ => {}
            }
        }
        if !self.flow.reachable {
            return;
        }
        for name in &scope.must_destroy {
            let Some(sym) = scope.vars.get(name).cloned() else { continue; };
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
                self.errors.push(render_error(self.filename, self.source, Some(end_span), &crate::messages::sema_must_destroy(kind_str, name), Some(&note)));
            } else if !used {
                self.errors.push(render_error(self.filename, self.source, Some(end_span), &crate::messages::sema_ptr_ref_not_meaningfully_used(kind_str, name), Some(&note)));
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
            ty: self.resolve_type(&decl.ty),
            is_const: decl.is_const,
            is_global: true,
            initialized: decl.init.is_some(),
            decl_span: decl.span,
            read: false,
            kind: SymKind::Var,
        }
    }

    fn declare_global(&mut self, decl: &VarDecl) {
        if self.globals.contains_key(&decl.name)
            || self.funcs.contains_key(&decl.name)
            || self.generic_funcs.contains_key(&decl.name)
            || self.structs.contains_key(&decl.name)
            || self.enums.contains_key(&decl.name)
            || self.aliases.contains_key(&decl.name)
        {
            self.err(decl.span, crate::messages::sema_duplicate_global(&decl.name));
            return;
        }
        let sym = self.make_global(decl);
        self.globals.insert(decl.name.clone(), sym);
    }

    fn declare_local(&mut self, name: &str, ty: Type, is_const: bool, initialized: bool, span: Span, kind: SymKind) -> Option<usize> {
        let id = self.alloc_id();
        let must = matches!(kind, SymKind::Ptr { .. } | SymKind::Ref { .. });
        let shadowed_global = self.globals.contains_key(name) && !name.starts_with('_');
        if shadowed_global {
            self.warn(span, crate::messages::sema_shadowed_global(name));
        }
        let scope = self.scopes.last_mut()?;
        if scope.vars.contains_key(name) {
            self.errors.push(render_error(self.filename, self.source, Some(span), &crate::messages::sema_duplicate_scope(name), None));
            return None;
        }
        scope.order.push(name.to_string());
        scope.vars.insert(
            name.to_string(),
            Symbol { id, ty, is_const, is_global: false, initialized, decl_span: span, read: false, kind },
        );
        if must {
            scope.must_destroy.push(name.to_string());
        }
        Some(id)
    }

    // Lookup for reading/using a variable according to Cyz rules:
    // - explicit globals are visible everywhere
    // - ordinary variables are visible only in their exact declaration scope
    /// Resolve a variable from the innermost scope outward, then from globals.
    /// Ordinary locals and parameters are visible in nested blocks (C-like scoping).
    fn lookup_var(&self, name: &str, _span: Span) -> Option<&Symbol> {
        for scope in self.scopes.iter().rev() {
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
        let expected = self.resolve_type(expected);
        let got = self.resolve_type(got);
        if !types_exact_eq(&expected, &got) {
            self.err_note(
                span,
                crate::messages::sema_type_mismatch(ctx, &type_name(&expected), &type_name(&got)),
                crate::messages::sema_no_implicit_conversions().to_string(),
            );
        }
    }

    fn check_type_compat(&mut self, expected: &Type, got: &Type, got_expr: Option<&Expr>, span: Span, ctx: &str) {
        let expected = self.resolve_type(expected);
        let got = self.resolve_type(got);
        if let Type::Dyn(tr) = &expected {
            if !matches!(got, Type::Dyn(_)) && self.implements_trait(tr, &got) {
                return;
            }
        }
        if !types_compatible(&expected, &got, got_expr) {
            self.err_note(
                span,
                crate::messages::sema_type_mismatch(ctx, &type_name(&expected), &type_name(&got)),
                crate::messages::sema_no_implicit_conversions().to_string(),
            );
            return;
        }
        if let Some(expr) = got_expr {
            self.check_literal_range(&expected, expr, span);
        }
    }

    fn check_literal_range(&mut self, expected: &Type, expr: &Expr, span: Span) {
        if let ExprKind::UInt(v) = &expr.kind {
            if *v > i128::MAX as u128 {
                if is_integer(expected) && !matches!(expected, Type::Uint128) {
                    self.err(span, crate::messages::sema_int_literal_out_of_range(&v.to_string(), &format!("{:?}", expected)));
                }
                return;
            }
        }
        let Some(v) = self.const_int(expr) else { return; };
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

    /// Evaluate an integer constant expression, resolving enum variants such
    /// as `Color.Red` against the registered enum table.
    fn const_int(&self, e: &Expr) -> Option<i128> {
        if let ExprKind::Member(obj, field) = &e.kind {
            if let ExprKind::Ident(name) = &obj.kind {
                if let Some(def) = self.enums.get(name) {
                    if let Some((_, v, _, _)) = def.variants.iter().find(|(n, _, _, _)| n == field) {
                        return Some(*v);
                    }
                }
            }
        }
        const_int_eval(e)
    }

    fn mark_used(&mut self, name: &str) {
        let Some(sym) = self.scopes.last().and_then(|s| s.vars.get(name)) else { return; };
        let id = sym.id;
        let is_handle = matches!(sym.kind, SymKind::Ptr { .. } | SymKind::Ref { .. });
        if let Some(sym) = self.scopes.last_mut().and_then(|s| s.vars.get_mut(name)) {
            sym.read = true;
            match &mut sym.kind {
                SymKind::Ptr { used, .. } | SymKind::Ref { used, .. } => *used = true,
                _ => {}
            }
        }
        if is_handle {
            self.flow.used.insert(id);
        }
    }

    // ------------------------------------------------------------------
    // Type resolution and registry helpers
    // ------------------------------------------------------------------

    fn resolve_type(&self, t: &Type) -> Type {
        self.resolve_type_depth(t, 0)
    }

    fn resolve_type_depth(&self, t: &Type, depth: usize) -> Type {
        if depth > 32 {
            return t.clone();
        }
        match t {
            Type::Named(n) if n == "int" => Type::Int32,
            Type::Named(n) => {
                if self.current_generics.iter().any(|g| g == n) {
                    return Type::Named(n.clone());
                }
                if let Some(alias) = self.aliases.get(n) {
                    if alias.generics.is_empty() {
                        return self.resolve_type_depth(&alias.ty, depth + 1);
                    }
                }
                Type::Named(n.clone())
            }
            Type::Generic(n, args) => {
                let args: Vec<Type> = args.iter().map(|a| self.resolve_type_depth(a, depth + 1)).collect();
                if let Some(alias) = self.aliases.get(n) {
                    if alias.generics.len() == args.len() {
                        let map: HashMap<String, Type> = alias.generics.iter().cloned().zip(args.iter().cloned()).collect();
                        let substituted = substitute_type(&alias.ty, &map);
                        return self.resolve_type_depth(&substituted, depth + 1);
                    }
                }
                Type::Generic(n.clone(), args)
            }
            Type::Array(inner) => Type::Array(Box::new(self.resolve_type_depth(inner, depth + 1))),
            Type::Ptr(inner) => Type::Ptr(Box::new(self.resolve_type_depth(inner, depth + 1))),
            Type::Ref(inner) => Type::Ref(Box::new(self.resolve_type_depth(inner, depth + 1))),
            Type::Function(params, ret) => Type::Function(
                params.iter().map(|p| self.resolve_type_depth(p, depth + 1)).collect(),
                Box::new(self.resolve_type_depth(ret, depth + 1)),
            ),
            Type::Task(inner) => Type::Task(Box::new(self.resolve_type_depth(inner, depth + 1))),
            other => other.clone(),
        }
    }

    fn check_type_known(&mut self, t: &Type, span: Span) {
        let resolved = self.resolve_type(t);
        match &resolved {
            Type::Named(n) => {
                if self.current_generics.iter().any(|g| g == n) {
                    return;
                }
                if !self.structs.contains_key(n) && !self.enums.contains_key(n) {
                    self.err(span, crate::messages::sema_unknown_type(n));
                }
            }
            Type::Generic(n, args) => {
                let arity = self.structs.get(n).map(|s| s.generics.len())
                    .or_else(|| self.aliases.get(n).map(|a| a.generics.len()));
                match arity {
                    Some(a) if a == args.len() => {
                        for arg in args {
                            self.check_type_known(arg, span);
                        }
                    }
                    Some(a) => self.err(span, crate::messages::sema_generic_arity(n, a, args.len())),
                    None => self.err(span, crate::messages::sema_unknown_type(n)),
                }
            }
            Type::Array(inner) | Type::Ptr(inner) | Type::Ref(inner) => self.check_type_known(inner, span),
            Type::Function(params, ret) => {
                for p in params { self.check_type_known(p, span); }
                self.check_type_known(ret, span);
            }
            Type::Task(inner) => self.check_type_known(inner, span),
            Type::Dyn(name) => {
                if !self.traits.contains_key(name) {
                    self.err(span, crate::messages::sema_unknown_trait(name));
                }
            }
            Type::Tuple(items) => {
                for t in items { self.check_type_known(t, span); }
            }
            Type::Void => self.err(span, crate::messages::sema_void_not_allowed()),
            _ => {}
        }
    }

    fn struct_fields(&self, ty: &Type) -> Option<Vec<(String, Type, Span)>> {
        match self.resolve_type(ty) {
            Type::Named(n) if self.enums.contains_key(&n) => {
                // payload enums expose a `tag` field
                if self.enums.get(&n).map(|e| e.variants.iter().any(|(_, _, p, _)| !p.is_empty())).unwrap_or(false) {
                    Some(vec![("tag".to_string(), Type::Int32, Span::default())])
                } else {
                    None
                }
            }
            Type::Named(n) => self.structs.get(&n).map(|s| s.fields.clone()),
            Type::Generic(n, args) => {
                let def = self.structs.get(&n)?;
                if def.generics.len() != args.len() {
                    return None;
                }
                let map: HashMap<String, Type> = def.generics.iter().cloned().zip(args.iter().cloned()).collect();
                Some(def.fields.iter().map(|(name, ty, sp)| (name.clone(), self.resolve_type(&substitute_type(ty, &map)), *sp)).collect())
            }
            _ => None,
        }
    }

    fn is_struct(&self, ty: &Type) -> bool {
        match self.resolve_type(ty) {
            Type::Named(n) => self.structs.get(&n).map(|s| !s.is_union).unwrap_or(false),
            Type::Generic(n, _) => self.structs.get(&n).map(|s| !s.is_union).unwrap_or(false),
            _ => false,
        }
    }

    fn is_union(&self, ty: &Type) -> bool {
        match self.resolve_type(ty) {
            Type::Named(n) => self.structs.get(&n).map(|s| s.is_union).unwrap_or(false),
            Type::Generic(n, _) => self.structs.get(&n).map(|s| s.is_union).unwrap_or(false),
            _ => false,
        }
    }

    fn is_enum(&self, ty: &Type) -> bool {
        matches!(self.resolve_type(ty), Type::Named(n) if self.enums.contains_key(&n))
    }

    fn is_user_type(&self, ty: &Type) -> bool {
        self.is_struct(ty) || self.is_union(ty) || self.is_enum(ty)
    }


    fn implements_trait(&self, tr: &str, ty: &Type) -> bool {
        let Some(def) = self.traits.get(tr) else { return false; };
        let ty = self.resolve_type(ty);
        def.methods.keys().all(|m| {
            self.methods.iter().any(|d| d.name == *m && types_exact_eq(&self.resolve_type(&d.owner), &ty))
        })
    }

    fn find_method(&self, owner: &Type, name: &str) -> Option<FuncSig> {
        let owner = self.resolve_type(owner);
        if let Type::Named(class_name) = &owner {
            if let Some(base) = self.class_bases.get(class_name).cloned() {
                if let Some(sig) = self.find_method(&Type::Named(base), name) {
                    return Some(sig);
                }
            }
        }
        for def in &self.methods {
            if def.name != name {
                continue;
            }
            let def_owner = self.resolve_type(&def.owner);
            if types_exact_eq(&def_owner, &owner) {
                return Some(def.sig.clone());
            }
            if let (Type::Generic(a, aargs), Type::Generic(b, bargs)) = (&def_owner, &owner) {
                if a == b && aargs.len() == bargs.len() {
                    let map: HashMap<String, Type> = def.generics.iter().cloned().zip(bargs.iter().cloned()).collect();
                    return Some(FuncSig {
                        ret: self.resolve_type(&substitute_type(&def.sig.ret, &map)),
                        params: def.sig.params.iter().map(|p| self.resolve_type(&substitute_type(p, &map))).collect(),
                        span: def.sig.span,
                        generics: Vec::new(),
                    is_variadic: false,
                    });
                }
            }
        }
        None
    }

}

fn substitute_type(t: &Type, map: &HashMap<String, Type>) -> Type {
    match t {
        Type::Named(n) => map.get(n).cloned().unwrap_or_else(|| Type::Named(n.clone())),
        Type::Generic(n, args) => Type::Generic(
            n.clone(),
            args.iter().map(|a| substitute_type(a, map)).collect(),
        ),
        Type::Array(inner) => Type::Array(Box::new(substitute_type(inner, map))),
        Type::Ptr(inner) => Type::Ptr(Box::new(substitute_type(inner, map))),
        Type::Ref(inner) => Type::Ref(Box::new(substitute_type(inner, map))),
        Type::Function(params, ret) => Type::Function(
            params.iter().map(|p| substitute_type(p, map)).collect(),
            Box::new(substitute_type(ret, map)),
        ),
        Type::Task(inner) => Type::Task(Box::new(substitute_type(inner, map))),
        Type::Dyn(n) => Type::Dyn(n.clone()),
        Type::Tuple(items) => Type::Tuple(items.iter().map(|t| substitute_type(t, map)).collect()),
        other => other.clone(),
    }
}

fn normalize_type(t: &Type) -> Type {
    match t {
        Type::Named(n) if n == "int" => Type::Int32,
        other => other.clone(),
    }
}

fn type_name(t: &Type) -> String {
    match t {
        Type::Int8 => "int8".into(),
        Type::Int16 => "int16".into(),
        Type::Int32 => "int32".into(),
        Type::Int64 => "int64".into(),
        Type::Int128 => "int128".into(),
        Type::Uint8 => "uint8".into(),
        Type::Uint16 => "uint16".into(),
        Type::Uint32 => "uint32".into(),
        Type::Uint64 => "uint64".into(),
        Type::Uint128 => "uint128".into(),
        Type::Float32 => "float32".into(),
        Type::Float64 => "float64".into(),
        Type::Bool => "bool".into(),
        Type::String => "string".into(),
        Type::Char => "char".into(),
        Type::Void => "void".into(),
        Type::Array(inner) => format!("arr[{}]", type_name(inner)),
        Type::Ptr(inner) => format!("ptr {}", type_name(inner)),
        Type::Ref(inner) => format!("ref {}", type_name(inner)),
        Type::Named(n) => n.clone(),
        Type::Generic(n, args) => format!("{}[{}]", n, args.iter().map(type_name).collect::<Vec<_>>().join(", ")),
        Type::Function(params, ret) => format!(
            "fn({}) -> {}",
            params.iter().map(type_name).collect::<Vec<_>>().join(", "),
            type_name(ret)
        ),
        Type::Task(inner) => format!("task<{}>", type_name(inner)),
        Type::Dyn(n) => format!("dyn {}", n),
        Type::Tuple(items) => format!("tuple[{}]", items.iter().map(type_name).collect::<Vec<_>>().join(", ")),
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
    if let Some(expr) = got_expr {
        if is_integer(&e) && (const_int_eval(expr).is_some() || matches!(expr.kind, ExprKind::UInt(_))) {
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
        // Empty array literals are typed by context.
        if let Type::Array(_) = e {
            if let ExprKind::Array(items) = &expr.kind {
                if items.is_empty() {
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
        Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Int128
            | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128
            | Type::Float32 | Type::Float64
    )
}

fn is_integer(t: &Type) -> bool {
    matches!(
        t,
        Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Int128
            | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128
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
        ExprKind::UInt(v) => {
            if *v <= i128::MAX as u128 {
                Some(*v as i128)
            } else {
                None
            }
        }
        ExprKind::Char(c) => Some(*c as i128),
        ExprKind::Bool(b) => Some(if *b { 1 } else { 0 }),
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
        ExprKind::Member(_, _) => None,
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

fn valid_cast(from: &Type, to: &Type, analyzer: &Analyzer) -> bool {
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
    if analyzer.is_enum(from) && is_integer(to) {
        return true;
    }
    if is_integer(from) && analyzer.is_enum(to) {
        return true;
    }
    false
}

impl<'a> Analyzer<'a> {
    // ------------------------------------------------------------------
    // Includes and module registration
    // ------------------------------------------------------------------

    fn load_includes(&mut self, program: &Program, dir: &Path) {
        for item in &program.items {
            match item {
                Item::Include(name, span) => self.load_include(name, dir, *span, None),
                Item::ImportAs(module, alias, span) => self.load_include(module, dir, *span, Some(alias)),
                _ => {}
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

    fn load_include(&mut self, name: &str, dir: &Path, span: Span, alias: Option<&str>) {
        let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("");
        if matches!(ext, "so" | "a" | "o" | "dylib" | "dll") {
            return;
        }
        let Some(path) = self.resolve_include_path(name, dir) else {
            return;
        };
        let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if self.include_stack.contains(&canon) {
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
        let stem = alias.map(|a| a.to_string()).unwrap_or_else(|| Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name).to_string());

        if let Some(prev) = self.module_paths.get(&stem) {
            if prev != &canon {
                self.err(span, crate::messages::codegen_module_name_collision(&stem, &canon.display().to_string()));
            }
        } else {
            self.module_paths.insert(stem.clone(), canon.clone());
        }
        self.module_names.insert(stem.clone());

        self.register_module_types(&prog);

        let mut exports: HashSet<String> = HashSet::new();
        for it in &prog.items {
            if let Item::Export(n, _) = it {
                exports.insert(n.clone());
            }
        }

        for it in &prog.items {
            match it {
                Item::Function(f) => {
                    if exports.contains(&f.name) && f.generics.is_empty() {
                        let sig = FuncSig {
                            ret: self.resolve_type(&f.ret_type),
                            params: f.params.iter().map(|p| self.resolve_type(&p.0)).collect(),
                            span: f.span,
                            generics: Vec::new(),
                            is_variadic: false,
                        };
                        self.module_funcs.insert(format!("{}.{}", stem, f.name), sig);
                    }
                }
                Item::GlobalVar(v) => self.declare_module_global(&stem, v),
                Item::VarDecl(v) if v.is_global => self.declare_module_global(&stem, v),
                _ => {}
            }
        }

        self.include_stack.push(canon);
        self.load_includes(&prog, &subdir);
        self.include_stack.pop();
    }

    fn declare_module_global(&mut self, module: &str, decl: &VarDecl) {
        let key = format!("{}.{}", module, decl.name);
        if self.module_globals.contains_key(&key) {
            return;
        }
        let id = self.alloc_id();
        self.module_globals.insert(
            key,
            Symbol {
                id,
                ty: self.resolve_type(&decl.ty),
                is_const: decl.is_const,
                is_global: true,
                initialized: decl.init.is_some(),
                decl_span: decl.span,
                read: true,
                kind: SymKind::Var,
            },
        );
    }

    fn register_module_types(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::TypeAlias(a) => {
                    self.aliases.entry(a.name.clone()).or_insert_with(|| AliasDef { generics: a.generics.clone(), ty: a.ty.clone() });
                }
                Item::Struct(s) => {
                    self.structs.entry(s.name.clone()).or_insert_with(|| StructDef {
                        name: s.name.clone(),
                        generics: s.generics.clone(),
                        fields: s.fields.iter().map(|f| (f.name.clone(), f.ty.clone(), f.span)).collect(),
                        is_union: false,
                    });
                }
                Item::Union(s) => {
                    self.structs.entry(s.name.clone()).or_insert_with(|| StructDef {
                        name: s.name.clone(),
                        generics: s.generics.clone(),
                        fields: s.fields.iter().map(|f| (f.name.clone(), f.ty.clone(), f.span)).collect(),
                        is_union: true,
                    });
                }
                Item::Enum(e) => {
                    let mut next = 0i128;
                    let variants = e.variants.iter().map(|v| {
                        let val = v.value.unwrap_or(next);
                        next = val.saturating_add(1);
                        (v.name.clone(), val, v.payload.clone(), v.span)
                    }).collect();
                    self.enums.entry(e.name.clone()).or_insert_with(|| EnumDef { name: e.name.clone(), variants });
                }
                _ => {}
            }
        }
    }

    fn register_types(&mut self, program: &Program) {
        // Aliases first, so type declarations in any order can use them.
        for item in &program.items {
            if let Item::TypeAlias(a) = item {
                if self.aliases.contains_key(&a.name) || self.structs.contains_key(&a.name) || self.enums.contains_key(&a.name) {
                    self.err(a.span, crate::messages::sema_duplicate_decl(&a.name));
                } else {
                    let mut seen = HashSet::new();
                    for g in &a.generics {
                        if !seen.insert(g.clone()) {
                            self.err(a.span, crate::messages::sema_duplicate_generic_param(g));
                        }
                    }
                    self.aliases.insert(a.name.clone(), AliasDef { generics: a.generics.clone(), ty: a.ty.clone() });
                }
            }
        }
        for item in &program.items {
            match item {
                Item::Struct(s) | Item::Union(s) => {
                    let is_union = matches!(item, Item::Union(_));
                    if self.aliases.contains_key(&s.name) || self.structs.contains_key(&s.name) || self.enums.contains_key(&s.name) {
                        self.err(s.span, crate::messages::sema_duplicate_decl(&s.name));
                        continue;
                    }
                    let mut seen_generics = HashSet::new();
                    for g in &s.generics {
                        if !seen_generics.insert(g.clone()) {
                            self.err(s.span, crate::messages::sema_duplicate_generic_param(g));
                        }
                    }
                    let mut seen_fields = HashSet::new();
                    for f in &s.fields {
                        if !seen_fields.insert(f.name.clone()) {
                            self.err(f.span, crate::messages::sema_duplicate_field(&f.name));
                        }
                    }
                    self.structs.insert(s.name.clone(), StructDef {
                        name: s.name.clone(),
                        generics: s.generics.clone(),
                        fields: s.fields.iter().map(|f| (f.name.clone(), f.ty.clone(), f.span)).collect(),
                        is_union,
                    });
                }
                Item::Enum(e) => {
                    if self.aliases.contains_key(&e.name) || self.structs.contains_key(&e.name) || self.enums.contains_key(&e.name) {
                        self.err(e.span, crate::messages::sema_duplicate_decl(&e.name));
                        continue;
                    }
                    let mut next = 0i128;
                    let mut seen = HashSet::new();
                    let mut variants = Vec::new();
                    for v in &e.variants {
                        if !seen.insert(v.name.clone()) {
                            self.err(v.span, crate::messages::sema_duplicate_variant(&v.name));
                        }
                        let val = v.value.unwrap_or(next);
                        next = val.saturating_add(1);
                        variants.push((v.name.clone(), val, v.payload.clone(), v.span));
                    }
                    for v in &variants {
                        for pt in &v.2 {
                            self.check_type_known(pt, v.3);
                        }
                    }
                    self.enums.insert(e.name.clone(), EnumDef { name: e.name.clone(), variants });
                }
                _ => {}
            }
        }
        // Now that all type names exist, validate field types.
        let structs: Vec<StructDef> = self.structs.values().cloned().collect();
        for def in structs {
            let saved = std::mem::replace(&mut self.current_generics, def.generics.clone());
            for (_, ty, sp) in &def.fields {
                self.check_type_known(ty, *sp);
            }
            self.current_generics = saved;
        }
        let aliases: Vec<(String, Type)> = self.aliases.iter().map(|(n, a)| (n.clone(), a.ty.clone())).collect();
        for (name, ty) in aliases {
            let saved = std::mem::replace(&mut self.current_generics, self.aliases[&name].generics.clone());
            self.check_type_known(&ty, Span::default());
            self.current_generics = saved;
        }
    }

    fn register_classes(&mut self, program: &Program) {
        for item in &program.items {
            if let Item::Class(c) = item {
                if self.aliases.contains_key(&c.name) || self.structs.contains_key(&c.name) || self.enums.contains_key(&c.name) {
                    self.err(c.span, crate::messages::sema_duplicate_decl(&c.name));
                    continue;
                }
                if let Some(ctor) = &c.constructor {
                    self.constructor_params.insert(c.name.clone(), ctor.params.iter().map(|p| self.resolve_type(&p.0)).collect());
                }
                let mut fields = Vec::new();
                if let Some(base) = &c.base {
                    if let Some(bdef) = self.structs.get(base) {
                        fields.extend(bdef.fields.clone());
                    } else {
                        self.err(c.span, crate::messages::sema_unknown_type(base));
                    }
                }
                for f in &c.fields {
                    if fields.iter().any(|(n, _, _)| n == &f.name) { continue; }
                    fields.push((f.name.clone(), f.ty.clone(), f.span));
                }
                if let Some(base) = &c.base {
                    self.class_bases.insert(c.name.clone(), base.clone());
                }
                self.structs.insert(c.name.clone(), StructDef {
                    name: c.name.clone(),
                    generics: Vec::new(),
                    fields,
                    is_union: false,
                });
            }
        }
        // register methods
        for item in &program.items {
            if let Item::Class(c) = item {
                let owner = Type::Named(c.name.clone());
                for m in &c.methods {
                    if self.methods.iter().any(|d| d.name == m.name && types_exact_eq(&self.resolve_type(&d.owner), &owner)) {
                        self.err(m.span, crate::messages::sema_duplicate_method(&m.name));
                        continue;
                    }
                    let sig = FuncSig {
                        ret: self.resolve_type(&m.ret_type),
                        params: m.params.iter().map(|p| self.resolve_type(&p.0)).collect(),
                        span: m.span,
                        generics: Vec::new(),
                        is_variadic: false,
                    };
                    self.methods.push(MethodDef {
                        owner: owner.clone(),
                        generics: Vec::new(),
                        name: m.name.clone(),
                        sig,
                        func: m.clone(),
                    });
                }
            }
        }
    }

    fn register_externs(&mut self, program: &Program) {
        for item in &program.items {
            if let Item::Extern(e) = item {
                if !matches!(e.ret_type, Type::Void) {
                    self.check_type_known(&e.ret_type, e.span);
                }
                for (ty, _, sp) in &e.params {
                    self.check_type_known(ty, *sp);
                }
                let sig = FuncSig {
                    ret: self.resolve_type(&e.ret_type),
                    params: e.params.iter().map(|p| self.resolve_type(&p.0)).collect(),
                    span: e.span,
                    generics: Vec::new(),
                    is_variadic: e.is_variadic,
                };
                if self.funcs.contains_key(&e.name) || self.generic_funcs.contains_key(&e.name) {
                    self.err(e.span, crate::messages::sema_duplicate_decl(&e.name));
                } else {
                    self.funcs.insert(e.name.clone(), sig);
                }
            }
        }
    }

    fn register_traits(&mut self, program: &Program) {
        for item in &program.items {
            if let Item::Trait(t) = item {
                if self.traits.contains_key(&t.name) {
                    self.err(t.span, crate::messages::sema_duplicate_decl(&t.name));
                    continue;
                }
                let mut methods = HashMap::new();
                for m in &t.methods {
                    if methods.contains_key(&m.name) {
                        self.err(m.span, crate::messages::sema_duplicate_method(&m.name));
                        continue;
                    }
                    methods.insert(m.name.clone(), FuncSig {
                        ret: self.resolve_type(&m.ret_type),
                        params: m.params.iter().map(|p| self.resolve_type(p)).collect(),
                        span: m.span,
                        generics: Vec::new(),
                    is_variadic: false,
                    });
                }
                self.traits.insert(t.name.clone(), TraitDef { methods });
            }
        }
    }

    fn register_impls(&mut self, program: &Program) {
        for item in &program.items {
            if let Item::Impl(im) = item {
                let owner = self.resolve_type(&im.ty);
                let saved = std::mem::replace(&mut self.current_generics, im.generics.clone());
                self.check_type_known(&owner, im.span);
                for m in &im.methods {
                    if self.methods.iter().any(|d| d.name == m.name && types_exact_eq(&self.resolve_type(&d.owner), &owner)) {
                        self.err(m.span, crate::messages::sema_duplicate_method(&m.name));
                        continue;
                    }
                    let sig = FuncSig {
                        ret: self.resolve_type(&m.ret_type),
                        params: m.params.iter().map(|p| self.resolve_type(&p.0)).collect(),
                        span: m.span,
                        generics: m.generics.clone(),
                        is_variadic: false,
                    };
                    self.methods.push(MethodDef {
                        owner: owner.clone(),
                        generics: im.generics.clone(),
                        name: m.name.clone(),
                        sig,
                        func: m.clone(),
                    });
                }
                if let Some(tname) = &im.trait_name {
                    if let Some(trait_def) = self.traits.get(tname).cloned() {
                        for (mname, tsig) in &trait_def.methods {
                            let Some(def) = self.methods.iter().find(|d| d.name == *mname && types_exact_eq(&self.resolve_type(&d.owner), &owner)) else {
                                self.err(im.span, crate::messages::sema_impl_missing_method(tname, mname));
                                continue;
                            };
                            let msig = &def.sig;
                            if !types_exact_eq(&self.resolve_type(&msig.ret), &self.resolve_type(&tsig.ret))
                                || msig.params.len() != tsig.params.len()
                                || msig.params.iter().zip(tsig.params.iter()).any(|(a, b)| !types_exact_eq(&self.resolve_type(a), &self.resolve_type(b)))
                            {
                                self.err(def.func.span, crate::messages::sema_impl_method_mismatch(tname, mname));
                            }
                        }
                    } else {
                        self.err(im.span, crate::messages::sema_unknown_trait(tname));
                    }
                }
                self.current_generics = saved;
            }
        }
    }

    fn register_signatures(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Function(f) => {
                    if self.funcs.contains_key(&f.name)
                        || self.generic_funcs.contains_key(&f.name)
                        || self.globals.contains_key(&f.name)
                        || self.structs.contains_key(&f.name)
                        || self.enums.contains_key(&f.name)
                    {
                        self.err(f.span, crate::messages::sema_duplicate_decl(&f.name));
                        continue;
                    }
                    let saved = std::mem::replace(&mut self.current_generics, f.generics.clone());
                    for (ty, _, sp) in &f.params {
                        self.check_type_known(ty, *sp);
                    }
                    if !matches!(f.ret_type, Type::Void) && f.ret_type != Type::Named("void".into()) {
                        self.check_type_known(&f.ret_type, f.span);
                    }
                    let sig = FuncSig {
                        ret: self.resolve_type(&f.ret_type),
                        params: f.params.iter().map(|p| self.resolve_type(&p.0)).collect(),
                        span: f.span,
                        generics: f.generics.clone(),
                        is_variadic: false,
                    };
                    self.current_generics = saved;
                    if f.generics.is_empty() {
                        if f.is_async {
                            self.async_funcs.insert(f.name.clone());
                        }
                        self.funcs.insert(f.name.clone(), sig);
                    } else {
                        self.generic_funcs.insert(f.name.clone(), f.clone());
                    }
                }
                Item::GlobalVar(v) => self.declare_global(v),
                Item::VarDecl(v) if v.is_global => self.declare_global(v),
                _ => {}
            }
        }
    }

    fn register_literals(&mut self, program: &Program) {
        for item in &program.items {
            if let Item::Literal(l) = item {
                if self.literals.contains_key(&l.suffix) {
                    self.err(l.span, crate::messages::sema_duplicate_literal(&l.suffix));
                    continue;
                }
                match self.funcs.get(&l.func).cloned() {
                    Some(sig) => {
                        if sig.params.len() != 1 || !(is_numeric(&sig.params[0]) || matches!(sig.params[0], Type::Char)) {
                            self.err(l.span, crate::messages::sema_bad_literal_function(&l.func));
                        } else {
                            self.literals.insert(l.suffix.clone(), l.func.clone());
                            self.literal_sigs.insert(l.suffix.clone(), sig);
                        }
                    }
                    None => self.err(l.span, crate::messages::sema_undefined_function(&l.func)),
                }
            }
        }
    }

    fn has_break(stmts: &[Stmt]) -> bool {
        stmts.iter().any(Self::stmt_has_break)
    }

    fn stmt_has_break(s: &Stmt) -> bool {
        match s {
            Stmt::Break(_) => true,
            Stmt::If { then_body, else_body, .. } => Self::has_break(then_body) || else_body.as_ref().map(|b| Self::has_break(b)).unwrap_or(false),
            Stmt::For { body, .. } | Stmt::While { body, .. } | Stmt::DoWhile { body, .. } | Stmt::Forever { body, .. } => Self::has_break(body),
            Stmt::Block(b, _) => Self::has_break(b),
            Stmt::Switch { cases, .. } => cases.iter().any(|c| Self::has_break(&c.body)),
            Stmt::Match { arms, .. } => arms.iter().any(|a| Self::has_break(&a.body)),
            Stmt::Try { body, catch_body, .. } => Self::has_break(body) || Self::has_break(catch_body),
            _ => false,
        }
    }
}

impl<'a> Analyzer<'a> {
    fn analyze_global_var(&mut self, v: &VarDecl) {
        self.check_type_known(&v.ty, v.span);
        if let Some(init) = &v.init {
            let ty = self.resolve_type(&v.ty);
            self.check_expr_expected(init, Some(&ty));
            if let Some(t) = self.infer_expr_type(init) {
                self.check_type_compat(&ty, &t, Some(init), init.span, "global initializer");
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
        self.check_type_known(&v.ty, v.span);
        if let Some(init) = &v.init {
            let ty = self.resolve_type(&v.ty);
            self.check_expr_expected(init, Some(&ty));
            if let Some(t) = self.infer_expr_type(init) {
                self.check_type_compat(&ty, &t, Some(init), init.span, "variable initializer");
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

    fn analyze_function(&mut self, f: &Function, self_ty: Option<Type>, generics: &[String]) {
        let prev_ret = self.current_ret.clone();
        let prev_self = self.current_self.clone();
        let prev_base = self.current_base.clone();
        let prev_generics = std::mem::replace(&mut self.current_generics, generics.to_vec());
        if let Some(Type::Named(name)) = &self_ty {
            if let Some(base) = self.class_bases.get(name) {
                self.current_base = Some(Type::Named(base.clone()));
            }
        }
        let prev_flow = std::mem::replace(&mut self.flow, Flow::new());
        self.current_ret = Some(self.resolve_type(&f.ret_type));
        self.current_self = self_ty.clone();
        self.push_scope();
        if let Some(ty) = self_ty {
            if let Some(id) = self.declare_local("self", ty, false, true, f.span, SymKind::Param) {
                self.flow.initialized.insert(id);
            }
        }
        for (ty, name, sp) in &f.params {
            let ty = self.resolve_type(ty);
            if let Some(id) = self.declare_local(name, ty, false, true, *sp, SymKind::Param) {
                self.flow.initialized.insert(id);
            }
        }
        self.analyze_block_stmts(&f.body);
        let reachable = self.flow.reachable;
        self.pop_scope(f.span);
        if reachable && self.current_ret.as_ref().map(|t| t != &Type::Void).unwrap_or(false) {
            self.err(f.span, crate::messages::sema_function_no_return(&f.name, &type_name(self.current_ret.as_ref().unwrap())));
        }
        self.current_ret = prev_ret;
        self.current_self = prev_self;
        self.current_base = prev_base;
        self.current_generics = prev_generics;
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
                    self.analyze_global_var(v);
                } else {
                    self.check_type_known(&v.ty, v.span);
                    let ty = self.resolve_type(&v.ty);
                    let id = self.declare_local(&v.name, ty.clone(), v.is_const, v.init.is_some(), v.span, SymKind::Var);
                    if let Some(init) = &v.init {
                        self.check_expr_expected(init, Some(&ty));
                        if let Some(t) = self.infer_expr_type(init) {
                            self.check_type_compat(&ty, &t, Some(init), init.span, "variable initializer");
                        }
                    }
                    if v.init.is_some() {
                        if let Some(id) = id {
                            self.flow.initialized.insert(id);
                        }
                    }
                }
            }
            Stmt::FieldDecl { ty, init, .. } => {
                self.check_type_known(ty, Span::default());
                let resolved = self.resolve_type(ty);
                if let Some(e) = init {
                    self.check_expr_expected(e, Some(&resolved));
                    if let Some(t) = self.infer_expr_type(e) {
                        self.check_type_compat(&resolved, &t, Some(e), e.span, "field initializer");
                    }
                }
            }
            Stmt::New { class_name, name, args, span } => {
                self.check_type_known(&Type::Named(class_name.clone()), *span);
                let ty = self.resolve_type(&Type::Named(class_name.clone()));
                for a in args { self.check_expr(a); }
                let params = self.constructor_params.get(class_name).cloned();
                if let Some(params) = params {
                    if params.len() != args.len() {
                        self.err(*span, crate::messages::sema_func_arity(class_name, params.len(), args.len()));
                    }
                    for (i, arg) in args.iter().enumerate() {
                        if let Some(pt) = params.get(i) {
                            self.check_argument(pt, arg);
                        }
                    }
                }
                let id = self.declare_local(name, ty, false, true, *span, SymKind::Var);
                if let Some(id) = id { self.flow.initialized.insert(id); }
            }
            Stmt::Expr(e) => self.check_expr(e),
            Stmt::Return(e, sp) => {
                if let Some(ret) = self.current_ret.clone() {
                    match e {
                        Some(ex) => {
                            if ret == Type::Void {
                                self.err(*sp, crate::messages::sema_void_return_value());
                            } else {
                                self.check_expr_expected(ex, Some(&ret));
                                if let Some(t) = self.infer_expr_type(ex) {
                                    self.check_type_compat(&ret, &t, Some(ex), ex.span, "return value");
                                }
                            }
                        }
                        None => {
                            if ret != Type::Void {
                                self.err(*sp, crate::messages::sema_missing_return(&type_name(&ret)));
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
                self.push_scope();
                self.loop_depth += 1;
                if let Some(init_stmt) = init {
                    if let Stmt::Expr(e) = init_stmt.as_ref() {
                        if let ExprKind::Assign(lhs, rhs) = &e.kind {
                            if let ExprKind::Ident(name) = &lhs.kind {
                                if !self.is_accessible(name) && !self.is_declared_in_outer_scope(name) {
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
                self.analyze_block_stmts(body);
                let body_flow = self.flow.clone();
                self.flow = body_flow.clone();
                if let Some(post) = post {
                    self.check_expr(post);
                }
                let after_iteration = self.flow.clone();
                let infinite = matches!(cond, Some(Expr { kind: ExprKind::Bool(true), .. })) && !Self::has_break(body);
                self.flow = Flow::merge_loop(&entry, &after_iteration);
                if infinite {
                    self.flow.reachable = false;
                }
                self.loop_depth -= 1;
                self.pop_scope(s.span());
            }
            Stmt::While { cond, body, span } => {
                self.push_scope();
                self.loop_depth += 1;
                self.check_expr(cond);
                if let Some(t) = self.infer_expr_type(cond) {
                    self.check_type_eq(&Type::Bool, &t, cond.span, "while condition");
                }
                let entry = self.flow.clone();
                self.analyze_block_stmts(body);
                let after_iteration = self.flow.clone();
                let infinite = matches!(cond.kind, ExprKind::Bool(true)) && !Self::has_break(body);
                self.flow = Flow::merge_loop(&entry, &after_iteration);
                if infinite {
                    self.flow.reachable = false;
                }
                self.loop_depth -= 1;
                self.pop_scope(*span);
            }
            Stmt::Forever { body, span } => {
                self.push_scope();
                self.loop_depth += 1;
                let entry = self.flow.clone();
                self.analyze_block_stmts(body);
                let after_iteration = self.flow.clone();
                let infinite = !Self::has_break(body);
                self.flow = Flow::merge_loop(&entry, &after_iteration);
                if infinite {
                    self.flow.reachable = false;
                }
                self.loop_depth -= 1;
                self.pop_scope(*span);
            }
            Stmt::DoWhile { body, cond, span } => {
                self.push_scope();
                self.loop_depth += 1;
                let entry = self.flow.clone();
                self.analyze_block_stmts(body);
                let body_flow = self.flow.clone();
                self.flow = if body_flow.reachable { body_flow.clone() } else { entry };
                self.check_expr(cond);
                if let Some(t) = self.infer_expr_type(cond) {
                    self.check_type_eq(&Type::Bool, &t, cond.span, "do-while condition");
                }
                let infinite = matches!(cond.kind, ExprKind::Bool(true)) && !Self::has_break(body);
                self.flow = if body_flow.reachable { body_flow } else { self.flow.clone() };
                if infinite {
                    self.flow.reachable = false;
                }
                self.loop_depth -= 1;
                self.pop_scope(*span);
            }
            Stmt::Switch { scrutinee, cases, span } => {
                self.check_expr(scrutinee);
                let sty = self.infer_expr_type(scrutinee);
                if let Some(t) = &sty {
                    if !(is_integer(t) || matches!(t, Type::Char | Type::Bool) || self.is_enum(t)) {
                        self.err(scrutinee.span, crate::messages::sema_switch_type(&type_name(t)));
                    }
                }
                self.switch_depth += 1;
                let input = self.flow.clone();
                let mut seen = HashSet::new();
                let mut has_default = false;
                let mut arm_flows = Vec::new();
                for case in cases {
                    self.push_scope();
                    if let Some(label) = &case.label {
                        self.check_expr(label);
                        if let Some(v) = self.const_int(label) {
                            if !seen.insert(v) {
                                self.err(label.span, crate::messages::sema_duplicate_case(&v.to_string()));
                            }
                        } else {
                            self.err(label.span, crate::messages::sema_case_not_constant());
                        }
                        if let Some(st) = &sty {
                            if let Some(lt) = self.infer_expr_type(label) {
                                self.check_type_compat(st, &lt, Some(label), label.span, "case label");
                            }
                        }
                    } else {
                        if has_default {
                            self.err(case.span, crate::messages::sema_duplicate_default());
                        }
                        has_default = true;
                    }
                    self.flow = input.clone();
                    self.analyze_block_stmts(&case.body);
                    arm_flows.push(self.flow.clone());
                    self.pop_scope(case.span);
                }
                self.switch_depth -= 1;
                let any_break = cases.iter().any(|c| Self::has_break(&c.body));
                let mut merged: Option<Flow> = None;
                for f in &arm_flows {
                    if f.reachable {
                        merged = Some(match merged {
                            Some(m) => Flow::merge(&m, f),
                            None => f.clone(),
                        });
                    }
                }
                if !has_default || any_break {
                    // The switch can be skipped (no default), or a `break`
                    // exits it from the pre-switch state.
                    let fallback = input.clone();
                    merged = Some(match merged {
                        Some(m) => Flow::merge(&m, &fallback),
                        None => fallback,
                    });
                }
                self.flow = match merged {
                    Some(m) => m,
                    None => Flow { reachable: false, initialized: HashSet::new(), destroyed: HashSet::new(), used: HashSet::new() },
                };
                let _ = span;
            }
            Stmt::Break(sp) => {
                if self.loop_depth == 0 && self.switch_depth == 0 {
                    self.err(*sp, crate::messages::sema_break_outside_loop());
                }
                self.flow.reachable = false;
            }
            Stmt::Continue(sp) => {
                if self.loop_depth == 0 {
                    self.err(*sp, crate::messages::sema_continue_outside_loop());
                }
                self.flow.reachable = false;
            }
            Stmt::Block(stmts, span) => {
                self.push_scope();
                self.analyze_block_stmts(stmts);
                self.pop_scope(*span);
            }
            Stmt::PtrDecl { ty, name, target, span } => {
                self.check_type_known(ty, *span);
                self.check_expr(target);
                self.validate_ptr_ref_target(ty, target, *span, true);
                let tinfo = self.extract_target_info(target);
                let resolved = self.resolve_type(ty);
                let id = self.alloc_id();
                if let Some(scope) = self.scopes.last_mut() {
                    if scope.vars.contains_key(name) {
                        self.errors.push(render_error(self.filename, self.source, Some(*span), &crate::messages::sema_duplicate_scope(name), None));
                    } else {
                        scope.order.push(name.clone());
                        scope.vars.insert(
                            name.clone(),
                            Symbol {
                                id,
                                ty: Type::Ptr(Box::new(resolved)),
                                is_const: false,
                                is_global: false,
                                initialized: true,
                                decl_span: *span,
                                read: false,
                                kind: SymKind::Ptr { target: tinfo, used: false },
                            },
                        );
                        scope.must_destroy.push(name.clone());
                        self.flow.initialized.insert(id);
                    }
                }
            }
            Stmt::RefDecl { ty, name, target, span } => {
                self.check_type_known(ty, *span);
                self.check_expr(target);
                self.validate_ptr_ref_target(ty, target, *span, false);
                let tinfo = self.extract_target_info(target);
                let resolved = self.resolve_type(ty);
                let id = self.alloc_id();
                if let Some(scope) = self.scopes.last_mut() {
                    if scope.vars.contains_key(name) {
                        self.errors.push(render_error(self.filename, self.source, Some(*span), &crate::messages::sema_duplicate_scope(name), None));
                    } else {
                        scope.order.push(name.clone());
                        scope.vars.insert(
                            name.clone(),
                            Symbol {
                                id,
                                ty: Type::Ref(Box::new(resolved)),
                                is_const: false,
                                is_global: false,
                                initialized: true,
                                decl_span: *span,
                                read: false,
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
            Stmt::Unvar { ty, name, span } => {
                if let Some(id) = self.validate_unvar(ty, name, *span) {
                    self.flow.destroyed.insert(id);
                }
            }
            Stmt::Match { scrutinee, arms, span } => self.analyze_match(scrutinee, arms, *span),
            Stmt::Try { body, catch_name, catch_body, span } => {
                let input = self.flow.clone();
                self.push_scope();
                self.analyze_block_stmts(body);
                let body_flow = self.flow.clone();
                self.pop_scope(*span);
                // The catch block is entered from the state at the try site.
                self.flow = input.clone();
                self.push_scope();
                let id = self.declare_local(catch_name, Type::String, false, true, *span, SymKind::Var);
                if let Some(id) = id {
                    self.flow.initialized.insert(id);
                }
                self.analyze_block_stmts(catch_body);
                let catch_flow = self.flow.clone();
                self.pop_scope(*span);
                self.flow = Flow::merge(&body_flow, &catch_flow);
            }
            Stmt::Throw(e, sp) => {
                self.check_expr(e);
                if let Some(t) = self.infer_expr_type(e) {
                    if !types_exact_eq(&self.resolve_type(&Type::String), &t) {
                        self.err(*sp, crate::messages::sema_throw_string(&type_name(&t)));
                    }
                }
                self.flow.reachable = false;
            }
            Stmt::Splice(body, _) => self.analyze_block_stmts(body),
        }
    }

    fn analyze_match(&mut self, scrutinee: &Expr, arms: &[MatchArm], span: Span) {
        self.check_expr(scrutinee);
        let sty = self.infer_expr_type(scrutinee).unwrap_or(Type::Int32);
        self.push_scope();
        let input = self.flow.clone();
        let mut arm_flows = Vec::new();
        let mut exhaustive = false;
        let mut seen_literals: HashSet<String> = HashSet::new();
        let mut seen_variants: HashSet<String> = HashSet::new();
        let mut seen_true = false;
        let mut seen_false = false;
        for arm in arms {
            self.push_scope();
            let mut bindings = HashSet::new();
            self.bind_pattern(&arm.pattern, &sty, &mut bindings, &mut seen_literals, &mut seen_variants, &mut seen_true, &mut seen_false, &mut exhaustive);
            if let Some(guard) = &arm.guard {
                self.check_expr(guard);
                if let Some(t) = self.infer_expr_type(guard) {
                    self.check_type_eq(&Type::Bool, &t, guard.span, "match guard");
                }
                self.flow = Flow::merge(&self.flow, &input);
                // Pattern bindings are initialized whenever the arm is entered,
                // independently of the guard outcome, so restore them after the
                // merge with the pre-match flow.
                let binding_ids: Vec<usize> = bindings
                    .iter()
                    .filter_map(|name| self.lookup_var(name, arm.span).map(|sym| sym.id))
                    .collect();
                for id in binding_ids {
                    self.flow.initialized.insert(id);
                }
            }
            self.analyze_block_stmts(&arm.body);
            arm_flows.push(self.flow.clone());
            self.pop_scope(arm.span);
            self.flow = input.clone();
        }
        self.pop_scope(span);
        let exhaustive = exhaustive || match &sty {
            Type::Bool => seen_true && seen_false,
            _ if self.is_enum(&sty) => {
                if let Type::Named(n) = self.resolve_type(&sty) {
                    self.enums.get(&n).map(|e| e.variants.iter().all(|(v, _, _, _)| seen_variants.contains(v))).unwrap_or(false)
                } else { false }
            }
            _ => exhaustive,
        };
        if !exhaustive {
            self.err(span, crate::messages::sema_match_not_exhaustive(&type_name(&sty)));
        }
        let mut merged = match arm_flows.first() {
            Some(f) => f.clone(),
            None => input.clone(),
        };
        for f in arm_flows.iter().skip(1) {
            merged = Flow::merge(&merged, f);
        }
        if !exhaustive {
            // A non-exhaustive match can fall through from the input state.
            // (This is also reported as an error above.)
            merged = Flow::merge(&input, &merged);
        }
        self.flow = merged;
    }

    #[allow(clippy::too_many_arguments)]
    fn bind_pattern(
        &mut self,
        pattern: &Pattern,
        ty: &Type,
        bindings: &mut HashSet<String>,
        seen_literals: &mut HashSet<String>,
        seen_variants: &mut HashSet<String>,
        seen_true: &mut bool,
        seen_false: &mut bool,
        catch_all: &mut bool,
    ) {
        match pattern {
            Pattern::Wildcard => *catch_all = true,
            Pattern::Binding(name) => {
                if name != "_" {
                    if !bindings.insert(name.clone()) {
                        self.err(Span::default(), crate::messages::sema_duplicate_binding(name));
                    }
                    let id = self.declare_local(name, ty.clone(), false, true, Span::default(), SymKind::Var);
                    if let Some(id) = id {
                        self.flow.initialized.insert(id);
                    }
                }
                *catch_all = true;
            }
            Pattern::Literal(expr) => {
                self.check_expr(expr);
                if let Some(t) = self.infer_expr_type(expr) {
                    if !types_compatible(ty, &t, Some(expr)) && !types_compatible(&t, ty, Some(expr)) {
                        self.err(expr.span, crate::messages::sema_pattern_type(&type_name(&t), &type_name(ty)));
                    }
                }
                match &expr.kind {
                    ExprKind::Bool(true) => *seen_true = true,
                    ExprKind::Bool(false) => *seen_false = true,
                    _ => {
                        if let Some(v) = self.const_int(expr) {
                            seen_literals.insert(v.to_string());
                        }
                    }
                }
            }
            Pattern::EnumVariant(enum_name, variant, pats) => {
                let resolved = self.resolve_type(ty);
                let matches_enum = matches!(&resolved, Type::Named(n) if n == enum_name);
                if !matches_enum {
                    self.err(Span::default(), crate::messages::sema_pattern_enum_mismatch(enum_name, &type_name(&resolved)));
                }
                let payload = self.enums.get(enum_name).and_then(|e| e.variants.iter().find(|(v, _, _, _)| v == variant).map(|(_, _, _, _)| ())).is_some();
                let var_def = self.enums.get(enum_name).and_then(|e| e.variants.iter().find(|(v, _, _, _)| v == variant).cloned());
                if let Some((_, _, _)) = var_def.as_ref().map(|v| (v.0.clone(), v.1, ())) {
                    // check variant exists
                    if !self.enums.get(enum_name).map(|e| e.variants.iter().any(|(v, _, _, _)| v == variant)).unwrap_or(false) {
                        self.err(Span::default(), crate::messages::sema_unknown_variant(enum_name, variant));
                    } else {
                        seen_variants.insert(variant.clone());
                    }
                }
                // bind payload patterns if any
                if let Some(def) = self.enums.get(enum_name).cloned() {
                    if let Some(v) = def.variants.iter().find(|(v, _, _, _)| v == variant) {
                        let payloads = v.2.clone();
                        if pats.len() != payloads.len() {
                            // allow
                        }
                        for (i, pat) in pats.iter().enumerate() {
                            let pt = payloads.get(i).cloned().unwrap_or(Type::Int32);
                            self.bind_pattern(pat, &pt, bindings, seen_literals, seen_variants, seen_true, seen_false, catch_all);
                        }
                    }
                }
                let _ = payload;
            }
            Pattern::Struct { ty: pname, fields, rest: _ } => {
                let base = self.resolve_type(ty);
                let base_name = match &base {
                    Type::Named(n) => n.clone(),
                    Type::Generic(n, _) => n.clone(),
                    _ => String::new(),
                };
                if &base_name != pname {
                    self.err(Span::default(), crate::messages::sema_pattern_struct_mismatch(pname, &type_name(&base)));
                }
                let Some(def_fields) = self.struct_fields(&base) else {
                    self.err(Span::default(), crate::messages::sema_unknown_type(pname));
                    return;
                };
                let mut seen = HashSet::new();
                for (fname, pat, sp) in fields {
                    seen.insert(fname.clone());
                    match def_fields.iter().find(|(n, _, _)| n == fname) {
                        Some((_, fty, _)) => self.bind_pattern(pat, fty, bindings, seen_literals, seen_variants, seen_true, seen_false, catch_all),
                        None => self.err(*sp, crate::messages::sema_unknown_field(pname, fname)),
                    }
                }
            }
            Pattern::Or(pats) => {
                for p in pats {
                    let mut local_bindings = HashSet::new();
                    let mut local_catch = false;
                    self.bind_pattern(p, ty, &mut local_bindings, seen_literals, seen_variants, seen_true, seen_false, &mut local_catch);
                    if !local_bindings.is_empty() {
                        self.err(Span::default(), crate::messages::sema_or_pattern_binding());
                    }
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

    fn validate_unvar(&mut self, ty: &Type, name: &str, span: Span) -> Option<usize> {
        let expected = self.resolve_type(ty);
        let Some(sym) = self.lookup_var(name, span).cloned() else {
            self.err(span, crate::messages::sema_undefined_var(name));
            return None;
        };
        if sym.is_global {
            self.err(span, crate::messages::sema_unvar_global(name));
            return None;
        }
        if matches!(sym.kind, SymKind::Ptr { .. } | SymKind::Ref { .. }) {
            self.err(span, crate::messages::sema_unvar_handle(name));
            return None;
        }
        if !types_exact_eq(&expected, &sym.ty) {
            self.err(span, crate::messages::sema_unvar_type_mismatch(name, &type_name(&sym.ty), &type_name(&expected)));
            return None;
        }
        if self.flow.destroyed.contains(&sym.id) {
            self.err(span, crate::messages::sema_already_unvarred(name));
            return None;
        }
        for scope in &self.scopes {
            for (handle_name, handle) in &scope.vars {
                let target_id = match &handle.kind {
                    SymKind::Ptr { target, .. } | SymKind::Ref { target, .. } => target.id,
                    _ => continue,
                };
                if target_id == Some(sym.id) && !self.flow.destroyed.contains(&handle.id) {
                    self.err(span, crate::messages::sema_unvar_has_handles(name, handle_name));
                    return None;
                }
            }
        }
        Some(sym.id)
    }

    fn validate_ptr_ref_target(&mut self, declared_ty: &Type, target: &Expr, span: Span, is_ptr: bool) {
        let kind_str = if is_ptr { "pointer" } else { "reference" };
        let declared_ty = self.resolve_type(declared_ty);
        if let ExprKind::Ident(n) = &target.kind {
            if let Some(gsym) = self.globals.get(n).cloned() {
                let gty = self.resolve_type(&gsym.ty);
                if !types_exact_eq(&declared_ty, &gty) {
                    self.err(span, crate::messages::sema_invalid_ptr_ref_target_type(n, &type_name(&gty), &type_name(&declared_ty)));
                }
                if !self.is_initialized(&gsym) {
                    self.err(target.span, crate::messages::sema_used_before_assignment(n));
                }
                return;
            }
            if let Some(sym) = self.find_symbol_in_current_scope(n).cloned() {
                let sty = self.resolve_type(&sym.ty);
                if !types_exact_eq(&declared_ty, &sty) {
                    self.err(span, crate::messages::sema_invalid_ptr_ref_target_type(n, &type_name(&sty), &type_name(&declared_ty)));
                }
                if !self.is_initialized(&sym) {
                    self.err(target.span, crate::messages::sema_used_before_assignment(n));
                }
                if !matches!(sym.kind, SymKind::Var | SymKind::Param) {
                    self.err_note(span, crate::messages::sema_ptr_ref_same_scope(kind_str, &type_name(&declared_ty), n), crate::messages::sema_invalid_ptr_ref_target_note().to_string());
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
            self.err(span, crate::messages::sema_not_a_pointer_or_ref(name, if is_ptr { "pointer" } else { "reference" }));
            return None;
        }
        let ty = self.resolve_type(ty);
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
                    self.err(span, crate::messages::sema_unptr_type_mismatch(name, &type_name(&sym_snapshot.ty), &type_name(&expected_ptr_ty)));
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
                    self.err(span, crate::messages::sema_unref_type_mismatch(name, &type_name(&sym_snapshot.ty), &type_name(&expected_ref_ty)));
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
}

impl<'a> Analyzer<'a> {
    fn check_expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Super | ExprKind::This => {
                // type resolved in infer; nothing to check
            }
            ExprKind::Ident(name) => {
                if self.funcs.contains_key(name) || self.generic_funcs.contains_key(name) {
                    return;
                }
                if self.structs.contains_key(name) || self.enums.contains_key(name) || self.aliases.contains_key(name) {
                    return;
                }
                if let Some(sym) = self.lookup_var(name, e.span) {
                    if self.flow.destroyed.contains(&sym.id) {
                        self.err(e.span, crate::messages::sema_use_after_unvar(name));
                        return;
                    }
                    if !self.is_initialized(sym) {
                        self.err(e.span, crate::messages::sema_used_before_assignment(name));
                    }
                    self.mark_used(name);
                } else if self.module_names.contains(name) {
                    return;
                } else {
                    self.err(e.span, crate::messages::sema_undefined_var(name));
                }
            }
            ExprKind::Int(_) | ExprKind::UInt(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Char(_) => {}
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
                self.check_call(callee, args, e.span);
            }
            ExprKind::GenericCall(callee, type_args, args) => {
                self.check_generic_call(callee, type_args, args, e.span);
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
                self.check_type_known(to, e.span);
                if let Some(from) = self.infer_expr_type(inner) {
                    if !valid_cast(&from, &self.resolve_type(to), self) {
                        self.err(e.span, crate::messages::sema_invalid_cast(&type_name(&from), &type_name(&self.resolve_type(to))));
                    }
                }
            }
            ExprKind::Tuple(items) => {
                for it in items { self.check_expr(it); }
            }
            ExprKind::TupleIndex(base, _) => self.check_expr(base),
            ExprKind::Await(inner) => {
                self.check_expr(inner);
                match self.infer_expr_type(inner) {
                    Some(Type::Task(_)) => {}
                    Some(t) => self.err(e.span, crate::messages::sema_await_task(&type_name(&t))),
                    None => {}
                }
            }
            ExprKind::EnumVariantCtor(enum_name, variant, args) => {
                if !self.enums.contains_key(enum_name) {
                    self.err(e.span, crate::messages::sema_unknown_type(enum_name));
                } else {
                    let var_def = self.enums.get(enum_name).and_then(|e| e.variants.iter().find(|(v, _, _, _)| v == variant).cloned());
                    if var_def.is_none() {
                        self.err(e.span, crate::messages::sema_unknown_variant(enum_name, variant));
                    } else if let Some(v) = var_def {
                        if v.2.len() != args.len() {
                            self.err(e.span, crate::messages::sema_func_arity(variant, v.2.len(), args.len()));
                        } else {
                            for (pty, arg) in v.2.iter().zip(args.iter()) {
                                self.check_expr(arg);
                                if let Some(at) = self.infer_expr_type(arg) {
                                    self.check_type_compat(pty, &at, Some(arg), arg.span, "enum variant");
                                }
                            }
                        }
                    }
                }
            }
            ExprKind::Lambda(l) => {
                self.check_type_known(&l.ret, l.span);
                let prev_ret = self.current_ret.clone();
                let prev_flow = std::mem::replace(&mut self.flow, Flow::new());
                self.current_ret = Some(self.resolve_type(&l.ret));
                self.push_scope();
                for (ty, name, sp) in &l.params {
                    self.check_type_known(ty, *sp);
                    let ty = self.resolve_type(ty);
                    if let Some(id) = self.declare_local(name, ty, false, true, *sp, SymKind::Param) {
                        self.flow.initialized.insert(id);
                    }
                }
                self.analyze_block_stmts(&l.body);
                self.pop_scope(l.span);
                self.current_ret = prev_ret;
                self.flow = prev_flow;
            }
            ExprKind::InterpolatedString(parts) => {
                for p in parts {
                    if let InterpPart::Expr(ex, _) = p {
                        self.check_expr(ex);
                    }
                }
            }
            ExprKind::Group(inner) => self.check_expr(inner),
            ExprKind::Ternary(cond, then_e, else_e) => {
                self.check_expr(cond);
                if let Some(t) = self.infer_expr_type(cond) {
                    self.check_type_eq(&Type::Bool, &t, cond.span, "ternary condition");
                }
                self.check_expr(then_e);
                self.check_expr(else_e);
                if let (Some(a), Some(b)) = (self.infer_expr_type(then_e), self.infer_expr_type(else_e)) {
                    if !types_exact_eq(&a, &b) && !types_compatible(&a, &b, Some(else_e)) && !types_compatible(&b, &a, Some(then_e)) {
                        self.err(e.span, crate::messages::sema_ternary_type(&type_name(&a), &type_name(&b)));
                    }
                }
            }
            ExprKind::StructLiteral(ty, fields) => self.check_struct_literal(ty, fields, e.span),
            ExprKind::UserLiteral(base, suffix) => {
                self.check_expr(base);
                let Some(sig) = self.literal_sigs.get(suffix).cloned() else {
                    self.err(e.span, crate::messages::sema_unknown_literal(suffix));
                    return;
                };
                if let Some(bt) = self.infer_expr_type(base) {
                    self.check_type_compat(&sig.params[0], &bt, Some(base), e.span, "user-defined literal");
                }
            }
        }
    }

    fn check_expr_expected(&mut self, e: &Expr, expected: Option<&Type>) {
        if let ExprKind::Array(items) = &e.kind {
            if let Some(Type::Array(inner)) = expected.map(|t| self.resolve_type(t)) {
                self.check_type_known(&inner, e.span);
                for item in items {
                    self.check_expr_expected(item, Some(&inner));
                    if let Some(t) = self.infer_expr_type(item) {
                        self.check_type_compat(&inner, &t, Some(item), item.span, "array element");
                    }
                }
                return;
            }
            if items.is_empty() {
                self.err(e.span, crate::messages::sema_empty_array_no_type());
                return;
            }
        }
        self.check_expr(e);
    }

    fn check_index(&mut self, base: &Expr, idx: &Expr, span: Span) {
        if let Some(bt) = self.infer_expr_type(base) {
            match bt {
                Type::Array(_) => {
                    if let Some(it) = self.infer_expr_type(idx) {
                        if !is_integer(&it) {
                            self.err(span, crate::messages::sema_index_type(&type_name(&it)));
                        }
                    }
                }
                other => self.err(span, crate::messages::sema_index_not_indexable(&type_name(&other))),
            }
        }
    }

    fn check_member(&mut self, obj: &Expr, field: &str, span: Span) {
        // Built-in array properties.
        if let Some(Type::Array(_)) = self.infer_expr_type(obj) {
            if field == "len" || field == "capacity" {
                self.check_expr(obj);
                return;
            }
            if matches!(field, "push" | "pop" | "slice" | "insert" | "remove" | "clear") {
                self.err(span, crate::messages::sema_method_needs_call(field));
                return;
            }
        }
        if let ExprKind::Ident(m) = &obj.kind {
            if self.lookup_var(m, obj.span).is_some() {
                // handled below as a struct/union field access
            } else if self.module_names.contains(m) {
                let key = format!("{}.{}", m, field);
                if self.module_globals.contains_key(&key) || self.module_funcs.contains_key(&key) {
                    return;
                }
                self.err(span, crate::messages::sema_module_unknown_member(m, field));
                return;
            } else if let Some(def) = self.enums.get(m) {
                if !def.variants.iter().any(|(v, _, _, _)| v == field) {
                    self.err(span, crate::messages::sema_unknown_variant(m, field));
                }
                return;
            } else if self.structs.contains_key(m) {
                self.err(span, crate::messages::sema_static_member(field, m));
                return;
            }
        }
        if let Some(ty) = self.infer_expr_type(obj) {
            if let Some(fields) = self.struct_fields(&ty) {
                if fields.iter().any(|(n, _, _)| n == field) {
                    self.check_expr(obj);
                    return;
                }
                self.err(span, crate::messages::sema_unknown_field(&type_name(&ty), field));
                return;
            }
        }
        self.check_expr(obj);
        self.err(span, crate::messages::sema_member_unknown(field));
    }

    fn check_assign(&mut self, lhs: &Expr, rhs: &Expr, span: Span) {
        let rhs_ty = self.infer_expr_type(rhs);
        match &lhs.kind {
            ExprKind::Super | ExprKind::This => {
                // type resolved in infer; nothing to check
            }
            ExprKind::Ident(name) => {
                if self.globals.contains_key(name)
                    && self.lookup_var(name, lhs.span).map_or(true, |sym| sym.is_global)
                {
                    let sym = self.globals.get(name).unwrap().clone();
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
                    return;
                }
                let Some(sym) = self.lookup_var(name, lhs.span).cloned() else {
                    self.err(lhs.span, crate::messages::sema_undefined_var(name));
                    return;
                };
                if self.flow.destroyed.contains(&sym.id) {
                    self.err(lhs.span, crate::messages::sema_use_after_unvar(name));
                    return;
                }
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
            ExprKind::Member(obj, field) => {
                if let ExprKind::Ident(m) = &obj.kind {
                    let key = format!("{}.{}", m, field);
                    if self.module_globals.contains_key(&key) {
                        let sym = self.module_globals.get(&key).unwrap().clone();
                        if sym.is_const {
                            self.err(lhs.span, crate::messages::sema_cannot_assign_const(&key));
                        }
                        if let Some(rt) = rhs_ty {
                            self.check_type_compat(&sym.ty, &rt, Some(rhs), span, "assignment");
                        }
                        return;
                    }
                }
                if let Some(ty) = self.infer_expr_type(obj) {
                    if let Some(fields) = self.struct_fields(&ty) {
                        if let Some((_, fty, _)) = fields.iter().find(|(n, _, _)| n == field) {
                            self.check_expr(obj);
                            if let Some(rt) = rhs_ty {
                                self.check_type_compat(fty, &rt, Some(rhs), span, "assignment");
                            }
                            return;
                        }
                        self.err(span, crate::messages::sema_unknown_field(&type_name(&ty), field));
                        return;
                    }
                }
                self.err(span, crate::messages::sema_invalid_assign_target().to_string());
            }
            _ => self.err(lhs.span, crate::messages::sema_invalid_assign_target().to_string()),
        }
    }

    fn operator_method(op: &BinOp) -> Option<&'static str> {
        Some(match op {
            BinOp::Add => "add",
            BinOp::Sub => "sub",
            BinOp::Mul => "mul",
            BinOp::Div => "div",
            BinOp::Mod => "mod",
            BinOp::Eq => "eq",
            BinOp::Ne => "ne",
            BinOp::Lt => "lt",
            BinOp::Le => "le",
            BinOp::Gt => "gt",
            BinOp::Ge => "ge",
            BinOp::And | BinOp::Or => return None,
        })
    }

    fn check_binary(&mut self, l: &Expr, op: &BinOp, r: &Expr, span: Span) {
        let lt = self.infer_expr_type(l);
        let rt = self.infer_expr_type(r);
        if let (Some(lt), Some(rt)) = (lt, rt) {
            if self.is_user_type(&lt) {
                if let Some(mname) = Self::operator_method(op) {
                    if let Some(sig) = self.find_method(&lt, mname) {
                        if sig.params.len() != 1 {
                            self.err(span, crate::messages::sema_operator_arity(mname));
                        } else {
                            self.check_argument(&sig.params[0], r);
                        }
                        return;
                    }
                }
                let eq_like = matches!(op, BinOp::Eq | BinOp::Ne);
                if eq_like && (self.is_struct(&lt) || self.is_union(&lt)) && types_exact_eq(&lt, &rt) {
                    return;
                }
                if self.is_enum(&lt) && types_exact_eq(&lt, &rt) {
                    return;
                }
                self.err(span, crate::messages::sema_operator_not_defined(&format!("{:?}", op), &type_name(&lt)));
                return;
            }
            match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                    let ok = is_numeric(&lt)
                        && is_numeric(&rt)
                        && (types_exact_eq(&lt, &rt) || types_compatible(&lt, &rt, Some(r)) || types_compatible(&rt, &lt, Some(l)));
                    if !ok {
                        self.err(span, crate::messages::sema_arith_type_mismatch(&type_name(&lt), &type_name(&rt)));
                    }
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    let ok = types_exact_eq(&lt, &rt) || types_compatible(&lt, &rt, Some(r)) || types_compatible(&rt, &lt, Some(l));
                    if !ok {
                        self.err(span, crate::messages::sema_cmp_type_mismatch(&type_name(&lt), &type_name(&rt)));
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
            if self.is_user_type(&t) {
                let mname = match op { UnOp::Neg => "neg", UnOp::Not => "not" };
                if self.find_method(&t, mname).is_none() {
                    self.err(span, crate::messages::sema_operator_not_defined(&format!("{:?}", op), &type_name(&t)));
                }
                return;
            }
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
        let expected = self.resolve_type(expected);
        if matches!(expected, Type::Ptr(_) | Type::Ref(_)) {
            if let ExprKind::Ident(n) = &arg.kind {
                if let Some(sym) = self.lookup_var(n, arg.span) {
                    if types_exact_eq(&self.resolve_type(&sym.ty), &expected) {
                        self.mark_used(n);
                        return;
                    }
                }
            }
        }
        self.check_expr_expected(arg, Some(&expected));
        if let Some(at) = self.infer_expr_type(arg) {
            self.check_type_compat(&expected, &at, Some(arg), arg.span, "function argument");
        }
    }

    fn check_call(&mut self, callee: &Expr, args: &[Expr], span: Span) {
        if let ExprKind::Member(obj, method) = &callee.kind {
            if let ExprKind::Ident(m) = &obj.kind {
                if !self.is_accessible(m) {
                    if m == "io" && method == "printf" {
                        self.check_printf(args, span);
                        return;
                    }
                    if m == "io" && method == "input" {
                        if !args.is_empty() {
                            self.err(span, crate::messages::sema_func_arity("io.input", 0, args.len()));
                        }
                        return;
                    }
                    if m == "arena" && method == "checkpoint" {
                        if !args.is_empty() {
                            self.err(span, crate::messages::sema_func_arity("arena.checkpoint", 0, args.len()));
                        }
                        return;
                    }
                    if m == "arena" && method == "reset" {
                        if args.len() != 1 {
                            self.err(span, crate::messages::sema_func_arity("arena.reset", 1, args.len()));
                        }
                        for a in args {
                            self.check_expr(a);
                            if let Some(t) = self.infer_expr_type(a) {
                                if !types_exact_eq(&Type::Uint64, &t) {
                                    self.err(a.span, crate::messages::sema_type_mismatch("arena.reset", &type_name(&Type::Uint64), &type_name(&t)));
                                }
                            }
                        }
                        return;
                    }
                    if self.module_names.contains(m) {
                        let key = format!("{}.{}", m, method);
                        if let Some(sig) = self.module_funcs.get(&key).cloned() {
                            self.check_sig_args(&key, &sig, args, span);
                        } else if self.module_globals.contains_key(&key) {
                            self.err(span, crate::messages::sema_not_callable(&key));
                        } else {
                            self.err(span, crate::messages::sema_module_unknown_member(m, method));
                        }
                        return;
                    }
                }
            }
            if let Some(ot) = self.infer_expr_type(obj) {
                if let Type::Dyn(tr) = self.resolve_type(&ot) {
                    if let Some(sig) = self.traits.get(&tr).and_then(|d| d.methods.get(method)).cloned() {
                        self.check_expr(obj);
                        self.check_sig_args(method, &sig, args, span);
                    } else {
                        self.err(span, crate::messages::sema_unknown_method(&format!("dyn {}", tr), method));
                    }
                    return;
                }
                if let Type::Array(inner) = self.resolve_type(&ot) {
                    self.check_array_method(obj, &inner, method, args, span);
                    return;
                }
                if self.is_user_type(&ot) {
                    if let Some(sig) = self.find_method(&ot, method) {
                        self.check_expr(obj);
                        self.check_sig_args(method, &sig, args, span);
                        return;
                    }
                    self.err(span, crate::messages::sema_unknown_method(&type_name(&ot), method));
                    return;
                }
            }
            self.check_expr(obj);
            self.err(span, crate::messages::sema_member_unknown(method));
            return;
        }
        if let ExprKind::Ident(name) = &callee.kind {
            if name == "printf" {
                self.check_printf(args, span);
                return;
            }
            if name == "input" {
                if !args.is_empty() {
                    self.err(span, crate::messages::sema_func_arity("input", 0, args.len()));
                }
                return;
            }
            if name == "panic" {
                if args.len() > 1 {
                    self.err(span, crate::messages::sema_func_arity("panic", 1, args.len()));
                }
                for a in args { self.check_expr(a); }
                if args.len() == 1 {
                    if let Some(t) = self.infer_expr_type(&args[0]) {
                        if !types_exact_eq(&Type::String, &t) {
                            self.err(args[0].span, crate::messages::sema_type_mismatch("panic", &type_name(&Type::String), &type_name(&t)));
                        }
                    }
                }
                return;
            }
            if let Some(sym) = self.lookup_var(name, callee.span) {
                if let Type::Function(params, ret) = self.resolve_type(&sym.ty) {
                    self.mark_used(name);
                    let sig = FuncSig { ret: *ret, params, span, generics: Vec::new(), is_variadic: false };
                    self.check_sig_args(name, &sig, args, span);
                    return;
                }
            }
            if let Some(sig) = self.funcs.get(name).cloned() {
                self.check_sig_args(name, &sig, args, span);
            } else if self.generic_funcs.contains_key(name) {
                self.err(span, crate::messages::sema_generic_type_args_required(name));
            } else {
                self.err(callee.span, crate::messages::sema_undefined_function(name));
            }
            return;
        }
        self.check_expr(callee);
        self.err(span, crate::messages::sema_not_callable("<expression>"));
    }

    fn check_sig_args(&mut self, name: &str, sig: &FuncSig, args: &[Expr], span: Span) {
        if !sig.is_variadic && sig.params.len() != args.len() {
            self.err(span, crate::messages::sema_func_arity(name, sig.params.len(), args.len()));
        } else if sig.is_variadic && args.len() < sig.params.len() {
            self.err(span, crate::messages::sema_func_arity(name, sig.params.len(), args.len()));
        } else {
            for (p, a) in sig.params.iter().zip(args.iter()) {
                self.check_argument(p, a);
            }
            // Extra variadic arguments are checked as expressions.
            if sig.is_variadic {
                for a in args.iter().skip(sig.params.len()) {
                    self.check_expr(a);
                }
            }
        }
    }

    fn check_generic_call(&mut self, callee: &Expr, type_args: &[Type], args: &[Expr], span: Span) {
        let ExprKind::Ident(name) = &callee.kind else {
            self.err(span, crate::messages::sema_not_callable("<expression>"));
            return;
        };
        let Some(func) = self.generic_funcs.get(name).cloned() else {
            if self.funcs.contains_key(name) {
                self.err(span, crate::messages::sema_not_generic(name));
            } else {
                self.err(span, crate::messages::sema_undefined_function(name));
            }
            return;
        };
        if func.generics.len() != type_args.len() {
            self.err(span, crate::messages::sema_generic_arity(name, func.generics.len(), type_args.len()));
            return;
        }
        let mut map = HashMap::new();
        for (g, t) in func.generics.iter().zip(type_args.iter()) {
            let resolved = self.resolve_type(t);
            self.check_type_known(&resolved, span);
            map.insert(g.clone(), resolved);
        }
        let params: Vec<Type> = func.params.iter().map(|p| self.resolve_type(&substitute_type(&p.0, &map))).collect();
        if params.len() != args.len() {
            self.err(span, crate::messages::sema_func_arity(name, params.len(), args.len()));
        } else {
            for (p, a) in params.iter().zip(args.iter()) {
                self.check_argument(p, a);
            }
        }
    }

    fn check_array_method(&mut self, obj: &Expr, elem: &Type, method: &str, args: &[Expr], span: Span) {
        match method {
            "push" => {
                if args.len() != 1 {
                    self.err(span, crate::messages::sema_func_arity("push", 1, args.len()));
                } else {
                    self.check_argument(elem, &args[0]);
                }
                self.check_mutable_lvalue(obj, method, span);
            }
            "pop" => {
                if !args.is_empty() {
                    self.err(span, crate::messages::sema_func_arity("pop", 0, args.len()));
                }
                self.check_mutable_lvalue(obj, method, span);
            }
            "slice" => {
                if args.len() != 2 {
                    self.err(span, crate::messages::sema_func_arity("slice", 2, args.len()));
                } else {
                    for a in args {
                        self.check_expr(a);
                        if let Some(t) = self.infer_expr_type(a) {
                            if !is_integer(&t) {
                                self.err(a.span, crate::messages::sema_index_type(&type_name(&t)));
                            }
                        }
                    }
                }
                self.check_expr(obj);
            }
            "insert" => {
                if args.len() != 2 {
                    self.err(span, crate::messages::sema_func_arity("insert", 2, args.len()));
                } else {
                    self.check_expr(&args[0]);
                    if let Some(t) = self.infer_expr_type(&args[0]) {
                        if !is_integer(&t) {
                            self.err(args[0].span, crate::messages::sema_index_type(&type_name(&t)));
                        }
                    }
                    self.check_argument(elem, &args[1]);
                }
                self.check_mutable_lvalue(obj, method, span);
            }
            "remove" => {
                if args.len() != 1 {
                    self.err(span, crate::messages::sema_func_arity("remove", 1, args.len()));
                } else {
                    self.check_expr(&args[0]);
                    if let Some(t) = self.infer_expr_type(&args[0]) {
                        if !is_integer(&t) {
                            self.err(args[0].span, crate::messages::sema_index_type(&type_name(&t)));
                        }
                    }
                }
                self.check_mutable_lvalue(obj, method, span);
            }
            "clear" => {
                if !args.is_empty() {
                    self.err(span, crate::messages::sema_func_arity("clear", 0, args.len()));
                }
                self.check_mutable_lvalue(obj, method, span);
            }
            _ => self.err(span, crate::messages::sema_member_unknown(method)),
        }
    }

    fn check_mutable_lvalue(&mut self, obj: &Expr, method: &str, span: Span) {
        match &obj.kind {
            ExprKind::Super | ExprKind::This => {
                // type resolved in infer; nothing to check
            }
            ExprKind::Ident(name) => {
                if let Some(sym) = self.lookup_var(name, span) {
                    if sym.is_const {
                        self.err(span, crate::messages::sema_cannot_assign_const(name));
                    }
                }
                self.check_expr(obj);
            }
            ExprKind::Index(_, _) | ExprKind::Member(_, _) => self.check_expr(obj),
            _ => self.err(span, crate::messages::sema_method_requires_lvalue(method)),
        }
    }

    fn check_printf(&mut self, args: &[Expr], span: Span) {
        if args.is_empty() {
            return;
        }
        for a in args.iter().skip(1) {
            self.check_expr(a);
        }
        match &args[0].kind {
            ExprKind::InterpolatedString(parts) => {
                let positional = parts.iter().filter(|p| matches!(p, InterpPart::Positional(_))).count();
                if positional > args.len() - 1 {
                    self.err(span, crate::messages::sema_printf_missing_args(positional, args.len() - 1));
                } else if args.len() - 1 > positional {
                    self.err(span, crate::messages::sema_printf_extra_args(positional, args.len() - 1));
                }
                for p in parts {
                    if let InterpPart::Expr(e, _) = p {
                        self.check_expr(e);
                    }
                }
            }
            ExprKind::Str(text) => {
                if text.contains('%') {
                    self.warn_note(
                        span,
                        crate::messages::sema_raw_printf_deprecated(),
                        crate::messages::sema_raw_printf_deprecated_note(),
                    );
                }
                if args.len() > 1 {
                    self.err(span, crate::messages::sema_printf_raw_args());
                }
            }
            _ => {
                self.check_expr(&args[0]);
                self.err(span, crate::messages::sema_printf_format_type());
            }
        }
    }

    fn check_struct_literal(&mut self, ty: &Type, fields: &[(String, Expr, Span)], span: Span) {
        self.check_type_known(ty, span);
        let resolved = self.resolve_type(ty);
        let Some(def) = self.struct_fields(&resolved) else {
            self.err(span, crate::messages::sema_not_struct(&type_name(&resolved)));
            return;
        };
        let is_union = self.is_union(&resolved);
        if is_union && fields.len() != 1 {
            self.err(span, crate::messages::sema_union_one_field());
        }
        let mut seen = HashSet::new();
        for (name, val, fsp) in fields {
            if !seen.insert(name.clone()) {
                self.err(*fsp, crate::messages::sema_duplicate_field(name));
                continue;
            }
            match def.iter().find(|(n, _, _)| n == name) {
                Some((_, fty, _)) => self.check_argument(fty, val),
                None => self.err(*fsp, crate::messages::sema_unknown_field(&type_name(&resolved), name)),
            }
        }
        if !is_union {
            for (name, _, _) in &def {
                if !seen.contains(name) {
                    self.err(span, crate::messages::sema_missing_field(&type_name(&resolved), name));
                }
            }
        }
    }

    fn infer_expr_type(&self, e: &Expr) -> Option<Type> {
        match &e.kind {
            ExprKind::Int(v) => Some(int_literal_type(*v)),
            ExprKind::UInt(_) => Some(Type::Uint128),
            ExprKind::Float(_) => Some(Type::Float64),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Str(_) | ExprKind::InterpolatedString(_) => Some(Type::String),
            ExprKind::Char(_) => Some(Type::Char),
            ExprKind::Super => self.current_base.clone(),
            ExprKind::This => self.current_self.clone(),
            ExprKind::Ident(name) => self.lookup_var(name, e.span).map(|s| match &s.ty {
                Type::Ref(inner) | Type::Ptr(inner) => (**inner).clone(),
                other => other.clone(),
            }).or_else(|| self.funcs.get(name).map(|sig| {
                Type::Function(sig.params.clone(), Box::new(sig.ret.clone()))
            })),
            ExprKind::EnumVariantCtor(enum_name, _, _) => Some(Type::Named(enum_name.clone())),
            ExprKind::Lambda(l) => Some(Type::Function(
                l.params.iter().map(|p| self.resolve_type(&p.0)).collect(),
                Box::new(self.resolve_type(&l.ret)),
            )),
            ExprKind::Tuple(items) => Some(Type::Tuple(items.iter().map(|e| self.infer_expr_type(e).unwrap_or(Type::Int32)).collect())),
            ExprKind::TupleIndex(base, idx) => match self.infer_expr_type(base)? {
                Type::Tuple(items) => items.get(*idx).cloned(),
                _ => None,
            },
            ExprKind::Await(inner) => match self.infer_expr_type(inner)? {
                Type::Task(t) => Some(*t),
                _ => None,
            },
            ExprKind::Array(elems) => {
                if elems.is_empty() {
                    None
                } else {
                    let inner = elems.first().and_then(|e| self.infer_expr_type(e)).unwrap_or(Type::Int32);
                    Some(Type::Array(Box::new(inner)))
                }
            }
            ExprKind::Index(base, _) => match self.infer_expr_type(base)? {
                Type::Array(inner) => Some(*inner),
                _ => None,
            },
            ExprKind::Call(callee, _args) => {
                if let ExprKind::Ident(name) = &callee.kind {
                    if name == "input" {
                        return Some(Type::String);
                    }
                    if name == "printf" {
                        return Some(Type::Void);
                    }
                    return self.funcs.get(name).map(|s| {
                        if self.async_funcs.contains(name) {
                            Type::Task(Box::new(s.ret.clone()))
                        } else {
                            s.ret.clone()
                        }
                    });
                }
                if let ExprKind::Member(obj, method) = &callee.kind {
                    if let ExprKind::Ident(m) = &obj.kind {
                        if !self.is_accessible(m) {
                            if m == "io" && method == "input" {
                                return Some(Type::String);
                            }
                            if m == "io" && method == "printf" {
                                return Some(Type::Void);
                            }
                            if m == "arena" && method == "checkpoint" {
                                return Some(Type::Uint64);
                            }
                            if m == "arena" && method == "reset" {
                                return Some(Type::Void);
                            }
                            let key = format!("{}.{}", m, method);
                            if let Some(sig) = self.module_funcs.get(&key) {
                                return Some(sig.ret.clone());
                            }
                        }
                    }
                    if let Some(ot) = self.infer_expr_type(obj) {
                        let resolved = self.resolve_type(&ot);
                        if let Type::Dyn(tr) = &resolved {
                            return self.traits.get(tr).and_then(|d| d.methods.get(method)).map(|s| s.ret.clone());
                        }
                        if let Type::Array(inner) = resolved {
                            return match method.as_str() {
                                "pop" | "remove" => Some(*inner),
                                "slice" => Some(Type::Array(inner)),
                                "push" | "insert" | "clear" => Some(Type::Void),
                                _ => None,
                            };
                        }
                        return self.find_method(&ot, method).map(|s| s.ret);
                    }
                }
                None
            }
            ExprKind::GenericCall(callee, type_args, _) => {
                if let ExprKind::Ident(name) = &callee.kind {
                    let func = self.generic_funcs.get(name)?;
                    if func.generics.len() != type_args.len() {
                        return None;
                    }
                    let map: HashMap<String, Type> = func.generics.iter().cloned().zip(type_args.iter().map(|t| self.resolve_type(t))).collect();
                    return Some(self.resolve_type(&substitute_type(&func.ret_type, &map)));
                }
                None
            }
            ExprKind::Member(obj, field) => {
                if let ExprKind::Ident(m) = &obj.kind {
                    if !self.is_accessible(m) {
                        if let Some(sym) = self.module_globals.get(&format!("{}.{}", m, field)) {
                            return Some(sym.ty.clone());
                        }
                        if let Some(def) = self.enums.get(m) {
                            if def.variants.iter().any(|(v, _, _, _)| v == field) {
                                return Some(Type::Named(m.clone()));
                            }
                        }
                    }
                }
                match self.infer_expr_type(obj)? {
                    Type::Array(inner) => {
                        if field == "len" || field == "capacity" {
                            Some(Type::Int32)
                        } else {
                            let _ = inner;
                            None
                        }
                    }
                    ot => self.struct_fields(&ot)?.into_iter().find(|(n, _, _)| n == field).map(|(_, t, _)| t),
                }
            }
            ExprKind::Binary(l, op, _) => match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::And | BinOp::Or => Some(Type::Bool),
                _ => {
                    if let Some(lt) = self.infer_expr_type(l) {
                        if self.is_user_type(&lt) {
                            if let Some(mname) = Self::operator_method(op) {
                                if let Some(sig) = self.find_method(&lt, mname) {
                                    return Some(sig.ret);
                                }
                            }
                        }
                        Some(lt)
                    } else {
                        None
                    }
                }
            },
            ExprKind::Unary(UnOp::Not, _) => Some(Type::Bool),
            ExprKind::Unary(UnOp::Neg, inner) => {
                let t = self.infer_expr_type(inner)?;
                if self.is_user_type(&t) {
                    self.find_method(&t, "neg").map(|s| s.ret)
                } else {
                    Some(t)
                }
            }
            ExprKind::Assign(l, _) => self.infer_expr_type(l),
            ExprKind::Cast(_, t) => Some(self.resolve_type(t)),
            ExprKind::Group(inner) => self.infer_expr_type(inner),
            ExprKind::Ternary(_, a, b) => self.infer_expr_type(a).or_else(|| self.infer_expr_type(b)),
            ExprKind::StructLiteral(ty, _) => Some(self.resolve_type(ty)),
            ExprKind::UserLiteral(_, suffix) => self.literal_sigs.get(suffix).map(|s| s.ret.clone()),
        }
    }
}

pub fn analyze(program: &Program, filename: &str, source: &str, include_dirs: &[PathBuf]) -> Result<(), String> {
    analyze_with(program, filename, source, include_dirs, false)
}

/// Analyze with warning severity control. With `warn_error`, warnings are
/// rendered as errors and make the analysis fail.
pub fn analyze_with(program: &Program, filename: &str, source: &str, include_dirs: &[PathBuf], warn_error: bool) -> Result<(), String> {
    let base_dir = Path::new(filename).parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut a = Analyzer::new(filename, source, base_dir.clone(), include_dirs.to_vec());
    a.warn_error = warn_error;
    a.load_includes(program, &base_dir);
    a.register_types(program);
    a.register_classes(program);
    a.register_externs(program);
    a.register_traits(program);
    a.register_impls(program);
    a.register_signatures(program);
    a.register_literals(program);

    a.push_scope();
    for item in &program.items {
        if let Item::VarDecl(v) = item {
            if !v.is_global {
                let ty = a.resolve_type(&v.ty);
                a.check_type_known(&v.ty, v.span);
                a.declare_local(&v.name, ty, v.is_const, v.init.is_some(), v.span, SymKind::Var);
            }
        }
    }

    for item in &program.items {
        match item {
            Item::GlobalVar(v) => a.analyze_global_var(v),
            Item::VarDecl(v) => a.analyze_var_decl_item(v),
            Item::Function(f) => a.analyze_function(f, None, &f.generics),
            Item::Impl(im) => {
                let owner = a.resolve_type(&im.ty);
                for m in &im.methods {
                    a.analyze_function(m, Some(owner.clone()), &[im.generics.clone(), m.generics.clone()].concat());
                }
            }
            Item::Class(c) => {
                let owner = a.resolve_type(&Type::Named(c.name.clone()));
                for m in &c.methods {
                    a.analyze_function(m, Some(owner.clone()), &[]);
                }
                if let Some(ctor) = &c.constructor {
                    let f = Function {
                        generics: Vec::new(), ret_type: Type::Void, name: "init".into(),
                        params: ctor.params.clone(), body: ctor.body.clone(), span: ctor.span,
                        origin: None, is_async: false,
                    };
                    a.analyze_function(&f, Some(owner.clone()), &[]);
                }
            }
            Item::Include(_, _) | Item::ImportAs(_, _, _) | Item::Export(_, _) | Item::Extern(_) | Item::Struct(_) | Item::Union(_)
            | Item::Enum(_) | Item::TypeAlias(_) | Item::Trait(_) | Item::Literal(_) | Item::Macro(_) => {}
        }
    }

    let top_end = program
        .items
        .last()
        .map(|i| match i {
            Item::Function(f) => f.span,
            Item::GlobalVar(v) => v.span,
            Item::VarDecl(v) => v.span,
            Item::Include(_, s) | Item::ImportAs(_, _, s) | Item::Export(_, s) => *s,
            Item::Extern(e) => e.span,
            Item::Struct(s) | Item::Union(s) => s.span,
            Item::Enum(e) => e.span,
            Item::TypeAlias(t) => t.span,
            Item::Trait(t) => t.span,
            Item::Impl(i) => i.span,
            Item::Literal(l) => l.span,
            Item::Macro(m) => m.span,
            Item::Class(c) => c.span,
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

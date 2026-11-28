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
) -> Result<(String, Vec<PathBuf>), String> {
    let mut cg = Codegen::new(base_dir.to_path_buf(), filename.to_string(), source.to_string(), options);
    let main_canon = fs::canonicalize(filename).unwrap_or_else(|_| PathBuf::from(filename));
    cg.include_stack.push(main_canon);
    cg.collect_program(program, base_dir)?;
    cg.prepare_instances();
    cg.collect_lambdas_and_types();
    Ok((cg.emit()?, cg.link_inputs.clone()))
}

#[derive(Clone)]
struct InstStruct {
    c_name: String,
    name: String,
    fields: Vec<(String, Type)>,
    is_union: bool,
}

#[derive(Clone)]
struct InstFunc {
    c_name: String,
    func: Function,
    env: HashMap<String, Type>,
}

#[derive(Clone)]
struct CMethod {
    c_name: String,
    #[allow(dead_code)]
    params: Vec<Type>,
    #[allow(dead_code)]
    ret: Type,
}

#[derive(Clone)]
struct GenericMethod {
    owner: Type,
    generics: Vec<String>,
    func: Function,
}

#[derive(Clone)]
struct LambdaInfo {
    name: String,
    lambda: LambdaExpr,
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
    link_inputs: Vec<PathBuf>,
    functions: Vec<Function>,
    externs: Vec<ExternDecl>,
    inst_funcs: Vec<InstFunc>,
    generic_funcs: HashMap<String, Function>,
    generic_call_names: HashMap<(String, String), String>,
    globals: Vec<VarDecl>,
    global_names: HashSet<String>,
    global_stmt_names: HashSet<String>,
    global_inits: Vec<Stmt>,
    exports: HashSet<String>,
    module_funcs: HashMap<String, String>,
    module_globals: HashMap<String, String>,
    top_stmts_as_main: Vec<Stmt>,
    scopes: Vec<HashMap<String, Type>>,
    func_ret: HashMap<String, Type>,
    func_params: HashMap<String, Vec<Type>>,
    struct_defs: HashMap<String, StructDecl>,
    enum_defs: HashMap<String, EnumDecl>,
    alias_defs: HashMap<String, TypeAlias>,
    union_names: HashSet<String>,
    inst_structs: HashMap<String, InstStruct>,
    methods: HashMap<(String, String), CMethod>,
    generic_methods: Vec<GenericMethod>,
    instantiated_methods: HashSet<String>,
    literal_funcs: HashMap<String, String>,
    current_origin: Option<(String, String)>,
    current_env: HashMap<String, Type>,
    temp_counter: usize,
    lambdas: Vec<LambdaInfo>,
    lambda_names: HashMap<(usize, usize), String>,
    fn_type_defs: Vec<(String, Vec<Type>, Type)>,
    fn_type_names: HashMap<String, String>,
    async_funcs: HashSet<String>,
    task_rets: Vec<Type>,
    tuple_types: Vec<Type>,
    traits: HashMap<String, TraitDecl>,
    dyn_impls: Vec<(String, Type)>,
    class_bases: HashMap<String, String>,
    current_base: Option<Type>,
    current_self: Option<Type>,
    current_self_is_ptr: bool,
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
            link_inputs: Vec::new(),
            functions: Vec::new(),
            externs: Vec::new(),
            inst_funcs: Vec::new(),
            generic_funcs: HashMap::new(),
            generic_call_names: HashMap::new(),
            globals: Vec::new(),
            global_names: HashSet::new(),
            global_stmt_names: HashSet::new(),
            global_inits: Vec::new(),
            exports: HashSet::new(),
            module_funcs: HashMap::new(),
            module_globals: HashMap::new(),
            top_stmts_as_main: Vec::new(),
            scopes: vec![HashMap::new()],
            func_ret: HashMap::new(),
            func_params: HashMap::new(),
            struct_defs: HashMap::new(),
            enum_defs: HashMap::new(),
            alias_defs: HashMap::new(),
            union_names: HashSet::new(),
            inst_structs: HashMap::new(),
            methods: HashMap::new(),
            generic_methods: Vec::new(),
            instantiated_methods: HashSet::new(),
            literal_funcs: HashMap::new(),
            current_origin: None,
            current_env: HashMap::new(),
            temp_counter: 0,
            lambdas: Vec::new(),
            lambda_names: HashMap::new(),
            fn_type_defs: Vec::new(),
            fn_type_names: HashMap::new(),
            async_funcs: HashSet::new(),
            task_rets: Vec::new(),
            tuple_types: Vec::new(),
            traits: HashMap::new(),
            dyn_impls: Vec::new(),
            class_bases: HashMap::new(),
            current_base: None,
            current_self: None,
            current_self_is_ptr: false,
        }
    }

    fn next_temp(&mut self) -> usize {
        let n = self.temp_counter;
        self.temp_counter += 1;
        n
    }

    // ------------------------------------------------------------------
    // Type registry
    // ------------------------------------------------------------------

    fn substitute(&self, t: &Type) -> Type {
        let merged = substitute_type(t, &self.current_env);
        substitute_type(&merged, &HashMap::new())
    }

    fn resolve_type(&self, t: &Type) -> Type {
        self.resolve_type_depth(&self.substitute(t), 0)
    }

    fn resolve_type_depth(&self, t: &Type, depth: usize) -> Type {
        if depth > 32 {
            return t.clone();
        }
        match t {
            Type::Named(n) if n == "int" => Type::Int32,
            Type::Named(n) => {
                if let Some(alias) = self.alias_defs.get(n) {
                    if alias.generics.is_empty() {
                        return self.resolve_type_depth(&alias.ty, depth + 1);
                    }
                }
                Type::Named(n.clone())
            }
            Type::Generic(n, args) => {
                let args: Vec<Type> = args.iter().map(|a| self.resolve_type_depth(a, depth + 1)).collect();
                if let Some(alias) = self.alias_defs.get(n) {
                    if alias.generics.len() == args.len() {
                        let map: HashMap<String, Type> = alias.generics.iter().cloned().zip(args.iter().cloned()).collect();
                        let sub = substitute_type(&alias.ty, &map);
                        return self.resolve_type_depth(&sub, depth + 1);
                    }
                }
                Type::Generic(n.clone(), args)
            }
            Type::Array(inner) => Type::Array(Box::new(self.resolve_type_depth(inner, depth + 1))),
            Type::Ptr(inner) => Type::Ptr(Box::new(self.resolve_type_depth(inner, depth + 1))),
            Type::Ref(inner) => Type::Ref(Box::new(self.resolve_type_depth(inner, depth + 1))),
            other => other.clone(),
        }
    }

    fn type_key(&self, t: &Type) -> String {
        mangle_type(&self.resolve_type(t))
    }

    fn struct_instance_cname(&self, n: &str, args: &[Type]) -> String {
        if args.is_empty() {
            format!("cyz_{}", n)
        } else {
            let parts: Vec<String> = args.iter().map(|a| mangle_type(&self.resolve_type(a))).collect();
            format!("cyz_{}_{}", n, parts.join("_"))
        }
    }

    fn cty(&self, t: &Type) -> String {
        let t = self.resolve_type(t);
        match &t {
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
            Type::Ptr(inner) => format!("{}*", self.cty(inner)),
            Type::Ref(inner) => format!("{}*", self.cty(inner)),
            Type::Named(n) => format!("cyz_{}", n),
            Type::Generic(n, args) => self.struct_instance_cname(n, args),
            Type::Function(params, ret) => self.fn_type_name(params, ret),
            Type::Task(inner) => format!("cyz_task_{}*", mangle_type(&self.resolve_type(inner))),
            Type::Dyn(name) => format!("cyz_dyn_{}", name),
            Type::Tuple(items) => format!("cyz_tuple_{}", items.iter().map(|t| mangle_type(&self.resolve_type(t))).collect::<Vec<_>>().join("_")),
        }
    }

    fn fn_type_name(&self, params: &[Type], ret: &Type) -> String {
        let mut key = String::from("fn");
        for p in params {
            key.push('_');
            key.push_str(&mangle_type(&self.resolve_type(p)));
        }
        key.push_str("__r_");
        key.push_str(&mangle_type(&self.resolve_type(ret)));
        format!("cyz_{}", key)
    }

    fn register_type(&mut self, t: &Type) {
        match t {
            Type::Function(params, ret) => {
                for p in params {
                    self.register_type(p);
                }
                self.register_type(ret);
                let name = self.fn_type_name(params, ret);
                if !self.fn_type_names.contains_key(&name) {
                    self.fn_type_names.insert(name.clone(), name.clone());
                    self.fn_type_defs.push((name, params.clone(), (**ret).clone()));
                }
            }
            Type::Array(inner) | Type::Ptr(inner) | Type::Ref(inner) | Type::Task(inner) => self.register_type(inner),
            Type::Dyn(_) => {}
            Type::Tuple(items) => {
                for t in items { self.register_type(t); }
                let key = mangle_type(&Type::Tuple(items.clone()));
                if !self.tuple_types.iter().any(|t| mangle_type(t) == key) {
                    self.tuple_types.push(Type::Tuple(items.clone()));
                }
            }
            Type::Generic(_, args) => {
                for a in args {
                    self.register_type(a);
                }
            }
            _ => {}
        }
    }

    fn collect_types_in_stmts(&mut self, stmts: &[Stmt]) {
        for st in stmts {
            match st {
            Stmt::VarDecl(v) => {
                    self.register_type(&v.ty);
                    if let Some(init) = &v.init { self.collect_types_in_expr(init); }
                }
                Stmt::Expr(e) | Stmt::Throw(e, _) => self.collect_types_in_expr(e),
                Stmt::FieldDecl { ty, init, .. } => { self.register_type(ty); if let Some(e) = init { self.collect_types_in_expr(e); } }
                Stmt::New { class_name, args, .. } => {
                    self.register_type(&Type::Named(class_name.clone()));
                    for a in args { self.collect_types_in_expr(a); }
                }
                Stmt::Return(e, _) => { if let Some(e) = e { self.collect_types_in_expr(e); } }
                Stmt::If { cond, then_body, else_body, .. } => {
                    self.collect_types_in_expr(cond);
                    self.collect_types_in_stmts(then_body);
                    if let Some(eb) = else_body { self.collect_types_in_stmts(eb); }
                }
                Stmt::For { init, cond, post, body, .. } => {
                    if let Some(i) = init { self.collect_types_in_stmts(std::slice::from_ref(i)); }
                    if let Some(c) = cond { self.collect_types_in_expr(c); }
                    if let Some(p) = post { self.collect_types_in_expr(p); }
                    self.collect_types_in_stmts(body);
                }
                Stmt::While { cond, body, .. } | Stmt::DoWhile { cond, body, .. } => {
                    self.collect_types_in_expr(cond);
                    self.collect_types_in_stmts(body);
                }
                Stmt::Forever { body, .. } | Stmt::Block(body, _) => self.collect_types_in_stmts(body),
                Stmt::Switch { scrutinee, cases, .. } => {
                    self.collect_types_in_expr(scrutinee);
                    for c in cases {
                        if let Some(l) = &c.label { self.collect_types_in_expr(l); }
                        self.collect_types_in_stmts(&c.body);
                    }
                }
                Stmt::PtrDecl { ty, target, .. } | Stmt::RefDecl { ty, target, .. } => {
                    self.register_type(ty);
                    self.collect_types_in_expr(target);
                }
                Stmt::Unptr { ty, target, .. } | Stmt::Unref { ty, target, .. } => {
                    self.register_type(ty);
                    self.collect_types_in_expr(target);
                }
                Stmt::Unvar { ty, .. } => self.register_type(ty),
                Stmt::Match { scrutinee, arms, .. } => {
                    self.collect_types_in_expr(scrutinee);
                    for a in arms {
                        self.collect_types_in_stmts(&a.body);
                        if let Some(g) = &a.guard { self.collect_types_in_expr(g); }
                    }
                }
                Stmt::Try { body, catch_body, .. } => {
                    self.collect_types_in_stmts(body);
                    self.collect_types_in_stmts(catch_body);
                }
                Stmt::Break(_) | Stmt::Continue(_) => {}
                Stmt::Splice(body, _) => self.collect_types_in_stmts(body),
            }
        }
    }

    fn collect_types_in_expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Super | ExprKind::This => {}
            ExprKind::EnumVariantCtor(_, _, args) => {
                for a in args { self.collect_types_in_expr(a); }
            }
            ExprKind::Lambda(l) => {
                for (ty, _, _) in &l.params { self.register_type(ty); }
                self.register_type(&l.ret);
                let key = (l.span.start, l.span.end);
                if !self.lambda_names.contains_key(&key) {
                    let name = format!("cyz_lambda_{}", self.lambdas.len());
                    self.lambda_names.insert(key, name.clone());
                    self.lambdas.push(LambdaInfo { name, lambda: (**l).clone() });
                }
                self.collect_types_in_stmts(&l.body);
            }
            ExprKind::Array(items) => for i in items { self.collect_types_in_expr(i); },
            ExprKind::Index(a, b) | ExprKind::Assign(a, b) | ExprKind::Binary(a, _, b) => {
                self.collect_types_in_expr(a);
                self.collect_types_in_expr(b);
            }
            ExprKind::Call(c, args) => {
                self.collect_types_in_expr(c);
                for a in args { self.collect_types_in_expr(a); }
            }
            ExprKind::GenericCall(c, tys, args) => {
                self.collect_types_in_expr(c);
                for t in tys { self.register_type(t); }
                for a in args { self.collect_types_in_expr(a); }
            }
            ExprKind::Member(o, _) | ExprKind::Unary(_, o) | ExprKind::Group(o) | ExprKind::UserLiteral(o, _) => self.collect_types_in_expr(o),
            ExprKind::Cast(o, t) => { self.collect_types_in_expr(o); self.register_type(t); }
            ExprKind::Tuple(items) => {
                for i in items { self.collect_types_in_expr(i); }
                self.register_type(&Type::Tuple(items.iter().map(|e| self.infer_expr_type(e).unwrap_or(Type::Int32)).collect()));
            }
            ExprKind::TupleIndex(base, _) => self.collect_types_in_expr(base),
            ExprKind::Await(inner) => self.collect_types_in_expr(inner),
            ExprKind::Ternary(a, b, c) => { self.collect_types_in_expr(a); self.collect_types_in_expr(b); self.collect_types_in_expr(c); }
            ExprKind::StructLiteral(t, fields) => {
                self.register_type(t);
                for (_, v, _) in fields { self.collect_types_in_expr(v); }
            }
            ExprKind::InterpolatedString(parts) => {
                for p in parts {
                    if let InterpPart::Expr(ex, _) = p { self.collect_types_in_expr(ex); }
                }
            }
            ExprKind::Int(_) | ExprKind::UInt(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Char(_) | ExprKind::Ident(_) => {}
        }
    }

    fn collect_lambdas_and_types(&mut self) {
        for f in &self.functions.clone() {
            self.register_type(&f.ret_type);
            for (ty, _, _) in &f.params { self.register_type(ty); }
            self.collect_types_in_stmts(&f.body);
            if f.is_async {
                let ret = self.resolve_type(&f.ret_type);
                let key = mangle_type(&ret);
                if !self.task_rets.iter().any(|t| mangle_type(t) == key) {
                    self.task_rets.push(ret);
                }
            }
        }
        for inst in &self.inst_funcs.clone() {
            self.register_type(&inst.func.ret_type);
            for (ty, _, _) in &inst.func.params { self.register_type(ty); }
            self.collect_types_in_stmts(&inst.func.body);
        }
        for g in &self.globals.clone() {
            self.register_type(&g.ty);
            if let Some(init) = &g.init { self.collect_types_in_expr(init); }
        }
        for s in &self.global_inits.clone() { self.collect_types_in_stmts(std::slice::from_ref(s)); }
        for s in &self.top_stmts_as_main.clone() { self.collect_types_in_stmts(std::slice::from_ref(s)); }
        let inst_structs: Vec<InstStruct> = self.inst_structs.values().cloned().collect();
        for def in &inst_structs {
            for (_, ty) in &def.fields { self.register_type(ty); }
        }
    }

    fn ckind(&self, t: &Type) -> &'static str {
        let t = self.resolve_type(t);
        match &t {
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
            Type::Ptr(_) | Type::Ref(_) | Type::Void => "CYZ_PTR",
            Type::Named(n) if self.enum_defs.contains_key(n) => "CYZ_ENUM",
            Type::Named(_) | Type::Generic(_, _) => "CYZ_CUSTOM",
            Type::Function(_, _) | Type::Task(_) | Type::Dyn(_) | Type::Tuple(_) => "CYZ_PTR",
        }
    }

    fn fmt_fn(&self, t: &Type) -> String {
        format!("cyz_fmt_{}", self.type_key(t))
    }

    fn struct_fields_of(&self, t: &Type) -> Option<Vec<(String, Type)>> {
        let t = self.resolve_type(t);
        match t {
            Type::Named(n) if self.enum_has_payload(&n) => Some(vec![("tag".to_string(), Type::Int32)]),
            Type::Named(n) => self.inst_structs.get(&mangle_type(&Type::Named(n))).map(|s| s.fields.clone()),
            Type::Generic(n, args) => self.inst_structs.get(&mangle_type(&Type::Generic(n, args))).map(|s| s.fields.clone()),
            _ => None,
        }
    }

    fn is_struct_like(&self, t: &Type) -> bool {
        match self.resolve_type(t) {
            Type::Named(n) => self.struct_defs.contains_key(&n),
            Type::Generic(n, _) => self.struct_defs.contains_key(&n),
            _ => false,
        }
    }

    fn is_enum(&self, t: &Type) -> bool {
        matches!(self.resolve_type(t), Type::Named(n) if self.enum_defs.contains_key(&n))
    }

    // ------------------------------------------------------------------
    // Collection
    // ------------------------------------------------------------------

    fn register_function(&mut self, f: &Function) {
        if f.is_async {
            self.async_funcs.insert(f.name.clone());
        }
        if !f.generics.is_empty() {
            self.generic_funcs.insert(f.name.clone(), f.clone());
            return;
        }
        self.func_ret.insert(f.name.clone(), self.resolve_type(&f.ret_type));
        self.func_params.insert(f.name.clone(), f.params.iter().map(|p| self.resolve_type(&p.0)).collect());
        self.functions.push(f.clone());
    }

    fn register_struct(&mut self, s: &StructDecl, is_union: bool) {
        if self.struct_defs.contains_key(&s.name) || self.enum_defs.contains_key(&s.name) || self.alias_defs.contains_key(&s.name) {
            return;
        }
        self.struct_defs.insert(s.name.clone(), s.clone());
        if is_union {
            self.union_names.insert(s.name.clone());
        }
        if s.generics.is_empty() {
            self.instantiate_struct(&Type::Named(s.name.clone()));
        }
    }

    fn register_enum(&mut self, e: &EnumDecl) {
        if self.struct_defs.contains_key(&e.name) || self.enum_defs.contains_key(&e.name) || self.alias_defs.contains_key(&e.name) {
            return;
        }
        self.enum_defs.insert(e.name.clone(), e.clone());
    }

    fn register_alias(&mut self, a: &TypeAlias) {
        if self.struct_defs.contains_key(&a.name) || self.enum_defs.contains_key(&a.name) || self.alias_defs.contains_key(&a.name) {
            return;
        }
        self.alias_defs.insert(a.name.clone(), a.clone());
    }

    fn register_impl(&mut self, im: &ImplDecl) {
        let owner = im.ty.clone();
        let owner_generic = !im.generics.is_empty();
        for m in &im.methods {
            let m_generic = !m.generics.is_empty();
            if owner_generic || m_generic {
                self.generic_methods.push(GenericMethod {
                    owner: owner.clone(),
                    generics: [im.generics.clone(), m.generics.clone()].concat(),
                    func: m.clone(),
                });
            } else {
                self.register_concrete_method(&owner, m, &[]);
            }
        }
    }

    fn concrete_method_name(&self, owner: &Type, name: &str, generic_args: &[Type]) -> String {
        if generic_args.is_empty() {
            format!("{}__{}", self.cty(owner), name)
        } else {
            let parts: Vec<String> = generic_args.iter().map(|a| mangle_type(&self.resolve_type(a))).collect();
            format!("{}__{}_{}", self.cty(owner), name, parts.join("_"))
        }
    }

    fn register_concrete_method(&mut self, owner: &Type, method: &Function, generic_args: &[Type]) {
        let c_name = self.concrete_method_name(owner, &method.name, generic_args);
        if self.methods.contains_key(&(self.type_key(owner), method.name.clone())) && generic_args.is_empty() {
            return;
        }
        let mut func = method.clone();
        func.name = c_name.clone();
        func.params.insert(0, (owner.clone(), "self".to_string(), method.span));
        let ret = self.resolve_type(&method.ret_type);
        let params = func.params.iter().map(|p| self.resolve_type(&p.0)).collect::<Vec<_>>();
        self.func_ret.insert(c_name.clone(), ret.clone());
        self.func_params.insert(c_name.clone(), params.clone());
        self.methods.insert(
            (self.type_key(owner), method.name.clone()),
            CMethod { c_name: c_name.clone(), params, ret },
        );
        self.functions.push(func);
    }

    fn add_global(&mut self, v: &VarDecl, from_stmt: bool) {
        self.add_global_renamed(v, from_stmt, None);
    }

    fn add_global_renamed(&mut self, v: &VarDecl, from_stmt: bool, c_name: Option<String>) {
        let key = c_name.clone().unwrap_or_else(|| v.name.clone());
        if self.global_names.contains(&key) {
            return;
        }
        self.global_names.insert(key.clone());
        let resolved = self.resolve_type(&v.ty);
        self.scopes[0].insert(v.name.clone(), resolved);
        let mut stored = v.clone();
        stored.name = key;
        if from_stmt {
            self.global_stmt_names.insert(stored.name.clone());
            stored.init = None;
        } else if let Some(init) = &v.init {
            if !is_const_init(init) {
                let assign = Expr::new(
                    ExprKind::Assign(
                        Box::new(Expr::new(ExprKind::Ident(stored.name.clone()), v.span)),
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
                Stmt::While { body, .. } | Stmt::DoWhile { body, .. } | Stmt::Forever { body, .. } => self.collect_stmt_globals(body),
                Stmt::Switch { cases, .. } => {
                    for c in cases {
                        self.collect_stmt_globals(&c.body);
                    }
                }
                Stmt::Block(b, _) => self.collect_stmt_globals(b),
                Stmt::Match { arms, .. } => {
                    for a in arms {
                        self.collect_stmt_globals(&a.body);
                    }
                }
                Stmt::Try { body, catch_body, .. } => {
                    self.collect_stmt_globals(body);
                    self.collect_stmt_globals(catch_body);
                }
                _ => {}
            }
        }
    }

    fn collect_program(&mut self, program: &Program, dir: &Path) -> Result<(), String> {
        for item in &program.items {
            if let Item::Include(name, span) = item {
                self.handle_include(name, dir, *span, None)?;
            }
            if let Item::ImportAs(module, alias, span) = item {
                self.handle_include(module, dir, *span, Some(alias))?;
            }
        }
        for item in &program.items {
            match item {
                Item::Struct(s) => self.register_struct(s, false),
                Item::Union(s) => self.register_struct(s, true),
                Item::Enum(e) => self.register_enum(e),
                Item::Class(c) => {
                    if let Some(base) = &c.base {
                        self.class_bases.insert(c.name.clone(), base.clone());
                    }
                    // register as struct with inherited fields
                    if self.struct_defs.contains_key(&c.name) { /* skip */ } else {
                        let mut fields = Vec::new();
                        if let Some(base) = &c.base {
                            // base fields from already registered struct
                            if let Some(bdef) = self.struct_defs.get(base) {
                                // bdef is StructDecl; need fields. Use inst? Instead read struct_defs? struct_defs is StructDecl with fields Vec<Field>.
                                for f in &bdef.fields {
                                    fields.push(f.clone());
                                }
                            }
                        }
                        for f in &c.fields {
                            if fields.iter().any(|x| x.name == f.name) { continue; }
                            fields.push(f.clone());
                        }
                        let decl = StructDecl { name: c.name.clone(), generics: Vec::new(), fields, span: c.span };
                        self.register_struct(&decl, false);
                    }
                }
                Item::TypeAlias(a) => self.register_alias(a),
                Item::Trait(t) => { self.traits.insert(t.name.clone(), t.clone()); }
                Item::Literal(l) => {
                    self.literal_funcs.insert(l.suffix.clone(), l.func.clone());
                }
                _ => {}
            }
        }
        for item in &program.items {
            if let Item::Impl(im) = item {
                if let Some(tr) = &im.trait_name {
                    self.dyn_impls.push((tr.clone(), im.ty.clone()));
                }
                self.register_impl(im);
            }
        }
        for item in &program.items {
            if let Item::Class(c) = item {
                let owner_ty = Type::Named(c.name.clone());
                let im = ImplDecl {
                    generics: Vec::new(),
                    trait_name: None,
                    ty: owner_ty,
                    methods: c.methods.clone(),
                    span: c.span,
                };
                self.register_impl(&im);
                if let Some(ctor) = &c.constructor {
                    let owner = Type::Named(c.name.clone());
                    let mut params = vec![(Type::Ptr(Box::new(owner.clone())), "self".to_string(), ctor.span)];
                    params.extend(ctor.params.clone());
                    let func = Function {
                        generics: Vec::new(), ret_type: Type::Void,
                        name: format!("cyz_{}__init", c.name),
                        params, body: ctor.body.clone(), span: ctor.span,
                        origin: None, is_async: false,
                    };
                    self.register_function(&func);
                }
            }
        }
        for item in &program.items {
            match item {
                Item::Function(f) => {
                    self.collect_stmt_globals(&f.body);
                    self.register_function(f);
                }
                Item::GlobalVar(v) => self.add_global(v, false),
                Item::Extern(e) => {
                    self.func_ret.insert(e.name.clone(), self.resolve_type(&e.ret_type));
                    self.func_params.insert(e.name.clone(), e.params.iter().map(|p| self.resolve_type(&p.0)).collect());
                    self.externs.push(e.clone());
                },
                Item::Export(name, _) => {
                    self.exports.insert(name.clone());
                }
                Item::VarDecl(v) => {
                    if v.is_global {
                        self.add_global(v, false);
                    } else {
                        let resolved = self.resolve_type(&v.ty);
                        self.scopes[0].insert(v.name.clone(), resolved);
                        self.top_stmts_as_main.push(Stmt::VarDecl(v.clone()));
                    }
                }
                _ => {}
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
        if cfg!(target_os = "macos") && name.ends_with(".so") {
            let dylib_name = format!("{}.dylib", &name[..name.len() - 3]);
            let mut merged = Vec::new();
            for candidate in candidates {
                let is_so = candidate.file_name().and_then(|x| x.to_str()) == Some(name);
                merged.push(candidate.clone());
                if is_so {
                    merged.push(candidate.with_file_name(&dylib_name));
                }
            }
            candidates = merged;
        }
        candidates.into_iter().find(|p| p.exists())
    }

    fn handle_include(&mut self, name: &str, dir: &Path, _span: diagnostics::Span, alias: Option<&str>) -> Result<(), String> {
        // Resolve the native library path, building from a sibling .cpp if needed.
        let path = self.resolve_include_path(name, dir);
        let p = PathBuf::from(name);
        let is_native = p.extension().and_then(|e| e.to_str()).map(|e| matches!(e, "so" | "a" | "o" | "dylib" | "dll")).unwrap_or(false);
        let path = if is_native {
            let resolved = path.unwrap_or_else(|| {
                // try resolve without existence by joining dir
                dir.join(name)
            });
            // if missing, build from .cpp
            if !resolved.exists() {
                let cpp = resolved.with_extension("cpp");
                let cpp = if cpp.exists() { cpp } else { dir.join(Path::new(name).with_extension("cpp")) };
                if cpp.exists() {
                    let mut cmd = std::process::Command::new("c++");
                    cmd.args(["-shared", "-fPIC", "-O2", "-std=c++17"]);
                    let stem = cpp.file_stem().and_then(|x| x.to_str()).unwrap_or("");
                    match stem {
                        "compress" => { cmd.arg("-lz"); }
                        "crypto" => { cmd.arg("-lcrypto"); }
                        "sqlite" => { cmd.arg("-lsqlite3"); }
                        "tui" => { cmd.arg("-lncurses"); }
                        _ => {}
                    }
                    let status = cmd.arg(&cpp).arg("-o").arg(&resolved).status();
                    if !status.map(|s| s.success()).unwrap_or(false) {
                        return Err(messages::codegen_could_not_find_include(name));
                    }
                } else {
                    return Err(messages::codegen_could_not_find_include(name));
                }
            }
            resolved
        } else {
            let Some(path) = path else {
                return Err(messages::codegen_could_not_find_include(name));
            };
            path
        };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if matches!(ext, "so" | "a" | "o" | "dylib" | "dll") {
            // Build from a sibling .cpp if the native lib is missing.
            if !path.exists() {
                let cpp = path.with_extension("cpp");
                if cpp.exists() {
                    let mut cmd = std::process::Command::new("c++");
                    cmd.args(["-shared", "-fPIC", "-O2", "-std=c++17"]);
                    let stem = cpp.file_stem().and_then(|x| x.to_str()).unwrap_or("");
                    match stem {
                        "compress" => { cmd.arg("-lz"); }
                        "crypto" => { cmd.arg("-lcrypto"); }
                        "sqlite" => { cmd.arg("-lsqlite3"); }
                        "tui" => { cmd.arg("-lncurses"); }
                        _ => {}
                    }
                    let status = cmd.arg(&cpp).arg("-o").arg(&path).status();
                    if !status.map(|s| s.success()).unwrap_or(false) {
                        return Err(messages::codegen_could_not_find_include(name));
                    }
                } else {
                    return Err(messages::codegen_could_not_find_include(name));
                }
            }
            self.link_inputs.push(path);
            return Ok(());
        }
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
            diagnostics::render_error(&filename_str, &src, Some(e.span), &e.message, None)
        })?;

        let stem = alias.map(|a| a.to_string()).unwrap_or_else(|| Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name).to_string());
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
        // Also rewrite references to module globals.
        for it in &items {
            match it {
                Item::GlobalVar(v) | Item::VarDecl(v) if v.is_global => {
                    func_names.insert(v.name.clone(), format!("{}_{}", stem, v.name));
                }
                _ => {}
            }
        }
        // Include nested module function names so calls resolve.
        for it in &mut items {
            match it {
                Item::Function(f) => {
                    let orig = f.name.clone();
                    let new_name = format!("{}_{}", stem, orig);
                    f.name = new_name.clone();
                    f.origin = Some((filename_str.clone(), src.clone()));
                    rewrite_stmts(&mut f.body, &func_names);
                    if exports.contains(&orig) {
                        self.module_funcs.insert(format!("{}.{}", stem, orig), new_name);
                    }
                }
                Item::Impl(im) => {
                    for m in &mut im.methods {
                        rewrite_stmts(&mut m.body, &func_names);
                        m.origin = Some((filename_str.clone(), src.clone()));
                    }
                }
                Item::GlobalVar(v) | Item::VarDecl(v) => rewrite_expr_opt(&mut v.init, &func_names),
                _ => {}
            }
        }

        // Register module globals with namespaced C names.
        for it in &items {
            match it {
                Item::GlobalVar(v) => {
                    let c_name = format!("{}_{}", stem, v.name);
                    self.module_globals.insert(format!("{}.{}", stem, v.name), c_name.clone());
                    self.add_global_renamed(v, false, Some(c_name));
                }
                Item::VarDecl(v) if v.is_global => {
                    let c_name = format!("{}_{}", stem, v.name);
                    self.module_globals.insert(format!("{}.{}", stem, v.name), c_name.clone());
                    self.add_global_renamed(v, false, Some(c_name));
                }
                _ => {}
            }
        }

        self.include_stack.push(canon);
        let result = self.collect_program(&Program { items }, &subdir);
        self.include_stack.pop();
        result
    }
}

// ------------------------------------------------------------------
// Generic instantiation
// ------------------------------------------------------------------

impl Codegen {
    fn prepare_instances(&mut self) {
        loop {
            let mut changed = false;
            let mut type_uses: Vec<Type> = Vec::new();
            let mut calls: Vec<(String, Vec<Type>)> = Vec::new();

            let collect_from_stmts = |stmts: &[Stmt], type_uses: &mut Vec<Type>, calls: &mut Vec<(String, Vec<Type>)>| {
                for s in stmts {
                    collect_types_stmt(s, type_uses, calls);
                }
            };

            for f in self.functions.clone() {
                for (t, _, _) in &f.params {
                    type_uses.push(t.clone());
                }
                type_uses.push(f.ret_type.clone());
                collect_from_stmts(&f.body, &mut type_uses, &mut calls);
            }
            for g in &self.globals {
                type_uses.push(g.ty.clone());
                if let Some(init) = &g.init {
                    collect_types_expr(init, &mut type_uses, &mut calls);
                }
            }
            for s in self.top_stmts_as_main.clone() {
                collect_types_stmt(&s, &mut type_uses, &mut calls);
            }
            for inst in self.inst_funcs.clone() {
                for (t, _, _) in &inst.func.params {
                    type_uses.push(substitute_type(t, &inst.env));
                }
                type_uses.push(substitute_type(&inst.func.ret_type, &inst.env));
                let mut env_types = Vec::new();
                let mut env_calls = Vec::new();
                collect_from_stmts(&inst.func.body, &mut env_types, &mut env_calls);
                for t in env_types {
                    type_uses.push(substitute_type(&t, &inst.env));
                }
                for (name, args) in env_calls {
                    calls.push((name, args.iter().map(|a| substitute_type(a, &inst.env)).collect()));
                }
            }

            for t in type_uses {
                if self.instantiate_type(&t) {
                    changed = true;
                }
            }
            for (name, args) in calls {
                if self.instantiate_generic_call(&name, &args) {
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn instantiate_type(&mut self, t: &Type) -> bool {
        let t = self.resolve_type(t);
        match t {
            Type::Array(inner) | Type::Ptr(inner) | Type::Ref(inner) => self.instantiate_type(&inner),
            Type::Generic(n, args) => {
                let before = self.inst_structs.len();
                self.instantiate_struct(&Type::Generic(n.clone(), args.clone()));
                let mut changed = self.inst_structs.len() != before;
                for a in &args {
                    changed |= self.instantiate_type(a);
                }
                // Instantiate methods for this generic owner type.
                let owners: Vec<usize> = self
                    .generic_methods
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| match &m.owner {
                        Type::Named(o) | Type::Generic(o, _) => o == &n,
                        _ => false,
                    })
                    .map(|(i, _)| i)
                    .collect();
                if !owners.is_empty() {
                    let owner_ty = Type::Generic(n.clone(), args.clone());
                    for i in owners {
                        let mname = self.generic_methods[i].func.name.clone();
                        let c_name = self.concrete_method_name(&owner_ty, &mname, &[]);
                        if !self.instantiated_methods.contains(&c_name) {
                            if self.instantiate_generic_method(&owner_ty, &mname).is_some() {
                                changed = true;
                            }
                        }
                    }
                }
                changed
            }
            Type::Named(_) => false,
            _ => false,
        }
    }

    fn instantiate_struct(&mut self, ty: &Type) -> bool {
        let ty = self.resolve_type(ty);
        let (name, args) = match &ty {
            Type::Named(n) => (n.clone(), Vec::new()),
            Type::Generic(n, a) => (n.clone(), a.clone()),
            _ => return false,
        };
        let Some(def) = self.struct_defs.get(&name).cloned() else { return false; };
        let key = mangle_type(&ty);
        if self.inst_structs.contains_key(&key) {
            return false;
        }
        let c_name = self.struct_instance_cname(&name, &args);
        let map: HashMap<String, Type> = def.generics.iter().cloned().zip(args.iter().cloned()).collect();
        let fields: Vec<(String, Type)> = def
            .fields
            .iter()
            .map(|f| (f.name.clone(), self.resolve_type(&substitute_type(&f.ty, &map))))
            .collect();
        let is_union = self.is_union_def(&name);
        self.inst_structs.insert(key, InstStruct { c_name, name: def.name.clone(), fields: fields.clone(), is_union });
        for (_, fty) in &fields {
            self.instantiate_type(fty);
        }
        true
    }

    fn is_union_def(&self, name: &str) -> bool {
        self.union_names.contains(name)
    }

    fn instantiate_generic_call(&mut self, name: &str, args: &[Type]) -> bool {
        let Some(func) = self.generic_funcs.get(name).cloned() else { return false; };
        if func.generics.len() != args.len() {
            return false;
        }
        let resolved: Vec<Type> = args.iter().map(|a| self.resolve_type(a)).collect();
        let arg_key = resolved.iter().map(mangle_type).collect::<Vec<_>>().join("_");
        let key = (name.to_string(), arg_key.clone());
        if self.generic_call_names.contains_key(&key) {
            return false;
        }
        let env: HashMap<String, Type> = func.generics.iter().cloned().zip(resolved.iter().cloned()).collect();
        let c_name = format!("{}__{}", name, arg_key);
        self.generic_call_names.insert(key, c_name.clone());
        let mut instantiated = func.clone();
        instantiated.name = c_name.clone();
        instantiated.generics.clear();
        instantiated.params = instantiated
            .params
            .iter()
            .map(|(t, n, s)| (substitute_type(t, &env), n.clone(), *s))
            .collect();
        instantiated.ret_type = substitute_type(&instantiated.ret_type, &env);
        self.func_ret.insert(instantiated.name.clone(), self.resolve_type(&instantiated.ret_type));
        self.func_params.insert(
            instantiated.name.clone(),
            instantiated.params.iter().map(|p| self.resolve_type(&p.0)).collect(),
        );
        self.instantiate_type(&instantiated.ret_type);
        for (t, _, _) in &instantiated.params {
            self.instantiate_type(t);
        }
        self.inst_funcs.push(InstFunc { c_name: c_name.clone(), func: instantiated, env });
        true
    }

    fn instantiate_generic_method(&mut self, owner: &Type, name: &str) -> Option<String> {
        let owner = self.resolve_type(owner);
        let (base, owner_args) = match &owner {
            Type::Named(n) => (n.clone(), Vec::new()),
            Type::Generic(n, a) => (n.clone(), a.clone()),
            _ => return None,
        };
        let def = self
            .generic_methods
            .iter()
            .find(|m| {
                let (b, _) = match &m.owner {
                    Type::Named(n) => (n.clone(), Vec::new()),
                    Type::Generic(n, a) => (n.clone(), a.clone()),
                    _ => return false,
                };
                b == base && m.func.name == name
            })?
            .clone();
        let generic_map: HashMap<String, Type> = match &def.owner {
            Type::Generic(_, params) if params.len() == owner_args.len() => {
                let owner_generics: Vec<String> = self
                    .struct_defs
                    .get(&base)
                    .map(|s| s.generics.clone())
                    .unwrap_or_default();
                owner_generics.into_iter().zip(owner_args.iter().cloned()).collect()
            }
            _ => HashMap::new(),
        };
        let method_generics: Vec<Type> = Vec::new();
        let _ = method_generics;
        let _ = &def.generics;
        let c_name = self.concrete_method_name(&owner, name, &[]);
        if self.instantiated_methods.contains(&c_name) {
            return Some(c_name);
        }
        let mut func = def.func.clone();
        func.params = func
            .params
            .iter()
            .map(|(t, n, s)| (substitute_type(t, &generic_map), n.clone(), *s))
            .collect();
        func.ret_type = substitute_type(&func.ret_type, &generic_map);
        func.name = c_name.clone();
        func.params.insert(0, (owner.clone(), "self".to_string(), func.span));
        self.instantiated_methods.insert(c_name.clone());
        self.func_ret.insert(c_name.clone(), self.resolve_type(&func.ret_type));
        self.func_params.insert(
            c_name.clone(),
            func.params.iter().map(|p| self.resolve_type(&p.0)).collect(),
        );
        self.methods.insert(
            (self.type_key(&owner), name.to_string()),
            CMethod { c_name: c_name.clone(), params: func.params.iter().map(|p| self.resolve_type(&p.0)).collect(), ret: self.resolve_type(&func.ret_type) },
        );
        self.functions.push(func);
        Some(c_name)
    }
}

// ------------------------------------------------------------------
// Emission
// ------------------------------------------------------------------

impl Codegen {
    fn emit(&mut self) -> Result<String, String> {
        let mut out = String::new();
        out.push_str("#include <stdio.h>\n#include <stdlib.h>\n#include <stdint.h>\n#include <stdbool.h>\n#include <string.h>\n#include <stdarg.h>\n#include <setjmp.h>\n#include <pthread.h>\n\n");
        out.push_str(RUNTIME_PRELUDE);
        let arrays = RUNTIME_ARRAYS
            .replace("__CYZ_BOUNDS__", &escape_c(messages::runtime_bounds_error()))
            .replace("__CYZ_SLICE__", &escape_c(messages::runtime_slice_error()));
        out.push_str(&arrays);
        out.push('\n');

        out.push_str(&self.emit_type_defs());
        out.push_str(&self.emit_dyn_defs());
        out.push_str(&self.emit_formatters()?);

        for f in &self.functions.clone() {
            out.push_str(&self.fn_signature(f, &f.name));
            out.push_str(";\n");
        }
        for inst in &self.inst_funcs.clone() {
            out.push_str(&self.fn_signature_env(&inst.func, &inst.c_name, &inst.env));
            out.push_str(";\n");
        }
        for f in &self.functions.clone() {
            if !f.is_async {
                continue;
            }
            let task = format!("cyz_task_{}", mangle_type(&self.resolve_type(&f.ret_type)));
            let mut ps = String::new();
            for (i, (ty, nm, _)) in f.params.iter().enumerate() {
                if i > 0 { ps.push_str(", "); }
                ps.push_str(&format!("{} {}", self.cty(ty), nm));
            }
            if f.params.is_empty() { ps.push_str("void"); }
            out.push_str(&format!("static {}* {}__start({});\n", task, f.name, ps));
        }
        out.push('\n');

        for e in &self.externs.clone() {
            out.push_str(&format!("extern {} {}(", self.cty(&self.resolve_type(&e.ret_type)), e.name));
            for (i, (ty, nm, _)) in e.params.iter().enumerate() {
                if i > 0 { out.push_str(", "); }
                out.push_str(&format!("{} {}", self.cty(&self.resolve_type(ty)), nm));
            }
            if e.is_variadic {
                if !e.params.is_empty() {
                    out.push_str(", ");
                }
                out.push_str("...");
            } else if e.params.is_empty() {
                out.push_str("void");
            }
            out.push_str(");\n");
        }
        if !self.externs.is_empty() {
            out.push('\n');
        }

        for g in &self.globals.clone() {
            let env = HashMap::new();
            let cty = self.cty_env(&g.ty, &env);
            if let Some(init) = &g.init {
                let saved = std::mem::take(&mut self.current_env);
                self.current_env = env.clone();
                let init_s = self.emit_expr_env(init, &env)?;
                self.current_env = saved;
                out.push_str(&format!("{} {} = {};\n", cty, g.name, init_s));
            } else {
                out.push_str(&format!("{} {};\n", cty, g.name));
            }
        }
        out.push_str("extern void cyz_io_printf(const char*, ...);\n");
        out.push_str("extern cyz_string cyz_io_input(void);\n\n");
        if !self.globals.is_empty() {
            out.push('\n');
        }

        for lam in &self.lambdas.clone() {
            let mut f = Function {
                generics: Vec::new(),
                ret_type: lam.lambda.ret.clone(),
                name: lam.name.clone(),
                params: lam.lambda.params.clone(),
                body: lam.lambda.body.clone(),
                span: lam.lambda.span,
                origin: None,
                is_async: false,
            };
            f.params = lam.lambda.params.clone();
            out.push_str(&self.emit_function(&f, &lam.name, None, &HashMap::new())?);
            out.push('\n');
        }
        for ret in &self.task_rets.clone() {
            let m = mangle_type(ret);
            if matches!(ret, Type::Void) {
                out.push_str(&format!(
                    "static void cyz_task_join_{}(cyz_task_{}* t){{ pthread_join(t->thread, NULL); }}\n",
                    m, m
                ));
            } else {
                out.push_str(&format!(
                    "static {} cyz_task_join_{}(cyz_task_{}* t){{ pthread_join(t->thread, NULL); return t->value; }}\n",
                    self.cty(ret), m, m
                ));
            }
        }
        if !self.task_rets.is_empty() {
            out.push('\n');
        }

        for f in self.functions.clone().into_iter().filter(|f| f.is_async) {
            let ret = self.resolve_type(&f.ret_type);
            let m = mangle_type(&ret);
            let task = format!("cyz_task_{}", m);
            let args = format!("{}__args", f.name);
            out.push_str(&self.emit_function(&f, &format!("{}__body", f.name), None, &HashMap::new())?);
            out.push('\n');
            out.push_str(&format!("typedef struct {{ {}* task;", task));
            for (ty, nm, _) in &f.params {
                out.push_str(&format!(" {} {};", self.cty(ty), nm));
            }
            out.push_str(&format!(" }} {};\n", args));
            out.push_str(&format!("static void* {}__thunk(void* p){{ {}* a=({}*)p;", f.name, args, args));
            let call_args: Vec<String> = f.params.iter().map(|(_, nm, _)| format!("a->{}", nm)).collect();
            if matches!(ret, Type::Void) {
                out.push_str(&format!(" {}__body({});", f.name, call_args.join(", ")));
            } else {
                out.push_str(&format!(" a->task->value = {}__body({});", f.name, call_args.join(", ")));
            }
            out.push_str(" return NULL; }\n");
            let mut ps = String::new();
            for (i, (ty, nm, _)) in f.params.iter().enumerate() {
                if i > 0 { ps.push_str(", "); }
                ps.push_str(&format!("{} {}", self.cty(ty), nm));
            }
            if f.params.is_empty() { ps.push_str("void"); }
            out.push_str(&format!("static {}* {}__start({}){{\n", task, f.name, ps));
            out.push_str(&format!("  {}* t = ({}*)cyz_alloc(sizeof({}));\n", task, task, task));
            out.push_str(&format!("  {}* a = ({}*)cyz_alloc(sizeof({}));\n", args, args, args));
            out.push_str("  a->task = t;\n");
            for (_, nm, _) in &f.params {
                out.push_str(&format!("  a->{} = {};\n", nm, nm));
            }
            out.push_str(&format!("  pthread_create(&t->thread, NULL, {}__thunk, a);\n", f.name));
            out.push_str("  return t;\n}\n\n");
        }

        let has_main = self.functions.iter().any(|f| f.name == "main");
        for f in self.functions.clone().into_iter().filter(|f| !f.is_async) {
            out.push_str(&self.emit_function(&f, &f.name, None, &HashMap::new())?);
            out.push('\n');
        }
        for inst in &self.inst_funcs.clone() {
            out.push_str(&self.emit_function(&inst.func, &inst.c_name, None, &inst.env)?);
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

    fn emit_type_defs(&self) -> String {
        let mut s = String::new();
        for ret in &self.task_rets {
            let m = mangle_type(ret);
            if matches!(ret, Type::Void) {
                s.push_str(&format!("typedef struct {{ pthread_t thread; }} cyz_task_{};\n", m));
            } else {
                s.push_str(&format!("typedef struct {{ pthread_t thread; {} value; }} cyz_task_{};\n", self.cty(ret), m));
            }
        }
        if !self.task_rets.is_empty() {
            s.push('\n');
        }
        for t in &self.tuple_types {
            if let Type::Tuple(items) = t {
                let name = format!("cyz_tuple_{}", items.iter().map(|x| mangle_type(&self.resolve_type(x))).collect::<Vec<_>>().join("_"));
                s.push_str(&format!("typedef struct {{
"));
                for (i, ty) in items.iter().enumerate() {
                    s.push_str(&format!("  {} _{};
", self.cty(ty), i));
                }
                if items.is_empty() {
                    s.push_str("  char _empty;
");
                }
                s.push_str(&format!("}} {};
", name));
            }
        }
        if !self.tuple_types.is_empty() {
            s.push_str("\n");
        }
        for (name, params, ret) in &self.fn_type_defs {
            let p = if params.is_empty() {
                "void".to_string()
            } else {
                params.iter().map(|t| self.cty(t)).collect::<Vec<_>>().join(", ")
            };
            s.push_str(&format!("typedef {} (*{})({});\n", self.cty(ret), name, p));
        }
        if !self.fn_type_defs.is_empty() {
            s.push('\n');
        }
        for def in self.enum_defs.values() {
            let has_payload = def.variants.iter().any(|v| !v.payload.is_empty());
            if has_payload {
                s.push_str("typedef struct { int32_t tag; union {\n");
                for variant in &def.variants {
                    if variant.payload.is_empty() { continue; }
                    s.push_str(&format!("    struct {{ "));
                    for (i, t) in variant.payload.iter().enumerate() {
                        s.push_str(&format!("{} _{}; ", self.cty(t), i));
                    }
                    s.push_str(&format!("}} {};\n", variant.name));
                }
                s.push_str(&format!("  }} payload;\n}} cyz_{};\n", def.name));
            } else {
                s.push_str(&format!("typedef int32_t cyz_{};\n", def.name));
            }
        }
        if !self.enum_defs.is_empty() {
            s.push('\n');
        }
        let mut structures: Vec<&InstStruct> = self.inst_structs.values().collect();
        structures.sort_by(|a, b| a.c_name.cmp(&b.c_name));
        for def in structures {
            let kind = if def.is_union { "union" } else { "struct" };
            s.push_str(&format!("typedef {} {} {{\n", kind, def.c_name));
            for (name, ty) in &def.fields {
                s.push_str(&format!("  {} {};\n", self.cty(ty), name));
            }
            if def.fields.is_empty() {
                s.push_str("  char _empty;\n");
            }
            s.push_str(&format!("}} {};\n", def.c_name));
            let _ = &def.name;
        }
        if !self.inst_structs.is_empty() {
            s.push('\n');
        }
        s
    }

    fn emit_dyn_defs(&self) -> String {
        let mut s = String::new();
        for (tr, ty) in &self.dyn_impls {
            let Some(tdef) = self.traits.get(tr) else { continue; };
            for m in &tdef.methods {
                if let Some(c) = self.methods.get(&(self.type_key(ty), m.name.clone())) {
                    s.push_str(&format!("{} {}(", self.cty(&c.ret), c.c_name));
                    for (i, p) in c.params.iter().enumerate() {
                        if i > 0 { s.push_str(", "); }
                        s.push_str(&self.cty(p));
                    }
                    if c.params.is_empty() { s.push_str("void"); }
                    s.push_str(");\n");
                }
            }
        }
        if !self.dyn_impls.is_empty() {
            s.push('\n');
        }
        let mut trait_names: Vec<&String> = self.traits.keys().collect();
        trait_names.sort();
        for name in &trait_names {
            s.push_str(&format!("typedef struct {{ void* obj; void** vtable; }} cyz_dyn_{};\n", name));
        }
        if !trait_names.is_empty() {
            s.push('\n');
        }
        for (tr, ty) in &self.dyn_impls {
            let Some(tdef) = self.traits.get(tr) else { continue; };
            let impl_ty = self.resolve_type(ty);
            let impl_cty = self.cty(&impl_ty);
            let vt = format!("cyz_vt_{}_{}", tr, mangle_type(&impl_ty));
            let mut entries: Vec<String> = Vec::new();
            for m in &tdef.methods {
                let Some(c) = self.methods.get(&(self.type_key(ty), m.name.clone())) else {
                    entries.push("(void*)0".to_string());
                    continue;
                };
                let wrap = format!("cyz_dynwrap_{}_{}_{}", tr, mangle_type(&impl_ty), m.name);
                let mut sig = format!("static {} {}(void* self", self.cty(&c.ret), wrap);
                let mut call = format!("{}(*(({}*)self)", c.c_name, impl_cty);
                for (i, p) in c.params.iter().skip(1).enumerate() {
                    sig.push_str(&format!(", {} p{}", self.cty(p), i));
                    call.push_str(&format!(", p{}", i));
                }
                sig.push(')');
                call.push(')');
                if matches!(c.ret, Type::Void) {
                    s.push_str(&format!("{}{{ {}; }}\n", sig, call));
                } else {
                    s.push_str(&format!("{}{{ return {}; }}\n", sig, call));
                }
                entries.push(format!("(void*){}", wrap));
            }
            s.push_str(&format!("static void* {}[] = {{{}}};\n", vt, entries.join(", ")));
            let helper = format!("cyz_dyn_make_{}_{}", tr, mangle_type(&impl_ty));
            s.push_str(&format!(
                "static cyz_dyn_{} {}({} v){{ cyz_dyn_{} d; d.obj = cyz_alloc(sizeof({})); *(({}*)d.obj) = v; d.vtable = {}; return d; }}\n",
                tr, helper, impl_cty, tr, impl_cty, impl_cty, vt
            ));
        }
        if !self.dyn_impls.is_empty() {
            s.push('\n');
        }
        s
    }

    fn emit_formatters(&self) -> Result<String, String> {
        let mut s = String::new();
        let mut structures: Vec<(&String, &InstStruct)> = self.inst_structs.iter().collect();
        structures.sort_by(|a, b| a.1.c_name.cmp(&b.1.c_name));
        for (key, def) in structures {
            let fn_name = format!("cyz_fmt_{}", key);
            s.push_str(&format!("static cyz_string {}({} v);\n", fn_name, def.c_name));
            s.push_str(&format!("static cyz_string {}({} v){{\n", fn_name, def.c_name));
            let mut fmt = format!("{} {{ ", def.name);
            let mut args: Vec<String> = Vec::new();
            for (i, (name, ty)) in def.fields.iter().enumerate() {
                if i > 0 {
                    fmt.push_str(", ");
                }
                fmt.push_str(name);
                fmt.push_str(": ");
                let (spec, arg) = self.format_for_type(ty, &format!("v.{}", name));
                fmt.push_str(&spec);
                args.push(arg);
            }
            fmt.push_str(" }");
            if args.is_empty() {
                s.push_str(&format!("  return cyz_format(\"{}\");\n", escape_c(&fmt)));
            } else {
                s.push_str(&format!("  return cyz_format(\"{}\", {});\n", escape_c(&fmt), args.join(", ")));
            }
            s.push_str("}\n");
        }
        for def in self.enum_defs.values() {
            let fn_name = format!("cyz_fmt_{}", mangle_type(&Type::Named(def.name.clone())));
            s.push_str(&format!("static cyz_string {}(cyz_{} v){{\n", fn_name, def.name));
            let has_payload = def.variants.iter().any(|v| !v.payload.is_empty());
            if has_payload {
                s.push_str("  switch (v.tag) {\n");
            } else {
                s.push_str("  switch (v) {\n");
            }
            let mut next = 0i128;
            for variant in &def.variants {
                let val = variant.value.unwrap_or(next);
                next = val + 1;
                s.push_str(&format!("  case {}: return \"{}.{}\";\n", val, def.name, variant.name));
            }
            if has_payload {
                s.push_str("  default: return cyz_format(\"%d\", (int)v.tag);\n  }\n}\n");
            } else {
                s.push_str("  default: return cyz_format(\"%d\", (int)v);\n  }\n}\n");
            }
        }
        if !self.inst_structs.is_empty() || !self.enum_defs.is_empty() {
            s.push('\n');
        }
        Ok(s)
    }

    fn fn_signature(&self, f: &Function, name: &str) -> String {
        self.fn_signature_env(f, name, &HashMap::new())
    }

    fn fn_signature_env(&self, f: &Function, name: &str, env: &HashMap<String, Type>) -> String {
        let mut s = format!("{} {}(", self.cty_env(&f.ret_type, env), name);
        if f.params.is_empty() && name == "main" {
            s.push_str("void");
        } else {
            for (i, (ty, nm, _)) in f.params.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                s.push_str(&format!("{} {}", self.cty_env(ty, env), nm));
            }
            if f.params.is_empty() {
                s.push_str("void");
            }
        }
        s.push(')');
        s
    }

    fn cty_env(&self, t: &Type, env: &HashMap<String, Type>) -> String {
        let merged = substitute_type(t, env);
        let saved = self.current_env.clone();
        // cty() consults current_env only through substitute/self.resolve; using
        // a temporary scope keeps this method immutable.
        let resolved = substitute_type(&merged, &HashMap::new());
        let _ = saved;
        self.cty(&resolved)
    }

    fn emit_function(&mut self, f: &Function, c_name: &str, origin: Option<&(String, String)>, env: &HashMap<String, Type>) -> Result<String, String> {
        let saved_env = std::mem::replace(&mut self.current_env, env.clone());
        let saved_origin = self.current_origin.clone();
        let saved_base = self.current_base.clone();
        let saved_self = self.current_self.clone();
        let saved_self_ptr = self.current_self_is_ptr;
        if let Some(first) = f.params.first() {
            if first.1 == "self" {
                self.current_self = Some(match &first.0 {
                    Type::Ptr(inner) => (**inner).clone(),
                    other => other.clone(),
                });
                self.current_self_is_ptr = matches!(first.0, Type::Ptr(_));
                if let Type::Named(name) = &first.0 {
                    if let Some(base) = self.class_bases.get(name) {
                        self.current_base = Some(Type::Named(base.clone()));
                    }
                }
            }
        }
        let mut s = String::new();
        let orig = origin.cloned().or_else(|| f.origin.clone());
        if self.debug {
            let (src_file, src_text) = match &orig {
                Some((file, text)) => (file.clone(), text.clone()),
                None => (self.filename.clone(), self.source.clone()),
            };
            let (line, _) = diagnostics::line_col(&src_text, f.span.start);
            s.push_str(&format!("#line {} \"{}\"\n", line, escape_c(&src_file)));
        }
        s.push_str(&self.fn_signature_env(f, c_name, env));
        s.push_str("{\n");
        self.scopes.push(HashMap::new());
        for (ty, nm, _) in &f.params {
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(nm.clone(), substitute_type(ty, env));
            }
        }
        if c_name == "main" {
            for init in &self.global_inits.clone() {
                s.push_str(&self.emit_stmt(init, 1)?);
            }
        }
        for st in &f.body {
            s.push_str(&self.emit_stmt(st, 1)?);
        }
        self.scopes.pop();
        s.push_str("}\n");
        self.current_env = saved_env;
        self.current_origin = saved_origin;
        self.current_base = saved_base;
        self.current_self = saved_self;
        self.current_self_is_ptr = saved_self_ptr;
        Ok(s)
    }

    fn emit_stmt(&mut self, st: &Stmt, indent: usize) -> Result<String, String> {
        let pad = "  ".repeat(indent);
        Ok(match st {
            Stmt::FieldDecl { name, init, .. } => {
                let value = match init { Some(e) => self.emit_expr(e)?, None => "0".into() };
                if self.current_self_is_ptr {
                    format!("{}self->{} = {};\n", pad, name, value)
                } else {
                    format!("{}self.{} = {};\n", pad, name, value)
                }
            }
            Stmt::New { class_name, name, args, .. } => {
                let ty = Type::Named(class_name.clone());
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), ty.clone());
                }
                let cty = self.cty(&ty);
                let mut parts = Vec::new();
                for a in args { parts.push(self.emit_expr(a)?); }
                format!("{}{} {};\n{}cyz_{}__init(&{}, {});\n", pad, cty, name, pad, class_name, name, parts.join(", "))
            }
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
                    let ty = self.resolve_type(&v.ty);
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.insert(v.name.clone(), ty.clone());
                    }
                    let cty = self.cty(&ty);
                    let qual = if v.is_const { "const " } else { "" };
                    let c_name = self.c_ident(&v.name);
                    if let Some(init) = &v.init {
                        format!("{}{}{} {} = {};\n", pad, qual, cty, c_name, self.coerce_to(init, &ty)?)
                    } else {
                        format!("{}{}{} {};\n", pad, qual, cty, c_name)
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
                self.scopes.push(HashMap::new());
                let init_s = match init {
                    None => String::new(),
                    Some(b) => match &**b {
                        Stmt::VarDecl(v) => {
                            let ty = self.resolve_type(&v.ty);
                            if let Some(scope) = self.scopes.last_mut() {
                                scope.insert(v.name.clone(), ty.clone());
                            }
                            if let Some(ini) = &v.init {
                                format!("{} {} = {}", self.cty(&ty), v.name, self.emit_expr(ini)?)
                            } else {
                                format!("{} {}", self.cty(&ty), v.name)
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
                self.scopes.pop();
                s
            }
            Stmt::While { cond, body, .. } => {
                let mut s = format!("{}while ({}) {{\n", pad, self.emit_expr(cond)?);
                self.scopes.push(HashMap::new());
                for st in body {
                    s.push_str(&self.emit_stmt(st, indent + 1)?);
                }
                self.scopes.pop();
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::Forever { body, .. } => {
                let mut s = format!("{}while (1) {{\n", pad);
                self.scopes.push(HashMap::new());
                for st in body {
                    s.push_str(&self.emit_stmt(st, indent + 1)?);
                }
                self.scopes.pop();
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::DoWhile { body, cond, .. } => {
                let mut s = format!("{}do {{\n", pad);
                self.scopes.push(HashMap::new());
                for st in body {
                    s.push_str(&self.emit_stmt(st, indent + 1)?);
                }
                self.scopes.pop();
                s.push_str(&format!("{}}} while ({});\n", pad, self.emit_expr(cond)?));
                s
            }
            Stmt::Switch { scrutinee, cases, .. } => {
                let mut s = format!("{}switch ({}) {{\n", pad, self.emit_expr(scrutinee)?);
                for case in cases {
                    match &case.label {
                        Some(label) => s.push_str(&format!("{}case {}:\n", pad, self.emit_expr(label)?)),
                        None => s.push_str(&format!("{}default:\n", pad)),
                    }
                    self.scopes.push(HashMap::new());
                    for st in &case.body {
                        s.push_str(&self.emit_stmt(st, indent + 1)?);
                    }
                    self.scopes.pop();
                    s.push_str(&format!("{}  break;\n", pad));
                }
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::Break(_) => format!("{}break;\n", pad),
            Stmt::Continue(_) => format!("{}continue;\n", pad),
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
                let resolved = self.resolve_type(ty);
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), Type::Ptr(Box::new(resolved.clone())));
                }
                let tgt = self.emit_lvalue_addr(target)?;
                format!("{}{}* {} = {};\n", pad, self.cty(&resolved), name, tgt)
            }
            Stmt::Unptr { name, .. } | Stmt::Unref { name, .. } => format!("{}{} = NULL;\n", pad, name),
            Stmt::Unvar { ty, name, .. } => {
                let resolved = self.resolve_type(ty);
                match resolved {
                    Type::String => format!("{}cyz_unvar_string(&{});\n", pad, name),
                    Type::Array(_) => format!("{}cyz_unvar_array(&{});\n", pad, name),
                    _ => String::new(),
                }
            }
            Stmt::RefDecl { ty, name, target, .. } => {
                let resolved = self.resolve_type(ty);
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), Type::Ref(Box::new(resolved.clone())));
                }
                let tgt = self.emit_lvalue_addr(target)?;
                format!("{}{}* {} = {};\n", pad, self.cty(&resolved), name, tgt)
            }
            Stmt::Match { scrutinee, arms, .. } => self.emit_match(scrutinee, arms, indent)?,
            Stmt::Try { body, catch_name, catch_body, .. } => {
                let mut s = format!("{}{{\n", pad);
                s.push_str(&format!("{}  jmp_buf* __cyz_prev = cyz_err_top;\n", pad));
                s.push_str(&format!("{}  jmp_buf __cyz_buf;\n", pad));
                s.push_str(&format!("{}  cyz_string {} = NULL;\n", pad, catch_name));
                s.push_str(&format!("{}  cyz_err_top = &__cyz_buf;\n", pad));
                s.push_str(&format!("{}  if (setjmp(__cyz_buf) == 0) {{\n", pad));
                self.scopes.push(HashMap::new());
                for st in body {
                    s.push_str(&self.emit_stmt(st, indent + 2)?);
                }
                self.scopes.pop();
                s.push_str(&format!("{}  }} else {{\n", pad));
                s.push_str(&format!("{}    {} = cyz_err_value;\n", pad, catch_name));
                self.scopes.push(HashMap::new());
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(catch_name.clone(), Type::String);
                }
                for st in catch_body {
                    s.push_str(&self.emit_stmt(st, indent + 2)?);
                }
                self.scopes.pop();
                s.push_str(&format!("{}  }}\n", pad));
                s.push_str(&format!("{}  cyz_err_top = __cyz_prev;\n", pad));
                s.push_str(&format!("{}}}\n", pad));
                s
            }
            Stmt::Throw(e, _) => format!("{}cyz_throw({});\n", pad, self.emit_expr(e)?),
            Stmt::Splice(body, _) => {
                let mut s = String::new();
                for st in body {
                    s.push_str(&self.emit_stmt(st, indent)?);
                }
                s
            }
        })
    }

    fn emit_match(&mut self, scrutinee: &Expr, arms: &[MatchArm], indent: usize) -> Result<String, String> {
        let pad = "  ".repeat(indent);
        let id = self.next_temp();
        let ty = self.infer_expr_type(scrutinee);
        let cty = ty.as_ref().map(|t| self.cty(t)).unwrap_or_else(|| "int32_t".into());
        let mut s = format!("{}{{\n", pad);
        s.push_str(&format!("{}  {} __m{} = {};\n", pad, cty, id, self.emit_expr(scrutinee)?));
        s.push_str(&format!("{}  bool __matched{} = false;\n", pad, id));
        for arm in arms {
            s.push_str(&format!("{}  if (!__matched{}) {{\n", pad, id));
            self.scopes.push(HashMap::new());
            let mut prelude = String::new();
            let mut conds: Vec<String> = Vec::new();
            let ty_val = ty.clone().unwrap_or(Type::Int32);
            self.emit_pattern(&arm.pattern, &format!("__m{}", id), &ty_val, &mut conds, &mut prelude, indent + 2)?;
            let cond = if conds.is_empty() { "1".to_string() } else { conds.join(" && ") };
            if prelude.is_empty() && arm.guard.is_none() {
                s.push_str(&format!("{}    if ({}) {{\n", pad, cond));
            } else {
                s.push_str(&format!("{}    if ({}) {{\n", pad, cond));
                s.push_str(&prelude);
            }
            if let Some(guard) = &arm.guard {
                s.push_str(&format!("{}      if ({}) {{\n", pad, self.emit_expr(guard)?));
                s.push_str(&format!("{}        __matched{} = true;\n", pad, id));
                for st in &arm.body {
                    s.push_str(&self.emit_stmt(st, indent + 4)?);
                }
                s.push_str(&format!("{}      }}\n", pad));
            } else {
                s.push_str(&format!("{}      __matched{} = true;\n", pad, id));
                for st in &arm.body {
                    s.push_str(&self.emit_stmt(st, indent + 3)?);
                }
            }
            s.push_str(&format!("{}    }}\n", pad));
            self.scopes.pop();
            s.push_str(&format!("{}  }}\n", pad));
        }
        s.push_str(&format!("{}}}\n", pad));
        Ok(s)
    }

    fn emit_pattern(
        &mut self,
        pattern: &Pattern,
        value: &str,
        ty: &Type,
        conds: &mut Vec<String>,
        prelude: &mut String,
        indent: usize,
    ) -> Result<(), String> {
        match pattern {
            Pattern::Wildcard => {}
            Pattern::Binding(name) => {
                if name != "_" {
                    let cty = self.cty(ty);
                    prelude.push_str(&format!("{}  {} {} = {};\n", "  ".repeat(indent), cty, name, value));
                }
            }
            Pattern::Literal(expr) => {
                conds.push(format!("{} == {}", value, self.emit_expr(expr)?));
            }
            Pattern::EnumVariant(enum_name, variant, pats) => {
                let val = self.enum_value(enum_name, variant).unwrap_or(0);
                if self.enum_has_payload(enum_name) {
                    conds.push(format!("{}.tag == {}", value, val));
                    if let Some(def) = self.enum_defs.get(enum_name).cloned() {
                        if let Some(vd) = def.variants.iter().find(|v| v.name == *variant) {
                            let pad = "  ".repeat(indent);
                            for (i, pat) in pats.iter().enumerate() {
                                if let Pattern::Binding(name) = pat {
                                    if name != "_" {
                                        let pt = vd.payload.get(i).cloned().unwrap_or(Type::Int32);
                                        let access = format!("{}.payload.{}._{}", value, variant, i);
                                        prelude.push_str(&format!("{}  {} {} = {};
", pad, self.cty(&pt), name, access));
                                    }
                                }
                            }
                        }
                    }
                } else {
                    conds.push(format!("{} == {}", value, val));
                }
            }
            Pattern::Struct { ty: sty, fields, .. } => {
                let struct_ty = Type::Named(sty.clone());
                for (fname, pat, _) in fields {
                    let access = format!("{}.{}", value, fname);
                    let fty = self.struct_fields_of(&struct_ty)
                        .and_then(|fs| fs.into_iter().find(|(n, _)| n == fname).map(|(_, t)| t))
                        .unwrap_or(Type::Int32);
                    self.emit_pattern(pat, &access, &fty, conds, prelude, indent)?;
                }
            }
            Pattern::Or(pats) => {
                let mut parts = Vec::new();
                for p in pats {
                    let mut local = Vec::new();
                    self.emit_pattern(p, value, ty, &mut local, prelude, indent)?;
                    if !local.is_empty() {
                        parts.push(format!("({})", local.join(" && ")));
                    }
                }
                if !parts.is_empty() {
                    conds.push(format!("({})", parts.join(" || ")));
                }
            }
        }
        Ok(())
    }

    fn enum_has_payload(&self, enum_name: &str) -> bool {
        self.enum_defs.get(enum_name).map(|d| d.variants.iter().any(|v| !v.payload.is_empty())).unwrap_or(false)
    }

    fn enum_value(&self, enum_name: &str, variant: &str) -> Option<i128> {
        let def = self.enum_defs.get(enum_name)?;
        let mut next = 0i128;
        for v in &def.variants {
            let val = v.value.unwrap_or(next);
            if v.name == variant {
                return Some(val);
            }
            next = val + 1;
        }
        None
    }
}

// ------------------------------------------------------------------
// Expressions
// ------------------------------------------------------------------

impl Codegen {
    fn c_ident(&self, name: &str) -> String {
        name.to_string()
    }

    fn lookup(&self, name: &str) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(t.clone());
            }
        }
        None
    }


    fn emit_expr(&mut self, e: &Expr) -> Result<String, String> {
        let env = self.current_env.clone();
        self.emit_expr_env(e, &env)
    }

    fn emit_expr_env(&mut self, e: &Expr, _env: &HashMap<String, Type>) -> Result<String, String> {
        Ok(match &e.kind {
            ExprKind::Int(v) => emit_i128_literal(*v),
            ExprKind::UInt(v) => emit_u128_literal(*v),
            ExprKind::Float(v) => {
                let mut s = v.to_string();
                if !s.contains('.') && !s.contains('e') && !s.contains("inf") && !s.contains("NaN") {
                    s.push_str(".0");
                }
                s
            }
            ExprKind::Bool(b) => if *b { "true".into() } else { "false".into() },
            ExprKind::Str(s) => format!("\"{}\"", escape_c(s)),
            ExprKind::Char(c) => format!("'{}'", escape_c_char(*c)),
            ExprKind::Ident(name) => match self.lookup(name) {
                Some(Type::Ref(_)) | Some(Type::Ptr(_)) => format!("(*{})", name),
                _ => name.clone(),
            },
            ExprKind::Super => "self".into(),
            ExprKind::This => if self.current_self_is_ptr { "(*self)".into() } else { "self".into() },
            ExprKind::Array(elems) => {
                let parts: Result<Vec<_>, _> = elems.iter().map(|e| self.emit_expr(e)).collect();
                let elem_ty = elems
                    .first()
                    .and_then(|e| self.infer_expr_type(e))
                    .unwrap_or(Type::Int32);
                let cty = self.cty(&elem_ty);
                let vals = if elems.is_empty() {
                    format!("({}[]){{0}}", cty)
                } else {
                    format!("({}[]){{{}}}", cty, parts?.join(", "))
                };
                format!(
                    "cyz_make_array({}, {}, sizeof({}), {})",
                    vals,
                    elems.len(),
                    cty,
                    self.ckind(&elem_ty)
                )
            }
            ExprKind::Index(a, i) => self.emit_index_read(a, i)?,
            ExprKind::Member(obj, field) => self.emit_member(obj, field)?,
            ExprKind::Call(callee, args) => self.emit_call(callee, args)?,
            ExprKind::GenericCall(callee, type_args, args) => self.emit_generic_call(callee, type_args, args)?,
            ExprKind::Binary(l, op, r) => self.emit_binary(l, op, r)?,
            ExprKind::Unary(op, inner) => {
                if let Some(v) = fold_int_unary(op, inner) {
                    return Ok(v.to_string());
                }
                if let Some(t) = self.infer_expr_type(inner) {
                    if self.is_struct_like(&t) {
                        let mname = match op { UnOp::Neg => "neg", UnOp::Not => "not" };
                        if let Some(c_name) = self.method_c_name(&t, mname)? {
                            return Ok(format!("{}({})", c_name, self.emit_expr(inner)?));
                        }
                    }
                }
                let o = match op { UnOp::Neg => "-", UnOp::Not => "!" };
                format!("({}{})", o, self.emit_expr(inner)?)
            }
            ExprKind::Assign(l, r) => {
                let lhs = self.emit_assign_lhs(l)?;
                let expected = self.infer_expr_type(l).unwrap_or(Type::Void);
                format!("({} = {})", lhs, self.coerce_to(r, &expected)?)
            }
            ExprKind::Cast(inner, ty) => {
                let resolved = self.resolve_type(ty);
                if self.is_struct_like(&resolved) || self.is_enum(&resolved) {
                    format!("(({})({}))", self.cty(&resolved), self.emit_expr(inner)?)
                } else {
                    format!("(({}){})", self.cty(&resolved), self.emit_expr(inner)?)
                }
            }
            ExprKind::EnumVariantCtor(enum_name, variant, args) => {
                let val = self.enum_value(enum_name, variant).unwrap_or(0);
                if self.enum_has_payload(enum_name) {
                    let var_def = self.enum_defs.get(enum_name).and_then(|d| d.variants.iter().find(|v| v.name == *variant).cloned());
                    if let Some(vd) = var_def {
                        if vd.payload.is_empty() || args.is_empty() {
                            format!("(cyz_{} ){{ .tag = {} }}", enum_name, val)
                        } else {
                            let mut inits = Vec::new();
                            for (i, a) in args.iter().enumerate() {
                                inits.push(format!("._{} = {}", i, self.emit_expr(a)?));
                            }
                            let payload_inits = inits.join(", ");
                            format!("(cyz_{} ){{ .tag = {}, .payload.{} = {{ {} }} }}", enum_name, val, variant, payload_inits)
                        }
                    } else {
                        format!("(cyz_{} ){{ .tag = {} }}", enum_name, val)
                    }
                } else {
                    val.to_string()
                }
            }
            ExprKind::Lambda(l) => {
                let key = (l.span.start, l.span.end);
                self.lambda_names.get(&key).cloned().unwrap_or_else(|| "cyz_lambda_missing".to_string())
            }
            ExprKind::Tuple(items) => {
                let ty = self.infer_expr_type(e).unwrap_or(Type::Tuple(vec![]));
                let name = self.cty(&ty);
                let vals: Vec<String> = items.iter().map(|i| self.emit_expr(i)).collect::<Result<_, _>>()?;
                format!("({}){{{}}}", name, vals.join(", "))
            }
            ExprKind::TupleIndex(base, idx) => {
                format!("({})._{}", self.emit_expr(base)?, idx)
            }
            ExprKind::Await(inner) => {
                let t = match self.infer_expr_type(inner) {
                    Some(Type::Task(t)) => *t,
                    _ => Type::Void,
                };
                format!("cyz_task_join_{}({})", mangle_type(&self.resolve_type(&t)), self.emit_expr(inner)?)
            }
            ExprKind::InterpolatedString(parts) => {
                let mut fmt = String::new();
                let mut cargs: Vec<String> = Vec::new();
                for p in parts {
                    match p {
                        InterpPart::Lit(s) => fmt.push_str(&escape_c_fmt(s)),
                        InterpPart::Positional(spec) => {
                            fmt.push('{');
                            if let Some(spec) = spec {
                                fmt.push(':');
                                fmt.push_str(&format_spec_text(spec));
                            }
                            fmt.push('}');
                        }
                        InterpPart::Expr(ex, spec) => {
                            let (spec, expr_s) = self.format_for_expr_spec(ex, spec)?;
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
            ExprKind::Group(inner) => format!("({})", self.emit_expr(inner)?),
            ExprKind::Ternary(c, a, b) => {
                format!("({} ? {} : {})", self.emit_expr(c)?, self.emit_expr(a)?, self.emit_expr(b)?)
            }
            ExprKind::StructLiteral(ty, fields) => {
                let resolved = self.resolve_type(ty);
                self.instantiate_struct(&resolved);
                let cty = self.cty(&resolved);
                if fields.is_empty() {
                    format!("(({}){{0}})", cty)
                } else {
                    let inits: Result<Vec<_>, _> = fields
                        .iter()
                        .map(|(n, v, _)| Ok::<String, String>(format!(".{} = {}", n, self.emit_expr(v)?)))
                        .collect();
                    format!("(({}){{{}}})", cty, inits?.join(", "))
                }
            }
            ExprKind::UserLiteral(base, suffix) => {
                let func = self.literal_funcs.get(suffix).cloned().unwrap_or_default();
                let mut f = func.clone();
                if let Some(mapped) = self.function_c_name(&func) {
                    f = mapped;
                }
                format!("{}({})", f, self.emit_expr(base)?)
            }
        })
    }

    fn emit_index_read(&mut self, base: &Expr, idx: &Expr) -> Result<String, String> {
        let base_s = self.emit_expr(base)?;
        let idx_s = self.emit_expr(idx)?;
        let inner = match self.infer_expr_type(base) {
            Some(Type::Array(inner)) => *inner,
            _ => Type::Int32,
        };
        Ok(format!(
            "(*(({}*)cyz_index_val(({}), (int64_t)({}))))",
            self.cty(&inner),
            base_s,
            idx_s
        ))
    }

    fn emit_member(&mut self, obj: &Expr, field: &str) -> Result<String, String> {
        if let ExprKind::Ident(m) = &obj.kind {
            if self.lookup(m).is_none() {
                if let Some(c) = self.module_globals.get(&format!("{}.{}", m, field)) {
                    return Ok(c.clone());
                }
                if let Some(v) = self.enum_value(m, field) {
                    if self.enum_has_payload(m) {
                        return Ok(format!("(cyz_{} ){{ .tag = {} }}", m, v));
                    }
                    return Ok(format!("((cyz_{}){})", m, v));
                }
            }
        }
        if field == "len" || field == "capacity" {
            if let Some(Type::Array(_)) = self.infer_expr_type(obj) {
                let suffix = if field == "len" { "len" } else { "cap" };
                return Ok(format!("({}).{}", self.emit_expr(obj)?, suffix));
            }
        }
        Ok(format!("({}).{}", self.emit_expr(obj)?, field))
    }

    fn emit_lvalue_addr(&mut self, e: &Expr) -> Result<String, String> {
        match &e.kind {
            ExprKind::Ident(name) => Ok(format!("&{}", name)),
            _ => Ok(format!("&({})", self.emit_expr(e)?)),
        }
    }

    fn emit_assign_lhs(&mut self, e: &Expr) -> Result<String, String> {
        match &e.kind {
            ExprKind::Ident(name) => match self.lookup(name) {
                Some(Type::Ref(_)) | Some(Type::Ptr(_)) => Ok(format!("(*{})", name)),
                _ => Ok(name.clone()),
            },
            ExprKind::Index(a, i) => {
                let base = self.emit_expr(a)?;
                let idx = self.emit_expr(i)?;
                let inner = match self.infer_expr_type(a) {
                    Some(Type::Array(inner)) => *inner,
                    _ => Type::Int32,
                };
                Ok(format!(
                    "(*(({}*)cyz_index_val(({}), (int64_t)({}))))",
                    self.cty(&inner),
                    base,
                    idx
                ))
            }
            _ => self.emit_expr(e),
        }
    }

    fn emit_binary(&mut self, l: &Expr, op: &BinOp, r: &Expr) -> Result<String, String> {
        if let Some(v) = crate::optimize::fold_uint_binary(l, op, r) {
            return Ok(emit_u128_literal(v));
        }
        if let Some(v) = fold_int_binary(l, op, r) {
            return Ok(v.to_string());
        }
        if let Some(lt) = self.infer_expr_type(l) {
            if self.is_struct_like(&lt) || self.is_enum(&lt) {
                let mname = match op {
                    BinOp::Add => Some("add"),
                    BinOp::Sub => Some("sub"),
                    BinOp::Mul => Some("mul"),
                    BinOp::Div => Some("div"),
                    BinOp::Mod => Some("mod"),
                    BinOp::Eq => Some("eq"),
                    BinOp::Ne => Some("ne"),
                    BinOp::Lt => Some("lt"),
                    BinOp::Le => Some("le"),
                    BinOp::Gt => Some("gt"),
                    BinOp::Ge => Some("ge"),
                    _ => None,
                };
                if let Some(mname) = mname {
                    if let Some(c_name) = self.method_c_name(&lt, mname)? {
                        return Ok(format!("{}({}, {})", c_name, self.emit_expr(l)?, self.emit_expr(r)?));
                    }
                }
                if matches!(op, BinOp::Eq | BinOp::Ne) && !self.is_enum(&lt) {
                    let o = if matches!(op, BinOp::Eq) { "==" } else { "!=" };
                    return Ok(format!("(memcmp(&({}), &({}), sizeof({})) {} 0)", self.emit_expr(l)?, self.emit_expr(r)?, self.cty(&lt), o));
                }
            }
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
        Ok(format!("({} {} {})", self.emit_expr(l)?, o, self.emit_expr(r)?))
    }

    fn emit_args(&mut self, args: &[Expr], params: Option<&Vec<Type>>) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for (i, a) in args.iter().enumerate() {
            if let Some(ps) = params {
                if let Some(p) = ps.get(i) {
                    if matches!(p, Type::Ptr(_) | Type::Ref(_)) {
                        if let ExprKind::Ident(n) = &a.kind {
                            if self.lookup(n).map(|t| &t == p).unwrap_or(false) {
                                out.push(n.clone());
                                continue;
                            }
                        }
                    }
                }
            }
            let coerced = match params.and_then(|ps| ps.get(i)) {
                Some(p) => self.coerce_to(a, p)?,
                None => self.emit_expr(a)?,
            };
            out.push(coerced);
        }
        Ok(out)
    }

    fn function_c_name(&self, name: &str) -> Option<String> {
        if self.func_ret.contains_key(name) {
            return Some(name.to_string());
        }
        None
    }

    fn method_c_name(&mut self, owner: &Type, name: &str) -> Result<Option<String>, String> {
        let key = (self.type_key(owner), name.to_string());
        if let Some(m) = self.methods.get(&key) {
            return Ok(Some(m.c_name.clone()));
        }
        if matches!(owner, Type::Generic(_, _)) {
            return Ok(self.instantiate_generic_method(owner, name));
        }
        Ok(None)
    }

    fn coerce_to(&mut self, e: &Expr, expected: &Type) -> Result<String, String> {
        let expected = self.resolve_type(expected);
        if let Type::Dyn(tr) = &expected {
            if let Some(got) = self.infer_expr_type(e) {
                let got = self.resolve_type(&got);
                if !matches!(got, Type::Dyn(_)) {
                    return Ok(format!(
                        "cyz_dyn_make_{}_{}({})",
                        tr,
                        mangle_type(&got),
                        self.emit_expr(e)?
                    ));
                }
            }
        }
        self.emit_expr(e)
    }

    fn emit_call(&mut self, callee: &Expr, args: &[Expr]) -> Result<String, String> {
        if let ExprKind::Member(obj, method) = &callee.kind {
            if let ExprKind::Ident(m) = &obj.kind {
                if self.lookup(m).is_none() {
                    if m == "io" && method == "printf" {
                        let mut s = self.emit_printf(args)?;
                        s = s.replace("printf(", "cyz_io_printf(");
                        return Ok(s);
                    }
                    if m == "io" && method == "input" {
                        return Ok("cyz_io_input()".into());
                    }
                    if m == "arena" && method == "checkpoint" {
                        return Ok("cyz_arena_checkpoint()".into());
                    }
                    if m == "arena" && method == "reset" {
                        let mut a = Vec::new();
                        for arg in args { a.push(self.emit_expr(arg)?); }
                        return Ok(format!("cyz_arena_reset({})", a.first().cloned().unwrap_or_default()));
                    }
                    if let Some(c) = self.module_funcs.get(&format!("{}.{}", m, method)) {
                        let c = c.clone();
                        let params = self.func_params.get(&c).cloned();
                        let a = self.emit_args(args, params.as_ref())?;
                        return Ok(format!("{}({})", c, a.join(", ")));
                    }
                }
            }
            if let Some(ot) = self.infer_expr_type(obj) {
                if let Type::Dyn(tr) = self.resolve_type(&ot) {
                    let tdef = self.traits.get(&tr).cloned();
                    if let Some(tdef) = tdef {
                        if let Some(idx) = tdef.methods.iter().position(|m| m.name == *method) {
                            let sig = tdef.methods[idx].clone();
                            let obj_s = self.emit_expr(obj)?;
                            let a = self.emit_args(args, Some(&sig.params))?;
                            let mut fp = format!("{} (*)(void*", self.cty(&sig.ret_type));
                            for p in &sig.params {
                                fp.push_str(", ");
                                fp.push_str(&self.cty(p));
                            }
                            fp.push(')');
                            let mut rest = String::new();
                            for x in a {
                                rest.push_str(", ");
                                rest.push_str(&x);
                            }
                            return Ok(format!(
                                "(({})(({}).vtable[{}]))(({}).obj{})",
                                fp, obj_s, idx, obj_s, rest
                            ));
                        }
                    }
                    return Err(crate::messages::codegen_unknown_dyn_method(method));
                }
                if let Type::Array(inner) = self.resolve_type(&ot) {
                    return self.emit_array_method(obj, &inner, method, args);
                }
                if self.is_struct_like(&ot) || self.is_enum(&ot) {
                    let mut resolved = self.method_c_name(&ot, method)?;
                    let mut obj_s = if matches!(obj.kind, ExprKind::Super) {
                        format!("(*( {} *)(&self))", self.cty(&ot))
                    } else {
                        self.emit_expr(obj)?
                    };
                    if resolved.is_none() {
                        if let Type::Named(class_name) = self.resolve_type(&ot) {
                            if let Some(base) = self.class_bases.get(&class_name).cloned() {
                                let base_ty = Type::Named(base);
                                if let Some(c_name) = self.method_c_name(&base_ty, method)? {
                                    obj_s = format!("(*({}*)(&({})))", self.cty(&base_ty), obj_s);
                                    resolved = Some(c_name);
                                }
                            }
                        }
                    }
                    if let Some(c_name) = resolved {
                        let params = self.func_params.get(&c_name).cloned();
                        let mut all = vec![obj_s];
                        all.extend(self.emit_args(args, params.as_ref().map(|p| p[1..].to_vec()).as_ref())?);
                        return Ok(format!("{}({})", c_name, all.join(", ")));
                    }
                }
            }
        }
        if let ExprKind::Ident(name) = &callee.kind {
            if name == "printf" {
                return self.emit_printf(args);
            }
            if name == "input" {
                return Ok("cyz_input()".into());
            }
            if name == "panic" {
                if args.is_empty() {
                    return Ok("cyz_panic(NULL)".into());
                }
                let a = self.emit_expr(&args[0])?;
                return Ok(format!("cyz_panic({})", a));
            }
            let params = self.func_params.get(name).cloned();
            let a = self.emit_args(args, params.as_ref())?;
            if self.async_funcs.contains(name) {
                return Ok(format!("{}__start({})", name, a.join(", ")));
            }
            return Ok(format!("{}({})", name, a.join(", ")));
        }
        let c = self.emit_expr(callee)?;
        let a: Vec<String> = args.iter().map(|arg| self.emit_expr(arg)).collect::<Result<_, _>>()?;
        Ok(format!("{}({})", c, a.join(", ")))
    }

    fn emit_generic_call(&mut self, callee: &Expr, type_args: &[Type], args: &[Expr]) -> Result<String, String> {
        let ExprKind::Ident(name) = &callee.kind else {
            return Ok("0".into());
        };
        let resolved: Vec<Type> = type_args.iter().map(|t| self.resolve_type(t)).collect();
        let arg_key = resolved.iter().map(mangle_type).collect::<Vec<_>>().join("_");
        let c_name = self
            .generic_call_names
            .get(&(name.clone(), arg_key.clone()))
            .cloned()
            .unwrap_or_else(|| format!("{}__{}", name, arg_key));
        let params = self.func_params.get(&c_name).cloned();
        let a = self.emit_args(args, params.as_ref())?;
        Ok(format!("{}({})", c_name, a.join(", ")))
    }

    fn emit_array_method(&mut self, obj: &Expr, elem: &Type, method: &str, args: &[Expr]) -> Result<String, String> {
        let elem_cty = self.cty(elem);
        match method {
            "push" => {
                let v = self.emit_expr(&args[0])?;
                let addr = self.emit_mut_addr(obj)?;
                Ok(format!("cyz_array_push({}, &({}){{{}}})", addr, elem_cty, v))
            }
            "pop" => {
                let addr = self.emit_mut_addr(obj)?;
                Ok(format!("(*(({}*)cyz_array_pop({})))", elem_cty, addr))
            }
            "slice" => {
                let a = self.emit_expr(&args[0])?;
                let b = self.emit_expr(&args[1])?;
                Ok(format!("cyz_array_slice({}, (int64_t)({}), (int64_t)({}))", self.emit_expr(obj)?, a, b))
            }
            "insert" => {
                let i = self.emit_expr(&args[0])?;
                let v = self.emit_expr(&args[1])?;
                let addr = self.emit_mut_addr(obj)?;
                Ok(format!("cyz_array_insert({}, (int64_t)({}), &({}){{{}}})", addr, i, elem_cty, v))
            }
            "remove" => {
                let i = self.emit_expr(&args[0])?;
                let addr = self.emit_mut_addr(obj)?;
                Ok(format!("(*(({}*)cyz_array_remove({}, (int64_t)({}))))", elem_cty, addr, i))
            }
            "clear" => {
                let addr = self.emit_mut_addr(obj)?;
                Ok(format!("cyz_array_clear({})", addr))
            }
            _ => Ok("0".into()),
        }
    }

    fn emit_mut_addr(&mut self, e: &Expr) -> Result<String, String> {
        match &e.kind {
            ExprKind::Ident(name) => Ok(format!("&{}", name)),
            ExprKind::Member(obj, field) => Ok(format!("&({}).{}", self.emit_expr(obj)?, field)),
            ExprKind::Index(a, i) => {
                let base = self.emit_expr(a)?;
                let idx = self.emit_expr(i)?;
                let inner = match self.infer_expr_type(a) {
                    Some(Type::Array(inner)) => *inner,
                    _ => Type::Int32,
                };
                Ok(format!("(({}*)cyz_index_val(({}), (int64_t)({})))", self.cty(&inner), base, idx))
            }
            _ => Ok(format!("&({})", self.emit_expr(e)?)),
        }
    }

    fn emit_printf(&mut self, args: &[Expr]) -> Result<String, String> {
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
                    InterpPart::Positional(spec) => {
                        if pos_i < args.len() {
                            let (spec_s, expr_s) = self.format_for_expr_spec(&args[pos_i], spec)?;
                            fmt.push_str(&spec_s);
                            cargs.push(expr_s);
                            pos_i += 1;
                        } else {
                            fmt.push('{');
                            if let Some(spec) = spec {
                                fmt.push(':');
                                fmt.push_str(&format_spec_text(spec));
                            }
                            fmt.push('}');
                        }
                    }
                    InterpPart::Expr(ex, spec) => {
                        let (spec_s, expr_s) = self.format_for_expr_spec(ex, spec)?;
                        fmt.push_str(&spec_s);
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
            let mut out_fmt = String::new();
            let mut cargs = Vec::new();
            let mut chars = fmt_s.chars().peekable();
            let mut arg_i = 1;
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
        let a: Vec<String> = args.iter().map(|e| self.emit_expr(e)).collect::<Result<_, _>>()?;
        Ok(format!("printf({})", a.join(", ")))
    }

    fn format_for_expr(&mut self, e: &Expr) -> Result<(String, String), String> {
        let ty = self.infer_expr_type(e);
        let expr_s = self.emit_expr(e)?;
        let ty = ty.unwrap_or(Type::Int32);
        Ok(self.format_with(&ty, &expr_s))
    }

    fn format_for_expr_spec(&mut self, e: &Expr, spec: &Option<FormatSpec>) -> Result<(String, String), String> {
        let ty = self.infer_expr_type(e);
        let expr_s = self.emit_expr(e)?;
        let ty = ty.unwrap_or(Type::Int32);
        Ok(match spec {
            Some(spec) => self.format_with_spec(&ty, &expr_s, spec),
            None => self.format_with(&ty, &expr_s),
        })
    }

    fn format_with_spec(&self, ty: &Type, expr_s: &str, spec: &FormatSpec) -> (String, String) {
        let ty = self.resolve_type(ty);
        let stringish = matches!(ty, Type::String | Type::Bool | Type::Array(_))
            || self.is_struct_like(&ty)
            || self.is_enum(&ty)
            || matches!(ty, Type::Ptr(_) | Type::Ref(_));
        if spec.ty == Some('s') || (spec.ty.is_none() && stringish) {
            let (inner_spec, inner_arg) = self.format_with(&ty, expr_s);
            if inner_spec == "%s" {
                return self.apply_width("%s", &inner_arg, spec);
            }
            // Convert to a string first, then align/pad it.
            let arg = format!("cyz_format(\"{}\", {})", escape_c(&inner_spec), inner_arg);
            return self.apply_width("%s", &arg, spec);
        }
        let kind = spec.ty;
        match kind {
            Some('f') | Some('e') => {
                let conv = kind.unwrap();
                let inner = self.apply_width(&format!("%{}", conv), expr_s, spec);
                inner
            }
            Some('b') => {
                let width = spec.width.unwrap_or(0);
                let zero = if spec.zero || spec.fill == Some('0') { 1 } else { 0 };
                let arg = format!("cyz_format_bin((unsigned long long)({}), {}, {})", expr_s, width, zero);
                if spec.align == Some('^') || spec.fill.map(|c| c != ' ' && c != '0').unwrap_or(false) {
                    let fill = spec.fill.unwrap_or(' ');
                    let align = spec.align.unwrap_or('>');
                    return (
                        "%s".into(),
                        format!("cyz_pad_str({}, {}, '{}', '{}')", arg, width, escape_c_char(fill), align),
                    );
                }
                ("%s".into(), arg)
            }
            Some('x') | Some('X') | Some('o') | Some('d') | None => {
                let conv = kind.unwrap_or_else(|| match ty {
                    Type::Float32 | Type::Float64 => 'f',
                    Type::Bool | Type::String | Type::Array(_) => 's',
                    Type::Char => 'c',
                    Type::Ptr(_) | Type::Ref(_) | Type::Void => 'p',
                    _ if self.is_struct_like(&ty) || self.is_enum(&ty) => 's',
                    _ => 'd',
                });
                if conv == 's' {
                    let (inner_spec, inner_arg) = self.format_with(&ty, expr_s);
                    let arg = if inner_spec == "%s" {
                        inner_arg
                    } else {
                        format!("cyz_format(\"{}\", {})", escape_c(&inner_spec), inner_arg)
                    };
                    return self.apply_width("%s", &arg, spec);
                }
                if conv == 'c' {
                    return self.apply_width("%c", expr_s, spec);
                }
                if conv == 'p' {
                    return self.apply_width("%p", &format!("(void*)({})", expr_s), spec);
                }
                if conv == 'f' {
                    return self.apply_width("%f", expr_s, spec);
                }
                let signed = matches!(
                    ty,
                    Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Int128
                );
                let (length, cast) = match ty {
                    Type::Int64 | Type::Uint64 => ("ll", String::new()),
                    Type::Int128 => ("", " (long long)".to_string()),
                    Type::Uint128 => ("", " (unsigned long long)".to_string()),
                    _ => ("", String::new()),
                };
                let c = match conv {
                    'd' if signed => 'd',
                    'd' => 'u',
                    'x' => 'x',
                    'X' => 'X',
                    'o' => 'o',
                    _ => 'd',
                };
                let fmt = format!("%{}{}{}", length, c, "");
                let arg = if cast.is_empty() {
                    expr_s.to_string()
                } else {
                    format!("({}){}", cast.trim(), expr_s)
                };
                self.apply_width(&fmt, &arg, spec)
            }
            _ => self.format_with(&ty, expr_s),
        }
    }

    /// Add Rust-style width/alignment/flags to a C printf conversion. Custom
    /// fill characters and centre alignment are implemented by formatting to a
    /// string first and padding it at runtime.
    fn apply_width(&self, conv: &str, expr_s: &str, spec: &FormatSpec) -> (String, String) {
        let custom_fill = spec.fill.map(|c| c != ' ' && c != '0').unwrap_or(false);
        let use_pad = spec.width.is_some() && (custom_fill || spec.align == Some('^'));
        let mut flags = String::new();
        if spec.align == Some('<') {
            flags.push('-');
        }
        if spec.sign == Some('+') {
            flags.push('+');
        }
        if spec.alternate {
            flags.push('#');
        }
        let zero = spec.zero || (spec.fill == Some('0') && spec.align != Some('<'));
        if zero && !use_pad {
            flags.push('0');
        }
        let mut out = String::from("%");
        out.push_str(&flags);
        if !use_pad {
            if let Some(w) = spec.width {
                out.push_str(&w.to_string());
            }
        }
        if let Some(p) = spec.precision {
            out.push('.');
            out.push_str(&p.to_string());
        }
        // The conversion may already carry a length modifier; split it from the
        // leading `%` and trailing conversion character.
        let body = conv.trim_start_matches('%');
        out.push_str(body);
        if use_pad {
            let fill = spec.fill.unwrap_or(' ');
            let align = spec.align.unwrap_or('>');
            let width = spec.width.unwrap();
            let inner = format!("cyz_format(\"{}\", {})", escape_c(&out), expr_s);
            return (
                "%s".into(),
                format!("cyz_pad_str({}, {}, '{}', '{}')", inner, width, escape_c_char(fill), align),
            );
        }
        (out, expr_s.to_string())
    }

    fn format_for_type(&self, ty: &Type, expr_s: &str) -> (String, String) {
        self.format_with(ty, expr_s)
    }

    fn format_with(&self, ty: &Type, expr_s: &str) -> (String, String) {
        let ty = self.resolve_type(ty);
        if self.is_struct_like(&ty) || self.is_enum(&ty) {
            return ("%s".to_string(), format!("{}({})", self.fmt_fn(&ty), expr_s));
        }
        match ty {
            Type::Bool => ("%s".to_string(), format!("({} ? \"true\" : \"false\")", expr_s)),
            Type::String => ("%s".to_string(), expr_s.to_string()),
            Type::Array(_) => ("%s".to_string(), format!("cyz_array_to_string({})", expr_s)),
            Type::Char => ("%c".to_string(), expr_s.to_string()),
            Type::Float32 | Type::Float64 => ("%f".to_string(), expr_s.to_string()),
            Type::Int64 => ("%lld".to_string(), format!("(long long)({})", expr_s)),
            Type::Uint64 => ("%llu".to_string(), format!("(unsigned long long)({})", expr_s)),
            Type::Int128 => ("%s".to_string(), format!("cyz_i128_to_string({})", expr_s)),
            Type::Uint128 => ("%s".to_string(), format!("cyz_u128_to_string({})", expr_s)),
            Type::Uint8 | Type::Uint16 | Type::Uint32 => ("%u".to_string(), format!("(unsigned int)({})", expr_s)),
            Type::Ptr(_) | Type::Ref(_) | Type::Void => ("%p".to_string(), format!("(void*)({})", expr_s)),
            _ => ("%d".to_string(), format!("(int)({})", expr_s)),
        }
    }
}

// ------------------------------------------------------------------
// Type inference for emission
// ------------------------------------------------------------------

impl Codegen {
    fn infer_expr_type(&self, e: &Expr) -> Option<Type> {
        self.infer_expr_type_depth(e, 0)
    }

    fn infer_expr_type_depth(&self, e: &Expr, depth: usize) -> Option<Type> {
        if depth > 32 {
            return None;
        }
        match &e.kind {
            ExprKind::Int(v) => Some(int_literal_type(*v)),
            ExprKind::UInt(_) => Some(Type::Uint128),
            ExprKind::Float(_) => Some(Type::Float64),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Str(_) | ExprKind::InterpolatedString(_) => Some(Type::String),
            ExprKind::Char(_) => Some(Type::Char),
            ExprKind::Super => self.current_base.clone(),
            ExprKind::This => self.current_self.clone(),
            ExprKind::Ident(name) => self.lookup(name).map(|t| match t {
                Type::Ref(inner) | Type::Ptr(inner) => *inner,
                other => other,
            }).or_else(|| {
                let params = self.func_params.get(name)?.clone();
                let ret = self.func_ret.get(name)?.clone();
                Some(Type::Function(params, Box::new(ret)))
            }),
            ExprKind::Tuple(items) => Some(Type::Tuple(items.iter().map(|e| self.infer_expr_type_depth(e, depth + 1).unwrap_or(Type::Int32)).collect())),
            ExprKind::TupleIndex(base, idx) => match self.infer_expr_type_depth(base, depth + 1)? {
                Type::Tuple(items) => items.get(*idx).cloned(),
                _ => None,
            },
            ExprKind::EnumVariantCtor(enum_name, _, _) => Some(Type::Named(enum_name.clone())),
            ExprKind::Lambda(l) => Some(Type::Function(
                l.params.iter().map(|p| p.0.clone()).collect(),
                Box::new(l.ret.clone()),
            )),
            ExprKind::Array(elems) => {
                let inner = elems
                    .first()
                    .and_then(|e| self.infer_expr_type_depth(e, depth + 1))
                    .unwrap_or(Type::Int32);
                Some(Type::Array(Box::new(inner)))
            }
            ExprKind::Index(base, _) => match self.infer_expr_type_depth(base, depth + 1)? {
                Type::Array(inner) => Some(*inner),
                _ => None,
            },
            ExprKind::Call(callee, _) => {
                if let ExprKind::Member(obj, method) = &callee.kind {
                    if let ExprKind::Ident(m) = &obj.kind {
                        if self.lookup(m).is_none() {
                            if m == "io" && method == "input" {
                                return Some(Type::String);
                            }
                            if m == "io" && method == "printf" {
                                return Some(Type::Void);
                            }
                            if let Some(c) = self.module_funcs.get(&format!("{}.{}", m, method)) {
                                return self.func_ret.get(c).cloned();
                            }
                        }
                    }
                    if let Some(ot) = self.infer_expr_type_depth(obj, depth + 1) {
                        let resolved = self.resolve_type(&ot);
                        if let Type::Dyn(tr) = &resolved {
                            return self.traits.get(tr).and_then(|d| d.methods.iter().find(|m| m.name == *method)).map(|m| m.ret_type.clone());
                        }
                        if let Type::Array(inner) = resolved {
                            return match method.as_str() {
                                "pop" | "remove" => Some(*inner),
                                "slice" => Some(Type::Array(inner)),
                                "push" | "insert" | "clear" => Some(Type::Void),
                                _ => None,
                            };
                        }
                        if self.is_struct_like(&resolved) || self.is_enum(&resolved) {
                            return self
                                .methods
                                .get(&(self.type_key(&resolved), method.clone()))
                                .map(|m| m.ret.clone());
                        }
                    }
                }
                if let ExprKind::Ident(name) = &callee.kind {
                    if name == "input" {
                        return Some(Type::String);
                    }
                    if name == "printf" {
                        return Some(Type::Void);
                    }
                    return self.func_ret.get(name).cloned().map(|ret| {
                        if self.async_funcs.contains(name) {
                            Type::Task(Box::new(ret))
                        } else {
                            ret
                        }
                    });
                }
                None
            }
            ExprKind::Await(inner) => match self.infer_expr_type_depth(inner, depth + 1)? {
                Type::Task(t) => Some(*t),
                _ => None,
            },
            ExprKind::GenericCall(callee, type_args, _) => {
                let ExprKind::Ident(name) = &callee.kind else { return None; };
                let resolved: Vec<Type> = type_args.iter().map(|t| self.resolve_type(t)).collect();
                let arg_key = resolved.iter().map(mangle_type).collect::<Vec<_>>().join("_");
                let c_name = self
                    .generic_call_names
                    .get(&(name.clone(), arg_key.clone()))
                    .cloned()
                    .unwrap_or_else(|| format!("{}__{}", name, arg_key));
                self.func_ret.get(&c_name).cloned().or_else(|| {
                    let func = self.generic_funcs.get(name)?;
                    if func.generics.len() != resolved.len() {
                        return None;
                    }
                    let env: HashMap<String, Type> = func.generics.iter().cloned().zip(resolved.iter().cloned()).collect();
                    Some(self.resolve_type(&substitute_type(&func.ret_type, &env)))
                })
            }
            ExprKind::Member(obj, field) => {
                if let ExprKind::Ident(m) = &obj.kind {
                    if self.lookup(m).is_none() {
                        if let Some(c) = self.module_globals.get(&format!("{}.{}", m, field)) {
                            let _ = c;
                            return self
                                .globals
                                .iter()
                                .find(|g| &g.name == c)
                                .map(|g| self.resolve_type(&g.ty));
                        }
                        if self.enum_defs.contains_key(m) && self.enum_value(m, field).is_some() {
                            return Some(Type::Named(m.clone()));
                        }
                    }
                }
                match self.infer_expr_type_depth(obj, depth + 1)? {
                    Type::Array(_) => {
                        if field == "len" || field == "capacity" {
                            Some(Type::Int32)
                        } else {
                            None
                        }
                    }
                    ot => self
                        .struct_fields_of(&ot)?
                        .into_iter()
                        .find(|(n, _)| n == field)
                        .map(|(_, t)| t),
                }
            }
            ExprKind::Binary(l, op, _) => match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::And | BinOp::Or => Some(Type::Bool),
                _ => self.infer_expr_type_depth(l, depth + 1),
            },
            ExprKind::Unary(UnOp::Not, _) => Some(Type::Bool),
            ExprKind::Unary(UnOp::Neg, inner) => self.infer_expr_type_depth(inner, depth + 1),
            ExprKind::Assign(l, _) => self.infer_expr_type_depth(l, depth + 1),
            ExprKind::Cast(_, t) => Some(self.resolve_type(t)),
            ExprKind::Group(inner) => self.infer_expr_type_depth(inner, depth + 1),
            ExprKind::Ternary(_, a, b) => self
                .infer_expr_type_depth(a, depth + 1)
                .or_else(|| self.infer_expr_type_depth(b, depth + 1)),
            ExprKind::StructLiteral(ty, _) => Some(self.resolve_type(ty)),
            ExprKind::UserLiteral(_, suffix) => self
                .literal_funcs
                .get(suffix)
                .and_then(|f| self.func_ret.get(f))
                .cloned(),
        }
    }
}

// ------------------------------------------------------------------
// Free helpers
// ------------------------------------------------------------------

fn substitute_type(t: &Type, map: &HashMap<String, Type>) -> Type {
    match t {
        Type::Named(n) => map.get(n).cloned().unwrap_or_else(|| Type::Named(n.clone())),
        Type::Generic(n, args) => Type::Generic(n.clone(), args.iter().map(|a| substitute_type(a, map)).collect()),
        Type::Array(inner) => Type::Array(Box::new(substitute_type(inner, map))),
        Type::Ptr(inner) => Type::Ptr(Box::new(substitute_type(inner, map))),
        Type::Ref(inner) => Type::Ref(Box::new(substitute_type(inner, map))),
        other => other.clone(),
    }
}

fn mangle_type(t: &Type) -> String {
    match t {
        Type::Int8 => "i8".into(),
        Type::Int16 => "i16".into(),
        Type::Int32 => "i32".into(),
        Type::Int64 => "i64".into(),
        Type::Int128 => "i128".into(),
        Type::Uint8 => "u8".into(),
        Type::Uint16 => "u16".into(),
        Type::Uint32 => "u32".into(),
        Type::Uint64 => "u64".into(),
        Type::Uint128 => "u128".into(),
        Type::Float32 => "f32".into(),
        Type::Float64 => "f64".into(),
        Type::Bool => "bool".into(),
        Type::String => "str".into(),
        Type::Char => "char".into(),
        Type::Void => "void".into(),
        Type::Array(inner) => format!("arr_{}", mangle_type(inner)),
        Type::Ptr(inner) => format!("ptr_{}", mangle_type(inner)),
        Type::Ref(inner) => format!("ref_{}", mangle_type(inner)),
        Type::Named(n) => n.clone(),
        Type::Generic(n, args) => format!("{}__{}", n, args.iter().map(mangle_type).collect::<Vec<_>>().join("_")),
        Type::Function(params, ret) => format!(
            "fn_{}_r_{}",
            params.iter().map(mangle_type).collect::<Vec<_>>().join("_"),
            mangle_type(ret)
        ),
        Type::Task(inner) => format!("task_{}", mangle_type(inner)),
        Type::Dyn(name) => format!("dyn_{}", name),
        Type::Tuple(items) => format!("tuple_{}", items.iter().map(mangle_type).collect::<Vec<_>>().join("_")),
    }
}

fn is_const_init(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::UInt(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Char(_) => true,
        ExprKind::Str(_) => true,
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
        BinOp::Div => if b == 0 { None } else { a.checked_div(b) },
        BinOp::Mod => if b == 0 { None } else { a.checked_rem(b) },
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
        ExprKind::UInt(v) => {
            if *v <= i128::MAX as u128 {
                Some(*v as i128)
            } else {
                None
            }
        }
        ExprKind::Group(inner) => fold_int(inner),
        ExprKind::Unary(UnOp::Neg, inner) => fold_int(inner)?.checked_neg(),
        ExprKind::Binary(l, op, r) => fold_int_binary(l, op, r),
        _ => None,
    }
}

fn collect_types_stmt(st: &Stmt, types: &mut Vec<Type>, calls: &mut Vec<(String, Vec<Type>)>) {
    match st {
        Stmt::VarDecl(v) => {
            types.push(v.ty.clone());
            if let Some(init) = &v.init {
                collect_types_expr(init, types, calls);
            }
        }
        Stmt::Expr(e) | Stmt::Throw(e, _) => collect_types_expr(e, types, calls),
        Stmt::Return(e, _) => {
            if let Some(e) = e {
                collect_types_expr(e, types, calls);
            }
        }
        Stmt::If { cond, then_body, else_body, .. } => {
            collect_types_expr(cond, types, calls);
            for s in then_body {
                collect_types_stmt(s, types, calls);
            }
            if let Some(eb) = else_body {
                for s in eb {
                    collect_types_stmt(s, types, calls);
                }
            }
        }
        Stmt::For { init, cond, post, body, .. } => {
            if let Some(init) = init {
                collect_types_stmt(init, types, calls);
            }
            if let Some(c) = cond {
                collect_types_expr(c, types, calls);
            }
            if let Some(p) = post {
                collect_types_expr(p, types, calls);
            }
            for s in body {
                collect_types_stmt(s, types, calls);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_types_expr(cond, types, calls);
            for s in body {
                collect_types_stmt(s, types, calls);
            }
        }
        Stmt::DoWhile { body, cond, .. } => {
            for s in body {
                collect_types_stmt(s, types, calls);
            }
            collect_types_expr(cond, types, calls);
        }
        Stmt::Switch { scrutinee, cases, .. } => {
            collect_types_expr(scrutinee, types, calls);
            for c in cases {
                if let Some(l) = &c.label {
                    collect_types_expr(l, types, calls);
                }
                for s in &c.body {
                    collect_types_stmt(s, types, calls);
                }
            }
        }
        Stmt::Block(b, _) => {
            for s in b {
                collect_types_stmt(s, types, calls);
            }
        }
        Stmt::PtrDecl { ty, target, .. } | Stmt::RefDecl { ty, target, .. } => {
            types.push(Type::Ptr(Box::new(ty.clone())));
            collect_types_expr(target, types, calls);
        }
        Stmt::Unptr { target, .. } | Stmt::Unref { target, .. } => collect_types_expr(target, types, calls),
        Stmt::Match { scrutinee, arms, .. } => {
            collect_types_expr(scrutinee, types, calls);
            for a in arms {
                collect_types_pattern(&a.pattern, types, calls);
                if let Some(g) = &a.guard {
                    collect_types_expr(g, types, calls);
                }
                for s in &a.body {
                    collect_types_stmt(s, types, calls);
                }
            }
        }
        Stmt::Try { body, catch_body, .. } => {
            for s in body {
                collect_types_stmt(s, types, calls);
            }
            for s in catch_body {
                collect_types_stmt(s, types, calls);
            }
        }
        _ => {}
    }
}

fn collect_types_pattern(p: &Pattern, types: &mut Vec<Type>, calls: &mut Vec<(String, Vec<Type>)>) {
    match p {
        Pattern::Literal(e) => collect_types_expr(e, types, calls),
        Pattern::Struct { ty, fields, .. } => {
            types.push(Type::Named(ty.clone()));
            for (_, p, _) in fields {
                collect_types_pattern(p, types, calls);
            }
        }
        Pattern::Or(ps) => {
            for p in ps {
                collect_types_pattern(p, types, calls);
            }
        }
        _ => {}
    }
}

fn collect_types_expr(e: &Expr, types: &mut Vec<Type>, calls: &mut Vec<(String, Vec<Type>)>) {
    match &e.kind {
        ExprKind::Array(elems) => {
            for el in elems {
                collect_types_expr(el, types, calls);
            }
        }
        ExprKind::Index(a, i) => {
            collect_types_expr(a, types, calls);
            collect_types_expr(i, types, calls);
        }
        ExprKind::Call(callee, args) => {
            collect_types_expr(callee, types, calls);
            for a in args {
                collect_types_expr(a, types, calls);
            }
        }
        ExprKind::GenericCall(callee, targs, args) => {
            if let ExprKind::Ident(name) = &callee.kind {
                calls.push((name.clone(), targs.clone()));
            }
            for t in targs {
                types.push(t.clone());
            }
            for a in args {
                collect_types_expr(a, types, calls);
            }
        }
        ExprKind::Member(obj, _) => collect_types_expr(obj, types, calls),
        ExprKind::Binary(l, _, r) => {
            collect_types_expr(l, types, calls);
            collect_types_expr(r, types, calls);
        }
        ExprKind::Unary(_, inner) => collect_types_expr(inner, types, calls),
        ExprKind::Assign(l, r) => {
            collect_types_expr(l, types, calls);
            collect_types_expr(r, types, calls);
        }
        ExprKind::Cast(inner, t) => {
            types.push(t.clone());
            collect_types_expr(inner, types, calls);
        }
        ExprKind::InterpolatedString(parts) => {
            for p in parts {
                if let InterpPart::Expr(ex, _) = p {
                    collect_types_expr(ex, types, calls);
                }
            }
        }
        ExprKind::Group(inner) => collect_types_expr(inner, types, calls),
        ExprKind::Ternary(a, b, c) => {
            collect_types_expr(a, types, calls);
            collect_types_expr(b, types, calls);
            collect_types_expr(c, types, calls);
        }
        ExprKind::StructLiteral(ty, fields) => {
            types.push(ty.clone());
            for (_, v, _) in fields {
                collect_types_expr(v, types, calls);
            }
        }
        ExprKind::UserLiteral(base, _) => collect_types_expr(base, types, calls),
        _ => {}
    }
}

/// Rewrite identifiers that refer to functions/globals of an included module.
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
            if let Some(c) = cond {
                rewrite_expr(c, map);
            }
            if let Some(p) = post {
                rewrite_expr(p, map);
            }
            rewrite_stmts(body, map);
        }
        Stmt::While { cond, body, .. } => {
            rewrite_expr(cond, map);
            rewrite_stmts(body, map);
        }
        Stmt::Forever { body, .. } => {
            rewrite_stmts(body, map);
        }
        Stmt::DoWhile { body, cond, .. } => {
            rewrite_stmts(body, map);
            rewrite_expr(cond, map);
        }
        Stmt::Switch { scrutinee, cases, .. } => {
            rewrite_expr(scrutinee, map);
            for c in cases {
                if let Some(l) = &mut c.label {
                    rewrite_expr(l, map);
                }
                rewrite_stmts(&mut c.body, map);
            }
        }
        Stmt::Block(b, _) => rewrite_stmts(b, map),
        Stmt::PtrDecl { target, .. } | Stmt::Unptr { target, .. } | Stmt::RefDecl { target, .. } | Stmt::Unref { target, .. } => {
            rewrite_expr(target, map);
        }
        Stmt::Match { scrutinee, arms, .. } => {
            rewrite_expr(scrutinee, map);
            for a in arms {
                rewrite_pattern(&mut a.pattern, map);
                if let Some(g) = &mut a.guard {
                    rewrite_expr(g, map);
                }
                rewrite_stmts(&mut a.body, map);
            }
        }
        Stmt::Try { body, catch_body, .. } => {
            rewrite_stmts(body, map);
            rewrite_stmts(catch_body, map);
        }
        Stmt::Throw(e, _) => rewrite_expr(e, map),
        Stmt::Splice(body, _) => rewrite_stmts(body, map),
        _ => {}
    }
}

fn rewrite_pattern(p: &mut Pattern, map: &HashMap<String, String>) {
    match p {
        Pattern::Literal(e) => rewrite_expr(e, map),
        Pattern::Struct { fields, .. } => {
            for (_, p, _) in fields {
                rewrite_pattern(p, map);
            }
        }
        Pattern::Or(ps) => {
            for p in ps {
                rewrite_pattern(p, map);
            }
        }
        _ => {}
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
        ExprKind::GenericCall(callee, targs, args) => {
            rewrite_expr(callee, map);
            for t in targs {
                rewrite_type(t, map);
            }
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
                if let InterpPart::Expr(ex, _) = p {
                    rewrite_expr(ex, map);
                }
            }
        }
        ExprKind::Group(inner) => rewrite_expr(inner, map),
        ExprKind::Ternary(a, b, c) => {
            rewrite_expr(a, map);
            rewrite_expr(b, map);
            rewrite_expr(c, map);
        }
        ExprKind::StructLiteral(_, fields) => {
            for (_, v, _) in fields {
                rewrite_expr(v, map);
            }
        }
        ExprKind::UserLiteral(base, _) => rewrite_expr(base, map),
        _ => {}
    }
}

fn rewrite_type(_t: &mut Type, _map: &HashMap<String, String>) {}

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
            '\u{1}' => o.push('{'),
            '\u{2}' => o.push('}'),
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
            '\u{1}' => o.push('{'),
            '\u{2}' => o.push('}'),
            _ => o.push(c),
        }
    }
    o
}

fn format_spec_text(spec: &FormatSpec) -> String {
    let mut s = String::new();
    match (spec.fill, spec.align) {
        (Some(f), Some(a)) => {
            s.push(f);
            s.push(a);
        }
        (None, Some(a)) => s.push(a),
        _ => {}
    }
    if let Some(sign) = spec.sign {
        s.push(sign);
    }
    if spec.alternate {
        s.push('#');
    }
    if spec.zero {
        s.push('0');
    }
    if let Some(w) = spec.width {
        s.push_str(&w.to_string());
    }
    if let Some(p) = spec.precision {
        s.push('.');
        s.push_str(&p.to_string());
    }
    if let Some(t) = spec.ty {
        s.push(t);
    }
    s
}

// ------------------------------------------------------------------
// C runtime
// ------------------------------------------------------------------

const RUNTIME_PRELUDE: &str = r#"typedef const char* cyz_string;

/* Process-lifetime arena. All language-managed values (strings, arrays,
   interpolated results, input buffers) live here and are released once at
   program exit; there are no per-value frees. */
typedef struct cyz_block { struct cyz_block* next; size_t used; size_t cap; char data[]; } cyz_block;
static cyz_block* cyz_arena = NULL;
static int cyz_arena_registered = 0;
static void cyz_arena_cleanup(void){ cyz_block* b = cyz_arena; while(b){ cyz_block* n = b->next; free(b); b = n; } cyz_arena = NULL; }
static void* cyz_alloc(size_t n){
  size_t align = 16;
  n = (n + align - 1) & ~(align - 1);
  if(!n) n = align;
  if(!cyz_arena || cyz_arena->used + n > cyz_arena->cap){
    size_t cap = n > 65536 ? n : 65536;
    cyz_block* b = (cyz_block*)malloc(sizeof(cyz_block) + cap);
    if(!b){ fputs("out of memory\n", stderr); exit(1); }
    b->next = cyz_arena; b->used = 0; b->cap = cap; cyz_arena = b;
    if(!cyz_arena_registered){ atexit(cyz_arena_cleanup); cyz_arena_registered = 1; }
  }
  void* p = cyz_arena->data + cyz_arena->used;
  cyz_arena->used += n;
  return p;
}
/* Checkpoint/reset hooks let long-running programs reclaim arena storage at a
   scope boundary instead of waiting for process exit. */
typedef struct { cyz_block* block; size_t used; } cyz_checkpoint;
static cyz_checkpoint cyz_checkpoints[256];
static int cyz_checkpoint_count = 0;
static uint64_t cyz_arena_checkpoint(void){
  if(cyz_checkpoint_count >= 256) return UINT64_MAX;
  cyz_checkpoint* c = &cyz_checkpoints[cyz_checkpoint_count];
  c->block = cyz_arena; c->used = cyz_arena ? cyz_arena->used : 0;
  return (uint64_t)cyz_checkpoint_count++;
}
static void cyz_arena_reset(uint64_t id){
  if(id == UINT64_MAX || id >= (uint64_t)cyz_checkpoint_count) return;
  cyz_checkpoint c = cyz_checkpoints[id];
  while(cyz_arena && cyz_arena != c.block){ cyz_block* n = cyz_arena->next; free(cyz_arena); cyz_arena = n; }
  if(cyz_arena) cyz_arena->used = c.used;
}
/* Individually owned allocations: strings and array data that `unvar` can free. */
typedef struct cyz_owned { struct cyz_owned* next; void* p; } cyz_owned;
static cyz_owned* cyz_owned_head = NULL;
static int cyz_owned_registered = 0;
static void cyz_owned_cleanup(void){ cyz_owned* o = cyz_owned_head; while(o){ cyz_owned* n = o->next; free(o->p); free(o); o = n; } cyz_owned_head = NULL; }
static void* cyz_owned_alloc(size_t n){
  void* p = malloc(n ? n : 1);
  if(!p){ fputs("out of memory\n", stderr); exit(1); }
  cyz_owned* o = (cyz_owned*)malloc(sizeof(cyz_owned));
  if(!o){ free(p); fputs("out of memory\n", stderr); exit(1); }
  o->p = p; o->next = cyz_owned_head; cyz_owned_head = o;
  if(!cyz_owned_registered){ atexit(cyz_owned_cleanup); cyz_owned_registered = 1; }
  return p;
}
static void cyz_owned_free(void* p){
  cyz_owned** link = &cyz_owned_head;
  while(*link){
    if((*link)->p == p){ cyz_owned* o = *link; *link = o->next; free(o->p); free(o); return; }
    link = &(*link)->next;
  }
}
static void* cyz_owned_realloc(void* p, size_t n){
  cyz_owned** link = &cyz_owned_head;
  while(*link){
    if((*link)->p == p){ void* q = realloc(p, n ? n : 1); if(!q){ fputs("out of memory\n", stderr); exit(1); } (*link)->p = q; return q; }
    link = &(*link)->next;
  }
  return realloc(p, n);
}
static void cyz_unvar_string(const char** p){ if(p && *p){ cyz_owned_free((void*)*p); *p = NULL; } }

static char* cyz_strdup(const char* s){ size_t n = strlen(s) + 1; char* p = (char*)cyz_owned_alloc(n); memcpy(p, s, n); return p; }
static char* cyz_input(void){ char buf[4096]; if(!fgets(buf, sizeof(buf), stdin)) buf[0] = 0; size_t n = strlen(buf); if(n && buf[n-1] == '\n') buf[n-1] = 0; return cyz_strdup(buf); }
static cyz_string cyz_format(const char* fmt, ...){ va_list ap; va_start(ap, fmt); va_list ap2; va_copy(ap2, ap); int n = vsnprintf(NULL, 0, fmt, ap); va_end(ap); if(n < 0){ va_end(ap2); return cyz_strdup(""); } char* buf = (char*)cyz_owned_alloc((size_t)n + 1); vsnprintf(buf, (size_t)n + 1, fmt, ap2); va_end(ap2); return buf; }
static cyz_string cyz_pad_str(cyz_string s, int width, char fill, char align){
  int n = s ? (int)strlen(s) : 0;
  if(n >= width) return s ? s : "";
  char* out = (char*)cyz_owned_alloc((size_t)width + 1);
  int pad = width - n;
  if(align == '<'){ memcpy(out, s, (size_t)n); memset(out + n, fill, (size_t)pad); }
  else if(align == '^'){ int left = pad / 2; memset(out, fill, (size_t)left); memcpy(out + left, s, (size_t)n); memset(out + left + n, fill, (size_t)(pad - left)); }
  else { memset(out, fill, (size_t)pad); memcpy(out + pad, s, (size_t)n); }
  out[width] = 0;
  return out;
}
static cyz_string cyz_format_bin(unsigned long long v, int width, int zero){
  char tmp[65]; int n = 0;
  if(v == 0){ tmp[n++] = '0'; }
  while(v && n < 64){ tmp[n++] = (char)('0' + (v & 1)); v >>= 1; }
  while(zero && n < width){ tmp[n++] = '0'; }
  char* out = (char*)cyz_owned_alloc((size_t)n + 1);
  for(int i = 0; i < n; i++) out[i] = tmp[n - 1 - i];
  out[n] = 0;
  return out;
}

/* Error handling: setjmp/longjmp with a string value. */
static jmp_buf* cyz_err_top = NULL;
static cyz_string cyz_err_value = NULL;
static void cyz_throw(cyz_string msg){ if(cyz_err_top){ cyz_err_value = msg; longjmp(*cyz_err_top, 1); } fprintf(stderr, "Unhandled exception: %s\n", msg ? msg : "(null)"); exit(1); }
static void cyz_panic(cyz_string msg){ fprintf(stderr, "panic: %s\n", msg ? msg : ""); exit(1); }
"#;

const RUNTIME_ARRAYS: &str = include_str!("runtime_arrays.c");


#[cfg(test)]
mod tests {
    use super::*;

    fn int_expr(v: i128) -> Expr {
        Expr::new(ExprKind::Int(v), diagnostics::Span::default())
    }

    #[test]
    fn c_type_mapping() {
        let cg = Codegen::new(PathBuf::from("."), "t.cyz".into(), String::new(), &Options { include_dirs: vec![], debug: false });
        assert_eq!(cg.cty(&Type::Int32), "int32_t");
        assert_eq!(cg.cty(&Type::String), "cyz_string");
        assert_eq!(cg.cty(&Type::Array(Box::new(Type::Int32))), "cyz_array");
        assert_eq!(cg.cty(&Type::Ptr(Box::new(Type::Int32))), "int32_t*");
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
    fn type_mangling_is_stable() {
        assert_eq!(mangle_type(&Type::Int32), "i32");
        assert_eq!(mangle_type(&Type::Array(Box::new(Type::String))), "arr_str");
        assert_eq!(mangle_type(&Type::Generic("Box".into(), vec![Type::Int32])), "Box__i32");
    }
}

/// Emit an integer literal valid for C's 32/64/128-bit integer types.
/// C has no suffix for `__int128`, and decimal constants that do not fit in
/// `long long` would be truncated (with a warning), so large values are built
/// from 9-digit chunks as constant expressions.
#[allow(dead_code)]
fn emit_i128_literal(v: i128) -> String {
    if (i32::MIN as i128..=i32::MAX as i128).contains(&v) {
        return v.to_string();
    }
    if (i64::MIN as i128..=i64::MAX as i128).contains(&v) {
        return format!("{}LL", v);
    }
    if v == i128::MIN {
        return "((__int128)((unsigned __int128)1 << 127))".to_string();
    }
    let mag: u128 = v.unsigned_abs();
    let hi = (mag >> 64) as u64;
    let lo = (mag & u64::MAX as u128) as u64;
    let unsigned = format!(
        "((((unsigned __int128){}ULL) << 64) | (unsigned __int128){}ULL)",
        hi, lo
    );
    if v < 0 {
        format!("((__int128)(0 - {}))", unsigned)
    } else {
        format!("((__int128){})", unsigned)
    }
}

/// Emit an unsigned 128-bit literal that may exceed `i128::MAX`.
fn emit_u128_literal(v: u128) -> String {
    if v <= u64::MAX as u128 {
        return format!("{}ULL", v);
    }
    let hi = (v >> 64) as u64;
    let lo = (v & u64::MAX as u128) as u64;
    format!(
        "((((unsigned __int128){}ULL) << 64) | (unsigned __int128){}ULL)",
        hi, lo
    )
}


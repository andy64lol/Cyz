//! Canonical AST-based formatter for `.cyz` sources.
//!
//! Structure comes from the parsed AST (never from whitespace in the input), so
//! formatting is idempotent. Leaf literal text is taken from the original source
//! span, which preserves string escapes and numeric spellings.

use crate::ast::*;

pub fn format(program: &Program, source: &str) -> String {
    let mut f = Formatter { source, out: String::new(), indent: 0 };
    for item in &program.items {
        f.item(item);
    }
    while f.out.ends_with(' ') || f.out.ends_with('\n') {
        f.out.pop();
    }
    f.out.push('\n');
    f.out
}

struct Formatter<'a> {
    source: &'a str,
    out: String,
    indent: usize,
}

impl<'a> Formatter<'a> {
    fn push(&mut self, s: &str) {
        self.out.push_str(s);
    }

    fn nl(&mut self) {
        while self.out.ends_with(' ') {
            self.out.pop();
        }
        if !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.out.push_str(&"  ".repeat(self.indent));
    }

    fn leaf(&self, e: &Expr) -> Option<&'a str> {
        self.source.get(e.span.start..e.span.end)
    }

    fn block<F>(&mut self, f: F)
    where
        F: FnOnce(&mut Self),
    {
        self.push(" {");
        self.indent += 1;
        self.nl();
        f(self);
        self.indent -= 1;
        self.nl();
        self.push("}");
    }

    fn item(&mut self, item: &Item) {
        match item {
            Item::Include(name, _) => {
                self.push(&format!("include {};", name));
            }
            Item::ImportAs(name, alias, _) => {
                self.push(&format!("include {} as {};", name, alias));
            }
            Item::Export(name, _) => self.push(&format!("export {};", name)),
            Item::Literal(d) => self.push(&format!("literal {} = {};", d.suffix, d.func)),
            Item::Function(fun) => self.function(fun, false),
            Item::Extern(decl) => {
                let mut params = decl
                    .params
                    .iter()
                    .map(|(ty, name, _)| format!("{} {}", self.ty(ty), name))
                    .collect::<Vec<_>>();
                if decl.is_variadic {
                    params.push("...".to_string());
                }
                self.push(&format!("extern \"{}\" {{", decl.abi));
                self.indent += 1;
                self.nl();
                self.push(&format!(
                    "{} {}({});",
                    self.ty(&decl.ret_type),
                    decl.name,
                    params.join(", ")
                ));
                self.indent -= 1;
                self.nl();
                self.push("}");
            }
            Item::GlobalVar(v) => self.var_decl(v),
            Item::VarDecl(v) => self.var_decl(v),
            Item::Struct(d) => self.struct_decl("struct", d),
            Item::Union(d) => self.struct_decl("union", d),
            Item::Enum(d) => {
                self.push(&format!("enum {} {{", d.name));
                let mut first = true;
                for v in &d.variants {
                    if !first {
                        self.push(", ");
                    }
                    first = false;
                    self.push(&v.name);
                    if !v.payload.is_empty() {
                        let ps = v.payload.iter().map(|t| self.ty(t)).collect::<Vec<_>>().join(", ");
                        self.push(&format!("({})", ps));
                    }
                    if let Some(value) = v.value {
                        self.push(&format!(" = {}", value));
                    }
                }
                self.push(" }");
            }
            Item::TypeAlias(a) => {
                let generics = if a.generics.is_empty() {
                    String::new()
                } else {
                    format!("[{}]", a.generics.join(", "))
                };
                self.push(&format!("type {}{} = {};", a.name, generics, self.ty(&a.ty)));
            }
            Item::Trait(t) => {
                self.push(&format!("trait {} {{", t.name));
                for m in &t.methods {
                    self.push(&format!(
                        " {} {}({});",
                        self.ty(&m.ret_type),
                        m.name,
                        m.params.iter().map(|t| self.ty(t)).collect::<Vec<_>>().join(", ")
                    ));
                }
                self.push(" }");
            }
            Item::Impl(d) => {
                self.push("impl ");
                if !d.generics.is_empty() {
                    self.push(&format!("[{}] ", d.generics.join(", ")));
                }
                if let Some(trait_name) = &d.trait_name {
                    self.push(&format!("{} for ", trait_name));
                }
                self.push(&self.ty(&d.ty));
                self.push(" {");
                for method in &d.methods {
                    self.push("\n  ");
                    self.function(method, true);
                }
                self.push("\n}");
            }
            Item::Class(c) => {
                self.push(&format!("class {}()", c.name));
                if let Some(base) = &c.base {
                    self.push(&format!(" extends {}()", base));
                }
                self.push(" {");
                if let Some(ctor) = &c.constructor {
                    let params = ctor.params.iter().map(|(_, n, _)| n.clone()).collect::<Vec<_>>().join(", ");
                    self.push(&format!("\n  init({})", params));
                    let saved = self.indent;
                    self.indent = saved + 1;
                    self.block(|this| this.stmts(&ctor.body, false));
                    self.indent = saved;
                }
                let ctor_fields: Vec<String> = c.constructor.as_ref().map(|ctor| ctor.body.iter().filter_map(|s| match s {
                    Stmt::FieldDecl { name, .. } => Some(name.clone()), _ => None,
                }).collect()).unwrap_or_default();
                for field in &c.fields {
                    if ctor_fields.contains(&field.name) { continue; }
                    self.push(&format!("\n  {} {};", self.ty(&field.ty), field.name));
                }
                for method in &c.methods {
                    let params = method.params.iter().map(|(t, n, _)| format!("{} {}", self.ty(t), n)).collect::<Vec<_>>().join(", ");
                    self.push(&format!("\n  fn {}({})", method.name, params));
                    if !matches!(method.ret_type, Type::Void) {
                        self.push(&format!(" -> {}", self.ty(&method.ret_type)));
                    }
                    let saved = self.indent;
                    self.indent = saved + 1;
                    self.block(|this| this.stmts(&method.body, false));
                    self.indent = saved;
                }
                self.push("\n}");
            }
            Item::Macro(m) => {
                self.push(&format!("macro {}({}) ", m.name, m.params.join(", ")));
                match &m.body {
                    MacroBody::Expr(e) => self.push(&format!("= {};", self.expr(e))),
                    MacroBody::Stmts(stmts) => self.stmts(stmts, false),
                }
            }
        }
        self.nl();
    }

    fn struct_decl(&mut self, kw: &str, d: &StructDecl) {
        let generics = if d.generics.is_empty() {
            String::new()
        } else {
            format!("[{}]", d.generics.join(", "))
        };
        self.push(&format!("{} {}{} {{", kw, d.name, generics));
        for field in &d.fields {
            self.push(&format!("\n  {} {};", self.ty(&field.ty), field.name));
        }
        self.push("\n}");
    }

    fn function(&mut self, f: &Function, nested: bool) {
        if f.is_async {
            self.push("async ");
        }
        let generics = if f.generics.is_empty() {
            String::new()
        } else {
            format!("[{}]", f.generics.join(", "))
        };
        let params = f
            .params
            .iter()
            .map(|(ty, name, _)| format!("{} {}", self.ty(ty), name))
            .collect::<Vec<_>>()
            .join(", ");
        self.push(&format!(
            "{} {}{}({})",
            self.ty(&f.ret_type),
            f.name,
            generics,
            params
        ));
        let _ = nested;
        self.block(|this| this.stmts(&f.body, false));
    }

    fn var_decl(&mut self, v: &VarDecl) {
        if v.is_const {
            self.push("const ");
        }
        if v.is_global {
            self.push("global ");
        }
        self.push(&self.ty(&v.ty));
        self.push(" ");
        self.push(&v.name);
        if let Some(init) = &v.init {
            self.push(" = ");
            self.push(&self.expr(init));
        }
        self.push(";");
    }

    fn ty(&self, t: &Type) -> String {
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
            Type::Array(inner) => format!("arr[{}]", self.ty(inner)),
            Type::Ptr(inner) => format!("ptr {}", self.ty(inner)),
            Type::Ref(inner) => format!("ref {}", self.ty(inner)),
            Type::Named(n) => n.clone(),
            Type::Generic(n, args) => format!(
                "{}[{}]",
                n,
                args.iter().map(|a| self.ty(a)).collect::<Vec<_>>().join(", ")
            ),
            Type::Function(params, ret) => format!(
                "fn({}) -> {}",
                params.iter().map(|p| self.ty(p)).collect::<Vec<_>>().join(", "),
                self.ty(ret)
            ),
            Type::Task(inner) => format!("task[{}]", self.ty(inner)),
            Type::Dyn(n) => format!("dyn {}", n),
            Type::Tuple(items) => format!(
                "tuple[{}]",
                items.iter().map(|i| self.ty(i)).collect::<Vec<_>>().join(", ")
            ),
        }
    }

    fn stmts(&mut self, stmts: &[Stmt], _nested: bool) {
        for stmt in stmts {
            self.stmt(stmt);
            self.nl();
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::VarDecl(v) => self.var_decl(v),
            Stmt::FieldDecl { ty, name, init, .. } => {
                self.push(&self.ty(ty)); self.push(" this."); self.push(name);
                if let Some(e) = init { self.push(" = "); self.push(&self.expr(e)); }
                self.push(";");
            }
            Stmt::New { class_name, name, args, .. } => {
                self.push(&format!("new {} -> {}({});", class_name, name, args.iter().map(|a| self.expr(a)).collect::<Vec<_>>().join(", ")));
            }
            Stmt::Expr(e) => {
                self.push(&self.expr(e));
                self.push(";");
            }
            Stmt::Return(e, _) => match e {
                Some(e) => self.push(&format!("return {};", self.expr(e))),
                None => self.push("return;"),
            },
            Stmt::If { cond, then_body, else_body, .. } => {
                self.push(&format!("if ({})", self.expr(cond)));
                self.block(|this| this.stmts(then_body, true));
                if let Some(else_body) = else_body {
                    self.push(" else");
                    if let [Stmt::If { cond, then_body, else_body, .. }] = else_body.as_slice() {
                        self.push(&format!(" if ({})", self.expr(cond)));
                        self.block(|this| this.stmts(then_body, true));
                        if let Some(nested) = else_body {
                            self.push(" else");
                            self.block(|this| this.stmts(nested, true));
                        }
                    } else {
                        self.block(|this| this.stmts(else_body, true));
                    }
                }
            }
            Stmt::For { init, cond, post, body, .. } => {
                self.push("for (");
                if let Some(init) = init {
                    match init.as_ref() {
                        Stmt::Expr(e) => self.push(&self.expr(e)),
                        Stmt::VarDecl(v) => {
                            let mut dummy = Formatter { source: self.source, out: String::new(), indent: 0 };
                            dummy.var_decl(v);
                            self.push(dummy.out.trim_end_matches(';'));
                        }
                        _ => {}
                    }
                }
                self.push(";");
                if let Some(cond) = cond {
                    self.push(" ");
                    self.push(&self.expr(cond));
                }
                self.push(";");
                if let Some(post) = post {
                    self.push(" ");
                    self.push(&self.expr(post));
                }
                self.push(")");
                self.block(|this| this.stmts(body, true));
            }
            Stmt::While { cond, body, .. } => {
                self.push(&format!("while ({})", self.expr(cond)));
                self.block(|this| this.stmts(body, true));
            }
            Stmt::Forever { body, .. } => {
                self.push("forever");
                self.block(|this| this.stmts(body, true));
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.push("do");
                self.block(|this| this.stmts(body, true));
                self.push(&format!(" while ({});", self.expr(cond)));
            }
            Stmt::Switch { scrutinee, cases, .. } => {
                self.push(&format!("switch ({})", self.expr(scrutinee)));
                self.block(|this| {
                    for case in cases {
                        match &case.label {
                            Some(label) => this.push(&format!("case {}:", this.expr(label))),
                            None => this.push("default:"),
                        }
                        this.indent += 1;
                        this.nl();
                        this.stmts(&case.body, true);
                        this.indent -= 1;
                    }
                });
            }
            Stmt::Break(_) => self.push("break;"),
            Stmt::Continue(_) => self.push("continue;"),
            Stmt::Block(stmts, _) => self.block(|this| this.stmts(stmts, true)),
            Stmt::PtrDecl { ty, name, target, .. }
            | Stmt::Unptr { ty, name, target, .. }
            | Stmt::RefDecl { ty, name, target, .. }
            | Stmt::Unref { ty, name, target, .. } => {
                let kw = match stmt {
                    Stmt::PtrDecl { .. } => "ptr",
                    Stmt::Unptr { .. } => "unptr",
                    Stmt::RefDecl { .. } => "ref",
                    Stmt::Unref { .. } => "unref",
                    _ => unreachable!(),
                };
                self.push(&format!(
                    "{} {} {} -> {};",
                    kw,
                    self.ty(ty),
                    name,
                    self.expr(target)
                ));
            }
            Stmt::Unvar { ty, name, .. } => {
                self.push(&format!("unvar {} {};", self.ty(ty), name));
            }
            Stmt::Match { scrutinee, arms, .. } => {
                self.push(&format!("match ({})", self.expr(scrutinee)));
                self.block(|this| {
                    for arm in arms {
                        this.push(&this.pattern(&arm.pattern));
                        if let Some(guard) = &arm.guard {
                            this.push(&format!(" if ({})", this.expr(guard)));
                        }
                        this.push(" =>");
                        this.block(|inner| inner.stmts(&arm.body, true));
                        this.nl();
                    }
                });
            }
            Stmt::Try { body, catch_name, catch_body, .. } => {
                self.push("try");
                self.block(|this| this.stmts(body, true));
                self.push(&format!(" catch ({})", catch_name));
                self.block(|this| this.stmts(catch_body, true));
            }
            Stmt::Throw(e, _) => self.push(&format!("throw {};", self.expr(e))),
            Stmt::Splice(stmts, _) => self.stmts(stmts, false),
        }
    }

    fn pattern(&self, p: &Pattern) -> String {
        match p {
            Pattern::Wildcard => "_".into(),
            Pattern::Binding(name) => name.clone(),
            Pattern::Literal(e) => self.expr(e),
            Pattern::EnumVariant(enum_name, variant, pats) => {
                let args = pats.iter().map(|p| self.pattern(p)).collect::<Vec<_>>().join(", ");
                if args.is_empty() {
                    format!("{}.{}", enum_name, variant)
                } else {
                    format!("{}.{}({})", enum_name, variant, args)
                }
            }
            Pattern::Struct { ty, fields, rest } => {
                let mut parts = Vec::new();
                for (name, pat, _) in fields {
                    parts.push(format!("{}: {}", name, self.pattern(pat)));
                }
                if *rest {
                    parts.push("..".into());
                }
                format!("{} {{ {} }}", ty, parts.join(", "))
            }
            Pattern::Or(pats) => pats
                .iter()
                .map(|p| self.pattern(p))
                .collect::<Vec<_>>()
                .join(" | "),
        }
    }

    fn expr(&self, e: &Expr) -> String {
        self.expr_prec(e, 0, false)
    }

    fn expr_prec(&self, e: &Expr, parent: u8, right: bool) -> String {
        let (prec, text, needs_parens) = match &e.kind {
            ExprKind::Int(_)
            | ExprKind::UInt(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Str(_)
            | ExprKind::Char(_)
            | ExprKind::InterpolatedString(_)
            | ExprKind::Ident(_)
            | ExprKind::Super
            | ExprKind::This => (
                10,
                self.leaf(e).unwrap_or("").to_string(),
                false,
            ),
            ExprKind::Array(elems) => (
                10,
                format!(
                    "[{}]",
                    elems.iter().map(|x| self.expr(x)).collect::<Vec<_>>().join(", ")
                ),
                false,
            ),
            ExprKind::Index(base, idx) => (
                10,
                format!("{}[{}]", self.expr_prec(base, 10, false), self.expr(idx)),
                false,
            ),
            ExprKind::Call(callee, args) => (
                10,
                format!(
                    "{}({})",
                    self.expr_prec(callee, 10, false),
                    args.iter().map(|x| self.expr(x)).collect::<Vec<_>>().join(", ")
                ),
                false,
            ),
            ExprKind::GenericCall(callee, types, args) => (
                10,
                format!(
                    "{}[{}]({})",
                    self.expr_prec(callee, 10, false),
                    types.iter().map(|t| self.ty(t)).collect::<Vec<_>>().join(", "),
                    args.iter().map(|x| self.expr(x)).collect::<Vec<_>>().join(", ")
                ),
                false,
            ),
            ExprKind::Member(obj, name) => (
                10,
                format!("{}.{}", self.expr_prec(obj, 10, false), name),
                false,
            ),
            ExprKind::TupleIndex(base, idx) => (
                10,
                format!("{}.{}", self.expr_prec(base, 10, false), idx),
                false,
            ),
            ExprKind::Binary(l, op, r) => {
                let (symbol, p) = binop(op);
                (
                    p,
                    format!(
                        "{} {} {}",
                        self.expr_prec(l, p, false),
                        symbol,
                        self.expr_prec(r, p, true)
                    ),
                    false,
                )
            }
            ExprKind::Unary(op, inner) => {
                let symbol = match op {
                    UnOp::Neg => "-",
                    UnOp::Not => "!",
                };
                (
                    9,
                    format!("{}{}", symbol, self.expr_prec(inner, 9, false)),
                    false,
                )
            }
            ExprKind::Assign(l, r) => (
                1,
                format!("{} = {}", self.expr_prec(l, 1, false), self.expr_prec(r, 1, true)),
                false,
            ),
            ExprKind::Cast(inner, t) => (
                10,
                format!("{} as {}", self.expr_prec(inner, 10, false), self.ty(t)),
                false,
            ),
            // A `Group` carries only source parentheses; the precedence printer
            // reintroduces exactly the parens needed, so this stays idempotent.
            ExprKind::Group(inner) => (10, self.expr_prec(inner, 10, false), false),
            ExprKind::Ternary(c, a, b) => (
                1,
                format!(
                    "{} ? {} : {}",
                    self.expr_prec(c, 1, false),
                    self.expr_prec(a, 1, false),
                    self.expr_prec(b, 1, true)
                ),
                false,
            ),
            ExprKind::StructLiteral(t, fields) => {
                let parts = fields
                    .iter()
                    .map(|(name, value, _)| format!("{}: {}", name, self.expr(value)))
                    .collect::<Vec<_>>()
                    .join(", ");
                (10, format!("{} {{ {} }}", self.ty(t), parts), false)
            }
            ExprKind::UserLiteral(base, suffix) => (
                10,
                format!("{}{}", self.expr_prec(base, 10, false), suffix),
                false,
            ),
            ExprKind::Lambda(l) => {
                let params = l
                    .params
                    .iter()
                    .map(|(t, n, _)| format!("{} {}", self.ty(t), n))
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut text = format!("fn({})", params);
                if !matches!(l.ret, Type::Void) {
                    text.push_str(&format!(" -> {}", self.ty(&l.ret)));
                }
                let mut dummy = Formatter { source: self.source, out: String::new(), indent: self.indent };
                dummy.block(|this| this.stmts(&l.body, false));
                text.push_str(dummy.out.trim_start());
                (10, text, false)
            }
            ExprKind::Await(inner) => (10, format!("await {}", self.expr_prec(inner, 10, false)), false),
            ExprKind::EnumVariantCtor(enum_name, variant, args) => (
                10,
                format!(
                    "{}.{}({})",
                    enum_name,
                    variant,
                    args.iter().map(|x| self.expr(x)).collect::<Vec<_>>().join(", ")
                ),
                false,
            ),
            ExprKind::Tuple(items) => (
                10,
                format!(
                    "({})",
                    items.iter().map(|x| self.expr(x)).collect::<Vec<_>>().join(", ")
                ),
                false,
            ),
        };
        let needs_parens = needs_parens || (prec < parent) || (prec == parent && right && matches!(e.kind, ExprKind::Binary(..)));
        if needs_parens {
            format!("({})", text)
        } else {
            text
        }
    }
}

fn binop(op: &BinOp) -> (&'static str, u8) {
    match op {
        BinOp::Add => ("+", 5),
        BinOp::Sub => ("-", 5),
        BinOp::Mul => ("*", 6),
        BinOp::Div => ("/", 6),
        BinOp::Mod => ("%", 6),
        BinOp::Eq => ("==", 3),
        BinOp::Ne => ("!=", 3),
        BinOp::Lt => ("<", 4),
        BinOp::Le => ("<=", 4),
        BinOp::Gt => (">", 4),
        BinOp::Ge => (">=", 4),
        BinOp::And => ("&&", 2),
        BinOp::Or => ("||", 1),
    }
}

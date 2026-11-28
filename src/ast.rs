use crate::diagnostics::Span;

#[derive(Debug, Clone)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone)]
pub enum Item {
    Include(String, Span),
    ImportAs(String, String, Span),
    Function(Function),
    Extern(ExternDecl),
    GlobalVar(VarDecl),
    Export(String, Span),
    VarDecl(VarDecl),
    Struct(StructDecl),
    Union(StructDecl),
    Enum(EnumDecl),
    TypeAlias(TypeAlias),
    Trait(TraitDecl),
    Impl(ImplDecl),
    Literal(LiteralDecl),
    Macro(MacroDecl),
    Class(ClassDecl),
}

#[derive(Debug, Clone)]
pub struct ClassDecl {
    pub name: String,
    pub base: Option<String>,
    pub fields: Vec<Field>,
    pub methods: Vec<Function>,
    pub constructor: Option<Constructor>,
    pub span: Span,
}

/// An `init(...)` constructor. Parameter types are inferred from field
/// declarations such as `string this.name = name;`.
#[derive(Debug, Clone)]
pub struct Constructor {
    pub params: Vec<(Type, String, Span)>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MacroDecl {
    #[allow(dead_code)]
    pub name: String,
    pub params: Vec<String>,
    pub body: MacroBody,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum MacroBody {
    Expr(Expr),
    Stmts(Vec<Stmt>),
}

#[derive(Debug, Clone)]
pub struct Function {
    pub generics: Vec<String>,
    pub ret_type: Type,
    pub name: String,
    pub params: Vec<(Type, String, Span)>,
    pub body: Vec<Stmt>,
    pub span: Span,
    /// Source file/source text for functions loaded from included modules.
    pub origin: Option<(String, String)>,
    /// `async` functions run on a worker thread and return a task handle.
    pub is_async: bool,
}

#[derive(Debug, Clone)]
pub struct ExternDecl {
    #[allow(dead_code)]
    pub abi: String,
    pub ret_type: Type,
    pub name: String,
    pub params: Vec<(Type, String, Span)>,
    #[allow(dead_code)]
    pub is_variadic: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct VarDecl {
    pub is_const: bool,
    pub is_global: bool,
    pub ty: Type,
    pub name: String,
    pub init: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct StructDecl {
    pub name: String,
    pub generics: Vec<String>,
    pub fields: Vec<Field>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub ty: Type,
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<EnumVariant>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumVariant {
    pub name: String,
    pub value: Option<i128>,
    pub payload: Vec<Type>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypeAlias {
    pub name: String,
    pub generics: Vec<String>,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TraitDecl {
    pub name: String,
    pub methods: Vec<MethodSig>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MethodSig {
    pub ret_type: Type,
    pub name: String,
    pub params: Vec<Type>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ImplDecl {
    pub generics: Vec<String>,
    pub trait_name: Option<String>,
    pub ty: Type,
    pub methods: Vec<Function>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct LiteralDecl {
    pub suffix: String,
    pub func: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Int8, Int16, Int32, Int64, Int128,
    Uint8, Uint16, Uint32, Uint64, Uint128,
    Float32, Float64,
    Bool, String, Char, Void,
    Array(Box<Type>),
    Ptr(Box<Type>),
    Ref(Box<Type>),
    Named(String),
    Generic(String, Vec<Type>),
    /// First-class function value: `fn(A, B) -> R`.
    Function(Vec<Type>, Box<Type>),
    /// Handle to an `async` function's eventual result.
    Task(Box<Type>),
    /// Trait object: `dyn Trait`.
    Dyn(String),
    /// Tuple value: `tuple[A, B]`.
    Tuple(Vec<Type>),
}

#[derive(Debug, Clone)]
pub enum Stmt {
    VarDecl(VarDecl),
    /// `type this.field = expr;` inside a constructor.
    FieldDecl { ty: Type, name: String, init: Option<Expr>, span: Span },
    /// `new Class -> name(args);`
    New { class_name: String, name: String, args: Vec<Expr>, span: Span },
    Expr(Expr),
    Return(Option<Expr>, Span),
    If { cond: Expr, then_body: Vec<Stmt>, else_body: Option<Vec<Stmt>>, span: Span },
    For { init: Option<Box<Stmt>>, cond: Option<Expr>, post: Option<Expr>, body: Vec<Stmt>, span: Span },
    While { cond: Expr, body: Vec<Stmt>, span: Span },
    Forever { body: Vec<Stmt>, span: Span },
    DoWhile { body: Vec<Stmt>, cond: Expr, span: Span },
    Switch { scrutinee: Expr, cases: Vec<SwitchCase>, span: Span },
    Break(Span),
    Continue(Span),
    Block(Vec<Stmt>, Span),
    PtrDecl { ty: Type, name: String, target: Expr, span: Span },
    Unptr { ty: Type, name: String, target: Expr, span: Span },
    RefDecl { ty: Type, name: String, target: Expr, span: Span },
    Unref { ty: Type, name: String, target: Expr, span: Span },
    /// Release a local variable and make it unusable afterwards.
    Unvar { ty: Type, name: String, span: Span },
    Match { scrutinee: Expr, arms: Vec<MatchArm>, span: Span },
    Try { body: Vec<Stmt>, catch_name: String, catch_body: Vec<Stmt>, span: Span },
    Throw(Expr, Span),
    /// Statements spliced in place by a macro expansion; shares the enclosing scope.
    Splice(Vec<Stmt>, Span),
}

#[derive(Debug, Clone)]
pub struct SwitchCase {
    /// `None` is the `default` label.
    pub label: Option<Expr>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wildcard,
    Binding(String),
    Literal(Expr),
    EnumVariant(String, String, Vec<Pattern>),
    Struct { ty: String, fields: Vec<(String, Pattern, Span)>, #[allow(dead_code)] rest: bool },
    Or(Vec<Pattern>),
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::VarDecl(v) => v.span,
            Stmt::FieldDecl { span, .. } | Stmt::New { span, .. } => *span,
            Stmt::Expr(e) => e.span,
            Stmt::Return(_, s) => *s,
            Stmt::If { span, .. } => *span,
            Stmt::For { span, .. } => *span,
            Stmt::While { span, .. } => *span,
            Stmt::Forever { span, .. } => *span,
            Stmt::DoWhile { span, .. } => *span,
            Stmt::Switch { span, .. } => *span,
            Stmt::Break(s) | Stmt::Continue(s) => *s,
            Stmt::Block(_, s) => *s,
            Stmt::PtrDecl { span, .. } => *span,
            Stmt::Unptr { span, .. } => *span,
            Stmt::RefDecl { span, .. } => *span,
            Stmt::Unref { span, .. } => *span,
            Stmt::Unvar { span, .. } => *span,
            Stmt::Match { span, .. } => *span,
            Stmt::Try { span, .. } => *span,
            Stmt::Throw(_, s) => *s,
            Stmt::Splice(_, s) => *s,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self { Self { kind, span } }
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i128),
    /// Unsigned literal that does not fit in `i128` (only `uint128` range).
    UInt(u128),
    Float(f64),
    Bool(bool),
    Str(String),
    Char(char),
    Ident(String),
    Array(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    GenericCall(Box<Expr>, Vec<Type>, Vec<Expr>),
    Member(Box<Expr>, String),
    Binary(Box<Expr>, BinOp, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    Assign(Box<Expr>, Box<Expr>),
    Cast(Box<Expr>, Type),
    InterpolatedString(Vec<InterpPart>),
    Group(Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    StructLiteral(Type, Vec<(String, Expr, Span)>),
    UserLiteral(Box<Expr>, String),
    /// Anonymous function `fn(T name, ...) -> R { ... }`.
    Lambda(Box<LambdaExpr>),
    /// `await task` yields the task's result.
    Await(Box<Expr>),
    /// Enum variant construction `Enum.Variant(args)`.
    EnumVariantCtor(String, String, Vec<Expr>),
    /// `super` reference in a method.
    Super,
    /// `this` inside a class constructor or method.
    This,
    /// Tuple literal `(a, b, ...)`.
    Tuple(Vec<Expr>),
    /// Tuple field access `t.N`.
    TupleIndex(Box<Expr>, usize),
}

#[derive(Debug, Clone)]
pub struct LambdaExpr {
    pub params: Vec<(Type, String, Span)>,
    pub ret: Type,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FormatSpec {
    pub fill: Option<char>,
    pub align: Option<char>,
    pub sign: Option<char>,
    pub alternate: bool,
    pub zero: bool,
    pub width: Option<usize>,
    pub precision: Option<usize>,
    /// One of `d x X o b f e s` (Rust-style type specifiers).
    pub ty: Option<char>,
}

#[derive(Debug, Clone)]
pub enum InterpPart {
    Lit(String),
    Expr(Expr, Option<FormatSpec>),
    Positional(Option<FormatSpec>),
}

#[derive(Debug, Clone)]
pub enum BinOp { Add, Sub, Mul, Div, Mod, Eq, Ne, Lt, Le, Gt, Ge, And, Or }
#[derive(Debug, Clone)]
pub enum UnOp { Neg, Not }

// Type helpers live in sema/codegen as needed.

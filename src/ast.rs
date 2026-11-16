use crate::diagnostics::Span;

#[derive(Debug, Clone)]
pub struct Program {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Item {
    Include(String, Span),
    Function(Function),
    GlobalVar(VarDecl),
    Export(String, Span),
    VarDecl(VarDecl),
    Stmt(Stmt),
}

#[derive(Debug, Clone)]
pub struct Function {
    pub ret_type: Type,
    pub name: String,
    pub params: Vec<(Type, String, Span)>,
    pub body: Vec<Stmt>,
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
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Stmt {
    VarDecl(VarDecl),
    Expr(Expr),
    Return(Option<Expr>, Span),
    If { cond: Expr, then_body: Vec<Stmt>, else_body: Option<Vec<Stmt>>, span: Span },
    For { init: Option<Box<Stmt>>, cond: Option<Expr>, post: Option<Expr>, body: Vec<Stmt>, span: Span },
    Block(Vec<Stmt>, Span),
    PtrDecl { ty: Type, name: String, target: Expr, span: Span },
    Unptr { ty: Type, name: String, target: Expr, span: Span },
    RefDecl { ty: Type, name: String, target: Expr, span: Span },
    Unref { ty: Type, name: String, target: Expr, span: Span },
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::VarDecl(v) => v.span,
            Stmt::Expr(e) => e.span,
            Stmt::Return(_, s) => *s,
            Stmt::If { span, .. } => *span,
            Stmt::For { span, .. } => *span,
            Stmt::Block(_, s) => *s,
            Stmt::PtrDecl { span, .. } => *span,
            Stmt::Unptr { span, .. } => *span,
            Stmt::RefDecl { span, .. } => *span,
            Stmt::Unref { span, .. } => *span,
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
    Float(f64),
    Bool(bool),
    Str(String),
    Char(char),
    Ident(String),
    Array(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Member(Box<Expr>, String),
    Binary(Box<Expr>, BinOp, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    Assign(Box<Expr>, Box<Expr>),
    Cast(Box<Expr>, Type),
    InterpolatedString(Vec<InterpPart>),
    Group(Box<Expr>),
}

#[derive(Debug, Clone)]
pub enum InterpPart {
    Lit(String),
    Expr(Expr),
    Positional,
}

#[derive(Debug, Clone)]
pub enum BinOp { Add, Sub, Mul, Div, Mod, Eq, Ne, Lt, Le, Gt, Ge, And, Or }
#[derive(Debug, Clone)]
pub enum UnOp { Neg, Not }

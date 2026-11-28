//! Small, semantics-preserving optimization pass.
//!
//! The pass folds integer constant expressions and removes statements that can
//! never execute. It intentionally stays conservative: only operations that are
//! exact for `i128` and cannot trap (except division by zero, which is skipped)
//! are folded.

use crate::ast::*;

pub fn optimize(program: &mut Program) {
    for item in &mut program.items {
        match item {
            Item::Function(f) => optimize_stmts(&mut f.body),
            Item::Impl(im) => {
                for m in &mut im.methods {
                    optimize_stmts(&mut m.body);
                }
            }
            Item::VarDecl(v) => {
                if let Some(init) = &mut v.init {
                    optimize_expr(init);
                }
            }
            Item::GlobalVar(v) => {
                if let Some(init) = &mut v.init {
                    optimize_expr(init);
                }
            }
            _ => {}
        }
    }
}

fn optimize_stmts(stmts: &mut Vec<Stmt>) {
    for s in stmts.iter_mut() {
        optimize_stmt(s);
    }
    // Remove statements after a terminator within the same block.
    if let Some(pos) = stmts.iter().position(is_terminator) {
        stmts.truncate(pos + 1);
    }
}

fn is_terminator(s: &Stmt) -> bool {
    matches!(s, Stmt::Return(_, _) | Stmt::Break(_) | Stmt::Continue(_) | Stmt::Throw(_, _))
}

fn optimize_stmt(s: &mut Stmt) {
    match s {
        Stmt::VarDecl(v) => {
            if let Some(init) = &mut v.init {
                optimize_expr(init);
            }
        }
        Stmt::Expr(e) => optimize_expr(e),
        Stmt::Return(e, _) => {
            if let Some(e) = e {
                optimize_expr(e);
            }
        }
        Stmt::If { cond, then_body, else_body, .. } => {
            optimize_expr(cond);
            optimize_stmts(then_body);
            if let Some(eb) = else_body {
                optimize_stmts(eb);
            }
            if let ExprKind::Bool(true) = cond.kind {
                let body = std::mem::take(then_body);
                *s = Stmt::Block(body, s.span());
                return;
            }
            if let ExprKind::Bool(false) = cond.kind {
                match else_body.take() {
                    Some(eb) => *s = Stmt::Block(eb, s.span()),
                    None => *s = Stmt::Block(Vec::new(), s.span()),
                }
                return;
            }
        }
        Stmt::For { init, cond, post, body, .. } => {
            if let Some(init) = init {
                optimize_stmt(init);
            }
            if let Some(c) = cond {
                optimize_expr(c);
            }
            if let Some(p) = post {
                optimize_expr(p);
            }
            optimize_stmts(body);
        }
        Stmt::Forever { body, .. } => {
            optimize_stmts(body);
        }
        Stmt::While { cond, body, .. } => {
            optimize_expr(cond);
            optimize_stmts(body);
        }
        Stmt::DoWhile { body, cond, .. } => {
            optimize_stmts(body);
            optimize_expr(cond);
        }
        Stmt::Switch { scrutinee, cases, .. } => {
            optimize_expr(scrutinee);
            for c in cases {
                if let Some(l) = &mut c.label {
                    optimize_expr(l);
                }
                optimize_stmts(&mut c.body);
            }
        }
        Stmt::Block(b, _) => optimize_stmts(b),
        Stmt::PtrDecl { target, .. } | Stmt::Unptr { target, .. } | Stmt::RefDecl { target, .. } | Stmt::Unref { target, .. } => {
            optimize_expr(target);
        }
        Stmt::Match { scrutinee, arms, .. } => {
            optimize_expr(scrutinee);
            for a in arms {
                if let Some(g) = &mut a.guard {
                    optimize_expr(g);
                }
                optimize_stmts(&mut a.body);
            }
        }
        Stmt::Try { body, catch_body, .. } => {
            optimize_stmts(body);
            optimize_stmts(catch_body);
        }
        Stmt::Throw(e, _) => optimize_expr(e),
        Stmt::Splice(body, _) => optimize_stmts(body),
        _ => {}
    }
}

fn optimize_expr(e: &mut Expr) {
    match &mut e.kind {
        ExprKind::Array(elems) => {
            for el in elems {
                optimize_expr(el);
            }
        }
        ExprKind::Index(a, i) => {
            optimize_expr(a);
            optimize_expr(i);
        }
        ExprKind::Call(callee, args) => {
            optimize_expr(callee);
            for a in args {
                optimize_expr(a);
            }
        }
        ExprKind::GenericCall(callee, _, args) => {
            optimize_expr(callee);
            for a in args {
                optimize_expr(a);
            }
        }
        ExprKind::Member(obj, _) => optimize_expr(obj),
        ExprKind::Binary(l, op, r) => {
            optimize_expr(l);
            optimize_expr(r);
            if let Some(v) = fold_uint_binary(l, op, r) {
                let sp = e.span;
                e.kind = ExprKind::UInt(v);
                e.span = sp;
            } else if let Some(v) = fold(l, op, r) {
                let sp = e.span;
                e.kind = ExprKind::Int(v);
                e.span = sp;
            }
        }
        ExprKind::Unary(op, inner) => {
            optimize_expr(inner);
            let replacement = match (&*op, &inner.kind) {
                (UnOp::Neg, ExprKind::Int(v)) => v.checked_neg().map(ExprKind::Int),
                (UnOp::Neg, ExprKind::UInt(v)) if *v == (i128::MAX as u128) + 1 => {
                    Some(ExprKind::Int(i128::MIN))
                }
                (UnOp::Neg, ExprKind::UInt(v)) => i128::try_from(*v)
                    .ok()
                    .and_then(|signed| signed.checked_neg())
                    .map(ExprKind::Int),
                _ => None,
            };
            if let Some(kind) = replacement {
                e.kind = kind;
            }
        }
        ExprKind::Assign(l, r) => {
            optimize_expr(l);
            optimize_expr(r);
        }
        ExprKind::Cast(inner, _) => optimize_expr(inner),
        ExprKind::InterpolatedString(parts) => {
            for p in parts {
                if let InterpPart::Expr(ex, _) = p {
                    optimize_expr(ex);
                }
            }
        }
        ExprKind::Group(inner) => optimize_expr(inner),
        ExprKind::Ternary(c, a, b) => {
            optimize_expr(c);
            optimize_expr(a);
            optimize_expr(b);
        }
        ExprKind::StructLiteral(_, fields) => {
            for (_, v, _) in fields {
                optimize_expr(v);
            }
        }
        ExprKind::UserLiteral(base, _) => optimize_expr(base),
        _ => {}
    }
}

fn fold(l: &Expr, op: &BinOp, r: &Expr) -> Option<i128> {
    let a = int_value(l)?;
    let b = int_value(r)?;
    match op {
        BinOp::Add => a.checked_add(b),
        BinOp::Sub => a.checked_sub(b),
        BinOp::Mul => a.checked_mul(b),
        BinOp::Div => if b == 0 { None } else { a.checked_div(b) },
        BinOp::Mod => if b == 0 { None } else { a.checked_rem(b) },
        _ => None,
    }
}

fn int_value(e: &Expr) -> Option<i128> {
    match &e.kind {
        ExprKind::Int(v) => Some(*v),
        ExprKind::UInt(v) => i128::try_from(*v).ok(),
        _ => None,
    }
}

/// True when an expression contains a literal that only fits in `uint128`.
pub(crate) fn has_uint(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::UInt(_) => true,
        ExprKind::Group(inner) | ExprKind::Cast(inner, _) | ExprKind::Unary(_, inner) => has_uint(inner),
        ExprKind::Binary(l, _, r) => has_uint(l) || has_uint(r),
        _ => false,
    }
}

fn uint_value(e: &Expr) -> Option<u128> {
    match &e.kind {
        ExprKind::UInt(v) => Some(*v),
        ExprKind::Int(v) if *v >= 0 => Some(*v as u128),
        ExprKind::Group(inner) => uint_value(inner),
        ExprKind::Cast(inner, Type::Uint128) => uint_value(inner),
        ExprKind::Binary(l, op, r) => fold_uint_binary(l, op, r),
        _ => None,
    }
}

/// Fold arithmetic that involves a full-width unsigned literal. Signed
/// expressions keep using `fold` so `3 - 5` still evaluates to `-2`.
pub(crate) fn fold_uint_binary(l: &Expr, op: &BinOp, r: &Expr) -> Option<u128> {
    if !has_uint(l) && !has_uint(r) {
        return None;
    }
    let a = uint_value(l)?;
    let b = uint_value(r)?;
    match op {
        BinOp::Add => a.checked_add(b),
        BinOp::Sub => a.checked_sub(b),
        BinOp::Mul => a.checked_mul(b),
        BinOp::Div => if b == 0 { None } else { Some(a / b) },
        BinOp::Mod => if b == 0 { None } else { Some(a % b) },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::Span;

    fn int(v: i128) -> Expr {
        Expr::new(ExprKind::Int(v), Span::default())
    }

    #[test]
    fn folds_nested_arithmetic() {
        let mut prog = Program {
            items: vec![Item::Function(Function {
                generics: vec![],
                ret_type: Type::Int32,
                name: "f".into(),
                params: vec![],
                body: vec![Stmt::Return(
                    Some(Expr::new(
                        ExprKind::Binary(
                            Box::new(int(2)),
                            BinOp::Add,
                            Box::new(Expr::new(
                                ExprKind::Binary(Box::new(int(3)), BinOp::Mul, Box::new(int(4))),
                                Span::default(),
                            )),
                        ),
                        Span::default(),
                    )),
                    Span::default(),
                )],
                span: Span::default(),
                origin: None,
                is_async: false,
            })],
        };
        optimize(&mut prog);
        match &prog.items[0] {
            Item::Function(f) => match &f.body[0] {
                Stmt::Return(Some(e), _) => assert!(matches!(e.kind, ExprKind::Int(14))),
                _ => panic!("expected return"),
            },
            _ => panic!("expected function"),
        }
    }

    #[test]
    fn removes_statements_after_return() {
        let mut prog = Program {
            items: vec![Item::Function(Function {
                generics: vec![],
                ret_type: Type::Int32,
                name: "f".into(),
                params: vec![],
                body: vec![
                    Stmt::Return(Some(int(1)), Span::default()),
                    Stmt::Expr(int(2)),
                ],
                span: Span::default(),
                origin: None,
                is_async: false,
            })],
        };
        optimize(&mut prog);
        match &prog.items[0] {
            Item::Function(f) => assert_eq!(f.body.len(), 1),
            _ => panic!("expected function"),
        }
    }
}

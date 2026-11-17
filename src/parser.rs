use crate::ast::*;
use crate::diagnostics::Span;
use crate::lexer::{SpannedToken, TokenKind, lex};

pub struct Parser {
    toks: Vec<SpannedToken>,
    pos: usize,
}

impl Parser {
    fn new(toks: Vec<SpannedToken>) -> Self { Self { toks, pos: 0 } }
    fn peek(&self) -> &SpannedToken { self.toks.get(self.pos).unwrap_or_else(|| self.toks.last().unwrap()) }
    fn peek_kind(&self) -> &TokenKind { &self.peek().kind }
    fn at(&self, k: &TokenKind) -> bool { std::mem::discriminant(self.peek_kind()) == std::mem::discriminant(k) }
    fn bump(&mut self) -> SpannedToken { let t = self.peek().clone(); if self.pos < self.toks.len() { self.pos += 1; } t }
    fn expect(&mut self, k: &TokenKind) -> Result<SpannedToken, String> {
        if self.at(k) { Ok(self.bump()) } else { Err(crate::messages::parse_expected(&format!("{:?}", k), &format!("{:?}", self.peek_kind()))) }
    }
    fn eat_ident(&mut self) -> Result<(String, Span), String> {
        let t = self.bump();
        match t.kind { TokenKind::Ident(s) => Ok((s, t.span)), other => Err(crate::messages::parse_expected_ident(&format!("{:?}", other))) }
    }
}

pub fn parse(toks: &[SpannedToken]) -> Result<Program, String> {
    let mut p = Parser::new(toks.to_vec());
    let mut items = Vec::new();
    while !matches!(p.peek_kind(), TokenKind::Eof) {
        items.push(p.parse_item()?);
    }
    Ok(Program { items })
}

impl Parser {
    fn parse_item(&mut self) -> Result<Item, String> {
        match self.peek_kind() {
            TokenKind::Include => self.parse_include(),
            TokenKind::Export => self.parse_export(),
            TokenKind::Global | TokenKind::Const => {
                let vd = self.parse_var_decl(false)?;
                self.expect(&TokenKind::Semi)?;
                if vd.is_global { Ok(Item::GlobalVar(vd)) } else { Ok(Item::VarDecl(vd)) }
            }
            _ => {
                // could be function or var decl: starts with type
                let save = self.pos;
                if let Ok(ty) = self.parse_type() {
                    if let TokenKind::Ident(name) = self.peek_kind().clone() {
                        let name_tok = self.bump();
                        if matches!(self.peek_kind(), TokenKind::LParen) {
                            // function
                            self.expect(&TokenKind::LParen)?;
                            let mut params = Vec::new();
                            if !matches!(self.peek_kind(), TokenKind::RParen) {
                                loop {
                                    let pty = self.parse_type()?;
                                    let (pname, pspan) = self.eat_ident()?;
                                    params.push((pty, pname, pspan));
                                    if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; }
                                }
                            }
                            self.expect(&TokenKind::RParen)?;
                            let body = self.parse_block()?;
                            let end_span = body.last().map(|s| s.span()).unwrap_or(name_tok.span);
                            return Ok(Item::Function(Function { ret_type: ty, name, params, body, span: name_tok.span.merge(end_span) }));
                        }
                    }
                }
                self.pos = save;
                // try var decl (type name = ...)
                let vd = self.parse_var_decl(false)?;
                self.expect(&TokenKind::Semi)?;
                Ok(Item::VarDecl(vd))
            }
        }
    }

    fn parse_include(&mut self) -> Result<Item, String> {
        let start = self.expect(&TokenKind::Include)?.span;
        let mut name = String::new();
        let mut end;
        loop {
            let t = self.bump();
            end = t.span;
            match t.kind {
                TokenKind::Ident(s) => name.push_str(&s),
                TokenKind::Dot => name.push('.'),
                TokenKind::Slash => name.push('/'),
                TokenKind::Semi => break,
                other => return Err(crate::messages::parse_unexpected_in_include(&format!("{:?}", other))),
            }
        }
        Ok(Item::Include(name, start.merge(end)))
    }

    fn parse_export(&mut self) -> Result<Item, String> {
        let start = self.expect(&TokenKind::Export)?.span;
        let (name, _) = self.eat_ident()?;
        let end = self.expect(&TokenKind::Semi)?.span;
        Ok(Item::Export(name, start.merge(end)))
    }

    fn parse_type(&mut self) -> Result<Type, String> {
        let t = match self.peek_kind().clone() {
            TokenKind::Int8 => { self.bump(); Type::Int8 }
            TokenKind::Int16 => { self.bump(); Type::Int16 }
            TokenKind::Int32 => { self.bump(); Type::Int32 }
            TokenKind::Int64 => { self.bump(); Type::Int64 }
            TokenKind::Int128 => { self.bump(); Type::Int128 }
            TokenKind::Uint8 => { self.bump(); Type::Uint8 }
            TokenKind::Uint16 => { self.bump(); Type::Uint16 }
            TokenKind::Uint32 => { self.bump(); Type::Uint32 }
            TokenKind::Uint64 => { self.bump(); Type::Uint64 }
            TokenKind::Uint128 => { self.bump(); Type::Uint128 }
            TokenKind::Float32 => { self.bump(); Type::Float32 }
            TokenKind::Float64 => { self.bump(); Type::Float64 }
            TokenKind::Bool => { self.bump(); Type::Bool }
            TokenKind::StringKw => { self.bump(); Type::String }
            TokenKind::CharKw => { self.bump(); Type::Char }
            TokenKind::Void => { self.bump(); Type::Void }
            TokenKind::Arr => {
                self.bump();
                self.expect(&TokenKind::LBracket)?;
                let inner = self.parse_type()?;
                self.expect(&TokenKind::RBracket)?;
                Type::Array(Box::new(inner))
            }
            TokenKind::Ptr => { self.bump(); Type::Ptr(Box::new(self.parse_type()?)) }
            TokenKind::Ref => { self.bump(); Type::Ref(Box::new(self.parse_type()?)) }
            TokenKind::Ident(s) => { self.bump(); Type::Named(s) }
            other => return Err(crate::messages::parse_expected_type(&format!("{:?}", other))),
        };
        Ok(t)
    }

    fn parse_var_decl(&mut self, _in_stmt: bool) -> Result<VarDecl, String> {
        let start = self.peek().span;
        let mut is_global = false;
        let mut is_const = false;
        if matches!(self.peek_kind(), TokenKind::Global) { self.bump(); is_global = true; }
        if matches!(self.peek_kind(), TokenKind::Const) { self.bump(); is_const = true; }
        if matches!(self.peek_kind(), TokenKind::Global) { self.bump(); is_global = true; }
        let ty = self.parse_type()?;
        let (name, _) = self.eat_ident()?;
        let init = if matches!(self.peek_kind(), TokenKind::Eq) {
            self.bump();
            Some(self.parse_expr()?)
        } else { None };
        let end = init.as_ref().map(|e| e.span).unwrap_or(self.peek().span);
        Ok(VarDecl { is_const, is_global, ty, name, init, span: start.merge(end) })
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect(&TokenKind::LBrace)?;
        let mut stmts = Vec::new();
        while !matches!(self.peek_kind(), TokenKind::RBrace | TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
        }
        self.expect(&TokenKind::RBrace)?;
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        match self.peek_kind().clone() {
            TokenKind::Return => {
                let start = self.bump().span;
                if matches!(self.peek_kind(), TokenKind::Semi) { let end = self.bump().span; Ok(Stmt::Return(None, start.merge(end))) }
                else { let e = self.parse_expr()?; let end = self.expect(&TokenKind::Semi)?.span; Ok(Stmt::Return(Some(e), start.merge(end))) }
            }
            TokenKind::If => {
                let start = self.bump().span;
                self.expect(&TokenKind::LParen)?;
                let cond = self.parse_expr()?;
                self.expect(&TokenKind::RParen)?;
                let then_body = self.parse_block()?;
                let mut end = then_body.last().map(|s| s.span()).unwrap_or(start);
                let else_body = if matches!(self.peek_kind(), TokenKind::Else) {
                    self.bump();
                    if matches!(self.peek_kind(), TokenKind::If) {
                        let s = self.parse_stmt()?;
                        end = s.span();
                        Some(vec![s])
                    } else {
                        let b = self.parse_block()?;
                        end = b.last().map(|s| s.span()).unwrap_or(end);
                        Some(b)
                    }
                } else { None };
                Ok(Stmt::If { cond, then_body, else_body, span: start.merge(end) })
            }
            TokenKind::For => {
                let start = self.bump().span;
                self.expect(&TokenKind::LParen)?;
                let init = if matches!(self.peek_kind(), TokenKind::Semi) { self.bump(); None } else {
                    let s = self.parse_for_init()?;
                    Some(Box::new(s))
                };
                let cond = if matches!(self.peek_kind(), TokenKind::Semi) { None } else { Some(self.parse_expr()?) };
                self.expect(&TokenKind::Semi)?;
                let post = if matches!(self.peek_kind(), TokenKind::RParen) { None } else { Some(self.parse_expr()?) };
                self.expect(&TokenKind::RParen)?;
                let body = self.parse_block()?;
                let end = body.last().map(|s| s.span()).unwrap_or(start);
                Ok(Stmt::For { init, cond, post, body, span: start.merge(end) })
            }
            TokenKind::LBrace => {
                let start = self.peek().span;
                let stmts = self.parse_block()?;
                let end = stmts.last().map(|s| s.span()).unwrap_or(start);
                Ok(Stmt::Block(stmts, start.merge(end)))
            }
            TokenKind::Ptr => {
                let start = self.bump().span;
                let ty = self.parse_type()?;
                let (name, _) = self.eat_ident()?;
                self.expect(&TokenKind::Arrow)?;
                let target = self.parse_expr()?;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::PtrDecl { ty, name, target, span: start.merge(end) })
            }
            TokenKind::Unptr => {
                let start = self.bump().span;
                let ty = self.parse_type()?;
                let (name, _) = self.eat_ident()?;
                self.expect(&TokenKind::Arrow)?;
                let target = self.parse_expr()?;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::Unptr { ty, name, target, span: start.merge(end) })
            }
            TokenKind::Ref => {
                // ref type name -> target; inside stmt
                let save = self.pos;
                let start = self.bump().span;
                if let Ok(ty) = self.parse_type() {
                    if let TokenKind::Ident(name) = self.peek_kind().clone() {
                        self.bump();
                        if matches!(self.peek_kind(), TokenKind::Arrow) {
                            self.bump();
                            let target = self.parse_expr()?;
                            let end = self.expect(&TokenKind::Semi)?.span;
                            return Ok(Stmt::RefDecl { ty, name, target, span: start.merge(end) });
                        }
                    }
                }
                self.pos = save;
                let vd = self.parse_var_decl(true)?;
                self.expect(&TokenKind::Semi)?;
                Ok(Stmt::VarDecl(vd))
            }
            TokenKind::Unref => {
                let start = self.bump().span;
                let ty = self.parse_type()?;
                let (name, _) = self.eat_ident()?;
                self.expect(&TokenKind::Arrow)?;
                let target = self.parse_expr()?;
                let end = self.expect(&TokenKind::Semi)?.span;
                Ok(Stmt::Unref { ty, name, target, span: start.merge(end) })
            }
            TokenKind::Const | TokenKind::Global => {
                let vd = self.parse_var_decl(true)?;
                self.expect(&TokenKind::Semi)?;
                Ok(Stmt::VarDecl(vd))
            }
            _ => {
                // try var decl starting with type, else expr stmt
                let save = self.pos;
                if let Ok(vd) = self.try_parse_typed_vardecl_stmt() {
                    return Ok(Stmt::VarDecl(vd));
                }
                self.pos = save;
                let e = self.parse_expr()?;
                self.expect(&TokenKind::Semi)?;
                Ok(Stmt::Expr(e))
            }
        }
    }

    fn try_parse_typed_vardecl_stmt(&mut self) -> Result<VarDecl, String> {
        let start = self.peek().span;
        let ty = self.parse_type()?;
        let (name, _) = match self.peek_kind().clone() { TokenKind::Ident(s) => { self.bump(); (s, Span::default()) }, _ => return Err("no".into()) };
        if matches!(self.peek_kind(), TokenKind::LParen) { return Err("func-call-like".into()); }
        let init = if matches!(self.peek_kind(), TokenKind::Eq) { self.bump(); Some(self.parse_expr()?) } else { None };
        let end = self.expect(&TokenKind::Semi)?.span;
        Ok(VarDecl { is_const: false, is_global: false, ty, name, init, span: start.merge(end) })
    }

    fn parse_for_init(&mut self) -> Result<Stmt, String> {
        let save = self.pos;
        if let Ok(vd) = self.try_parse_typed_vardecl_stmt() { return Ok(Stmt::VarDecl(vd)); }
        self.pos = save;
        let e = self.parse_expr()?;
        self.expect(&TokenKind::Semi)?;
        Ok(Stmt::Expr(e))
    }

    fn parse_expr(&mut self) -> Result<Expr, String> { self.parse_assign() }

    fn parse_assign(&mut self) -> Result<Expr, String> {
        let left = self.parse_or()?;
        match self.peek_kind() {
            TokenKind::Eq => { self.bump(); let r = self.parse_assign()?; let sp = left.span.merge(r.span); Ok(Expr::new(ExprKind::Assign(Box::new(left), Box::new(r)), sp)) }
            TokenKind::PlusEq => { self.bump(); let r = self.parse_assign()?; let sp = left.span.merge(r.span); Ok(Expr::new(ExprKind::Assign(Box::new(left.clone()), Box::new(Expr::new(ExprKind::Binary(Box::new(left), BinOp::Add, Box::new(r.clone())), sp))), sp)) }
            TokenKind::MinusEq => { self.bump(); let r = self.parse_assign()?; let sp = left.span.merge(r.span); Ok(Expr::new(ExprKind::Assign(Box::new(left.clone()), Box::new(Expr::new(ExprKind::Binary(Box::new(left), BinOp::Sub, Box::new(r.clone())), sp))), sp)) }
            TokenKind::StarEq => { self.bump(); let r = self.parse_assign()?; let sp = left.span.merge(r.span); Ok(Expr::new(ExprKind::Assign(Box::new(left.clone()), Box::new(Expr::new(ExprKind::Binary(Box::new(left), BinOp::Mul, Box::new(r.clone())), sp))), sp)) }
            TokenKind::SlashEq => { self.bump(); let r = self.parse_assign()?; let sp = left.span.merge(r.span); Ok(Expr::new(ExprKind::Assign(Box::new(left.clone()), Box::new(Expr::new(ExprKind::Binary(Box::new(left), BinOp::Div, Box::new(r.clone())), sp))), sp)) }
            _ => Ok(left),
        }
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_and()?;
        while matches!(self.peek_kind(), TokenKind::OrOr) { self.bump(); let r = self.parse_and()?; let sp = e.span.merge(r.span); e = Expr::new(ExprKind::Binary(Box::new(e), BinOp::Or, Box::new(r)), sp); }
        Ok(e)
    }
    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_eq()?;
        while matches!(self.peek_kind(), TokenKind::AndAnd) { self.bump(); let r = self.parse_eq()?; let sp = e.span.merge(r.span); e = Expr::new(ExprKind::Binary(Box::new(e), BinOp::And, Box::new(r)), sp); }
        Ok(e)
    }
    fn parse_eq(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_cmp()?;
        loop {
            let op = match self.peek_kind() { TokenKind::EqEq => BinOp::Eq, TokenKind::Ne => BinOp::Ne, _ => break };
            self.bump(); let r = self.parse_cmp()?; let sp = e.span.merge(r.span); e = Expr::new(ExprKind::Binary(Box::new(e), op, Box::new(r)), sp);
        }
        Ok(e)
    }
    fn parse_cmp(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_add()?;
        loop {
            let op = match self.peek_kind() { TokenKind::Lt=>BinOp::Lt, TokenKind::Le=>BinOp::Le, TokenKind::Gt=>BinOp::Gt, TokenKind::Ge=>BinOp::Ge, _=>break };
            self.bump(); let r = self.parse_add()?; let sp = e.span.merge(r.span); e = Expr::new(ExprKind::Binary(Box::new(e), op, Box::new(r)), sp);
        }
        Ok(e)
    }
    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_mul()?;
        loop {
            let op = match self.peek_kind() { TokenKind::Plus=>BinOp::Add, TokenKind::Minus=>BinOp::Sub, _=>break };
            self.bump(); let r = self.parse_mul()?; let sp = e.span.merge(r.span); e = Expr::new(ExprKind::Binary(Box::new(e), op, Box::new(r)), sp);
        }
        Ok(e)
    }
    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_unary()?;
        loop {
            let op = match self.peek_kind() { TokenKind::Star=>BinOp::Mul, TokenKind::Slash=>BinOp::Div, TokenKind::Percent=>BinOp::Mod, _=>break };
            self.bump(); let r = self.parse_unary()?; let sp = e.span.merge(r.span); e = Expr::new(ExprKind::Binary(Box::new(e), op, Box::new(r)), sp);
        }
        Ok(e)
    }
    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek_kind() {
            TokenKind::Minus => { let start = self.bump().span; let e = self.parse_unary()?; let sp = start.merge(e.span); Ok(Expr::new(ExprKind::Unary(UnOp::Neg, Box::new(e)), sp)) }
            TokenKind::Bang => { let start = self.bump().span; let e = self.parse_unary()?; let sp = start.merge(e.span); Ok(Expr::new(ExprKind::Unary(UnOp::Not, Box::new(e)), sp)) }
            _ => self.parse_postfix(),
        }
    }
    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut e = self.parse_primary()?;
        loop {
            match self.peek_kind() {
                TokenKind::LParen => {
                    self.bump();
                    let mut args = Vec::new();
                    if !matches!(self.peek_kind(), TokenKind::RParen) {
                        loop { args.push(self.parse_expr()?); if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; } }
                    }
                    let end = self.expect(&TokenKind::RParen)?.span;
                    let sp = e.span.merge(end);
                    e = Expr::new(ExprKind::Call(Box::new(e), args), sp);
                }
                TokenKind::Dot => { self.bump(); let (name, nsp) = self.eat_ident()?; let sp = e.span.merge(nsp); e = Expr::new(ExprKind::Member(Box::new(e), name), sp); }
                TokenKind::LBracket => { self.bump(); let idx = self.parse_expr()?; let end = self.expect(&TokenKind::RBracket)?.span; let sp = e.span.merge(end); e = Expr::new(ExprKind::Index(Box::new(e), Box::new(idx)), sp); }
                TokenKind::As => {
                    self.bump();
                    let ty = self.parse_type()?;
                    let sp = e.span; // approximate
                    e = Expr::new(ExprKind::Cast(Box::new(e), ty), sp);
                }
                _ => break,
            }
        }
        Ok(e)
    }
    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.peek_kind().clone() {
            TokenKind::Int(s) => { let t = self.bump(); let v: i128 = s.parse().map_err(|_| crate::messages::parse_bad_int(&s))?; Ok(Expr::new(ExprKind::Int(v), t.span)) }
            TokenKind::Float(s) => { let t = self.bump(); let v: f64 = s.parse().map_err(|_| crate::messages::parse_bad_float(&s))?; Ok(Expr::new(ExprKind::Float(v), t.span)) }
            TokenKind::True => { let t = self.bump(); Ok(Expr::new(ExprKind::Bool(true), t.span)) }
            TokenKind::False => { let t = self.bump(); Ok(Expr::new(ExprKind::Bool(false), t.span)) }
            TokenKind::Str(s) => { let t = self.bump(); Ok(parse_interp_string(&s, t.span)) }
            TokenKind::Char(c) => { let t = self.bump(); Ok(Expr::new(ExprKind::Char(c), t.span)) }
            TokenKind::Ident(s) => { let t = self.bump(); Ok(Expr::new(ExprKind::Ident(s), t.span)) }
            TokenKind::LParen => {
                let start = self.bump().span;
                let e = self.parse_expr()?;
                let end = self.expect(&TokenKind::RParen)?.span;
                Ok(Expr::new(ExprKind::Group(Box::new(e)), start.merge(end)))
            }
            TokenKind::LBracket => {
                let start = self.bump().span;
                let mut elems = Vec::new();
                if !matches!(self.peek_kind(), TokenKind::RBracket) {
                    loop { elems.push(self.parse_expr()?); if matches!(self.peek_kind(), TokenKind::Comma) { self.bump(); } else { break; } }
                }
                let end = self.expect(&TokenKind::RBracket)?.span;
                Ok(Expr::new(ExprKind::Array(elems), start.merge(end)))
            }
            other => Err(crate::messages::parse_unexpected_token_expr(&format!("{:?}", other))),
        }
    }
}

fn parse_interp_string(s: &str, span: Span) -> Expr {
    let chars: Vec<char> = s.chars().collect();
    let mut parts = Vec::new();
    let mut i = 0;
    let mut lit = String::new();
    while i < chars.len() {
        if chars[i] == '{' {
            if !lit.is_empty() { parts.push(InterpPart::Lit(lit.clone())); lit.clear(); }
            i += 1;
            let mut depth = 1;
            let mut expr_str = String::new();
            while i < chars.len() && depth > 0 {
                if chars[i] == '{' { depth += 1; expr_str.push('{'); }
                else if chars[i] == '}' { depth -= 1; if depth > 0 { expr_str.push('}'); } }
                else { expr_str.push(chars[i]); }
                i += 1;
            }
            if expr_str.trim().is_empty() {
                parts.push(InterpPart::Positional);
            } else if let Ok(toks) = lex(&expr_str) {
                let mut p = Parser::new(toks);
                if let Ok(e) = p.parse_expr() { parts.push(InterpPart::Expr(e)); }
                else { parts.push(InterpPart::Lit(format!("{{{}}}", expr_str))); }
            } else {
                parts.push(InterpPart::Lit(format!("{{{}}}", expr_str)));
            }
        } else {
            lit.push(chars[i]); i += 1;
        }
    }
    if !lit.is_empty() { parts.push(InterpPart::Lit(lit)); }
    if parts.is_empty() { return Expr::new(ExprKind::Str(String::new()), span); }
    if parts.len() == 1 { if let InterpPart::Lit(l) = &parts[0] { return Expr::new(ExprKind::Str(l.clone()), span); } }
    Expr::new(ExprKind::InterpolatedString(parts), span)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_src(src: &str) -> Program {
        let toks = lex(src).unwrap();
        parse(&toks).unwrap()
    }

    #[test]
    fn parses_function_and_var_decls() {
        let p = parse_src("global int32 g = 1;\nint main() { return 0; }");
        assert!(matches!(p.items[0], Item::GlobalVar(_)));
        match &p.items[1] {
            Item::Function(f) => {
                assert_eq!(f.name, "main");
                assert_eq!(f.body.len(), 1);
            }
            other => panic!("expected function, got {:?}", other),
        }
    }

    #[test]
    fn parses_array_and_pointer_types() {
        let p = parse_src("arr[int32] f() { return [1, 2]; }");
        match &p.items[0] {
            Item::Function(f) => assert_eq!(f.ret_type, Type::Array(Box::new(Type::Int32))),
            _ => panic!("expected function"),
        }
        let p = parse_src("int main() { ptr int32 p -> x; unptr int32 p -> x; return 0; }");
        match &p.items[0] {
            Item::Function(f) => {
                assert!(matches!(f.body[0], Stmt::PtrDecl { .. }));
                assert!(matches!(f.body[1], Stmt::Unptr { .. }));
            }
            _ => panic!("expected function"),
        }
    }

    #[test]
    fn respects_operator_precedence() {
        let p = parse_src("int main() { int32 x = 1 + 2 * 3; return 0; }");
        match &p.items[0] {
            Item::Function(f) => match &f.body[0] {
                Stmt::VarDecl(v) => match &v.init.as_ref().unwrap().kind {
                    ExprKind::Binary(_, BinOp::Add, right) => {
                        assert!(matches!(right.kind, ExprKind::Binary(_, BinOp::Mul, _)));
                    }
                    other => panic!("unexpected expression: {:?}", other),
                },
                other => panic!("unexpected statement: {:?}", other),
            },
            _ => panic!("expected function"),
        }
    }

    #[test]
    fn parses_control_flow() {
        let p = parse_src(
            "int main() { if (true) { return 0; } else { return 1; } for (i = 0; i < 2; i += 1) { } return 0; }",
        );
        match &p.items[0] {
            Item::Function(f) => {
                assert!(matches!(f.body[0], Stmt::If { .. }));
                assert!(matches!(f.body[1], Stmt::For { .. }));
            }
            _ => panic!("expected function"),
        }
    }
}
